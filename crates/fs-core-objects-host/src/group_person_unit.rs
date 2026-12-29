//! The unit of a person word: the edge row, the consent it uses up, the sequence bump and the readings, in ONE write on the group.
//!
//! Pattern: Unit of work on the group (one revision, one activity).

use std::collections::BTreeMap;

use fs_core_objects_store::codec::{get_id, id_value, text};
use fs_core_objects_store::log::{FieldChange, Kind};
use fs_core_objects_store::log_codec::LogValue;
use fs_core_objects_store::{Need, Put, Require, RowRemove, Stamp, Unit, new_id, put_and_log};
use fs_core_value::{ObjectId, PersonRef, Reference, Revision};

use crate::extra::Extra;
use crate::group_tables::{CONSENT, PERSON, person_row, seq_bump, seq_reading};
use crate::group_words::{Act, ref_person};
use crate::host::Created;
use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal};

impl ObjectHost {
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn person_unit(
        &self,
        spec: &KindData,
        group: ObjectId,
        person: &Reference,
        act: Act,
        actor: &PersonRef,
        by_owner: bool,
        seen: &BTreeMap<ObjectId, Option<i64>>,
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
        // The owner is checked again inside the write; a manager's right is bound by the sequence readings above (group_manage.rs), so a change of it in between is `changed`.
        // Every person word bumps the sequence of its group and relies on the sequence of every group a manager's decision walked: a
        // change of any of them in between is `tree-moved` and the word decides again.
        let mut rows = extra.rows;
        let mut readings = Vec::new();
        for (walked, was) in seen {
            if *walked == group {
                let (row, reading) = seq_bump(group, *was);
                rows.push(row);
                readings.push(reading);
            } else {
                readings.push(seq_reading(*walked, *was));
            }
        }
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
            rows,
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
                any_of: Vec::new(),
                revision: None,
            }],
            readings,
            removes,
        };
        let revision = put_and_log(&self.store, &unit).await.map_err(|e| match e {
            fs_core_objects_store::Error::Required { .. }
            | fs_core_objects_store::Error::NotFound(_) => Refusal::RecordUnseen,
            fs_core_objects_store::Error::Moved { .. } => Refusal::Changed,
            other => other.into(),
        })?;
        Ok(Created {
            id: group,
            revision: revision.number(),
        })
    }

    /// The id of the edge of `who` in `group` and the id of the consent waiting for `who`, as far as they exist.
    pub(crate) async fn edge_and_consent(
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
