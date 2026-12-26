//! The FORCED orders of a crossing move: the steps of a move run by hand with the other move committed in between, so nothing depends on
//! timing. (The thread race in `tests/members_moves.rs` is a smoke test only.)
//!
//! Pattern: Test double by hand - the steps of one word are called one by one so the other word can commit between them.

#![allow(clippy::many_single_char_names)]

#[path = "../tests/support/mod.rs"]
mod support;

use fs_core_value::ObjectId;
use fs_object::NameFormat::Portable;
use fs_objects::spec::Logical::{Ref, Text};
use fs_objects::{Col, Domain, Step, Store, Table};
use support::me;

use crate::{KindData, MemberSpec, ObjectHost};

const T0: i64 = 1_794_823_200_000;
const FOLDER: Table = Table {
    name: "races_folder",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("name", Text),
        Col::opt("parent", Ref),
        Col::req("name_key", Text),
        Col::opt("format", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const DOMAIN: Domain = Domain::new("races", "races", &[FOLDER], &[Step::Create(&[FOLDER])]);

/// A host with a root `r` and two sibling folders `a` and `b` under it, all person 1's.
async fn tree() -> (ObjectHost, ObjectId, ObjectId) {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let kind = KindData::new("Folder", &FOLDER, "name")
        .reference("parent", "Folder")
        .members(MemberSpec::new("parent", "name_key", "format"));
    let h = ObjectHost::new(store, vec![kind]).unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let r = h
        .member_create("Folder", None, "r", Some(Portable), &[], &g, T0)
        .await
        .unwrap()
        .id;
    let mut ids = Vec::new();
    for name in ["a", "b"] {
        let made = h
            .member_create("Folder", Some(r), name, None, &[], &g, T0)
            .await
            .unwrap();
        ids.push(made.id);
    }
    (h, ids[0], ids[1])
}

#[tokio::test]
async fn a_move_planned_before_a_crossing_move_commits_is_refused_at_the_write() {
    let (h, a, b) = tree().await;
    let actor = crate::caller::person(&me(1)).unwrap();
    // A plans "a below b" and reads the sequence; then "b below a" commits whole; then A writes.
    let plan = h.move_plan("Folder", a, b, &actor).await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    h.member_move("Folder", b, 1, a, &g, T0).await.unwrap();
    let late = h.move_write("Folder", a, 1, b, &actor, T0, plan).await;
    assert_eq!(late.unwrap_err().code(), "tree-moved");
}

#[tokio::test]
async fn a_crossing_move_that_commits_between_the_sequence_read_and_the_deciding_walk_is_seen_by_the_walk()
 {
    let (h, a, b) = tree().await;
    let actor = crate::caller::person(&me(1)).unwrap();
    // A has read the sequence (and the roots); "b below a" commits; A decides: its walk sees the committed move and finds the cycle.
    let seen = h.move_read("Folder", a, b, &actor).await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    h.member_move("Folder", b, 1, a, &g, T0).await.unwrap();
    let decided = h.move_decide("Folder", a, b, &actor, seen).await;
    assert_eq!(decided.unwrap_err().code(), "move-cycle");
}
