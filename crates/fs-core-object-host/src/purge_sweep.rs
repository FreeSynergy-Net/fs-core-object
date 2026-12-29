//! The follower sweeps of the purge: the work a purge leaves on record (one row per purged object, written in the unit of the purge) and
//! the resume of it.
//!
//! Pattern: Work list on record (the pending rows), an idempotent sweep (one unit per follower).

use fs_core_value::ObjectId;
use fs_objects::codec::{get_text, id_value, text};

use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal};

/// The most rows one call of `resume_sweeps` skips (the query leaves them out by id); past it the call stops and the rest waits for the next
/// call, so the list of skipped ids stays bounded.
const MAX_SKIPPED: usize = 512;

impl ObjectHost {
    /// Finishes every sweep on record: the followers owned by the purged record's owner are purged, each in a unit of its own (which records
    /// its own sweep), and the record of the sweep is removed when none is left. The pending rows are taken in order of their failures, then
    /// of their id; a row that fails is counted and SKIPPED for the rest of the call, so one stuck row never blocks the others. A follower that
    /// is gone (or already purged by a racing resume) is done, so a repeat does nothing.
    ///
    /// Call it when the host starts, AFTER every kind of every module is registered (a sweep that runs before its follower kinds exist finds
    /// no follower and removes the record of the sweep), and after a failed sweep; a purge calls it itself.
    ///
    /// # Errors
    /// [`Refusal::Unavailable`] when the store refuses or a row kept failing; what is left stays on record for the next call.
    pub async fn resume_sweeps(&self, now: i64) -> Result<(), Refusal> {
        self.tombstone_tables(now).await?;
        let mut skipped: Vec<ObjectId> = Vec::new();
        let mut failed = false;
        loop {
            // The rows already skipped in this call are left out in the query itself, so a page never fills up with them.
            let marks = vec!["?"; skipped.len()].join(", ");
            let filter = if skipped.is_empty() {
                String::new()
            } else {
                format!("WHERE id NOT IN ({marks}) ")
            };
            let pending = {
                let c = self.store.read().await;
                let sql = format!(
                    "SELECT id, kind, owner FROM fs_tombstone_sweep {filter}ORDER BY failed, id LIMIT 64"
                );
                c.query(&sql, skipped.iter().map(|id| id_value(*id)).collect())
                    .await?
            };
            if pending.is_empty() || skipped.len() >= MAX_SKIPPED {
                return if failed {
                    Err(Refusal::Unavailable)
                } else {
                    Ok(())
                };
            }
            for row in &pending {
                let parent = fs_objects::codec::get_id(row, 0)?;
                let (kind, owner) = (get_text(row, 1)?, get_text(row, 2)?);
                // A kind that is not registered (yet): the sweep stays on record for a later call.
                if self.kind(&kind).is_err() {
                    skipped.push(parent);
                    continue;
                }
                if self
                    .sweep_followers(&kind, parent, &owner, now)
                    .await
                    .is_err()
                {
                    skipped.push(parent);
                    failed = true;
                    self.count_failure(parent).await?;
                    continue;
                }
                let c = self.store.begin().await?;
                let done = c
                    .exec(
                        "DELETE FROM fs_tombstone_sweep WHERE id = ?",
                        vec![id_value(parent)],
                    )
                    .await
                    .map(|_| ());
                c.finish(done).await?;
            }
        }
    }

    /// Counts one failure on the pending row of `parent` (the rows that failed least come first next time).
    async fn count_failure(&self, parent: ObjectId) -> Result<(), Refusal> {
        let c = self.store.begin().await?;
        let counted = c
            .exec(
                "UPDATE fs_tombstone_sweep SET failed = failed + 1 WHERE id = ?",
                vec![id_value(parent)],
            )
            .await
            .map(|_| ());
        c.finish(counted).await?;
        Ok(())
    }

    /// Purges the followers of `parent` (a purged object of kind `kind`) that `owner` owns, each in a unit of its own.
    async fn sweep_followers(
        &self,
        kind: &str,
        parent: ObjectId,
        owner: &str,
        now: i64,
    ) -> Result<(), Refusal> {
        #[cfg(test)]
        if crate::purge_tests::FAIL
            .lock()
            .is_ok_and(|f| f.contains(&parent))
        {
            return Err(Refusal::Unavailable);
        }
        let followers: Vec<std::sync::Arc<KindData>> = self
            .kinds
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|k| k.follows.as_ref().is_some_and(|f| f.parent == kind))
            .cloned()
            .collect();
        for follower in followers {
            let Some(rule) = &follower.follows else {
                continue;
            };
            let sql = format!(
                "SELECT f.object FROM {} f JOIN objects o ON o.id = f.object WHERE f.{} = ? AND o.attributed_to_id = ?",
                follower.table.name, rule.column
            );
            let found = {
                let c = self.store.read().await;
                c.query(&sql, vec![id_value(parent), text(owner)]).await?
            };
            for row in &found {
                let child = fs_objects::codec::get_id(row, 0)?;
                match self.purge_unit(&follower, child, None, now).await {
                    Ok(held) => {
                        if let Some(digest) = held {
                            let _ = self.release_content(&digest).await;
                        }
                    }
                    // Gone already (a racing resume purged it): done.
                    Err(Refusal::RecordUnseen) => {}
                    Err(other) => return Err(other),
                }
            }
        }
        Ok(())
    }
}
