//! The ONE place that decides who sees the records of a kind beyond their owner.
//!
//! Today a kind is seen by its owner only, or by every person when it is shared; `Sees::Flag` and `Sees::Via` fail closed to the owner
//! until cards 62 and 63 evaluate them HERE, so every read path (`list`, `items`, the feed, a reference check) changes together and
//! nothing can read wider than another path does.
//!
//! Pattern: Specification - one rule over (kind, asker), used by every reader.

use fs_core_value::PersonRef;
use fs_objects::read::Sight;

use crate::kind_data::KindData;

/// Whether every person reads the records of `spec` (a shared kind), whoever owns them.
pub(crate) fn sees_all(spec: &KindData) -> bool {
    spec.is_shared()
}

/// The sight of `person` over the records of `spec`, as a condition of the store's query.
pub(crate) fn sight_for(spec: &KindData, person: &PersonRef) -> Sight {
    if sees_all(spec) {
        Sight::All
    } else {
        Sight::Owners(vec![person.clone()])
    }
}
