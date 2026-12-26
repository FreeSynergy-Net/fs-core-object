//! Moves in a tree of members: one parent, the cycle guard, the format of the target tree, the sequence of a tree, and two crossing moves.

#![allow(clippy::many_single_char_names)]

mod members_fixture;
mod support;

use fs_object::NameFormat::{Linux, Portable};
use members_fixture::{T0, folder, host, make, names, root};
use support::me;

fn code<T: std::fmt::Debug>(r: Result<T, fs_core_object_host::Refusal>) -> &'static str {
    r.unwrap_err().code()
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
        "root-cannot-move"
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
