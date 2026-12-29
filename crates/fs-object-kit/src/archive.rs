//! The one row every archive package runs over its sheet: the five member keys it repeats cannot drift.
//!
//! Pattern: Specification as a function - `check_archive_package` reads the kinds of a package sheet BEFORE `extends` is resolved and answers the
//! first thing that is wrong, so a package's own test is one call.

use fs_core_object_host::{archive_entry_kinds, archive_kinds};
use fs_format_fsp::{CompareKey, KindSource};

/// What is wrong with the archive part of a package sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveFault {
    /// The sheet has no kind that extends `Archive`.
    NoArchive,
    /// The sheet has no kind that extends `ArchiveEntry`.
    NoEntry,
    /// An entry kind is no member kind (no `member-of` keys).
    EntryNotMember(String),
    /// An entry kind is a member of a kind that does not extend `Archive`.
    EntryOfNoArchive(String),
    /// An entry kind names its members by another field than `name`.
    NameRole(String),
    /// The parent field of an entry kind is no required, read-only reference to its archive kind.
    ParentField(String),
    /// The entry kind does not hold its name in `unique-in-parent`.
    NameNotUnique(String),
    /// The entry kind compares names by another key than `exact`.
    CompareKey(String),
    /// The host's base sheet does not read.
    BaseUnreadable,
}

/// Checks the archive part of the sheet `kinds` of a format package.
///
/// # Errors
/// The first [`ArchiveFault`] found.
pub fn check_archive_package(kinds: &[KindSource]) -> Result<(), ArchiveFault> {
    let archives = archive_kinds(kinds).map_err(|_| ArchiveFault::BaseUnreadable)?;
    let entries = archive_entry_kinds(kinds).map_err(|_| ArchiveFault::BaseUnreadable)?;
    if archives.is_empty() {
        return Err(ArchiveFault::NoArchive);
    }
    if entries.is_empty() {
        return Err(ArchiveFault::NoEntry);
    }
    for kind in kinds.iter().filter(|k| entries.contains(&k.kind)) {
        let member = kind
            .member
            .as_ref()
            .ok_or_else(|| ArchiveFault::EntryNotMember(kind.kind.clone()))?;
        if !archives.contains(&member.of) {
            return Err(ArchiveFault::EntryOfNoArchive(kind.kind.clone()));
        }
        if member.name_role != "name" {
            return Err(ArchiveFault::NameRole(kind.kind.clone()));
        }
        let parent_ok = kind
            .refs
            .iter()
            .any(|(f, t)| *f == member.parent && *t == member.of)
            && kind.read_only.contains(&member.parent)
            && kind
                .fields
                .iter()
                .any(|f| f.name == member.parent && f.required);
        if !parent_ok {
            return Err(ArchiveFault::ParentField(kind.kind.clone()));
        }
        if !member.unique_in_parent.contains(&member.name_role) {
            return Err(ArchiveFault::NameNotUnique(kind.kind.clone()));
        }
        if member.compare_key != CompareKey::Exact {
            return Err(ArchiveFault::CompareKey(kind.kind.clone()));
        }
    }
    Ok(())
}
