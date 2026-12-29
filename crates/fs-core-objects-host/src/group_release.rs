//! The word that undoes a nest: `group_release`. The owner of EITHER end may; the activity is on the holder, and the sequence of both ends is bumped like a nest, so a nest that read this edge is planned again.
//!
//! Pattern: Optimistic concurrency (the plan of `group_nest.rs`, with the edge removed).

use std::collections::BTreeSet;

use fs_core_objects_store::codec::{get_id, id_value};
use fs_core_objects_store::log::FieldChange;
use fs_core_objects_store::log_codec::LogValue;
use fs_core_objects_store::{RowRemove, RowWrite};
use fs_core_value::{BasicValue, ObjectId, PersonRef};
use fs_door_client::WriteGrant;

use crate::group_nest::{Ends, NestPlan};
use crate::group_tables::{NEST, seq_bump};
use crate::host::Created;
use crate::{ObjectHost, Refusal, caller};

impl ObjectHost {
    /// Undoes the nest of `held` in `holder`: the owner of either end may.
    pub async fn group_release(
        &self,
        holder_kind: &str,
        holder: ObjectId,
        held_kind: &str,
        held: ObjectId,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let ends = Ends {
            holder_kind,
            holder,
            held_kind,
            held,
        };
        let actor = caller::person(grant.call())?;
        self.group_tables(now).await?;
        for _ in 0..=self.limits.max_retries {
            let plan = self.release_plan(ends, &actor).await?;
            match self.nest_write(plan, &actor, now).await {
                Err(Refusal::TreeMoved | Refusal::Changed) => {}
                done => return done,
            }
        }
        Err(Refusal::NestRaced)
    }

    async fn release_plan(&self, ends: Ends<'_>, actor: &PersonRef) -> Result<NestPlan, Refusal> {
        let (hs, hg) = self.group_of_kind(ends.holder_kind)?;
        let (ts, tg) = self.group_of_kind(ends.held_kind)?;
        let me = actor.id.canonical();
        let (hrev, howner, _) = self.group_state(&hs, &hg, ends.holder).await?;
        let (_, towner, _) = self.group_state(&ts, &tg, ends.held).await?;
        if howner != me && towner != me {
            return Err(Refusal::RecordUnseen);
        }
        let edge = {
            let c = self.store.read().await;
            let sql = format!("SELECT id FROM {} WHERE object = ? AND held = ?", NEST.name);
            let rows = c
                .query(&sql, vec![id_value(ends.holder), id_value(ends.held)])
                .await?;
            rows.first()
                .map(|r| get_id(r, 0))
                .transpose()?
                .ok_or(Refusal::NotNested)?
        };
        let both = BTreeSet::from([ends.holder, ends.held]);
        let seqs = self.group_seqs(&both).await?;
        let mut rows: Vec<RowWrite<'static>> = Vec::new();
        let mut readings = Vec::new();
        for (group, seen) in both.iter().zip(&seqs) {
            let (row, reading) = seq_bump(*group, *seen);
            rows.push(row);
            readings.push(reading);
        }
        // The activity is on the HOLDER: a unit removes only rows of its own object. The plan checked that the actor owns an end.
        Ok(NestPlan {
            on: ends.holder,
            on_kind: ends.holder_kind.to_owned(),
            other: ends.held,
            other_kind: ends.held_kind.to_owned(),
            rev: hrev,
            owned: false,
            rows,
            readings,
            removes: vec![RowRemove {
                table: &NEST,
                id: edge,
            }],
            change: FieldChange {
                field: "nested".to_owned(),
                row_key: Some(ends.held.canonical()),
                old: Some(LogValue::Object(ends.held)),
                new: None,
            },
        })
    }
}
