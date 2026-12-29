//! The tables the group words own, registered with the store the first time a group word writes: the PEOPLE of a group (one row per
//! edge, unique by (group, person)) and the CONSENTS (a pending invitation, or a person's own request to join, that a person edge needs
//! before the host writes it: nobody enters a group by another's act alone).
//!
//! A person is a reference (an IRI) of the person's own, not an object of this store, so the person columns are IRIs.
//!
//! Pattern: a host-owned domain, registered lazily (`OnceCell`); the rows are built here, never by the words themselves.

use fs_core_objects_store::Reading;
use fs_core_objects_store::codec::{id_value, int, text};
use fs_core_objects_store::spec::Logical::{Enum, Int, Iri, Ref, Utc};
use fs_core_objects_store::{Col, Domain, RowWrite, Step, Table};
use fs_core_value::{ObjectId, PersonRef};

use crate::{ObjectHost, Refusal};

const CONSTRAINTS: &[&str] = &[
    "PRIMARY KEY (id)",
    "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
];

/// The words of how a consent came about: the group asked the person (`invitation`) or the person asked the group (`join-request`).
pub(crate) const CONSENT_WORDS: &[&str] = &["invitation", "join-request"];

/// The people of the groups: `id` is the edge, `object` the group (so a purge of the group removes its edges).
pub(crate) const PERSON: Table = Table {
    name: "fs_group_person",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("person", Iri),
        Col::req("added_by", Iri),
        Col::req("added_at", Utc),
    ],
    constraints: CONSTRAINTS,
    indexes: &[
        "CREATE UNIQUE INDEX fs_group_person_unique ON fs_group_person (object, person)",
        "CREATE INDEX fs_group_person_by_person ON fs_group_person (person, object)",
    ],
};

/// What the groups wait for: `object` is the group, `person` the person who must be in it, `via` how the consent came about.
pub(crate) const CONSENT: Table = Table {
    name: "fs_group_consent",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("person", Iri),
        Col::req("via", Enum(CONSENT_WORDS)),
        Col::req("made_by", Iri),
        Col::req("made_at", Utc),
    ],
    constraints: CONSTRAINTS,
    indexes: &["CREATE UNIQUE INDEX fs_group_consent_unique ON fs_group_consent (object, person)"],
};

/// The words of the direction a nest was asked for. The columns of a nest row are stored in the direction of the walk (the holder GAINS
/// the held group's people), so a top-down nest is stored reversed; the word is kept for the identity adapter.
pub(crate) const MODE_WORDS: &[&str] = &["flat", "bottom-up", "top-down"];

/// The nests: `object` is the holder (the group that gains the people of `held`), so a purge of the holder removes its rows.
pub(crate) const NEST: Table = Table {
    name: "fs_group_nest",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("held", Ref),
        Col::req("mode", Enum(MODE_WORDS)),
        Col::req("approved_by", Iri),
        Col::req("added_by", Iri),
        Col::req("added_at", Utc),
    ],
    constraints: CONSTRAINTS,
    indexes: &[
        "CREATE UNIQUE INDEX fs_group_nest_unique ON fs_group_nest (object, held)",
        "CREATE INDEX fs_group_nest_by_held ON fs_group_nest (held, object)",
    ],
};

/// The friend lists: a group lists another as an entry. Never walked, so a cycle here is harmless.
pub(crate) const LIST: Table = Table {
    name: "fs_group_list",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("held", Ref),
        Col::req("added_by", Iri),
        Col::req("added_at", Utc),
    ],
    constraints: CONSTRAINTS,
    indexes: &[
        "CREATE UNIQUE INDEX fs_group_list_unique ON fs_group_list (object, held)",
        "CREATE INDEX fs_group_list_by_held ON fs_group_list (held, object)",
    ],
};

/// The sequence of a group: `id` and `object` are the group. Every nest or release reads and bumps the sequence of both its ends and
/// reads that of every group its walks met, so two crossing nestings cannot both pass the cycle check.
pub(crate) const SEQ: Table = Table {
    name: "fs_group_seq",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("seq", Int),
    ],
    constraints: CONSTRAINTS,
    indexes: &[],
};

/// What the nests wait for: the approval of the holder's side, stored before the nest is written. `object` is the holder, `made_by` the
/// side that asked.
pub(crate) const APPROVAL: Table = Table {
    name: "fs_group_approval",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("held", Ref),
        Col::req("mode", Enum(MODE_WORDS)),
        Col::req("approved_by", Iri),
        Col::req("made_by", Iri),
        Col::req("made_at", Utc),
    ],
    constraints: CONSTRAINTS,
    indexes: &["CREATE UNIQUE INDEX fs_group_approval_unique ON fs_group_approval (object, held)"],
};

static DOMAIN: Domain = Domain::new(
    "fs_group",
    "the people of the groups, their nests and lists, and what they wait for",
    &[PERSON, CONSENT, NEST, LIST, SEQ, APPROVAL],
    &[
        Step::Create(&[PERSON, CONSENT]),
        Step::Create(&[NEST, LIST, SEQ, APPROVAL]),
    ],
);

/// The next sequence of `group` and the reading the write relies on (`seen` = what was read, `None` = no row yet).
pub(crate) fn seq_bump<'a>(group: ObjectId, seen: Option<i64>) -> (RowWrite<'a>, Reading<'a>) {
    let row = RowWrite {
        table: &SEQ,
        key: &["id"],
        values: vec![id_value(group), id_value(group), int(seen.unwrap_or(0) + 1)],
    };
    (row, seq_reading(group, seen))
}

/// The reading of the sequence of `group` alone (a group a walk met but the unit does not change).
pub(crate) fn seq_reading<'a>(group: ObjectId, seen: Option<i64>) -> Reading<'a> {
    Reading {
        table: &SEQ,
        id: group,
        column: "seq",
        value: seen,
    }
}

/// The row of a nest, in the direction of the walk (`holder` gains the people of `held`).
pub(crate) fn nest_row<'a>(
    edge: ObjectId,
    holder: ObjectId,
    held: ObjectId,
    mode: &str,
    approved_by: &str,
    by: &PersonRef,
    now: i64,
) -> RowWrite<'a> {
    RowWrite {
        table: &NEST,
        key: &["id"],
        values: vec![
            id_value(edge),
            id_value(holder),
            id_value(held),
            text(mode),
            text(approved_by),
            text(&by.id.canonical()),
            int(now),
        ],
    }
}

/// The row of a nest request approved by the holder's side (the flow that asks and approves writes it).
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the nesting request flow, a later head, writes it"
    )
)]
pub(crate) fn approval_row<'a>(
    id: ObjectId,
    holder: ObjectId,
    held: ObjectId,
    mode: &str,
    approved_by: &PersonRef,
    by: &PersonRef,
    now: i64,
) -> RowWrite<'a> {
    RowWrite {
        table: &APPROVAL,
        key: &["id"],
        values: vec![
            id_value(id),
            id_value(holder),
            id_value(held),
            text(mode),
            text(&approved_by.id.canonical()),
            text(&by.id.canonical()),
            int(now),
        ],
    }
}

/// The row of a listed group.
pub(crate) fn list_row<'a>(
    edge: ObjectId,
    holder: ObjectId,
    held: ObjectId,
    by: &PersonRef,
    now: i64,
) -> RowWrite<'a> {
    RowWrite {
        table: &LIST,
        key: &["id"],
        values: vec![
            id_value(edge),
            id_value(holder),
            id_value(held),
            text(&by.id.canonical()),
            int(now),
        ],
    }
}

/// The row of a person's place in a group.
pub(crate) fn person_row<'a>(
    edge: ObjectId,
    group: ObjectId,
    person: &PersonRef,
    by: &PersonRef,
    now: i64,
) -> RowWrite<'a> {
    RowWrite {
        table: &PERSON,
        key: &["id"],
        values: vec![
            id_value(edge),
            id_value(group),
            text(&person.id.canonical()),
            text(&by.id.canonical()),
            int(now),
        ],
    }
}

/// The row of a consent: `via` is one of [`CONSENT_WORDS`].
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the consent flow, the next head, writes it")
)]
pub(crate) fn consent_row<'a>(
    id: ObjectId,
    group: ObjectId,
    person: &PersonRef,
    via: &str,
    by: &PersonRef,
    now: i64,
) -> RowWrite<'a> {
    RowWrite {
        table: &CONSENT,
        key: &["id"],
        values: vec![
            id_value(id),
            id_value(group),
            text(&person.id.canonical()),
            text(via),
            text(&by.id.canonical()),
            int(now),
        ],
    }
}

impl ObjectHost {
    /// Registers the group tables once per host.
    pub(crate) async fn group_tables(&self, now: i64) -> Result<(), Refusal> {
        self.group_tables
            .get_or_try_init(|| async {
                self.store
                    .register_module_domain(&DOMAIN, now)
                    .await
                    .map_err(|_| Refusal::Unavailable)
            })
            .await?;
        Ok(())
    }
}
