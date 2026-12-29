//! `forget_owner`: the tombstones of the caller's purged records lose the owner id; another person's keep theirs; only a person's own hand.
//!
//! Pattern: Test over the real tombstone table.

use fs_core_contract::Acting;
use fs_format_fsp::{FieldData, FieldType, Sees};
use fs_objects::Store;

use crate::purge_tests::kind;
use crate::support::{call, me, run_call};
use crate::{KindData, ObjectHost};

const T0: i64 = 1_794_823_200_000;

async fn owners(h: &ObjectHost) -> Vec<String> {
    let c = h.store.read().await;
    c.query(
        "SELECT owner FROM fs_tombstone_object ORDER BY owner",
        vec![],
    )
    .await
    .unwrap()
    .iter()
    .map(|r| fs_objects::codec::get_text(r, 0).unwrap())
    .collect()
}

async fn purged(h: &ObjectHost, who: u8, title: &str, now: i64) {
    let v = me(who);
    let g = v.write().unwrap();
    let made = h
        .create("Note", &[("title".to_owned(), title.to_owned())], &g, now)
        .await
        .unwrap();
    let trashed = h
        .delete("Note", made.id, made.revision, &g, now + 1)
        .await
        .unwrap();
    h.purge("Note", made.id, trashed.revision, &g, now + 2)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_scrub_removes_the_owner_of_the_callers_tombstones_only() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    h.register_module(
        "notes",
        &[kind(
            "Note",
            vec![FieldData::required("title", FieldType::Text)],
            Sees::Owner,
        )],
        &[],
        &[],
        0,
    )
    .await
    .unwrap();
    purged(&h, 1, "a", T0).await;
    purged(&h, 1, "b", T0 + 10).await;
    purged(&h, 2, "c", T0 + 20).await;
    let before = owners(&h).await;
    assert_eq!(before.iter().filter(|o| o.is_empty()).count(), 0);
    let mine = me(1);
    let done = h
        .forget_owner(&mine.write().unwrap(), T0 + 30)
        .await
        .unwrap();
    assert_eq!((done.scrubbed, done.pending), (2, 0));
    let after = owners(&h).await;
    assert_eq!(
        after.iter().filter(|o| o.is_empty()).count(),
        2,
        "{after:?}"
    );
    assert_eq!(
        after.iter().filter(|o| !o.is_empty()).count(),
        1,
        "person 2 keeps theirs"
    );
    // A second call finds nothing of the caller's left to scrub.
    let again = h
        .forget_owner(&mine.write().unwrap(), T0 + 31)
        .await
        .unwrap();
    assert_eq!((again.scrubbed, again.pending), (0, 0));
}

#[tokio::test]
async fn only_a_persons_own_hand_scrubs() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    for (who, code) in [
        (call(3, Acting::Ai, None, true), "actor-not-a-person"),
        (call(3, Acting::Machine, None, true), "actor-not-a-person"),
        (call(3, Acting::Ai, Some(1), true), "delegated-not-served"),
        (run_call(3, Acting::Person, 1), "actor-not-a-person"),
    ] {
        let r = h.forget_owner(&who.write().unwrap(), T0).await;
        assert_eq!(r.unwrap_err().code(), code);
    }
}
