//! The object host: the words `create` and `list` for the records of a kind, on the object store.
//!
//! A kind is described as data ([`KindData`]): its name, the typed table that holds its records and the column that names a record.
//! `create` checks every field against its column, writes the envelope, the record row and the activity in ONE unit, and says the
//! id and the revision. `list` pages the live records of a kind by name and shows their fields as text.
//!
//! The host knows no wire form. Who acts comes ONLY from the door's `Verified` call: a write takes the `WriteGrant` (so it cannot run
//! on a stamp fit only for reading), a list takes the `Verified`; the person and the sight are built inside, never handed in. The
//! caller gives the time in milliseconds and turns [`Created`] and [`RecordsPage`] into the answer. Refusals are [`Refusal`] with a stable code.
//!
//! Pattern: Facade over the store (one object per host), Value object (`KindData`, `Created`, `RecordsPage`).

#![deny(missing_docs)]
#![warn(clippy::pedantic)]
#![allow(clippy::missing_errors_doc, clippy::must_use_candidate)]

mod absent;
mod caller;
mod change_rows;
mod clock;
mod column_history;
mod content;
#[cfg(test)]
mod content_bound_tests;
mod content_measure;
mod content_port;
mod content_replace;
#[cfg(test)]
mod content_tests;
mod create_prepared;
mod extends;
mod extra;
mod feed;
mod fields;
mod follows;
mod group_last_owner;
mod group_lists;
mod group_manage;
mod group_managers;
mod group_managers_tables;
mod group_nest;
mod group_nest_reads;
mod group_page;
mod group_person_unit;
mod group_release;
mod group_spec;
mod group_tables;
mod group_walk;
mod group_words;
mod host;
mod host_rows;
mod item_batch;
mod item_batch_ops;
mod item_batch_rows;
mod item_place;
mod item_plans;
mod item_words;
mod items;
mod kind_checks;
mod kind_data;
mod kind_offers;
mod kind_register;
mod layer;
mod layer_read;
mod layer_write;
mod link_fields;
mod live_fields;
mod member_format;
mod member_import;
mod member_keys;
mod member_list;
mod member_move;
mod member_tables;
mod member_walk;
mod members;
mod module;
mod module_add;
mod module_build;
mod module_create;
mod module_guard_member;
mod module_hist;
mod module_key;
mod module_plan;
mod module_read;
mod module_service;
mod module_sheet_keys;
mod module_types;
mod module_unit;
mod module_unit_types;
mod module_write;
pub mod offer;
mod one_per_owner;
mod part_append;
mod part_rules;
mod parts;
mod person_feed;
mod purge;
mod purge_sweep;
#[cfg(test)]
mod purge_sweep_tests;
#[cfg(test)]
mod purge_tests;
mod rank;
mod record_by_name;
mod record_get;
mod run_log;
mod served;
#[cfg(test)]
mod served_tests;
mod unique;
#[cfg(test)]
extern crate self as fs_core_objects_host;
#[cfg(test)]
mod feed_tests;
#[cfg(test)]
mod group_guard_tests;
#[cfg(test)]
mod group_last_owner_tests;
#[cfg(test)]
mod group_managers_fixture;
#[cfg(test)]
mod group_managers_rights_tests;
#[cfg(test)]
mod group_managers_seq_tests;
#[cfg(test)]
mod group_managers_words_tests;
#[cfg(test)]
mod group_nest_tests;
#[cfg(test)]
mod group_race_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod key_tests;
#[cfg(test)]
mod layer_read_tests;
#[cfg(test)]
mod layer_tests;
#[cfg(test)]
mod layer_write_tests;
#[cfg(test)]
mod module_guard_member_tests;
#[cfg(test)]
mod module_trash_tests;
#[cfg(test)]
mod module_write_tests;
#[cfg(test)]
mod one_per_owner_tests;
#[cfg(test)]
mod person_feed_tests;
#[cfg(test)]
mod race_tests;
mod ref_spec;
mod refusal;
mod refusal_code;
mod requirements;
#[cfg(feature = "samples")]
mod samples;
mod sight;
mod sight_rules;
#[cfg(test)]
mod sight_tests;
mod sql_words;
#[cfg(test)]
mod stamp_tests;
#[cfg(test)]
#[path = "../tests/support/mod.rs"]
mod support;
mod update;
mod update_plan;

pub use absent::ABSENT_FUNCTIONS;
pub use content::{
    CEILING_FLOOR, CEILING_TOP, ContentFault, ContentRead, ContentStore, ContentWriter, Measured,
    MediaFinder, UNPROVEN_MEDIA_TYPE,
};
pub use extends::ExtendsFault;
pub use feed::{FeedCursor, FeedEntry, FeedPage};
pub use follows::Follows;
pub use group_last_owner::{OtherPeople, last_owner_may_depart};
pub use group_manage::{GroupManage, ManageDecision, ManageRights, ManagersView};
pub use group_managers::GroupAt;
pub use group_page::{GroupPerson, GroupPersonsPage};
pub use group_spec::{GroupSpec, MAX_DEPTH_CEILING};
pub use host::{Created, ObjectHost, RecordRow, RecordsPage};
pub use item_batch_ops::{ItemOp, MAX_BATCH};
pub use items::Item;
pub use kind_checks::{check_kinds, check_tables};
pub use kind_data::KindData;
pub use layer::LayerSpec;
pub use layer_read::{LayerRef, Resolved, ResolvedPage};
pub use layer_write::CopyTo;
pub use link_fields::DANGLING;
pub use member_import::ImportOutcome;
pub use member_list::{Member, MembersPage};
pub use members::MemberSpec;
pub use module_key::ModuleKey;
pub use module_types::Limits;
pub use module_unit_types::{ModuleWrite, UnitDone};
pub use part_rules::{NamesRule, OneOfRule, PartRules};
pub use parts::PartSpec;
pub use purge::Purged;
pub use ref_spec::RefSpec;
pub use refusal::Refusal;
pub use run_log::{MAX_OUTCOME_BYTES, RunLogSpec, StepDone, StepRow};
#[cfg(feature = "samples")]
pub use samples::{SAMPLE_PERSON, SampleProblem, SampleSet};

/// Whether this build carries the sample start (feature `samples`): a normal build does not.
pub const HAS_SAMPLES: bool = cfg!(feature = "samples");
