//! A field marked `unique = true`: the table holds a UNIQUE index over its column, so a second record with the same value is refused with
//! `value-taken` (create and update), a record in the trash keeps its value until it is purged, and a lookup by value finds the record the
//! asker sees.
//!
//! Two kinds may mark a field unique. A SHARED kind (every person sees its records) gets ONE global unique index: `value-taken` tells anyone
//! that a value exists, so the value must be public by design. A kind with no sight beyond its owner (owner-only, the default) gets a unique
//! index PER OWNER (the host fills the owner column with the creating actor's id), so one person's values never tell another person anything.
//! Any other sight is refused at registration with `unique-not-shared`. The lookup still follows the one sight rule.
//!
//! Pattern: Specification (the store's unique index decides, never read-then-write), Finder over the one sight rule of `get`.

use fs_core_objects_store::codec::{get_id, text};
use fs_door_client::Verified;

use crate::kind_data::KindData;
use crate::{ObjectHost, RecordRow, Refusal};

/// A refusal of the store's unique index over a unique column of `spec`'s table is `value-taken`; any other refusal stays.
pub(crate) fn taken(e: Refusal, spec: &KindData) -> Refusal {
    if spec.unique.is_empty() {
        return e;
    }
    match e {
        Refusal::Invalid(problems) => {
            let hit = spec.unique.iter().find(|column| {
                problems.iter().any(|p| {
                    let reason = p.reason.to_lowercase();
                    p.field == "store"
                        && reason.contains("unique")
                        && reason.contains(spec.table.name)
                        && reason.contains(column.as_str())
                })
            });
            match hit {
                Some(column) => Refusal::ValueTaken(crate::host::kebab(column)),
                None => Refusal::Invalid(problems),
            }
        }
        other => other,
    }
}

impl ObjectHost {
    /// Runs the unit of an update and answers a violation of a unique column as `value-taken`.
    pub(crate) async fn run_unique(
        &self,
        spec: &KindData,
        unit: &fs_core_objects_store::Unit<'_>,
    ) -> Result<crate::Created, Refusal> {
        self.run(unit).await.map_err(|e| taken(e, spec))
    }

    /// The record of `kind` whose unique field `field` holds `value`, when the asker sees it (the sight rule of `get`); `None` when there is
    /// none or the asker does not see it (one answer for both).
    ///
    /// # Errors
    /// `field-type-unsupported` (the field is not marked unique) and the refusals of `get` other than an unseen record.
    pub async fn find_unique(
        &self,
        kind: &str,
        field: &str,
        value: &str,
        call: &Verified,
    ) -> Result<Option<RecordRow>, Refusal> {
        let spec = self.kind(kind)?;
        let column = field.replace('-', "_");
        if !spec.unique.contains(&column) {
            return Err(Refusal::FieldTypeUnsupported(field.to_owned()));
        }
        // A kind whose unique values are per owner: several people may hold the value, so the lookup is the asker's own.
        let mut sql = format!("SELECT object FROM {} WHERE {column} = ?", spec.table.name);
        let mut params = vec![text(value)];
        if let Some(owner) = &spec.unique_owner {
            let asker = crate::caller::person_or_run(call)?;
            let column = crate::host::kebab(owner).replace('-', "_");
            sql = format!("{sql} AND {column} = ?");
            params.push(text(&asker.id.canonical()));
        }
        let found = {
            let c = self.store.read().await;
            c.query(&sql, params).await?
        };
        let Some(row) = found.first() else {
            return Ok(None);
        };
        let id = get_id(row, 0)?;
        match self.get(kind, id, call).await {
            Ok(record) => Ok(Some(record)),
            Err(Refusal::RecordUnseen) => Ok(None),
            Err(other) => Err(other),
        }
    }
}
