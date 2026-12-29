//! The plans of the item words on owned parts: for each word, the rows it writes and the changes it logs, from what one locked read saw.
//!
//! Pattern: Builder - one small plan per word (`create`, `replace`, `reorder`, `remove`) over the container's state as read.

use fs_core_objects::{OrderKey, Place};
use fs_core_objects_store::codec::{id_text, id_value, int, text};
use fs_core_objects_store::log::FieldChange;
use fs_core_objects_store::log_codec::LogValue;
use fs_core_objects_store::{RowRemove, RowWrite};
use fs_core_value::ObjectId;
use turso::Value;

use crate::change_rows::{old_logged, position_of, rank_of};
use crate::host::kebab;
use crate::item_place::placed;
use crate::items::{Cover, Loaded, etag, id_of};
use crate::parts::{PartSpec, row_of};
use crate::{Refusal, fields};

/// What one item word asks for.
pub(crate) enum Act {
    /// A new part, or the named fields of an existing one replaced.
    Put(Option<(ObjectId, String)>, Place),
    /// An existing part to another place.
    Move(ObjectId, String, Place),
    /// An existing part removed.
    Remove(ObjectId, String),
}

/// The rows one word writes and the changes it logs.
pub(crate) struct Plan<'a> {
    pub(crate) rows: Vec<RowWrite<'a>>,
    pub(crate) gone: Vec<RowRemove<'a>>,
    pub(crate) changes: Vec<FieldChange>,
    pub(crate) target: ObjectId,
}

fn empty_plan(target: ObjectId) -> Plan<'static> {
    Plan {
        rows: Vec::new(),
        gone: Vec::new(),
        changes: Vec::new(),
        target,
    }
}

/// What every plan reads: the part, the container's state as read, and the checked fields.
pub(crate) struct Ctx<'a> {
    pub(crate) part: &'a PartSpec,
    pub(crate) container: ObjectId,
    pub(crate) loaded: &'a Loaded,
    pub(crate) given: &'a [(&'static str, String)],
    pub(crate) now: i64,
    /// The longest order key this host stores (`Limits::max_key_len`).
    pub(crate) max_key_len: usize,
}

impl Ctx<'_> {
    /// The row `id`, when its etag is the one the caller read: `item-unseen` when absent, `changed` when the etag differs.
    fn checked(&self, id: ObjectId, tag: &str, cover: Cover) -> Result<&Vec<Value>, Refusal> {
        let row = self
            .loaded
            .rows
            .iter()
            .find(|r| id_of(self.part, r).is_ok_and(|x| x == id))
            .ok_or(Refusal::ItemUnseen)?;
        if etag(self.part, row, cover) == tag {
            Ok(row)
        } else {
            Err(Refusal::Changed)
        }
    }

    fn label(&self, column: &str) -> String {
        format!("{}.{}", self.part.name, kebab(column))
    }

    /// The number of a new part: one above the highest of the container, never a number taken before by a part still there.
    fn next_number(&self) -> i64 {
        let at = position_of(self.part);
        self.loaded
            .rows
            .iter()
            .filter_map(|r| match r.get(at) {
                Some(Value::Integer(n)) => Some(*n),
                _ => None,
            })
            .max()
            .map_or(1, |n| n.saturating_add(1))
    }

    /// A key refused when it passes the bound of this host (`Limits::max_key_len`).
    fn bounded(&self, key: OrderKey) -> Result<OrderKey, Refusal> {
        if key.as_str().len() > self.max_key_len {
            return Err(Refusal::Container(
                fs_core_objects::ContainerError::KeyTooLong,
            ));
        }
        Ok(key)
    }

    pub(crate) fn create(&self, place: Place) -> Result<Plan<'static>, Refusal> {
        if self.loaded.rows.len() >= self.part.max as usize {
            return Err(Refusal::PartFull(self.part.name.clone()));
        }
        let key = self.bounded(placed(self.part, &self.loaded.rows, None, place)?)?;
        let id = fs_core_objects_store::new_id(self.now)?;
        let mut plan = empty_plan(id);
        let own = [
            ("id", id_value(id)),
            ("object", id_value(self.container)),
            ("position", int(self.next_number())),
            ("rank", text(key.as_str())),
        ];
        let (values, logged) = row_of(
            self.part.table,
            &own,
            self.given,
            &format!("{}.", self.part.name),
        )?;
        for mut c in logged {
            c.row_key = Some(id_text(id));
            c.field = format!("{}.{}", self.part.name, c.field);
            plan.changes.push(c);
        }
        plan.rows.push(RowWrite {
            table: self.part.table,
            key: &["id"],
            values,
        });
        Ok(plan)
    }

    pub(crate) fn replace(&self, id: ObjectId, tag: &str) -> Result<Plan<'static>, Refusal> {
        let current = self.checked(id, tag, Cover::Content)?;
        let mut plan = empty_plan(id);
        let mut values = current.clone();
        for (i, c) in self.part.table.cols.iter().enumerate() {
            let Some((_, typed)) = self.given.iter().find(|(n, _)| *n == c.name) else {
                continue;
            };
            let (v, logged) = fields::read(c, typed)?;
            plan.changes.push(FieldChange {
                field: self.label(c.name),
                row_key: Some(id_text(id)),
                old: old_logged(c, &current[i]),
                new: Some(logged),
            });
            values[i] = v;
        }
        plan.rows.push(RowWrite {
            table: self.part.table,
            key: &["id"],
            values,
        });
        Ok(plan)
    }

    pub(crate) fn reorder(
        &self,
        id: ObjectId,
        tag: &str,
        place: Place,
    ) -> Result<Plan<'static>, Refusal> {
        let current = self.checked(id, tag, Cover::Full)?;
        if matches!(place, Place::After(a) if a == id) {
            return Err(Refusal::ItemUnseen);
        }
        let key = self.bounded(placed(self.part, &self.loaded.rows, Some(id), place)?)?;
        let mut plan = empty_plan(id);
        let at = rank_of(self.part);
        let old = match current.get(at) {
            Some(Value::Text(k)) => k.clone(),
            _ => String::new(),
        };
        plan.changes.push(FieldChange {
            field: self.label("rank"),
            row_key: Some(id_text(id)),
            old: Some(LogValue::Text(old)),
            new: Some(LogValue::Text(key.as_str().to_owned())),
        });
        let mut values = current.clone();
        values[at] = text(key.as_str());
        plan.rows.push(RowWrite {
            table: self.part.table,
            key: &["id"],
            values,
        });
        Ok(plan)
    }

    pub(crate) fn remove(&self, id: ObjectId, tag: &str) -> Result<Plan<'static>, Refusal> {
        self.checked(id, tag, Cover::Full)?;
        let mut plan = empty_plan(id);
        plan.gone.push(RowRemove {
            table: self.part.table,
            id,
        });
        plan.changes.push(FieldChange {
            field: self.part.name.clone(),
            row_key: Some(id_text(id)),
            old: Some(LogValue::Text("present".to_owned())),
            new: None,
        });
        Ok(plan)
    }
}
