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

use fs_core_value::{ObjectId, Reference};
use fs_objects::codec::{get_int, id_value, text};

use crate::group_tables::PERSON;
use crate::{ObjectHost, Refusal};

/// How many people a group has besides its owner (direct person edges; the owner's own edge, if there is one, is not counted).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OtherPeople(pub u64);

/// Whether `who` may depart a group owned by `owner` that has `others` besides the owner. `who` is the person who leaves, who is removed,
/// or who deletes the group. The owner may not while others are in the group (`last-owner`); anybody else's departure is not this rule's.
#[must_use]
pub fn last_owner_may_depart(owner: &Reference, who: &Reference, others: OtherPeople) -> bool {
    owner != who || others.0 == 0
}

impl ObjectHost {
    /// The people of `group` besides `owner`, counted over the direct person edges.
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
        self.group_tables(0).await?;
        let sql = format!(
            "SELECT COUNT(*) FROM {} WHERE object = ? AND person <> ?",
            PERSON.name
        );
        let c = self.store.read().await;
        let rows = c
            .query(&sql, vec![id_value(group), text(&owner.canonical())])
            .await?;
        let n = rows.first().ok_or(Refusal::Unavailable)?;
        Ok(OtherPeople(
            u64::try_from(get_int(n, 0)?).map_err(|_| Refusal::Unavailable)?,
        ))
    }
}
