//! The one sight: the decision (`sees_all`), the `Sight` of `list`, the clause of `items` and the feed and the reference check all come
//! from the same rule, so a kind that is shared or not changes every reader together.
//!
//! Pattern: Specification test - one rule, read through each of its renderings.

use crate::KindData;
use crate::sight::{Seen, sees_all, sight_for};
use crate::support::person;
use fs_core_value::{PartyKind, PersonRef};
use fs_objects::read::Sight;
use fs_objects::spec::Logical::{Ref, Text};
use fs_objects::{Col, Table};

const TABLE: Table = Table {
    name: "sight_t",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
    ],
    constraints: &["PRIMARY KEY (id)"],
    indexes: &[],
};

fn who() -> PersonRef {
    PersonRef {
        id: person(1),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

#[test]
fn a_kind_seen_by_all_is_seen_by_all_in_every_rendering() {
    let shared = KindData::new("Tag", &TABLE, "title").shared();
    assert!(sees_all(&shared));
    assert_eq!(sight_for(&shared, &who()), Sight::All);
    let (clause, values) = Seen::of_kind(&shared, &who()).clause();
    assert!(clause.contains("o.type IN (?)"));
    assert_eq!(values.len(), 2);
}

#[test]
fn any_other_kind_is_seen_by_its_owner_only_in_every_rendering() {
    let own = KindData::new("Plan", &TABLE, "title");
    assert!(!sees_all(&own));
    assert_eq!(sight_for(&own, &who()), Sight::Owners(vec![who()]));
    let (clause, values) = Seen::of_kind(&own, &who()).clause();
    assert_eq!(clause, " AND o.attributed_to_id = ?");
    assert_eq!(values.len(), 1);
    // A write needs the owner whatever the kind shares.
    let shared = KindData::new("Tag", &TABLE, "title").shared();
    assert_eq!(Seen::own(&who()).clause().0, " AND o.attributed_to_id = ?");
    assert!(
        Seen::of_kinds(&[own, shared], &who())
            .clause()
            .0
            .contains("o.type IN (?)")
    );
}
