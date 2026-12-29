//! Who manages a group: the owner, or one hop through the managers group; a trashed managers group is none; the rule and the rights agree
//! under a change made at the same time.
//!
//! Pattern: Test double by hand - people join through the fixture's stored consent.

#![allow(clippy::many_single_char_names)]

use crate::group_managers_fixture::{host, join, make, may, set, trash, who};
use crate::group_nest_tests::{circle, host as nest_host, nest};
use crate::{GroupManage, ManagersView};

#[test]
fn the_rule_is_the_owner_or_a_member_of_live_managers_and_nobody_else() {
    let (owner, other) = (who(1), who(2));
    for (actor, view, want) in [
        (&owner, ManagersView::NoManagers, true),
        (&owner, ManagersView::NotManager, true),
        (&other, ManagersView::NoManagers, false),
        (&other, ManagersView::NotManager, false),
        (&other, ManagersView::Manager, true),
    ] {
        assert_eq!(GroupManage::may_manage(actor, &owner, view), want);
    }
}

#[tokio::test]
async fn a_member_of_the_managers_group_manages_and_a_member_of_another_managers_group_does_not() {
    let h = host().await;
    let (g, m, other_g, other_m) = (
        make(&h, "Circle", 1).await,
        make(&h, "Club", 1).await,
        make(&h, "Circle", 1).await,
        make(&h, "Club", 1).await,
    );
    join(&h, "Club", m, 1, 2).await;
    join(&h, "Club", other_m, 1, 3).await;
    set(&h, 1, ("Circle", g), ("Club", m), false).await.unwrap();
    set(&h, 1, ("Circle", other_g), ("Club", other_m), false)
        .await
        .unwrap();
    assert!(may(&h, "Circle", g, 1).await);
    assert!(may(&h, "Circle", g, 2).await);
    assert!(!may(&h, "Circle", g, 3).await);
    assert!(!may(&h, "Circle", g, 4).await);
    assert!(may(&h, "Circle", other_g, 3).await);
}

#[tokio::test]
async fn managers_unset_means_the_owner_only() {
    let h = host().await;
    let (g, m) = (make(&h, "Circle", 1).await, make(&h, "Club", 1).await);
    join(&h, "Club", m, 1, 2).await;
    assert!(may(&h, "Circle", g, 1).await && !may(&h, "Circle", g, 2).await);
    assert_eq!(h.rights_of("Circle", g).await.unwrap().managers, None);
}

#[tokio::test]
async fn the_managers_of_the_managers_group_have_no_right_on_the_group() {
    let h = host().await;
    let (g, m, mm) = (
        make(&h, "Circle", 1).await,
        make(&h, "Club", 1).await,
        make(&h, "Club", 1).await,
    );
    join(&h, "Club", mm, 1, 3).await;
    set(&h, 1, ("Circle", g), ("Club", m), false).await.unwrap();
    set(&h, 1, ("Club", m), ("Club", mm), false).await.unwrap();
    assert!(!may(&h, "Circle", g, 3).await);
    assert!(
        may(&h, "Club", m, 3).await,
        "they manage the managers group"
    );
}

#[tokio::test]
async fn a_trashed_managers_group_is_no_managers_and_the_owner_stays() {
    let h = host().await;
    let (g, m) = (make(&h, "Circle", 1).await, make(&h, "Club", 1).await);
    join(&h, "Club", m, 1, 2).await;
    set(&h, 1, ("Circle", g), ("Club", m), false).await.unwrap();
    assert!(may(&h, "Circle", g, 2).await);
    trash(&h, "Club", m, 1).await;
    assert!(!may(&h, "Circle", g, 2).await);
    let rights = h.rights_of("Circle", g).await.unwrap();
    assert_eq!((rights.managers, rights.stored), (None, Some(m)));
    assert!(may(&h, "Circle", g, 1).await, "the owner stays");
}

#[tokio::test]
async fn a_managers_group_gone_for_good_is_no_managers() {
    let h = host().await;
    let (g, m) = (make(&h, "Circle", 1).await, make(&h, "Club", 1).await);
    join(&h, "Club", m, 1, 2).await;
    set(&h, 1, ("Circle", g), ("Club", m), false).await.unwrap();
    let c = h.store.begin().await.unwrap();
    c.exec(
        "DELETE FROM objects WHERE id = ?",
        vec![fs_core_objects_store::codec::id_value(m)],
    )
    .await
    .unwrap();
    c.finish(Ok(())).await.unwrap();
    assert!(!may(&h, "Circle", g, 2).await);
}

#[tokio::test]
async fn a_person_of_a_group_nested_in_the_managers_group_manages_unless_that_group_is_trashed() {
    let h = nest_host(8).await;
    let (g, m, low) = (
        circle(&h, 1).await,
        circle(&h, 1).await,
        circle(&h, 1).await,
    );
    join_circle(&h, low, 2).await;
    nest(&h, 1, m, low).await.unwrap();
    assert!(!may(&h, "Circle", g, 2).await);
    set(&h, 1, ("Circle", g), ("Circle", m), false)
        .await
        .unwrap();
    assert!(may(&h, "Circle", g, 2).await);
    trash(&h, "Circle", low, 1).await;
    assert!(!may(&h, "Circle", g, 2).await);
}

async fn join_circle(h: &crate::ObjectHost, group: fs_core_value::ObjectId, p: u8) {
    join(h, "Circle", group, 1, p).await;
}

#[tokio::test]
async fn a_mirrored_group_follows_the_same_rule() {
    let h = host().await;
    let (g, m) = (make(&h, "Circle", 1).await, make(&h, "Club", 1).await);
    join(&h, "Club", m, 1, 2).await;
    set(&h, 1, ("Circle", g), ("Club", m), false).await.unwrap();
    let c = h.store.begin().await.unwrap();
    c.exec("UPDATE gmg_circle SET origin = 'mirrored'", Vec::new())
        .await
        .unwrap();
    c.finish(Ok(())).await.unwrap();
    let d = h.group_may_manage("Circle", g, &who(2)).await.unwrap();
    assert!(d.may && d.rights.mirrored);
}

#[tokio::test]
async fn the_rule_and_the_rights_agree_while_the_managers_change() {
    let h = host().await;
    let g = make(&h, "Circle", 1).await;
    let (m2, m3) = (make(&h, "Club", 1).await, make(&h, "Club", 1).await);
    join(&h, "Club", m2, 1, 2).await;
    join(&h, "Club", m3, 1, 3).await;
    set(&h, 1, ("Circle", g), ("Club", m2), false)
        .await
        .unwrap();
    let changer = async {
        for i in 0..12 {
            let m = if i % 2 == 0 { m3 } else { m2 };
            set(&h, 1, ("Circle", g), ("Club", m), false).await.unwrap();
        }
    };
    let asker = async {
        for _ in 0..12 {
            let d2 = h.group_may_manage("Circle", g, &who(2)).await.unwrap();
            assert_eq!(d2.may, d2.rights.managers == Some(m2), "{d2:?}");
            let d3 = h.group_may_manage("Circle", g, &who(3)).await.unwrap();
            assert_eq!(d3.may, d3.rights.managers == Some(m3), "{d3:?}");
        }
    };
    tokio::join!(changer, asker);
}
