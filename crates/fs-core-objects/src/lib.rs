//! `fs-core-objects`: the data types of the FreeSynergy object model, without a store.
//!
//! The ids ([`ObjectId`], [`ActivityId`], `UUIDv7`, ADR 0027) and the ActivityStreams 2.0 [`Envelope`]
//! (ADR 0020). Programs and wire crates that only name an object (for example `fs-rpc`) depend on this crate and
//! pull in no database, no runtime. The store itself is `fs-core-objects-store`, which uses these types and does not re-export them.
//!
//! The object contract (additive since 0.7.1): a [`Kind`] brings a name, a version and a built-in check; an [`Object`]
//! is made only through [`Object::make`] (or read back through [`Object::restore_from`] and serde, which run the
//! check again), and the record words ([`Word`]: create, change, delete, restore, purge) are inherent methods of
//! `Object` that return a [`WritePlan`] and touch no store. The check is sealed by a [`CheckToken`] that only the
//! contract can build. The rules of rights, sight, history and lock are sealed parts that arrive in later steps.
//!
//! Pattern: Newtype + plain data for the ids and the envelope; Smart constructor + sealed Template method for the
//! contract (a kind implements the check, only the contract calls it).

#![deny(missing_docs)]
#![warn(clippy::pedantic)]
#![allow(
    clippy::must_use_candidate,
    clippy::missing_errors_doc,
    clippy::module_name_repetitions
)]

mod actor;
mod annotation;
mod composite;
mod composite_words;
mod container;
mod declaration;
mod digest;
mod door;
mod envelope;
mod error;
mod ids;
mod kind;
mod lens;
mod lift;
mod live;
mod marking;
mod narrowing;
mod object;
mod opaque;
mod order_key;
mod provenance;
mod reference;
mod share;
mod slots;
mod uuid_text;
mod words;

pub use actor::ActorId;
pub use annotation::{Annotation, AnnotationParts, Motivation, StoredAnnotation, Target};
pub use composite::{
    Composite, CompositeError, CompositeKind, Held, SlotSpec, at_least_as_strict_as_its_slots,
};
pub use composite_words::{CompositePlanned, CompositeWordError};
pub use container::{ContainerError, Page, PageCursor, PageLimit, Place, Storage};
pub use declaration::{
    AiCeiling, Declaration, RoleName, Share, Sight, SlotRule, Widens, declaration_of,
};
pub use digest::{BadDigest, BlockDigest, BlockDigestError, BlockParts, block_digest};
pub use door::{Acting, DoorProof, InPerson, Seat, StoreProof};
pub use envelope::{DpvCategory, Envelope, Timestamp};
pub use error::{ModelError, Result};
pub use fs_core_value::{ObjectId, Revision};
pub use ids::ActivityId;
pub use kind::{CheckToken, DEFAULT_MAX_RAW_BYTES, Declared, Kind, RAW_BYTES_CEILING};
pub use lens::{Lens, round_trip_holds};
pub use lift::{Lift, PutBack, PutBackError};
pub use live::{LiveRefusal, LiveSource};
pub use marking::Marking;
pub use narrowing::{
    Authority, Chooser, Floor, Narrowing, NarrowingError, NarrowingPoint, NarrowingRefusal,
    NarrowingRegistry,
};
pub use object::{Object, Planned};
pub use opaque::{
    BadFormatName, FormatName, MAX_OPAQUE_BYTES, MAX_OPAQUE_PARTS, OpaqueCaps, OpaqueKeep,
};
pub use order_key::OrderKey;
pub use provenance::Provenance;
pub use reference::ReferenceSpec;
pub use share::{ShareChoices, ShareError, ShareRow, SharedView};
pub use slots::{RowError, SlotError, SlotRow, SlotValue, Slots};
pub use words::{MakeError, Refusal, Refused, Word, WordError, WritePlan};
