//! The answers of the host's `create` and `list`: the made record and the page of records.
//!
//! Pattern: Value object (plain answers, no behaviour).

use fs_core_objects_store::read::Cursor;
use fs_core_value::ObjectId;

/// What `create` made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Created {
    /// The id of the new record.
    pub id: ObjectId,
    /// Its revision after the write (the first).
    pub revision: u64,
}

/// One record of a page: its id, name, revision and the fields as text (a field nobody said is absent).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordRow {
    /// The id.
    pub id: ObjectId,
    /// The name.
    pub name: String,
    /// The revision.
    pub revision: u64,
    /// The fields in column order: name and text.
    pub values: Vec<(String, String)>,
}

/// A page of records of one kind, in name order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordsPage {
    /// The records.
    pub records: Vec<RecordRow>,
    /// Where the next page starts; `None` = the end.
    pub next: Option<Cursor>,
}
