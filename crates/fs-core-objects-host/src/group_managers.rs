//! The words that name or drop the MANAGERS group of a group: `group_managers_set` and `group_managers_clear`. Only the OWNER may (never a
//! manager: managers cannot appoint managers), only a person, never a mirrored group.
//!
//! The change is an `Update` activity on the group (field `managers`, the old and the new group), written in ONE unit with the managers row
//! under the revision read, so it is logged and a lost race reads again, up to `Limits::max_retries`. Every refusal that could tell a
//! stranger something answers `record-unseen`: an absent, trashed, unseen or foreign group look alike.
//!
//! Pattern: Unit of work (read, decide, write under the revision read, retry a bounded number of times).

use fs_core_objects_store::codec::{get_text, id_value, text};
use fs_core_objects_store::log::{FieldChange, Kind};
use fs_core_objects_store::log_codec::LogValue;
use fs_core_objects_store::{Need, Put, Require, RowRemove, Stamp, Unit, put_and_log};
use fs_core_value::{ObjectId, PersonRef, Reference, Revision};
use fs_door_client::{Verified, WriteGrant};

use crate::group_managers_tables::{MANAGERS, managers_row};
use crate::host::Created;
use crate::sight::sees_all;
use crate::{ObjectHost, Refusal, caller};

/// A group and the kind it is of.
#[derive(Clone, Copy, Debug)]
pub struct GroupAt<'a> {
    /// The kind of the group.
    pub kind: &'a str,
    /// The group.
    pub id: ObjectId,
}

impl ObjectHost {
    /// Names `managers` the managers group of `group` of `kind`: only the owner, a person. The managers group must be live, of the same
    /// name space and SEEN by the owner; it may be the group itself only when `allow_self` is true (`group-managers-self` otherwise).
    /// A managers group already named is replaced.
    pub async fn group_managers_set(
        &self,
        kind: &str,
        group: ObjectId,
        managers: GroupAt<'_>,
        allow_self: bool,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        self.managers_word(kind, group, Some((managers, allow_self)), grant.call(), now)
            .await
    }

    /// Drops the managers group of `group`: only the owner, a person. A group without managers answers its revision and writes nothing.
    pub async fn group_managers_clear(
        &self,
        kind: &str,
        group: ObjectId,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        self.managers_word(kind, group, None, grant.call(), now)
            .await
    }

    async fn managers_word(
        &self,
        kind: &str,
        group: ObjectId,
        set: Option<(GroupAt<'_>, bool)>,
        call: &Verified,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (spec, _) = self.group_of_kind(kind)?;
        let actor = caller::person(call)?;
        if let Some((m, _)) = set {
            self.group_of_kind(m.kind)?;
        }
        self.group_managers_tables(now).await?;
        for _ in 0..=self.limits.max_retries {
            let rights = self.rights_of(kind, group).await?;
            // Only the owner: a manager (or anybody else) answers like an absent group.
            if rights.owner != actor.id {
                return Err(Refusal::RecordUnseen);
            }
            if rights.mirrored {
                return Err(Refusal::GroupMirrored);
            }
            if let Some((m, allow_self)) = set {
                if m.id == group && !allow_self {
                    return Err(Refusal::GroupManagersSelf);
                }
                self.owner_sees_managers(&actor, kind, m).await?;
            } else if rights.stored.is_none() {
                return Ok(Created {
                    id: group,
                    revision: rights.revision,
                });
            }
            let (rows, removes) = match set {
                Some((m, _)) => (vec![managers_row(group, m.id, &actor, now)], Vec::new()),
                None => (
                    Vec::new(),
                    vec![RowRemove {
                        table: &MANAGERS,
                        id: group,
                    }],
                ),
            };
            let mut requires = vec![Require {
                field: crate::change_rows::RECORD.to_owned(),
                object: group,
                kind: &spec.kind,
                need: Need::Live,
                owner: Some(&actor),
                any_of: Vec::new(),
                revision: None,
            }];
            if let Some((m, _)) = set {
                requires.push(Require {
                    field: "managers".to_owned(),
                    object: m.id,
                    kind: m.kind,
                    need: Need::Live,
                    owner: None,
                    any_of: Vec::new(),
                    revision: None,
                });
            }
            let unit = Unit {
                object: group,
                put: Put::Update {
                    expect: Revision::from_number(rights.revision).ok_or(Refusal::Changed)?,
                    name: None,
                },
                activity: Kind::Update,
                actor: &actor,
                now,
                rows,
                changes: vec![FieldChange {
                    field: "managers".to_owned(),
                    row_key: None,
                    old: rights.stored.map(LogValue::Object),
                    new: set.map(|(m, _)| LogValue::Object(m.id)),
                }],
                stamp: Stamp::default(),
                requires,
                readings: Vec::new(),
                removes,
            };
            match put_and_log(&self.store, &unit).await {
                Ok(revision) => {
                    return Ok(Created {
                        id: group,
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

    /// The managers group `m` must exist and be live, be SEEN by `actor`, and be of the name space of `kind`. Today the sight of a group is
    /// its owner's, or everybody's for a shared kind (`sight.rs`); the members' sight of the group comes with the sight function of the
    /// groups, so until then an effective member of the managers group sees it too. Everything but the space answers `record-unseen`; the
    /// space is told only to who sees the group (so it is no oracle for a group of another space).
    async fn owner_sees_managers(
        &self,
        actor: &PersonRef,
        kind: &str,
        m: GroupAt<'_>,
    ) -> Result<(), Refusal> {
        let (_, g) = self.group_of_kind(kind)?;
        let (mspec, mg) = self.group_of_kind(m.kind)?;
        let sql = format!(
            "SELECT o.attributed_to_id FROM objects o JOIN {} t ON t.object = o.id \
             WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL",
            mspec.table.name
        );
        let rows = {
            let c = self.store.read().await;
            c.query(&sql, vec![id_value(m.id), text(&mspec.kind)])
                .await?
        };
        let owner = rows.first().ok_or(Refusal::RecordUnseen)?;
        let owner = Reference::parse(&get_text(owner, 0)?).map_err(|_| Refusal::Unavailable)?;
        let sees =
            sees_all(&mspec) || owner == actor.id || self.effective_member(m.id, &actor.id).await?;
        if !sees {
            return Err(Refusal::RecordUnseen);
        }
        if mg.space_of(m.kind) != g.space_of(kind) {
            return Err(Refusal::GroupSpaceDiffers);
        }
        Ok(())
    }
}
