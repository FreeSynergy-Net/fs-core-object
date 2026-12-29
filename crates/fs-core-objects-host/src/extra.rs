//! What a word adds to the unit of `create` or `update` beyond the record's own rows: a preset object id, more rows (the member words'
//! name row and tree sequence) and the readings the unit relies on.
//!
//! Pattern: Parameter object with a default (nothing extra).

use fs_core_objects_store::{Reading, RowWrite};
use fs_core_value::ObjectId;

/// The extras of one unit.
#[derive(Default, Debug)]
pub(crate) struct Extra<'a> {
    /// The id of the new object, when the word needs it before the unit is built (a name row carries it).
    pub(crate) object: Option<ObjectId>,
    /// Rows written after the record's own.
    pub(crate) rows: Vec<RowWrite<'a>>,
    /// Values read earlier that must still hold at the write.
    pub(crate) readings: Vec<Reading<'a>>,
    /// The stamp of the unit (who, in which run): the way a write came, for the log.
    pub(crate) stamp: fs_core_objects_store::Stamp,
    /// The actor id (text) that fills the kind's `computed_actor` columns: set only by `module_write_create`, from the stamp.
    pub(crate) computed_by: Option<String>,
    /// More log lines of the unit (the way a write came).
    pub(crate) changes: Vec<fs_core_objects_store::log::FieldChange>,
    /// The write is a word of a MODULE (its key held): the generic `create` and `update` sets of the kind need not be offered, the key is the
    /// capability. The generic words of a person never set it.
    pub(crate) native: bool,
}
