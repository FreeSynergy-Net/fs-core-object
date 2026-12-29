//! Which kinds of a sheet belong to a base family, found by ANCESTRY and never by a list of packages.
//!
//! Pattern: Specification over the `extends` chain - `descends_from` walks the chain of one kind through the sheet and the base kinds of the host;
//! the archive words (`files.pack`, `files.unpack`) ask `archive_kinds` and `archive_entry_kinds`, so a new archive package needs no change here.

use fs_format_fsp::KindSource;

use crate::Refusal;
use crate::extends::{base_kinds, find};

/// Whether `kind` of `kinds` extends `base` (directly or through a parent of the sheet or of the host's base sheets).
///
/// # Errors
/// [`Refusal::Extends`] when a base sheet of the host does not read.
pub fn descends_from(kinds: &[KindSource], kind: &KindSource, base: &str) -> Result<bool, Refusal> {
    let bases = base_kinds()?;
    let mut next = kind.extends.first().cloned();
    let mut steps = 0;
    while let Some(name) = next {
        if name == base {
            return Ok(true);
        }
        steps += 1;
        if steps > kinds.len() + bases.len() {
            return Ok(false);
        }
        next = find(&name, kinds, bases).and_then(|parent| parent.extends.first().cloned());
    }
    Ok(false)
}

fn family(kinds: &[KindSource], base: &str) -> Result<Vec<String>, Refusal> {
    let mut out = Vec::new();
    for kind in kinds {
        if descends_from(kinds, kind, base)? {
            out.push(kind.kind.clone());
        }
    }
    Ok(out)
}

/// The kinds of `kinds` that extend the base kind `Archive`.
///
/// # Errors
/// [`Refusal::Extends`] when a base sheet of the host does not read.
pub fn archive_kinds(kinds: &[KindSource]) -> Result<Vec<String>, Refusal> {
    family(kinds, "Archive")
}

/// The kinds of `kinds` that extend the base kind `ArchiveEntry`.
///
/// # Errors
/// [`Refusal::Extends`] when a base sheet of the host does not read.
pub fn archive_entry_kinds(kinds: &[KindSource]) -> Result<Vec<String>, Refusal> {
    family(kinds, "ArchiveEntry")
}
