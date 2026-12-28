//! The read of the content seam (crate-private: a digest is not a right): the host hashes first, then streams, so a store that changed its
//! bytes hands nothing onward. The store here is a fake.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use fs_core_value::{DIGEST_LEN, Digest};
use fs_objects::Store;
use sha2::{Digest as _, Sha256};

use crate::content::{
    CEILING_FLOOR, ContentFault, ContentRead, ContentStore, ContentWriter, MediaFinder,
};
use crate::support::me;
use crate::{KindData, ObjectHost};

#[derive(Default)]
struct Memory(Mutex<HashMap<[u8; DIGEST_LEN], Vec<u8>>>);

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
struct Shared(Arc<Mutex<Vec<u8>>>);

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

async fn host() -> (ObjectHost, Arc<Memory>) {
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

use fs_objects::spec::Logical::{Int, Ref, Text};
use fs_objects::{Col, Domain, Step, Table};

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
const T0: i64 = 1_794_823_200_000;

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
        Arc::new(Nothing),
        CEILING_FLOOR,
    );
    (h, memory)
}

async fn make_file(h: &ObjectHost, who: u8, bytes: &[u8]) -> (crate::Created, Digest) {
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
