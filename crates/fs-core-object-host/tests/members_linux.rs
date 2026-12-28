//! The Linux format of a tree: case counts (two names), the stored name is kept AS WRITTEN (only the compare key is made by the format), two
//! canonically equal spellings are one name for the key, and a move between a Linux and a portable tree is refused.

#![allow(clippy::many_single_char_names)]

mod members_fixture;
mod support;

use fs_core_format_path::PathFormat::{Linux, Portable};
use fs_core_object_host::Refusal;
use members_fixture::{T0, folder, host, make, names, root};
use support::me;

fn code<T: std::fmt::Debug>(r: Result<T, Refusal>) -> &'static str {
    r.unwrap_err().code()
}

#[tokio::test]
async fn x1_a_linux_tree_holds_two_names_that_differ_only_in_case_and_a_portable_tree_refuses_the_second()
 {
    let h = host().await;
    let l = root(&h, 1, "l", Linux).await;
    folder(&h, 1, l, "Report").await;
    assert!(make(&h, 1, "Folder", l, "report").await.is_ok());
    let p = root(&h, 1, "p", Portable).await;
    folder(&h, 1, p, "Report").await;
    assert_eq!(code(make(&h, 1, "Folder", p, "report").await), "name-taken");
}

#[tokio::test]
async fn x2_a_linux_tree_keeps_the_name_as_written_and_one_canonical_form_is_one_name() {
    let h = host().await;
    let l = root(&h, 1, "l", Linux).await;
    let decomposed = "Cafe\u{301}";
    let composed = "Caf\u{e9}";
    folder(&h, 1, l, decomposed).await;
    // the stored name is the written one (a portable tree would have stored the composed form)
    assert_eq!(
        names(&h, 1, "Folder", Some(l)).await,
        vec![decomposed.to_owned()]
    );
    // the key is the canonical form, so the other spelling of the same name is the same name
    assert_eq!(code(make(&h, 1, "Folder", l, composed).await), "name-taken");
    let p = root(&h, 1, "p", Portable).await;
    folder(&h, 1, p, decomposed).await;
    assert_eq!(
        names(&h, 1, "Folder", Some(p)).await,
        vec![composed.to_owned()]
    );
}

#[tokio::test]
async fn x3_a_linux_tree_accepts_what_a_portable_tree_refuses_for_windows() {
    let h = host().await;
    let l = root(&h, 1, "l", Linux).await;
    for name in ["a:b", "nul", "what?"] {
        assert!(make(&h, 1, "Folder", l, name).await.is_ok(), "{name}");
    }
    assert_eq!(
        code(make(&h, 1, "Folder", l, "a/b").await),
        "name-separator"
    );
}

#[tokio::test]
async fn x4_a_move_between_a_linux_and_a_portable_tree_is_refused() {
    let h = host().await;
    let l = root(&h, 1, "l", Linux).await;
    let p = root(&h, 1, "p", Portable).await;
    let a = make(&h, 1, "Folder", l, "a").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    assert_eq!(
        code(h.member_move("Folder", a.id, a.revision, p, &g, T0).await),
        "format-differs"
    );
}

#[tokio::test]
async fn x5_a_batch_import_reports_every_name_and_never_merges_two_spellings() {
    use fs_core_object_host::ImportOutcome;
    let h = host().await;
    let l = root(&h, 1, "l", Linux).await;
    let v = me(1);
    let g = v.write().unwrap();
    let composed = "Caf\u{e9}".to_owned();
    let decomposed = "Cafe\u{301}".to_owned();
    folder(&h, 1, l, "Report").await;
    let names = vec![
        "Report".to_owned(),
        "report".to_owned(),
        composed.clone(),
        decomposed.clone(),
        "dot.".to_owned(),
    ];
    let answers = h
        .member_import("Folder", l, &names, &[], &g, T0)
        .await
        .unwrap();
    let outcome = |name: &str| {
        answers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, o)| o.clone())
            .unwrap()
    };
    assert!(matches!(outcome("Report"), ImportOutcome::Unchanged(_)));
    assert!(matches!(outcome("report"), ImportOutcome::Created(_)));
    assert!(matches!(outcome(&composed), ImportOutcome::Created(_)));
    // the decomposed spelling has the key of the composed one, which is held now: a reported collision, nothing made
    assert!(matches!(outcome(&decomposed), ImportOutcome::Collision(_)));
    assert!(matches!(
        outcome("dot."),
        ImportOutcome::Refused("name-edge")
    ));
    let mut held = names(&h, 1, "Folder", Some(l)).await;
    held.sort();
    let mut want = vec![composed, "Report".to_owned(), "report".to_owned()];
    want.sort();
    assert_eq!(held, want);
}
