//! Low-level encoders: Base64 (RFC 2045), encoded-words (RFC 2047) and
//! extended parameters (RFC 2231).
//!
//! Everything here produces pure ASCII without CR or LF, except where a
//! function explicitly inserts the caller-supplied line break. That property
//! is what makes header injection impossible: untrusted text never reaches the
//! output unencoded.

use std::io::{self, Read, Write};

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes per Base64 output line: 57 input bytes become 76 characters.
const B64_LINE_INPUT: usize = 57;

/// Encodes `input` as Base64 without line breaks.
pub(crate) fn base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        out.push(B64[(b[0] >> 2) as usize] as char);
        out.push(B64[(((b[0] & 0x03) << 4) | (b[1] >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64[(((b[1] & 0x0f) << 2) | (b[2] >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64[(b[2] & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Streams `reader` to `out` as Base64 in 76-character lines, each terminated
/// by `eol`. Uses a small fixed buffer, so attachment size does not affect
/// memory use.
pub(crate) fn base64_stream<R: Read, W: Write>(
    mut reader: R,
    out: &mut W,
    eol: &str,
) -> io::Result<()> {
    // A multiple of the line size, so only the final line can be short.
    let mut buf = [0u8; B64_LINE_INPUT * 64];
    loop {
        let mut filled = 0;
        while filled < buf.len() {
            match reader.read(&mut buf[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        for line in buf[..filled].chunks(B64_LINE_INPUT) {
            out.write_all(base64(line).as_bytes())?;
            out.write_all(eol.as_bytes())?;
        }
        if filled < buf.len() {
            return Ok(());
        }
    }
}

/// True if `s` is printable ASCII (space through `~`) only.
pub(crate) fn is_printable_ascii(s: &str) -> bool {
    s.bytes().all(|b| (0x20..=0x7e).contains(&b))
}

/// Splits `s` into RFC 2047 encoded-words (`=?UTF-8?B?...?=`), each at most 64
/// characters long and each containing only whole UTF-8 characters. RFC 2047
/// allows 75; the shorter limit keeps a folded header line within 78 columns
/// even behind a prefix such as ` filename="`.
pub(crate) fn encoded_words(s: &str) -> Vec<String> {
    // 39 bytes -> 52 Base64 characters, plus 12 for "=?UTF-8?B?" and "?=".
    const MAX_BYTES: usize = 39;
    let mut words = Vec::new();
    let mut start = 0;
    while start < s.len() {
        let mut end = (start + MAX_BYTES).min(s.len());
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        words.push(format!("=?UTF-8?B?{}?=", base64(&s.as_bytes()[start..end])));
        start = end;
    }
    words
}

/// Encodes unstructured header text (for example a subject).
///
/// Short printable ASCII is passed through; anything else becomes a sequence
/// of encoded-words joined by a folded line break.
pub(crate) fn unstructured(s: &str, eol: &str) -> String {
    if is_printable_ascii(s) && s.len() <= 66 && !s.contains("=?") {
        return s.to_owned();
    }
    encoded_words(s).join(&format!("{eol} "))
}

/// Percent-encodes `s` for an RFC 2231 extended parameter value and splits it
/// into chunks of at most `max` characters without breaking a `%XX` triplet.
pub(crate) fn rfc2231_chunks(s: &str, max: usize) -> Vec<String> {
    let mut chunks = vec![String::new()];
    for &b in s.as_bytes() {
        // attribute-char per RFC 2231 (a conservative subset).
        let plain = b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b);
        let piece = if plain {
            (b as char).to_string()
        } else {
            format!("%{b:02X}")
        };
        if chunks.last().is_some_and(|c| c.len() + piece.len() > max) {
            chunks.push(String::new());
        }
        if let Some(last) = chunks.last_mut() {
            last.push_str(&piece);
        }
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_rfc4648_vectors() {
        let cases = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (input, expected) in cases {
            assert_eq!(base64(input.as_bytes()), expected);
        }
    }

    #[test]
    fn base64_stream_wraps_at_76() {
        let data = vec![0xABu8; 57 * 64 + 100];
        let mut out = Vec::new();
        base64_stream(&data[..], &mut out, "\r\n").unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.split_terminator("\r\n").collect();
        assert_eq!(lines.len(), 64 + 2);
        assert!(lines[..65].iter().all(|l| l.len() == 76));
        assert_eq!(lines.concat(), base64(&data));
    }

    #[test]
    fn encoded_words_respect_length_and_char_boundaries() {
        let s = "Ünïcödé – 日本語のテキスト ".repeat(8);
        let words = encoded_words(&s);
        assert!(words.len() > 1);
        assert!(words.iter().all(|w| w.len() <= 64));
    }

    #[test]
    fn unstructured_never_emits_raw_line_breaks() {
        let out = unstructured("a\r\nBcc: evil@example.com", "\r\n");
        assert!(out.starts_with("=?UTF-8?B?"));
        assert!(!out.contains("Bcc"));
    }

    #[test]
    fn rfc2231_keeps_triplets_whole() {
        let chunks = rfc2231_chunks(&"ä".repeat(40), 20);
        assert!(chunks.iter().all(|c| c.len() <= 20 && c.len() % 3 == 0));
        assert_eq!(chunks.concat(), "%C3%A4".repeat(40));
    }
}
