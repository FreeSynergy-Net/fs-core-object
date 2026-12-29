//! The identifier [`ActivityId`] (`UUIDv7`, ADR 0027). A refused input is a [`ModelError`](crate::ModelError).
//!
//! Pattern: Newtype - a distinct id type, so an object id can never be passed where an activity id is expected. The model makes no id:
//! ids come from the store's one id factory (`fs_core_objects_store::new_id`), the model only reads and shows them.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::uuid_text;
use crate::{ModelError, Result};

/// Identifier of an activity-log entry: `UUIDv7`, so id order is log order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActivityId([u8; 16]);

impl ActivityId {
    /// The id of 16 bytes; only version 7 is accepted (ADR 0027).
    pub fn from_bytes(bytes: [u8; 16]) -> Result<Self> {
        if bytes[6] >> 4 == 7 {
            Ok(Self(bytes))
        } else {
            Err(ModelError::Invalid(format!(
                "{} is not a UUIDv7",
                uuid_text::hyphenated(&bytes)
            )))
        }
    }

    /// The 16 bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl fmt::Display for ActivityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&uuid_text::hyphenated(&self.0))
    }
}

impl FromStr for ActivityId {
    type Err = ModelError;
    fn from_str(s: &str) -> Result<Self> {
        let bytes =
            uuid_text::parse(s).ok_or_else(|| ModelError::Invalid(format!("`{s}` is no UUID")))?;
        Self::from_bytes(bytes)
    }
}

impl Serialize for ActivityId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ActivityId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        String::deserialize(d)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}
