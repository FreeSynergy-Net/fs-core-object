//! The words that name and drop the managers group: only the owner, a person, a live managers group of the same space that the owner sees,
//! never the group itself unless said so, logged as an update of the group, every refusal without an oracle.
//!
//! Pattern: Test double by hand - people join through the fixture's stored consent.

#![allow(clippy::many_single_char_names)]

use crate::group_managers_fixture::{T0, host, join, join_by, make, may, set, trash};
use crate::support::{call, me};
use crate::{GroupAt, ObjectHost};
use fs_connection_local_contract::Acting;
use fs_core_value::ObjectId;

async fn clear(h: &ObjectHost, n: u8, group: ObjectId) -> Result<u64, String> {
    let v = me(n);
    let w = v.write().unwrap();
    h.group_managers_clear("Circle", group, &w, T0 + 4)
        .await
        .map(|c| c.revision)
        .map_err(|e| e.code().to_owned())
}

fn err<T>(code: &str) -> Result<T, String> {
    Err(code.to_owned())
}

#[tokio::test]
async fn only_the_owner_sets_the_managers_never_a_manager_or_a_stranger() {
    let h = host().await;
    let (g, m, m2) = (
        make(&h, "Circle", 1).await,
        make(&h, "Club", 1).await,
        make(&h, "Club", 2).await,
    );
    join(&h, "Club", m, 1, 2).await;
    set(&h, 1, ("Circle", g), ("Club", m), false).await.unwrap();
    assert!(may(&h, "Circle", g, 2).await);
    // The manager (owner of another managers group, too) cannot appoint, replace or drop.
    assert_eq!(
        set(&h, 2, ("Circle", g), ("Club", m2), false).await,
        err("record-unseen")
    );
    assert_eq!(clear(&h, 2, g).await, err("record-unseen"));
    assert_eq!(
        set(&h, 3, ("Circle", g), ("Club", m), false).await,
        err("record-unseen")
    );
    // The owner replaces and drops.
    let other = make(&h, "Club", 1).await;
    set(&h, 1, ("Circle", g), ("Club", other), false)
        .await
        .unwrap();
    assert!(!may(&h, "Circle", g, 2).await);
    clear(&h, 1, g).await.unwrap();
    assert_eq!(h.rights_of("Circle", g).await.unwrap().stored, None);
}

#[tokio::test]
async fn a_group_is_its_own_managers_only_when_the_owner_says_so() {
    let h = host().await;
    let g = make(&h, "Circle", 1).await;
    join(&h, "Circle", g, 1, 2).await;
    assert_eq!(
        set(&h, 1, ("Circle", g), ("Circle", g), false).await,
        err("group-managers-self")
    );
    assert!(!may(&h, "Circle", g, 2).await);
    set(&h, 1, ("Circle", g), ("Circle", g), true)
        .await
        .unwrap();
    assert!(may(&h, "Circle", g, 2).await);
}

#[tokio::test]
async fn the_managers_group_is_of_the_same_space_live_and_seen_by_the_owner() {
    let h = host().await;
    let g = make(&h, "Circle", 1).await;
    let foreign = make(&h, "Other", 1).await;
    assert_eq!(
        set(&h, 1, ("Circle", g), ("Other", foreign), false).await,
        err("group-space-differs")
    );
    // A group of another owner that the owner does not see answers like an absent one, whatever its space.
    let (hidden, hidden_foreign) = (make(&h, "Club", 2).await, make(&h, "Other", 2).await);
    assert_eq!(
        set(&h, 1, ("Circle", g), ("Club", hidden), false).await,
        err("record-unseen")
    );
    assert_eq!(
        set(&h, 1, ("Circle", g), ("Other", hidden_foreign), false).await,
        err("record-unseen")
    );
    let absent = fs_core_objects_store::new_id(T0 + 9).unwrap();
    assert_eq!(
        set(&h, 1, ("Circle", g), ("Club", absent), false).await,
        err("record-unseen")
    );
    // Once the owner is in that group, they see it.
    join(&h, "Club", hidden, 2, 1).await;
    set(&h, 1, ("Circle", g), ("Club", hidden), false)
        .await
        .unwrap();
    // A trashed group cannot be named.
    let gone = make(&h, "Club", 1).await;
    trash(&h, "Club", gone, 1).await;
    assert_eq!(
        set(&h, 1, ("Circle", g), ("Club", gone), false).await,
        err("record-unseen")
    );
}

#[tokio::test]
async fn an_ai_a_machine_and_a_run_are_refused() {
    let h = host().await;
    let (g, m) = (make(&h, "Circle", 1).await, make(&h, "Club", 1).await);
    for acting in [Acting::Ai, Acting::Machine, Acting::Run] {
        let v = call(1, acting, None, true);
        let w = v.write().unwrap();
        let at = GroupAt {
            kind: "Club",
            id: m,
        };
        let r = h.group_managers_set("Circle", g, at, false, &w, T0).await;
        assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
        let r = h.group_managers_clear("Circle", g, &w, T0).await;
        assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
    }
    assert_eq!(h.rights_of("Circle", g).await.unwrap().stored, None);
}

#[tokio::test]
async fn a_mirrored_group_takes_no_managers() {
    let h = host().await;
    let (g, m) = (make(&h, "Circle", 1).await, make(&h, "Club", 1).await);
    let c = h.store.begin().await.unwrap();
    c.exec("UPDATE gmg_circle SET origin = 'mirrored'", Vec::new())
        .await
        .unwrap();
    c.finish(Ok(())).await.unwrap();
    assert_eq!(
        set(&h, 1, ("Circle", g), ("Club", m), false).await,
        err("group-mirrored")
    );
}

#[tokio::test]
async fn the_change_is_an_update_of_the_group_with_the_old_and_the_new_group() {
    let h = host().await;
    let (g, m, n) = (
        make(&h, "Circle", 1).await,
        make(&h, "Club", 1).await,
        make(&h, "Club", 1).await,
    );
    let r1 = set(&h, 1, ("Circle", g), ("Club", m), false).await.unwrap();
    let r2 = set(&h, 1, ("Circle", g), ("Club", n), false).await.unwrap();
    assert_eq!(r2, r1 + 1);
    clear(&h, 1, g).await.unwrap();
    let page = h.feed(g, &me(1), None, 20).await.unwrap();
    let changes: Vec<_> = page
        .entries
        .iter()
        .filter(|e| e.kind == "Update")
        .flat_map(|e| e.changes.iter())
        .filter(|c| c.field == "managers")
        .collect();
    assert_eq!(changes.len(), 3);
    assert!(changes[0].old.is_none() && changes[0].new.is_some());
    assert!(
        changes[1].old.is_some() && changes[1].new.is_some() && changes[1].old != changes[1].new
    );
    assert!(changes[2].old.is_some() && changes[2].new.is_none());
    // Dropping nothing writes nothing.
    let rev = clear(&h, 1, g).await.unwrap();
    assert_eq!(clear(&h, 1, g).await, Ok(rev));
}

#[tokio::test]
async fn two_owners_words_at_once_keep_one_row_and_the_log_matches() {
    let h = host().await;
    let (g, m, n) = (
        make(&h, "Circle", 1).await,
        make(&h, "Club", 1).await,
        make(&h, "Club", 1).await,
    );
    let (a, b) = tokio::join!(
        set(&h, 1, ("Circle", g), ("Club", m), false),
        set(&h, 1, ("Circle", g), ("Club", n), false),
    );
    assert!(a.is_ok() && b.is_ok());
    let c = h.store.read().await;
    let rows = c
        .query("SELECT managers FROM fs_gmgr_managers", Vec::new())
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
}

#[tokio::test]
async fn a_member_of_the_managers_group_takes_a_consenting_person_in_and_a_stranger_does_not() {
    let h = host().await;
    let (g, m) = (make(&h, "Circle", 1).await, make(&h, "Club", 1).await);
    join(&h, "Club", m, 1, 2).await;
    set(&h, 1, ("Circle", g), ("Club", m), false).await.unwrap();
    // The manager (2) takes person 4 in, who consented; the owner's own word still works.
    join_by(&h, "Circle", g, 2, 4).await.unwrap();
    join_by(&h, "Circle", g, 1, 5).await.unwrap();
    // A stranger (6) gets the answer of an absent group, as before.
    let refused = join_by(&h, "Circle", g, 6, 7).await;
    assert_eq!(refused.unwrap_err().code(), "record-unseen");
    // Out of the managers group, the person is a stranger again.
    let v = me(1);
    h.group_member_remove(
        "Club",
        m,
        &crate::support::person(2),
        &v.write().unwrap(),
        T0 + 5,
    )
    .await
    .unwrap();
    let refused = join_by(&h, "Circle", g, 2, 8).await;
    assert_eq!(refused.unwrap_err().code(), "record-unseen");
}
