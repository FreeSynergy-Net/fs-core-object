//! One single `MessageFormat` 2 message as `Words`: what one entry of a language map of a text object holds (feature `compile`).
//!
//! Pattern: Adapter – `Mf2Texts` of one language with one message; the maker that a text object reader asks (`Mf2Patterns`) lives in
//! `fs-object-text`, which sits above this crate, so no type of it is named here.

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use fs_core_object_text::TextId;
use fs_object_language_tag::Language as Tag;

use crate::Mf2Texts;
use crate::backend::Compiled;
use crate::date_data::registry_for;
use crate::texts;

/// The longest message taken, in bytes: the longest multi-line text object (65 536 characters, at most four bytes each). Imported texts are untrusted, so
/// a longer one is refused BEFORE it reaches the compiler of `mf2`.
pub const MESSAGE_MAX_BYTES: usize = 4 * 65_536;

/// A message that is blank, too long or is no `MessageFormat` 2 message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageRefused;

impl fmt::Display for MessageRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a MessageFormat 2 message")
    }
}

impl std::error::Error for MessageRefused {}

impl Mf2Texts {
    /// The texts of ONE message `written` in `language`, known as `id`. Dates are neutral, as with all sources.
    ///
    /// # Errors
    /// [`MessageRefused`] for a blank text, one longer than [`MESSAGE_MAX_BYTES`], or one that is no `MessageFormat` 2 message.
    pub fn message(language: &Tag, id: &TextId, written: &str) -> Result<Self, MessageRefused> {
        let tag = language.as_str().to_owned();
        if written.trim().is_empty() || written.len() > MESSAGE_MAX_BYTES {
            return Err(MessageRefused);
        }
        let compiled = mf2::compile_str(written, &tag).map_err(|_| MessageRefused)?;
        let key = id.as_str().to_owned();
        Ok(Self {
            chain: vec![texts::Language {
                tag: tag.clone(),
                messages: Box::new(Compiled {
                    tag,
                    messages: HashMap::from([(key.clone(), written.to_owned())]),
                    cache: Mutex::new(HashMap::from([(key, Some(compiled))])),
                }),
                registry: registry_for(false),
            }],
        })
    }
}
