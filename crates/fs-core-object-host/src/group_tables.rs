//! The tables the group words own, registered with the store the first time a group word writes: the PEOPLE of a group (one row per
//! edge, unique by (group, person)) and the CONSENTS (a pending invitation, or a person's own request to join, that a person edge needs
//! before the host writes it: nobody enters a group by another's act alone).
//!
//! A person is a reference (an IRI) of the person's own, not an object of this store, so the person columns are IRIs.
//!
//! Pattern: a host-owned domain, registered lazily (`OnceCell`); the rows are built here, never by the words themselves.

use fs_core_value::{ObjectId, PersonRef};
use fs_objects::codec::{id_value, int, text};
use fs_objects::spec::Logical::{Enum, Iri, Ref, Utc};
use fs_objects::{Col, Domain, RowWrite, Step, Table};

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

static DOMAIN: Domain = Domain::new(
    "fs_group",
    "the people of the groups and the consents they wait for",
    &[PERSON, CONSENT],
    &[Step::Create(&[PERSON, CONSENT])],
);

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
