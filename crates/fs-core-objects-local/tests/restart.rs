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

#[tokio::test]
async fn the_sample_people_fill_an_empty_store_once_and_their_lists_read_back() {
    let store = file("samples");
    let text = std::fs::read_to_string(dir().join("samples.toml")).unwrap();
    let local = Local::open(dir(), &store, 1).await.unwrap();
    assert_eq!(local.seed_samples(&text).await.unwrap(), 5);
    assert_eq!(local.seed_samples(&text).await.unwrap(), 0);
    let rows = local.list("ContactProfile").await.unwrap();
    assert_eq!(rows.len(), 5);
    let amara = rows
        .iter()
        .find(|r| r.values.iter().any(|(k, v)| k == "name" && v == "Amara Zolenko"))
        .unwrap();
    let emails = &amara.lists.iter().find(|(n, _)| n == "emails").unwrap().1;
    assert_eq!(emails, &vec!["amara@example.org".to_owned(), "amara.zolenko@example.net".to_owned()]);
    local.set_list("ContactProfile", &amara.id, "emails", &["a@x.org"]).await.unwrap();
    drop(local);
    let again = Local::open(dir(), &store, 1).await.unwrap();
    let back = again.get("ContactProfile", &amara.id).await.unwrap();
    assert_eq!(back.lists.iter().find(|(n, _)| n == "emails").unwrap().1, vec!["a@x.org".to_owned()]);
}

#[tokio::test]
async fn the_modules_own_update_writes_the_kind_of_the_actor_and_the_generic_update_does_not() {
    let store = file("module-update");
    let local = Local::open(dir(), &store, 1).await.unwrap();
    let me = local.create_me(&[("name", "Ann")]).await.unwrap();
    // the generic update may not write a column only the module's words write
    assert_eq!(
        local
            .update("ContactProfile", &me.id, me.revision, &[("actor-kind", "ai")])
            .await
            .unwrap_err(),
        "field-read-only"
    );
    // the module's own hand (actor.kind.change) may
    let changed = local
        .module_update("ContactProfile", &me.id, me.revision, &[("actor-kind", "ai"), ("actor-kind-reason", "a script")])
        .await
        .unwrap();
    assert!(changed.values.iter().any(|(k, v)| k == "actor-kind" && v == "ai"));
    // and still not a column that is not written by a word (describes was set by me.create: it is word-written too: re-pointing is the module's)
    let stale = local
        .module_update("ContactProfile", &me.id, me.revision, &[("actor-kind", "human")])
        .await
        .unwrap_err();
    assert_eq!(stale, "changed");
}
