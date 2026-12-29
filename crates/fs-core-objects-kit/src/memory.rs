//! The content store of the rig: bytes held in memory under their digest, and a finder that proves a media type from the head of the bytes.
//!
//! Pattern: Port (the host's content seam); an in-memory adapter for rows.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use fs_core_objects_host::{ContentFault, ContentRead, ContentStore, ContentWriter, MediaFinder};
use fs_core_value::{DIGEST_LEN, Digest};

/// An in-memory store that counts what was begun and aborted.
#[derive(Default)]
pub struct Memory {
    /// The held bytes by digest.
    pub held: Mutex<HashMap<[u8; DIGEST_LEN], Vec<u8>>>,
    /// How many contents were begun.
    pub begun: Mutex<usize>,
    /// How many were aborted.
    pub aborted: Mutex<usize>,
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
            .map_err(|_| ContentFault::Failed)?
            .entry(*digest.as_bytes())
            .or_insert(self.bytes);
        Ok(())
    }
    fn abort(self: Box<Self>) {
        if let Ok(mut aborted) = self.store.aborted.lock() {
            *aborted += 1;
        }
    }
}

/// The store the host holds: a handle on one [`Memory`].
pub struct MemoryStore(pub Arc<Memory>);

impl ContentStore for MemoryStore {
    fn begin(&self) -> Result<Box<dyn ContentWriter>, ContentFault> {
        *self.0.begun.lock().map_err(|_| ContentFault::Failed)? += 1;
        Ok(Box::new(Open {
            store: Arc::clone(&self.0),
            bytes: Vec::new(),
        }))
    }
    fn open(&self, digest: &Digest) -> Result<Box<dyn ContentRead>, ContentFault> {
        let held = self.0.held.lock().map_err(|_| ContentFault::Failed)?;
        let bytes = held
            .get(digest.as_bytes())
            .ok_or(ContentFault::Missing)?
            .clone();
        Ok(Box::new(Cursor::new(bytes)))
    }
    fn delete(&self, digest: &Digest) -> Result<(), ContentFault> {
        self.0
            .held
            .lock()
            .map_err(|_| ContentFault::Failed)?
            .remove(digest.as_bytes());
        Ok(())
    }
}

/// The heads the finder proves: (head bytes, media type). PNG, JPEG, Ogg (Opus) and FLAC.
const HEADS: [(&[u8], &str); 4] = [
    (b"\x89PNG\r\n\x1a\n", "image/png"),
    (b"\xff\xd8\xff", "image/jpeg"),
    (b"OggS", "audio/ogg"),
    (b"fLaC", "audio/flac"),
];

/// Proves a media type only when the head of the bytes shows it; the heads are those of [`HEADS`].
pub struct HeadFinder;

impl MediaFinder for HeadFinder {
    fn find(&self, head: &[u8]) -> Option<String> {
        HEADS
            .iter()
            .find(|(start, _)| head.starts_with(start))
            .map(|(_, media)| (*media).to_owned())
    }
}
