//! The sample start: the records a module ships as `samples.toml`, made through the ordinary create into a FRESH store.
//!
//! The file is a read-only import (TOML, read once). Shape: an optional `source = "<name>"`, then one table array per kind, named by the
//! kind in kebab form (`Task` is `[[task]]`, `PersonSettings` is `[[person-settings]]`). A record holds its fields as the words of the
//! host take them: kebab names, part fields `<part>-<n>-<field>`, every value a text (a number, a boolean or a date is its text). The
//! key `id` is the stable name of the record in the set, never a field; a value `@name` is a reference to the record of that name made
//! EARLIER in the set. Anything else (a list, a table, a name used twice, a table that is no list of records) is refused.
//!
//! Every record goes through the same checks as a create and is written as a record of the fixed sample person ([`SAMPLE_PERSON`]); the
//! sample start exists only as a way to BUILD a host (`ObjectHost::new_with_samples`) and only in a build with the feature `samples`. The store must be empty:
//! a sample is never put into a real store. ANY error means no start: the caller drops the half-filled store (fail closed).
//!
//! Pattern: Parse, don't validate (the text becomes records or a named problem), Template over `create_for`.

use fs_core_objects_store::Store;
use fs_core_value::{ObjectId, PersonRef};
use toml::{Table, Value};

use fs_core_value::{PartyKind, Reference};

use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal};

/// The sample person: the owner of every sample record, a reference the door never issues. Nobody can pick another owner for a sample, and a
/// person reads the samples only by acting as this person (the sample or demo composition root signs its stamps as it).
pub const SAMPLE_PERSON: &str = "urn:uuid:00000000-0000-7000-8000-000000005a31";

fn sample_owner() -> PersonRef {
    PersonRef {
        id: Reference::parse(SAMPLE_PERSON)
            .unwrap_or_else(|_| unreachable!("a constant reference")),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

/// Why a sample start does not happen: a stable code, never a sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SampleProblem {
    /// The text is not TOML, a kind key is no list of records, a value has no text form, or a name is used twice.
    Shape(String),
    /// A table array names a kind the host does not serve.
    KindUnknown(String),
    /// A `@name` that no earlier record of the set carries.
    ReferenceUnknown(String),
    /// A record the create refused: the kind key, the place in the list (from 1) and the code of the refusal.
    Refused(String, usize, &'static str),
    /// The store holds objects already: a sample is never written into a real store.
    StoreNotEmpty,
    /// The kinds of the host are refused (a column with no wire spelling): the code of the refusal.
    Kinds(&'static str),
    /// The store could not be asked.
    Unavailable,
}

impl SampleProblem {
    /// The stable code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Shape(_) => "sample-shape",
            Self::KindUnknown(_) => "sample-kind-unknown",
            Self::ReferenceUnknown(_) => "sample-reference-unknown",
            Self::Refused(..) => "sample-refused",
            Self::StoreNotEmpty => "sample-store-not-empty",
            Self::Kinds(_) => "sample-kinds-refused",
            Self::Unavailable => "sample-unavailable",
        }
    }
}

/// One record of the set.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    key: String,
    name: Option<String>,
    fields: Vec<(String, String)>,
}

/// The records of one `samples.toml`, in file order per kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleSet {
    records: Vec<Record>,
}

/// The text of one scalar; `None` when the value is no scalar.
fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(t) => Some(t.clone()),
        Value::Integer(n) => Some(n.to_string()),
        Value::Float(n) => Some(n.to_string()),
        Value::Boolean(b) => Some(b.to_string()),
        Value::Datetime(d) => Some(d.to_string()),
        Value::Array(_) | Value::Table(_) => None,
    }
}

/// The key of a kind in the file: `PersonSettings` is `person-settings`.
fn sample_key(kind: &str) -> String {
    let mut out = String::new();
    for (i, c) in kind.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

impl SampleSet {
    /// The set of the text of a `samples.toml`.
    ///
    /// # Errors
    /// [`SampleProblem::Shape`] naming where the text is wrong.
    pub fn parse(text: &str) -> Result<Self, SampleProblem> {
        let shape = |at: &str| SampleProblem::Shape(at.to_owned());
        let root: Table = text.parse().map_err(|_| shape("not TOML"))?;
        let mut records = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for (key, value) in root {
            if key == "source" {
                if !matches!(value, Value::String(_)) {
                    return Err(shape("source"));
                }
                continue;
            }
            let Value::Array(list) = value else {
                return Err(shape(&key));
            };
            for entry in list {
                let Value::Table(table) = entry else {
                    return Err(shape(&key));
                };
                let mut record = Record {
                    key: key.clone(),
                    name: None,
                    fields: Vec::new(),
                };
                for (field, v) in table {
                    let t = text_of(&v).ok_or_else(|| shape(&format!("{key}.{field}")))?;
                    if field == "id" {
                        if names.contains(&t) {
                            return Err(shape(&format!("{key}.id used twice")));
                        }
                        names.push(t.clone());
                        record.name = Some(t);
                    } else {
                        record.fields.push((field, t));
                    }
                }
                records.push(record);
            }
        }
        Ok(Self { records })
    }

    /// How many records the set holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether the set holds no record (no sample start, never an error).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

impl ObjectHost {
    /// A host over `store` serving `kinds` that STARTS with the records of `set`, made as records of the SAMPLE PERSON ([`SAMPLE_PERSON`], fixed), at `now`,
    /// in file order. The sample start is only a way to build a host: it cannot be called on a host that already serves.
    ///
    /// The store must hold no object yet. ANY error means no start: nothing is rolled back here, the caller drops the store.
    ///
    /// # Errors
    /// [`SampleProblem`], with the code of the refusal that stopped it.
    pub async fn new_with_samples(
        store: Store,
        kinds: Vec<KindData>,
        set: &SampleSet,
        now: i64,
    ) -> Result<Self, SampleProblem> {
        let host = Self::new(store, kinds).map_err(|r| SampleProblem::Kinds(r.code()))?;
        host.seed(set, &sample_owner(), now).await?;
        Ok(host)
    }

    async fn seed(
        &self,
        set: &SampleSet,
        owner: &PersonRef,
        now: i64,
    ) -> Result<Vec<ObjectId>, SampleProblem> {
        if set.is_empty() {
            return Ok(Vec::new());
        }
        let rows = self
            .store
            .read()
            .await
            .query("SELECT 1 FROM objects LIMIT 1", Vec::new())
            .await
            .map_err(|_| SampleProblem::Unavailable)?;
        if !rows.is_empty() {
            return Err(SampleProblem::StoreNotEmpty);
        }
        let mut made: Vec<(String, ObjectId)> = Vec::new();
        let mut ids = Vec::with_capacity(set.len());
        let mut place: Vec<(String, usize)> = Vec::new();
        for record in &set.records {
            let n = if let Some((_, n)) = place.iter_mut().find(|(k, _)| *k == record.key) {
                *n += 1;
                *n
            } else {
                place.push((record.key.clone(), 1));
                1
            };
            let kind = self
                .kinds
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .find(|k| sample_key(&k.kind) == record.key)
                .cloned()
                .ok_or_else(|| SampleProblem::KindUnknown(record.key.clone()))?;
            let mut given = Vec::with_capacity(record.fields.len());
            for (field, value) in &record.fields {
                let value = match value.strip_prefix('@') {
                    Some(name) => made
                        .iter()
                        .find(|(m, _)| m == name)
                        .map(|(_, id)| id.to_string())
                        .ok_or_else(|| SampleProblem::ReferenceUnknown(name.to_owned()))?,
                    None => value.clone(),
                };
                given.push((field.clone(), value));
            }
            let done = self
                .create_for(
                    &kind.kind,
                    &given,
                    owner,
                    now,
                    fs_core_objects_store::Stamp::default(),
                )
                .await
                .map_err(|r: Refusal| SampleProblem::Refused(record.key.clone(), n, r.code()))?;
            if let Some(name) = &record.name {
                made.push((name.clone(), done.id));
            }
            ids.push(done.id);
        }
        Ok(ids)
    }
}
