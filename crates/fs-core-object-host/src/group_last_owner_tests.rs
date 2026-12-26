//! The last-owner rule: the owner cannot depart a group that has other people; anybody else's departure is not its business.
//!
//! Pattern: Specification rows over the pure rule, plus the count over a real group.

#![allow(clippy::many_single_char_names)]

use crate::group_managers_fixture::{host, join, make, who};
use crate::{OtherPeople, last_owner_may_depart};

#[test]
fn the_owner_departs_only_from_a_group_without_other_people() {
    let (owner, other) = (who(1), who(2));
    assert!(last_owner_may_depart(&owner, &owner, OtherPeople(0)));
    assert!(!last_owner_may_depart(&owner, &owner, OtherPeople(1)));
    assert!(!last_owner_may_depart(&owner, &owner, OtherPeople(500)));
    assert!(last_owner_may_depart(&owner, &other, OtherPeople(500)));
}

#[tokio::test]
async fn the_count_leaves_out_the_owner_and_follows_the_edges() {
    let h = host().await;
    let g = make(&h, "Circle", 1).await;
    assert_eq!(h.other_people(g, &who(1)).await, Ok(OtherPeople(0)));
    join(&h, "Circle", g, 1, 1).await;
    assert_eq!(h.other_people(g, &who(1)).await, Ok(OtherPeople(0)));
    join(&h, "Circle", g, 1, 2).await;
    join(&h, "Circle", g, 1, 3).await;
    assert_eq!(h.other_people(g, &who(1)).await, Ok(OtherPeople(2)));
    let (owner, count) = (who(1), h.other_people(g, &who(1)).await.unwrap());
    assert!(!last_owner_may_depart(&owner, &owner, count));
    // After the others left, the owner may.
    for p in [2, 3] {
        let v = crate::support::me(p);
        let w = v.write().unwrap();
        h.group_leave("Circle", g, &w, crate::group_managers_fixture::T0)
            .await
            .unwrap();
    }
    let count = h.other_people(g, &owner).await.unwrap();
    assert!(last_owner_may_depart(&owner, &owner, count));
}
