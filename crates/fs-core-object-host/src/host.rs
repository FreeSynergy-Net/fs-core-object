//! The host: kinds as data, and the words `create` and `list` on the store.

use fs_core_value::{ObjectId, PersonRef};
use fs_objects::codec::{id_text, id_value, text};
use fs_objects::log::{FieldChange, Kind};
use fs_objects::read::{Cursor, Sight, list};
use fs_objects::{Put, RowWrite, Stamp, Store, Table, Unit, new_id, put_and_log};
use turso::Value;

use crate::{Refusal, fields};

/// What the host knows about one kind: data, never code.
#[derive(Clone, Copy, Debug)]
pub struct KindSpec {
    /// The kind key of the objects (`Task`).
    pub kind: &'static str,
    /// The typed table that holds the records: a column `id` (the record), a column `object` (the envelope) and the fields.
    pub table: &'static Table,
    /// The text column whose value is the name of a record (shown in lists, sorted by).
    pub title: &'static str,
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
    store: Store,
    kinds: Vec<KindSpec>,
}

impl ObjectHost {
    /// A host over `store` serving `kinds`. The tables of the kinds are registered with the store by their programs.
    #[must_use]
    pub fn new(store: Store, kinds: Vec<KindSpec>) -> Self {
        Self { store, kinds }
    }

    fn kind(&self, name: &str) -> Result<&KindSpec, Refusal> {
        self.kinds
            .iter()
            .find(|k| k.kind == name)
            .ok_or(Refusal::UnknownKind)
    }

    /// Makes a record of `kind` with `given` fields (`name`, `text`), as `actor`, at `now` (milliseconds).
    ///
    /// Every field must be a column of the kind's table (not `id` or `object`); a required column nobody gave is refused; every value is
    /// checked against its column. Nothing is written when anything is refused.
    pub async fn create(
        &self,
        kind: &str,
        given: &[(String, String)],
        actor: &PersonRef,
        now: i64,
    ) -> Result<Created, Refusal> {
        let spec = self.kind(kind)?;
        for (name, _) in given {
            // A derived column is computed by code, never accepted from a caller: it counts as unknown.
            let known = spec.table.col(name).is_some_and(|c| !c.derived)
                && !matches!(name.as_str(), "id" | "object");
            if !known {
                return Err(Refusal::UnknownField(name.clone()));
            }
        }
        let object = new_id(now)?;
        let record = new_id(now)?;
        let mut row = Vec::with_capacity(spec.table.cols.len());
        let mut changes = Vec::new();
        let mut title = None;
        for col in spec.table.cols {
            match col.name {
                "id" => row.push(id_value(record)),
                "object" => row.push(id_value(object)),
                name => match given.iter().find(|(n, _)| n == name) {
                    Some((_, typed)) => {
                        let (value, logged) = fields::read(col, typed)?;
                        if name == spec.title {
                            title = Some(typed.clone());
                        }
                        changes.push(FieldChange {
                            field: name.to_owned(),
                            row_key: None,
                            old: None,
                            new: Some(logged),
                        });
                        row.push(value);
                    }
                    None if col.null => row.push(Value::Null),
                    None => return Err(Refusal::MissingField(name.to_owned())),
                },
            }
        }
        let name = title.ok_or_else(|| Refusal::MissingField(spec.title.to_owned()))?;
        let unit = Unit {
            object,
            put: Put::Create {
                kind: spec.kind,
                name: &name,
            },
            activity: Kind::Create,
            actor,
            now,
            rows: vec![RowWrite {
                table: spec.table,
                key: &["id"],
                values: row,
            }],
            changes,
            stamp: Stamp::default(),
        };
        let revision = put_and_log(&self.store, &unit).await?;
        Ok(Created {
            id: object,
            revision: revision.number(),
        })
    }

    /// The live records of `kind` that `sight` allows, in name order, `limit` at most, after `after`.
    pub async fn list(
        &self,
        kind: &str,
        sight: &Sight,
        after: Option<&Cursor>,
        limit: usize,
    ) -> Result<RecordsPage, Refusal> {
        let spec = self.kind(kind)?;
        let c = self.store.read().await;
        let page = list(&c, spec.kind, sight, after, limit).await?;
        let mut records = Vec::with_capacity(page.items.len());
        for item in page.items {
            let cols: Vec<&str> = spec
                .table
                .cols
                .iter()
                .map(|k| k.name)
                .filter(|n| !matches!(*n, "id" | "object"))
                .collect();
            let sql = format!(
                "SELECT {} FROM {} WHERE object = ?",
                cols.join(", "),
                spec.table.name
            );
            let rows = c.query(&sql, vec![text(&id_text(item.id))]).await?;
            let values = rows.first().map_or_else(Vec::new, |r| {
                cols.iter()
                    .zip(r)
                    .filter_map(|(n, v)| fields::show(v).map(|t| ((*n).to_owned(), t)))
                    .collect()
            });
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
