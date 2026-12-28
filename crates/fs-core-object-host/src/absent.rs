//! The word policy `absent` of a module sheet: a function the kind does not have. It works by FUNCTION, not by word name: an absent `delete`
//! also removes the move to the trash and the permanent removal (a second door to the same effect), and the part words that write follow
//! `update`. `restore` is its own function and may stay. An unknown function or kind is refused when the module is registered, never
//! ignored. Fail closed: the module's own words that reach the generic create (`module_create`, the member and group words) also ask the
//! offers, so an absent `create` blocks them too; a native word that must stay is a word of its own, not a sheet that makes `create` absent.
//!
//! Pattern: Specification - a closed list of functions and the mapping of a word to its function, applied to the kinds before they are served.

use crate::Refusal;
use crate::kind_data::KindData;

/// The functions a sheet may make absent (the closed list the host knows).
pub const ABSENT_FUNCTIONS: [&str; 4] = ["create", "update", "delete", "restore"];

/// The function a generic word belongs to: `delete`, its trash and its purge are the function `delete`; every other word is its own.
pub(crate) fn function_of(word: &str) -> &str {
    match word {
        "trash" | "purge" => "delete",
        other => other,
    }
}

/// Sets the absent functions of `rules` (kind key, function) on the kinds just built.
///
/// # Errors
/// [`Refusal::AbsentUnknown`] for a function that is not in [`ABSENT_FUNCTIONS`] or a kind that is not among `data`.
pub(crate) fn apply(data: &mut [KindData], rules: &[(&str, &str)]) -> Result<(), Refusal> {
    for (kind, function) in rules {
        let known = ABSENT_FUNCTIONS.iter().find(|f| *f == function);
        let (Some(known), Some(spec)) = (known, data.iter_mut().find(|d| d.kind == *kind)) else {
            return Err(Refusal::AbsentUnknown(format!("{kind}.{function}")));
        };
        if !spec.absent.contains(known) {
            spec.absent.push(known);
        }
    }
    Ok(())
}
