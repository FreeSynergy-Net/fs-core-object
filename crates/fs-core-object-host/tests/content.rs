//! The content seam of the host: bytes behind a port keyed by digest; the host MEASURES size, digest and media type while it streams, stops at
//! the ceiling, and re-verifies on every read. The store and the finder are fakes.

mod support;

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use fs_core_object_host::{
    CEILING_FLOOR, ContentFault, ContentRead, ContentStore, ContentWriter, KindData, MediaFinder,
    ObjectHost, UNPROVEN_MEDIA_TYPE,
};
use fs_core_value::{DIGEST_LEN, Digest};
use fs_objects::spec::Logical::{Int, Ref, Text};
use fs_objects::{Col, Domain, Step, Store, Table};
use sha2::{Digest as _, Sha256};
use support::me;

const PNG_HEAD: &[u8] = b"\x89PNG\r\n\x1a\n";

/// An in-memory store that counts what was begun, sealed and aborted.
#[derive(Default)]
struct Memory {
    held: Mutex<HashMap<[u8; DIGEST_LEN], Vec<u8>>>,
    begun: Mutex<usize>,
    aborted: Mutex<usize>,
}

struct Open {
    store: Arc<Memory>,
    bytes: Vec<u8>,
}

impl ContentWriter for Open {
    fn write(&mut self, chunk: &[u8]) -> Result<(), ContentFault> {
        self.bytes.extend_from_slice(chunk);
        Ok(())
    }
    fn finish(self: Box<Self>, digest: &Digest) -> Result<(), ContentFault> {
        self.store
            .held
            .lock()
            .unwrap()
            .entry(*digest.as_bytes())
            .or_insert(self.bytes);
        Ok(())
    }
    fn abort(self: Box<Self>) {
        *self.store.aborted.lock().unwrap() += 1;
    }
}

struct Wrapper(Arc<Memory>);

impl ContentStore for Wrapper {
    fn begin(&self) -> Result<Box<dyn ContentWriter>, ContentFault> {
        *self.0.begun.lock().unwrap() += 1;
        Ok(Box::new(Open {
            store: Arc::clone(&self.0),
            bytes: Vec::new(),
        }))
    }
    fn open(&self, digest: &Digest) -> Result<Box<dyn ContentRead>, ContentFault> {
        let held = self.0.held.lock().unwrap();
        let bytes = held
            .get(digest.as_bytes())
            .ok_or(ContentFault::Missing)?
            .clone();
        Ok(Box::new(Cursor::new(bytes)))
    }
    fn delete(&self, digest: &Digest) -> Result<(), ContentFault> {
        self.0.held.lock().unwrap().remove(digest.as_bytes());
        Ok(())
    }
}

/// Proves a PNG head and nothing else.
struct PngOnly;

impl MediaFinder for PngOnly {
    fn find(&self, head: &[u8]) -> Option<String> {
        head.starts_with(PNG_HEAD).then(|| "image/png".to_owned())
    }
}

async fn host(ceiling: u64) -> (ObjectHost, Arc<Memory>) {
    let memory = Arc::new(Memory::default());
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
    .with_content(
        Arc::new(Wrapper(Arc::clone(&memory))),
        Arc::new(PngOnly),
        ceiling,
    );
    (h, memory)
}

fn sha(bytes: &[u8]) -> Digest {
    let found: [u8; DIGEST_LEN] = Sha256::digest(bytes).into();
    Digest::from_bytes(found)
}

fn png_bytes() -> Vec<u8> {
    let mut bytes = PNG_HEAD.to_vec();
    bytes.extend_from_slice(&[7_u8; 1000]);
    bytes
}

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
