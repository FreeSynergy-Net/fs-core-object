//! The tables of the store itself (registry, step fingerprints, shared object tables) as the reserved domain `fs_`.
//!
//! Pattern: Value Object (const specifications and the own domain built from them).

use super::migrate::Step;
use super::registry::Domain;
use super::spec::{
    Col,
    Logical::{Bool, Int, Text, Utc},
    Table,
};
use super::tables::{ACTIVITY_CHANGE, OBJECTS, SETTING};
use super::tables_kind::{ACTIVITY, ACTIVITY_WORD, WORDS};
use super::tables_more::{
    META, OBJECT_CONTAINMENT, OBJECT_HOLD, OBJECT_ORIGIN, OBJECT_ORIGINAL, PURGED_OBJECTS,
    UNLOGGED_IDS,
};

/// The registry's own tables.
pub const FS_DOMAIN: Table = Table {
    name: "fs_domain",
    cols: &[
        Col::req("prefix", Text),
        Col::req("version", Int),
        Col::req("description", Text),
        Col::req("applied", Utc),
    ],
    constraints: &["PRIMARY KEY (prefix)"],
    indexes: &[],
};
/// One row per column of every registered table.
pub const FS_COLUMN: Table = Table {
    name: "fs_column",
    cols: &[
        Col::req("domain", Text),
        Col::req("tbl", Text),
        Col::req("col", Text),
        Col::req("logical", Text),
        Col::req("nullable", Bool),
        Col::req("derived", Bool),
    ],
    constraints: &["PRIMARY KEY (domain, tbl, col)"],
    indexes: &[],
};

/// The fingerprint of every applied step (reordered, inserted or changed steps are found by it).
pub const FS_STEP: Table = Table {
    name: "fs_step",
    cols: &[
        Col::req("domain", Text),
        Col::req("seq", Int),
        Col::req("fingerprint", Text),
    ],
    constraints: &[
        "PRIMARY KEY (domain, seq)",
        "CHECK (length(fingerprint) = 64 AND fingerprint NOT GLOB '*[^0-9a-f]*')",
    ],
    indexes: &[],
};

/// The tables of the store itself, parents first.
const OWN_TABLES: [Table; 15] = [
    SETTING,
    OBJECTS,
    ACTIVITY_WORD,
    ACTIVITY,
    ACTIVITY_CHANGE,
    PURGED_OBJECTS,
    UNLOGGED_IDS,
    META,
    OBJECT_ORIGINAL,
    OBJECT_ORIGIN,
    OBJECT_HOLD,
    OBJECT_CONTAINMENT,
    FS_DOMAIN,
    FS_COLUMN,
    FS_STEP,
];
const OWN_STEPS: [Step; 3] = [
    Step::Create(&OWN_TABLES),
    // ADR 0030: the original is never rewritten (only the final delete of the object removes it, by cascade).
    Step::Sql(
        "CREATE TRIGGER object_original_immutable BEFORE UPDATE ON object_original \
         BEGIN SELECT RAISE(ABORT, 'the original is immutable'); END",
    ),
    // The kinds of an activity as built-in words.
    Step::Sql(WORDS),
];
/// The steps of the store's own domain, in order.
#[must_use]
pub const fn steps() -> &'static [Step] {
    &OWN_STEPS
}
pub(super) const OWN_DOMAIN: Domain = Domain::new(
    super::registry::OWN,
    "tables of the store itself",
    &OWN_TABLES,
    &OWN_STEPS,
);
