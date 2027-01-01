//! Running programs: their names and the processor time they used.

use std::{collections::HashMap, mem::size_of};

use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub id: u32,
    /// File name in lower case, such as `game.exe`.
    pub name: String,
}

/// Processor time per process, in units of 100 ns.
pub type Times = HashMap<(u32, String), u64>;

pub fn running() -> Vec<Process> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut processes = Vec::new();
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        let end = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase();
        // Process 0 stands for the idle time.
        if entry.th32ProcessID != 0 {
            processes.push(Process { id: entry.th32ProcessID, name });
        }
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    unsafe { CloseHandle(snapshot) };
    processes
}

pub fn times() -> Times {
    running().into_iter().filter_map(|p| Some(((p.id, p.name), time(p.id)?))).collect()
}

fn time(id: u32) -> Option<u64> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
    if handle.is_null() {
        return None;
    }
    let mut times: [FILETIME; 4] = unsafe { std::mem::zeroed() };
    let [created, ended, kernel, user] = &mut times;
    let ok = unsafe { GetProcessTimes(handle, created, ended, kernel, user) };
    unsafe { CloseHandle(handle) };
    let ticks = |time: &FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    (ok != 0).then(|| ticks(&times[2]) + ticks(&times[3]))
}

/// Full path of the program of a process.
pub fn path(id: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
    if handle.is_null() {
        return None;
    }
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut length)
    };
    unsafe { CloseHandle(handle) };
    (ok != 0).then(|| String::from_utf16_lossy(&buffer[..length as usize]))
}

/// The program that used most of the processor time between two readings, and its share of the
/// time that all programs used, in percent. Processes with the same name count as one program.
pub fn busiest(before: &Times, after: &Times) -> Option<(String, u8)> {
    let mut used: HashMap<&str, u64> = HashMap::new();
    for (process, time) in after {
        // A process that started in between used all of its time in between.
        let spent = time.saturating_sub(before.get(process).copied().unwrap_or(0));
        *used.entry(&process.1).or_default() += spent;
    }
    let total: u64 = used.values().sum();
    let (name, most) = used.into_iter().max_by_key(|(_, time)| *time)?;
    (most > 0).then(|| (name.to_string(), (most * 100 / total) as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_test_is_running_and_uses_time() {
        let id = std::process::id();
        let process = running().into_iter().find(|process| process.id == id).unwrap();
        assert!(process.name.ends_with(".exe"), "{}", process.name);
        assert!(times().contains_key(&(id, process.name)));
    }

    #[test]
    fn the_busiest_program_is_counted_over_all_its_processes() {
        let times = |list: &[(u32, &str, u64)]| -> Times {
            list.iter().map(|(id, name, time)| ((*id, name.to_string()), *time)).collect()
        };
        let before = times(&[(1, "old.exe", 9000), (2, "web.exe", 100), (3, "web.exe", 100)]);
        let after = times(&[(1, "old.exe", 9040), (2, "web.exe", 130), (3, "web.exe", 125), (4, "web.exe", 5)]);
        assert_eq!(busiest(&before, &after), Some(("web.exe".into(), 60)));
        assert_eq!(busiest(&after, &after), None);
    }
}
