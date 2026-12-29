//! The record-bound read of the content seam, the reference count, the release and the pin of stored bytes (crate-private rows; the fakes are
//! those of `content_tests`).
//!
//! Pattern: Fake store (an in-memory `ContentStore` behind the port).

use std::io::Cursor;

use crate::content_tests::{Shared, T0, file_host, make_file};
use crate::support::me;

#[tokio::test]
async fn b1_the_record_bound_read_streams_the_bytes_of_a_record_the_asker_sees() {
    let (h, _) = file_host().await;
    let (made, _) = make_file(&h, 1, b"my picture bytes").await;
    let sink = Shared::default();
    let size = h
        .content("File", made.id, &me(1), sink.clone())
        .await
        .unwrap();
    assert_eq!(size, 16);
    assert_eq!(*sink.0.lock().unwrap(), b"my picture bytes");
    // another person sees nothing of the record, so nothing of its bytes
    let other = Shared::default();
    let err = h
        .content("File", made.id, &me(2), other.clone())
        .await
        .unwrap_err();
    assert_eq!(err.code(), "record-unseen");
    assert!(other.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn b2_a_tampered_store_hands_nothing_onward_through_the_record_bound_read() {
    let (h, memory) = file_host().await;
    let (made, digest) = make_file(&h, 1, b"the right bytes").await;
    memory
        .0
        .lock()
        .unwrap()
        .insert(*digest.as_bytes(), b"other bytes!!!".to_vec());
    let sink = Shared::default();
    let err = h
        .content("File", made.id, &me(1), sink.clone())
        .await
        .unwrap_err();
    assert_eq!(err.code(), "content-digest-mismatch");
    assert!(sink.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn b3_bytes_stay_while_any_record_refers_to_the_digest_and_go_when_none_does() {
    let (host, memory) = file_host().await;
    let h = &host;
    let (first, digest) = make_file(h, 1, b"shared bytes").await;
    let (_second, same) = make_file(h, 2, b"shared bytes").await;
    assert_eq!(digest, same);
    assert_eq!(h.content_references(&digest).await.unwrap(), 2);
    // two records refer to it: nothing is removed
    assert!(!h.release_content(&digest).await.unwrap());
    assert_eq!(memory.0.lock().unwrap().len(), 1);
    // a record in the TRASH still refers to the bytes
    let v = me(1);
    let g = v.write().unwrap();
    h.delete("File", first.id, first.revision, &g, T0)
        .await
        .unwrap();
    assert_eq!(h.content_references(&digest).await.unwrap(), 2);
}

#[tokio::test]
async fn b4_a_digest_no_record_holds_is_released_and_a_kind_without_content_fields_is_refused() {
    let (h, memory) = file_host().await;
    let v = me(1);
    let g = v.write().unwrap();
    let measured = h
        .store_content(&g, Cursor::new(b"orphan bytes".to_vec()))
        .await
        .unwrap();
    assert_eq!(h.content_references(measured.digest()).await.unwrap(), 0);
    // stored bytes are pinned until a record holds them (b5): the pin has to run out first
    assert!(!h.release_content(measured.digest()).await.unwrap());
    h.expire_pin(measured.digest());
    assert!(h.release_content(measured.digest()).await.unwrap());
    assert!(memory.0.lock().unwrap().is_empty());
    let err = h
        .content(
            "Nope",
            fs_objects::new_id(T0).unwrap(),
            &me(1),
            Shared::default(),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code(), "kind-unknown");
}

#[tokio::test]
async fn b5_stored_bytes_are_pinned_until_a_record_holds_them() {
    let (host, memory) = file_host().await;
    let h = &host;
    let v = me(1);
    let g = v.write().unwrap();
    // another record already holds the same bytes, then is purged; a new store of the same bytes is on its way to its own record
    let (first, digest) = make_file(h, 1, b"in flight").await;
    assert_eq!(h.content_references(&digest).await.unwrap(), 1);
    let measured = h
        .store_content(&g, Cursor::new(b"in flight".to_vec()))
        .await
        .unwrap();
    assert_eq!(measured.digest(), &digest);
    h.delete("File", first.id, first.revision, &g, T0)
        .await
        .unwrap();
    // the trash still refers to it, and the new store pins it: nothing is released
    assert!(!h.release_content(&digest).await.unwrap());
    assert_eq!(memory.0.lock().unwrap().len(), 1);
    // the record that takes the new store binds it and clears the pin; the bytes are then counted by that record
    h.create_with_content(
        "File",
        &[("title".to_owned(), "g".to_owned())],
        &measured,
        &g,
        T0,
    )
    .await
    .unwrap();
    assert!(!h.release_content(&digest).await.unwrap());
    assert_eq!(h.content_references(&digest).await.unwrap(), 2);
}

#[tokio::test]
async fn b6_the_purge_of_the_last_holder_removes_the_bytes_and_the_purge_of_one_of_two_keeps_them()
{
    let (host, memory) = file_host().await;
    let h = &host;
    let (first, digest) = make_file(h, 1, b"two holders").await;
    let (second, _) = make_file(h, 1, b"two holders").await;
    let v = me(1);
    let g = v.write().unwrap();
    for (record, bytes_left) in [(&first, 1_usize), (&second, 0)] {
        let trashed = h
            .delete("File", record.id, record.revision, &g, T0 + 1)
            .await
            .unwrap();
        h.purge("File", record.id, trashed.revision, &g, T0 + 2)
            .await
            .unwrap();
        assert_eq!(memory.0.lock().unwrap().len(), bytes_left);
    }
    assert_eq!(h.content_references(&digest).await.unwrap(), 0);
}

#[tokio::test]
async fn b7_a_purge_while_a_store_of_the_same_bytes_is_on_its_way_to_a_record_keeps_the_bytes() {
    let (host, memory) = file_host().await;
    let h = &host;
    let (first, digest) = make_file(h, 1, b"on its way").await;
    let v = me(1);
    let g = v.write().unwrap();
    let measured = h
        .store_content(&g, Cursor::new(b"on its way".to_vec()))
        .await
        .unwrap();
    assert_eq!(measured.digest(), &digest);
    let trashed = h
        .delete("File", first.id, first.revision, &g, T0 + 1)
        .await
        .unwrap();
    h.purge("File", first.id, trashed.revision, &g, T0 + 2)
        .await
        .unwrap();
    // the pin of the new store keeps the bytes; the record that takes the store binds them
    assert_eq!(memory.0.lock().unwrap().len(), 1);
    h.create_with_content(
        "File",
        &[("title".to_owned(), "g".to_owned())],
        &measured,
        &g,
        T0 + 3,
    )
    .await
    .unwrap();
    let sink = Shared::default();
    h.content(
        "File",
        h.list("File", &v, None, 10).await.unwrap().records[0].id,
        &v,
        sink.clone(),
    )
    .await
    .unwrap();
    assert_eq!(*sink.0.lock().unwrap(), b"on its way");
}

#[tokio::test]
async fn b8_bytes_stay_when_the_store_holds_a_record_of_a_kind_that_is_not_registered_here() {
    let (host, memory) = file_host().await;
    let h = &host;
    let (first, _) = make_file(h, 1, b"maybe held elsewhere").await;
    let (second, _) = make_file(h, 1, b"maybe held elsewhere").await;
    // The second record becomes one of a kind that this run does not know (its module is not loaded): it may still hold the digest.
    {
        let c = h.store.begin().await.unwrap();
        c.exec(
            "UPDATE objects SET type = 'Ghost' WHERE id = ?",
            vec![fs_objects::codec::id_value(second.id)],
        )
        .await
        .unwrap();
        c.finish(Ok(())).await.unwrap();
    }
    let v = me(1);
    let g = v.write().unwrap();
    let trashed = h
        .delete("File", first.id, first.revision, &g, T0 + 1)
        .await
        .unwrap();
    h.purge("File", first.id, trashed.revision, &g, T0 + 2)
        .await
        .unwrap();
    assert_eq!(memory.0.lock().unwrap().len(), 1, "the bytes are kept");
}

#[tokio::test]
async fn b9_a_replace_releases_the_old_bytes_when_no_record_holds_them_any_more() {
    let (host, memory) = file_host().await;
    let h = &host;
    let (made, digest) = make_file(h, 1, b"old bytes").await;
    let v = me(1);
    let g = v.write().unwrap();
    h.replace_content(
        "File",
        made.id,
        made.revision,
        &digest,
        Cursor::new(b"new bytes".to_vec()),
        &g,
        T0 + 1,
    )
    .await
    .unwrap();
    let held: Vec<Vec<u8>> = memory.0.lock().unwrap().values().cloned().collect();
    assert_eq!(held, vec![b"new bytes".to_vec()]);
}
