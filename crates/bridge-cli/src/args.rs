//! Command-line parsing. Hand-written to keep the binary free of dependencies;
//! the grammar is small.

use std::ffi::OsString;
use std::path::PathBuf;

use bridge_core::{AttachmentRequest, DraftRequest, LineEnding, Strategy};

/// Text printed by `--help`.
pub const HELP: &str = "\
outlook-bridge - opens a new mail draft with attachments in the new Outlook

USAGE:
    outlook-bridge [OPTIONS] [FILE]...

Every FILE is attached to the draft. Nothing is sent: Outlook opens the draft
and you review and send it yourself.

OPTIONS:
    --to <ADDR>          Recipient; repeatable, or several separated by ';'
    --cc <ADDR>          Copy recipient (same format as --to)
    --bcc <ADDR>         Blind copy recipient (same format as --to)
    --subject <TEXT>     Subject line
    --body <TEXT>        Plain-text message body
    --body-html <HTML>   HTML message body (may be combined with --body)
    --attach <FILE>      File to attach; repeatable (same as a positional FILE)
    --open-with <HOW>    auto (default): new Outlook if installed, otherwise
                         the program registered for .eml files
                         outlook: new Outlook (olk.exe) only
                         association: the program registered for .eml files
    --line-ending <EOL>  crlf (default) or lf; for compatibility testing
    --no-open            Only write the .eml file and print its path
    --debug              Print diagnostics and append them to the log file
    --version            Print the version
    --help               Print this help

An address is 'user@example.com' or 'Name <user@example.com>'.

EXAMPLE:
    outlook-bridge --to office@example.com --subject \"Scan\" C:\\Scans\\Doc.pdf
";

/// What the user asked for.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// Print [`HELP`].
    Help,
    /// Print the version.
    Version,
    /// Create a draft.
    Draft(Box<DraftArgs>),
}

/// Arguments of the draft command.
#[derive(Debug, PartialEq, Eq)]
pub struct DraftArgs {
    pub request: DraftRequest,
    pub strategy: Strategy,
    pub line_ending: LineEnding,
    pub no_open: bool,
    pub debug: bool,
}

/// Parses the arguments after the program name.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut request = DraftRequest::default();
    let mut strategy = Strategy::default();
    let mut line_ending = LineEnding::default();
    let mut no_open = false;
    let mut debug = false;
    let mut options_ended = false;

    let attachment = |path: OsString| AttachmentRequest {
        path: PathBuf::from(path),
        file_name: None,
    };

    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        // Anything that is not valid Unicode cannot be an option name, so it
        // is a file path. Paths are kept as OsString throughout.
        let text = match arg.to_str() {
            Some(text) if !options_ended && text.starts_with("--") => text.to_owned(),
            _ => {
                request.attachments.push(attachment(arg));
                continue;
            }
        };
        if text == "--" {
            options_ended = true;
            continue;
        }
        let (name, inline_value) = match text.split_once('=') {
            Some((name, value)) => (name, Some(OsString::from(value))),
            None => (text.as_str(), None),
        };

        let is_flag = matches!(name, "--help" | "--version" | "--debug" | "--no-open");
        if is_flag {
            if inline_value.is_some() {
                return Err(format!("option {name} does not take a value"));
            }
            match name {
                "--help" => return Ok(Command::Help),
                "--version" => return Ok(Command::Version),
                "--debug" => debug = true,
                _ => no_open = true,
            }
            continue;
        }

        let known = matches!(
            name,
            "--to"
                | "--cc"
                | "--bcc"
                | "--subject"
                | "--body"
                | "--body-html"
                | "--attach"
                | "--open-with"
                | "--line-ending"
        );
        if !known {
            return Err(format!("unknown option {name}"));
        }
        let value = inline_value
            .or_else(|| args.next())
            .ok_or_else(|| format!("option {name} needs a value"))?;
        if name == "--attach" {
            request.attachments.push(attachment(value));
            continue;
        }
        let value = value
            .into_string()
            .map_err(|_| format!("the value of {name} is not valid Unicode"))?;
        match name {
            "--to" => request.to.push(value),
            "--cc" => request.cc.push(value),
            "--bcc" => request.bcc.push(value),
            "--subject" => request.subject = value,
            "--body" => request.text_body = Some(value),
            "--body-html" => request.html_body = Some(value),
            "--open-with" => {
                strategy = match value.as_str() {
                    "auto" => Strategy::Auto,
                    "outlook" => Strategy::NewOutlook,
                    "association" => Strategy::FileAssociation,
                    other => return Err(format!("unknown value for --open-with: {other}")),
                }
            }
            _ => {
                line_ending = match value.as_str() {
                    "crlf" => LineEnding::CrLf,
                    "lf" => LineEnding::Lf,
                    other => return Err(format!("unknown value for --line-ending: {other}")),
                }
            }
        }
    }

    Ok(Command::Draft(Box::new(DraftArgs {
        request,
        strategy,
        line_ending,
        no_open,
        debug,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(OsString::from))
    }

    fn draft(args: &[&str]) -> DraftArgs {
        match parse_str(args) {
            Ok(Command::Draft(d)) => *d,
            other => panic!("expected a draft, got {other:?}"),
        }
    }

    #[test]
    fn positional_arguments_are_attachments() {
        let d = draft(&["C:\\Scans\\a.pdf", "--attach", "b.pdf", "c d.pdf"]);
        let paths: Vec<_> = d
            .request
            .attachments
            .iter()
            .map(|a| a.path.to_str().unwrap())
            .collect();
        assert_eq!(paths, ["C:\\Scans\\a.pdf", "b.pdf", "c d.pdf"]);
    }

    #[test]
    fn options_with_separate_and_inline_values() {
        let d = draft(&[
            "--to",
            "a@x",
            "--to=b@y",
            "--cc",
            "c@z",
            "--subject=Hi = there",
            "--body",
            "--not-an-option",
            "--open-with",
            "association",
            "--debug",
        ]);
        assert_eq!(d.request.to, ["a@x", "b@y"]);
        assert_eq!(d.request.cc, ["c@z"]);
        assert_eq!(d.request.subject, "Hi = there");
        assert_eq!(d.request.text_body.as_deref(), Some("--not-an-option"));
        assert_eq!(d.strategy, Strategy::FileAssociation);
        assert!(d.debug && !d.no_open);
    }

    #[test]
    fn double_dash_ends_options() {
        let d = draft(&["--", "--help"]);
        assert_eq!(d.request.attachments[0].path, PathBuf::from("--help"));
    }

    #[test]
    fn help_version_and_errors() {
        assert_eq!(parse_str(&["x.pdf", "--help"]), Ok(Command::Help));
        assert_eq!(parse_str(&["--version"]), Ok(Command::Version));
        assert!(parse_str(&["--frobnicate"]).is_err());
        assert!(parse_str(&["--to"]).is_err());
        assert!(parse_str(&["--debug=1"]).is_err());
        assert!(parse_str(&["--open-with", "thunderbird"]).is_err());
    }
}
