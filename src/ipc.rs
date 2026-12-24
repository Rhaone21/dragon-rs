//! Local pipe between the UI and the service: one JSON line each way per connection.

use std::{
    io, ptr,
    time::{Duration, Instant},
};

use serde::{de::DeserializeOwned, Serialize};
use windows_sys::Win32::{
    Foundation::{LocalFree, ERROR_NO_DATA, ERROR_PIPE_CONNECTED},
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ, FILE_WRITE_DATA,
        PIPE_ACCESS_DUPLEX,
    },
    System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS,
    },
};

use crate::{
    control::{Request, Response},
    pipe_io::{wide, Pipe},
};

pub const PIPE_NAME: &str = r"\\.\pipe\dragon-rs";
const MAX_MESSAGE: usize = 16 * 1024;
const TIMEOUT: Duration = Duration::from_secs(2);
/// Longer than the service waits for its hardware thread.
const REPLY_TIMEOUT: Duration = Duration::from_secs(12);
/// Full control for SYSTEM and administrators. Interactive users may read and write data but
/// not create another instance of the pipe, so they cannot pose as the service.
const SECURITY: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x0012018b;;;IU)";

fn millis(duration: Duration) -> u32 {
    duration.as_millis() as u32
}

fn send(pipe: &Pipe, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    pipe.write_all(&line, millis(TIMEOUT))
}

fn receive<T: DeserializeOwned>(pipe: &Pipe, timeout: Duration) -> io::Result<T> {
    let deadline = Instant::now() + timeout;
    let mut line = Vec::new();
    let mut buffer = [0u8; 4096];
    while line.last() != Some(&b'\n') {
        let left = deadline.saturating_duration_since(Instant::now());
        let count = pipe.read(&mut buffer, millis(left))?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        line.extend_from_slice(&buffer[..count]);
        if line.len() > MAX_MESSAGE {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "message too long"));
        }
    }
    Ok(serde_json::from_slice(&line)?)
}

/// Sends one request to the service. The error kind is `NotFound` if no service is running.
pub fn call(request: &Request) -> io::Result<Response> {
    call_at(PIPE_NAME, request)
}

fn call_at(name: &str, request: &Request) -> io::Result<Response> {
    let pipe = Pipe::open(name, FILE_GENERIC_READ | FILE_WRITE_DATA)?;
    send(&pipe, request)?;
    receive(&pipe, REPLY_TIMEOUT)
}

pub struct Server(Pipe);

impl Server {
    /// Fails if another process already owns the pipe name.
    pub fn create() -> io::Result<Self> {
        Self::create_at(PIPE_NAME)
    }

    fn create_at(name: &str) -> io::Result<Self> {
        let mut descriptor = ptr::null_mut();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide(SECURITY).as_ptr(),
                1,
                &mut descriptor,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let pipe = Pipe::from_handle(unsafe {
            CreateNamedPipeW(
                wide(name).as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_REJECT_REMOTE_CLIENTS,
                1,
                MAX_MESSAGE as u32,
                MAX_MESSAGE as u32,
                0,
                &attributes,
            )
        });
        unsafe { LocalFree(descriptor) };
        pipe.map(Self)
    }

    /// Waits for one client and answers its request. A bad client only costs its own request.
    pub fn serve_one(&self, handler: impl FnOnce(Request) -> Response) -> io::Result<()> {
        let connected = self.0.transfer(u32::MAX, |handle, overlapped| unsafe {
            ConnectNamedPipe(handle, overlapped)
        });
        match connected {
            Ok(_) => {}
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) => {}
            // The client left before we got here; disconnect below and wait for the next one.
            Err(e) if e.raw_os_error() == Some(ERROR_NO_DATA as i32) => {}
            Err(e) => return Err(e),
        }
        if let Ok(request) = receive(&self.0, TIMEOUT) {
            if send(&self.0, &handler(request)).is_ok() {
                // Disconnecting discards unread data, so wait until the client hangs up.
                let _ = self.0.read(&mut [0], millis(TIMEOUT));
            }
        }
        self.0.disconnect();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::Status;
    use std::thread;

    fn name(test: &str) -> String {
        format!(r"\\.\pipe\dragon-rs-test-{test}-{}", std::process::id())
    }

    #[test]
    fn requests_and_replies_cross_the_pipe() {
        let name = name("roundtrip");
        let server = Server::create_at(&name).unwrap();
        let worker = thread::spawn(move || {
            for _ in 0..20 {
                server
                    .serve_one(|request| match request {
                        Request::Webcam(on) => {
                            Ok(Status { sample: on.into(), ..Status::default() })
                        }
                        _ => Err("ditolak".into()),
                    })
                    .unwrap();
            }
        });
        for _ in 0..10 {
            let reply = call_at(&name, &Request::Webcam(true)).unwrap().unwrap();
            assert_eq!(reply.sample, 1);
            assert_eq!(call_at(&name, &Request::Status).unwrap().unwrap_err(), "ditolak");
        }
        worker.join().unwrap();
    }

    #[test]
    fn a_bad_client_does_not_stop_the_server() {
        let name = name("bad-client");
        let server = Server::create_at(&name).unwrap();
        let worker = thread::spawn(move || {
            for _ in 0..3 {
                server.serve_one(|_| Err("ok".into())).unwrap();
            }
        });
        drop(Pipe::open(&name, FILE_GENERIC_READ | FILE_WRITE_DATA).unwrap());
        let garbage = Pipe::open(&name, FILE_GENERIC_READ | FILE_WRITE_DATA).unwrap();
        garbage.write_all(b"not json\n", 1000).unwrap();
        drop(garbage);
        assert_eq!(call_at(&name, &Request::Status).unwrap().unwrap_err(), "ok");
        worker.join().unwrap();
    }

    #[test]
    fn the_name_can_only_be_owned_once() {
        let name = name("single");
        let _server = Server::create_at(&name).unwrap();
        assert!(Server::create_at(&name).is_err());
    }

    #[test]
    fn a_missing_service_is_not_found() {
        let error = call_at(&name("missing"), &Request::Status).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_silent_peer_times_out() {
        let name = name("silent");
        let _server = Server::create_at(&name).unwrap();
        let client = Pipe::open(&name, FILE_GENERIC_READ | FILE_WRITE_DATA).unwrap();
        let error = client.read(&mut [0], 200).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
}
