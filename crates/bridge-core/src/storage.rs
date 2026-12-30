//! Where draft files live and when they are deleted.
//!
//! Each draft gets its own directory with an unguessable name below
//! `<root>/drafts`. On Windows the root is inside `%LOCALAPPDATA%`, whose
//! access control list already restricts it to the current user, so the files
//! are not readable by other accounts.
//!
//! The bridge has no background process and cannot know when the mail program
//! has finished reading a file. Drafts are therefore removed by age: every
//! run deletes draft directories older than [`MAX_DRAFT_AGE`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Age after which a draft file is deleted by the next run.
pub const MAX_DRAFT_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// File name of the message inside its draft directory. Deliberately fixed, so
/// that neither subject nor recipients leak into the file system.
const DRAFT_FILE_NAME: &str = "message.eml";

/// The bridge's data directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Storage {
    root: PathBuf,
}

impl Storage {
    /// Uses `root` as data directory. It is created on demand.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The per-user default: `%LOCALAPPDATA%\OutlookMapiBridge` on Windows, a
    /// directory below the system temp directory elsewhere.
    pub fn for_current_user() -> Self {
        let base = std::env::var_os("LOCALAPPDATA")
            .filter(|v| cfg!(windows) && !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self::new(base.join("OutlookMapiBridge"))
    }

    /// The log file used by `--debug`.
    pub fn log_file(&self) -> PathBuf {
        self.root.join("logs").join("bridge.log")
    }

    fn drafts_dir(&self) -> PathBuf {
        self.root.join("drafts")
    }

    /// Creates a new, empty draft directory and returns the path the message
    /// should be written to. `token` must be unpredictable.
    pub fn new_draft_path(&self, token: &[u8; 16]) -> io::Result<PathBuf> {
        let name: String = token.iter().map(|b| format!("{b:02x}")).collect();
        let dir = self.drafts_dir().join(name);
        fs::create_dir_all(self.drafts_dir())?;
        // `create_dir` (not `_all`) fails if the directory already exists, so
        // a draft can never be written into a directory someone else prepared.
        fs::create_dir(&dir)?;
        Ok(dir.join(DRAFT_FILE_NAME))
    }

    /// Removes the directory of a draft that could not be completed.
    pub fn discard_draft(&self, draft_file: &Path) {
        if let Some(dir) = draft_file.parent() {
            if dir.parent() == Some(self.drafts_dir().as_path()) {
                let _ = fs::remove_dir_all(dir);
            }
        }
    }

    /// Deletes draft directories last modified more than `max_age` before
    /// `now`. Returns how many were removed. Errors are ignored: a file that
    /// is still open is simply retried on the next run.
    pub fn remove_stale_drafts(&self, now: SystemTime, max_age: Duration) -> usize {
        let Ok(entries) = fs::read_dir(self.drafts_dir()) else {
            return 0;
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            // Only touch what `new_draft_path` creates: real directories (not
            // links) named with 32 hex digits.
            let name = entry.file_name();
            let is_ours = name.len() == 32
                && name
                    .to_str()
                    .is_some_and(|n| n.bytes().all(|b| b.is_ascii_hexdigit()));
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let stale = metadata
                .modified()
                .ok()
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age > max_age);
            if is_ours && metadata.is_dir() && stale && fs::remove_dir_all(entry.path()).is_ok() {
                removed += 1;
            }
        }
        removed
    }
}
