//! Writes RFC 5322 / MIME messages (`.eml`) meant to be opened as an editable
//! draft by a mail client.
//!
//! The crate has no dependencies and performs no I/O beyond reading the
//! attachment files and writing to the supplied [`Write`]. It knows nothing
//! about Windows, MAPI or Outlook.
//!
//! # Injection safety
//!
//! Untrusted text reaches the output only in one of these forms:
//!
//! * addresses that passed [`Mailbox`] validation (no control characters,
//!   whitespace or separators),
//! * RFC 2047 / RFC 2231 encodings, which are pure ASCII without line breaks,
//! * Base64 bodies.
//!
//! Part boundaries are derived from 128 random bits and contain characters
//! that cannot occur in Base64, so no body or attachment can terminate a part.

mod address;
mod encode;
pub mod mime_types;

use std::fs::File;
use std::io::{self, Write};
use std::path::PathBuf;

pub use address::{AddressError, Mailbox};

/// Line terminator used in the generated file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineEnding {
    /// `\r\n`, as required by RFC 5322. The default.
    #[default]
    CrLf,
    /// `\n`. Not standard-conformant; exists only because some Outlook builds
    /// were reported to honour `X-Unsent` only with Unix line endings, and the
    /// feasibility tests need to compare both.
    Lf,
}

impl LineEnding {
    fn as_str(self) -> &'static str {
        match self {
            Self::CrLf => "\r\n",
            Self::Lf => "\n",
        }
    }
}

/// A file to attach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// File to read. It is opened when the message is written.
    pub path: PathBuf,
    /// Name shown to the recipient. Defaults to the file name of `path`.
    pub file_name: Option<String>,
}

impl Attachment {
    /// Attaches `path` under its own file name.
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            file_name: None,
        }
    }

    /// The name the attachment will carry in the message, sanitised.
    pub fn display_name(&self) -> String {
        let raw = match &self.file_name {
            Some(name) => name.clone(),
            None => self
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        sanitize_file_name(&raw)
    }
}

/// Content of a message. All fields are optional; an empty message is a blank
/// draft.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Message {
    /// Primary recipients.
    pub to: Vec<Mailbox>,
    /// Carbon-copy recipients.
    pub cc: Vec<Mailbox>,
    /// Blind-carbon-copy recipients.
    pub bcc: Vec<Mailbox>,
    /// Subject line. Control characters are replaced by spaces.
    pub subject: String,
    /// Plain-text body.
    pub text_body: Option<String>,
    /// HTML body. If both bodies are set they become `multipart/alternative`.
    pub html_body: Option<String>,
    /// Files to attach, in order.
    pub attachments: Vec<Attachment>,
}

/// Everything non-deterministic that goes into a message, supplied by the
/// caller so that this crate needs no clock or random source and its output is
/// reproducible in tests.
#[derive(Debug, Clone, Copy)]
pub struct Environment {
    /// Seconds since the Unix epoch, used for the `Date` header (as UTC).
    pub unix_time: u64,
    /// 16 unpredictable bytes, used for the `Message-ID` and MIME boundaries.
    pub random: [u8; 16],
    /// Line terminator.
    pub line_ending: LineEnding,
}

/// Failure while writing a message.
#[derive(Debug)]
pub enum BuildError {
    /// An attachment could not be opened or read.
    Attachment {
        /// The attachment's path.
        path: PathBuf,
        /// The underlying error.
        source: io::Error,
    },
    /// Writing to the output failed.
    Output(io::Error),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Attachment { path, source } => {
                write!(f, "cannot read attachment {}: {source}", path.display())
            }
            Self::Output(e) => write!(f, "cannot write message: {e}"),
        }
    }
}

impl std::error::Error for BuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Attachment { source, .. } | Self::Output(source) => Some(source),
        }
    }
}

impl From<io::Error> for BuildError {
    fn from(e: io::Error) -> Self {
        Self::Output(e)
    }
}

impl Message {
    /// Writes the message to `out` as an unsent draft (`X-Unsent: 1`).
    ///
    /// No `From` header is written: the mail client chooses the sending
    /// account. Attachments are streamed, so memory use is independent of
    /// their size.
    pub fn write_to<W: Write>(&self, out: &mut W, env: &Environment) -> Result<(), BuildError> {
        let eol = env.line_ending.as_str();
        let id = hex(&env.random);
        let mixed = format!("=_omb_mixed_{id}");
        let alternative = format!("=_omb_alt_{id}");

        // X-Unsent comes first: some Outlook builds were reported to look for
        // it only at the very top of the file.
        write!(out, "X-Unsent: 1{eol}")?;
        write!(out, "Date: {}{eol}", rfc5322_date(env.unix_time))?;
        write!(out, "Message-ID: <{id}@outlook-mapi-bridge.invalid>{eol}")?;
        for (field, list) in [("To", &self.to), ("Cc", &self.cc), ("Bcc", &self.bcc)] {
            if !list.is_empty() {
                let rendered: Vec<String> = list.iter().map(|m| m.to_header(eol)).collect();
                write!(out, "{field}: {}{eol}", rendered.join(&format!(",{eol} ")))?;
            }
        }
        let subject: String = self
            .subject
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        write!(
            out,
            "Subject: {}{eol}",
            encode::unstructured(subject.trim(), eol)
        )?;
        write!(out, "MIME-Version: 1.0{eol}")?;

        if self.attachments.is_empty() {
            self.write_body(out, eol, &alternative)?;
        } else {
            write!(
                out,
                "Content-Type: multipart/mixed;{eol} boundary=\"{mixed}\"{eol}{eol}"
            )?;
            write!(out, "--{mixed}{eol}")?;
            self.write_body(out, eol, &alternative)?;
            for attachment in &self.attachments {
                write!(out, "--{mixed}{eol}")?;
                write_attachment(out, attachment, eol)?;
            }
            write!(out, "--{mixed}--{eol}")?;
        }
        Ok(())
    }

    /// Writes the body entity (headers, blank line, content).
    fn write_body<W: Write>(&self, out: &mut W, eol: &str, boundary: &str) -> io::Result<()> {
        match (&self.text_body, &self.html_body) {
            (Some(text), Some(html)) => {
                write!(
                    out,
                    "Content-Type: multipart/alternative;{eol} boundary=\"{boundary}\"{eol}{eol}"
                )?;
                write!(out, "--{boundary}{eol}")?;
                write_text_part(out, "plain", text, eol)?;
                write!(out, "--{boundary}{eol}")?;
                write_text_part(out, "html", html, eol)?;
                write!(out, "--{boundary}--{eol}")
            }
            (None, Some(html)) => write_text_part(out, "html", html, eol),
            // An empty text part keeps the structure uniform and gives the
            // client a body to put its signature into.
            (text, None) => write_text_part(out, "plain", text.as_deref().unwrap_or(""), eol),
        }
    }
}

fn write_text_part<W: Write>(out: &mut W, subtype: &str, text: &str, eol: &str) -> io::Result<()> {
    write!(out, "Content-Type: text/{subtype}; charset=UTF-8{eol}")?;
    write!(out, "Content-Transfer-Encoding: base64{eol}{eol}")?;
    encode::base64_stream(canonical_newlines(text).as_bytes(), out, eol)
}

fn write_attachment<W: Write>(
    out: &mut W,
    attachment: &Attachment,
    eol: &str,
) -> Result<(), BuildError> {
    let attachment_error = |source| BuildError::Attachment {
        path: attachment.path.clone(),
        source,
    };
    // Open before writing any headers so a missing file fails cleanly.
    let file = File::open(&attachment.path).map_err(attachment_error)?;
    let name = attachment.display_name();
    let mime = mime_types::from_file_name(&name);

    // The name is given three ways, because clients differ in what they read:
    // RFC 2047 words in `name`/`filename` (what Outlook itself emits) and the
    // standard RFC 2231 `filename*`.
    let fold = format!("{eol} ");
    let words = encode::encoded_words(&name).join(&fold);
    write!(out, "Content-Type: {mime};{eol} name=\"{words}\"{eol}")?;
    write!(out, "Content-Transfer-Encoding: base64{eol}")?;
    write!(
        out,
        "Content-Disposition: attachment;{eol} filename=\"{words}\""
    )?;
    let chunks = encode::rfc2231_chunks(&name, 54);
    if let [single] = chunks.as_slice() {
        write!(out, ";{eol} filename*=UTF-8''{single}")?;
    } else {
        for (i, chunk) in chunks.iter().enumerate() {
            let charset = if i == 0 { "UTF-8''" } else { "" };
            write!(out, ";{eol} filename*{i}*={charset}{chunk}")?;
        }
    }
    write!(out, "{eol}{eol}")?;

    let mut failed_read = None;
    let reader = ReadErrorTap {
        inner: file,
        error: &mut failed_read,
    };
    let result = encode::base64_stream(reader, out, eol);
    match (result, failed_read) {
        (_, Some(read_error)) => Err(attachment_error(read_error)),
        (Err(write_error), None) => Err(BuildError::Output(write_error)),
        (Ok(()), None) => Ok(()),
    }
}

/// Remembers read errors, so that a failure in the copy loop can be attributed
/// to the attachment (input) rather than to the output file.
struct ReadErrorTap<'a, R> {
    inner: R,
    error: &'a mut Option<io::Error>,
}

impl<R: io::Read> io::Read for ReadErrorTap<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf).inspect_err(|e| {
            if e.kind() != io::ErrorKind::Interrupted {
                *self.error = Some(io::Error::new(e.kind(), e.to_string()));
            }
        })
    }
}

/// Reduces a file name to something safe to show and to save under: the last
/// path component, without control characters or characters that are invalid
/// in Windows file names.
pub fn sanitize_file_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .map(|c| {
            if c.is_control() || ":*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_owned();
    if cleaned.is_empty() {
        "attachment".to_owned()
    } else {
        cleaned
    }
}

/// Converts every CR, LF or CRLF into CRLF, the canonical form for text parts.
fn canonical_newlines(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 32);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\r\n");
            }
            '\n' => out.push_str("\r\n"),
            other => out.push(other),
        }
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Formats a Unix timestamp as an RFC 5322 date in UTC.
fn rfc5322_date(unix_time: u64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = unix_time / 86_400;
    let secs = unix_time % 86_400;
    // Civil-from-days (Howard Hinnant), restricted to dates from 1970 on.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{}, {:02} {} {} {:02}:{:02}:{:02} +0000",
        DAYS[(days % 7) as usize],
        day,
        MONTHS[(month - 1) as usize],
        year,
        secs / 3_600,
        secs % 3_600 / 60,
        secs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const ENV: Environment = Environment {
        unix_time: 1_798_660_800, // 2026-12-30 20:00:00 UTC
        random: [0x11; 16],
        line_ending: LineEnding::CrLf,
    };

    fn render(message: &Message, env: &Environment) -> String {
        let mut out = Vec::new();
        message.write_to(&mut out, env).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn dates() {
        assert_eq!(rfc5322_date(0), "Thu, 01 Jan 1970 00:00:00 +0000");
        assert_eq!(
            rfc5322_date(1_798_660_800),
            "Wed, 30 Dec 2026 20:00:00 +0000"
        );
        assert_eq!(
            rfc5322_date(1_709_210_096),
            "Thu, 29 Feb 2024 12:34:56 +0000"
        );
    }

    #[test]
    fn simple_message_starts_with_x_unsent_and_has_no_from() {
        let message = Message {
            to: vec![Mailbox::parse("a@example.com").unwrap()],
            subject: "Hello".into(),
            text_body: Some("Line 1\nLine 2".into()),
            ..Message::default()
        };
        let eml = render(&message, &ENV);
        assert!(eml.starts_with("X-Unsent: 1\r\nDate: Wed, 30 Dec 2026 20:00:00 +0000\r\n"));
        assert!(eml.contains("\r\nTo: a@example.com\r\nSubject: Hello\r\n"));
        assert!(!eml.contains("\r\nFrom:"));
        assert!(eml.contains("Content-Type: text/plain; charset=UTF-8\r\n"));
        // "Line 1\r\nLine 2" in Base64.
        assert!(eml.ends_with("\r\n\r\nTGluZSAxDQpMaW5lIDI=\r\n"));
    }

    #[test]
    fn every_line_ends_in_crlf_and_is_short() {
        let message = Message {
            to: (0..30)
                .map(|i| {
                    Mailbox::new(&format!("user{i}@example.com"), Some("Jörg Müller")).unwrap()
                })
                .collect(),
            subject: "Ä".repeat(300),
            text_body: Some("x".repeat(5000)),
            html_body: Some("<p>ü</p>".repeat(500)),
            ..Message::default()
        };
        let eml = render(&message, &ENV);
        assert!(!eml.replace("\r\n", "").contains(['\r', '\n']));
        assert!(eml.split("\r\n").all(|line| line.len() <= 78));
        assert!(eml.is_ascii());
    }

    #[test]
    fn lf_mode_contains_no_cr_in_structure() {
        let env = Environment {
            line_ending: LineEnding::Lf,
            ..ENV
        };
        let eml = render(&Message::default(), &env);
        assert!(eml.starts_with("X-Unsent: 1\n"));
        assert!(!eml.contains('\r'));
    }

    #[test]
    fn subject_cannot_inject_headers() {
        let message = Message {
            subject: "Hi\r\nBcc: evil@example.com\r\n\r\nbody".into(),
            ..Message::default()
        };
        let eml = render(&message, &ENV);
        let headers = eml.split("\r\n\r\n").next().unwrap();
        assert!(!headers.contains("\r\nBcc:"));
        assert!(headers.contains("Subject: Hi  Bcc: evil@example.com    body\r\n"));
    }

    #[test]
    fn file_names_are_sanitised() {
        assert_eq!(sanitize_file_name("C:\\Scans\\Ärger.pdf"), "Ärger.pdf");
        assert_eq!(sanitize_file_name("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_file_name("a\r\nb\"c.txt"), "a__b_c.txt");
        assert_eq!(sanitize_file_name("  .. "), "attachment");
        assert_eq!(sanitize_file_name(""), "attachment");
    }

    #[test]
    fn newlines_are_canonicalised() {
        assert_eq!(canonical_newlines("a\nb\rc\r\nd"), "a\r\nb\r\nc\r\nd");
    }
}
