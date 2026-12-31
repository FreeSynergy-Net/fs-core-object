//! A person is saved, changed and deleted through the file store, and a second start on the same file reads it back.
//! The sheet in `tests/data/people` is a COPY of the draft of C4 (branch c4/people-0100); the real one is the module's own.

use std::path::Path;

use fs_core_objects_local::Local;

fn dir() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/people"))
}

fn file(name: &str) -> String {
    let f = format!("{}/{name}.db", env!("CARGO_TARGET_TMPDIR"));
    let _ = std::fs::remove_file(&f);
    f
}

#[tokio::test]
async fn a_second_start_reads_back_what_the_first_saved() {
    let store = file("restart");
    let (me_id, contact_id);
    {
        let local = Local::open(dir(), &store, 1).await.unwrap();
        let me = local.create_me(&[("name", "Ann")]).await.unwrap();
        me_id = me.id.clone();
        let contact = local.create_contact(&[("name", "Bob")]).await.unwrap();
        contact_id = contact.id.clone();
        let changed = local
            .update("ContactProfile", &contact.id, contact.revision, &[("name", "Bobby")])
            .await
            .unwrap();
        assert!(changed.values.iter().any(|(k, v)| k == "name" && v == "Bobby"));
        assert_eq!(local.list("ContactProfile").await.unwrap().len(), 2);
    }
    let again = Local::open(dir(), &store, 1).await.unwrap();
    let rows = again.list("ContactProfile").await.unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r.id == me_id));
    let bob = again.get("ContactProfile", &contact_id).await.unwrap();
    assert!(bob.values.iter().any(|(k, v)| k == "name" && v == "Bobby"));
    assert_eq!(again.list("Person").await.unwrap().len(), 1);
    again.delete("ContactProfile", &bob.id, bob.revision).await.unwrap();
    assert_eq!(again.list("ContactProfile").await.unwrap().len(), 1);
    drop(again);
    let third = Local::open(dir(), &store, 1).await.unwrap();
    assert_eq!(third.list("ContactProfile").await.unwrap().len(), 1);
}

#[tokio::test]
async fn the_anchor_is_made_once_and_a_stale_revision_is_refused() {
    let store = file("rules");
    let local = Local::open(dir(), &store, 1).await.unwrap();
    local.create_me(&[("name", "Ann")]).await.unwrap();
    assert_eq!(local.create_me(&[("name", "Ann again")]).await.unwrap_err(), "one-per-owner-taken");
    let c = local.create_contact(&[("name", "Cy")]).await.unwrap();
    local
        .update("ContactProfile", &c.id, c.revision, &[("name", "Cyrus")])
        .await
        .unwrap();
    let stale = local
        .update("ContactProfile", &c.id, c.revision, &[("name", "Late")])
        .await
        .unwrap_err();
    assert_eq!(stale, "changed");
}
