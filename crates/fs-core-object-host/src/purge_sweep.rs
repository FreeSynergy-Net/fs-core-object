//! The follower sweeps of the purge: the work a purge leaves on record (one row per purged object, written in the unit of the purge) and
//! the resume of it.
//!
//! Pattern: Work list on record (the pending rows), an idempotent sweep (one unit per follower).

use fs_core_value::ObjectId;
use fs_objects::codec::{get_text, id_value, text};

use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal};

impl ObjectHost {
    /// Finishes every sweep on record: the followers owned by the purged record's owner are purged, each in a unit of its own (which records
    /// its own sweep), and the record of the sweep is removed when none is left. Call it when the host starts, and after a failed sweep; a
    /// purge calls it itself. A follower that is gone is not found, so a repeat does nothing.
    ///
    /// # Errors
    /// [`Refusal::Unavailable`] when the store refuses; what is left stays on record for the next call.
    pub async fn resume_sweeps(&self, now: i64) -> Result<(), Refusal> {
        self.tombstone_tables(now).await?;
        loop {
            let pending = {
                let c = self.store.read().await;
                c.query(
                    "SELECT id, kind, owner FROM fs_tombstone_sweep LIMIT 1",
                    Vec::new(),
                )
                .await?
            };
            let Some(row) = pending.first() else {
                return Ok(());
            };
            let (parent, kind, owner) = (
                fs_objects::codec::get_id(row, 0)?,
                get_text(row, 1)?,
                get_text(row, 2)?,
            );
            self.sweep_followers(&kind, parent, &owner, now).await?;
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

    /// Purges the followers of `parent` (a purged object of kind `kind`) that `owner` owns, each in a unit of its own.
    async fn sweep_followers(
        &self,
        kind: &str,
        parent: ObjectId,
        owner: &str,
        now: i64,
    ) -> Result<(), Refusal> {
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
                self.purge_unit(&follower, child, None, now).await?;
            }
        }
        Ok(())
    }
}
