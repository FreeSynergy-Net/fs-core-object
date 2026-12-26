//! Members, the second storage form: nodes with one parent and a name, the name format of the root, a unique name per folder by the
//! compare key, rename and move with the cycle guard, and the listing by folder with a cursor.

#![allow(clippy::many_single_char_names)]

mod members_fixture;
mod support;

use fs_core_format_path::PathFormat::Portable;
use fs_core_object_host::{KindData, MemberSpec, ObjectHost, Refusal};
use fs_objects::Store;
use members_fixture::{T0, file_kind, folder, folder_kind, host, make, names, root, shared_host};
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
            h.member_create("Folder", Some(r), "x", Some(Portable), &[], &g, T0)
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
    let p = root(&h, 1, "p", Portable).await;
    for (name, why) in [
        ("a:b", "name-reserved"),
        ("a/b", "name-separator"),
        ("..", "name-dots"),
        ("a\u{202E}b", "name-bidirectional"),
        ("a\u{200B}b", "name-invisible"),
        ("Con.txt", "name-device"),
        ("dot.", "name-edge"),
    ] {
        assert_eq!(code(make(&h, 1, "Folder", p, name).await), why, "{name:?}");
    }
    assert!(make(&h, 1, "Folder", p, "console").await.is_ok());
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
        "name-reserved"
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
            h.member_create("Plain", None, "x", Some(Portable), &[], &g, T0)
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

#[tokio::test]
async fn a_name_held_by_a_member_in_the_trash_says_so_and_a_purge_free_name_does_not() {
    let h = host().await;
    let r = root(&h, 1, "r", Portable).await;
    let a = folder(&h, 1, r, "a").await;
    let v = me(1);
    let g = v.write().unwrap();
    assert_eq!(code(make(&h, 1, "File", r, "A").await), "name-taken");
    h.delete("Folder", a, 1, &g, T0).await.unwrap();
    assert_eq!(code(make(&h, 1, "File", r, "A").await), "name-in-trash");
    let f = make(&h, 1, "File", r, "b").await.unwrap();
    assert_eq!(
        code(h.member_rename("File", f.id, f.revision, "a", &g, T0).await),
        "name-in-trash"
    );
    h.restore("Folder", a, &g, T0).await.unwrap();
    assert_eq!(code(make(&h, 1, "File", r, "A").await), "name-taken");
}

#[tokio::test]
async fn a_name_is_stored_in_nfc_so_two_canonical_spellings_are_one_name() {
    let h = host().await;
    let r = root(&h, 1, "r", Portable).await;
    // "e" plus a combining acute, then the precomposed letter: the same name.
    folder(&h, 1, r, "caf\u{65}\u{301}").await;
    assert_eq!(
        code(make(&h, 1, "Folder", r, "caf\u{e9}").await),
        "name-taken"
    );
    assert_eq!(
        names(&h, 1, "Folder", Some(r)).await,
        ["caf\u{e9}"],
        "shown in NFC"
    );
    assert_eq!(
        code(make(&h, 1, "Folder", r, "CAF\u{c9}").await),
        "name-taken",
        "and the fold applies after NFC"
    );
}

#[tokio::test]
async fn the_folder_listing_follows_the_one_sight_rule_of_a_shared_kind() {
    let own = host().await;
    root(&own, 1, "mine", Portable).await;
    let theirs = own.members("Folder", None, &me(2), None, 10).await.unwrap();
    assert_eq!(theirs.members.len(), 0);
    let shared = shared_host().await;
    let r = root(&shared, 1, "ours", Portable).await;
    let seen = shared
        .members("Folder", None, &me(2), None, 10)
        .await
        .unwrap();
    assert_eq!(seen.members.len(), 1);
    assert_eq!(seen.members[0].id, r);
    // The parent check of a listing is a read too: a shared folder is listed below by anybody, never written by anybody.
    folder(&shared, 1, r, "sub").await;
    let below = shared
        .members("Folder", Some(r), &me(2), None, 10)
        .await
        .unwrap();
    assert_eq!(below.members.len(), 1);
}
