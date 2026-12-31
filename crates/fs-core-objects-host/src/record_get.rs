//! `get`: ONE record of a kind, with the sight of `list`.
//!
//! Pattern: Read through the one sight renderer ([`crate::sight::Seen`]).

use fs_core_objects_store::codec::id_value;
use fs_core_value::ObjectId;
use fs_door_client::Verified;

use crate::host::RecordRow;
use crate::{ObjectHost, Refusal, caller, parts};

impl ObjectHost {
    /// The one live record `id` of `kind` that the person of `call` may see (the sight of `list`); absent, trashed, of another kind and
    /// not seen are ONE answer, `record-unseen`.
    pub async fn get(
        &self,
        kind: &str,
        id: ObjectId,
        call: &Verified,
    ) -> Result<RecordRow, Refusal> {
        let spec = self.kind(kind)?;
        spec.offers("get")?;
        let person = caller::person_or_run(call)?;
        let (clause, values) = crate::sight::Seen::of_kind(&spec, &person, self.now_ms()).clause();
        let c = self.store.read().await;
        let sql = format!(
            "SELECT o.name, o.rev FROM objects o WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL{clause}"
        );
        let mut params = vec![id_value(id), fs_core_objects_store::codec::text(&spec.kind)];
        params.extend(values);
        let found = c.query(&sql, params).await?;
        let row = found.first().ok_or(Refusal::RecordUnseen)?;
        let name = fs_core_objects_store::codec::get_text(row, 0)?;
        let revision = u64::try_from(fs_core_objects_store::codec::get_int(row, 1)?)
            .map_err(|_| Refusal::Unavailable)?;
        let mut values = parts::shown(&c, spec.table, "", &id).await?;
        for part in &spec.parts {
            values.extend(parts::shown_parts(&c, part, &id).await?);
        }
        self.resolve_links(&c, &spec, &person, &mut values).await?;
        // The live fields: asked AFTER the sight check above (an unseen record never reaches a source), in field-name order. A refusal state
        // is the read's error: the stored part is never answered alone as if complete, and no stale value is shown.
        // The store guard is dropped first, and every source is asked off the async threads within a deadline, with its text bounded.
        drop(c);
        for (field, source) in self.live.of_kind(&spec.kind) {
            values.push((
                field,
                crate::live_fields::ask(source)
                    .await
                    .map_err(Refusal::Live)?,
            ));
        }
        Ok(RecordRow {
            id,
            name,
            revision,
            values,
        })
    }
}
