//! [`ActorId`]: the typed id of who acted. Two spellings of one id can never be compared as two strings.
//!
//! Pattern: Newtype + smart constructor. It is the canonical `urn:uuid:` text of a UUID: parsed once at the edge (any case, with or
//! without the `urn:uuid:` prefix), stored and shown in one spelling.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::ModelError;
use crate::uuid_text;

/// Who acted (a person, an AI seat, a bot): the canonical `urn:uuid:` id of the actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActorId([u8; 16]);

impl ActorId {
    /// The id of 16 bytes; the nil id names nobody, so an unset field never reads as an actor.
    ///
    /// # Errors
    /// `Invalid` for the nil id.
    pub fn from_bytes(bytes: [u8; 16]) -> Result<Self, ModelError> {
        if bytes == [0; 16] {
            return Err(ModelError::Invalid("the nil id names no actor".to_owned()));
        }
        Ok(Self(bytes))
    }

    /// The 16 bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl fmt::Display for ActorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "urn:uuid:{}", uuid_text::hyphenated(&self.0))
    }
}

impl FromStr for ActorId {
    type Err = ModelError;
    fn from_str(text: &str) -> Result<Self, ModelError> {
        let bytes = uuid_text::parse(text)
            .ok_or_else(|| ModelError::Invalid(format!("`{text}` is no `urn:uuid:` id")))?;
        Self::from_bytes(bytes)
    }
}

impl Serialize for ActorId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ActorId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}
