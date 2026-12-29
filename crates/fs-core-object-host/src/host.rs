//! The host: kinds as data, and the words `create` and `list` on the store.
//!
//! Pattern: Facade over the store (one object per host).

use fs_core_value::PersonRef;
use fs_objects::codec::{id_value, text};
use fs_objects::log::Kind;
use fs_objects::read::Cursor;
use fs_objects::{Put, RowWrite, Store, Unit, new_id, put_and_log};
use std::sync::{Arc, PoisonError, RwLock};

use turso::Value;

use crate::kind_data::KindData;
use crate::parts::{self};
use crate::{Refusal, caller};
use fs_core_door_client::{Verified, WriteGrant};

pub use crate::host_rows::{Created, RecordRow, RecordsPage};

/// The host: a store and the kinds it serves.
pub struct ObjectHost {
    pub(crate) store: Store,
    pub(crate) kinds: RwLock<Vec<Arc<KindData>>>,
    /// The modules registered from a sheet, with the tables and steps they hold so far (a kind added later appends one step).
    pub(crate) modules: std::sync::Mutex<Vec<crate::module::Registered>>,
    /// The bounds of what a sheet may ask for (the host setting; never above the compiled numbers).
    pub(crate) limits: crate::Limits,
    /// One module registration at a time over the whole call; holds how many table sets were built (leaked) so far.
    pub(crate) builds: tokio::sync::Mutex<usize>,
    /// The names and the tree sequences of the member words, registered when the first member word writes.
    pub(crate) member_tables: tokio::sync::OnceCell<()>,
    /// The people and the consents of the group words, registered when the first group word writes.
    pub(crate) group_tables: tokio::sync::OnceCell<()>,
    /// Who owns the installation layer of the shelves (a person id), until groups replace it.
    pub(crate) installation_owner: Option<String>,
    /// Set when the stored member keys were made by another release of the Unicode data than this host runs.
    pub(crate) keys_stale: std::sync::atomic::AtomicBool,
    pub(crate) module_creates: std::sync::Mutex<crate::module_create::Counts>,
    /// The live fields: a native source per (kind, field), asked at read time by `get`.
    pub(crate) live: crate::live_fields::LiveFields,
    /// The content seam (store, media finder, ceiling), wired while the host is built.
    pub(crate) content: crate::content::Content,
}

impl ObjectHost {
    /// A host over `store` serving `kinds`. The tables of the kinds are registered with the store by their programs.
    ///
    /// # Errors
    /// [`Refusal::ColumnName`] when a column has no wire spelling (`check_kinds`): no host starts with a bad kind.
    pub fn new(store: Store, kinds: Vec<KindData>) -> Result<Self, Refusal> {
        crate::kind_checks::check_kinds(&kinds)?;
        crate::kind_checks::check_part_ceiling(&kinds, &crate::Limits::default())?;
        let mut seen: Vec<&str> = Vec::new();
        for k in &kinds {
            if seen.contains(&k.kind.as_str()) {
                return Err(Refusal::KindExists(k.kind.clone()));
            }
            seen.push(&k.kind);
        }
        crate::kind_checks::check_tables(&kinds)?;
        let kinds = kinds.into_iter().map(Arc::new).collect();
        Ok(Self {
            store,
            kinds: RwLock::new(kinds),
            modules: std::sync::Mutex::new(Vec::new()),
            limits: crate::Limits::default(),
            builds: tokio::sync::Mutex::new(0),
            member_tables: tokio::sync::OnceCell::new(),
            group_tables: tokio::sync::OnceCell::new(),
            installation_owner: None,
            keys_stale: std::sync::atomic::AtomicBool::new(false),
            module_creates: std::sync::Mutex::default(),
            live: crate::live_fields::LiveFields::default(),
            content: crate::content::Content::default(),
        })
    }

    /// Adds a kind to a running host: the kind comes from a module's sheet, with no change to the host. The kind key must be new (a second
    /// description of the same kind is refused, `kind-exists`) and its columns must have a wire spelling. The tables of the kind are
    /// registered with the store by its program, as for the kinds the host started with.
    ///
    /// # Errors
    /// [`Refusal::KindExists`] or [`Refusal::ColumnName`].
    pub fn register_kind(&self, kind: KindData) -> Result<(), Refusal> {
        crate::kind_checks::check_kinds(std::slice::from_ref(&kind))?;
        crate::kind_checks::check_part_ceiling(std::slice::from_ref(&kind), &self.limits)?;
        let mut kinds = self.kinds.write().unwrap_or_else(PoisonError::into_inner);
        if kinds.iter().any(|k| k.kind == kind.kind) {
            return Err(Refusal::KindExists(kind.kind));
        }
        crate::kind_checks::check_tables(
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
        let actor = &caller::person_or_run(grant.call())?;
        self.create_for(kind, given, actor, now, caller::stamp_of(grant.call()))
            .await
    }

    /// The create behind `create` and the sample start: the actor is already decided by the caller of this function.
    pub(crate) async fn create_for(
        &self,
        kind: &str,
        given: &[(String, String)],
        actor: &PersonRef,
        now: i64,
        stamp: fs_objects::Stamp,
    ) -> Result<Created, Refusal> {
        let spec = self.kind(kind)?;
        if spec.layered.is_some() {
            return self.create_layered(&spec, given, actor, now, stamp).await;
        }
        let extra = crate::extra::Extra {
            stamp,
            ..crate::extra::Extra::default()
        };
        self.create_trusted(kind, given, actor, now, &[], extra)
            .await
    }

    /// The create of `create_for`, where the fields in `trusted` (the member words' own columns) may be written although read-only.
    pub(crate) async fn create_trusted(
        &self,
        kind: &str,
        given: &[(String, String)],
        actor: &PersonRef,
        now: i64,
        trusted: &[String],
        extra: crate::extra::Extra<'_>,
    ) -> Result<Created, Refusal> {
        let spec = self.kind(kind)?;
        spec.offers("create")?;
        let prepared = self.prepare_create(&spec, given, actor, now, trusted, extra)?;
        let unit = prepared.unit(actor, now);
        let revision = put_and_log(&self.store, &unit)
            .await
            .map_err(|e| create_refusal(e, &spec))?;
        Ok(Created {
            id: prepared.object,
            revision: revision.number(),
        })
    }

    /// Everything one create writes, checked and built but not yet written (`create_trusted` writes one, `module_create_many` writes many in
    /// one transaction).
    pub(crate) fn prepare_create<'a>(
        &self,
        spec: &'a KindData,
        given: &[(String, String)],
        actor: &'a PersonRef,
        now: i64,
        trusted: &[String],
        extra: crate::extra::Extra<'a>,
    ) -> Result<Prepared<'a>, Refusal> {
        let mut sorted = parts::sort_trusted(spec, given, trusted)?;
        if let Some(column) = &spec.one_per_owner {
            sorted.top.extend(
                parts::column(spec.table, &kebab(column))
                    .map(|col| (col.name, actor.id.canonical())),
            );
        }
        if let Some(actor_id) = &extra.computed_by {
            for name in &spec.computed_actor {
                if let Some(col) = parts::column(spec.table, name) {
                    sorted.top.push((col.name, actor_id.clone()));
                }
            }
        }
        let requires = self.requirements(spec, &sorted, actor)?;
        let object = match extra.object {
            Some(preset) => preset,
            None => new_id(now)?,
        };
        let record = new_id(now)?;
        let ids = [("id", id_value(record)), ("object", id_value(object))];
        let (row, mut changes) = parts::row_of(spec.table, &ids, &sorted.top, "")?;
        changes.extend(extra.changes);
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
                ("rank", text(&crate::rank::of_number(group.number)?)),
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
        crate::part_rules::verify(spec, Vec::new(), &rows, &[])?;
        rows.extend(extra.rows);
        Ok(Prepared {
            object,
            name,
            kind: &spec.kind,
            rows,
            changes,
            stamp: extra.stamp,
            requires,
            readings: extra.readings,
        })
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
        spec.offers("list")?;
        let person = caller::person_or_run(call)?;
        let seen = crate::sight::Seen::of_kind(&spec, &person).clause();
        let c = self.store.read().await;
        let page = fs_objects::read::list_where(&c, &spec.kind, seen, after, limit).await?;
        let mut records = Vec::with_capacity(page.items.len());
        for item in page.items {
            let mut values = parts::shown(&c, spec.table, "", &item.id).await?;
            for part in &spec.parts {
                let rows = parts::shown_parts(&c, part, &item.id).await?;
                values.extend(rows);
            }
            self.resolve_links(&c, &spec, &person, &mut values).await?;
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

/// One create, built and checked, not written yet.
pub(crate) struct Prepared<'a> {
    /// The id of the new object.
    pub(crate) object: fs_core_value::ObjectId,
    name: String,
    kind: &'a str,
    rows: Vec<RowWrite<'a>>,
    changes: Vec<fs_objects::log::FieldChange>,
    stamp: fs_objects::Stamp,
    requires: Vec<fs_objects::Require<'a>>,
    readings: Vec<fs_objects::Reading<'a>>,
}

impl<'a> Prepared<'a> {
    /// The unit that writes it.
    pub(crate) fn unit(&'a self, actor: &'a PersonRef, now: i64) -> Unit<'a> {
        Unit {
            object: self.object,
            put: Put::Create {
                kind: self.kind,
                name: &self.name,
            },
            activity: Kind::Create,
            actor,
            now,
            rows: self.rows.clone(),
            changes: self.changes.clone(),
            stamp: self.stamp.clone(),
            requires: self.requires.clone(),
            readings: self.readings.clone(),
            removes: Vec::new(),
        }
    }
}

/// The refusal a failed create write answers: a reference is checked inside the write (absent, trashed, another kind and not seen answer the
/// same); a taken one-per-owner column is `taken`.
pub(crate) fn create_refusal(e: fs_objects::Error, spec: &KindData) -> Refusal {
    match e {
        fs_objects::Error::Required { field } => Refusal::ReferenceUnseen(field),
        other => crate::one_per_owner::taken(other.into(), spec),
    }
}
