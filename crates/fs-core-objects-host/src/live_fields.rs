//! The live fields of the host: a field of a kind that no write sets and that `get` fills at read time from a registered native source.
//!
//! Pattern: Registry of Ports (one source per (kind, field)); the read path asks AFTER the sight check, in field-name order.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use fs_core_objects::{LiveRefusal, LiveSource};

use crate::module_key::ModuleKey;
use crate::{ObjectHost, Refusal};

/// One registered source with its in-flight flag: a source that is still reading (a hung one) is never asked a second time.
#[derive(Clone)]
pub(crate) struct Registered {
    source: Arc<dyn LiveSource>,
    in_flight: Arc<AtomicBool>,
}

/// The registered sources, by (kind, field).
#[derive(Default)]
pub(crate) struct LiveFields {
    sources: Mutex<BTreeMap<(String, String), Registered>>,
}

impl LiveFields {
    /// The sources of `kind` in field-name order.
    pub(crate) fn of_kind(&self, kind: &str) -> Vec<(String, Registered)> {
        self.sources
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|((k, _), _)| k == kind)
            .map(|((_, field), entry)| (field.clone(), entry.clone()))
            .collect()
    }
}

/// The longest field name (characters).
const FIELD_NAME_MAX: usize = 64;

/// A checked field name: lower-case ASCII words (letters, digits) joined by single `-`, no `-` at either end, at most [`FIELD_NAME_MAX`] long.
fn is_field_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= FIELD_NAME_MAX
        && name.split('-').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// Whether `name` is spelled like a value of a part of the kind (`<part>-<number>-<field>`): `get` answers those, so a live field of that
/// spelling would make `get` answer two values of one name.
fn in_part_space(spec: &crate::KindData, name: &str) -> bool {
    spec.parts.iter().any(|part| {
        name.strip_prefix(part.name.as_str())
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|rest| {
                let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                digits > 0 && rest[digits..].starts_with('-')
            })
    })
}

/// How long a source may take to answer (it runs off the async threads, so a slow source never holds the store or the runtime).
pub(crate) const LIVE_DEADLINE: std::time::Duration = std::time::Duration::from_millis(250);

/// The longest text a source may answer (characters); a longer answer is no answer.
pub(crate) const LIVE_TEXT_MAX: usize = 1024;

/// Asks one source: off the async threads, within [`LIVE_DEADLINE`], and its text within [`LIVE_TEXT_MAX`]. Too slow, too long or a source that
/// panicked is `Silent`: nothing is shown as if the source had answered. One read per source is in flight at a time: while an earlier read
/// has not returned (a hung source keeps its blocking thread), a further ask is `Silent` at once and starts no new thread.
pub(crate) async fn ask(entry: Registered) -> Result<String, LiveRefusal> {
    if entry
        .in_flight
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(LiveRefusal::Silent);
    }
    let Registered { source, in_flight } = entry;
    let asked = tokio::task::spawn_blocking(move || {
        let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| source.read()));
        in_flight.store(false, Ordering::Release);
        answer
    });
    match tokio::time::timeout(LIVE_DEADLINE, asked).await {
        Ok(Ok(Ok(Ok(text)))) if text.chars().count() <= LIVE_TEXT_MAX => Ok(text),
        Ok(Ok(Ok(Err(state)))) => Err(state),
        _ => Err(LiveRefusal::Silent),
    }
}

impl ObjectHost {
    /// Registers the native `source` of the live field `field` of the kind `kind` of the module that holds `key`: the key of ANOTHER module is
    /// refused (`module-key-wrong`), so no code that holds the host can make another module's records show text that module never wrote.
    /// A live field is shown by `get` after the stored fields and is never listed, sorted or filtered; a write cannot name it (it is no column).
    ///
    /// # Errors
    /// [`Refusal::UnknownKind`]; [`Refusal::ModuleKeyWrong`] when the kind is not of the module of `key`; [`Refusal::LiveField`] when the kind
    /// already has a column or a live source of that name, or the name is empty.
    pub fn register_live_as(
        &self,
        kind: &str,
        field: &str,
        key: &ModuleKey,
        source: Arc<dyn LiveSource>,
    ) -> Result<(), Refusal> {
        let spec = self.kind(kind)?;
        if spec.module.as_deref() != Some(key.prefix()) {
            return Err(Refusal::ModuleKeyWrong);
        }
        self.add_live(&spec, field, source)
    }

    /// The same for a kind described in CODE (no module): wired by the composition root while it builds the host (it takes the host by value, so
    /// nothing can call it on a host that is already shared). A kind of a module is refused (`module-key-wrong`): it needs its module's key.
    ///
    /// # Errors
    /// [`Refusal::UnknownKind`]; [`Refusal::ModuleKeyWrong`] for a module kind; [`Refusal::LiveField`] as for `register_live_as`.
    pub fn with_live(
        self,
        kind: &str,
        field: &str,
        source: Arc<dyn LiveSource>,
    ) -> Result<Self, Refusal> {
        let spec = self.kind(kind)?;
        if spec.module.is_some() {
            return Err(Refusal::ModuleKeyWrong);
        }
        self.add_live(&spec, field, source)?;
        Ok(self)
    }

    fn add_live(
        &self,
        spec: &crate::KindData,
        field: &str,
        source: Arc<dyn LiveSource>,
    ) -> Result<(), Refusal> {
        if !is_field_name(field)
            || in_part_space(spec, field)
            || spec
                .table
                .cols
                .iter()
                .any(|c| c.name.replace('_', "-") == field)
        {
            return Err(Refusal::LiveField(field.to_owned()));
        }
        let mut sources = self
            .live
            .sources
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let key = (spec.kind.clone(), field.to_owned());
        if sources.contains_key(&key) {
            return Err(Refusal::LiveField(field.to_owned()));
        }
        sources.insert(
            key,
            Registered {
                source,
                in_flight: Arc::new(AtomicBool::new(false)),
            },
        );
        Ok(())
    }
}
