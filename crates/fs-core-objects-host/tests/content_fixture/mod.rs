//! The fixture of the content rows: an in-memory store that counts what was begun, sealed and aborted, and a finder that knows PNG.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use fs_core_objects_host::{
    ContentFault, ContentRead, ContentStore, ContentWriter, KindData, MediaFinder, ObjectHost,
};
use fs_core_objects_store::Store;
use fs_core_value::{DIGEST_LEN, Digest};
use sha2::{Digest as _, Sha256};

pub const PNG_HEAD: &[u8] = b"\x89PNG\r\n\x1a\n";

/// An in-memory store that counts what was begun, sealed and aborted.
#[derive(Default)]
pub struct Memory {
    pub held: Mutex<HashMap<[u8; DIGEST_LEN], Vec<u8>>>,
    pub begun: Mutex<usize>,
    pub aborted: Mutex<usize>,
}

pub struct Open {
    pub store: Arc<Memory>,
    pub bytes: Vec<u8>,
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

pub struct Wrapper(pub Arc<Memory>);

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
pub struct PngOnly;

impl MediaFinder for PngOnly {
    fn find(&self, head: &[u8]) -> Option<String> {
        head.starts_with(PNG_HEAD).then(|| "image/png".to_owned())
    }
}

pub async fn host(ceiling: u64) -> (ObjectHost, Arc<Memory>) {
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

pub fn sha(bytes: &[u8]) -> Digest {
    let found: [u8; DIGEST_LEN] = Sha256::digest(bytes).into();
    Digest::from_bytes(found)
}

pub fn png_bytes() -> Vec<u8> {
    let mut bytes = PNG_HEAD.to_vec();
    bytes.extend_from_slice(&[7_u8; 1000]);
    bytes
}
