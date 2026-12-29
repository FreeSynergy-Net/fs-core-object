//! The text of a UUID without a uuid crate: 16 bytes to the hyphenated lower-case form and back (any case, with or without `urn:uuid:`).
//!
//! Pattern: Adapter - the text form of a UUID from and to its 16 bytes.

use std::fmt::Write;

/// The hyphenated lower-case text of `bytes`.
pub(crate) fn hyphenated(bytes: &[u8; 16]) -> String {
    let mut out = String::with_capacity(36);
    for (i, b) in bytes.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// The 16 bytes of a UUID text (`8-4-4-4-12` hex digits, any case, an optional `urn:uuid:` in front); `None` for anything else.
pub(crate) fn parse(text: &str) -> Option<[u8; 16]> {
    let bare = text.strip_prefix("urn:uuid:").unwrap_or(text);
    let digits: Vec<u8> = bare.bytes().collect();
    if digits.len() != 36 || ![8, 13, 18, 23].iter().all(|&i| digits[i] == b'-') {
        return None;
    }
    let mut nibbles = digits
        .iter()
        .filter(|&&c| c != b'-')
        .map(|&c| (c as char).to_digit(16));
    let mut out = [0_u8; 16];
    for byte in &mut out {
        let hi = nibbles.next()??;
        let lo = nibbles.next()??;
        *byte = u8::try_from(hi * 16 + lo).ok()?;
    }
    Some(out)
}
