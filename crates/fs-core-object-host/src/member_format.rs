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
        .into_iter()
        .find(|f| self::word(*f) == word)
}

fn refusal(problem: KeyProblem) -> Refusal {
    Refusal::NameInvalid(problem.code())
}

/// The name as it is stored (NFC, so two canonically equal spellings are one name) and its compare key under `format`.
pub(crate) fn stored(format: PathFormat, name: &str) -> Result<(String, String), Refusal> {
    let nfc = key(KeyWord::Exact, name).map_err(refusal)?;
    let compare = format.compare_key(&nfc).map_err(refusal)?;
    Ok((nfc, compare))
}
