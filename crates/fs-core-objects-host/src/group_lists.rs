//! The friend lists of groups: `group_list` (a group lists another as an entry) and `group_unlist`. A list edge is never walked, so
//! a cycle of lists is harmless and allowed; it still takes the one-relation-per-pair rule, so a pair is never nested and listed.
//!
//! Pattern: Unit of work on the listing group (the owner's act), the same spine as the person words.

use fs_core_objects_store::codec::{get_id, id_value};
use fs_core_objects_store::log::{FieldChange, Kind};
use fs_core_objects_store::log_codec::LogValue;
use fs_core_objects_store::{Need, Put, Require, RowRemove, Stamp, Unit, new_id, put_and_log};
use fs_core_value::{BasicValue, ObjectId, Revision};
use fs_door_client::WriteGrant;

use crate::group_tables::{LIST, list_row};
use crate::host::Created;
use crate::{ObjectHost, Refusal, caller};

impl ObjectHost {
    /// The group `holder` lists the group `held`: only the owner of the holder, and only a group the owner may see (H2: their own).
    pub async fn group_list(
        &self,
        holder_kind: &str,
        holder: ObjectId,
        held_kind: &str,
        held: ObjectId,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        self.list_word(holder_kind, holder, held_kind, held, true, grant, now)
            .await
    }

    /// The group `holder` no longer lists `held`: only the owner of the holder.
    pub async fn group_unlist(
        &self,
        holder_kind: &str,
        holder: ObjectId,
        held_kind: &str,
        held: ObjectId,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        self.list_word(holder_kind, holder, held_kind, held, false, grant, now)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn list_word(
        &self,
        holder_kind: &str,
        holder: ObjectId,
        held_kind: &str,
        held: ObjectId,
        add: bool,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (hs, hg) = self.group_of_kind(holder_kind)?;
        let (ts, tg) = self.group_of_kind(held_kind)?;
        let actor = caller::person(grant.call())?;
        self.group_tables(now).await?;
        let me = actor.id.canonical();
        for _ in 0..=self.limits.max_retries {
            let (rev, owner, _) = self.group_state(&hs, &hg, holder).await?;
            let (_, held_owner, _) = self.group_state(&ts, &tg, held).await?;
            if owner != me || (add && held_owner != me) {
                return Err(Refusal::RecordUnseen);
            }
            let edge = self.list_edge(holder, held).await?;
            let (rows, removes, old, new) = if add {
                if edge.is_some() || self.tied(holder, held).await? {
                    return Err(Refusal::GroupHeldTwice);
                }
                (
                    vec![list_row(new_id(now)?, holder, held, &actor, now)],
                    Vec::new(),
                    None,
                    Some(LogValue::Object(held)),
                )
            } else {
                let id = edge.ok_or(Refusal::NotNested)?;
                (
                    Vec::new(),
                    vec![RowRemove { table: &LIST, id }],
                    Some(LogValue::Object(held)),
                    None,
                )
            };
            let unit = Unit {
                object: holder,
                put: Put::Update {
                    expect: Revision::from_number(rev).ok_or(Refusal::Changed)?,
                    name: None,
                },
                activity: Kind::Update,
                actor: &actor,
                now,
                rows,
                changes: vec![FieldChange {
                    field: "listed".to_owned(),
                    row_key: Some(held.canonical()),
                    old,
                    new,
                }],
                stamp: Stamp::default(),
                requires: vec![Require {
                    field: crate::change_rows::RECORD.to_owned(),
                    object: holder,
                    kind: holder_kind,
                    need: Need::Live,
                    owner: Some(&actor),
                    any_of: Vec::new(),
                    revision: None,
                }],
                readings: Vec::new(),
                removes,
            };
            match put_and_log(&self.store, &unit).await {
                Ok(revision) => {
                    return Ok(Created {
                        id: holder,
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

    async fn list_edge(
        &self,
        holder: ObjectId,
        held: ObjectId,
    ) -> Result<Option<ObjectId>, Refusal> {
        let c = self.store.read().await;
        let sql = format!("SELECT id FROM {} WHERE object = ? AND held = ?", LIST.name);
        let rows = c
            .query(&sql, vec![id_value(holder), id_value(held)])
            .await?;
        Ok(rows.first().map(|r| get_id(r, 0)).transpose()?)
    }
}
