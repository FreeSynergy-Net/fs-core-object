//! The object store: typed tables, the envelope of an object, its activity log and the unit of write (moved from `fs-kernel-objects`, layer v5).

#![deny(missing_docs)]
#![warn(clippy::pedantic)]
// Pedantic lints that would only add noise to this small, documented API: every fallible fn returns the crate `Result`
// (documented once on `Error`), and the SQL layer converts between the database's `i64` and in-memory sizes where values
// are bounded by construction.
#![allow(
    clippy::missing_errors_doc,
    clippy::must_use_candidate,
    clippy::return_self_not_must_use,
    clippy::module_name_repetitions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::many_single_char_names
)]

pub mod codec;
pub mod column_kind;
pub mod conn;
pub mod containment;
pub mod envelope;
pub mod envelope_trash;
pub mod error;
pub mod hold;
pub mod id;
pub mod log;
pub mod log_codec;
pub mod migrate;
pub mod own;
pub mod purge;
pub mod read;
pub mod registry;
pub mod registry_rows;
pub mod schema;
pub mod spec;
pub mod stamp;
pub mod store;
pub mod tables;
pub mod tables_kind;
pub mod tables_more;
pub mod text;
pub mod typed;
pub mod unit;

pub use conn::Conn;
pub use error::{Error, Problem, Result};
pub use id::{new_id, new_id_above};
pub use migrate::Step;
pub use purge::Expiry;
pub use read::{Cursor, Listed, Page, Pointer, Sight, list, referencing};
pub use registry::{Child, Domain};
pub use spec::{Col, Logical, Table};
pub use stamp::Stamp;
pub use store::Store;
pub use unit::{
    Need, Put, Reading, Require, RowRemove, RowWrite, Unit, put_and_log, put_many_and_log,
};
