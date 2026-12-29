//! The notice of a name the host does not serve: `not-built`, `not-installed`, `engine-limited`.
//!
//! Pattern: Value Object (the closed kind and the notice) + Facade (ONE raising place, [`NoticeRaiser`]) over two ports: what the
//! catalog says about a name ([`Providers`]) and where the one log row goes ([`NoticeLog`]). A notice is shown in place and the program
//! goes on: it is NOT a [`crate::Refusal`]. A real refusal (bad input, no right, an unknown or unseen record id) stays a refusal and is never
//! turned into a notice; only a NAME that a released description asked for and that nothing serves is one.
//!
//! The feature key (kind and name) is the wire type of the connection contract, used unchanged. The text is the shared text object
//! `notice.not-built` (arguments `kind` and `name`), never free text. The log row holds no person data: the text, the two arguments, the
//! program and its version (stamped by the door, never taken from the caller).

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};

pub use fs_connection_local_contract::{FeatureKey, FeatureKind, NOT_BUILT, NOTICE_TEXT};

/// One program version on one day: the table key of the rows written.
type DayKey = (String, String, u32);

/// The feature keys a row was written for (feature kind word, name).
type KeysWritten = HashSet<(&'static str, String)>;

/// The most DISTINCT feature keys one program version may write a row for in one day (a compiled ceiling: a broken or hostile description cannot
/// mint cards). The same key twice in a day is one row.
pub const ROWS_PER_PROGRAM_PER_DAY: usize = 200;

/// The most (program, version) days the table holds (a bound on the memory of the raiser): when it is still full after the old days are dropped, no more
/// rows are written that day (the notice is still shown).
const PROGRAM_DAYS_MAX: usize = 4096;

/// What kind of notice: a closed set; an unknown word from the wire is refused. A new kind is a breaking minor of this crate on purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NoticeKind {
    /// No released provider of the catalog declares the name: a card is made (once per feature key).
    NotBuilt,
    /// A released provider declares the name but it is not installed here: offers the installer, makes NO card.
    NotInstalled,
    /// The engine in use cannot draw or serve something the description asks for while another engine could: shown in place, NO card.
    EngineLimited,
}

impl NoticeKind {
    /// The word on the wire.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotBuilt => NOT_BUILT,
            Self::NotInstalled => "not-installed",
            Self::EngineLimited => "engine-limited",
        }
    }

    /// The kind of a wire word; an unknown word is `None` (refused, never guessed).
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        [Self::NotBuilt, Self::NotInstalled, Self::EngineLimited]
            .into_iter()
            .find(|kind| kind.as_str() == text)
    }

    /// Whether this kind may make a card (only `not-built` does).
    #[must_use]
    pub const fn makes_card(self) -> bool {
        matches!(self, Self::NotBuilt)
    }
}

/// A notice: its kind and what is not served.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    kind: NoticeKind,
    feature: FeatureKey,
}

impl Notice {
    /// The kind.
    #[must_use]
    pub const fn kind(&self) -> NoticeKind {
        self.kind
    }

    /// What is not served (the feature kind and the EXISTING name of the description that asked).
    #[must_use]
    pub const fn feature(&self) -> &FeatureKey {
        &self.feature
    }

    /// The name of the shared text object to show (its arguments are the feature kind word and the name).
    #[must_use]
    pub const fn text(&self) -> &'static str {
        NOTICE_TEXT
    }
}

/// What the catalog says about a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Provider {
    /// No description of the catalog declares it.
    Nobody,
    /// A RELEASED description declares it; `installed` says whether it is installed here.
    Released {
        /// The provider is installed on this machine.
        installed: bool,
    },
    /// Only an unreleased or local description declares it.
    Unreleased,
}

/// The port to the catalog: who declares a name. The host holds no catalog of its own.
pub trait Providers: Send + Sync {
    /// What the catalog says about `feature`.
    fn provider_of(&self, feature: &FeatureKey) -> Provider;
}

/// One row of the log of missing features: the text, its two arguments, and the program and version the door stamped. No person data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeRow {
    /// The text object name (always [`NOTICE_TEXT`]).
    pub text: &'static str,
    /// The feature key (its kind word and name are the two arguments).
    pub feature: FeatureKey,
    /// The program that asked, as the door stamped it.
    pub program: String,
    /// The version of that program, as the door stamped it.
    pub version: String,
}

/// The port to the log: ONE writer. Until the log module exists the host's own store holds the rows under the same kind name.
pub trait NoticeLog: Send + Sync {
    /// Writes one row.
    fn write(&self, row: &NoticeRow);
}

/// The asker of a name. Built ONLY from the door's stamp and the host clock, never from the input of a word.
#[derive(Clone, Copy, Debug)]
pub struct Asker<'a> {
    /// The program.
    pub program: &'a str,
    /// Its version.
    pub version: &'a str,
    /// The program stands in a RELEASED description of the catalog (a name of an unreleased or local description gives the notice but no row).
    pub released: bool,
    /// The day, as a number of days (the caller's clock), for the ceiling.
    pub day: u32,
}

/// The ONE place where a name that is not served becomes a notice, and where its one log row is written.
pub struct NoticeRaiser<'a> {
    providers: &'a dyn Providers,
    log: &'a dyn NoticeLog,
    day_rows: Mutex<HashMap<DayKey, KeysWritten>>,
}

impl<'a> NoticeRaiser<'a> {
    /// A raiser over the two ports.
    #[must_use]
    pub fn new(providers: &'a dyn Providers, log: &'a dyn NoticeLog) -> Self {
        Self {
            providers,
            log,
            day_rows: Mutex::new(HashMap::new()),
        }
    }

    /// The notice for a name nothing serves, or `None` when a provider is installed and the name is served after all (then the fault is
    /// not a notice and the caller keeps its refusal).
    ///
    /// `not-built` (no released provider) writes ONE row per (program, version, key) per day when the asker is released and the day ceiling holds; `not-installed` writes no row
    /// and makes no card; a name of an unreleased description gives the notice and no row.
    pub fn raise(&self, feature: FeatureKey, asker: &Asker<'_>) -> Option<Notice> {
        let provider = self.providers.provider_of(&feature);
        let kind = match provider {
            Provider::Released { installed: true } => return None,
            Provider::Released { installed: false } => NoticeKind::NotInstalled,
            Provider::Nobody | Provider::Unreleased => NoticeKind::NotBuilt,
        };
        let counts = kind.makes_card() && asker.released && provider != Provider::Unreleased;
        if counts && self.within_ceiling(asker, &feature) {
            self.log.write(&NoticeRow {
                text: NOTICE_TEXT,
                feature: feature.clone(),
                program: asker.program.to_owned(),
                version: asker.version.to_owned(),
            });
        }
        Some(Notice { kind, feature })
    }

    /// The notice of a thing the engine in use cannot serve while another could: shown in place, no row, no card.
    #[must_use]
    pub const fn engine_limited(feature: FeatureKey) -> Notice {
        Notice {
            kind: NoticeKind::EngineLimited,
            feature,
        }
    }

    /// Whether a row for this key is written now: the first time this day for this (program, version, key), the day holds fewer keys than the
    /// ceiling, and the table has room.
    fn within_ceiling(&self, asker: &Asker<'_>, feature: &FeatureKey) -> bool {
        let mut rows = self.day_rows.lock().unwrap_or_else(PoisonError::into_inner);
        let table_key = (
            asker.program.to_owned(),
            asker.version.to_owned(),
            asker.day,
        );
        if !rows.contains_key(&table_key) && rows.len() >= PROGRAM_DAYS_MAX {
            rows.retain(|(_, _, day), _| *day == asker.day);
            if rows.len() >= PROGRAM_DAYS_MAX {
                return false;
            }
        }
        let keys = rows.entry(table_key).or_default();
        if keys.len() >= ROWS_PER_PROGRAM_PER_DAY {
            return false;
        }
        keys.insert((feature.kind().as_str(), feature.name().to_owned()))
    }
}
