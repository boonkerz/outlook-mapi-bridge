//! The `unsafe` Windows API calls. Each wrapper is safe to call: all pointers
//! passed to Windows come from live, NUL-terminated buffers owned by the
//! wrapper for the duration of the call.

use std::path::Path;

use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::Shell::{
    AssocQueryStringW, ShellExecuteW, ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME,
};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, SW_SHOWNORMAL};

use crate::LaunchError;

pub(crate) fn shell_open(file: &Path) -> Result<(), LaunchError> {
    let file = HSTRING::from(file.as_os_str());
    // SAFETY: `file` and the literal are valid NUL-terminated UTF-16 strings
    // that outlive the call; the remaining arguments are documented as
    // optional and are null.
    let instance = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &file,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW reports success as a value greater than 32.
    let code = instance.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(LaunchError::ShellExecute(code))
    }
}

pub(crate) fn eml_handler_name() -> Option<String> {
    let mut buffer = [0u16; 260];
    let mut len = buffer.len() as u32;
    // SAFETY: `buffer` is writable for `len` UTF-16 units, and `len` is a
    // valid in/out pointer for the duration of the call.
    let result = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_FRIENDLYAPPNAME,
            w!(".eml"),
            PCWSTR::null(),
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut len,
        )
    };
    if result.is_err() {
        return None;
    }
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..end]))
}

pub(crate) fn attach_parent_console() -> bool {
    // SAFETY: AttachConsole takes no pointers and has no preconditions.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok()
}

pub(crate) fn show_error_dialog(title: &str, text: &str) {
    let title = HSTRING::from(title);
    let text = HSTRING::from(text);
    // SAFETY: both strings are valid NUL-terminated UTF-16 and outlive the
    // call; a null owner window is allowed.
    unsafe {
        MessageBoxW(None, &text, &title, MB_OK | MB_ICONERROR);
    }
}
