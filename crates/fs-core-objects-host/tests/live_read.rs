//! The live field of a kind: a registered native source fills it at `get`, AFTER the sight check; a refusal state is the read's error and never a
//! stale value; a live field is neither listed nor writable; a second source or a name that is a column is refused. (`live_fixture`)

mod live_fixture;
mod support;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use fs_core_objects::{LiveRefusal, LiveSource};
use live_fixture::{Scripted, T0, given, host};
use support::{As, me};

#[tokio::test]
async fn h1_get_shows_the_live_field_after_the_stored_fields() {
    let (h, key) = host().await;
    let source = Scripted::new(Ok("2026-12-27T01:00:00Z".into()));
    h.register_live_as("Clock", "now", &key, source.clone())
        .unwrap();
    let made = h
        .create_as("Clock", &given(&[("title", "this host")]), 1, T0)
        .await
        .unwrap();
    let v = me(1);
    let row = h.get("Clock", made.id, &v).await.unwrap();
    assert_eq!(
        row.values.last(),
        Some(&("now".to_owned(), "2026-12-27T01:00:00Z".to_owned()))
    );
    assert!(row.values.iter().any(|(k, _)| k == "title"));
    assert_eq!(source.asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn h2_each_refusal_state_is_the_reads_error_and_never_a_stale_value() {
    let (h, key) = host().await;
    let source = Scripted::new(Ok("2026-12-27T01:00:00Z".into()));
    h.register_live_as("Clock", "now", &key, source.clone())
        .unwrap();
    let made = h
        .create_as("Clock", &given(&[("title", "this host")]), 1, T0)
        .await
        .unwrap();
    let v = me(1);
    assert!(h.get("Clock", made.id, &v).await.is_ok());
    for (state, word) in [
        (LiveRefusal::Behind, "live-behind"),
        (LiveRefusal::Silent, "live-silent"),
        (LiveRefusal::Gone, "live-gone"),
    ] {
        *source.answer.lock().unwrap() = Err(state);
        assert_eq!(h.get("Clock", made.id, &v).await.unwrap_err().code(), word);
    }
}

#[tokio::test]
async fn h3_an_unseen_record_never_reaches_the_source() {
    let (h, key) = host().await;
    let source = Scripted::new(Ok("x".into()));
    source.panic_when_asked.store(true, Ordering::SeqCst);
    h.register_live_as("Clock", "now", &key, source.clone())
        .unwrap();
    let made = h
        .create_as("Clock", &given(&[("title", "mine")]), 1, T0)
        .await
        .unwrap();
    let other = me(2);
    let err = h.get("Clock", made.id, &other).await.unwrap_err();
    assert_eq!(err.code(), "record-unseen");
    assert_eq!(source.asked.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn h4_a_live_field_is_not_listed_and_not_writable() {
    let (h, key) = host().await;
    h.register_live_as("Clock", "now", &key, Scripted::new(Ok("t".into())))
        .unwrap();
    h.create_as("Clock", &given(&[("title", "a")]), 1, T0)
        .await
        .unwrap();
    let page = h.list_as("Clock", 1, None, 10).await.unwrap();
    assert!(page.records[0].values.iter().all(|(k, _)| k != "now"));
    let refused = h
        .create_as("Clock", &given(&[("title", "b"), ("now", "x")]), 1, T0)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "field-unknown");
}

#[tokio::test]
async fn h5_a_second_source_a_column_name_and_an_unknown_kind_are_refused() {
    let (h, key) = host().await;
    let s = || -> Arc<dyn LiveSource> { Scripted::new(Ok("t".into())) };
    h.register_live_as("Clock", "now", &key, s()).unwrap();
    assert_eq!(
        h.register_live_as("Clock", "now", &key, s())
            .unwrap_err()
            .code(),
        "live-field-invalid"
    );
    assert_eq!(
        h.register_live_as("Clock", "title", &key, s())
            .unwrap_err()
            .code(),
        "live-field-invalid"
    );
    assert_eq!(
        h.register_live_as("Nope", "now", &key, s())
            .unwrap_err()
            .code(),
        "kind-unknown"
    );
}
