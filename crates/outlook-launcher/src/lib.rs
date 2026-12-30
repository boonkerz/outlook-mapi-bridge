//! Windows integration for the bridge: finding the new Outlook, handing it an
//! `.eml` file, and the two bits of user interface a windowless program needs
//! (attaching to the parent console and showing an error dialog).
//!
//! All Windows API calls of the command-line tool live in this crate. On other
//! platforms the crate compiles to stubs that report
//! [`LaunchError::Unsupported`], so the rest of the workspace can be built and
//! tested anywhere.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

#[cfg(windows)]
mod windows_impl;

/// How to open the generated `.eml` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Strategy {
    /// Start the new Outlook directly if it is installed, otherwise fall back
    /// to the file association.
    #[default]
    Auto,
    /// Start the new Outlook (`olk.exe`) directly; fail if it is not installed.
    NewOutlook,
    /// Open the file with whatever program is registered for `.eml`.
    FileAssociation,
}

/// What was started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launched {
    /// The new Outlook, through the given executable.
    NewOutlook(PathBuf),
    /// The program registered for `.eml` files.
    FileAssociation,
}

/// Why the file could not be opened.
#[derive(Debug)]
pub enum LaunchError {
    /// Not running on Windows.
    Unsupported,
    /// [`Strategy::NewOutlook`] was requested but `olk.exe` was not found.
    NewOutlookNotFound,
    /// Starting `olk.exe` failed.
    Spawn(io::Error),
    /// `ShellExecuteW` failed with the given code (a value of 32 or less; 31
    /// means that no program is associated with `.eml`).
    ShellExecute(isize),
}

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("opening mail drafts is only supported on Windows"),
            Self::NewOutlookNotFound => {
                f.write_str("the new Outlook (olk.exe) was not found for this user")
            }
            Self::Spawn(e) => write!(f, "could not start the new Outlook: {e}"),
            Self::ShellExecute(31) => f.write_str("no program is associated with .eml files"),
            Self::ShellExecute(code) => {
                write!(f, "Windows could not open the .eml file (code {code})")
            }
        }
    }
}

impl std::error::Error for LaunchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn(e) => Some(e),
            _ => None,
        }
    }
}

/// Returns the path of the new Outlook's launcher for the current user.
///
/// The new Outlook is an MSIX package (`Microsoft.OutlookForWindows`). Its
/// executable lives under the access-restricted `WindowsApps` program
/// directory and cannot be started from there; the supported entry point is
/// the per-user app execution alias
/// `%LOCALAPPDATA%\Microsoft\WindowsApps\olk.exe`.
pub fn find_new_outlook() -> Option<PathBuf> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")?;
    let alias = Path::new(&local_app_data)
        .join("Microsoft")
        .join("WindowsApps")
        .join("olk.exe");
    // The alias is a reparse point that `Path::exists` cannot follow, so only
    // ask whether the directory entry itself is there.
    alias.symlink_metadata().is_ok().then_some(alias)
}

/// Opens `eml` according to `strategy`. Returns as soon as the mail program
/// has been started; it does not wait for it.
pub fn open_eml(eml: &Path, strategy: Strategy) -> Result<Launched, LaunchError> {
    if !cfg!(windows) {
        return Err(LaunchError::Unsupported);
    }
    let new_outlook = match strategy {
        Strategy::FileAssociation => None,
        Strategy::NewOutlook => Some(find_new_outlook().ok_or(LaunchError::NewOutlookNotFound)?),
        Strategy::Auto => find_new_outlook(),
    };
    match new_outlook {
        Some(olk) => {
            // The path is passed as a single argument; std quotes it, and no
            // shell is involved.
            std::process::Command::new(&olk)
                .arg(eml)
                .spawn()
                .map_err(LaunchError::Spawn)?;
            Ok(Launched::NewOutlook(olk))
        }
        None => {
            shell_open(eml)?;
            Ok(Launched::FileAssociation)
        }
    }
}

#[cfg(windows)]
use windows_impl::shell_open;

#[cfg(not(windows))]
fn shell_open(_file: &Path) -> Result<(), LaunchError> {
    Err(LaunchError::Unsupported)
}

/// Display name of the program registered for `.eml` files, for diagnostics.
pub fn eml_handler_name() -> Option<String> {
    #[cfg(windows)]
    {
        windows_impl::eml_handler_name()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Connects standard output and error to the console of the parent process,
/// if there is one. A program built for the Windows GUI subsystem has no
/// console of its own; this makes `--help` and error messages visible when it
/// is started from a terminal, without a console window flashing up when it is
/// started by another application. Returns whether a console is attached.
pub fn attach_parent_console() -> bool {
    #[cfg(windows)]
    {
        windows_impl::attach_parent_console()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Shows a modal error dialog. Does nothing on platforms other than Windows.
pub fn show_error_dialog(title: &str, text: &str) {
    #[cfg(windows)]
    windows_impl::show_error_dialog(title, text);
    #[cfg(not(windows))]
    let _ = (title, text);
}
