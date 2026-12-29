//! The log of a run: the steps of a run are an APPEND-ONLY part of the run's header record, and the header's state moves forward only.
//!
//! `run_step_done` writes ONE row of the part and the state of the header in ONE unit under the revision of the header, for the module that
//! owns the kind (its key first), on a chain a person started, for the owner of the run (the principal). A step is written once
//! (`step-exists`); its outcome is the canonical text of an `Outcome` (at most 256 bytes) and its actor the caller of the stamp with the
//! acting word; a step without an outcome has no actor. The part has no update or remove word (native-only, append-only), its `max` is the
//! step ceiling of the run, and the row that reaches the ceiling ends the run `refused` in the same unit. A secret has no column.
//!
//! Pattern: Unit of work on the header (read the revision and the state, write under the revision, retry a bounded number of times).

use fs_connection_local_contract::Acting;
use fs_core_objects_store::codec::{get_int, get_opt_text, id_value, text};
use fs_core_value::{ObjectId, Outcome};
use fs_door_client::WriteGrant;

use crate::extra::Extra;
use crate::module_key::ModuleKey;
use crate::parts::Group;
use crate::{ObjectHost, Refusal, caller};

/// The longest outcome text the host takes, in bytes; the codec of `Outcome` holds a tighter bound, this is the floor in code.
pub const MAX_OUTCOME_BYTES: usize = 256;

/// What a kind needs to log runs: the names of its state column and of its steps part (as the table has them), the states in order
/// (the last ones are the ended ones) and the state a run takes when it reaches the step ceiling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunLogSpec {
    /// The append-only, native-only part of the steps (columns `step`, `answer`, `outcome`, `actor`, `acting`, `ended`).
    pub part: String,
    /// The column of the header that holds the state (read-only: only the module's word writes it).
    pub state_column: String,
    /// The states from first to last; a state never goes back, and the ended states are the ones from `first_ended` on.
    pub states: Vec<String>,
    /// The index in `states` of the first ended state.
    pub first_ended: usize,
    /// The state a run takes when its last allowed step is written (one of the ended states).
    pub ceiling_state: String,
}

impl RunLogSpec {
    /// A spec from its names; `states` in order, the ended ones from `first_ended`.
    #[must_use]
    pub fn new(
        part: &str,
        state_column: &str,
        states: &[&str],
        first_ended: usize,
        ceiling_state: &str,
    ) -> Self {
        Self {
            part: part.to_owned(),
            state_column: state_column.to_owned(),
            states: states.iter().map(|s| (*s).to_owned()).collect(),
            first_ended,
            ceiling_state: ceiling_state.to_owned(),
        }
    }

    fn rank(&self, state: &str) -> Option<usize> {
        self.states.iter().position(|s| s == state)
    }
}

/// One ended step as the module gives it (the text of every value as the columns take it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepRow {
    /// The name of the step (unique in the plan, so unique in the run).
    pub step: String,
    /// The canonical text of the reference of the answer, if there is one.
    pub answer: Option<String>,
    /// The canonical `Outcome` text of a decision step; its actor is the caller of the call.
    pub outcome: Option<String>,
    /// When the step ended, in the text form of the `ended` column.
    pub ended: String,
}

/// What `run_step_done` did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepDone {
    /// The revision of the header after the write.
    pub revision: u64,
    /// The run reached its step ceiling with this row and is ended (`run-ceiling`).
    pub ceiling: bool,
}

/// Whether `text` is the canonical text of an `Outcome` within the bound.
fn canonical(text: &str) -> bool {
    text.len() <= MAX_OUTCOME_BYTES && Outcome::parse(text).is_ok_and(|o| o.text() == text)
}

/// The row `number` of the steps part: the step, when it ended, the answer, and for a decision step the outcome with its actor.
fn step_group(
    spec: &crate::KindData,
    part: &crate::PartSpec,
    rl: &RunLogSpec,
    number: u32,
    row: &StepRow,
    seat: &str,
    acting: &str,
) -> Result<Group, Refusal> {
    let mut group = Group {
        part: part.clone(),
        number,
        fields: Vec::new(),
    };
    let mut put = |field: &str, v: &str| -> Result<(), Refusal> {
        let name = format!("{}-{number}-{field}", rl.part);
        let (_, _, col) = crate::parts::part_field(spec, &name)
            .ok_or_else(|| Refusal::UnknownField(name.clone()))?;
        group.fields.push((col.name, v.to_owned()));
        Ok(())
    };
    put("step", &row.step)?;
    put("ended", &row.ended)?;
    if let Some(a) = &row.answer {
        put("answer", a)?;
    }
    if let Some(o) = &row.outcome {
        put("outcome", o)?;
        put("actor", seat)?;
        put("acting", acting)?;
    }
    Ok(group)
}

/// The reference of a run as the door writes it into the stamp of that run (its caller): `urn:uuid:` and the id of the run record.
fn run_reference(run: ObjectId) -> String {
    format!("urn:uuid:{run}")
}

/// The acting kind as the part stores it: fixed here, never the spelling of a debug print.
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
    /// Writes the ended step `row` of the run `run` of `kind` and moves its state to `state` (forward only; `None` keeps it), in one unit.
    ///
    /// # Errors
    /// `module-key-wrong` (first), `actor-not-a-person` (an AI, a person's own hand, a chain that no person started),
    /// `delegated-not-served`, `outcome-invalid`, `record-unseen` (not the principal's, trashed, absent), `run-ended`, `run-state-backward`
    /// or `run-state-unknown`, `step-exists`, and the refusals of the part rows.
    #[allow(clippy::too_many_arguments)]
    pub async fn run_step_done(
        &self,
        kind: &str,
        key: &ModuleKey,
        run: ObjectId,
        row: &StepRow,
        state: Option<&str>,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<StepDone, Refusal> {
        let spec = self.kind(kind)?;
        if spec.module.as_deref() != Some(key.prefix()) {
            return Err(Refusal::ModuleKeyWrong);
        }
        let Some(rl) = spec.run_log.clone() else {
            return Err(Refusal::WordNotOffered(format!("{kind}.run_step_done")));
        };
        let stamp = grant.call().stamp();
        let (owner, _via) = caller::seat_of(stamp)?;
        if stamp.origin_acting() != Acting::Person {
            return Err(Refusal::ActorNotPerson);
        }
        if row.outcome.as_deref().is_some_and(|o| !canonical(o)) {
            return Err(Refusal::OutcomeInvalid);
        }
        let part = spec
            .parts
            .iter()
            .find(|p| p.name == rl.part)
            .ok_or_else(|| Refusal::PartUnknown(rl.part.clone()))?;
        let wanted = match state {
            Some(s) => Some(rl.rank(s).ok_or(Refusal::RunStateUnknown)?),
            None => None,
        };
        let seat = stamp.caller().canonical();
        let acting = acting_word(stamp.acting());
        for _ in 0..=self.limits.max_retries {
            let (rev, current, last, same) = self
                .run_state(&spec, &rl, part, run, &owner, &row.step)
                .await?;
            // A RUN steps only its own record: the door makes the stamp of a run with the run's reference as the caller, and that reference
            // is `urn:uuid:` followed by the record id (the one mapping; `run_reference`). A machine seat (the module itself) is no run.
            if stamp.acting() == Acting::Run && seat != run_reference(run) {
                return Err(Refusal::RunNotThisRecord);
            }
            let now_rank = rl.rank(&current).ok_or(Refusal::Unavailable)?;
            if now_rank >= rl.first_ended {
                return Err(Refusal::RunEnded);
            }
            if same {
                return Err(Refusal::StepExists);
            }
            if wanted.is_some_and(|w| w < now_rank) {
                return Err(Refusal::RunStateBackward);
            }
            let number = last + 1;
            let ceiling = number >= part.max;
            let new_state = if ceiling && wanted.is_none_or(|w| w < rl.first_ended) {
                rl.ceiling_state.clone()
            } else {
                wanted.map_or(current.clone(), |w| rl.states[w].clone())
            };
            let group = step_group(&spec, part, &rl, number, row, &seat, acting)?;
            let mut changes = Vec::new();
            let written = crate::change_rows::part_row(part, &group, None, run, now, &mut changes)?;
            let extra = Extra {
                rows: vec![written],
                changes,
                stamp: fs_core_objects_store::Stamp {
                    context: Some(format!("seat:{seat} acting:{acting} step-done")),
                    ..fs_core_objects_store::Stamp::default()
                },
                ..Extra::default()
            };
            let given = [(crate::host::kebab(&rl.state_column), new_state)];
            match self
                .update_trusted(
                    kind,
                    run,
                    rev,
                    &given,
                    &owner,
                    now,
                    &spec.word_written,
                    extra,
                )
                .await
            {
                Ok(done) => {
                    return Ok(StepDone {
                        revision: done.revision,
                        ceiling,
                    });
                }
                Err(Refusal::Changed) => {}
                Err(other) => return Err(other),
            }
        }
        Err(Refusal::Changed)
    }

    /// The revision of the live run the owner holds, its state, the last step number of the part and whether `step` is in it already.
    async fn run_state(
        &self,
        spec: &crate::KindData,
        rl: &RunLogSpec,
        part: &crate::PartSpec,
        run: ObjectId,
        owner: &fs_core_value::PersonRef,
        step: &str,
    ) -> Result<(u64, String, u32, bool), Refusal> {
        let c = self.store.read().await;
        let sql = format!(
            "SELECT o.rev, t.{} FROM objects o JOIN {} t ON t.object = o.id \
             WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL AND o.attributed_to_id = ?",
            rl.state_column, spec.table.name
        );
        let found = c
            .query(
                &sql,
                vec![id_value(run), text(&spec.kind), text(&owner.id.canonical())],
            )
            .await?;
        let row = found.first().ok_or(Refusal::RecordUnseen)?;
        let rev = u64::try_from(get_int(row, 0)?).map_err(|_| Refusal::Unavailable)?;
        let state = get_opt_text(row, 1)?.ok_or(Refusal::Unavailable)?;
        let sql = format!(
            "SELECT COALESCE(MAX(position), 0), COALESCE(SUM(CASE WHEN step = ? THEN 1 ELSE 0 END), 0) FROM {} WHERE object = ?",
            part.table.name
        );
        let counts = c.query(&sql, vec![text(step), id_value(run)]).await?;
        let (last, same) = counts
            .first()
            .map(|r| Ok::<_, Refusal>((get_int(r, 0)?, get_int(r, 1)?)))
            .transpose()?
            .unwrap_or((0, 0));
        Ok((
            rev,
            state,
            u32::try_from(last).map_err(|_| Refusal::Unavailable)?,
            same > 0,
        ))
    }
}
