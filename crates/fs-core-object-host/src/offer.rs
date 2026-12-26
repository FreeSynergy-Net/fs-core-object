//! The ONE offer resolver of the host: what a component needs and what it merely likes, matched against what a kind OFFERS
//! ([`KindOffers`], derived from its sheet by the format crate, never typed a second time).
//!
//! An item is `<kind>:<name>`: `word:` (a word the kind offers), `field:` (a field of the kind by its value kind) , `role:` and `shape:`
//! (hints of the view; they are met only by `KindOffers::views`, which is empty until the sheet carries view-hint keys, so they
//! resolve as MISSING with a reason: empty says why). A component missing a NEED is not offered and the answer names that need; one
//! missing only an optional item is offered REDUCED and names every missing optional item (read-only board, no quick entry ...).
//!
//! The registry spellings (`word:page`, `field:number`, `word:item-put`) map to the host's spellings in the tables here, the only place.
//! The renderer fit (the component or its fallback chain) is the format crate's `fallback_chain`; it is called before this match and
//! is not part of it (card 111).
//!
//! Pattern: Interpreter over a closed vocabulary; the result is a plain value.

use fs_format_fsp::KindOffers;

/// The host word a registry word name stands for (the names not listed are the same in both).
const WORD_NAMES: [(&str, &str); 6] = [
    ("page", "list"),
    ("trash", "delete"),
    ("item-put", "item.put"),
    ("item-move", "item.move"),
    ("item-remove", "item.remove"),
    ("items-apply", "items_apply"),
];

/// The value kinds of the host a registry field name stands for (the names not listed are the value kind itself).
const FIELD_NAMES: [(&str, &[&str]); 6] = [
    ("long-text", &["free-text"]),
    ("number", &["int", "real"]),
    ("flag", &["bool"]),
    ("instant", &["utc"]),
    ("local-time", &["local"]),
    ("reference", &["ref"]),
];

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
            Self::ItemUnknown => "need-unknown",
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

/// Whether `item` is met by `offers`; the reason when it is not.
fn check(offers: &KindOffers, item: &str) -> Result<(), Why> {
    let Some((kind, name)) = item.split_once(':') else {
        return Err(Why::ItemUnknown);
    };
    match kind {
        "word" => {
            let word = WORD_NAMES
                .iter()
                .find(|(registry, _)| *registry == name)
                .map_or(name, |(_, host)| *host);
            if offers.words.contains(word) {
                Ok(())
            } else {
                Err(Why::WordNotOffered)
            }
        }
        "field" => {
            let kinds: &[&str] = FIELD_NAMES
                .iter()
                .find(|(registry, _)| *registry == name)
                .map_or(std::slice::from_ref(&name), |(_, kinds)| kinds);
            if offers.fields.values().any(|v| kinds.contains(&v.as_str())) {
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

fn unmet(offers: &KindOffers, items: &[String]) -> Vec<Missing> {
    items
        .iter()
        .filter_map(|item| {
            check(offers, item).err().map(|why| Missing {
                item: item.clone(),
                why,
            })
        })
        .collect()
}

/// Resolves a component's `needs` and `optional` items over what a kind offers.
#[must_use]
pub fn resolve(offers: &KindOffers, needs: &[String], optional: &[String]) -> Resolved {
    let missing = unmet(offers, needs);
    if !missing.is_empty() {
        return Resolved::NotOffered(missing);
    }
    let reduced = unmet(offers, optional);
    if reduced.is_empty() {
        Resolved::Offered
    } else {
        Resolved::Reduced(reduced)
    }
}
