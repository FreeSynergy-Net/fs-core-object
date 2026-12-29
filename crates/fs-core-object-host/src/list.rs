//! `list` and `list_owned`: the pages of records of one kind, through the one sight renderer ([`crate::sight::Seen`]); `list_owned` is the read word
//! of the person-wide export, narrowed to the owner.
//!
//! Pattern: Read through one renderer, two sights.

use fs_core_door_client::Verified;
use fs_objects::read::Cursor;

use crate::host::{RecordRow, RecordsPage};
use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal, caller, parts};
use fs_core_value::PersonRef;
use turso::Value;

impl ObjectHost {
    /// The live records of `kind` that the person of `call` owns, in name order, `limit` at most, after `after`.
    pub async fn list(
        &self,
        kind: &str,
        call: &Verified,
        after: Option<&Cursor>,
        limit: usize,
    ) -> Result<RecordsPage, Refusal> {
        let spec = self.kind(kind)?;
        spec.offers("list")?;
        let person = spec.reader(call)?;
        let seen = crate::sight::Seen::of_kind(&spec, &person).clause();
        self.page_of(&spec, &person, seen, after, limit).await
    }

    /// One page of the records that match `seen`, each with its parts and its links resolved for `person`.
    pub(crate) async fn page_of(
        &self,
        spec: &KindData,
        person: &PersonRef,
        seen: (String, Vec<Value>),
        after: Option<&Cursor>,
        limit: usize,
    ) -> Result<RecordsPage, Refusal> {
        let c = self.store.read().await;
        let page = fs_objects::read::list_where(&c, &spec.kind, seen, after, limit).await?;
        let mut records = Vec::with_capacity(page.items.len());
        for item in page.items {
            let mut values = parts::shown(&c, spec.table, "", &item.id).await?;
            for part in &spec.parts {
                let rows = parts::shown_parts(&c, part, &item.id).await?;
                values.extend(rows);
            }
            self.resolve_links(&c, spec, person, &mut values).await?;
            records.push(RecordRow {
                id: item.id,
                name: item.name,
                revision: item.revision,
                values,
            });
        }
        Ok(RecordsPage {
            records,
            next: page.next,
        })
    }

    /// The live records of `kind` that the person of `call` owns, in name order, `limit` at most, after `after`: a kind that shares its
    /// records lists only the caller's own here (what others made and the caller may see is not theirs to export). A person or a run that a
    /// person started (the export is a workflow of the person's own, reading only their own data): an AI seat, a run an AI or a machine
    /// started, a machine and a delegated stamp are refused, whatever the ceiling of the kind.  Every kind whose records carry an owner is exportable by its owner: the export is the person's own right, so it does not hang on the word sets of the kind.
    ///
    /// # Errors
    /// [`Refusal::UnknownKind`], and [`Refusal::ActorNotPerson`] /
    /// [`Refusal::DelegatedNotServed`] for a call that is not a person's own hand.
    pub async fn list_owned(
        &self,
        kind: &str,
        call: &Verified,
        after: Option<&Cursor>,
        limit: usize,
    ) -> Result<RecordsPage, Refusal> {
        let spec = self.kind(kind)?;
        let person = caller::person_or_run(call)?;
        let seen = crate::sight::Seen::own(&person).clause();
        self.page_of(&spec, &person, seen, after, limit).await
    }
}
