//! Diagnostics in socat's format:
//! `2026/12/15 10:00:00 socat-rs[1234] N message`.

use std::fs::File;
use std::io::Write;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const PROG: &str = "socat-rs";

/// Message severities, lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Notice,
    Warn,
    Error,
    Fatal,
}

impl Level {
    pub fn letter(self) -> char {
        match self {
            Level::Debug => 'D',
            Level::Info => 'I',
            Level::Notice => 'N',
            Level::Warn => 'W',
            Level::Error => 'E',
            Level::Fatal => 'F',
        }
    }
}

struct State {
    min: Level,
    file: Option<File>,
}

static STATE: Mutex<State> = Mutex::new(State {
    min: Level::Warn,
    file: None,
});

/// Sets the lowest level printed and where messages go (stderr if `file`
/// is `None`).
pub fn init(min: Level, file: Option<File>) {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    s.min = min;
    s.file = file;
}

/// Whether messages of `level` are printed.
pub fn enabled(level: Level) -> bool {
    level >= STATE.lock().unwrap_or_else(|e| e.into_inner()).min
}

/// Prints one message if its level is enabled.
pub fn msg(level: Level, text: &str) {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if level < s.min {
        return;
    }
    let (date, _) = now();
    let line = format!(
        "{date} {PROG}[{}] {} {text}\n",
        std::process::id(),
        level.letter()
    );
    match s.file.as_mut() {
        Some(f) => {
            let _ = f.write_all(line.as_bytes());
        }
        None => {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
    }
}

/// Local time as `YYYY/MM/DD HH:MM:SS`, and the microseconds.
pub fn now() -> (String, u32) {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    (local(d.as_secs()), d.subsec_micros())
}

// libc marks time_t deprecated on musl only because its width changes;
// the value here fits either way.
#[allow(deprecated)]
fn local(secs: u64) -> String {
    let secs = secs as libc::time_t;
    // SAFETY: localtime_r writes only to the tm passed in.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm) };
    format!(
        "{:04}/{:02}/{:02} {:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

#[macro_export]
macro_rules! notice {
    ($($t:tt)*) => { $crate::log::msg($crate::log::Level::Notice, &format!($($t)*)) };
}

#[macro_export]
macro_rules! info {
    ($($t:tt)*) => { $crate::log::msg($crate::log::Level::Info, &format!($($t)*)) };
}

#[macro_export]
macro_rules! warning {
    ($($t:tt)*) => { $crate::log::msg($crate::log::Level::Warn, &format!($($t)*)) };
}

#[macro_export]
macro_rules! error {
    ($($t:tt)*) => { $crate::log::msg($crate::log::Level::Error, &format!($($t)*)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters() {
        let all = [
            Level::Debug,
            Level::Info,
            Level::Notice,
            Level::Warn,
            Level::Error,
            Level::Fatal,
        ];
        let s: String = all.iter().map(|l| l.letter()).collect();
        assert_eq!(s, "DINWEF");
        assert!(Level::Notice < Level::Warn);
    }

    #[test]
    fn date_format() {
        let (d, us) = now();
        assert_eq!(d.len(), 19);
        assert_eq!(&d[4..5], "/");
        assert_eq!(&d[13..14], ":");
        assert!(us < 1_000_000);
    }
}
