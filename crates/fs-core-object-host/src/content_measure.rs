//! The measure of the content seam: the facts the host takes from the bytes while it streams them (digest, size, head for the sniffer)
//! and the streaming functions that make a [`Measured`]. Only this module builds one, so no caller can claim a size or a digest.
//!
//! Pattern: Streaming digest (one pass: hash, count, keep the head).

use std::io::{Read, SeekFrom, Write};

use fs_core_value::{DIGEST_LEN, Digest};
use sha2::{Digest as _, Sha256};

use crate::Refusal;
use crate::content::Wired;
use crate::content_port::{ContentFault, ContentRead, UNPROVEN_MEDIA_TYPE};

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

/// How many bytes of the head the sniffer sees.
const HEAD_LEN: usize = 4096;

/// The chunk of one read.
const CHUNK: usize = 64 * 1024;

pub(crate) fn stream_in<R: Read>(wired: &Wired, mut source: R) -> Result<Measured, Refusal> {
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
    // pinned BEFORE the bytes are sealed, and both under the gate of the release: a release that counts no record while this store seals
    // either runs before the pin (and the seal then writes the bytes again) or finds the pin
    let _gate = wired.gate.blocking_lock();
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
pub(crate) fn stream_out<W: Write>(
    wired: &Wired,
    digest: &Digest,
    mut sink: W,
) -> Result<u64, Refusal> {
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
