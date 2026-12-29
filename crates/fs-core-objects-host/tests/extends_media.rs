//! `extends` and the media family: a kind that extends a media parent holds the measured facts of its bytes.

mod extends_fixture;
mod support;

use extends_fixture::{given, kind};
use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_kit::{HeadFinder, Memory, MemoryStore};
use fs_core_objects_store::Store;
use std::io::Cursor;
use std::sync::Arc;
use support::me;

const T0: i64 = 1_794_823_200_000;

#[tokio::test]
async fn a_picture_that_extends_image_object_takes_its_bytes_and_the_host_measures_them() {
    let memory = Arc::new(Memory::default());
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
    .with_content(
        Arc::new(MemoryStore(Arc::clone(&memory))),
        Arc::new(HeadFinder),
        1_000_000,
    );
    let mut picture = kind("Picture", &["ImageObject"], &[]);
    picture.title = "name".into();
    h.register_module("pictures", &[picture], &[], &[], T0)
        .await
        .unwrap();
    let owner = me(1);
    let grant = owner.write().unwrap();
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&[7_u8; 100]);
    let measured = h
        .store_content(&grant, Cursor::new(bytes))
        .await
        .expect("the bytes are stored and measured");
    let made = h
        .create_with_content(
            "Picture",
            &given(&[("name", "a")]),
            &measured,
            &grant,
            T0 + 1,
        )
        .await
        .expect("a picture is made with its bytes");
    let row = h.get("Picture", made.id, &owner).await.unwrap();
    let shown: Vec<String> = row.values.iter().map(|(n, v)| format!("{n}={v}")).collect();
    assert!(
        shown.contains(&"media-type=image/png".to_owned()),
        "{shown:?}"
    );
    assert!(shown.contains(&"size=108".to_owned()), "{shown:?}");
}

#[tokio::test]
async fn a_media_kind_added_later_takes_bytes_and_the_caller_cannot_give_the_digest() {
    let memory = Arc::new(Memory::default());
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
    .with_content(
        Arc::new(MemoryStore(Arc::clone(&memory))),
        Arc::new(HeadFinder),
        1_000_000,
    );
    h.register_module("pictures", &[kind("Album", &[], &[])], &[], &[], T0)
        .await
        .unwrap();
    let mut picture = kind("Picture", &["ImageObject"], &[]);
    picture.title = "name".into();
    h.add_kinds("pictures", &[picture], &[], T0 + 1)
        .await
        .unwrap();
    let owner = me(1);
    let grant = owner.write().unwrap();
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&[7_u8; 10]);
    let measured = h.store_content(&grant, Cursor::new(bytes)).await.unwrap();
    assert!(
        h.create_with_content(
            "Picture",
            &given(&[("name", "a")]),
            &measured,
            &grant,
            T0 + 2
        )
        .await
        .is_ok()
    );
    let forged = h
        .create_with_content(
            "Picture",
            &given(&[("name", "b"), ("digest", "x")]),
            &measured,
            &grant,
            T0 + 3,
        )
        .await
        .unwrap_err();
    assert_eq!(forged.code(), "field-read-only");
}
