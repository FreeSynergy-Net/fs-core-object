//! The content seam of the host: bytes behind a port keyed by digest; the host MEASURES size, digest and media type while it streams, stops at
//! the ceiling, and re-verifies on every read. The store and the finder are fakes (`content_fixture`).

mod content_fixture;
mod support;

use std::io::Cursor;

use content_fixture::{host, png_bytes, sha};
use fs_core_objects_host::{CEILING_FLOOR, KindData, ObjectHost, UNPROVEN_MEDIA_TYPE};
use fs_core_objects_store::Store;
use support::me;

#[tokio::test]
async fn c1_the_host_measures_size_digest_and_media_type_and_the_store_holds_the_bytes() {
    let (h, memory) = host(CEILING_FLOOR).await;
    let v = me(1);
    let grant = v.write().unwrap();
    let bytes = png_bytes();
    let measured = h
        .store_content(&grant, Cursor::new(bytes.clone()))
        .await
        .unwrap();
    assert_eq!(measured.digest(), &sha(&bytes));
    assert_eq!(measured.size(), bytes.len() as u64);
    assert_eq!(measured.media_type(), "image/png");
    // the store holds exactly the bytes, under the measured digest (the read word is crate-private: its rows are in src/content_tests.rs)
    assert_eq!(
        memory
            .held
            .lock()
            .unwrap()
            .get(measured.digest().as_bytes()),
        Some(&bytes)
    );
}

#[tokio::test]
async fn c2_a_type_the_finder_cannot_prove_is_octet_stream_and_equal_bytes_are_one_content() {
    let (h, memory) = host(CEILING_FLOOR).await;
    let v = me(1);
    let grant = v.write().unwrap();
    let a = h
        .store_content(&grant, Cursor::new(b"plain words".to_vec()))
        .await
        .unwrap();
    let b = h
        .store_content(&grant, Cursor::new(b"plain words".to_vec()))
        .await
        .unwrap();
    assert_eq!(a.media_type(), UNPROVEN_MEDIA_TYPE);
    assert_eq!(a.digest(), b.digest());
    assert_eq!(memory.held.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn c3_bytes_past_the_ceiling_are_refused_and_nothing_stays() {
    let (h, memory) = host(CEILING_FLOOR).await;
    let v = me(1);
    let grant = v.write().unwrap();
    let at = vec![1_u8; usize::try_from(CEILING_FLOOR).unwrap()];
    assert!(h.store_content(&grant, Cursor::new(at)).await.is_ok());
    let over = vec![2_u8; usize::try_from(CEILING_FLOOR).unwrap() + 1];
    let err = h
        .store_content(&grant, Cursor::new(over))
        .await
        .unwrap_err();
    assert_eq!(err.code(), "content-too-large");
    assert_eq!(memory.held.lock().unwrap().len(), 1);
    assert_eq!(*memory.aborted.lock().unwrap(), 1);
}

#[tokio::test]
async fn c4_a_ceiling_below_the_floor_is_put_at_the_floor() {
    let (h, _) = host(0).await;
    let v = me(1);
    let grant = v.write().unwrap();
    assert!(
        h.store_content(&grant, Cursor::new(vec![3_u8; 4096]))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn c5_a_host_without_the_seam_says_so() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let v = me(1);
    let grant = v.write().unwrap();
    assert_eq!(
        h.store_content(&grant, Cursor::new(vec![1_u8]))
            .await
            .unwrap_err()
            .code(),
        "content-unavailable"
    );
}
