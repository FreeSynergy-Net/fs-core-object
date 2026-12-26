//! Members, the second storage form: nodes with one parent and a name, the name format of the root, a unique name per folder by the
//! compare key, rename and move with the cycle guard, and the listing by folder with a cursor.

#![allow(clippy::many_single_char_names)]

mod members_fixture;
mod support;

use fs_core_object_host::{KindData, MemberSpec, ObjectHost, Refusal};
use fs_object::NameFormat::{Linux, Portable};
use fs_objects::Store;
use members_fixture::{T0, file_kind, folder, folder_kind, host, make, names, root};
use support::me;

fn code<T: std::fmt::Debug>(r: Result<T, Refusal>) -> &'static str {
    r.unwrap_err().code()
}

#[tokio::test]
async fn a_root_needs_a_format_and_a_member_takes_the_format_of_its_tree() {
    let h = host().await;
    let v = me(1);
    let g = v.write().unwrap();
    assert_eq!(
        code(
            h.member_create("Folder", None, "root", None, &[], &g, T0)
                .await
        ),
        "field-missing"
    );
    let r = root(&h, 1, "root", Portable).await;
    assert_eq!(
        code(
            h.member_create("Folder", Some(r), "x", Some(Linux), &[], &g, T0)
                .await
        ),
        "field-read-only"
    );
    assert_eq!(
        code(h.member_create("Task", None, "x", None, &[], &g, T0).await),
        "kind-unknown"
    );
}

#[tokio::test]
async fn a_name_must_fit_the_format_of_its_tree() {
    let h = host().await;
    let portable = root(&h, 1, "p", Portable).await;
    let linux = root(&h, 1, "l", Linux).await;
    assert_eq!(
        code(make(&h, 1, "Folder", portable, "a:b").await),
        "name-not-portable"
    );
    assert_eq!(
        code(make(&h, 1, "Folder", portable, "a/b").await),
        "name-character"
    );
    assert_eq!(
        code(make(&h, 1, "Folder", portable, "..").await),
        "name-reserved"
    );
    assert!(make(&h, 1, "Folder", linux, "a:b").await.is_ok());
}

#[tokio::test]
async fn a_name_is_unique_in_its_folder_by_the_compare_key_of_the_format() {
    let h = host().await;
    let p = root(&h, 1, "p", Portable).await;
    folder(&h, 1, p, "Readme").await;
    assert_eq!(code(make(&h, 1, "Folder", p, "README").await), "name-taken");
    let other = folder(&h, 1, p, "other").await;
    assert!(
        make(&h, 1, "Folder", other, "README").await.is_ok(),
        "another folder"
    );
    let l = root(&h, 1, "l", Linux).await;
    folder(&h, 1, l, "Readme").await;
    assert!(
        make(&h, 1, "Folder", l, "README").await.is_ok(),
        "linux compares the exact text"
    );
}

#[tokio::test]
async fn a_rename_is_checked_and_a_taken_name_is_refused() {
    let h = host().await;
    let p = root(&h, 1, "p", Portable).await;
    folder(&h, 1, p, "a").await;
    let b = make(&h, 1, "Folder", p, "b").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    assert_eq!(
        code(
            h.member_rename("Folder", b.id, b.revision, "A", &g, T0)
                .await
        ),
        "name-taken"
    );
    assert_eq!(
        code(
            h.member_rename("Folder", b.id, b.revision, "x:y", &g, T0)
                .await
        ),
        "name-not-portable"
    );
    let done = h
        .member_rename("Folder", b.id, b.revision, "c", &g, T0)
        .await
        .unwrap();
    assert_eq!(done.revision, b.revision + 1);
    assert_eq!(
        code(
            h.member_rename("Folder", b.id, b.revision, "d", &g, T0)
                .await
        ),
        "changed"
    );
    assert_eq!(names(&h, 1, "Folder", Some(p)).await, ["a", "c"]);
}

#[tokio::test]
async fn a_move_keeps_one_parent_and_never_puts_a_folder_below_itself() {
    let h = host().await;
    let r = root(&h, 1, "r", Portable).await;
    let a = folder(&h, 1, r, "a").await;
    let b = folder(&h, 1, a, "b").await;
    let c = folder(&h, 1, r, "c").await;
    let v = me(1);
    let g = v.write().unwrap();
    assert_eq!(
        code(h.member_move("Folder", a, 1, b, &g, T0).await),
        "move-cycle"
    );
    assert_eq!(
        code(h.member_move("Folder", a, 1, a, &g, T0).await),
        "move-cycle"
    );
    assert_eq!(
        code(h.member_move("Folder", r, 1, c, &g, T0).await),
        "move-cycle",
        "a root has nowhere to move"
    );
    h.member_move("Folder", b, 1, c, &g, T0).await.unwrap();
    assert_eq!(names(&h, 1, "Folder", Some(a)).await, Vec::<String>::new());
    assert_eq!(names(&h, 1, "Folder", Some(c)).await, ["b"]);
    folder(&h, 1, a, "B").await;
    assert_eq!(
        code(h.member_move("Folder", b, 2, a, &g, T0).await),
        "name-taken"
    );
}

#[tokio::test]
async fn a_move_into_a_tree_of_another_format_is_refused() {
    let h = host().await;
    let p = root(&h, 1, "p", Portable).await;
    let l = root(&h, 1, "l", Linux).await;
    let a = folder(&h, 1, p, "a").await;
    let v = me(1);
    let g = v.write().unwrap();
    assert_eq!(
        code(h.member_move("Folder", a, 1, l, &g, T0).await),
        "format-differs"
    );
}

#[tokio::test]
async fn a_listing_pages_by_the_compare_key_and_shows_only_the_askers_folders() {
    let h = host().await;
    let r = root(&h, 1, "r", Portable).await;
    for n in ["Cc", "aa", "Bb", "dd"] {
        folder(&h, 1, r, n).await;
    }
    let first = h.members("Folder", Some(r), &me(1), None, 3).await.unwrap();
    let got: Vec<_> = first.members.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(got, ["aa", "Bb", "Cc"]);
    let second = h
        .members("Folder", Some(r), &me(1), first.next.as_ref(), 3)
        .await
        .unwrap();
    assert_eq!(second.members.len(), 1);
    assert!(second.next.is_none());
    // Another person sees no root and cannot ask for the folder: the answer is the one for a missing folder.
    assert_eq!(names(&h, 2, "Folder", None).await, Vec::<String>::new());
    assert_eq!(
        code(h.members("Folder", Some(r), &me(2), None, 10).await),
        "record-unseen"
    );
}

#[tokio::test]
async fn everything_below_a_trashed_folder_is_hidden_with_it_and_comes_back() {
    let h = host().await;
    let r = root(&h, 1, "r", Portable).await;
    let a = folder(&h, 1, r, "a").await;
    folder(&h, 1, a, "b").await;
    make(&h, 1, "File", a, "f.txt").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    h.delete("Folder", a, 1, &g, T0).await.unwrap();
    assert_eq!(
        code(h.members("Folder", Some(a), &me(1), None, 10).await),
        "record-unseen"
    );
    assert_eq!(code(make(&h, 1, "Folder", a, "z").await), "record-unseen");
    assert_eq!(names(&h, 1, "Folder", Some(r)).await, Vec::<String>::new());
    h.restore("Folder", a, &g, T0).await.unwrap();
    assert_eq!(names(&h, 1, "Folder", Some(a)).await, ["b"]);
    assert_eq!(names(&h, 1, "File", Some(a)).await, ["f.txt"]);
}

#[tokio::test]
async fn a_file_lives_in_a_folder_only_and_the_generic_words_refuse_the_member_columns() {
    let h = host().await;
    let r = root(&h, 1, "r", Portable).await;
    let f = make(&h, 1, "File", r, "f").await.unwrap();
    assert_eq!(
        code(make(&h, 1, "File", f.id, "g").await),
        "record-unseen",
        "a file is no folder"
    );
    assert_eq!(
        code(make(&h, 2, "File", r, "g").await),
        "record-unseen",
        "not the caller's folder"
    );
    let v = me(1);
    let g = v.write().unwrap();
    let given = [
        ("name".to_owned(), "x".to_owned()),
        ("name-key".to_owned(), "x".to_owned()),
    ];
    assert_eq!(
        code(h.create("Folder", &given, &g, T0).await),
        "field-read-only"
    );
    let key = [("name-key".to_owned(), "x".to_owned())];
    assert_eq!(
        code(h.update("Folder", r, 1, &key, &g, T0).await),
        "field-read-only"
    );
}

#[tokio::test]
async fn a_kind_of_members_names_columns_that_exist_and_a_plain_kind_has_no_member_words() {
    let store = Store::open(":memory:", 0).await.unwrap();
    let bad = folder_kind().members(MemberSpec::new("parent", "missing", "format"));
    assert_eq!(
        code(ObjectHost::new(store, vec![bad]).map(|_| ())),
        "kind-not-members"
    );
    let store = Store::open(":memory:", 0).await.unwrap();
    let plain = KindData::new("Plain", file_kind().table, "name");
    let h = ObjectHost::new(store, vec![plain]).unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    assert_eq!(
        code(
            h.member_create("Plain", None, "x", Some(Linux), &[], &g, T0)
                .await
        ),
        "kind-not-members"
    );
}

#[tokio::test]
async fn a_name_is_unique_across_the_kinds_that_share_a_namespace() {
    let h = host().await;
    let r = root(&h, 1, "r", Portable).await;
    folder(&h, 1, r, "Notes").await;
    assert_eq!(
        code(make(&h, 1, "File", r, "notes").await),
        "name-taken",
        "a file against a folder"
    );
    make(&h, 1, "File", r, "plan").await.unwrap();
    assert_eq!(
        code(make(&h, 1, "Folder", r, "PLAN").await),
        "name-taken",
        "a folder against a file"
    );
    // A rename and a move are judged in the same namespace.
    let other = folder(&h, 1, r, "other").await;
    let f = make(&h, 1, "File", other, "x").await.unwrap();
    folder(&h, 1, other, "y").await;
    let v = me(1);
    let g = v.write().unwrap();
    assert_eq!(
        code(h.member_rename("File", f.id, f.revision, "Y", &g, T0).await),
        "name-taken"
    );
    let moved = make(&h, 1, "File", r, "x").await.unwrap();
    assert_eq!(
        code(h.member_move("File", f.id, 1, r, &g, T0).await),
        "name-taken"
    );
    assert_eq!(moved.revision, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_crossing_moves_make_no_cycle_one_wins_and_one_is_refused() {
    let h = std::sync::Arc::new(host().await);
    for round in 0..40 {
        let r = root(&h, 1, &format!("r{round}"), Portable).await;
        let a = folder(&h, 1, r, "a").await;
        let b = folder(&h, 1, r, "b").await;
        // Both start at once on separate threads: each reads the tree before the other has written.
        let gate = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let mv = |from: fs_core_value::ObjectId, to: fs_core_value::ObjectId| {
            let (h, gate) = (h.clone(), gate.clone());
            tokio::spawn(async move {
                let v = me(1);
                let g = v.write().unwrap();
                gate.wait().await;
                h.member_move("Folder", from, 1, to, &g, T0).await
            })
        };
        let (x, y) = (mv(a, b), mv(b, a));
        let (x, y) = (x.await.unwrap(), y.await.unwrap());
        let refused = match (x, y) {
            (Ok(_), Err(e)) | (Err(e), Ok(_)) => e,
            other => panic!("one wins and one is refused: {other:?}"),
        };
        assert_eq!(refused.code(), "move-cycle");
        assert_eq!(names(&h, 1, "Folder", Some(r)).await.len(), 1);
    }
}

#[tokio::test]
async fn every_move_of_a_folder_takes_the_next_sequence_of_its_tree_and_a_file_does_not() {
    let h = host().await;
    let r = root(&h, 1, "r", Portable).await;
    let (a, b) = (folder(&h, 1, r, "a").await, folder(&h, 1, r, "b").await);
    let f = make(&h, 1, "File", r, "f").await.unwrap().id;
    let v = me(1);
    let g = v.write().unwrap();
    assert_eq!(h.tree_sequence("Folder", r, &v).await.unwrap(), 0);
    h.member_move("Folder", a, 1, b, &g, T0).await.unwrap();
    assert_eq!(h.tree_sequence("Folder", r, &v).await.unwrap(), 1);
    h.member_move("File", f, 1, b, &g, T0).await.unwrap();
    assert_eq!(
        h.tree_sequence("Folder", r, &v).await.unwrap(),
        1,
        "a file cannot make a cycle"
    );
    h.member_move("Folder", a, 2, r, &g, T0).await.unwrap();
    assert_eq!(h.tree_sequence("Folder", r, &v).await.unwrap(), 2);
    assert_eq!(
        code(h.tree_sequence("Folder", a, &v).await),
        "record-unseen",
        "only a root has one"
    );
    assert_eq!(
        code(h.tree_sequence("Folder", r, &me(2)).await),
        "record-unseen"
    );
}
