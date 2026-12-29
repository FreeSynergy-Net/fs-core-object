//! `module_list_owned`: a module seat reads the records of its own kind that belong to the principal of its stamp, every one of them (a
//! record whose `endedAt` is set is still a record), page by page, with id, revision and every field, so a service can decide on a snapshot
//! and write back with `module_unit`.
//!
//! The person's own hand has its own word (`list`, which follows the sight of the kind); this one is for the seat of a module, is checked
//! by the module key first, and reads the principal's OWN records only, also of a shared kind (it never shows another person's record).
//!
//! Pattern: Capability (`ModuleKey`) over the one page reader (`list_page`, the same rows as `list`).

use fs_core_objects_store::read::Cursor;
use fs_core_value::PersonRef;
use fs_door_client::Verified;

use crate::kind_data::KindData;
use crate::module_key::ModuleKey;
use crate::{ObjectHost, RecordRow, RecordsPage, Refusal, caller, parts};

impl ObjectHost {
    /// The records of `kind` (a kind of the module that holds `key`) that the principal of the stamp of `call` owns, in name order, `limit`
    /// at most, after `after`.
    ///
    /// # Errors
    /// `module-key-wrong` (first), `actor-not-a-person` (an AI, a person's own hand or a stamp without a person), `delegated-not-served`,
    /// `word-not-offered` (the kind does not offer `list`), `field-unknown` and `field-type-unsupported` (the `filter` names no top field
    /// of the kind, or one that is not text, enum, int or bool).
    ///
    /// `filter` is `Some((field, value))`: only the records whose field equals the value (one equality, nothing else), the order and the
    /// cursor stay.
    pub async fn module_list_owned(
        &self,
        kind: &str,
        key: &ModuleKey,
        call: &Verified,
        filter: Option<(&str, &str)>,
        after: Option<&Cursor>,
        limit: usize,
    ) -> Result<RecordsPage, Refusal> {
        let spec = self.kind(kind).map_err(|_| Refusal::ModuleKeyWrong)?;
        if spec.module.as_deref() != Some(key.prefix()) {
            return Err(Refusal::ModuleKeyWrong);
        }
        let (owner, _via) = caller::module_seat(call)?;
        spec.offers("list")?;
        let mut seen = crate::sight::Seen::own(&owner).clause();
        if let Some((field, value)) = filter {
            let (clause, param) = filter_clause(&spec, field, value)?;
            seen.0.push_str(&clause);
            seen.1.push(param);
        }
        self.list_page(&spec, &owner, seen, after, limit).await
    }

    /// One page of `spec`'s records under the condition `seen`, each with every column and part row.
    pub(crate) async fn list_page(
        &self,
        spec: &KindData,
        person: &PersonRef,
        seen: (String, Vec<turso::Value>),
        after: Option<&Cursor>,
        limit: usize,
    ) -> Result<RecordsPage, Refusal> {
        let c = self.store.read().await;
        let page =
            fs_core_objects_store::read::list_where(&c, &spec.kind, seen, after, limit).await?;
        let mut records = Vec::with_capacity(page.items.len());
        for item in page.items {
            let mut values = parts::shown(&c, spec.table, "", &item.id).await?;
            for part in &spec.parts {
                let rows = parts::shown_parts(&c, part, &item.id).await?;
                values.extend(rows);
            }
            self.resolve_links(&c, spec, person, &mut values).await?;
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

/// The `AND ...` part that keeps the records whose top field `field` equals `value`, and its value (typed by the column).
fn filter_clause(
    spec: &KindData,
    field: &str,
    value: &str,
) -> Result<(String, turso::Value), Refusal> {
    use fs_core_objects_store::spec::Logical::{Bool, Enum, Int, Text};
    let col =
        parts::column(spec.table, field).ok_or_else(|| Refusal::UnknownField(field.to_owned()))?;
    if !matches!(col.logical, Text | Enum(_) | Int | Bool) {
        return Err(Refusal::FieldTypeUnsupported(field.to_owned()));
    }
    let (typed, _) = crate::fields::read(col, value)?;
    Ok((
        format!(
            " AND o.id IN (SELECT object FROM {} WHERE {} = ?)",
            spec.table.name, col.name
        ),
        typed,
    ))
}
