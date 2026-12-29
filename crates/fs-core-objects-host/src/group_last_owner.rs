//! The LAST-OWNER rule: a group always has its owner, so the owner cannot leave it, be removed from it, or delete it while other people
//! are in it; the group is handed over first (the host word of the handover needs the store to change a record's owner, which this base
//! cannot do: see the CHECKLIST card).
//!
//! The rule is ONE pure function ([`last_owner_may_depart`]) over the owner, the person who departs and how many other people the group
//! has; the count is read by [`ObjectHost::other_people`]. The words that take a person out of a group (`group_leave`, `group_member_remove`)
//! and the delete of a group call both AFTER they read the group's revision and BEFORE they write under it: a person who joins in between
//! bumps the revision, so the write is read again and the rule sees the new person.
//!
//! Pattern: Specification (one pure rule) with a Value object for the count.

use std::collections::BTreeSet;

use fs_core_objects_store::codec::{get_text, id_value, text};
use fs_core_value::{ObjectId, Reference};

/// The ids one query takes at once.
const CHUNK: usize = 400;

use crate::group_tables::PERSON;
use crate::{ObjectHost, Refusal};

/// How many people a group has besides its owner: the EFFECTIVE people, those in the group and in every live group nested below it
/// (counted once each; a trashed group and what hangs only below it are skipped; the owner is not counted).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OtherPeople(pub u64);

/// Whether `who` may depart a group owned by `owner` that has `others` besides the owner. `who` is the person who leaves, who is removed,
/// or who deletes the group. The owner may not while others are in the group (`last-owner`); anybody else's departure is not this rule's.
#[must_use]
pub fn last_owner_may_depart(owner: &Reference, who: &Reference, others: OtherPeople) -> bool {
    owner != who || others.0 == 0
}

impl ObjectHost {
    /// The effective people of `group` besides `owner`. A walk over a bound is `nest-too-wide`: the answer is a refusal, never "none".
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the leave, remove and delete words of the group kind call it, a later head"
        )
    )]
    pub(crate) async fn other_people(
        &self,
        group: ObjectId,
        owner: &Reference,
    ) -> Result<OtherPeople, Refusal> {
        let groups: Vec<ObjectId> = self
            .live_below(group)
            .await?
            .ok_or(Refusal::NestTooWide)?
            .into_iter()
            .collect();
        let who = text(&owner.canonical());
        let c = self.store.read().await;
        let mut people = BTreeSet::new();
        for chunk in groups.chunks(CHUNK) {
            let marks = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT DISTINCT person FROM {} WHERE person <> ? AND object IN ({marks})",
                PERSON.name
            );
            let mut params = vec![who.clone()];
            params.extend(chunk.iter().map(|i| id_value(*i)));
            for row in c.query(&sql, params).await? {
                people.insert(get_text(&row, 0)?);
            }
        }
        Ok(OtherPeople(u64::try_from(people.len()).unwrap_or(u64::MAX)))
    }
}
