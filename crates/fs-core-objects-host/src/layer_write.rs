//! The writes of a layered kind: who may change an entry of which layer, and `layer_copy` (a new entry of a lower-trust layer made from one
//! the asker sees). A `shipped` entry is changed by nobody through any word; an `installation` entry only by the installation's owner (a
//! host setting); an `own` entry by its owner. The check runs for every generic word that changes or trashes an entry.
//!
//! Pattern: Specification (the rule over layer and actor) with a guard called by every writing word.

use fs_core_objects_store::codec::{get_id, get_int, get_text, id_value, text};
use fs_core_value::{BasicValue, ObjectId, PersonRef};
use fs_door_client::WriteGrant;

use crate::extra::Extra;
use crate::host::Created;
use crate::kind_data::KindData;
use crate::layer::{INSTALLATION_HOLDER, OWN};
use crate::{ObjectHost, Refusal, caller, parts};

/// The layer a copy is made into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyTo {
    /// A person's own entry, held by the person who copies.
    Own,
    /// The installation's entry: only the installation's owner may make it.
    Installation,
}

impl ObjectHost {
    /// The host setting of who owns the installation layer (until groups replace it). Without one nobody writes installation entries.
    #[must_use]
    pub fn with_installation_owner(mut self, owner: &PersonRef) -> Self {
        self.installation_owner = Some(owner.id.canonical());
        self
    }

    /// Refuses a change of the entry `id` of a layered kind that the layer does not allow `actor` (`layer-read-only`); any other kind and
    /// an entry that is not there pass (the word's own checks answer for them).
    pub(crate) async fn layer_guard(
        &self,
        spec: &KindData,
        id: ObjectId,
        actor: &PersonRef,
    ) -> Result<(), Refusal> {
        // A follower is not written while its parent is gone (`follows.rs`).
        self.follower_guard(spec, id, actor).await?;
        let Some(l) = &spec.layered else {
            return Ok(());
        };
        let sql = format!(
            "SELECT t.{} FROM {} t WHERE t.object = ?",
            l.layer, spec.table.name
        );
        let c = self.store.read().await;
        let rows = c.query(&sql, vec![id_value(id)]).await?;
        let Some(row) = rows.first() else {
            return Ok(());
        };
        match get_text(row, 0)?.as_str() {
            OWN => Ok(()),
            "installation" if self.installation_owner.as_deref() == Some(&actor.id.canonical()) => {
                Ok(())
            }
            _ => Err(Refusal::LayerReadOnly),
        }
    }

    /// Copies the entry `from` (one the asker may resolve) into the layer `to`: the same fields and parts, `base` = `from`, `base_revision`
    /// = its revision. A copy into `installation` is the installation owner's; a person has one own entry per slot (`copy-exists`), and
    /// one in the trash blocks the copy (`copy-in-trash`, restore or purge it first; nothing is purged to make room). The trash check is
    /// made before the create: an entry that goes to the trash BETWEEN the check and the create still answers `copy-exists`.
    pub async fn layer_copy(
        &self,
        kind: &str,
        from: ObjectId,
        to: CopyTo,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (spec, l) = self.layered_kind(kind)?;
        let actor = caller::person(grant.call())?;
        if to == CopyTo::Installation
            && self.installation_owner.as_deref() != Some(&actor.id.canonical())
        {
            return Err(Refusal::LayerReadOnly);
        }
        // The source must be an entry the asker resolves (shipped, installation, or their own): else it is as good as absent.
        let src = self.resolvable(&spec, &l, &actor, from).await?;
        let (slot, revision) = src.ok_or(Refusal::RecordUnseen)?;
        let holder = match to {
            CopyTo::Own => actor.id.canonical(),
            CopyTo::Installation => INSTALLATION_HOLDER.to_owned(),
        };
        let layer = match to {
            CopyTo::Own => OWN,
            CopyTo::Installation => "installation",
        };
        if let Some(trashed) = self.trashed_entry(&spec, &l, &slot, layer, &holder).await? {
            return Err(Refusal::CopyInTrash(trashed));
        }
        let mut given = {
            let c = self.store.read().await;
            let mut values = parts::shown(&c, spec.table, "", &from).await?;
            for part in &spec.parts {
                values.extend(parts::shown_parts(&c, part, &from).await?);
            }
            values
        };
        let host_columns = l.trusted();
        given.retain(|(name, _)| !host_columns.contains(name));
        given.extend([
            (crate::host::kebab(&l.layer), layer.to_owned()),
            (crate::host::kebab(&l.holder), holder),
            (crate::host::kebab(&l.base), from.canonical()),
            (crate::host::kebab(&l.base_revision), revision.to_string()),
        ]);
        self.create_trusted(kind, &given, &actor, now, &host_columns, Extra::default())
            .await
            .map_err(|e| crate::layer::copy_exists(e, &spec))
    }

    /// The slot name and revision of the live entry `id` when the asker may resolve it.
    async fn resolvable(
        &self,
        spec: &KindData,
        l: &crate::layer::LayerSpec,
        asker: &PersonRef,
        id: ObjectId,
    ) -> Result<Option<(String, i64)>, Refusal> {
        let (cond, values) = crate::layer_read::eligible(spec, l, asker, "t", "o", self.now_ms());
        let sql = format!(
            "SELECT t.{title}, o.rev FROM objects o JOIN {table} t ON t.object = o.id \
             WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL AND {cond}",
            title = spec.title,
            table = spec.table.name
        );
        let mut params = vec![id_value(id), text(&spec.kind)];
        params.extend(values);
        let rows = self.store.read().await.query(&sql, params).await?;
        rows.first()
            .map(|r| Ok((get_text(r, 0)?, get_int(r, 1)?)))
            .transpose()
    }

    /// The entry of this slot, layer and holder that is in the trash, if any.
    async fn trashed_entry(
        &self,
        spec: &KindData,
        l: &crate::layer::LayerSpec,
        slot: &str,
        layer: &str,
        holder: &str,
    ) -> Result<Option<ObjectId>, Refusal> {
        let sql = format!(
            "SELECT o.id FROM objects o JOIN {table} t ON t.object = o.id \
             WHERE o.type = ? AND o.deleted IS NOT NULL AND t.{title} = ? AND t.{layer} = ? AND t.{holder} = ?",
            table = spec.table.name,
            title = spec.title,
            layer = l.layer,
            holder = l.holder
        );
        let params = vec![text(&spec.kind), text(slot), text(layer), text(holder)];
        let rows = self.store.read().await.query(&sql, params).await?;
        Ok(rows.first().map(|r| get_id(r, 0)).transpose()?)
    }
}
