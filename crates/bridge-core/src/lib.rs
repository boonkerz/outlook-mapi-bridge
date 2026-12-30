//! Application logic shared by every front end of the bridge (command line
//! today, the Simple MAPI provider DLL later): validate a request, write it as
//! an `.eml` draft, and hand the file to the mail program.
//!
//! The bridge never sends mail. Its last action is opening the draft; the user
//! reviews and sends it in Outlook.

mod log;
mod storage;

use std::fmt;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::time::SystemTime;

use eml_builder::{AddressError, Attachment, BuildError, Environment, Mailbox, Message};

pub use eml_builder::LineEnding;
pub use log::Logger;
pub use outlook_launcher::{
    attach_parent_console, eml_handler_name, find_new_outlook, show_error_dialog, LaunchError,
    Launched, Strategy,
};
pub use storage::{Storage, MAX_DRAFT_AGE};

/// A mail draft as requested by a caller, before validation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftRequest {
    /// Primary recipients. Each entry may hold several addresses separated by
    /// `;` (or `,`), each optionally in the form `Name <address>`.
    pub to: Vec<String>,
    /// Carbon-copy recipients, same format as `to`.
    pub cc: Vec<String>,
    /// Blind-carbon-copy recipients, same format as `to`.
    pub bcc: Vec<String>,
    /// Subject line.
    pub subject: String,
    /// Plain-text body.
    pub text_body: Option<String>,
    /// HTML body.
    pub html_body: Option<String>,
    /// Files to attach.
    pub attachments: Vec<AttachmentRequest>,
}

/// A file to attach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentRequest {
    /// The file on disk.
    pub path: PathBuf,
    /// Name to show in the mail instead of the file's own name.
    pub file_name: Option<String>,
}

/// Why a draft could not be created or opened.
#[derive(Debug)]
pub enum Error {
    /// A recipient is not a valid address.
    Address(AddressError),
    /// An attachment does not exist, is not a regular file, or is unreadable.
    Attachment {
        /// The attachment's path.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
    /// The draft file could not be created or written.
    Storage(io::Error),
    /// The system random number generator failed.
    Random,
    /// The mail program could not be started.
    Launch(LaunchError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(e) => e.fmt(f),
            Self::Attachment { path, reason } => {
                write!(f, "cannot attach {}: {reason}", path.display())
            }
            Self::Storage(e) => write!(f, "cannot write the draft file: {e}"),
            Self::Random => f.write_str("the system random number generator failed"),
            Self::Launch(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<AddressError> for Error {
    fn from(e: AddressError) -> Self {
        Self::Address(e)
    }
}

impl DraftRequest {
    /// Checks the request and converts it into a message.
    ///
    /// Fails on the first invalid recipient and on attachments that are not
    /// existing regular files.
    pub fn validate(&self) -> Result<Message, Error> {
        let mut attachments = Vec::with_capacity(self.attachments.len());
        for request in &self.attachments {
            let attachment_error = |reason: String| Error::Attachment {
                path: request.path.clone(),
                reason,
            };
            let metadata =
                std::fs::metadata(&request.path).map_err(|e| attachment_error(e.to_string()))?;
            if !metadata.is_file() {
                return Err(attachment_error("not a file".to_owned()));
            }
            attachments.push(Attachment {
                path: request.path.clone(),
                file_name: request.file_name.clone(),
            });
        }
        Ok(Message {
            to: parse_recipients(&self.to)?,
            cc: parse_recipients(&self.cc)?,
            bcc: parse_recipients(&self.bcc)?,
            subject: self.subject.clone(),
            text_body: self.text_body.clone(),
            html_body: self.html_body.clone(),
            attachments,
        })
    }
}

fn parse_recipients(entries: &[String]) -> Result<Vec<Mailbox>, AddressError> {
    let mut mailboxes = Vec::new();
    for entry in entries {
        for part in split_recipient_list(entry) {
            mailboxes.push(Mailbox::parse(part)?);
        }
    }
    Ok(mailboxes)
}

/// Splits `a@x; b@y` into its addresses. `;` always separates. `,` separates
/// only if every resulting piece contains an `@`, so that an unquoted
/// `Doe, Jane <jane@x>` stays in one piece.
fn split_recipient_list(entry: &str) -> Vec<&str> {
    let non_empty = |s: &&str| !s.trim().is_empty();
    entry
        .split(';')
        .flat_map(|piece| {
            let by_comma: Vec<&str> = piece.split(',').filter(non_empty).collect();
            if by_comma.len() > 1 && by_comma.iter().all(|p| p.contains('@')) {
                by_comma
            } else {
                vec![piece]
            }
        })
        .filter(non_empty)
        .collect()
}

/// Writes `message` as a new draft file in `storage` and returns its path.
pub fn write_draft_file(
    message: &Message,
    storage: &Storage,
    line_ending: LineEnding,
) -> Result<PathBuf, Error> {
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|_| Error::Random)?;
    let (dir_token, message_token) = random.split_at(16);
    let dir_token: &[u8; 16] = dir_token.try_into().map_err(|_| Error::Random)?;
    let env = Environment {
        unix_time: SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        random: message_token.try_into().map_err(|_| Error::Random)?,
        line_ending,
    };

    let path = storage.new_draft_path(dir_token).map_err(Error::Storage)?;
    let write = || -> Result<(), BuildError> {
        let mut out = BufWriter::new(File::create_new(&path)?);
        message.write_to(&mut out, &env)?;
        out.flush()?;
        Ok(())
    };
    match write() {
        Ok(()) => Ok(path),
        Err(error) => {
            storage.discard_draft(&path);
            Err(match error {
                BuildError::Attachment { path, source } => Error::Attachment {
                    path,
                    reason: source.to_string(),
                },
                BuildError::Output(e) => Error::Storage(e),
            })
        }
    }
}

/// Settings for [`open_draft`].
#[derive(Debug, Clone)]
pub struct Options {
    /// Where draft files are kept.
    pub storage: Storage,
    /// How the draft is handed to the mail program.
    pub strategy: Strategy,
    /// Line terminator of the generated file.
    pub line_ending: LineEnding,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            storage: Storage::for_current_user(),
            strategy: Strategy::default(),
            line_ending: LineEnding::default(),
        }
    }
}

/// Result of [`open_draft`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// The draft file that was written.
    pub file: PathBuf,
    /// The program it was handed to.
    pub launched: Launched,
}

/// The whole pipeline: remove old drafts, validate the request, write the
/// draft file and open it in the mail program.
///
/// The log receives counts, sizes and paths, never mail content.
pub fn open_draft(
    request: &DraftRequest,
    options: &Options,
    logger: &Logger,
) -> Result<Opened, Error> {
    let removed = options
        .storage
        .remove_stale_drafts(SystemTime::now(), MAX_DRAFT_AGE);
    logger.log(&format!("removed {removed} stale draft(s)"));

    let message = request.validate()?;
    logger.log(&format!(
        "request: {} to, {} cc, {} bcc, text body: {}, html body: {}, {} attachment(s)",
        message.to.len(),
        message.cc.len(),
        message.bcc.len(),
        message.text_body.is_some(),
        message.html_body.is_some(),
        message.attachments.len()
    ));

    let file = write_draft_file(&message, &options.storage, options.line_ending)?;
    let size = std::fs::metadata(&file).map_or(0, |m| m.len());
    logger.log(&format!("draft written: {} ({size} bytes)", file.display()));

    match outlook_launcher::open_eml(&file, options.strategy) {
        Ok(launched) => {
            logger.log(&format!("opened with {launched:?}"));
            Ok(Opened { file, launched })
        }
        Err(error) => {
            // Nothing will read the file, so do not leave it behind.
            options.storage.discard_draft(&file);
            logger.log(&format!("launch failed: {error}"));
            Err(Error::Launch(error))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipient_lists_are_split() {
        assert_eq!(split_recipient_list("a@x; b@y ;"), ["a@x", " b@y "]);
        assert_eq!(split_recipient_list("a@x,b@y"), ["a@x", "b@y"]);
        assert_eq!(
            split_recipient_list("Doe, Jane <jane@x>; b@y"),
            ["Doe, Jane <jane@x>", " b@y"]
        );
        assert!(split_recipient_list(" ; ").is_empty());
    }

    #[test]
    fn invalid_recipient_is_rejected() {
        let request = DraftRequest {
            to: vec!["ok@example.com; broken".into()],
            ..DraftRequest::default()
        };
        assert!(matches!(request.validate(), Err(Error::Address(_))));
    }

    #[test]
    fn missing_attachment_is_rejected() {
        let request = DraftRequest {
            attachments: vec![AttachmentRequest {
                path: "/definitely/not/here.pdf".into(),
                file_name: None,
            }],
            ..DraftRequest::default()
        };
        assert!(matches!(request.validate(), Err(Error::Attachment { .. })));
    }
}
