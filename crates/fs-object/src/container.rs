//! The value types of the general container protocol: the words `items`, `item.put`, `item.move` and `item.remove` over two storage forms
//! ([`Storage`]), with a sparse [`OrderKey`], an opaque [`PageCursor`] and a [`Page`]. Values only: the words and the storage are the object
//! host's. The names are the ActivityStreams ones (`OrderedCollection`, `CollectionPage`).
//!
//! Pattern: Value Object with smart constructors; a keyset cursor (the last key and id of a page), never an offset.

use std::fmt;

use crate::ObjectId;

/// Where a container keeps its children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Storage {
    /// OWNED PARTS: ordered, bounded in number (`max`), no life or rights of their own, die with the container, stored in the container's
    /// own part table. A write needs write on the container.
    OwnedParts {
        /// The most parts one container may hold.
        max: u32,
    },
    /// MEMBERS: objects with their own life and rights, unbounded, linked by the `parent` field on the member; the children are a derived,
    /// paged view. A write needs write on the member (and, for a create or a move, on the target parent).
    Members,
}

impl Storage {
    /// Whether a child of this form may leave its container (only a member may change its parent; a part is copied and removed).
    pub const fn child_may_change_container(self) -> bool {
        matches!(self, Self::Members)
    }
}

/// Why an order key, a cursor or a page limit is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ContainerError {
    /// No key fits between the two neighbours; the order keys of the container need to be spread again (one bounded rewrite).
    NoRoom,
    /// A stored order key is not a key this type makes (zero or negative).
    BadKey,
    /// The cursor is not one this host made (wrong shape, wrong version).
    BadCursor,
    /// A page of no items was asked for.
    EmptyPage,
    /// A place this host does not know, or a place given where none applies (a replace keeps the part where it is).
    BadPlace,
}

impl ContainerError {
    /// The stable code of the refusal (never a sentence).
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoRoom => "order-no-room",
            Self::BadKey => "order-key-invalid",
            Self::BadCursor => "cursor-invalid",
            Self::EmptyPage => "page-empty",
            Self::BadPlace => "place-invalid",
        }
    }
}

impl fmt::Display for ContainerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for ContainerError {}

/// A sparse order key: a positive number with room between neighbours, so a reorder writes ONE row and never renumbers the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrderKey(i64);

impl OrderKey {
    /// The distance between two keys made one after the other.
    pub const GAP: i64 = 1 << 20;

    /// The key of the first child of an empty container.
    pub const fn first() -> Self {
        Self(Self::GAP)
    }

    /// A key read back from the store; refused when it is zero or negative.
    pub const fn from_stored(value: i64) -> Result<Self, ContainerError> {
        if value >= 1 {
            Ok(Self(value))
        } else {
            Err(ContainerError::BadKey)
        }
    }

    /// The number to store.
    pub const fn get(self) -> i64 {
        self.0
    }

    /// The key for a new child after the last one (`None` = the container is empty).
    pub fn after(last: Option<Self>) -> Result<Self, ContainerError> {
        match last {
            None => Ok(Self::first()),
            Some(Self(k)) => k
                .checked_add(Self::GAP)
                .map(Self)
                .ok_or(ContainerError::NoRoom),
        }
    }

    /// The key for a child between `low` (the neighbour before it, `None` = at the front) and `high` (the neighbour after it, `None` = at
    /// the end). `NoRoom` when the two keys are next to each other: the caller spreads the keys of the container, then asks again.
    pub fn between(low: Option<Self>, high: Option<Self>) -> Result<Self, ContainerError> {
        match (low, high) {
            (low, None) => Self::after(low),
            (None, Some(Self(h))) => {
                let k = h / 2;
                if k >= 1 {
                    Ok(Self(k))
                } else {
                    Err(ContainerError::NoRoom)
                }
            }
            (Some(Self(l)), Some(Self(h))) => {
                if h - l >= 2 {
                    Ok(Self(l + (h - l) / 2))
                } else {
                    Err(ContainerError::NoRoom)
                }
            }
        }
    }
}

/// Where a child goes among its neighbours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Place {
    /// At the front.
    First,
    /// At the end.
    Last,
    /// Right after this child.
    After(ObjectId),
}

/// An opaque cursor: the last order key and child id of a page, so the next page starts after it. A create or a remove during a long read
/// neither skips nor repeats a child. Its text is only for handing back to the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageCursor {
    key: OrderKey,
    id: ObjectId,
}

const CURSOR_PREFIX: &str = "c1.";

impl PageCursor {
    /// The cursor after the child `id` that sits at `key`.
    pub const fn after(key: OrderKey, id: ObjectId) -> Self {
        Self { key, id }
    }

    /// The order key the next page starts after.
    pub const fn key(&self) -> OrderKey {
        self.key
    }

    /// The child id the next page starts after (the tie-break among equal keys).
    pub const fn id(&self) -> ObjectId {
        self.id
    }

    /// The text of the cursor (to hand to a caller).
    pub fn to_text(&self) -> String {
        format!("{CURSOR_PREFIX}{}.{}", self.key.get(), self.id)
    }

    /// A cursor from its text; refused when it is not exactly the shape [`PageCursor::to_text`] makes.
    pub fn parse(text: &str) -> Result<Self, ContainerError> {
        let rest = text
            .strip_prefix(CURSOR_PREFIX)
            .ok_or(ContainerError::BadCursor)?;
        let (key, id) = rest.split_once('.').ok_or(ContainerError::BadCursor)?;
        let key: i64 = key.parse().map_err(|_| ContainerError::BadCursor)?;
        let key = OrderKey::from_stored(key).map_err(|_| ContainerError::BadCursor)?;
        let id = id
            .parse::<ObjectId>()
            .map_err(|_| ContainerError::BadCursor)?;
        let cursor = Self { key, id };
        // One spelling per cursor: a text that parses to another text is not ours.
        if cursor.to_text() == text {
            Ok(cursor)
        } else {
            Err(ContainerError::BadCursor)
        }
    }
}

/// How many children one page holds: what the caller asked for, cut to the upper bound that comes from data, at least one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageLimit(usize);

impl PageLimit {
    /// The limit for `asked` children under the bound `upper` (a bound of 0 or an `asked` of 0 is refused).
    pub const fn cut(asked: usize, upper: usize) -> Result<Self, ContainerError> {
        if asked == 0 || upper == 0 {
            return Err(ContainerError::EmptyPage);
        }
        Ok(Self(if asked < upper { asked } else { upper }))
    }

    /// The number of children.
    pub const fn get(self) -> usize {
        self.0
    }
}

/// One page of children (`CollectionPage`): the items and the cursor of the next page, `None` at the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    /// The children of this page, in order.
    pub items: Vec<T>,
    /// Where the next page starts; `None` = the end.
    pub next: Option<PageCursor>,
}
