//! `replace_content`: the bytes of a record that holds content are replaced in ONE compare-and-set on the record, and the digest the caller read is
//! part of the compare.
//!
//! The new bytes are stored first (measured by this host, never by the caller; nothing is bound yet). Then the record is changed by the one
//! update path: the revision the caller saw is the compare of that write, so any change between the check of the digest and the write (another
//! replace, a rename, a trash) moves the revision and the write is refused with `changed`, nothing changed. The three measured fields
//! (size, digest, media type) are written by the host from the measurement; a caller never names them. One change in the feed of the record, a
//! new revision that a watcher sees. The replace is FINAL for the old bytes: once no record holds the old digest they are released, so no word may
//! restore the old digest (no revert word of content exists; one that is built later must answer `content-missing` for bytes that are gone). A replace of a record that is in the trash is refused (`record-unseen`).
//!
//! Pattern: Compare-and-set over the one update path (`update_trusted`), content addressed bytes behind the content port.

use std::io::Read;

use fs_core_door_client::WriteGrant;
use fs_core_value::{Digest, ObjectId};

use crate::{Created, ObjectHost, Refusal, caller};

impl ObjectHost {
    /// Replaces the content of the record `id` of `kind` with the bytes of `source`, as the owner (a person or a run of a person), when the
    /// record still has the revision `expect_revision` AND holds the content with the digest `expect_digest` (what the caller read).
    ///
    /// # Errors
    /// [`Refusal::RecordUnseen`] (absent, trashed or not the caller's), [`Refusal::ContentField`] (a kind without content fields),
    /// [`Refusal::Changed`] (the revision or the digest moved), [`Refusal::ContentTooLarge`], [`Refusal::ContentUnavailable`] and the
    /// refusals of `update`. Bytes stored for a refused replace stay unbound (the seam collects them).
    #[allow(clippy::too_many_arguments)]
    pub async fn replace_content<R: Read + Send + 'static>(
        &self,
        kind: &str,
        id: ObjectId,
        expect_revision: u64,
        expect_digest: &Digest,
        source: R,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let spec = self.kind(kind)?;
        let actor = spec.writer(grant.call())?;
        let names = spec
            .content_fields
            .clone()
            .ok_or_else(|| Refusal::ContentField(kind.to_owned()))?;
        // The record first: nothing is stored for a record the caller does not own or sees in the trash.
        let current = self.get(kind, id, grant.call()).await?;
        if current.revision != expect_revision {
            return Err(Refusal::Changed);
        }
        let held = current
            .values
            .iter()
            .find(|(name, _)| *name == names[1])
            .and_then(|(_, text)| Digest::parse(text).ok());
        if held.as_ref() != Some(expect_digest) {
            return Err(Refusal::Changed);
        }
        let wired = self.wired()?;
        let measured =
            tokio::task::spawn_blocking(move || crate::content_measure::stream_in(&wired, source))
                .await
                .map_err(|_| Refusal::ContentUnavailable)??;
        let given = vec![
            (names[0].clone(), measured.size().to_string()),
            (names[1].clone(), measured.digest().to_string()),
            (names[2].clone(), measured.media_type().to_owned()),
        ];
        let extra = crate::extra::Extra {
            stamp: caller::stamp_of(grant.call()),
            ..crate::extra::Extra::default()
        };
        // The revision the caller saw is the compare of this write: it holds only if nothing changed since the digest was read above.
        let made = self
            .update_trusted(
                kind,
                id,
                expect_revision,
                &given,
                &actor,
                now,
                &names,
                extra,
            )
            .await?;
        if let Some(wired) = &self.content.wired {
            wired
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(measured.digest().as_bytes());
        }
        // The old bytes go when no record holds them any more (the replaced revision is a record row no more).
        let _ = self.release_content(expect_digest).await;
        Ok(made)
    }
}
