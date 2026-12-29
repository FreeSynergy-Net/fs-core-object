//! `replace_content`: one compare-and-set on the record's revision AND the digest the caller read; the host measures the new bytes.
//! The store and the finder are the fakes of `content_fixture`.

mod content_fixture;
mod support;

use std::io::Cursor;
use std::sync::Arc;

use content_fixture::{Memory, PngOnly, Wrapper, png_bytes, sha};
use fs_core_objects_host::{CEILING_FLOOR, KindData, ObjectHost};
use fs_core_objects_store::spec::Logical::{Int, Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use support::me;

const FILE: Table = Table {
    name: "content_replace_file",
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
const DOMAIN: Domain = Domain::new(
    "content_replace",
    "content_replace",
    &[FILE],
    &[Step::Create(&[FILE])],
);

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

const T0: i64 = 1_794_823_200_000;

async fn made(
    h: &ObjectHost,
    v: &fs_door_client::Verified,
) -> (fs_core_objects_host::Created, Vec<u8>) {
    let grant = v.write().unwrap();
    let bytes = png_bytes();
    let measured = h
        .store_content(&grant, Cursor::new(bytes.clone()))
        .await
        .unwrap();
    let c = h
        .create_with_content("File", &given(&[("title", "p.png")]), &measured, &grant, T0)
        .await
        .unwrap();
    (c, bytes)
}

fn other_png() -> Vec<u8> {
    let mut b = png_bytes();
    b.extend_from_slice(b"more");
    b
}

#[tokio::test]
async fn a_replace_with_the_revision_and_the_digest_read_writes_new_measured_fields_and_one_revision()
 {
    let (h, _) = file_host().await;
    let v = me(1);
    let (c, old) = made(&h, &v).await;
    let new = other_png();
    let done = h
        .replace_content(
            "File",
            c.id,
            c.revision,
            &sha(&old),
            Cursor::new(new.clone()),
            &v.write().unwrap(),
            T0 + 1,
        )
        .await
        .unwrap();
    assert_eq!(done.revision, c.revision + 1);
    let row = h.get("File", c.id, &v).await.unwrap();
    let value = |n: &str| {
        row.values
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(value("size"), Some(new.len().to_string()));
    assert_eq!(value("digest"), Some(sha(&new).to_string()));
    // The record points at the new bytes: they read back.
    let read = h.content("File", c.id, &v, std::io::sink()).await.unwrap();
    assert_eq!(read, u64::try_from(new.len()).unwrap());
}

#[tokio::test]
async fn a_stale_revision_or_a_stale_digest_changes_nothing() {
    let (h, _) = file_host().await;
    let v = me(1);
    let (c, old) = made(&h, &v).await;
    let g = v.write().unwrap();
    let stale_digest = h
        .replace_content(
            "File",
            c.id,
            c.revision,
            &sha(b"not it"),
            Cursor::new(other_png()),
            &g,
            T0 + 1,
        )
        .await;
    assert_eq!(stale_digest.unwrap_err().code(), "changed");
    let stale_revision = h
        .replace_content(
            "File",
            c.id,
            c.revision + 5,
            &sha(&old),
            Cursor::new(other_png()),
            &g,
            T0 + 2,
        )
        .await;
    assert_eq!(stale_revision.unwrap_err().code(), "changed");
    let row = h.get("File", c.id, &v).await.unwrap();
    assert_eq!(row.revision, c.revision);
    // A second replace with the old revision after a good one is refused: the revision moved.
    h.replace_content(
        "File",
        c.id,
        c.revision,
        &sha(&old),
        Cursor::new(other_png()),
        &g,
        T0 + 3,
    )
    .await
    .unwrap();
    let again = h
        .replace_content(
            "File",
            c.id,
            c.revision,
            &sha(&old),
            Cursor::new(png_bytes()),
            &g,
            T0 + 4,
        )
        .await;
    assert_eq!(again.unwrap_err().code(), "changed");
}

#[tokio::test]
async fn a_record_of_another_person_or_in_the_trash_is_not_replaced() {
    let (h, _) = file_host().await;
    let (owner, stranger) = (me(1), me(2));
    let (c, old) = made(&h, &owner).await;
    let r = h
        .replace_content(
            "File",
            c.id,
            c.revision,
            &sha(&old),
            Cursor::new(other_png()),
            &stranger.write().unwrap(),
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
    let g = owner.write().unwrap();
    let trashed = h
        .delete("File", c.id, c.revision, &g, T0 + 2)
        .await
        .unwrap();
    let r = h
        .replace_content(
            "File",
            c.id,
            trashed.revision,
            &sha(&old),
            Cursor::new(other_png()),
            &g,
            T0 + 3,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
}
