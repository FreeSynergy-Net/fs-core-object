//! The host: kinds as data, and the words `create` and `list` on the store.

use fs_core_value::ObjectId;
use fs_core_value::PersonRef;
use fs_objects::codec::id_value;
use fs_objects::log::Kind;
use fs_objects::read::{Cursor, Sight, list};
use fs_objects::{Need, Put, Require, RowWrite, Stamp, Store, Table, Unit, new_id, put_and_log};
use std::sync::{Arc, PoisonError, RwLock};

use turso::Value;

use crate::parts::{self, PartSpec, RefSpec};
use crate::{Refusal, caller};
use fs_core_door_client::{Verified, WriteGrant};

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

/// What `create` made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Created {
    /// The id of the new record.
    pub id: ObjectId,
    /// Its revision after the write (the first).
    pub revision: u64,
}

/// One record of a page: its id, name, revision and the fields as text (a field nobody said is absent).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordRow {
    /// The id.
    pub id: ObjectId,
    /// The name.
    pub name: String,
    /// The revision.
    pub revision: u64,
    /// The fields in column order: name and text.
    pub values: Vec<(String, String)>,
}

/// A page of records of one kind, in name order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordsPage {
    /// The records.
    pub records: Vec<RecordRow>,
    /// Where the next page starts; `None` = the end.
    pub next: Option<Cursor>,
}

/// The host: a store and the kinds it serves.
pub struct ObjectHost {
    pub(crate) store: Store,
    pub(crate) kinds: RwLock<Vec<Arc<KindData>>>,
}

impl ObjectHost {
    /// A host over `store` serving `kinds`. The tables of the kinds are registered with the store by their programs.
    ///
    /// # Errors
    /// [`Refusal::ColumnName`] when a column has no wire spelling (`check_kinds`): no host starts with a bad kind.
    pub fn new(store: Store, kinds: Vec<KindData>) -> Result<Self, Refusal> {
        parts::check_kinds(&kinds)?;
        let mut seen: Vec<&str> = Vec::new();
        for k in &kinds {
            if seen.contains(&k.kind.as_str()) {
                return Err(Refusal::KindExists(k.kind.clone()));
            }
            seen.push(&k.kind);
        }
        parts::check_tables(&kinds)?;
        let kinds = kinds.into_iter().map(Arc::new).collect();
        Ok(Self {
            store,
            kinds: RwLock::new(kinds),
        })
    }

    /// Adds a kind to a running host: the kind comes from a module's sheet, with no change to the host. The kind key must be new (a second
    /// description of the same kind is refused, `kind-exists`) and its columns must have a wire spelling. The tables of the kind are
    /// registered with the store by its program, as for the kinds the host started with.
    ///
    /// # Errors
    /// [`Refusal::KindExists`] or [`Refusal::ColumnName`].
    pub fn register_kind(&self, kind: KindData) -> Result<(), Refusal> {
        parts::check_kinds(std::slice::from_ref(&kind))?;
        let mut kinds = self.kinds.write().unwrap_or_else(PoisonError::into_inner);
        if kinds.iter().any(|k| k.kind == kind.kind) {
            return Err(Refusal::KindExists(kind.kind));
        }
        parts::check_tables(
            kinds
                .iter()
                .map(AsRef::as_ref)
                .chain(std::iter::once(&kind)),
        )?;
        kinds.push(Arc::new(kind));
        Ok(())
    }

    /// The version of the description of `kind`; `None` when the host serves no such kind.
    #[must_use]
    pub fn kind_version(&self, kind: &str) -> Option<u32> {
        self.kind(kind).ok().map(|k| k.version)
    }

    pub(crate) fn kind(&self, name: &str) -> Result<Arc<KindData>, Refusal> {
        let kinds = self.kinds.read().unwrap_or_else(PoisonError::into_inner);
        kinds
            .iter()
            .find(|k| k.kind == name)
            .cloned()
            .ok_or(Refusal::UnknownKind)
    }

    /// Makes a record of `kind` with `given` fields (kebab `name`, `text`), as the person of `grant`, at `now` (milliseconds).
    ///
    /// Every field must be a column of the kind's table (its name in kebab form; not `id`, `object` or a derived column) or a field of an
    /// owned part (`<part>-<n>-<field>`); a field the kind lists as read-only is refused; a required column nobody gave is refused; every
    /// value is checked against its column. Nothing is written when anything is refused.
    pub async fn create(
        &self,
        kind: &str,
        given: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let actor = &caller::person(grant.call())?;
        self.create_for(kind, given, actor, now).await
    }

    /// The create behind `create` and the sample start: the actor is already decided by the caller of this function.
    pub(crate) async fn create_for(
        &self,
        kind: &str,
        given: &[(String, String)],
        actor: &PersonRef,
        now: i64,
    ) -> Result<Created, Refusal> {
        let spec = self.kind(kind)?;
        let sorted = parts::sort(&spec, given)?;
        let requires = self.requirements(&spec, &sorted, actor)?;
        let object = new_id(now)?;
        let record = new_id(now)?;
        let ids = [("id", id_value(record)), ("object", id_value(object))];
        let (row, mut changes) = parts::row_of(spec.table, &ids, &sorted.top, "")?;
        let title = sorted
            .top
            .iter()
            .find(|(c, _)| *c == spec.title)
            .map(|(_, typed)| typed.clone());
        let name = title.ok_or_else(|| Refusal::MissingField(kebab(&spec.title)))?;
        let mut rows = vec![RowWrite {
            table: spec.table,
            key: &["id"],
            values: row,
        }];
        for group in &sorted.parts {
            let part_id = new_id(now)?;
            let ids = [
                ("id", id_value(part_id)),
                ("object", id_value(object)),
                ("position", Value::Integer(i64::from(group.number))),
            ];
            let prefix = format!("{}-{}-", group.part.name, group.number);
            let (values, logged) = parts::row_of(group.part.table, &ids, &group.fields, &prefix)?;
            changes.extend(logged.into_iter().map(|mut c| {
                c.row_key = Some(group.number.to_string());
                c.field = format!("{}.{}", group.part.name, c.field);
                c
            }));
            rows.push(RowWrite {
                table: group.part.table,
                key: &["id"],
                values,
            });
        }
        let unit = Unit {
            object,
            put: Put::Create {
                kind: &spec.kind,
                name: &name,
            },
            activity: Kind::Create,
            actor,
            now,
            rows,
            changes,
            stamp: Stamp::default(),
            requires,
            removes: Vec::new(),
        };
        let revision = put_and_log(&self.store, &unit).await.map_err(|e| match e {
            // Create only (an update would need its own mapping): a reference is checked inside the write: absent, trashed, another kind and not seen answer the same.
            fs_objects::Error::Required { field } => Refusal::ReferenceUnseen(field),
            other => other.into(),
        })?;
        Ok(Created {
            id: object,
            revision: revision.number(),
        })
    }

    /// What the unit must find at the time of the write for each reference field: the declared kind, owned by the caller unless the
    /// target kind is shared. A reference field with no declared kind, or a malformed id, is refused here.
    pub(crate) fn requirements<'a>(
        &self,
        spec: &'a KindData,
        sorted: &parts::Sorted,
        actor: &'a PersonRef,
    ) -> Result<Vec<Require<'a>>, Refusal> {
        let mut out = Vec::new();
        for (name, generic, typed) in parts::references(spec, sorted) {
            let declared = spec
                .refs
                .iter()
                .find(|r| r.field == generic)
                .ok_or_else(|| Refusal::FieldTypeUnsupported(name.clone()))?;
            let object = fs_objects::codec::parse_id(&typed)
                .ok_or_else(|| Refusal::ReferenceUnseen(name.clone()))?;
            let shared = self
                .kinds
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .any(|k| k.kind == declared.target && k.shared);
            out.push(Require {
                field: name,
                need: Need::Live,
                object,
                kind: &declared.target,
                owner: (!shared).then_some(actor),
            });
        }
        Ok(out)
    }

    /// The live records of `kind` that the person of `call` owns, in name order, `limit` at most, after `after`.
    pub async fn list(
        &self,
        kind: &str,
        call: &Verified,
        after: Option<&Cursor>,
        limit: usize,
    ) -> Result<RecordsPage, Refusal> {
        let spec = self.kind(kind)?;
        let person = caller::person(call)?;
        // A shared kind is read by every person (the same flag that lets everyone refer to it); any other kind by its owner only.
        let sight = if spec.shared {
            Sight::All
        } else {
            Sight::Owners(vec![person])
        };
        let c = self.store.read().await;
        let page = list(&c, &spec.kind, &sight, after, limit).await?;
        let mut records = Vec::with_capacity(page.items.len());
        for item in page.items {
            let mut values = parts::shown(&c, spec.table, "", &item.id).await?;
            for part in &spec.parts {
                let rows = parts::shown_parts(&c, part, &item.id).await?;
                values.extend(rows);
            }
            records.push(RecordRow {
                id: item.id,
                name: item.name,
                revision: item.revision,
                values,
            });
        }
        Ok(RecordsPage {
            records,
            next: page.next,
        })
    }
}

/// A column name as the wire spells it: lower-case words joined by `-`.
pub(crate) fn kebab(column: &str) -> String {
    column.replace('_', "-")
}
