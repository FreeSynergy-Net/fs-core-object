//! The content seam of the host: the BYTES of an object (a file, a picture, a sound, an attachment) live behind a port, never in the object.
//!
//! The key of bytes is their [`Digest`] (sha256): content addressed, so the caller never chooses a key and nothing can overwrite the bytes of
//! another object. The host streams the bytes itself, hashing and counting as it goes, under a size ceiling; the size, the digest and the media
//! type are MEASURED here and never taken from the caller. The media type is found by the ONE sniffer port ([`MediaFinder`]; the real adapter is
//! the finding crate of the formats), and what it cannot prove is `application/octet-stream`.
//!
//! Pattern: Port (storage adapters and the sniffer are wired by the composition root); Streaming digest (one pass: hash, count, keep the head).

use std::io::{Read, Seek, SeekFrom, Write};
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
    /// The digests stored and not yet bound to a record: their bytes are pinned, so the purge of another record that holds the same digest
    /// cannot take them before the record that will hold them exists.
    pending: Arc<std::sync::Mutex<std::collections::HashMap<[u8; DIGEST_LEN], std::time::Instant>>>,
}

/// How long stored bytes stay pinned while no record holds them yet.
#[cfg(test)]
const PIN: std::time::Duration = std::time::Duration::from_secs(3600);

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
            pending: Arc::default(),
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

    /// Reads the content of the record `id` of `kind` into `sink`, as the asker of `call`: the record must be seen (the one sight rule of
    /// `get`: absent, trashed and unseen are `record-unseen`), the kind must declare content fields, and the digest the record holds names
    /// the bytes. The store is opened ONCE: the host hashes the whole content from that handle first (nothing leaves), seeks back and streams
    /// it, hashing again; bytes that do not hash to the record's digest are `content-digest-mismatch` and nothing reached the sink in the
    /// first pass. A change inside the one handle between the passes is refused at the end, so the caller discards what the sink got.
    ///
    /// # Errors
    /// [`Refusal::RecordUnseen`]; [`Refusal::ContentField`] for a kind without content fields or a record without a digest;
    /// [`Refusal::ContentUnavailable`]; [`Refusal::ContentMissing`]; [`Refusal::ContentDigestMismatch`]; [`Refusal::ContentTooLarge`].
    pub async fn content<W: Write + Send + 'static>(
        &self,
        kind: &str,
        id: fs_core_value::ObjectId,
        call: &fs_core_door_client::Verified,
        sink: W,
    ) -> Result<u64, Refusal> {
        let spec = self.kind(kind)?;
        let names = spec
            .content_fields
            .clone()
            .ok_or_else(|| Refusal::ContentField(kind.to_owned()))?;
        let row = self.get(kind, id, call).await?;
        let digest = row
            .values
            .iter()
            .find(|(name, _)| *name == names[1])
            .and_then(|(_, text)| Digest::parse(text).ok())
            .ok_or_else(|| Refusal::ContentField(names[1].clone()))?;
        self.read_verified(&digest, sink).await
    }

    /// The one verified read from one handle (see [`Self::content`]).
    async fn read_verified<W: Write + Send + 'static>(
        &self,
        digest: &Digest,
        sink: W,
    ) -> Result<u64, Refusal> {
        let wired = self.wired()?;
        let digest = *digest;
        tokio::task::spawn_blocking(move || stream_out(&wired, &digest, sink))
            .await
            .map_err(|_| Refusal::ContentUnavailable)?
    }

    /// Reads by digest alone: only for the tests (a digest is not a right).
    #[cfg(test)]
    pub(crate) async fn read_content<W: Write + Send + 'static>(
        &self,
        digest: &Digest,
        sink: W,
    ) -> Result<u64, Refusal> {
        self.read_verified(digest, sink).await
    }

    /// How many records (live or in the trash) of the kinds with content fields hold `digest`. Test-only until the purge of a record calls
    /// `release_content` (a card).
    #[cfg(test)]
    pub(crate) async fn content_references(&self, digest: &Digest) -> Result<usize, Refusal> {
        let kinds: Vec<_> = self
            .kinds
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|k| k.content_fields.is_some())
            .cloned()
            .collect();
        let c = self.store.read().await;
        let mut count = 0;
        for k in kinds {
            let Some(names) = &k.content_fields else {
                continue;
            };
            let column = k
                .table
                .cols
                .iter()
                .find(|col| crate::host::kebab(col.name) == names[1])
                .ok_or_else(|| Refusal::ContentField(names[1].clone()))?;
            let sql = format!(
                "SELECT COUNT(*) FROM {} WHERE {} = ?",
                k.table.name, column.name
            );
            let rows = c
                .query(&sql, vec![fs_objects::codec::text(&digest.to_string())])
                .await?;
            count += rows
                .first()
                .map(|row| fs_objects::codec::get_int(row, 0))
                .transpose()?
                .map_or(0, |n| usize::try_from(n).unwrap_or(0));
        }
        Ok(count)
    }

    /// Test help: the pin of stored bytes has run out (the hour is not waited for).
    #[cfg(test)]
    pub(crate) fn expire_pin(&self, digest: &Digest) {
        if let Some(wired) = &self.content.wired {
            wired
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(digest.as_bytes());
        }
    }

    /// Removes the bytes of `digest` from the store when no record refers to it any more (live or in the trash: the trash keeps the bytes).
    /// The host decides, never a caller. Meant for the purge of a record, which calls it after the record row is gone (test-only until then).
    #[cfg(test)]
    pub(crate) async fn release_content(&self, digest: &Digest) -> Result<bool, Refusal> {
        let wired = self.wired()?;
        let pinned = wired
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(digest.as_bytes())
            .is_some_and(|since| since.elapsed() < PIN);
        if pinned || self.content_references(digest).await? > 0 {
            return Ok(false);
        }
        let digest = *digest;
        tokio::task::spawn_blocking(move || wired.store.delete(&digest))
            .await
            .map_err(|_| Refusal::ContentUnavailable)?
            .map_err(|_| Refusal::ContentUnavailable)?;
        Ok(true)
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
        let made = self
            .create_trusted(kind, &all, &actor, now, &names, extra)
            .await?;
        // the record holds the bytes now: the pin is no longer needed
        if let Some(wired) = &self.content.wired {
            wired
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(measured.digest.as_bytes());
        }
        Ok(made)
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
    // pinned BEFORE the bytes are sealed: a release that counts no record while this store seals must find the pin
    wired
        .pending
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(bytes, std::time::Instant::now());
    if writer.finish(&digest).is_err() {
        wired
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&bytes);
        return Err(Refusal::ContentUnavailable);
    }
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

/// The verified read from ONE open handle: pass one hashes into nothing, the handle is rewound, pass two streams into `sink` and hashes again.
fn stream_out<W: Write>(wired: &Wired, digest: &Digest, mut sink: W) -> Result<u64, Refusal> {
    let mut handle = wired.store.open(digest).map_err(|fault| match fault {
        ContentFault::Missing => Refusal::ContentMissing,
        ContentFault::Failed => Refusal::ContentUnavailable,
    })?;
    hash_pass(wired, &mut handle, digest, &mut std::io::sink())?;
    handle
        .seek(SeekFrom::Start(0))
        .map_err(|_| Refusal::ContentUnavailable)?;
    hash_pass(wired, &mut handle, digest, &mut sink)
}

/// One pass over `reader` into `sink`, hashing and counting; the digest is compared at the end.
fn hash_pass(
    wired: &Wired,
    reader: &mut dyn ContentRead,
    digest: &Digest,
    sink: &mut dyn Write,
) -> Result<u64, Refusal> {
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
