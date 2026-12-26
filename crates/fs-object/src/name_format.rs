//! The name format of a tree root: which names a node may carry and the key that decides whether two names in one folder are the same.
//!
//! The format is fixed when a root is made (a change means copying into a new tree). `Portable` is the strictest and the person's default:
//! it folds case and refuses the characters that some operating system forbids. `Linux` compares the exact text (a mounted disk may hold
//! `Readme` next to `README`) and refuses only what no system accepts.
//!
//! Pattern: Strategy as a closed value - the two formats are data, `check` and `compare_key` are pure.

use std::fmt;

/// The longest name, in bytes (the most any of the systems accepts).
pub const NAME_MAX_BYTES: usize = 255;

/// The characters the portable format refuses on top of the common ones (a Windows file name cannot hold them).
const PORTABLE_FORBIDDEN: &[char] = &['\\', ':', '*', '?', '"', '<', '>', '|'];

/// Why a name does not fit a format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NameRefusal {
    /// The name is empty, `.` or `..`.
    Reserved,
    /// The name holds a separator, a NUL or a control character.
    Character,
    /// The name is longer than [`NAME_MAX_BYTES`].
    TooLong,
    /// The portable format refuses a name that ends in a space or a dot, and the characters Windows forbids.
    NotPortable,
}

impl NameRefusal {
    /// The stable code of the refusal.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Reserved => "name-reserved",
            Self::Character => "name-character",
            Self::TooLong => "name-too-long",
            Self::NotPortable => "name-not-portable",
        }
    }
}

impl fmt::Display for NameRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for NameRefusal {}

/// The name format of a tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NameFormat {
    /// The strictest: case is folded, Windows-forbidden characters and trailing dots or spaces are refused.
    Portable,
    /// A Linux disk: the exact bytes decide, so `Readme` and `README` are two names.
    Linux,
}

impl NameFormat {
    /// The word stored on the root (`portable`, `linux`).
    pub const fn word(self) -> &'static str {
        match self {
            Self::Portable => "portable",
            Self::Linux => "linux",
        }
    }

    /// The format of a stored word; `None` for any other text.
    pub fn from_word(word: &str) -> Option<Self> {
        match word {
            "portable" => Some(Self::Portable),
            "linux" => Some(Self::Linux),
            _ => None,
        }
    }

    /// Whether `name` is a name of this format.
    ///
    /// # Errors
    /// The first rule the name breaks.
    pub fn check(self, name: &str) -> Result<(), NameRefusal> {
        if name.is_empty() || name == "." || name == ".." {
            return Err(NameRefusal::Reserved);
        }
        if name.chars().any(|c| c == '/' || c.is_control()) {
            return Err(NameRefusal::Character);
        }
        if name.len() > NAME_MAX_BYTES {
            return Err(NameRefusal::TooLong);
        }
        if self == Self::Portable
            && (name.chars().any(|c| PORTABLE_FORBIDDEN.contains(&c)) || name.ends_with([' ', '.']))
        {
            return Err(NameRefusal::NotPortable);
        }
        Ok(())
    }

    /// The text that decides whether two names in one folder are the same: lower case for `Portable`, the exact text for `Linux`.
    /// (Unicode normalisation is not applied yet: two spellings of one letter stay two names.)
    pub fn compare_key(self, name: &str) -> String {
        match self {
            Self::Portable => name.to_lowercase(),
            Self::Linux => name.to_owned(),
        }
    }
}
