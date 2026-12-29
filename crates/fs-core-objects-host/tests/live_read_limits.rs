//! The live field, the binding and the limits: the key of another module is refused, a slow or overlong source is silent, a hung source is asked once, and a live field
//! name is a checked name. (`live_fixture`)

mod live_fixture;
mod support;

use std::sync::Arc;

use fs_core_objects::{LiveRefusal, LiveSource};
use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{FieldData, FieldType, PartSource};
use live_fixture::{Scripted, T0, clock_kind, given, host};
use support::{As, me};

#[tokio::test]
async fn h6_the_key_of_another_module_and_a_module_kind_by_code_are_refused() {
    let (h, _clock_key) = host().await;
    let mut other = clock_kind();
    other.kind = "Other".into();
    let other_key = h
        .register_module("others", &[other], &[], &[], 0)
        .await
        .unwrap();
    let s = || -> Arc<dyn LiveSource> { Scripted::new(Ok("t".into())) };
    // the key of module `others` cannot wire a source into the kind of module `clocks`
    assert_eq!(
        h.register_live_as("Clock", "now", &other_key, s())
            .unwrap_err()
            .code(),
        "module-key-wrong"
    );
    // a module kind is never wired by the code path (it needs its module's key)
    assert_eq!(
        h.with_live("Clock", "now", s()).err().map(|e| e.code()),
        Some("module-key-wrong")
    );
}

#[tokio::test]
async fn h7_a_slow_source_and_an_overlong_text_are_silent_never_shown() {
    struct Slow;
    impl LiveSource for Slow {
        fn read(&self) -> Result<String, LiveRefusal> {
            std::thread::sleep(std::time::Duration::from_secs(2));
            Ok("late".into())
        }
    }
    let (h, key) = host().await;
    h.register_live_as("Clock", "now", &key, Arc::new(Slow))
        .unwrap();
    let made = h
        .create_as("Clock", &given(&[("title", "t")]), 1, T0)
        .await
        .unwrap();
    let v = me(1);
    let started = std::time::Instant::now();
    let err = h.get("Clock", made.id, &v).await.unwrap_err();
    assert_eq!(err.code(), "live-silent");
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[tokio::test]
async fn h8_an_overlong_text_is_silent_and_a_text_at_the_bound_is_shown() {
    let (h, key) = host().await;
    let source = Scripted::new(Ok("x".repeat(1024)));
    h.register_live_as("Clock", "now", &key, source.clone())
        .unwrap();
    let made = h
        .create_as("Clock", &given(&[("title", "t")]), 1, T0)
        .await
        .unwrap();
    let v = me(1);
    let row = h.get("Clock", made.id, &v).await.unwrap();
    assert_eq!(row.values.last().map(|(_, t)| t.len()), Some(1024));
    *source.answer.lock().unwrap() = Ok("x".repeat(1025));
    assert_eq!(
        h.get("Clock", made.id, &v).await.unwrap_err().code(),
        "live-silent"
    );
}

#[tokio::test]
async fn h9_a_hung_source_is_asked_once_a_second_get_is_silent_at_once() {
    struct Counting(std::sync::atomic::AtomicUsize);
    impl LiveSource for Counting {
        fn read(&self) -> Result<String, LiveRefusal> {
            if self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                std::thread::sleep(std::time::Duration::from_millis(900));
            }
            Ok("late".into())
        }
    }
    let source = Arc::new(Counting(std::sync::atomic::AtomicUsize::new(0)));
    let (h, key) = host().await;
    h.register_live_as("Clock", "now", &key, source.clone())
        .unwrap();
    let made = h
        .create_as("Clock", &given(&[("title", "t")]), 1, T0)
        .await
        .unwrap();
    let v = me(1);
    assert_eq!(
        h.get("Clock", made.id, &v).await.unwrap_err().code(),
        "live-silent"
    );
    let started = std::time::Instant::now();
    assert_eq!(
        h.get("Clock", made.id, &v).await.unwrap_err().code(),
        "live-silent"
    );
    assert!(started.elapsed() < std::time::Duration::from_millis(100));
    assert_eq!(source.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    tokio::time::sleep(std::time::Duration::from_millis(900)).await;
    assert!(h.get("Clock", made.id, &v).await.is_ok());
    assert_eq!(source.0.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[tokio::test]
async fn h10_a_live_field_name_is_a_checked_name_and_never_spelled_like_a_part_value() {
    let mut kind = clock_kind();
    kind.parts = vec![PartSource {
        unique: vec![],
        names: vec![],
        refs: vec![],
        read_only: vec![],
        one_of: None,
        native_only: false,
        name: "line".into(),
        max: 5,
        fields: vec![FieldData::required("text", FieldType::Text)],
    }];
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let key = h
        .register_module("clocks", &[kind], &[], &[], 0)
        .await
        .unwrap();
    let s = || -> Arc<dyn LiveSource> { Scripted::new(Ok("t".into())) };
    let too_long = "a".repeat(65);
    for bad in [
        "Now",
        "a_b",
        "a--b",
        "-a",
        "a-",
        "a b",
        "jetzt\u{e4}",
        too_long.as_str(),
        "line-1-text",
        "line-12-anything",
    ] {
        assert_eq!(
            h.register_live_as("Clock", bad, &key, s())
                .unwrap_err()
                .code(),
            "live-field-invalid",
            "{bad}"
        );
    }
    // near misses are fine: no number, or not the name of a part
    for good in ["line-text", "line-x-text", "lines-1-text", "now-2", "line"] {
        h.register_live_as("Clock", good, &key, s()).unwrap();
    }
}
