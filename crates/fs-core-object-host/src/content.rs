//! The content seam of the host: the BYTES of an object (a file, a picture, a sound, an attachment) live behind a port, never in the object.
//!
//! The key of bytes is their [`Digest`] (sha256): content addressed, so the caller never chooses a key and nothing can overwrite the bytes of
//! another object. The host streams the bytes itself, hashing and counting as it goes, under a size ceiling; the size, the digest and the media
//! type are MEASURED here and never taken from the caller. The media type is found by the ONE sniffer port ([`MediaFinder`]; the real adapter is
//! the finding crate of the formats), and what it cannot prove is `application/octet-stream`.
//!
//! Pattern: Port (storage adapters and the sniffer are wired by the composition root); Streaming digest (one pass: hash, count, keep the head).

use std::io::{Read, Write};
use std::sync::Arc;

use fs_core_door_client::WriteGrant;
use fs_core_value::{DIGEST_LEN, Digest};

use crate::content_measure::{stream_in, stream_out};
use crate::{ObjectHost, Refusal, caller};

pub use crate::content_measure::Measured;
pub use crate::content_port::{
    CEILING_FLOOR, CEILING_TOP, ContentFault, ContentRead, ContentStore, ContentWriter,
    MediaFinder, UNPROVEN_MEDIA_TYPE,
};

/// The wired content seam of a host.
#[derive(Default)]
pub(crate) struct Content {
    pub(crate) wired: Option<Wired>,
}

#[derive(Clone)]
pub(crate) struct Wired {
    pub(crate) store: Arc<dyn ContentStore>,
    pub(crate) finder: Arc<dyn MediaFinder>,
    pub(crate) ceiling: u64,
    /// The digests stored and not yet bound to a record: their bytes are pinned, so the purge of another record that holds the same digest
    /// cannot take them before the record that will hold them exists.
    pub(crate) pending:
        Arc<std::sync::Mutex<std::collections::HashMap<[u8; DIGEST_LEN], std::time::Instant>>>,
    /// The one gate between a store that pins and seals bytes and a release that checks the pin and the references and then deletes: the two
    /// never run at once, so a release cannot delete bytes that a store sealed after the release looked. The gate lives in this process: ONE
    /// content store per host process (two processes over one store would need a lock of the store itself).
    pub(crate) gate: Arc<tokio::sync::Mutex<()>>,
}

/// How long stored bytes stay pinned while no record holds them yet.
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
            gate: Arc::default(),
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

    /// Whether every kind of record that the store holds is registered in this host run (a release counts only registered kinds).
    async fn every_kind_is_registered(&self) -> Result<bool, Refusal> {
        let known: Vec<String> = self
            .kinds
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|k| k.kind.clone())
            .collect();
        let c = self.store.read().await;
        let rows = c.query("SELECT DISTINCT type FROM objects", vec![]).await?;
        for row in &rows {
            if !known.contains(&fs_objects::codec::get_text(row, 0)?) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// How many records (live or in the trash) of the kinds with content fields hold `digest`.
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
    /// The host decides, never a caller. The purge of a record calls it after the record row is gone. The pin check, the count and the
    /// delete run under the gate that a store takes to pin and seal, so they are one step against a store of the same bytes.
    pub(crate) async fn release_content(&self, digest: &Digest) -> Result<bool, Refusal> {
        let wired = self.wired()?;
        let _gate = wired.gate.lock().await;
        let pinned = wired
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(digest.as_bytes())
            .is_some_and(|since| since.elapsed() < PIN);
        // The store is shared by every kind, but the count sees only the kinds registered in this run: when the store holds a record of a kind
        // that is not registered here (its module is not loaded), that record may hold the digest, and bytes cannot be taken back. Keep them.
        if pinned
            || !self.every_kind_is_registered().await?
            || self.content_references(digest).await? > 0
        {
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
        let spec = self.kind(kind)?;
        let actor = spec.writer(grant.call())?;
        let names = spec
            .content_fields
            .clone()
            .ok_or_else(|| Refusal::ContentField(kind.to_owned()))?;
        if let Some((name, _)) = given.iter().find(|(name, _)| names.contains(name)) {
            return Err(Refusal::ReadOnly(name.clone()));
        }
        let mut all = given.to_vec();
        all.push((names[0].clone(), measured.size().to_string()));
        all.push((names[1].clone(), measured.digest().to_string()));
        all.push((names[2].clone(), measured.media_type().to_owned()));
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
                .remove(measured.digest().as_bytes());
        }
        Ok(made)
    }

    pub(crate) fn wired(&self) -> Result<Wired, Refusal> {
        self.content
            .wired
            .clone()
            .ok_or(Refusal::ContentUnavailable)
    }
}
