//! The one sight: the decision (`sees_all`), the `Sight` of `list`, the clause of `items` and the feed and the reference check all come
//! from the same rule, so a kind that is shared or not changes every reader together.
//!
//! Pattern: Specification test - one rule, read through each of its renderings.

use crate::KindData;
use crate::sight::{Seen, sees_all};
use crate::support::person;
use fs_core_objects_store::spec::Logical::{Ref, Text};
use fs_core_objects_store::{Col, Table};
use fs_core_value::{PartyKind, PersonRef};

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
    let (clause, values) = Seen::of_kind(&shared, &who(), 0).clause();
    assert!(clause.contains("(o.type = ? AND (1 = 1))"));
    assert_eq!(values.len(), 2);
}

#[test]
fn any_other_kind_is_seen_by_its_owner_only_in_every_rendering() {
    let own = KindData::new("Plan", &TABLE, "title");
    assert!(!sees_all(&own));
    let (clause, values) = Seen::of_kind(&own, &who(), 0).clause();
    assert_eq!(clause, " AND (o.attributed_to_id = ?)");
    assert_eq!(values.len(), 1);
    // A write needs the owner whatever the kind shares.
    let shared = KindData::new("Tag", &TABLE, "title").shared();
    assert_eq!(
        Seen::own(&who()).clause().0,
        " AND (o.attributed_to_id = ?)"
    );
    assert!(
        Seen::of_kinds(&[own, shared], &who(), 0)
            .clause()
            .0
            .contains("(o.type = ? AND (1 = 1))")
    );
}

#[test]
fn a_list_is_an_or_of_its_entries_and_an_entry_the_host_does_not_read_adds_nothing() {
    let mut list = KindData::new("Plan", &TABLE, "title");
    list.sees = vec![
        fs_format_fsp::Sees::Shared,
        fs_format_fsp::Sees::Native,
        fs_format_fsp::Sees::Flag("open".into()),
    ];
    let (clause, values) = Seen::of_kind(&list, &who(), 0).clause();
    assert!(
        clause.contains("(1 = 1) OR EXISTS") || clause.contains("1 = 1 OR EXISTS"),
        "{clause}"
    );
    assert!(clause.contains("t.open = 1"), "{clause}");
    assert_eq!(values.len(), 2);
    let mut native = KindData::new("Plan", &TABLE, "title");
    native.sees = vec![fs_format_fsp::Sees::Native];
    assert_eq!(
        Seen::of_kind(&native, &who(), 0).clause().0,
        " AND (o.attributed_to_id = ?)"
    );
}
