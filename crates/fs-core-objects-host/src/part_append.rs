//! `part_append`: the one host word that writes an APPEND-ONLY part (a part the sheet marks `append_only`, which is always `native_only`
//! too). The rows go at the end of the part, the rows that are there are never changed or removed by any word, one revision and one
//! activity per call, and the part's ceiling still holds. The module's own native calls it; no generic word reaches the part.
//!
//! Pattern: Unit of work on the owner's record (read the revision, write under it, retry a bounded number of times).

use fs_core_objects_store::codec::{get_int, id_value, text};
use fs_core_objects_store::log::{FieldChange, Kind};
use fs_core_objects_store::{Need, Put, Require, Stamp, Unit, put_and_log};
use fs_core_value::{ObjectId, Revision};
use fs_door_client::WriteGrant;

use crate::host::{Created, kebab};
use crate::parts::{Group, part_field};
use crate::{ObjectHost, Refusal, caller};

impl ObjectHost {
    /// Appends `rows` (each the fields of one row, kebab names without the part prefix) to the append-only part `part` of the record
    /// `record` of `kind`, as the owner. The part is `part-full` when the rows would pass its ceiling; a part that is not append-only
    /// is not offered (`word-not-offered`). Nothing of the rows already there is touched.
    pub async fn part_append(
        &self,
        kind: &str,
        record: ObjectId,
        part: &str,
        rows: &[Vec<(String, String)>],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let spec = self.kind(kind)?;
        let actor = caller::person(grant.call())?;
        self.follower_guard(&spec, record, &actor).await?;
        let part_spec = spec
            .parts
            .iter()
            .find(|p| p.name == part)
            .ok_or_else(|| Refusal::PartUnknown(part.to_owned()))?;
        // The log of a run has ONE writer: `run_step_done` (key, state, ceiling and the once-only rule live there).
        if spec.run_log.as_ref().is_some_and(|rl| rl.part == part) {
            return Err(Refusal::WordNotOffered(format!("{kind}.part_append")));
        }
        if !part_spec.append_only || rows.is_empty() {
            return Err(Refusal::WordNotOffered(format!("{kind}.part_append")));
        }
        for _ in 0..=self.limits.max_retries {
            let (rev, last) = self.append_state(&spec, part_spec, record, &actor).await?;
            let mut write = Vec::new();
            let mut changes: Vec<FieldChange> = Vec::new();
            for (i, fields) in rows.iter().enumerate() {
                let number = last + 1 + u32::try_from(i).map_err(|_| Refusal::Unavailable)?;
                if number > part_spec.max {
                    return Err(Refusal::PartFull(part.to_owned()));
                }
                let mut group = Group {
                    part: part_spec.clone(),
                    number,
                    fields: Vec::new(),
                };
                for (field, value) in fields {
                    let name = format!("{part}-{number}-{}", kebab(field));
                    let (_, _, col) = part_field(&spec, &name)
                        .ok_or_else(|| Refusal::UnknownField(name.clone()))?;
                    spec.check_name(&format!("{part}-*-{}", kebab(col.name)), &name, value)?;
                    if group.fields.iter().any(|(c, _)| *c == col.name) {
                        return Err(Refusal::UnknownField(name));
                    }
                    group.fields.push((col.name, value.clone()));
                }
                write.push(crate::change_rows::part_row(
                    part_spec,
                    &group,
                    None,
                    record,
                    now,
                    &mut changes,
                )?);
            }
            let existing = if crate::part_rules::has_rules(&spec) {
                let c = self.store.read().await;
                crate::part_rules::load(&c, &spec, record).await?
            } else {
                Vec::new()
            };
            crate::part_rules::verify(&spec, existing, &write, &[])?;
            let unit = Unit {
                object: record,
                put: Put::Update {
                    expect: Revision::from_number(rev).ok_or(Refusal::Changed)?,
                    name: None,
                },
                activity: Kind::Update,
                actor: &actor,
                now,
                rows: write,
                changes,
                stamp: Stamp::default(),
                requires: vec![Require {
                    field: crate::change_rows::RECORD.to_owned(),
                    object: record,
                    kind: &spec.kind,
                    need: Need::Live,
                    owner: Some(&actor),
                    any_of: Vec::new(),
                    revision: None,
                }],
                readings: Vec::new(),
                removes: Vec::new(),
            };
            match put_and_log(&self.store, &unit).await {
                Ok(revision) => {
                    return Ok(Created {
                        id: record,
                        revision: revision.number(),
                    });
                }
                Err(fs_core_objects_store::Error::Changed { .. }) => {}
                Err(
                    fs_core_objects_store::Error::Required { .. }
                    | fs_core_objects_store::Error::NotFound(_),
                ) => {
                    return Err(Refusal::RecordUnseen);
                }
                Err(other) => return Err(other.into()),
            }
        }
        Err(Refusal::Changed)
    }

    /// The revision of the live record the actor owns and the highest position of the part (0 when empty).
    async fn append_state(
        &self,
        spec: &crate::KindData,
        part: &crate::PartSpec,
        record: ObjectId,
        actor: &fs_core_value::PersonRef,
    ) -> Result<(u64, u32), Refusal> {
        let c = self.store.read().await;
        let sql = "SELECT o.rev FROM objects o WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL AND o.attributed_to_id = ?";
        let found = c
            .query(
                sql,
                vec![
                    id_value(record),
                    text(&spec.kind),
                    text(&actor.id.canonical()),
                ],
            )
            .await?;
        let rev = found.first().ok_or(Refusal::RecordUnseen)?;
        let rev = u64::try_from(get_int(rev, 0)?).map_err(|_| Refusal::Unavailable)?;
        let sql = format!(
            "SELECT COALESCE(MAX(position), 0) FROM {} WHERE object = ?",
            part.table.name
        );
        let last = c.query(&sql, vec![id_value(record)]).await?;
        let last = last
            .first()
            .map(|r| get_int(r, 0))
            .transpose()?
            .unwrap_or(0);
        Ok((rev, u32::try_from(last).map_err(|_| Refusal::Unavailable)?))
    }
}
