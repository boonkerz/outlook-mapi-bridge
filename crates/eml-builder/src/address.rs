//! Recipient addresses.

use std::fmt;

use crate::encode;

/// A validated recipient: an address with an optional display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailbox {
    name: Option<String>,
    address: String,
}

/// Why a recipient string was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressError {
    /// The offending input, with control characters removed so it is safe to
    /// print or log.
    pub input: String,
    /// Human-readable reason.
    pub reason: &'static str,
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid address \"{}\": {}", self.input, self.reason)
    }
}

impl std::error::Error for AddressError {}

impl Mailbox {
    /// Creates a mailbox from an address and an optional display name.
    ///
    /// The address must be a plain `local@domain` without whitespace, control
    /// characters or any of `<>()[],;:\"`. This is deliberately stricter than
    /// RFC 5322: quoted local parts and comments are rejected, because nothing
    /// that reaches this bridge legitimately needs them and they are the usual
    /// vehicle for header injection.
    pub fn new(address: &str, name: Option<&str>) -> Result<Self, AddressError> {
        let err = |reason| AddressError {
            input: address.chars().filter(|c| !c.is_control()).collect(),
            reason,
        };
        let address = address.trim();
        if address.is_empty() {
            return Err(err("address is empty"));
        }
        if address.len() > 254 {
            return Err(err("address is longer than 254 characters"));
        }
        if address
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "<>()[],;:\\\"".contains(c))
        {
            return Err(err("address contains a forbidden character"));
        }
        let Some((local, domain)) = address.rsplit_once('@') else {
            return Err(err("address has no @"));
        };
        if local.is_empty() || domain.is_empty() || local.contains('@') {
            return Err(err("address must have the form local@domain"));
        }
        let name = name
            .map(|n| {
                n.chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect::<String>()
                    .trim()
                    .to_owned()
            })
            .filter(|n| !n.is_empty() && n != address);
        Ok(Self {
            name,
            address: address.to_owned(),
        })
    }

    /// Parses `user@example.com`, `<user@example.com>` or
    /// `Display Name <user@example.com>`. A leading `SMTP:` or `mailto:`
    /// prefix, as Simple MAPI callers commonly send, is accepted and removed.
    pub fn parse(input: &str) -> Result<Self, AddressError> {
        let s = input.trim();
        let (name, address) = match s.rfind('<') {
            Some(open) if s.ends_with('>') => {
                let name = s[..open].trim().trim_matches('"').trim();
                (Some(name), &s[open + 1..s.len() - 1])
            }
            _ => (None, s),
        };
        Self::new(strip_scheme(address.trim()), name)
    }

    /// The bare address, `local@domain`.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The display name, if any.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Renders the mailbox for use in a `To`/`Cc`/`Bcc` header.
    pub(crate) fn to_header(&self, eol: &str) -> String {
        let Some(name) = &self.name else {
            return self.address.clone();
        };
        let fold = format!("{eol} ");
        if encode::is_printable_ascii(name) && name.len() <= 40 && !name.contains("=?") {
            let quoted = name.replace('\\', "\\\\").replace('"', "\\\"");
            // Keep short mailboxes on one line; fold before the address
            // otherwise so that no line exceeds 78 columns needlessly.
            let gap = if quoted.len() + self.address.len() <= 60 {
                " "
            } else {
                fold.as_str()
            };
            format!("\"{quoted}\"{gap}<{}>", self.address)
        } else {
            let words = encode::encoded_words(name).join(&fold);
            format!("{words}{fold}<{}>", self.address)
        }
    }
}

fn strip_scheme(address: &str) -> &str {
    for scheme in ["smtp:", "mailto:"] {
        if address.len() >= scheme.len()
            && address.is_char_boundary(scheme.len())
            && address[..scheme.len()].eq_ignore_ascii_case(scheme)
        {
            return address[scheme.len()..].trim();
        }
    }
    address
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_forms() {
        let m = Mailbox::parse("a@example.com").unwrap();
        assert_eq!((m.address(), m.name()), ("a@example.com", None));
        let m = Mailbox::parse("  <a@example.com> ").unwrap();
        assert_eq!((m.address(), m.name()), ("a@example.com", None));
        let m = Mailbox::parse("\"Müller, Jörg\" <SMTP:j@example.com>").unwrap();
        assert_eq!(
            (m.address(), m.name()),
            ("j@example.com", Some("Müller, Jörg"))
        );
        let m = Mailbox::parse("mailto:a@example.com").unwrap();
        assert_eq!(m.address(), "a@example.com");
    }

    #[test]
    fn rejects_injection_and_garbage() {
        for bad in [
            "",
            "no-at-sign",
            "a@",
            "@b",
            "a@b\r\nBcc: x@y",
            "a@b, c@d",
            "a b@c",
            "a@b>",
            "\"a\"@b",
        ] {
            assert!(Mailbox::parse(bad).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn error_text_is_free_of_control_characters() {
        let e = Mailbox::parse("a@b\r\nX: y").unwrap_err();
        assert!(!e.to_string().contains(['\r', '\n']));
    }

    #[test]
    fn header_form_quotes_and_encodes_names() {
        let m = Mailbox::new("a@example.com", Some("Doe, \"Jo\"")).unwrap();
        assert_eq!(m.to_header("\r\n"), "\"Doe, \\\"Jo\\\"\" <a@example.com>");
        let m = Mailbox::new("a@example.com", Some("Jörg\r\nBcc: x@y")).unwrap();
        let h = m.to_header("\r\n");
        assert!(h.starts_with("=?UTF-8?B?") && h.ends_with("\r\n <a@example.com>"));
        assert!(!h.contains("Bcc"));
    }
}
