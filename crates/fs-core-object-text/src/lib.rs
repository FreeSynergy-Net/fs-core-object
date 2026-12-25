//! The words of FreeSynergy, the part every window and every program needs: which language (`Locale`), which text
//! (`TextId`), what is filled in (`Args`), how a sentence is asked for (`Words`) and what comes back (`Said`); the date
//! names and the week start of a language.
//!
//! Pattern: Strategy (callers hold a `Words`; the renderers behind it are interchangeable). Moved from the frozen
//! `fs-kernel-words`, not copied.

#![deny(missing_docs)]
#![warn(clippy::pedantic)]
#![allow(clippy::must_use_candidate, clippy::module_name_repetitions)]

mod args;
mod date_names;
mod language_live;
mod locale;
mod said;
mod text_id;
mod week_start;
mod words;

pub use args::{Args, Value};
pub use date_names::{DateNames, Weekday, Width};
pub use language_live::{
    Follower, LanguageChoice, LanguageOwner, LanguageWindow, RevisionNotHigher, Shown,
};
pub use locale::{Locale, LocaleError};
pub use said::Said;
pub use text_id::TextId;
pub use week_start::{WEEK_START_CHOICES, with_week_start};
pub use words::Words;
