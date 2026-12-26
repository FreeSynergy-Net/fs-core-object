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

#[tokio::test]
async fn people_only_in_a_nested_group_count_and_a_trashed_nested_group_does_not() {
    use crate::group_managers_fixture::trash;
    use crate::group_nest_tests::{circle, host as nest_host, nest};
    let h = nest_host(8).await;
    let (g, low) = (circle(&h, 1).await, circle(&h, 1).await);
    join(&h, "Circle", low, 1, 2).await;
    join(&h, "Circle", low, 1, 3).await;
    join(&h, "Circle", g, 1, 3).await;
    assert_eq!(h.other_people(g, &who(1)).await, Ok(OtherPeople(1)));
    nest(&h, 1, g, low).await.unwrap();
    // Two people, one of them in both groups: counted once; the owner is never counted.
    join(&h, "Circle", low, 1, 1).await;
    assert_eq!(h.other_people(g, &who(1)).await, Ok(OtherPeople(2)));
    let owner = who(1);
    assert!(!last_owner_may_depart(
        &owner,
        &owner,
        h.other_people(g, &owner).await.unwrap()
    ));
    trash(&h, "Circle", low, 1).await;
    assert_eq!(h.other_people(g, &who(1)).await, Ok(OtherPeople(1)));
}

#[tokio::test]
async fn a_group_whose_only_other_people_sit_in_a_nested_group_is_not_departable() {
    use crate::group_nest_tests::{circle, host as nest_host, nest};
    let h = nest_host(8).await;
    let (g, low) = (circle(&h, 1).await, circle(&h, 1).await);
    join(&h, "Circle", low, 1, 2).await;
    nest(&h, 1, g, low).await.unwrap();
    let owner = who(1);
    let count = h.other_people(g, &owner).await.unwrap();
    assert_eq!(count, OtherPeople(1));
    assert!(!last_owner_may_depart(&owner, &owner, count));
}
