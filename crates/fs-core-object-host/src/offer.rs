//! The ONE offer resolver of the host: what a component needs and what it merely likes, matched against what a kind OFFERS
//! ([`KindOffers`], derived from its sheet by the format crate, never typed a second time).
//!
//! An item is `<kind>:<name>`: `word:` (a word the kind offers), `field:` (a field of the kind by its value kind) , `role:` and `shape:`
//! (hints of the view; they are met only by `KindOffers::views`, which is empty until the sheet carries view-hint keys, so they
//! resolve as MISSING with a reason: empty says why). A component missing a NEED is not offered and the answer names that need; one
//! missing only an optional item is offered REDUCED and names every missing optional item (read-only board, no quick entry ...).
//!
//! The registry spellings (`word:item-put`, `field:number`) map to the host's spellings by [`Aliases`], read from the registry data.
//! The renderer fit (the component or its fallback chain, with the `requires` parents) is the catalog format crate's `fallback_chain`.
//! The host does not depend on that crate: the composition root calls it and hands it [`Resolved::is_offered`] of this match as its
//! `offered` closure, so a chain can never widen what the kind offers (card 111 a and b).
//!
//! Pattern: Interpreter over a closed vocabulary; the result is a plain value.

use std::collections::{BTreeMap, BTreeSet};

use fs_format_fsp::KindOffers;

/// The spellings the registry uses where they differ from the host's: DATA read from the catalog's role registry by the caller (its
/// `alias` per word, and the value kinds of each field type), never typed here. A name that is not in a map stands for itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Aliases {
    /// A registry word name to the word of the host's offers (`item-put` to `item.put`).
    pub words: BTreeMap<String, String>,
    /// A registry field type name to the value kinds of the offers it stands for (`number` to `int`, `real`).
    pub fields: BTreeMap<String, BTreeSet<String>>,
}

/// Why an item is not met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Why {
    /// The kind offers no such word (also: a narrowing removed it).
    WordNotOffered,
    /// No field of the kind has such a value kind.
    FieldKindMissing,
    /// A role or a shape: no view hint of the kind names it (the sheet has no such key yet).
    ViewHintMissing,
    /// The item is not `word:`, `field:`, `role:` or `shape:`.
    ItemUnknown,
}

impl Why {
    /// The stable code of the reason.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::WordNotOffered => "word-not-offered",
            Self::FieldKindMissing => "field-kind-missing",
            Self::ViewHintMissing => "view-hint-missing",
            Self::ItemUnknown => "item-unknown",
        }
    }
}

/// An item that is not met, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    /// The item as the component wrote it.
    pub item: String,
    /// Why it is not met.
    pub why: Why,
}

/// What the resolver answers for one component over one kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    /// Every need and every optional item is met.
    Offered,
    /// Every need is met; the named optional items are not (the component runs in its reduced mode).
    Reduced(Vec<Missing>),
    /// A need is not met: the component is not offered; every unmet need is named.
    NotOffered(Vec<Missing>),
}

impl Resolved {
    /// Whether the component is offered at all (fully or reduced): the answer the renderer-fit walk takes as its `offered` closure.
    #[must_use]
    pub const fn is_offered(&self) -> bool {
        !matches!(self, Self::NotOffered(_))
    }
}

/// Whether `item` is met by `offers`; the reason when it is not.
fn check(offers: &KindOffers, aliases: &Aliases, item: &str) -> Result<(), Why> {
    let Some((kind, name)) = item.split_once(':') else {
        return Err(Why::ItemUnknown);
    };
    match kind {
        "word" => {
            let word = aliases.words.get(name).map_or(name, String::as_str);
            if offers.words.contains(word) {
                Ok(())
            } else {
                Err(Why::WordNotOffered)
            }
        }
        "field" => {
            let own = BTreeSet::from([name.to_owned()]);
            let kinds = aliases.fields.get(name).unwrap_or(&own);
            if offers.fields.values().any(|v| kinds.contains(v)) {
                Ok(())
            } else {
                Err(Why::FieldKindMissing)
            }
        }
        "role" | "shape" => {
            if offers.views.contains(item) {
                Ok(())
            } else {
                Err(Why::ViewHintMissing)
            }
        }
        _ => Err(Why::ItemUnknown),
    }
}

fn unmet(offers: &KindOffers, aliases: &Aliases, items: &[String]) -> Vec<Missing> {
    items
        .iter()
        .filter_map(|item| {
            check(offers, aliases, item).err().map(|why| Missing {
                item: item.clone(),
                why,
            })
        })
        .collect()
}

/// Resolves a component's `needs` and `optional` items over what a kind offers.
#[must_use]
pub fn resolve(
    offers: &KindOffers,
    aliases: &Aliases,
    needs: &[String],
    optional: &[String],
) -> Resolved {
    let missing = unmet(offers, aliases, needs);
    if !missing.is_empty() {
        return Resolved::NotOffered(missing);
    }
    let reduced = unmet(offers, aliases, optional);
    if reduced.is_empty() {
        Resolved::Offered
    } else {
        Resolved::Reduced(reduced)
    }
}
