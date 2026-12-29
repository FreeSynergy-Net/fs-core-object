//! The rig runs a sheet from a folder: the kinds of `tests/notes/commands.toml` are on the host, the owner reads its record and a stranger does not.

use std::path::Path;

use fs_core_objects_kit::{Rig, RigFault, load_sheet, me};

const T0: i64 = 1_794_823_200_000;

fn folder() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/notes")
}

#[tokio::test]
async fn a_sheet_from_a_folder_runs_on_the_host_owner_sees_stranger_does_not() {
    let rig = Rig::open(&folder(), 1_000_000, T0)
        .await
        .expect("the sheet loads and registers");
    let owner = me(1);
    let grant = owner.write().unwrap();
    let made = rig
        .host
        .create(
            "Note",
            &[("title".to_owned(), "first".to_owned())],
            &grant,
            T0 + 1,
        )
        .await
        .expect("the owner creates a note");
    assert!(rig.host.get("Note", made.id, &owner).await.is_ok());
    let seen = rig.host.get("Note", made.id, &me(2)).await.unwrap_err();
    assert_eq!(seen.code(), "record-unseen");
}

#[test]
fn a_folder_without_a_sheet_is_unreadable() {
    let fault = load_sheet(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap_err();
    assert!(matches!(fault, RigFault::Unreadable(_)));
}

#[tokio::test]
async fn the_absent_policy_of_the_sheet_reaches_the_host() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/notes_absent");
    let rig = Rig::open(&dir, 1_000_000, T0)
        .await
        .expect("the sheet loads and registers");
    let owner = me(1);
    let grant = owner.write().unwrap();
    let made = rig
        .host
        .create(
            "Note",
            &[("title".to_owned(), "keep".to_owned())],
            &grant,
            T0 + 1,
        )
        .await
        .unwrap();
    let refused = rig.host.delete("Note", made.id, 1, &grant, T0 + 2).await;
    assert_eq!(refused.unwrap_err().code(), "word-not-offered");
}
