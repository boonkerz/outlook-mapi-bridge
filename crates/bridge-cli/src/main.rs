//! `outlook-bridge.exe`: creates a mail draft from command-line arguments and
//! opens it in the new Outlook. Works without any MAPI registration, so it can
//! be configured directly as the "send by e-mail" application of programs
//! such as ScanSnap Home.

// Built for the GUI subsystem so that no console window flashes up when
// another application starts the tool. Output still reaches a terminal,
// because `main` attaches to the parent's console.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod args;

use std::process::ExitCode;

use bridge_core::{Logger, Options, Storage};

const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;

fn main() -> ExitCode {
    let has_console = bridge_core::attach_parent_console();
    // Without a console (started from ScanSnap, Explorer, ...) a dialog is the
    // only way to tell the user that nothing will open.
    let fail = |code: u8, message: &str| {
        eprintln!("outlook-bridge: {message}");
        if !has_console {
            bridge_core::show_error_dialog("Outlook MAPI Bridge", message);
        }
        ExitCode::from(code)
    };

    let draft = match args::parse(std::env::args_os().skip(1)) {
        Ok(args::Command::Help) => {
            print!("{}", args::HELP);
            return ExitCode::SUCCESS;
        }
        Ok(args::Command::Version) => {
            println!("outlook-bridge {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Ok(args::Command::Draft(draft)) => draft,
        Err(message) => {
            return fail(
                EXIT_USAGE,
                &format!("{message}\nRun 'outlook-bridge --help' for usage."),
            );
        }
    };

    let storage = Storage::for_current_user();
    let logger = if draft.debug {
        Logger::enabled(&storage.log_file())
    } else {
        Logger::disabled()
    };
    logger.log(&format!(
        "outlook-bridge {} starting; new Outlook: {:?}; .eml handler: {:?}",
        env!("CARGO_PKG_VERSION"),
        bridge_core::find_new_outlook(),
        bridge_core::eml_handler_name()
    ));

    if draft.no_open {
        let written = draft.request.validate().and_then(|message| {
            bridge_core::write_draft_file(&message, &storage, draft.line_ending)
        });
        return match written {
            Ok(file) => {
                println!("{}", file.display());
                ExitCode::SUCCESS
            }
            Err(error) => fail(EXIT_FAILURE, &error.to_string()),
        };
    }

    let options = Options {
        storage,
        strategy: draft.strategy,
        line_ending: draft.line_ending,
    };
    match bridge_core::open_draft(&draft.request, &options, &logger) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => fail(EXIT_FAILURE, &error.to_string()),
    }
}
