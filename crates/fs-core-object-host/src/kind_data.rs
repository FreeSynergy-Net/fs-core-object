//! `KindData`: the one type of a kind, with the builder methods a test or a sheet reader uses.
//!
//! Pattern: Value Object with a Builder - plain data about a kind, built by chained methods.

use fs_objects::Table;

use crate::parts::{PartSpec, RefSpec};

/// What the host knows about one kind: data, never code. The one type of a kind; a module's sheet makes it, a test builds it with
/// [`KindData::new`] and the chained methods.
#[derive(Clone, Debug)]
pub struct KindData {
    /// The kind key of the objects (`Task`).
    pub kind: String,
    /// The version of this description of the kind (starts at 1; the registry refuses a second description of the same kind).
    pub version: u32,
    /// The typed table that holds the records: a column `id` (the record), a column `object` (the envelope) and the fields.
    pub table: &'static Table,
    /// The text column whose value is the name of a record (shown in lists, sorted by).
    pub title: String,
    /// Fields (kebab names, top level or `<part>-<n>-<field>`, or `<part>-*-<field>` for every number) that only the module's own words
    /// write; the generic create refuses them.
    pub read_only: Vec<String>,
    /// The owned parts of a record: child tables written and shown with their parent.
    pub parts: Vec<PartSpec>,
    /// The kind each reference field points at; a reference field with no entry is refused (fail closed).
    pub refs: Vec<RefSpec>,
    /// A shared kind (a language, a theme): every person may refer to AND read its records; any other kind is referred to and read by its
    /// owner only. Set it only for kinds that are public to every person of the installation.
    pub shared: bool,
}

impl KindData {
    /// A kind `kind` over `table`, named by the column `title`: version 1, no part, no reference, not shared, nothing read-only.
    #[must_use]
    pub fn new(kind: &str, table: &'static Table, title: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            version: 1,
            table,
            title: title.to_owned(),
            read_only: Vec::new(),
            parts: Vec::new(),
            refs: Vec::new(),
            shared: false,
        }
    }

    /// These field names only the module's own words write.
    #[must_use]
    pub fn read_only(mut self, names: &[&str]) -> Self {
        self.read_only = names.iter().map(|n| (*n).to_owned()).collect();
        self
    }

    /// The kind owns this part.
    #[must_use]
    pub fn part(mut self, part: PartSpec) -> Self {
        self.parts.push(part);
        self
    }

    /// The reference field `field` points at records of kind `target`.
    #[must_use]
    pub fn reference(mut self, field: &str, target: &str) -> Self {
        self.refs.push(RefSpec::new(field, target));
        self
    }

    /// Every person may refer to and read the records of this kind.
    #[must_use]
    pub fn shared(mut self) -> Self {
        self.shared = true;
        self
    }

    /// This description is version `version`.
    #[must_use]
    pub fn version(mut self, version: u32) -> Self {
        self.version = version;
        self
    }
}
