//! `run_outcome_put`: the one word that stores the outcome of an operator step in the record of that step, ONCE, so a replay or an audit
//! reads it and never calls the operator again.
//!
//! The step is a record of a kind that names a [`RunOutcomeSpec`]: it is owned by the person the run acts for (the principal), it
//! carries the machine seat declared to serve the step (the plan, pinned by its digest, wrote it when the run was planned) and its own
//! end state. The outcome goes into an append-only, native-only part of that record with the actor (the caller of the stamp) and the
//! acting kind next to it. The word refuses, in this order: a caller that is not a machine seat or a run of a person's chain
//! (`actor-not-a-person`, `delegated-not-served`), a value that is not the canonical text of an `Outcome` within the bound
//! (`outcome-invalid`), a step the principal does not own or that is trashed (`record-unseen`), an ended run (`run-ended`), a caller
//! that is not the declared seat (`seat-not-declared`, also when none is declared), a second outcome (`outcome-exists`). The second
//! put of two at once loses on the revision of the record and then finds the row.
//!
//! Pattern: Unit of work on the step record (read the revision and the row count, write under the revision, retry a bounded number of times).

use fs_core_contract::Acting;
use fs_core_door_client::WriteGrant;
use fs_core_value::{ObjectId, Outcome, Revision};
use fs_objects::codec::{get_int, get_opt_text, id_value, text};
use fs_objects::log::Kind;
use fs_objects::{Need, Put, Require, Stamp, Unit, put_and_log};

use crate::host::Created;
use crate::parts::Group;
use crate::{ObjectHost, Refusal, caller};

/// The longest outcome text the host takes, in bytes; the codec of `Outcome` holds a tighter bound, this is the floor in code.
pub const MAX_OUTCOME_BYTES: usize = 256;

/// What a kind needs to take outcomes: the names of its columns and of its part (as the table has them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOutcomeSpec {
    /// The append-only, native-only part that holds the outcome (a `value`, an `actor` and an `acting` column, at most one row).
    pub part: String,
    /// The column of the record that holds the canonical text of the seat declared to serve the step.
    pub seat_column: String,
    /// The column of the record whose value says the run has ended.
    pub ended_column: String,
    /// The values of that column that mean the run has ended.
    pub ended_values: Vec<String>,
}

impl RunOutcomeSpec {
    /// A spec from its names.
    #[must_use]
    pub fn new(part: &str, seat_column: &str, ended_column: &str, ended_values: &[&str]) -> Self {
        Self {
            part: part.to_owned(),
            seat_column: seat_column.to_owned(),
            ended_column: ended_column.to_owned(),
            ended_values: ended_values.iter().map(|v| (*v).to_owned()).collect(),
        }
    }
}

/// The word of an acting kind as the part stores it: fixed here, never the spelling of a debug print.
const fn acting_word(acting: Acting) -> &'static str {
    match acting {
        Acting::Person => "person",
        Acting::Ai => "ai",
        Acting::Machine => "machine",
        Acting::Run => "run",
        _ => "other",
    }
}

impl ObjectHost {
    /// Stores `value` (the canonical text of an `Outcome`) as the outcome of the step record `step` of `kind`, for the principal of the
    /// stamp of `grant`, with the caller as the actor.
    ///
    /// # Errors
    /// See the module description.
    pub async fn run_outcome_put(
        &self,
        kind: &str,
        step: ObjectId,
        value: &str,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let spec = self.kind(kind)?;
        let Some(ro) = spec.run_outcome.clone() else {
            return Err(Refusal::WordNotOffered(format!("{kind}.run_outcome_put")));
        };
        let stamp = grant.call().stamp();
        let (owner, _via) = caller::seat_of(stamp)?;
        if stamp.origin_acting() != Acting::Person {
            return Err(Refusal::ActorNotPerson);
        }
        if value.len() > MAX_OUTCOME_BYTES
            || Outcome::parse(value).map(|o| o.text()).as_deref() != Ok(value)
        {
            return Err(Refusal::OutcomeInvalid);
        }
        let part = spec
            .parts
            .iter()
            .find(|p| p.name == ro.part)
            .ok_or_else(|| Refusal::PartUnknown(ro.part.clone()))?;
        let seat = stamp.caller().canonical();
        let acting = acting_word(stamp.acting());
        for _ in 0..=self.limits.max_retries {
            let (rev, declared, ended, rows) =
                self.step_state(&spec, &ro, part, step, &owner).await?;
            if ended {
                return Err(Refusal::RunEnded);
            }
            if declared.as_deref() != Some(seat.as_str()) {
                return Err(Refusal::SeatNotDeclared);
            }
            if rows > 0 {
                return Err(Refusal::OutcomeExists);
            }
            let mut group = Group {
                part: part.clone(),
                number: 1,
                fields: Vec::new(),
            };
            for (field, v) in [
                ("value", value),
                ("actor", seat.as_str()),
                ("acting", acting),
            ] {
                let name = format!("{}-1-{field}", ro.part);
                let (_, _, col) = crate::parts::part_field(&spec, &name)
                    .ok_or_else(|| Refusal::UnknownField(name.clone()))?;
                group.fields.push((col.name, v.to_owned()));
            }
            let mut changes = Vec::new();
            let row = crate::change_rows::part_row(part, &group, None, step, now, &mut changes)?;
            let unit = Unit {
                object: step,
                put: Put::Update {
                    expect: Revision::from_number(rev).ok_or(Refusal::Changed)?,
                    name: None,
                },
                activity: Kind::Update,
                actor: &owner,
                now,
                rows: vec![row],
                changes,
                stamp: Stamp {
                    context: Some(format!("seat:{seat} acting:{acting} step-outcome")),
                    ..Stamp::default()
                },
                requires: vec![Require {
                    field: crate::change_rows::RECORD.to_owned(),
                    object: step,
                    kind: &spec.kind,
                    need: Need::Live,
                    owner: Some(&owner),
                }],
                readings: Vec::new(),
                removes: Vec::new(),
            };
            match put_and_log(&self.store, &unit).await {
                Ok(revision) => {
                    return Ok(Created {
                        id: step,
                        revision: revision.number(),
                    });
                }
                Err(fs_objects::Error::Changed { .. }) => {}
                Err(fs_objects::Error::Required { .. } | fs_objects::Error::NotFound(_)) => {
                    return Err(Refusal::RecordUnseen);
                }
                Err(other) => return Err(other.into()),
            }
        }
        Err(Refusal::Changed)
    }

    /// The revision of the live step the owner holds, the declared seat, whether the run has ended, and the rows the outcome part holds.
    async fn step_state(
        &self,
        spec: &crate::KindData,
        ro: &RunOutcomeSpec,
        part: &crate::PartSpec,
        step: ObjectId,
        owner: &fs_core_value::PersonRef,
    ) -> Result<(u64, Option<String>, bool, i64), Refusal> {
        let c = self.store.read().await;
        let sql = format!(
            "SELECT o.rev, t.{}, t.{} FROM objects o JOIN {} t ON t.object = o.id \
             WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL AND o.attributed_to_id = ?",
            ro.seat_column, ro.ended_column, spec.table.name
        );
        let found = c
            .query(
                &sql,
                vec![
                    id_value(step),
                    text(&spec.kind),
                    text(&owner.id.canonical()),
                ],
            )
            .await?;
        let row = found.first().ok_or(Refusal::RecordUnseen)?;
        let rev = u64::try_from(get_int(row, 0)?).map_err(|_| Refusal::Unavailable)?;
        let declared = get_opt_text(row, 1)?;
        let ended = get_opt_text(row, 2)?.is_some_and(|v| ro.ended_values.contains(&v));
        let sql = format!("SELECT COUNT(*) FROM {} WHERE object = ?", part.table.name);
        let count = c.query(&sql, vec![id_value(step)]).await?;
        let rows = count
            .first()
            .map(|r| get_int(r, 0))
            .transpose()?
            .unwrap_or(0);
        Ok((rev, declared, ended, rows))
    }
}
