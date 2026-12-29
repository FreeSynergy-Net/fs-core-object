//! `extends`: a kind takes the fields of its ONE parent, parent first. The parent is a kind of the same sheet or a base kind of the host
//! (the media parents, `media_base.toml`; the archive parents, `archive_base.toml`). Rights never inherit: only fields, the read-only list and the reference targets come from a
//! parent; the sets, `sees`, the AI ceiling and the words stay those of the kind's own sheet.
//!
//! Pattern: Template (the one resolution every registration runs before the plan is made).

use std::sync::OnceLock;

use fs_format_fsp::KindSource;

use crate::Refusal;

/// Why the `extends` of a kind cannot be resolved; the code is the wire word of the refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtendsFault {
    /// A kind names two parents (one parent per kind).
    ParentMany(String),
    /// The parent is no kind of the sheet and no base kind of the host.
    ParentUnknown(String),
    /// The kinds of a sheet extend each other in a circle.
    ParentCycle(String),
    /// A field has the name of a field of an ancestor (compared without case).
    FieldRedeclared(String),
    /// The base sheet shipped with the host does not read (the text of the reader's fault).
    BaseSheetUnreadable(String),
}

impl ExtendsFault {
    /// The wire word of the refusal.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::ParentMany(_) => "parent-many",
            Self::ParentUnknown(_) => "parent-unknown",
            Self::ParentCycle(_) => "parent-cycle",
            Self::FieldRedeclared(_) => "field-redeclared",
            Self::BaseSheetUnreadable(_) => "base-sheet-unreadable",
        }
    }
}

/// The base sheet of the media parents, as shipped in this crate.
const MEDIA_BASE: &str = include_str!("media_base.toml");

/// The base sheet of the actor parent, as shipped in this crate: its kinds are the ABSTRACT bases a reference may name (see [`is_poly_base`]).
const ACTOR_BASE: &str = include_str!("actor_base.toml");

/// The base sheet of the archive parents, as shipped in this crate.
const ARCHIVE_BASE: &str = include_str!("archive_base.toml");

/// The base kinds of the host, read once with the same sheet reader as a module sheet. A base sheet that does not read is a refusal of
/// the host's start (`base-sheet-unreadable`), never a silent empty set.
///
/// # Errors
/// [`Refusal::BaseSheetUnreadable`].
pub(crate) fn base_kinds() -> Result<&'static [KindSource], Refusal> {
    static BASE: OnceLock<Result<Vec<KindSource>, String>> = OnceLock::new();
    match BASE.get_or_init(|| {
        let mut all = Vec::new();
        for text in [MEDIA_BASE, ACTOR_BASE, ARCHIVE_BASE] {
            all.extend(
                fs_format_fsp::parse_module(text)
                    .map_err(|e| e.to_string())?
                    .kinds,
            );
        }
        Ok(all)
    }) {
        Ok(kinds) => Ok(kinds),
        Err(text) => Err(Refusal::Extends(ExtendsFault::BaseSheetUnreadable(
            text.clone(),
        ))),
    }
}

/// `kinds` with every `extends` resolved: the fields of the chain parent first, then the kind's own; the read-only names and the reference
/// targets of the chain are carried. A kind without `extends` is returned as it is.
///
/// # Errors
/// [`Refusal::ParentMany`] (two names), [`Refusal::ParentUnknown`] (no kind of the sheet or the base has the name),
/// [`Refusal::ParentCycle`], [`Refusal::FieldRedeclared`] (a field of the chain or the kind has a name that an ancestor has), and the
/// refusal of an unreadable base sheet.
pub(crate) fn resolve(kinds: &[KindSource]) -> Result<Vec<KindSource>, Refusal> {
    // A sheet without `extends` never reads the base sheet.
    let base: &[KindSource] = if kinds.iter().any(|k| !k.extends.is_empty()) {
        base_kinds()?
    } else {
        &[]
    };
    kinds
        .iter()
        .map(|kind| resolve_one(kind, kinds, base))
        .collect()
}

pub(crate) fn find<'a>(
    object: &str,
    sheet: &'a [KindSource],
    base: &'a [KindSource],
) -> Option<&'a KindSource> {
    sheet.iter().chain(base.iter()).find(|k| k.kind == object)
}

fn resolve_one(
    kind: &KindSource,
    sheet: &[KindSource],
    base: &[KindSource],
) -> Result<KindSource, Refusal> {
    if kind.extends.is_empty() {
        return Ok(kind.clone());
    }
    if kind.extends.len() > 1 {
        return Err(Refusal::Extends(ExtendsFault::ParentMany(
            kind.kind.clone(),
        )));
    }
    // The chain from the nearest parent to the root.
    let mut chain: Vec<&KindSource> = Vec::new();
    let mut seen = vec![kind.kind.as_str()];
    let mut next = kind.extends.first().cloned();
    while let Some(name) = next {
        let parent = find(&name, sheet, base)
            .ok_or_else(|| Refusal::Extends(ExtendsFault::ParentUnknown(name.clone())))?;
        if seen.contains(&parent.kind.as_str()) {
            return Err(Refusal::Extends(ExtendsFault::ParentCycle(
                kind.kind.clone(),
            )));
        }
        seen.push(parent.kind.as_str());
        if parent.extends.len() > 1 {
            return Err(Refusal::Extends(ExtendsFault::ParentMany(
                parent.kind.clone(),
            )));
        }
        next = parent.extends.first().cloned();
        chain.push(parent);
    }
    let mut out = kind.clone();
    out.extends = Vec::new();
    let mut fields = Vec::new();
    let mut read_only = Vec::new();
    let mut refs = Vec::new();
    for ancestor in chain.iter().rev() {
        fields.extend(ancestor.fields.iter().cloned());
        read_only.extend(ancestor.read_only.iter().cloned());
        refs.extend(ancestor.refs.iter().cloned());
    }
    fields.extend(kind.fields.iter().cloned());
    read_only.extend(kind.read_only.iter().cloned());
    refs.extend(kind.refs.iter().cloned());
    for (i, field) in fields.iter().enumerate() {
        let name = field.name.to_ascii_lowercase();
        if fields[..i]
            .iter()
            .any(|f| f.name.to_ascii_lowercase() == name)
        {
            return Err(Refusal::Extends(ExtendsFault::FieldRedeclared(
                field.name.clone(),
            )));
        }
    }
    out.fields = fields;
    out.read_only = read_only;
    out.refs = refs;
    Ok(out)
}

/// The names of the kinds of `kinds` that extend `MediaObject` (directly or through a parent of the sheet): the host serves their bytes
/// through `create_with_content` and keeps `size`, `digest` and `media-type` read-only for every caller.
pub(crate) fn media_kinds(kinds: &[KindSource]) -> Result<Vec<String>, Refusal> {
    // A sheet without `extends` never reads the base sheet.
    if kinds.iter().all(|k| k.extends.is_empty()) {
        return Ok(Vec::new());
    }
    let base = base_kinds()?;
    Ok(kinds
        .iter()
        .filter(|kind| {
            let mut next = kind.extends.first().cloned();
            let mut steps = 0;
            while let Some(name) = next {
                if name == "MediaObject" {
                    return true;
                }
                steps += 1;
                if steps > kinds.len() + base.len() {
                    return false;
                }
                next = find(&name, kinds, base).and_then(|p| p.extends.first().cloned());
            }
            false
        })
        .map(|kind| kind.kind.clone())
        .collect())
}

/// Marks a kind of the media family as holding the measured facts of its bytes (the three base fields, read-only for every caller).
pub(crate) fn set_content_fields(data: &mut crate::KindData) {
    for name in ["size", "digest", "media-type"] {
        if !data.read_only.iter().any(|n| n == name) {
            data.read_only.push(name.to_owned());
        }
    }
    data.content_fields = Some([
        "size".to_owned(),
        "digest".to_owned(),
        "media-type".to_owned(),
    ]);
}

/// The one place that marks the media family on the built data of a registration: both `register_module` and `add_kinds` call it.
///
/// # Errors
/// The refusal of an unreadable base sheet.
pub(crate) fn mark_media(
    data: &mut [crate::KindData],
    kinds: &[KindSource],
) -> Result<(), Refusal> {
    let media = media_kinds(kinds)?;
    for d in data.iter_mut().filter(|d| media.contains(&d.kind)) {
        set_content_fields(d);
    }
    Ok(())
}

/// The abstract host bases a reference may name as its target and then accepts an object of ANY kind that extends it (the one base now:
/// `Actor`). Every other reference keeps ONE target kind.
pub(crate) const POLY_BASES: &[&str] = &["Actor"];

/// Whether `target` is an abstract host base (a polymorphic reference target).
pub(crate) fn is_poly_base(target: &str) -> bool {
    POLY_BASES.contains(&target)
}

/// The ancestry of a kind: the names of its parents from the nearest to the root (through kinds of the sheet and base kinds of the host).
fn ancestry_of(kind: &KindSource, sheet: &[KindSource], base: &[KindSource]) -> Vec<String> {
    let mut out = Vec::new();
    let mut next = kind.extends.first().cloned();
    while let Some(name) = next {
        if out.contains(&name) || out.len() > sheet.len() + base.len() {
            break;
        }
        next = find(&name, sheet, base).and_then(|p| p.extends.first().cloned());
        out.push(name);
    }
    out
}

/// Records the ancestry of every kind of a registration on its built data (recorded at registration; it never changes afterwards).
///
/// # Errors
/// The refusal of an unreadable base sheet.
pub(crate) fn mark_ancestry(
    data: &mut [crate::KindData],
    kinds: &[KindSource],
) -> Result<(), Refusal> {
    if kinds.iter().all(|k| k.extends.is_empty()) {
        return Ok(());
    }
    let base = base_kinds()?;
    for d in data.iter_mut() {
        if let Some(kind) = kinds.iter().find(|k| k.kind == d.kind) {
            d.ancestry = ancestry_of(kind, kinds, base);
        }
    }
    Ok(())
}
