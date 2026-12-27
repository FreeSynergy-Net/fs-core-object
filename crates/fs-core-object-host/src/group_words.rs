//! The words of the people of a group: `group_create` (a group of the host's own truth), `group_member_add` (an owner takes in a person
//! who consented), `group_member_remove`, `group_leave` (a person goes out by their own act) and `group_members` (the owner's listing, in `group_page.rs`).
//!
//! A person edge is a row of a host-owned table, written in ONE unit with a new revision of the group and an `Update` activity on it
//! (field `person`, the row key the person), so the log and the feed carry it like any other change. The group's revision is read inside
//! the word and the write is compare-and-set on it: a lost race reads again, up to `Limits::max_retries`.
//!
//! Pattern: Unit of work (read, decide, write under the revision read, retry a bounded number of times).

use fs_core_door_client::{Verified, WriteGrant};
use fs_core_value::{ObjectId, PartyKind, PersonRef, Reference, Revision};
use fs_objects::codec::{get_id, get_int, get_text, id_value, text};
use fs_objects::log::{FieldChange, Kind};
use fs_objects::log_codec::LogValue;
use fs_objects::{Need, Put, Require, RowRemove, Stamp, Unit, new_id, put_and_log};

use crate::extra::Extra;
use crate::group_spec::{GroupSpec, ORIGIN_MIRRORED, ORIGIN_OWN};
use crate::group_tables::{CONSENT, PERSON, person_row};
use crate::host::{Created, kebab};
use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal, caller};

/// What a person word decides: take in, send away, or step out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    Add,
    Remove,
    Leave,
}

fn ref_person(r: &Reference) -> PersonRef {
    PersonRef {
        id: r.clone(),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

impl ObjectHost {
    /// Makes a group of `kind` with the fields `given`; the host writes `origin` (`own`) and leaves `external` empty. The columns of the
    /// spec are refused in `given` (`field-read-only`).
    pub async fn group_create(
        &self,
        kind: &str,
        given: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (_, g) = self.group_of_kind(kind)?;
        let actor = &caller::person(grant.call())?;
        if let Some(name) = given
            .iter()
            .map(|(n, _)| n)
            .find(|n| g.trusted().contains(n))
        {
            return Err(Refusal::ReadOnly(name.clone()));
        }
        let mut all = given.to_vec();
        all.push((kebab(&g.origin), ORIGIN_OWN.to_owned()));
        self.create_trusted(kind, &all, actor, now, &g.trusted(), Extra::default())
            .await
    }

    /// Takes `person` into the group `group` of `kind`: only the owner, only a person who consented by their OWN act (a request of theirs
    /// or an acceptance stored with their stamp; the word removes it in the same unit), never a mirrored group.
    pub async fn group_member_add(
        &self,
        kind: &str,
        group: ObjectId,
        person: &Reference,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        self.person_word(kind, group, person, Act::Add, grant.call(), now)
            .await
    }

    /// Sends `person` out of the group: only the owner.
    pub async fn group_member_remove(
        &self,
        kind: &str,
        group: ObjectId,
        person: &Reference,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        self.person_word(kind, group, person, Act::Remove, grant.call(), now)
            .await
    }

    /// The caller leaves the group: any person removes their own edge, no right on the group needed.
    pub async fn group_leave(
        &self,
        kind: &str,
        group: ObjectId,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let me = caller::person(grant.call())?.id;
        self.person_word(kind, group, &me, Act::Leave, grant.call(), now)
            .await
    }

    async fn person_word(
        &self,
        kind: &str,
        group: ObjectId,
        person: &Reference,
        act: Act,
        call: &Verified,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (spec, g) = self.group_of_kind(kind)?;
        let actor = caller::person(call)?;
        self.group_tables(now).await?;
        for _ in 0..=self.limits.max_retries {
            let (rev, owner, origin) = self.group_state(&spec, &g, group).await?;
            // Leaving is the one word that needs no right on the group; every other word is the owner's or (one hop) a member of the
            // managers group's, and answers like a missing group to anybody else (no oracle for an edge of a group one may not write).
            let by_owner = owner == actor.id.canonical();
            if act != Act::Leave && !by_owner && !self.manages(kind, group, &actor.id).await? {
                return Err(Refusal::RecordUnseen);
            }
            // A person who is not in the group learns nothing about it: a leave without an edge answers like an absent group, before
            // anything is said about the origin.
            if act == Act::Leave
                && self
                    .edge_and_consent(group, &person.canonical())
                    .await?
                    .0
                    .is_none()
            {
                return Err(Refusal::RecordUnseen);
            }
            if origin == ORIGIN_MIRRORED {
                return Err(Refusal::GroupMirrored);
            }
            match self
                .person_unit(&spec, group, person, act, &actor, by_owner, rev, now)
                .await
            {
                Err(Refusal::Changed) => {}
                done => return done,
            }
        }
        Err(Refusal::Changed)
    }

    /// The live group's revision, its owner and its origin; the group is `record-unseen` when absent, trashed or of another kind.
    pub(crate) async fn group_state(
        &self,
        spec: &KindData,
        g: &GroupSpec,
        group: ObjectId,
    ) -> Result<(u64, String, String), Refusal> {
        let c = self.store.read().await;
        let sql = format!(
            "SELECT o.rev, o.attributed_to_id, t.{} FROM objects o JOIN {} t ON t.object = o.id \
             WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL",
            g.origin, spec.table.name
        );
        let rows = c
            .query(&sql, vec![id_value(group), text(&spec.kind)])
            .await?;
        let row = rows.first().ok_or(Refusal::RecordUnseen)?;
        Ok((
            u64::try_from(get_int(row, 0)?).map_err(|_| Refusal::Unavailable)?,
            get_text(row, 1)?,
            get_text(row, 2)?,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    async fn person_unit(
        &self,
        spec: &KindData,
        group: ObjectId,
        person: &Reference,
        act: Act,
        actor: &PersonRef,
        by_owner: bool,
        rev: u64,
        now: i64,
    ) -> Result<Created, Refusal> {
        let who = person.canonical();
        let (edge, consent) = self.edge_and_consent(group, &who).await?;
        let mut extra = Extra::default();
        let mut removes = Vec::new();
        let member = ref_person(person);
        let change = match act {
            Act::Add => {
                if edge.is_some() {
                    return Err(Refusal::AlreadyMember);
                }
                let consent = consent.ok_or(Refusal::ConsentMissing)?;
                extra
                    .rows
                    .push(person_row(new_id(now)?, group, &member, actor, now));
                removes.push(RowRemove {
                    table: &CONSENT,
                    id: consent,
                });
                (None, Some(LogValue::Person(member)))
            }
            Act::Remove | Act::Leave => {
                let edge = edge.ok_or(Refusal::NotMember)?;
                removes.push(RowRemove {
                    table: &PERSON,
                    id: edge,
                });
                (Some(LogValue::Person(member)), None)
            }
        };
        // The owner is checked again inside the write; a manager's right was read before it (the window written down in group_manage.rs).
        let owned = (act != Act::Leave && by_owner).then_some(actor);
        let unit = Unit {
            object: group,
            put: Put::Update {
                expect: Revision::from_number(rev).ok_or(Refusal::Changed)?,
                name: None,
            },
            activity: Kind::Update,
            actor,
            now,
            rows: extra.rows,
            changes: vec![FieldChange {
                field: "person".to_owned(),
                row_key: Some(who),
                old: change.0,
                new: change.1,
            }],
            stamp: Stamp::default(),
            requires: vec![Require {
                field: crate::change_rows::RECORD.to_owned(),
                object: group,
                kind: &spec.kind,
                need: Need::Live,
                owner: owned,
            }],
            readings: Vec::new(),
            removes,
        };
        let revision = put_and_log(&self.store, &unit).await.map_err(|e| match e {
            fs_objects::Error::Required { .. } | fs_objects::Error::NotFound(_) => {
                Refusal::RecordUnseen
            }
            other => other.into(),
        })?;
        Ok(Created {
            id: group,
            revision: revision.number(),
        })
    }

    /// The id of the edge of `who` in `group` and the id of the consent waiting for `who`, as far as they exist.
    async fn edge_and_consent(
        &self,
        group: ObjectId,
        who: &str,
    ) -> Result<(Option<ObjectId>, Option<ObjectId>), Refusal> {
        let c = self.store.read().await;
        let one = |table: &str| format!("SELECT id FROM {table} WHERE object = ? AND person = ?");
        let params = || vec![id_value(group), text(who)];
        let edge = c.query(&one(PERSON.name), params()).await?;
        // Only a consent the PERSON made counts (their own request to join, or their acceptance stored with their stamp): a person
        // never enters by another's act alone.
        let own = format!("{} AND made_by = ?", one(CONSENT.name));
        let consent = c
            .query(&own, vec![id_value(group), text(who), text(who)])
            .await?;
        Ok((
            edge.first().map(|r| get_id(r, 0)).transpose()?,
            consent.first().map(|r| get_id(r, 0)).transpose()?,
        ))
    }
}

impl ObjectHost {
    /// Whether `actor` is an effective member of the managers group of `group` (the owner is decided by the caller).
    async fn manages(
        &self,
        kind: &str,
        group: ObjectId,
        actor: &Reference,
    ) -> Result<bool, Refusal> {
        Ok(self.group_may_manage(kind, group, actor).await?.may)
    }
}
