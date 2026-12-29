//! `purge`: a record in the trash is destroyed for good, by its owner's own hand.
//!
//! In ONE transaction the host checks that the record is in the trash, is the caller's and still has the revision the caller saw, writes a
//! TOMBSTONE (the object id, the kind, the time and the owner id, nothing else, so a sync can say "gone"), removes the log of the object
//! (no field value of it survives in the log) and deletes the object row; the typed rows of the record and its parts go with it by the
//! declared cascade. A reference column of ANOTHER record is never touched: it stays and reads its target as gone. After the commit the
//! FOLLOWERS of the record are purged, each in a unit of its own (idempotent: a follower already gone is not found), and the bytes of a
//! content record are released when no record holds the digest any more (the host decides, never a caller).
//!
//! A kind with words of its own for its lifecycle (a group, a shelf, a tree, a run log) offers no purge; a run or an AI never purges.
//!
//! Pattern: Unit of work (one transaction), then an idempotent sweep (one unit per follower).

use fs_core_door_client::WriteGrant;
use fs_core_value::{Digest, ObjectId, PersonRef};
use fs_format_fsp::WordSet;
use fs_objects::codec::{get_int, get_text, id_value, int, text};
use fs_objects::spec::Logical::{Int, Ref, Text};
use fs_objects::{Col, Domain, Step, Table};

use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal, caller};

/// The tombstones: one row per purged object, the id and nothing of its content.
const TOMBSTONE: Table = Table {
    name: "fs_tombstone_object",
    cols: &[
        Col::req("id", Ref),
        Col::req("kind", Text),
        Col::req("purged", Int),
        Col::req("owner", Text),
    ],
    constraints: &["PRIMARY KEY (id)"],
    indexes: &[],
};

static DOMAIN: Domain = Domain::new(
    "fs_tombstone",
    "the ids of purged objects: kind, time and owner only",
    &[TOMBSTONE],
    &[Step::Create(&[TOMBSTONE])],
);

/// What a tombstone says of a purged object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Purged {
    /// The kind the object had.
    pub kind: String,
    /// When it was purged (milliseconds).
    pub at: i64,
}

impl ObjectHost {
    /// Destroys the record `id` of `kind`, which is in the trash, is the caller's and has the revision `expect`.
    ///
    /// # Errors
    /// `word-not-offered` (the kind has no trash set, or words of its own for its lifecycle), `actor-not-a-person` (a run, an AI seat, a
    /// machine seat), `record-unseen` (absent, not in the trash, not the caller's), `changed` (the revision moved).
    pub async fn purge(
        &self,
        kind: &str,
        id: ObjectId,
        expect: u64,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<(), Refusal> {
        let spec = self.kind(kind)?;
        if !spec.sets.contains(&WordSet::Trash)
            || spec.group.is_some()
            || spec.layered.is_some()
            || spec.members.is_some()
            || spec.run_log.is_some()
        {
            return Err(Refusal::WordNotOffered(format!("{}.purge", spec.kind)));
        }
        let actor = caller::person(grant.call())?;
        self.tombstone_tables(now).await?;
        let owner = actor.id.canonical();
        // The bytes of a content record are NOT released here: a release needs one lock per digest shared with the stores that seal the
        // same bytes (a card); until then the blob stays.
        self.purge_unit(&spec, id, Some((expect, &actor)), now)
            .await?;
        self.purge_followers(&spec, id, &owner, now).await?;
        Ok(())
    }

    /// What the tombstone of `id` says; `None` when the object was never purged here.
    ///
    /// # Errors
    /// [`Refusal::Unavailable`] when the store refuses.
    pub async fn purged(&self, id: ObjectId) -> Result<Option<Purged>, Refusal> {
        let c = self.store.read().await;
        let rows = c
            .query(
                "SELECT kind, purged FROM fs_tombstone_object WHERE id = ?",
                vec![id_value(id)],
            )
            .await;
        // No tombstone table yet: nothing was ever purged.
        let Ok(rows) = rows else { return Ok(None) };
        rows.first()
            .map(|r| {
                Ok(Purged {
                    kind: get_text(r, 0)?,
                    at: get_int(r, 1)?,
                })
            })
            .transpose()
            .map_err(|_: fs_objects::Error| Refusal::Unavailable)
    }

    async fn tombstone_tables(&self, now: i64) -> Result<(), Refusal> {
        self.tombstone_tables
            .get_or_try_init(|| async {
                self.store
                    .register_module_domain(&DOMAIN, now)
                    .await
                    .map_err(|_| Refusal::Unavailable)
            })
            .await?;
        Ok(())
    }

    /// The one transaction of a purge. `check` = the revision and the owner the caller named (a follower of a purged record is swept without
    /// them). Answers the digest of the content the record held, if any (not released yet, see `purge`).
    async fn purge_unit(
        &self,
        spec: &KindData,
        id: ObjectId,
        check: Option<(u64, &PersonRef)>,
        now: i64,
    ) -> Result<Option<Digest>, Refusal> {
        let c = self.store.begin().await?;
        let work = async {
            let rows = c
                .query(
                    "SELECT o.rev, o.deleted, o.attributed_to_id FROM objects o WHERE o.id = ? AND o.type = ?",
                    vec![id_value(id), text(&spec.kind)],
                )
                .await?;
            let unseen = || fs_objects::Error::Required {
                field: "purge".to_owned(),
            };
            let row = rows.first().ok_or_else(unseen)?;
            let owner = get_text(row, 2)?;
            if let Some((expect, actor)) = check {
                if owner != actor.id.canonical()
                    || row.get(1).is_none_or(|v| matches!(v, turso::Value::Null))
                {
                    return Err(unseen());
                }
                if get_int(row, 0)? != i64::try_from(expect).unwrap_or(-1) {
                    return Err(fs_objects::Error::Moved {
                        field: "purge".to_owned(),
                    });
                }
            }
            let digest = self.held_digest(&c, spec, id).await?;
            c.exec(
                "INSERT INTO fs_tombstone_object (id, kind, purged, owner) VALUES (?, ?, ?, ?) \
                 ON CONFLICT (id) DO NOTHING",
                vec![id_value(id), text(&spec.kind), int(now), text(&owner)],
            )
            .await?;
            fs_objects::log::purge_log(&c, id).await?;
            c.exec("DELETE FROM objects WHERE id = ?", vec![id_value(id)])
                .await?;
            Ok(digest)
        };
        let out = work.await;
        let out = c.finish(out).await;
        if out.is_ok() {
            self.store.committed();
        }
        out.map_err(|e| match e {
            fs_objects::Error::Required { .. } => Refusal::RecordUnseen,
            fs_objects::Error::Moved { .. } => Refusal::Changed,
            other => other.into(),
        })
    }

    /// The digest of the content a record holds (a kind with content fields), read inside the unit of the purge.
    async fn held_digest(
        &self,
        c: &fs_objects::Conn<'_>,
        spec: &KindData,
        id: ObjectId,
    ) -> fs_objects::Result<Option<Digest>> {
        let Some(names) = &spec.content_fields else {
            return Ok(None);
        };
        let Some(column) = spec
            .table
            .cols
            .iter()
            .find(|col| crate::host::kebab(col.name) == names[1])
        else {
            return Ok(None);
        };
        let sql = format!(
            "SELECT {} FROM {} WHERE object = ?",
            column.name, spec.table.name
        );
        let rows = c.query(&sql, vec![id_value(id)]).await?;
        Ok(rows
            .first()
            .and_then(|r| get_text(r, 0).ok())
            .and_then(|t| Digest::parse(&t).ok()))
    }

    /// Purges every record that follows `parent` (of `spec`), each in a unit of its own, then theirs. A follower that is gone is not found,
    /// so a repeat does nothing.
    async fn purge_followers(
        &self,
        spec: &KindData,
        parent: ObjectId,
        owner: &str,
        now: i64,
    ) -> Result<(), Refusal> {
        let followers: Vec<std::sync::Arc<KindData>> = self
            .kinds
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|k| k.follows.as_ref().is_some_and(|f| f.parent == spec.kind))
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
                Box::pin(self.purge_unit(&follower, child, None, now)).await?;
                Box::pin(self.purge_followers(&follower, child, owner, now)).await?;
            }
        }
        Ok(())
    }
}
