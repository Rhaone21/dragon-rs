//! Named pipe I/O with timeouts for the connection between the UI and the service.

use std::{io, ptr, thread::sleep, time::Duration};

use windows_sys::Win32::{
    Foundation::{
        CloseHandle, BOOL, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_BUSY,
        ERROR_PIPE_NOT_CONNECTED, HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
    },
    Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, OPEN_EXISTING},
    System::{
        Pipes::DisconnectNamedPipe,
        IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
    },
};

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// An overlapped pipe handle, closed on drop.
pub struct Pipe(HANDLE);

// A pipe handle may be used from any thread; `Pipe` is never shared between threads.
unsafe impl Send for Pipe {}

impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

impl Pipe {
    /// Takes ownership of a handle that was opened with `FILE_FLAG_OVERLAPPED`.
    pub fn from_handle(handle: HANDLE) -> io::Result<Self> {
        if handle == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }

    /// Connects to a pipe server, waiting up to a second while it is busy.
    pub fn open(path: &str, access: u32) -> io::Result<Self> {
        let path = wide(path);
        for _ in 0..20 {
            let result = Self::from_handle(unsafe {
                CreateFileW(
                    path.as_ptr(),
                    access,
                    0,
                    ptr::null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    ptr::null_mut(),
                )
            });
            match result {
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                    sleep(Duration::from_millis(50));
                }
                other => return other,
            }
        }
        Err(io::Error::new(io::ErrorKind::TimedOut, "pipe busy"))
    }

    /// Runs one overlapped operation and returns the bytes transferred.
    pub fn transfer(
        &self,
        timeout_ms: u32,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> BOOL,
    ) -> io::Result<u32> {
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        let overlapped = &raw mut overlapped;
        if start(self.0, overlapped) == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                return Err(error);
            }
        }
        let mut count = 0u32;
        if unsafe { GetOverlappedResultEx(self.0, overlapped, &mut count, timeout_ms, 0) } != 0 {
            return Ok(count);
        }
        let error = io::Error::last_os_error();
        // The kernel may still own the buffer and OVERLAPPED: cancel, then wait until it is done.
        unsafe {
            CancelIoEx(self.0, overlapped);
            GetOverlappedResult(self.0, overlapped, &mut count, 1);
        }
        if error.raw_os_error() == Some(WAIT_TIMEOUT as i32) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "pipe did not answer in time"));
        }
        Err(error)
    }

    pub fn write_all(&self, mut data: &[u8], timeout_ms: u32) -> io::Result<()> {
        while !data.is_empty() {
            let written = self.transfer(timeout_ms, |handle, overlapped| unsafe {
                WriteFile(handle, data.as_ptr(), data.len() as u32, ptr::null_mut(), overlapped)
            })?;
            if written == 0 {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "pipe write returned 0"));
            }
            data = &data[written as usize..];
        }
        Ok(())
    }

    /// Server side: drops the current client, so the next one can connect.
    pub fn disconnect(&self) {
        unsafe { DisconnectNamedPipe(self.0) };
    }

    /// Reads what is available; 0 means that the other side has closed the pipe.
    pub fn read(&self, buffer: &mut [u8], timeout_ms: u32) -> io::Result<usize> {
        let result = self.transfer(timeout_ms, |handle, overlapped| unsafe {
            ReadFile(handle, buffer.as_mut_ptr(), buffer.len() as u32, ptr::null_mut(), overlapped)
        });
        match result {
            Ok(count) => Ok(count as usize),
            Err(error) => match error.raw_os_error().map(|code| code as u32) {
                Some(ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA) => Ok(0),
                _ => Err(error),
            },
        }
    }
}
