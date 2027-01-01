//! Programs to choose from for the game profile.

use std::path::Path;

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    System::Registry::HKEY_CURRENT_USER,
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
    },
};

use crate::{processes, registry};

/// Where Windows notes the games that it has seen, for the Game Bar.
const STORE: &str = r"System\GameConfigStore\Children";

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// File name in lower case, as the service compares it.
    pub program: String,
    pub path: String,
}

/// Games that Windows has noted and that still exist, and other programs with an open window.
pub fn candidates() -> Vec<Candidate> {
    let noted = registry::children(HKEY_CURRENT_USER, STORE)
        .into_iter()
        .filter_map(|key| registry::text(HKEY_CURRENT_USER, &key, "MatchedExeFullPath"))
        .filter(|path| Path::new(path).is_file());
    let own = std::process::id();
    let open = with_window().into_iter().filter(|id| *id != own).filter_map(processes::path);
    let mut list: Vec<Candidate> = noted
        .chain(open.filter(|path| !belongs_to_windows(path)))
        .filter_map(|path| {
            let program = Path::new(&path).file_name()?.to_string_lossy().to_lowercase();
            Some(Candidate { program, path })
        })
        .collect();
    list.sort_by(|a, b| a.program.cmp(&b.program));
    list.dedup_by(|a, b| a.program == b.program);
    list
}

/// Parts of Windows such as the Explorer run all the time, so the game profile would never end.
fn belongs_to_windows(path: &str) -> bool {
    let Ok(windows) = std::env::var("SystemRoot") else { return false };
    path.to_lowercase().starts_with(&format!("{}\\", windows.to_lowercase()))
}

/// Process numbers that own a visible window with a title.
fn with_window() -> Vec<u32> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> i32 {
        unsafe {
            if IsWindowVisible(window) != 0 && GetWindowTextLengthW(window) > 0 {
                let mut id = 0;
                GetWindowThreadProcessId(window, &mut id);
                (*(list as *mut Vec<u32>)).push(id);
            }
        }
        1
    }
    let mut list: Vec<u32> = Vec::new();
    unsafe { EnumWindows(Some(add), (&raw mut list) as LPARAM) };
    list
}

/// A readable name: without the extension and the suffix of Unreal Engine.
pub fn title(program: &str) -> &str {
    let name = program.strip_suffix(".exe").unwrap_or(program);
    name.strip_suffix("-win64-shipping").unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_short() {
        assert_eq!(title("sandfall-win64-shipping.exe"), "sandfall");
        assert_eq!(title("rdr2.exe"), "rdr2");
    }

    #[test]
    fn parts_of_windows_are_no_games() {
        let windows = std::env::var("SystemRoot").unwrap();
        assert!(belongs_to_windows(&format!("{}\\explorer.exe", windows.to_uppercase())));
        assert!(!belongs_to_windows(r"D:\Windows Games\game.exe"));
        assert!(candidates().iter().all(|candidate| candidate.program != "explorer.exe"));
    }

    #[test]
    fn candidates_are_unique_programs() {
        let list = candidates();
        println!("{} candidates", list.len());
        assert!(list.windows(2).all(|pair| pair[0].program < pair[1].program));
        assert!(list.iter().all(|c| c.program == c.program.to_lowercase() && !c.program.contains('\\')));
    }
}
