//! Opt-in diagnostic log.
//!
//! Logging is off unless the user asks for it. Callers must only log metadata
//! (counts, sizes, paths, error texts); subjects, bodies and recipients do not
//! belong here.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::time::SystemTime;

/// Writes diagnostic lines to standard error and, if it could be opened, to a
/// log file. A disabled logger does nothing.
#[derive(Debug, Default)]
pub struct Logger {
    enabled: bool,
    file: Option<Mutex<File>>,
}

impl Logger {
    /// A logger that discards everything.
    pub fn disabled() -> Self {
        Self::default()
    }

    /// A logger that writes to standard error and appends to `file`. If the
    /// file cannot be opened, logging continues on standard error only.
    pub fn enabled(file: &Path) -> Self {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let file = OpenOptions::new().create(true).append(true).open(file).ok();
        Self {
            enabled: true,
            file: file.map(Mutex::new),
        }
    }

    /// Records one line.
    pub fn log(&self, message: &str) {
        if !self.enabled {
            return;
        }
        let seconds = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let line = format!("[{seconds}] [{}] {message}\n", std::process::id());
        // Failing to log must never fail the operation being logged.
        let _ = std::io::stderr().write_all(line.as_bytes());
        if let Some(file) = &self.file {
            if let Ok(mut file) = file.lock() {
                let _ = file.write_all(line.as_bytes());
            }
        }
    }
}
