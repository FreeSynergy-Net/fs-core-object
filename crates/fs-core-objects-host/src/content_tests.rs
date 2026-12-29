//! The read of the content seam (crate-private: a digest is not a right): the host hashes first, then streams, so a store that changed its
//! bytes hands nothing onward. The store here is a fake. The record-bound read, the references and the pin are in `content_bound_tests`.
//!
//! Pattern: Fake store (an in-memory `ContentStore` behind the port).

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use fs_core_objects_store::Store;
use fs_core_value::{DIGEST_LEN, Digest};
use sha2::{Digest as _, Sha256};

use crate::content::{
    CEILING_FLOOR, ContentFault, ContentRead, ContentStore, ContentWriter, MediaFinder,
};
use crate::support::me;
use crate::{KindData, ObjectHost};

#[derive(Default)]
pub(crate) struct Memory(pub(crate) Mutex<HashMap<[u8; DIGEST_LEN], Vec<u8>>>);

struct Open(Arc<Memory>, Vec<u8>);

impl ContentWriter for Open {
    fn write(&mut self, chunk: &[u8]) -> Result<(), ContentFault> {
        self.1.extend_from_slice(chunk);
        Ok(())
    }
    fn finish(self: Box<Self>, digest: &Digest) -> Result<(), ContentFault> {
        self.0.0.lock().unwrap().insert(*digest.as_bytes(), self.1);
        Ok(())
    }
    fn abort(self: Box<Self>) {}
}

struct Wrapper(Arc<Memory>);

impl ContentStore for Wrapper {
    fn begin(&self) -> Result<Box<dyn ContentWriter>, ContentFault> {
        Ok(Box::new(Open(Arc::clone(&self.0), Vec::new())))
    }
    fn open(&self, digest: &Digest) -> Result<Box<dyn ContentRead>, ContentFault> {
        let held = self.0.0.lock().unwrap();
        let bytes = held
            .get(digest.as_bytes())
            .ok_or(ContentFault::Missing)?
            .clone();
        Ok(Box::new(Cursor::new(bytes)))
    }
    fn delete(&self, digest: &Digest) -> Result<(), ContentFault> {
        self.0.0.lock().unwrap().remove(digest.as_bytes());
        Ok(())
    }
}

struct Nothing;

impl MediaFinder for Nothing {
    fn find(&self, _: &[u8]) -> Option<String> {
        None
    }
}

#[derive(Clone, Default)]
pub(crate) struct Shared(pub(crate) Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Shared {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn sha(bytes: &[u8]) -> Digest {
    let found: [u8; DIGEST_LEN] = Sha256::digest(bytes).into();
    Digest::from_bytes(found)
}

pub(crate) async fn host() -> (ObjectHost, Arc<Memory>) {
    let memory = Arc::new(Memory::default());
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
    .with_content(
        Arc::new(Wrapper(Arc::clone(&memory))),
        Arc::new(Nothing),
        CEILING_FLOOR,
    );
    (h, memory)
}

#[tokio::test]
async fn r1_the_stored_bytes_are_read_back_whole() {
    let (h, memory) = host().await;
    let bytes = vec![5_u8; 200_000];
    let digest = sha(&bytes);
    memory
        .0
        .lock()
        .unwrap()
        .insert(*digest.as_bytes(), bytes.clone());
    let sink = Shared::default();
    let size = h.read_content(&digest, sink.clone()).await.unwrap();
    assert_eq!(size, bytes.len() as u64);
    assert_eq!(*sink.0.lock().unwrap(), bytes);
}

#[tokio::test]
async fn r2_bytes_that_changed_in_the_store_reach_the_sink_not_at_all() {
    let (h, memory) = host().await;
    let digest = sha(b"the right bytes");
    memory
        .0
        .lock()
        .unwrap()
        .insert(*digest.as_bytes(), b"other bytes!!!".to_vec());
    let sink = Shared::default();
    let err = h.read_content(&digest, sink.clone()).await.unwrap_err();
    assert_eq!(err.code(), "content-digest-mismatch");
    assert!(
        sink.0.lock().unwrap().is_empty(),
        "nothing reached the sink"
    );
}

#[tokio::test]
async fn r3_a_missing_digest_says_so() {
    let (h, _) = host().await;
    let err = h
        .read_content(&sha(b"never stored"), Shared::default())
        .await
        .unwrap_err();
    assert_eq!(err.code(), "content-missing");
}

// ---- the record-bound read and the references of a digest ----

use fs_core_objects_store::spec::Logical::{Int, Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Table};

const FILE: Table = Table {
    name: "contentrec_file",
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
    "contentrec",
    "contentrec",
    &[FILE],
    &[Step::Create(&[FILE])],
);
pub(crate) const T0: i64 = 1_794_823_200_000;

pub(crate) async fn file_host() -> (ObjectHost, Arc<Memory>) {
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
        Arc::new(Nothing),
        CEILING_FLOOR,
    );
    (h, memory)
}

pub(crate) async fn make_file(h: &ObjectHost, who: u8, bytes: &[u8]) -> (crate::Created, Digest) {
    let v = me(who);
    let g = v.write().unwrap();
    let measured = h
        .store_content(&g, Cursor::new(bytes.to_vec()))
        .await
        .unwrap();
    let made = h
        .create_with_content(
            "File",
            &[("title".to_owned(), "f".to_owned())],
            &measured,
            &g,
            T0,
        )
        .await
        .unwrap();
    (made, *measured.digest())
}
