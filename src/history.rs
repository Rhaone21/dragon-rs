//! Temperature records over a long time: one line for every ten minutes, in a text file next to
//! the service.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use windows_sys::Win32::System::Time::{
    GetTimeZoneInformation, TIME_ZONE_INFORMATION,
};

use crate::sensors::Snapshot;

/// Minutes in one record.
pub const SLOT: u64 = 10;
pub const DAY: u64 = 24 * 60;
/// Older records are dropped when the service starts.
const KEEP_DAYS: u64 = 400;
/// `windows-sys` only has the meaning of this return value in its documentation.
const DAYLIGHT: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record {
    /// Start of the record, in minutes since 1970, UTC.
    pub minute: u64,
    pub cpu: u8,
    pub cpu_max: u8,
    /// Highest GPU temperature; `None` if the GPU slept all the time.
    pub gpu_max: Option<u8>,
    /// Average processor load in percent.
    pub load: u8,
}

impl Record {
    fn line(&self) -> String {
        let gpu = self.gpu_max.map_or(String::new(), |temp| temp.to_string());
        format!("{},{},{},{gpu},{}\n", self.minute, self.cpu, self.cpu_max, self.load)
    }

    /// `None` for a damaged line, such as the last one after a power cut.
    fn parse(line: &str) -> Option<Self> {
        let fields: Vec<&str> = line.trim().split(',').collect();
        let [minute, cpu, cpu_max, gpu_max, load] = fields[..] else { return None };
        Some(Self {
            minute: minute.parse().ok()?,
            cpu: cpu.parse().ok()?,
            cpu_max: cpu_max.parse().ok()?,
            gpu_max: if gpu_max.is_empty() { None } else { Some(gpu_max.parse().ok()?) },
            load: load.parse().ok()?,
        })
    }
}

/// Collects samples until their ten minutes are over.
#[derive(Default)]
pub struct Recorder {
    slot: u64,
    count: u32,
    cpu: u32,
    cpu_max: u8,
    gpu_max: Option<u8>,
    load: f64,
}

impl Recorder {
    /// Adds one sample. Returns the previous record when a new one begins.
    pub fn add(&mut self, minute: u64, snapshot: &Snapshot) -> Option<Record> {
        let slot = minute / SLOT;
        let done = if slot == self.slot { None } else { self.finish() };
        self.slot = slot;
        if let Some(cpu) = snapshot.cpu_temp {
            self.count += 1;
            self.cpu += u32::from(cpu);
            self.cpu_max = self.cpu_max.max(cpu);
            self.gpu_max = self.gpu_max.max(snapshot.gpu_temp);
            self.load += snapshot.cpu_load.unwrap_or(0.0);
        }
        done
    }

    /// The record so far, if there were any samples.
    pub fn finish(&mut self) -> Option<Record> {
        let done = std::mem::take(self);
        (done.count > 0).then(|| Record {
            minute: done.slot * SLOT,
            cpu: (done.cpu / done.count) as u8,
            cpu_max: done.cpu_max,
            gpu_max: done.gpu_max,
            load: (done.load / f64::from(done.count)).round() as u8,
        })
    }
}

/// The file of the installed service.
pub fn installed() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("ProgramFiles")?).join(r"dragon-rs\history.csv"))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() / 60)
}

pub fn append(path: &Path, record: &Record) -> io::Result<()> {
    OpenOptions::new().create(true).append(true).open(path)?.write_all(record.line().as_bytes())
}

pub fn load(path: &Path) -> Vec<Record> {
    fs::read_to_string(path).unwrap_or_default().lines().filter_map(Record::parse).collect()
}

/// Removes records that are too old.
pub fn trim(path: &Path, now: u64) -> io::Result<()> {
    let oldest = now.saturating_sub(KEEP_DAYS * DAY);
    let records = load(path);
    if records.iter().all(|record| record.minute >= oldest) {
        return Ok(());
    }
    let kept: String = records.iter().filter(|r| r.minute >= oldest).map(Record::line).collect();
    // Written beside it first, so that a power cut cannot empty the file.
    let new = path.with_extension("new");
    fs::write(&new, kept)?;
    fs::rename(new, path)
}

/// Minutes to add to UTC for the local time.
pub fn local_offset() -> i64 {
    let mut zone: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
    let season = unsafe { GetTimeZoneInformation(&mut zone) };
    let extra = if season == DAYLIGHT { zone.DaylightBias } else { zone.StandardBias };
    -i64::from(zone.Bias + extra)
}

/// One value per step, oldest first, with the step that holds `now` last. Steps without a record
/// are `None`. `step` is `SLOT` or `DAY`; days begin at the local midnight.
pub fn steps(records: &[Record], now: u64, offset: i64, step: u64, count: usize) -> Vec<Option<Record>> {
    let index = |minute: u64| minute.saturating_add_signed(offset) / step;
    let last = index(now);
    let mut groups = vec![Vec::new(); count];
    for record in records {
        let back = last.checked_sub(index(record.minute)).and_then(|back| usize::try_from(back).ok());
        if let Some(group) = back.and_then(|back| count.checked_sub(back + 1)) {
            groups[group].push(*record);
        }
    }
    groups.iter().map(|group| merge(group)).collect()
}

fn merge(group: &[Record]) -> Option<Record> {
    let first = group.first()?;
    let mean = |value: fn(&Record) -> u8| {
        (group.iter().map(|r| u32::from(value(r))).sum::<u32>() / group.len() as u32) as u8
    };
    Some(Record {
        minute: first.minute,
        cpu: mean(|r| r.cpu),
        cpu_max: group.iter().map(|r| r.cpu_max).max()?,
        gpu_max: group.iter().filter_map(|r| r.gpu_max).max(),
        load: mean(|r| r.load),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(cpu: u8, gpu: Option<u8>, load: f64) -> Snapshot {
        Snapshot { cpu_temp: Some(cpu), gpu_temp: gpu, cpu_load: Some(load), ..Snapshot::default() }
    }

    fn record(minute: u64, cpu: u8, cpu_max: u8) -> Record {
        Record { minute, cpu, cpu_max, gpu_max: None, load: 10 }
    }

    #[test]
    fn samples_become_one_record_every_ten_minutes() {
        let mut recorder = Recorder::default();
        assert_eq!(recorder.add(1000, &sample(60, None, 10.0)), None);
        assert_eq!(recorder.add(1004, &Snapshot::default()), None, "a failed reading does not count");
        assert_eq!(recorder.add(1009, &sample(80, Some(55), 50.0)), None);
        let done = recorder.add(1010, &sample(90, None, 100.0));
        assert_eq!(done, Some(Record { minute: 1000, cpu: 70, cpu_max: 80, gpu_max: Some(55), load: 30 }));
        assert_eq!(recorder.finish().unwrap().cpu_max, 90);
        assert_eq!(recorder.finish(), None);
    }

    #[test]
    fn the_file_survives_damage_and_drops_old_records() {
        let path = std::env::temp_dir().join(format!("dragon-history-{}.csv", std::process::id()));
        let _ = fs::remove_file(&path);
        let now = 1000 * DAY;
        let records = [record(DAY, 50, 60), Record { gpu_max: Some(70), ..record(now, 70, 90) }];
        for record in &records {
            append(&path, record).unwrap();
        }
        assert_eq!(load(&path), records);
        OpenOptions::new().append(true).open(&path).unwrap().write_all(b"1440,5").unwrap();
        assert_eq!(load(&path), records, "a cut line is skipped");
        trim(&path, now).unwrap();
        assert_eq!(load(&path), records[1..]);
        fs::remove_file(&path).unwrap();
        assert!(load(&path).is_empty());
    }

    #[test]
    fn days_follow_the_local_midnight() {
        // 23:50 and 00:00 local time at seven hours east of UTC.
        let midnight = 100 * DAY - 7 * 60;
        let records = [record(midnight - 10, 60, 70), record(midnight, 80, 90), record(midnight + 20, 60, 95)];
        let days = steps(&records, midnight + 60, 7 * 60, DAY, 3);
        assert_eq!(days[0], None);
        assert_eq!(days[1].unwrap().cpu_max, 70);
        assert_eq!((days[2].unwrap().cpu, days[2].unwrap().cpu_max), (70, 95));
        let slots = steps(&records, midnight + 20, 7 * 60, SLOT, 2);
        assert_eq!(slots.iter().map(Option::is_some).collect::<Vec<_>>(), [false, true]);
    }
}
