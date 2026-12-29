//! The owner's listing of the people of a group: a page of edges by person, a keyset cursor.
//!
//! Pattern: Keyset paging (the cursor is the last person of the page).

use std::fmt::Write as _;

use fs_core_objects_store::codec::{get_int, get_text, id_value, text};
use fs_core_value::{ObjectId, Reference};
use fs_door_client::Verified;

use crate::group_tables::PERSON;
use crate::{ObjectHost, Refusal, caller};

/// One person of a group, as the owner sees the edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupPerson {
    /// The person.
    pub person: Reference,
    /// Who made the edge (the owner who took the person in, or the person on their own act).
    pub added_by: Reference,
    /// When, in milliseconds.
    pub added_at: i64,
}

/// A page of the people of a group, by person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupPersonsPage {
    /// The edges, in the order of the person's id.
    pub persons: Vec<GroupPerson>,
    /// The last person of this page when more follow (the cursor of the next call); `None` = the end.
    pub next: Option<Reference>,
}

impl ObjectHost {
    /// The people of the group `group`, a page after `after`: the owner's listing (the members' own sight comes with the sight function
    /// of the groups). `limit` is cut to the host's page size.
    pub async fn group_members(
        &self,
        kind: &str,
        group: ObjectId,
        after: Option<&Reference>,
        limit: usize,
        call: &Verified,
    ) -> Result<GroupPersonsPage, Refusal> {
        let (spec, g) = self.group_of_kind(kind)?;
        let actor = caller::person(call)?;
        let (_, owner, _) = self.group_state(&spec, &g, group).await?;
        if owner != actor.id.canonical() {
            return Err(Refusal::RecordUnseen);
        }
        self.group_tables(0).await?;
        let take = limit.clamp(1, self.limits.max_page);
        let c = self.store.read().await;
        let mut sql = format!(
            "SELECT person, added_by, added_at FROM {} WHERE object = ?",
            PERSON.name
        );
        let mut params = vec![id_value(group)];
        if let Some(a) = after {
            sql.push_str(" AND person > ?");
            params.push(text(&a.canonical()));
        }
        let _ = write!(sql, " ORDER BY person LIMIT {}", take + 1);
        let rows = c.query(&sql, params).await?;
        let mut persons = Vec::new();
        for r in rows.iter().take(take) {
            let parse = |i| Reference::parse(&get_text(r, i)?).map_err(|_| Refusal::Unavailable);
            persons.push(GroupPerson {
                person: parse(0)?,
                added_by: parse(1)?,
                added_at: get_int(r, 2)?,
            });
        }
        let next = (rows.len() > take)
            .then(|| persons.last().map(|p| p.person.clone()))
            .flatten();
        Ok(GroupPersonsPage { persons, next })
    }
}
