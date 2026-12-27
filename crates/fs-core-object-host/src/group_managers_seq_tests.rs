//! The manager's right is decided under the sequence of every group the decision walked, and a write that relies on it is refused when
//! any of them changed in between: a person edge anywhere below the managers group, a nest, a trash or a restore. Every person word bumps
//! the sequence of its group. A walk over the bound is no manager.
//!
//! Pattern: Test over the real units; a stale decision is replayed by hand into the unit the word builds.

use std::collections::{BTreeMap, BTreeSet};

use crate::group_managers_fixture::{T0, join, may, set, trash};
use crate::group_nest_tests::{circle, host as nest_host, nest};
use crate::group_words::Act;
use crate::support::{me, person};
use crate::{ObjectHost, Refusal};
use fs_core_value::{ObjectId, PartyKind, PersonRef};

fn by(n: u8) -> PersonRef {
    PersonRef {
        id: person(n),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

async fn seq(h: &ObjectHost, group: ObjectId) -> Option<i64> {
    h.group_seqs(&BTreeSet::from([group])).await.unwrap()[0]
}

/// The world: `g` is managed by `m`, which holds `low`; person 2 is in `low`, person 3 is in `g`.
async fn world(h: &ObjectHost) -> (ObjectId, ObjectId, ObjectId) {
    let (g, m, low) = (circle(h, 1).await, circle(h, 1).await, circle(h, 1).await);
    join(h, "Circle", low, 1, 2).await;
    nest(h, 1, m, low).await.unwrap();
    set(h, 1, ("Circle", g), ("Circle", m), false)
        .await
        .unwrap();
    join(h, "Circle", g, 1, 3).await;
    (g, m, low)
}

/// What a manager's word relies on: the sequence of the group and of every group of the decision (read now).
async fn relied_on(h: &ObjectHost, g: ObjectId, p: u8) -> BTreeMap<ObjectId, Option<i64>> {
    let d = h.group_may_manage("Circle", g, &person(p)).await.unwrap();
    assert!(d.may);
    let mut seen: BTreeMap<ObjectId, Option<i64>> = BTreeMap::from([(g, seq(h, g).await)]);
    seen.extend(d.walked);
    seen
}

/// The removal of person 3 from `g` by person 2, built from a decision read earlier (`seen`) as the word builds it.
async fn stale_remove(
    h: &ObjectHost,
    g: ObjectId,
    seen: &BTreeMap<ObjectId, Option<i64>>,
) -> Result<(), Refusal> {
    let (spec, group) = h.group_of_kind("Circle").unwrap();
    let rev = h.group_state(&spec, &group, g).await.unwrap().0;
    h.person_unit(
        &spec,
        g,
        &person(3),
        Act::Remove,
        &by(2),
        false,
        seen,
        rev,
        T0 + 9,
    )
    .await
    .map(|_| ())
}

#[tokio::test]
async fn a_manager_removed_from_a_nested_group_in_between_does_not_write() {
    let h = nest_host(8).await;
    let (g, _m, low) = world(&h).await;
    let seen = relied_on(&h, g, 2).await;
    let owner = me(1);
    h.group_member_remove("Circle", low, &person(2), &owner.write().unwrap(), T0 + 5)
        .await
        .unwrap();
    assert_eq!(
        stale_remove(&h, g, &seen).await.unwrap_err().code(),
        "changed"
    );
    assert!(!may(&h, "Circle", g, 2).await);
}

#[tokio::test]
async fn a_nest_a_trash_and_a_restore_below_the_managers_group_re_decide_the_write() {
    let h = nest_host(8).await;
    let (g, m, low) = world(&h).await;
    let seen = relied_on(&h, g, 2).await;
    let before = seq(&h, low).await;
    trash(&h, "Circle", low, 1).await;
    assert_ne!(seq(&h, low).await, before);
    assert_eq!(
        stale_remove(&h, g, &seen).await.unwrap_err().code(),
        "changed"
    );
    let after_trash = seq(&h, low).await;
    let owner = me(1);
    h.restore("Circle", low, &owner.write().unwrap(), T0 + 6)
        .await
        .unwrap();
    assert_ne!(seq(&h, low).await, after_trash);
    // A nest below the managers group changes the sequence of the managers group.
    let seen = relied_on(&h, g, 2).await;
    let extra = circle(&h, 1).await;
    nest(&h, 1, m, extra).await.unwrap();
    assert_eq!(
        stale_remove(&h, g, &seen).await.unwrap_err().code(),
        "changed"
    );
}

#[tokio::test]
async fn every_person_word_bumps_the_sequence_of_its_group_and_a_person_edge_below_changes_the_decision()
 {
    let h = nest_host(8).await;
    let (g, _m, low) = world(&h).await;
    let before = h
        .group_may_manage("Circle", g, &person(2))
        .await
        .unwrap()
        .walked;
    let own = seq(&h, g).await;
    join(&h, "Circle", low, 1, 4).await;
    let after = h
        .group_may_manage("Circle", g, &person(2))
        .await
        .unwrap()
        .walked;
    assert_ne!(before, after);
    let owner = me(1);
    h.group_member_remove("Circle", g, &person(3), &owner.write().unwrap(), T0 + 7)
        .await
        .unwrap();
    assert_ne!(seq(&h, g).await, own);
}

#[tokio::test]
async fn a_manager_adds_and_removes_and_a_walk_over_the_bound_is_no_manager() {
    let h = nest_host(8).await;
    let (g, _m, _low) = world(&h).await;
    let manager = me(2);
    h.group_member_remove("Circle", g, &person(3), &manager.write().unwrap(), T0 + 8)
        .await
        .unwrap();
    // The bound: the managers group, one nested group and one more are three groups; allow two.
    let limits = crate::Limits {
        max_nest_nodes: 2,
        ..crate::Limits::default()
    };
    let h = nest_host(8).await.with_limits(limits);
    let (g, m, low) = (
        circle(&h, 1).await,
        circle(&h, 1).await,
        circle(&h, 1).await,
    );
    let deep = circle(&h, 1).await;
    join(&h, "Circle", deep, 1, 2).await;
    nest(&h, 1, m, low).await.unwrap();
    nest(&h, 1, low, deep).await.unwrap();
    set(&h, 1, ("Circle", g), ("Circle", m), false)
        .await
        .unwrap();
    join(&h, "Circle", g, 1, 3).await;
    let r = h
        .group_member_remove("Circle", g, &person(3), &manager.write().unwrap(), T0 + 9)
        .await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
}
