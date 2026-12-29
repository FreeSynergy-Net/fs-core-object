//! The words of an activity kind as a word table (ADR 0086 addendum 2026-11-16) and the log table that points at it.
//!
//! Pattern: Value Object (const table specifications). `activity.kind` is a foreign key into `fs_word`, so a new kind is one more
//! `INSERT` step and never a table rebuild.

use super::spec::{
    Col,
    Logical::{Bool, Enum, Int, Iri, Ref, Text, Utc},
    Table,
};
use super::tables::ART;

/// The word set of the kinds of an activity (`fs_word.kind`, and `activity.kind_set`).
pub const SET: &str = "activity_kind";

/// Every kind an activity can have (AS2 names).
pub const ACTIVITY_KINDS: [&str; 13] = [
    "Create",
    "Update",
    "Delete",
    "Undo",
    "Invite",
    "Accept",
    "TentativeAccept",
    "Reject",
    "Add",
    "Remove",
    "Join",
    "Leave",
    "Move",
];

/// The word table: `(kind, code)` is the key; `builtin = 1` words are set by an `INSERT` step and cannot be deleted.
pub const ACTIVITY_WORD: Table = Table {
    name: "fs_word",
    cols: &[
        Col::req("kind", Text),
        Col::req("code", Text),
        Col::req("builtin", Bool),
        Col::opt("label", Text),
        Col::opt("sort", Int),
        Col::req("active", Bool),
    ],
    constraints: &["PRIMARY KEY (kind, code)"],
    indexes: &[],
};

/// The log: one row per action; `(kind_set, kind)` is a key into the word table. The stamp columns say where the change came from (the
/// parts of a `ChangeOrigin`), the command, the run and its step, and the revision the object had after the write; all optional (a part
/// nobody said is NULL, never an empty text). The changed fields are `activity_change` rows.
pub const ACTIVITY: Table = Table {
    name: "activity",
    cols: &[
        Col::req("id", Ref),
        Col::req("kind", Text),
        Col::req("object", Ref),
        Col::req("actor_id", Iri),
        Col::req("actor_kind", Enum(ART)),
        Col::opt("actor_frozen_copy", Ref),
        Col::req("at", Utc),
        Col::opt("target", Ref),
        Col::req("synced", Bool),
        Col::req("redacted", Bool),
        Col::req("explained", Bool),
        Col::req("kind_set", Text),
        Col::opt("origin_person", Iri),
        Col::opt("origin_program", Text),
        Col::opt("origin_instance", Text),
        Col::opt("origin_device", Text),
        Col::opt("command_key", Text),
        Col::opt("context", Text),
        Col::opt("step", Text),
        Col::opt("rev", Int),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
        "CHECK (kind_set = 'activity_kind')",
        "FOREIGN KEY (kind_set, kind) REFERENCES fs_word(kind, code)",
    ],
    indexes: &["CREATE INDEX IF NOT EXISTS activity_object ON activity (object, id)"],
};

/// The kinds of [`ACTIVITY_KINDS`] as built-in words.
pub const WORDS: &str = "INSERT INTO fs_word (kind, code, builtin, active) VALUES \
    ('activity_kind','Create',1,1),('activity_kind','Update',1,1),('activity_kind','Delete',1,1),\
    ('activity_kind','Undo',1,1),('activity_kind','Invite',1,1),('activity_kind','Accept',1,1),\
    ('activity_kind','TentativeAccept',1,1),('activity_kind','Reject',1,1),('activity_kind','Add',1,1),\
    ('activity_kind','Remove',1,1),('activity_kind','Join',1,1),('activity_kind','Leave',1,1),\
    ('activity_kind','Move',1,1)";
