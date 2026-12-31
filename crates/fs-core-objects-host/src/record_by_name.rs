//! `record_by_name`: ONE live record of a kind found by its name (the title column), with the sight of `get`, parts included.
//!
//! A layered kind answers with the winning entry of the slot (`layer_get`); any other kind has at most one live record of a name the asker
//! sees, two are refused (`name-ambiguous`), never the newest. Absent, trashed, of another kind and not seen are ONE answer.
//!
//! Pattern: Read through the one sight renderer ([`crate::sight::Seen`]).

use fs_core_objects_store::codec::{get_id, text};
use fs_door_client::Verified;

use crate::host::RecordRow;
use crate::{ObjectHost, Refusal, caller};

impl ObjectHost {
    /// The record of `kind` named `name` that the person of `call` may see.
    ///
    /// # Errors
    /// `record-unseen` (absent, trashed, another kind or not seen), `name-ambiguous` (two records of a plain kind share the name),
    /// `word-not-offered` when the kind offers no `get`.
    pub async fn record_by_name(
        &self,
        kind: &str,
        name: &str,
        call: &Verified,
    ) -> Result<RecordRow, Refusal> {
        let spec = self.kind(kind)?;
        spec.offers("get")?;
        if spec.layered.is_some() {
            let found = self.layer_get(kind, name, call).await?;
            return self.get(kind, found.entry.id, call).await;
        }
        let person = caller::person_or_run(call)?;
        let (clause, values) = crate::sight::Seen::of_kind(&spec, &person, self.now_ms()).clause();
        let ids = {
            let c = self.store.read().await;
            let sql = format!(
                "SELECT o.id FROM objects o WHERE o.type = ? AND o.name = ? AND o.deleted IS NULL{clause} ORDER BY o.id LIMIT 2"
            );
            let mut params = vec![text(&spec.kind), text(name)];
            params.extend(values);
            let mut ids = Vec::new();
            for row in c.query(&sql, params).await? {
                ids.push(get_id(&row, 0)?);
            }
            ids
        };
        match ids.as_slice() {
            [id] => self.get(kind, *id, call).await,
            [] => Err(Refusal::RecordUnseen),
            _ => Err(Refusal::NameAmbiguous),
        }
    }
}
