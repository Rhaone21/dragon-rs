//! Read-only access to the few registry values that Windows offers nowhere else.

use std::ptr;

use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, KEY_READ, RRF_RT_REG_QWORD,
    RRF_RT_REG_SZ,
};

use crate::pipe_io::wide;

/// The paths of the keys below `path`.
pub fn children(root: HKEY, path: &str) -> Vec<String> {
    let mut key: HKEY = ptr::null_mut();
    if unsafe { RegOpenKeyExW(root, wide(path).as_ptr(), 0, KEY_READ, &mut key) } != 0 {
        return Vec::new();
    }
    let mut names = Vec::new();
    for index in 0.. {
        // Key names have at most 255 characters.
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        let null = ptr::null_mut::<u16>;
        let result = unsafe {
            RegEnumKeyExW(key, index, name.as_mut_ptr(), &mut length, ptr::null(), null(), ptr::null_mut(), ptr::null_mut())
        };
        if result != 0 {
            break;
        }
        names.push(format!("{path}\\{}", String::from_utf16_lossy(&name[..length as usize])));
    }
    unsafe { RegCloseKey(key) };
    names
}

pub fn text(root: HKEY, path: &str, name: &str) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let result = unsafe {
        RegGetValueW(
            root,
            wide(path).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let end = buffer.iter().position(|unit| *unit == 0)?;
    (result == 0).then(|| String::from_utf16_lossy(&buffer[..end]))
}

pub fn number(root: HKEY, path: &str, name: &str) -> Option<u64> {
    let mut value = 0u64;
    let mut size = size_of::<u64>() as u32;
    let result = unsafe {
        RegGetValueW(
            root,
            wide(path).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_QWORD,
            ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    (result == 0).then_some(value)
}
