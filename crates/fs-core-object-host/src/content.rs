//! The content seam of the host: the BYTES of an object (a file, a picture, a sound, an attachment) live behind a port, never in the object.
//!
//! The key of bytes is their [`Digest`] (sha256): content addressed, so the caller never chooses a key and nothing can overwrite the bytes of
//! another object. The host streams the bytes itself, hashing and counting as it goes, under a size ceiling; the size, the digest and the media
//! type are MEASURED here and never taken from the caller. The media type is found by the ONE sniffer port ([`MediaFinder`]; the real adapter is
//! the finding crate of the formats), and what it cannot prove is `application/octet-stream`.
//!
//! Pattern: Port (storage adapters and the sniffer are wired by the composition root); Streaming digest (one pass: hash, count, keep the head).

use std::io::Read;
#[cfg(test)]
use std::io::Write;
use std::sync::Arc;

use fs_core_door_client::WriteGrant;
use fs_core_value::{DIGEST_LEN, Digest};
use sha2::{Digest as _, Sha256};

use crate::{ObjectHost, Refusal, caller};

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
    fn open(&self, digest: &Digest) -> Result<Box<dyn Read + Send>, ContentFault>;
}

/// The one sniffer of media types: answers a media type only when the head of the bytes proves it.
pub trait MediaFinder: Send + Sync {
    /// The media type that `head` (the first bytes) proves, or `None`.
    fn find(&self, head: &[u8]) -> Option<String>;
}

/// What the host measured about a stored content. Only the host makes one (`store_content`), so a record that takes its facts from a
/// `Measured` (`create_with_content`) never takes them from a caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Measured {
    digest: Digest,
    size: u64,
    media_type: String,
}

impl Measured {
    /// The key of the bytes in the store.
    #[must_use]
    pub const fn digest(&self) -> &Digest {
        &self.digest
    }

    /// The number of bytes.
    #[must_use]
    pub const fn size(&self) -> u64 {
        self.size
    }

    /// The proven media type, or `application/octet-stream`.
    #[must_use]
    pub fn media_type(&self) -> &str {
        &self.media_type
    }
}

/// The media type when nothing is proven. The caller's claim is never stored as the type.
pub const UNPROVEN_MEDIA_TYPE: &str = "application/octet-stream";

/// The lowest ceiling a configuration may set (data may raise it, never lower it past this).
pub const CEILING_FLOOR: u64 = 1 << 20;

/// The highest ceiling the host accepts.
pub const CEILING_TOP: u64 = 1 << 36;

/// How many bytes of the head the sniffer sees.
const HEAD_LEN: usize = 4096;

/// The chunk of one read.
const CHUNK: usize = 64 * 1024;

/// The wired content seam of a host.
#[derive(Default)]
pub(crate) struct Content {
    wired: Option<Wired>,
}

#[derive(Clone)]
struct Wired {
    store: Arc<dyn ContentStore>,
    finder: Arc<dyn MediaFinder>,
    ceiling: u64,
}

impl ObjectHost {
    /// Wires the content seam while the host is built: the `store`, the one `finder` of media types and the size `ceiling` in bytes (from data,
    /// put between [`CEILING_FLOOR`] and [`CEILING_TOP`]).
    #[must_use]
    pub fn with_content(
        mut self,
        store: Arc<dyn ContentStore>,
        finder: Arc<dyn MediaFinder>,
        ceiling: u64,
    ) -> Self {
        self.content.wired = Some(Wired {
            store,
            finder,
            ceiling: ceiling.clamp(CEILING_FLOOR, CEILING_TOP),
        });
        self
    }

    /// Stores the bytes of `source` and answers what the host MEASURED: the digest (the key), the size and the proven media type. The host
    /// streams: it hashes and counts as it reads, keeps the head for the finder, and stops at the ceiling (`content-too-large`; nothing stays).
    ///
    /// # Errors
    /// [`Refusal::DelegatedNotServed`] / [`Refusal::ActorNotPerson`] as every write word; [`Refusal::ContentUnavailable`] when no seam is wired
    /// or the store failed; [`Refusal::ContentTooLarge`].
    pub async fn store_content<R: Read + Send + 'static>(
        &self,
        grant: &WriteGrant<'_>,
        source: R,
    ) -> Result<Measured, Refusal> {
        caller::person(grant.call())?;
        let wired = self.wired()?;
        tokio::task::spawn_blocking(move || stream_in(&wired, source))
            .await
            .map_err(|_| Refusal::ContentUnavailable)?
    }

    /// Reads the content held under `digest` into `sink`. The host hashes the whole content FIRST (one pass, nothing leaves) and streams it
    /// only when it hashes to `digest`, hashing again while it streams: a store that changed its bytes hands NOTHING onward
    /// (`content-digest-mismatch`), and a change between the two passes is refused at the end, so the caller discards what the sink got.
    ///
    /// The word reads by digest alone, so it is `pub(crate)` and exists only for the tests until the record-bound read replaces it: the digest is not a right. The public read is the record-bound word, which
    /// checks the sight of the record that holds the digest first (a card).
    ///
    /// # Errors
    /// [`Refusal::ContentUnavailable`]; [`Refusal::ContentMissing`]; [`Refusal::ContentDigestMismatch`]; [`Refusal::ContentTooLarge`].
    #[cfg(test)]
    pub(crate) async fn read_content<W: Write + Send + 'static>(
        &self,
        digest: &Digest,
        sink: W,
    ) -> Result<u64, Refusal> {
        let wired = self.wired()?;
        let digest = *digest;
        tokio::task::spawn_blocking(move || {
            pass(&wired, &digest, std::io::sink())?;
            pass(&wired, &digest, sink)
        })
        .await
        .map_err(|_| Refusal::ContentUnavailable)?
    }

    /// Makes a record of `kind` that holds the measured facts of stored bytes: the size, the digest and the media type come from `measured`
    /// (made by `store_content`, so by this host) and are written into the kind's content fields (`KindData::content_fields`). A caller that
    /// names one of the three fields in `given` is refused (`field-read-only`), as by `create`.
    ///
    /// # Errors
    /// [`Refusal::ContentField`] when the kind declares no content fields; the refusals of `create`.
    pub async fn create_with_content(
        &self,
        kind: &str,
        given: &[(String, String)],
        measured: &Measured,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<crate::Created, Refusal> {
        let actor = caller::person_or_run(grant.call())?;
        let spec = self.kind(kind)?;
        let names = spec
            .content_fields
            .clone()
            .ok_or_else(|| Refusal::ContentField(kind.to_owned()))?;
        if let Some((name, _)) = given.iter().find(|(name, _)| names.contains(name)) {
            return Err(Refusal::ReadOnly(name.clone()));
        }
        let mut all = given.to_vec();
        all.push((names[0].clone(), measured.size.to_string()));
        all.push((names[1].clone(), measured.digest.to_string()));
        all.push((names[2].clone(), measured.media_type.clone()));
        let extra = crate::extra::Extra {
            stamp: caller::stamp_of(grant.call()),
            ..crate::extra::Extra::default()
        };
        self.create_trusted(kind, &all, &actor, now, &names, extra)
            .await
    }

    fn wired(&self) -> Result<Wired, Refusal> {
        self.content
            .wired
            .clone()
            .ok_or(Refusal::ContentUnavailable)
    }
}

fn stream_in<R: Read>(wired: &Wired, mut source: R) -> Result<Measured, Refusal> {
    let mut writer = wired
        .store
        .begin()
        .map_err(|_| Refusal::ContentUnavailable)?;
    let mut hasher = Sha256::new();
    let mut size: u64 = 0;
    let mut head: Vec<u8> = Vec::with_capacity(HEAD_LEN);
    let mut buf = vec![0_u8; CHUNK];
    loop {
        let n = match source.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => {
                writer.abort();
                return Err(Refusal::ContentUnavailable);
            }
        };
        size += n as u64;
        if size > wired.ceiling {
            writer.abort();
            return Err(Refusal::ContentTooLarge);
        }
        hasher.update(&buf[..n]);
        if head.len() < HEAD_LEN {
            let take = (HEAD_LEN - head.len()).min(n);
            head.extend_from_slice(&buf[..take]);
        }
        if writer.write(&buf[..n]).is_err() {
            writer.abort();
            return Err(Refusal::ContentUnavailable);
        }
    }
    let bytes: [u8; DIGEST_LEN] = hasher.finalize().into();
    let digest = Digest::from_bytes(bytes);
    writer
        .finish(&digest)
        .map_err(|_| Refusal::ContentUnavailable)?;
    let media_type = wired
        .finder
        .find(&head)
        .unwrap_or_else(|| UNPROVEN_MEDIA_TYPE.to_owned());
    Ok(Measured {
        digest,
        size,
        media_type,
    })
}

#[cfg(test)]
/// One pass over the stored content into `sink`, hashing; the digest is compared at the end.
fn pass<W: Write>(wired: &Wired, digest: &Digest, mut sink: W) -> Result<u64, Refusal> {
    let mut reader = wired.store.open(digest).map_err(|fault| match fault {
        ContentFault::Missing => Refusal::ContentMissing,
        ContentFault::Failed => Refusal::ContentUnavailable,
    })?;
    let mut hasher = Sha256::new();
    let mut size: u64 = 0;
    let mut buf = vec![0_u8; CHUNK];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|_| Refusal::ContentUnavailable)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > wired.ceiling {
            return Err(Refusal::ContentTooLarge);
        }
        hasher.update(&buf[..n]);
        sink.write_all(&buf[..n])
            .map_err(|_| Refusal::ContentUnavailable)?;
    }
    let found: [u8; DIGEST_LEN] = hasher.finalize().into();
    if &found != digest.as_bytes() {
        return Err(Refusal::ContentDigestMismatch);
    }
    Ok(size)
}
