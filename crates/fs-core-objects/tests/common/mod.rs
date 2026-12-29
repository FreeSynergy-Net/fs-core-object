//! A tiny kind for the contract tests: a text of ASCII digits, at most 8 long.
#![allow(dead_code)]
pub mod composite_kit;
use fs_core_objects::{CheckToken, Declared, Kind};

pub struct Digits;

#[derive(Debug, PartialEq)]
pub struct NotDigits(pub String);

impl std::fmt::Display for NotDigits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "not 1 to 8 digits: {}", self.0)
    }
}

impl Declared for Digits {
    const NAME: &'static str = "digits";
    const VERSION: u32 = 1;
}
impl Kind for Digits {
    type Value = String;
    type Problem = NotDigits;

    fn check(_token: &CheckToken, raw: &str) -> Result<String, NotDigits> {
        let ok = (1..=8).contains(&raw.len()) && raw.bytes().all(|b| b.is_ascii_digit());
        if ok {
            Ok(raw.to_owned())
        } else {
            Err(NotDigits(raw.to_owned()))
        }
    }

    fn text(value: &String) -> String {
        value.clone()
    }
}

/// A fresh object id for a test: the model makes none (ids come from the store's factory), so a test counts its own, version 7.
#[allow(dead_code)]
pub fn new_object_id() -> fs_core_objects::ObjectId {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut bytes = [0_u8; 16];
    bytes[8..].copy_from_slice(&n.to_be_bytes());
    bytes[6] = 0x70;
    bytes[8] |= 0x80;
    fs_core_objects::ObjectId::from_bytes(bytes).expect("a version 7 id")
}
