//! The follower sweeps of the purge: the work a purge leaves on record (one row per purged object, written in the unit of the purge) and
//! the resume of it.
//!
//! Pattern: Work list on record (the pending rows), an idempotent sweep (one unit per follower).

use fs_core_value::ObjectId;
use fs_objects::codec::{get_text, id_value, int, text};

use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal};

impl ObjectHost {
    /// Finishes every sweep on record: the followers owned by the purged record's owner are purged, each in a unit of its own (which records
    /// its own sweep), and the record of the sweep is removed when none is left. The pending rows are read page by page in the order of their
    /// failures, then of their id, with a keyset cursor taken from the values READ (never from a row after its failure was counted); a row
    /// that fails is counted and not tried again in this call, so one stuck row never blocks the others. A follower that is gone (or already
    /// purged by a racing resume) is done, so a repeat does nothing.
    ///
    /// Call it when the host starts, AFTER every kind of every module is registered, and after a failed sweep; a purge calls it itself. A row
    /// whose own kind is not registered stays on record (it is counted in the answer, never failed).
    ///
    /// Answers how many rows are LEFT on record because their kind is not registered yet.
    ///
    /// # Errors
    /// [`Refusal::Unavailable`] when the store refuses or a row kept failing; what is left stays on record for the next call.
    pub async fn resume_sweeps(&self, now: i64) -> Result<usize, Refusal> {
        self.tombstone_tables(now).await?;
        let mut failed_ids: Vec<ObjectId> = Vec::new();
        let mut cursor: Option<(i64, String)> = None;
        let mut left = 0;
        loop {
            let (filter, params) = match &cursor {
                None => (String::new(), Vec::new()),
                Some((level, id)) => (
                    "WHERE (failed > ? OR (failed = ? AND id > ?)) ".to_owned(),
                    vec![int(*level), int(*level), text(id)],
                ),
            };
            let pending = {
                let c = self.store.read().await;
                let sql = format!(
                    "SELECT id, kind, owner, failed FROM fs_tombstone_sweep {filter}ORDER BY failed, id LIMIT 64"
                );
                c.query(&sql, params).await?
            };
            let Some(last) = pending.last() else {
                return if failed_ids.is_empty() {
                    Ok(left)
                } else {
                    Err(Refusal::Unavailable)
                };
            };
            cursor = Some((
                fs_objects::codec::get_int(last, 3)?,
                fs_objects::codec::get_text(last, 0)?,
            ));
            for row in &pending {
                let parent = fs_objects::codec::get_id(row, 0)?;
                if failed_ids.contains(&parent) {
                    continue;
                }
                let (kind, owner) = (get_text(row, 1)?, get_text(row, 2)?);
                // A kind that is not registered (yet): the sweep stays on record for a later call.
                if self.kind(&kind).is_err() {
                    left += 1;
                    continue;
                }
                if self
                    .sweep_followers(&kind, parent, &owner, now)
                    .await
                    .is_err()
                {
                    failed_ids.push(parent);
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
