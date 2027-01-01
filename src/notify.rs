//! Windows notifications, through a tray icon that exists only while the message is shown.

use std::{mem::size_of, ptr, thread, time::Duration};

use windows_sys::Win32::UI::{
    Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE,
        NOTIFYICONDATAW,
    },
    WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, LoadIconW, HWND_MESSAGE, IDI_WARNING,
    },
};

/// Windows removes the message together with its icon.
const SHOWN: Duration = Duration::from_secs(12);

pub fn warn(title: &str, text: &str) {
    let (title, text) = (title.to_string(), text.to_string());
    thread::spawn(move || show(&title, &text));
}

fn show(title: &str, text: &str) {
    unsafe {
        let class = super::ui::wide("STATIC");
        // Every tray icon needs an owner; nobody reads its messages.
        let owner = CreateWindowExW(
            0, class.as_ptr(), ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, ptr::null_mut(), ptr::null_mut(), ptr::null(),
        );
        if owner.is_null() {
            return;
        }
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = owner;
        data.uFlags = NIF_ICON | NIF_INFO | NIF_TIP;
        data.hIcon = LoadIconW(ptr::null_mut(), IDI_WARNING);
        data.dwInfoFlags = NIIF_WARNING;
        copy(&mut data.szTip, "Dragon RS");
        copy(&mut data.szInfoTitle, title);
        copy(&mut data.szInfo, text);
        if Shell_NotifyIconW(NIM_ADD, &data) != 0 {
            thread::sleep(SHOWN);
            Shell_NotifyIconW(NIM_DELETE, &data);
        }
        DestroyWindow(owner);
    }
}

/// Cuts a text that is too long and always leaves the closing zero.
fn copy(target: &mut [u16], text: &str) {
    let room = target.len() - 1;
    for (slot, unit) in target[..room].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
}
