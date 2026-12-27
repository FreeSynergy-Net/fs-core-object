//! The name format of a tree as the host stores and applies it: the root holds the word, every name is made NFC, checked by the format and
//! given its compare key by it. The checks and the keys are the path crate's; the host holds no table of its own.
//!
//! Pattern: Strategy lookup (word to `PathFormat`) and a single function from a typed name to its stored name and key.

use fs_core_format_path::{KeyProblem, KeyWord, PathFormat, key};

use crate::Refusal;

/// The word a root stores for its format. Adding a format to `PathFormat` makes this match fail to compile: the stored words and the
/// re-key step then need their new entry on purpose.
pub(crate) const fn word(format: PathFormat) -> &'static str {
    match format {
        PathFormat::Portable => "portable",
        PathFormat::Linux => "linux",
    }
}

/// The format of a stored word.
pub(crate) fn from_word(word: &str) -> Option<PathFormat> {
    // `Linux` is not accepted yet: `member_rekey` keys every member as `portable`, so a Linux root would be re-keyed wrongly; it
    // is a card (a root of another format needs the re-key step to ask each member's root first). Fail closed: `format-unknown`.
    [PathFormat::Portable]
    [PathFormat::Portable, PathFormat::Linux]
        .into_iter()
        .find(|f| self::word(*f) == word)
}

fn refusal(problem: KeyProblem) -> Refusal {
    Refusal::NameInvalid(problem.code())
}

/// The name as it is stored and its compare key under `format`. A portable tree stores the name in NFC (two canonically equal spellings are
/// one name). A LINUX tree keeps the name AS WRITTEN (a disk of that format holds the bytes it was given); only the compare key is made by
/// the format, so a clash of two spellings is found by the key, never by changing the stored name.
pub(crate) fn stored(format: PathFormat, name: &str) -> Result<(String, String), Refusal> {
    let kept = match format {
        PathFormat::Portable => key(KeyWord::Exact, name).map_err(refusal)?,
        PathFormat::Linux => name.to_owned(),
    };
    let compare = format.compare_key(&kept).map_err(refusal)?;
    Ok((kept, compare))
}
