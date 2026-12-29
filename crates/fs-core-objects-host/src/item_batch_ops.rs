//! The values of a batch: one operation (`ItemOp`), how the batch writes (`Apply`) and the refusal of one attempt (`Tried`).
//!
//! Pattern: Value objects of `item_batch`.

use fs_core_objects::Place;
use fs_core_value::ObjectId;

use crate::Refusal;
use crate::item_plans::Act;

/// How a batch writes: the caller's revision, the record fields, the read-only names a module word may write, and the module that writes.
pub(crate) struct Apply<'a> {
    pub(crate) expect: Option<u64>,
    pub(crate) own: &'a [(String, String)],
    pub(crate) trusted: &'a [String],
    pub(crate) by: Option<&'a str>,
    pub(crate) stamp: fs_core_objects_store::Stamp,
}

/// One operation of a batch, on one part of the container.
#[derive(Clone, Debug)]
pub enum ItemOp {
    /// A new part at `place` (`item = None`), or the named fields of an existing part replaced (`item = Some((id, content_etag))`).
    Put {
        /// The part.
        part: String,
        /// The part row to replace and the content etag read for it; `None` makes a new one.
        item: Option<(ObjectId, String)>,
        /// Where a new part goes (`Place::Last` for a replace).
        place: Place,
        /// The fields, by their kebab names, as text.
        given: Vec<(String, String)>,
    },
    /// A part moved inside its container (the etag read for it).
    Move {
        /// The part.
        part: String,
        /// The part row and its etag.
        item: (ObjectId, String),
        /// Where it goes.
        place: Place,
    },
    /// A part removed (the etag read for it).
    Remove {
        /// The part.
        part: String,
        /// The part row and its etag.
        item: (ObjectId, String),
    },
}

/// The most operations of one batch, whatever the kind says (the unit stays bounded).
pub const MAX_BATCH: usize = 8192;

/// A refusal of one attempt, and whether the write lost a race on the container's revision (so a new read may succeed).
pub(crate) struct Tried(pub(crate) Refusal, pub(crate) bool);

impl From<Refusal> for Tried {
    fn from(r: Refusal) -> Self {
        Self(r, false)
    }
}

impl ItemOp {
    pub(crate) fn part(&self) -> &str {
        match self {
            Self::Put { part, .. } | Self::Move { part, .. } | Self::Remove { part, .. } => part,
        }
    }

    /// The part, the plan act and the given fields of the operation.
    pub(crate) fn split(&self) -> (&String, Act, &[(String, String)]) {
        match self {
            Self::Put {
                part,
                item,
                place,
                given,
            } => (part, Act::Put(item.clone(), *place), given.as_slice()),
            Self::Move { part, item, place } => {
                (part, Act::Move(item.0, item.1.clone(), *place), &[][..])
            }
            Self::Remove { part, item } => (part, Act::Remove(item.0, item.1.clone()), &[][..]),
        }
    }

    /// The existing row the operation names (`None` for a new part).
    pub(crate) fn item_id(&self) -> Option<ObjectId> {
        match self {
            Self::Put { item, .. } => item.as_ref().map(|i| i.0),
            Self::Move { item, .. } | Self::Remove { item, .. } => Some(item.0),
        }
    }
}
