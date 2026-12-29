//! The table of the managers hop: ONE row per group that names another group as its managers group. The members of that group (effective,
//! one hop only) may write the people of the group beside its owner; the managers group's own managers have no right on it.
//!
//! The row is host-written only (the words in `group_managers.rs`): the row id IS the group, so a group has at most one row, and the
//! row goes with the group (a purge of the group removes it). A managers group that is trashed or purged is simply no managers (see
//! `group_manage.rs`): the row stays, the right is read as absent.
//!
//! Pattern: a host-owned domain, registered the first time a word reads or writes it (the registration is idempotent).

use fs_core_objects_store::codec::{id_value, int, text};
use fs_core_objects_store::spec::Logical::{Iri, Ref, Utc};
use fs_core_objects_store::{Col, Domain, RowWrite, Step, Table};
use fs_core_value::{ObjectId, PersonRef};

use crate::{ObjectHost, Refusal};

/// The managers of the groups: `id` and `object` are the group, `managers` the managers group, `set_by` the owner who set it.
pub(crate) const MANAGERS: Table = Table {
    name: "fs_gmgr_managers",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("managers", Ref),
        Col::req("set_by", Iri),
        Col::req("set_at", Utc),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
        "CHECK (id = object)",
    ],
    indexes: &["CREATE INDEX fs_gmgr_by_managers ON fs_gmgr_managers (managers)"],
};

static DOMAIN: Domain = Domain::new(
    "fs_gmgr",
    "the managers group of a group (one hop)",
    &[MANAGERS],
    &[Step::Create(&[MANAGERS])],
);

/// The row that names `managers` the managers group of `group` (written over the row that is there, if any).
pub(crate) fn managers_row<'a>(
    group: ObjectId,
    managers: ObjectId,
    by: &PersonRef,
    now: i64,
) -> RowWrite<'a> {
    RowWrite {
        table: &MANAGERS,
        key: &["id"],
        values: vec![
            id_value(group),
            id_value(group),
            id_value(managers),
            text(&by.id.canonical()),
            int(now),
        ],
    }
}

impl ObjectHost {
    /// Registers the managers table. Idempotent: a registered domain at its last step is only read, so every word may call it.
    pub(crate) async fn group_managers_tables(&self, now: i64) -> Result<(), Refusal> {
        self.store
            .register_module_domain(&DOMAIN, now)
            .await
            .map_err(|_| Refusal::Unavailable)
    }
}
