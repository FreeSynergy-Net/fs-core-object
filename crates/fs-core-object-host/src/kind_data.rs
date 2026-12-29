//! `KindData`: the one type of a kind, with the builder methods a test or a sheet reader uses.
//!
//! Pattern: Value Object with a Builder - plain data about a kind, built by chained methods.

use fs_format_fsp::{AiAccess, Sees, WordSet};
use fs_objects::Table;

use crate::host::kebab;
use crate::parts::PartSpec;
use crate::ref_spec::RefSpec;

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
    /// The names of `read_only` that the module's OWN word may write (behind its `ModuleKey`, `ObjectHost::module_apply`); a generic word still
    /// refuses them. Always a subset of `read_only` and of the fields of the kind.
    pub word_written: Vec<String>,
    /// The kind is the header of a run: its steps are an append-only part written by `run_step_done`.
    pub run_log: Option<crate::run_log::RunLogSpec>,
    /// The prefix of the module this kind was registered by (`None` for a kind described in code), checked against a `ModuleKey`.
    pub(crate) module: Option<String>,
    /// Fields (kebab names, top level or `<part>-<n>-<field>`, or `<part>-*-<field>` for every number) that only the module's own words
    /// write; the generic create refuses them.
    pub read_only: Vec<String>,
    /// Fields (kebab, top level or `<part>-*-<field>`) of the sheet type `name`: a kebab word, checked at every write.
    pub name_columns: Vec<String>,
    /// The owned parts of a record: child tables written and shown with their parent.
    pub parts: Vec<PartSpec>,
    /// The kind each reference field points at; a reference field with no entry is refused (fail closed).
    pub refs: Vec<RefSpec>,
    /// Top reference fields (kebab) that are LINKS: the target is not checked when the link is written, and a read shows the target only to
    /// an asker who sees it; an absent and an unseen target answer the one word `dangling`. Each is also declared with [`Self::reference`].
    pub links: Vec<String>,
    /// The three record fields (kebab: size, digest, media type) that only the host fills, from a [`crate::Measured`] (`create_with_content`).
    pub(crate) content_fields: Option<[String; 3]>,
    /// The kinds this kind extends, nearest first (recorded at registration): a reference to an abstract host base (`Actor`) accepts an
    /// object of this kind when the base is named here.
    pub(crate) ancestry: Vec<String>,
    /// The columns (table names) of fields marked `unique = true`: a second record with the same value is `value-taken`.
    pub(crate) unique: Vec<String>,
    /// Who sees a record beyond its owner. `Sees::Shared` (a language, a theme): every person may refer to AND read its records; every
    /// other shape is read and referred to by the owner only until the host evaluates it (`Flag`, `Via` and `Native` fail closed, never wider).
    pub sees: Sees,
    /// The generic word sets the kind offers.
    pub sets: Vec<WordSet>,
    /// How far an AI-origin act may go on this kind.
    pub ai_access: AiAccess,
    /// Set when the records are MEMBERS of a tree: nodes with one parent, a name and a compare key (card 72).
    pub members: Option<crate::members::MemberSpec>,
    /// Set when the records are GROUPS: people kept in host-owned tables, two host-written columns (a kind is members or a group, never both).
    pub group: Option<crate::group_spec::GroupSpec>,
    /// Set when the kind keeps LAYERS of entries per slot (a shelf): six host-written columns. A layered kind is `secure`.
    pub layered: Option<crate::layer::LayerSpec>,
    /// The kind is `secure`: its delete is the trash and the purge path is the one way to destroy a record.
    pub secure: bool,
    /// The functions the sheet's word policy `absent` removes from the kind (see [`crate::ABSENT_FUNCTIONS`]); every word of such a
    /// function answers `word-not-offered`, whatever the word sets say.
    pub(crate) absent: Vec<&'static str>,
    /// Columns (kebab) that the host fills with the actor id of the stamp when a person's own hand creates the record through
    /// `module_write_create`; nobody gives them, and no later write changes them. Always a subset of `word_written`.
    pub computed_actor: Vec<String>,
    /// The column (a required text or IRI column of the table, with a UNIQUE index over it) the host fills with the creating actor's id: the
    /// kind holds at most one record per owner, live or in the trash (see `one_per_owner.rs`).
    pub one_per_owner: Option<String>,
    /// The unique columns are unique PER OWNER (the index is over this host-written owner column and the value): a kind only its owner sees
    /// may have a unique field, a value taken by another person is no oracle (`unique_per_owner`).
    pub unique_owner: Option<String>,
    /// Reference fields (kebab) that read as EMPTY when their target is not live or not seen by the asker (`on_gone = "clear"`). The value
    /// is still checked when it is written; the stored id stays (a restored target shows again) and the record itself stays live.
    pub on_gone_clear: Vec<String>,
    /// The record FOLLOWS its parent (`follows = true` on a required, read-only reference of the same module): it is absent from every read
    /// while its parent is trashed, purged or not seen, and no word writes it meanwhile (see `follows.rs`).
    pub follows: Option<crate::follows::Follows>,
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
            word_written: Vec::new(),
            run_log: None,
            module: None,
            read_only: Vec::new(),
            name_columns: Vec::new(),
            parts: Vec::new(),
            refs: Vec::new(),
            links: Vec::new(),
            content_fields: None,
            ancestry: Vec::new(),
            unique: Vec::new(),
            sees: Sees::Owner,
            sets: vec![
                WordSet::Records,
                WordSet::Trash,
                WordSet::Versions,
                WordSet::Read,
            ],
            ai_access: AiAccess::No,
            members: None,
            group: None,
            layered: None,
            secure: false,
            absent: Vec::new(),
            computed_actor: Vec::new(),
            one_per_owner: None,
            unique_owner: None,
            on_gone_clear: Vec::new(),
            follows: None,
        }
    }

    /// The records of this kind are members of a tree; the three columns of `spec` are written only by the member words.
    #[must_use]
    pub fn members(mut self, spec: crate::members::MemberSpec) -> Self {
        self.read_only.extend(spec.columns().map(kebab));
        self.members = Some(spec);
        self
    }

    /// The records of this kind are groups; the two columns of `spec` are written only by the group words.
    #[must_use]
    pub fn group(mut self, spec: crate::group_spec::GroupSpec) -> Self {
        self.read_only.extend(spec.columns().map(kebab));
        self.group = Some(spec);
        self
    }

    /// The records of this kind are layered entries of a shelf; the six columns of `spec` are written only by the layer words.
    #[must_use]
    pub fn layered(mut self, spec: crate::layer::LayerSpec) -> Self {
        self.read_only.extend(spec.columns().map(kebab));
        // A copy points at the entry it was made from: an entry of this very kind.
        self.refs.push(RefSpec::new(&kebab(&spec.base), &self.kind));
        self.layered = Some(spec);
        self
    }

    /// The kind is `secure`.
    #[must_use]
    pub fn secure(mut self) -> Self {
        self.secure = true;
        self
    }

    /// These field names only the module's own words write.
    #[must_use]
    pub fn read_only(mut self, names: &[&str]) -> Self {
        self.read_only = names.iter().map(|n| (*n).to_owned()).collect();
        self
    }

    /// The record holds the measured facts of its bytes in the fields `size`, `digest` and `media_type` (kebab names). They are read-only for
    /// every caller: only `create_with_content` fills them, from what the host measured while it stored the bytes.
    #[must_use]
    pub fn content_fields(mut self, size: &str, digest: &str, media_type: &str) -> Self {
        for name in [size, digest, media_type] {
            if !self.read_only.iter().any(|n| n == name) {
                self.read_only.push(name.to_owned());
            }
        }
        self.content_fields = Some([size.to_owned(), digest.to_owned(), media_type.to_owned()]);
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

    /// The reference field `field` is a LINK to records of kind `target`: it may point at nothing (the target is not checked at write time).
    /// A read shows the id only when the asker sees a live target, else the one word `dangling` (an absent and an unseen target are the same
    /// answer, and nothing of the target is shown).
    #[must_use]
    pub fn link(mut self, field: &str, target: &str) -> Self {
        self.links.push(field.to_owned());
        self.reference(field, target)
    }

    /// The word `word` of a MODULE: the key is the capability, so the word sets of the kind do not matter, but a function the sheet declared
    /// ABSENT stays absent for everyone.
    pub(crate) fn offers_to_module(&self, word: &'static str) -> Result<(), crate::Refusal> {
        if self.absent.contains(&crate::absent::function_of(word)) {
            return Err(crate::Refusal::WordNotOffered(format!(
                "{}.{word}",
                self.kind
            )));
        }
        Ok(())
    }

    /// The generic word `word` is offered when a word set of the kind holds it: the table is the format crate's `SET_WORDS` (`create` and
    /// `update` need `Records`, `delete` and `restore` need `Trash`, `list` needs `Records` or `Read`, `versions` needs `Versions`), the
    /// read word of the parts (`items`) needs `Records` or `Read`, and a word in no table is not offered.
    pub(crate) fn offers(&self, word: &'static str) -> Result<(), crate::Refusal> {
        let held = |set: &WordSet| self.sets.contains(set);
        let ok = if self.absent.contains(&crate::absent::function_of(word)) {
            false
        } else if fs_format_fsp::PART_READ_WORDS.contains(&word) {
            held(&WordSet::Records) || held(&WordSet::Read)
        } else {
            fs_format_fsp::SET_WORDS
                .iter()
                .any(|(set, words)| held(set) && words.contains(&word))
        };
        if ok {
            Ok(())
        } else {
            Err(crate::Refusal::WordNotOffered(format!(
                "{}.{word}",
                self.kind
            )))
        }
    }

    /// Whether every person may refer to and read the records of this kind.
    #[must_use]
    pub fn is_shared(&self) -> bool {
        self.sees == Sees::Shared
    }

    /// Every person may refer to and read the records of this kind.
    #[must_use]
    pub fn shared(mut self) -> Self {
        self.sees = Sees::Shared;
        self
    }

    /// The records of this kind are the headers of runs (see [`KindData::run_log`]).
    #[must_use]
    pub fn run_log(mut self, spec: crate::run_log::RunLogSpec) -> Self {
        self.run_log = Some(spec);
        self
    }

    /// The read-only names the module's own word may write (see [`KindData::word_written`]).
    #[must_use]
    pub fn word_written(mut self, names: &[&str]) -> Self {
        self.word_written = names.iter().map(|n| (*n).to_owned()).collect();
        self
    }

    /// The columns the host fills with the stamp's actor id (see [`KindData::computed_actor`]); each must also be listed with
    /// [`KindData::word_written`].
    #[must_use]
    pub fn computed_actor(mut self, names: &[&str]) -> Self {
        self.computed_actor = names.iter().map(|n| (*n).to_owned()).collect();
        self
    }

    /// The kind holds at most one record per owner: the host fills `column` with the creating actor's id (the column is read-only for every
    /// caller) and the table's unique index over it refuses a second record, also while the first is in the trash.
    #[must_use]
    pub fn one_per_owner(mut self, column: &str) -> Self {
        self.read_only.push(kebab(column));
        self.one_per_owner = Some(column.to_owned());
        self
    }

    /// The unique columns of the kind are unique per owner: the host fills `column` with the creating actor's id (read-only for every
    /// caller) and the table's unique indexes run over (`column`, value).
    #[must_use]
    pub fn unique_per_owner(mut self, column: &str) -> Self {
        self.read_only.push(kebab(column));
        self.unique_owner = Some(column.to_owned());
        self
    }

    /// This description is version `version`.
    #[must_use]
    pub fn version(mut self, version: u32) -> Self {
        self.version = version;
        self
    }
}

impl KindData {
    /// Refuses a value of a `name` column that is not a kebab word (`generic` is `field` or `<part>-*-<field>`).
    pub(crate) fn check_name(
        &self,
        generic: &str,
        shown: &str,
        value: &str,
    ) -> Result<(), crate::Refusal> {
        if self.name_columns.iter().any(|n| n == generic) && !fs_format_fsp::is_name_value(value) {
            return Err(crate::Refusal::Invalid(vec![fs_objects::Problem {
                field: shown.to_owned(),
                reason: "name-syntax".to_owned(),
            }]));
        }
        Ok(())
    }
}
