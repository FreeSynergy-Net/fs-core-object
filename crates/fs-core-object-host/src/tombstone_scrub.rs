//! `forget_owner`: when a person's account is purged, the tombstones of their purged records lose the owner id (a tombstone keeps the id, the
//! kind and the time, and the owner only while the person exists).
//!
//! Pattern: One unit of work over the tombstone table; a tombstone whose follower sweep is still on record keeps its owner, because the sweep
//! needs it.

use fs_core_door_client::WriteGrant;
use fs_objects::codec::{get_int, text};

use crate::{ObjectHost, Refusal, caller};

/// What a scrub did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scrubbed {
    /// Tombstones that lost the owner id.
    pub scrubbed: usize,
    /// Tombstones that keep it, because their follower sweep is still on record (call again after the sweep).
    pub pending: usize,
}

impl ObjectHost {
    /// Removes the owner id from every tombstone of the caller's purged records whose follower sweep is done. It first finishes the sweeps on
    /// record (a sweep that fails leaves its tombstone as it is and is counted as `pending`). A person's own hand only: a run, an AI seat, a
    /// machine and a delegated stamp are refused.
    ///
    /// # Errors
    /// [`Refusal::ActorNotPerson`] / [`Refusal::DelegatedNotServed`]; [`Refusal::Unavailable`] when the store refuses.
    pub async fn forget_owner(
        &self,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Scrubbed, Refusal> {
        let me = caller::person(grant.call())?;
        self.tombstone_tables(now).await?;
        // A failing sweep stays on record; its tombstones keep the owner and are reported as pending below.
        let _ = self.resume_sweeps(now).await;
        let owner = me.id.canonical();
        let c = self.store.begin().await?;
        let work = async {
            let count = |sql: &'static str| {
                let c = &c;
                let owner = owner.clone();
                async move {
                    let rows = c.query(sql, vec![text(&owner)]).await?;
                    let n = rows.first().map_or(Ok(0), |r| get_int(r, 0))?;
                    Ok::<usize, fs_objects::Error>(usize::try_from(n).unwrap_or(0))
                }
            };
            let pending = count(
                "SELECT COUNT(*) FROM fs_tombstone_object t WHERE t.owner = ? \
                 AND EXISTS (SELECT 1 FROM fs_tombstone_sweep s WHERE s.id = t.id)",
            )
            .await?;
            let scrubbed = count(
                "SELECT COUNT(*) FROM fs_tombstone_object t WHERE t.owner = ? \
                 AND NOT EXISTS (SELECT 1 FROM fs_tombstone_sweep s WHERE s.id = t.id)",
            )
            .await?;
            c.exec(
                "UPDATE fs_tombstone_object SET owner = '' WHERE owner = ? \
                 AND NOT EXISTS (SELECT 1 FROM fs_tombstone_sweep s WHERE s.id = fs_tombstone_object.id)",
                vec![text(&owner)],
            )
            .await?;
            Ok(Scrubbed { scrubbed, pending })
        };
        let out = work.await;
        let out = c.finish(out).await;
        if out.is_ok() {
            self.store.committed();
        }
        out.map_err(Into::into)
    }
}
