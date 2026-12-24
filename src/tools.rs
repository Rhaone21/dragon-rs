//! Memory release and disk cleanup. Both act with the rights of the calling program.

use std::{
    fs, io,
    mem::size_of,
    path::{Path, PathBuf},
    ptr,
    time::{Duration, SystemTime},
};

use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{
        ProcessStatus::{EmptyWorkingSet, EnumProcesses},
        Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA},
    },
    UI::Shell::{
        SHEmptyRecycleBinW, SHQueryRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI,
        SHERB_NOSOUND, SHQUERYRBINFO,
    },
};

use crate::system;

/// Newer files may still be in use by a running program or an unfinished installation.
const MIN_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Moves unused memory of all accessible programs to the standby list and returns the bytes gained.
/// Programs read back what they need, so the gain shrinks again over time.
pub fn free_memory() -> io::Result<u64> {
    let before = system::memory().ok_or_else(io::Error::last_os_error)?;
    let mut ids = vec![0u32; 8192];
    let mut bytes = 0;
    let size = (ids.len() * size_of::<u32>()) as u32;
    if unsafe { EnumProcesses(ids.as_mut_ptr(), size, &mut bytes) } == 0 {
        return Err(io::Error::last_os_error());
    }
    ids.truncate(bytes as usize / size_of::<u32>());
    for id in ids {
        trim(id);
    }
    let after = system::memory().ok_or_else(io::Error::last_os_error)?;
    Ok(before.used.saturating_sub(after.used))
}

/// Programs of other users and protected ones refuse access and are skipped.
fn trim(process: u32) -> bool {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, 0, process) };
    if handle.is_null() {
        return false;
    }
    let done = unsafe { EmptyWorkingSet(handle) } != 0;
    unsafe { CloseHandle(handle) };
    done
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Junk {
    TempFiles,
    CrashDumps,
    RecycleBin,
}

impl Junk {
    pub const ALL: [Self; 3] = [Self::TempFiles, Self::CrashDumps, Self::RecycleBin];

    fn folder(self) -> Option<PathBuf> {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        // Built from LOCALAPPDATA, because TEMP can point to a folder that holds other data.
        match self {
            Self::TempFiles => Some(local.join("Temp")),
            Self::CrashDumps => Some(local.join("CrashDumps")),
            Self::RecycleBin => None,
        }
    }

    /// Bytes that `clean` would remove.
    pub fn size(self) -> u64 {
        match self.folder() {
            Some(folder) => sweep(&folder, cutoff(), false),
            None => recycle_bin_size(),
        }
    }

    /// Deletes permanently and returns the bytes removed. Files in use are skipped.
    pub fn clean(self) -> u64 {
        match self.folder() {
            Some(folder) => sweep(&folder, cutoff(), true),
            None => {
                let before = recycle_bin_size();
                let flags = SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND;
                unsafe { SHEmptyRecycleBinW(ptr::null_mut(), ptr::null(), flags) };
                before.saturating_sub(recycle_bin_size())
            }
        }
    }
}

fn cutoff() -> SystemTime {
    SystemTime::now() - MIN_AGE
}

/// Adds up, and optionally deletes, the files below `folder` that are older than `cutoff`.
/// Links and junctions are never followed or removed, and `folder` itself stays.
fn sweep(folder: &Path, cutoff: SystemTime, delete: bool) -> u64 {
    let Ok(entries) = fs::read_dir(folder) else { return 0 };
    let mut total = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else { continue };
        if metadata.is_symlink() {
            continue;
        }
        // An unpacked file keeps an old modification date, so its creation date counts too.
        let old = [metadata.modified(), metadata.created()]
            .into_iter()
            .all(|time| time.is_ok_and(|time| time < cutoff));
        if metadata.is_dir() {
            total += sweep(&path, cutoff, delete);
            if delete && old {
                // Fails unless the folder is empty, which is what we want.
                let _ = fs::remove_dir(&path);
            }
        } else if old && (!delete || fs::remove_file(&path).is_ok()) {
            total += metadata.len();
        }
    }
    total
}

fn recycle_bin_size() -> u64 {
    let mut info: SHQUERYRBINFO = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHQUERYRBINFO>() as u32;
    let result = unsafe { SHQueryRecycleBinW(ptr::null(), &mut info) };
    if result == 0 { u64::try_from(info.i64Size).unwrap_or(0) } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// A new folder that is removed again at the end of the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("dragon-rs-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn new_files_are_kept() {
        let folder = Folder::new("new");
        fs::write(folder.0.join("a"), [0; 100]).unwrap();
        assert_eq!(sweep(&folder.0, cutoff(), true), 0);
        assert!(folder.0.join("a").exists());
    }

    #[test]
    fn old_files_are_counted_then_deleted() {
        let folder = Folder::new("old");
        fs::create_dir(folder.0.join("sub")).unwrap();
        fs::write(folder.0.join("a"), [0; 100]).unwrap();
        fs::write(folder.0.join("sub").join("b"), [0; 50]).unwrap();
        let future = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(sweep(&folder.0, future, false), 150);
        assert!(folder.0.join("a").exists());
        assert_eq!(sweep(&folder.0, future, true), 150);
        assert!(folder.0.exists());
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 0);
    }

    #[test]
    fn junctions_are_not_followed() {
        let outside = Folder::new("outside");
        let folder = Folder::new("junction");
        fs::write(outside.0.join("keep"), [0; 10]).unwrap();
        let link = folder.0.join("link");
        let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&outside.0).output();
        assert!(made.unwrap().status.success());
        let future = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(sweep(&folder.0, future, true), 0);
        assert!(outside.0.join("keep").exists());
        fs::remove_dir(&link).unwrap();
    }

    #[test]
    fn trimming_works_for_the_own_process_and_skips_protected_ones() {
        assert!(trim(std::process::id()));
        assert!(!trim(4));
    }
}
