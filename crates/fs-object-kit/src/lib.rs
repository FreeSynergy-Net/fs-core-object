//! The rig of the rows of a module sheet. A module repo (a starter, a session that owns a sheet) writes its rows against this: load the
//! `commands.toml` of a folder, register its kinds on an object host with an in-memory content store, and call the host as a person, as a
//! bot or as a run. Test use only: the signing key of the doors is fixed and PUBLIC once this crate is published (`test_verifying_key()`),
//! so a production door must refuse it as a trust root (a row in the door repo, before the first tag of this crate); nothing here belongs
//! in a running host.

pub mod archive;
pub mod door;
pub mod memory;
pub mod sheet;

pub use archive::{ArchiveFault, check_archive_package};
pub use door::{
    bot, call, me, person, run_call, run_call_as, stamp_signed_with_the_test_key,
    test_verifying_key,
};
pub use memory::{HeadFinder, Memory, MemoryStore};
pub use sheet::{Rig, RigFault, load_sheet};
