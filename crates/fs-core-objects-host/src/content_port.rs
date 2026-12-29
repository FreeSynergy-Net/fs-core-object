//! The ports of the content seam: what a store, a writer and the media sniffer must do. The host holds no storage of its own; the adapters
//! (the disk store, the media finder) implement these and the composition root wires them.
//!
//! Pattern: Port (the host's storage and sniffer seams); nothing here stores or measures.

use std::io::{Read, Seek};

use fs_core_value::Digest;

/// What a store could not do. The host maps it to a refusal; nothing of the store's own text goes to a caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentFault {
    /// No bytes are held under that digest.
    Missing,
    /// The store failed (disk, network): the bytes are neither stored nor read.
    Failed,
}

/// The open writer of one content: the host writes the bytes, then `finish`es with the digest it measured, or `abort`s.
pub trait ContentWriter: Send {
    /// Writes the next chunk.
    ///
    /// # Errors
    /// [`ContentFault::Failed`].
    fn write(&mut self, chunk: &[u8]) -> Result<(), ContentFault>;
    /// Seals the content under `digest` (measured by the host). A content that is already held is kept as it is.
    ///
    /// # Errors
    /// [`ContentFault::Failed`].
    fn finish(self: Box<Self>, digest: &Digest) -> Result<(), ContentFault>;
    /// Drops what was written.
    fn abort(self: Box<Self>);
}

/// The store of the bytes, keyed by digest. An implementation is an adapter (a local disk, later others), never the module of a kind.
pub trait ContentStore: Send + Sync {
    /// Starts a content.
    ///
    /// # Errors
    /// [`ContentFault::Failed`].
    fn begin(&self) -> Result<Box<dyn ContentWriter>, ContentFault>;
    /// Opens the content held under `digest`.
    ///
    /// # Errors
    /// [`ContentFault::Missing`] when nothing is held; [`ContentFault::Failed`].
    fn open(&self, digest: &Digest) -> Result<Box<dyn ContentRead>, ContentFault>;
    /// Removes the content held under `digest`. Only the host calls it, when no record refers to the digest any more.
    ///
    /// # Errors
    /// [`ContentFault::Failed`]; a digest that is not held is not an error.
    fn delete(&self, digest: &Digest) -> Result<(), ContentFault>;
}

/// One open handle of a stored content: the host reads it, seeks back and reads it again from the SAME handle.
pub trait ContentRead: Read + Seek + Send {}

impl<T: Read + Seek + Send> ContentRead for T {}

/// The one sniffer of media types: answers a media type only when the head of the bytes proves it.
pub trait MediaFinder: Send + Sync {
    /// The media type that `head` (the first bytes) proves, or `None`.
    fn find(&self, head: &[u8]) -> Option<String>;
}

/// The media type when nothing is proven. The caller's claim is never stored as the type.
pub const UNPROVEN_MEDIA_TYPE: &str = "application/octet-stream";

/// The lowest ceiling a configuration may set (data may raise it, never lower it past this).
pub const CEILING_FLOOR: u64 = 1 << 20;

/// The highest ceiling the host accepts.
pub const CEILING_TOP: u64 = 1 << 36;
