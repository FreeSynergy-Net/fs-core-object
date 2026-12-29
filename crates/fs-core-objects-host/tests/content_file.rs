//! The record side of the content seam: a file record takes its size, digest and media type from the host only, and a caller cannot write them.
//! The store and the finder are the fakes of `content_fixture`.

mod content_fixture;
mod support;

use std::io::Cursor;
use std::sync::Arc;

use content_fixture::{Memory, PngOnly, Wrapper, host, png_bytes, sha};
use fs_core_objects_host::{CEILING_FLOOR, KindData, ObjectHost};
use fs_core_objects_store::spec::Logical::{Int, Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use support::me;

const FILE: Table = Table {
    name: "content_file",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::opt("size", Int),
        Col::opt("digest", Text),
        Col::opt("media_type", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const DOMAIN: Domain = Domain::new("content", "content", &[FILE], &[Step::Create(&[FILE])]);

async fn file_host() -> (ObjectHost, Arc<Memory>) {
    let memory = Arc::new(Memory::default());
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let h = ObjectHost::new(
        store,
        vec![KindData::new("File", &FILE, "title").content_fields("size", "digest", "media-type")],
    )
    .unwrap()
    .with_content(
        Arc::new(Wrapper(Arc::clone(&memory))),
        Arc::new(PngOnly),
        CEILING_FLOOR,
    );
    (h, memory)
}

fn given(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[tokio::test]
async fn c6_a_file_record_takes_size_digest_and_type_from_the_host_only() {
    let (h, _) = file_host().await;
    let v = me(1);
    let grant = v.write().unwrap();
    let bytes = png_bytes();
    let measured = h
        .store_content(&grant, Cursor::new(bytes.clone()))
        .await
        .unwrap();
    let made = h
        .create_with_content(
            "File",
            &given(&[("title", "p.png")]),
            &measured,
            &grant,
            1_794_823_200_000,
        )
        .await
        .unwrap();
    let row = h.get("File", made.id, &v).await.unwrap();
    let value = |name: &str| {
        row.values
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .unwrap()
    };
    assert_eq!(value("size"), bytes.len().to_string());
    assert_eq!(value("digest"), sha(&bytes).to_string());
    assert_eq!(value("media-type"), "image/png");
}

#[tokio::test]
async fn c7_a_caller_cannot_write_the_measured_fields_by_create_or_by_create_with_content() {
    let (h, _) = file_host().await;
    let v = me(1);
    let grant = v.write().unwrap();
    let measured = h
        .store_content(&grant, Cursor::new(png_bytes()))
        .await
        .unwrap();
    for lie in ["size", "digest", "media-type"] {
        let plain = h
            .create(
                "File",
                &given(&[("title", "x"), (lie, "1")]),
                &grant,
                1_794_823_200_000,
            )
            .await
            .unwrap_err();
        assert_eq!(plain.code(), "field-read-only", "{lie}");
        let with = h
            .create_with_content(
                "File",
                &given(&[("title", "x"), (lie, "1")]),
                &measured,
                &grant,
                1_794_823_200_000,
            )
            .await
            .unwrap_err();
        assert_eq!(with.code(), "field-read-only", "{lie}");
    }
}

#[tokio::test]
async fn c8_a_kind_without_content_fields_and_a_content_field_that_is_no_column_are_refused() {
    let (h, _) = host(CEILING_FLOOR).await;
    let v = me(1);
    let grant = v.write().unwrap();
    let measured = h
        .store_content(&grant, Cursor::new(png_bytes()))
        .await
        .unwrap();
    let err = h
        .create_with_content("Nope", &[], &measured, &grant, 1_794_823_200_000)
        .await
        .unwrap_err();
    assert_eq!(err.code(), "kind-unknown");
    let store = Store::open(":memory:", 0).await.unwrap();
    let bad = ObjectHost::new(
        store,
        vec![KindData::new("File", &FILE, "title").content_fields("size", "digest", "no-such")],
    );
    assert_eq!(bad.err().map(|e| e.code()), Some("content-field-invalid"));
}
