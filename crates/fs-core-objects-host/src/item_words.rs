//! The writing words of the container protocol on owned parts: `item.put`, `item.move`, `item.remove`.
//!
//! Each word reads the container's revision and the part rows in ONE locked read, checks the etag the caller handed in against that read,
//! builds ONE unit (the row, a respread of the keys when none fits, the log) and writes it under the revision it read. A racing writer makes
//! the write answer `changed`; the word then retries, a bounded number of times (data), but only while the part still has the caller's etag.
//!
//! Pattern: Unit of work over the store (the same spine as `update`); one small plan per word.

use fs_core_objects::{OrderKey, Place};
use fs_core_objects_store::log::Kind;
use fs_core_objects_store::{Need, Put, Unit, put_and_log};
use fs_core_value::{ObjectId, PersonRef};
use fs_door_client::WriteGrant;

use crate::change_rows::{RECORD, record};
use crate::host::kebab;
use crate::item_place::is_rank_clash;
use crate::item_plans::{Act, Ctx};
use crate::items::{Cover, Item, Loaded, etag, id_of, item_of, part_of};
use crate::kind_data::KindData;
use crate::parts::{PartSpec, column};
use crate::{ObjectHost, Refusal, caller};

/// The given fields of an item word, checked against the part: a column of the part, not a host column, not read-only (a reference is
/// allowed and checked inside the unit).
pub(crate) fn checked_fields(
    spec: &KindData,
    part: &PartSpec,
    given: &[(String, String)],
    trusted: &[String],
) -> Result<Vec<(&'static str, String)>, Refusal> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    for (name, typed) in given {
        let unknown = || Refusal::UnknownField(name.clone());
        let c = column(part.table, name).ok_or_else(unknown)?;
        let generic = format!("{}-*-{name}", part.name);
        if spec.read_only.contains(&generic) && !trusted.contains(&generic) {
            return Err(Refusal::ReadOnly(name.clone()));
        }
        spec.check_name(&format!("{}-*-{}", part.name, kebab(c.name)), name, typed)?;
        if out.iter().any(|(n, _)| *n == c.name) {
            return Err(unknown());
        }
        out.push((c.name, typed.clone()));
    }
    Ok(out)
}

/// Whether a `changed` may come from the container's revision alone: the part the caller names still has the caller's etag in what was read.
fn only_the_container_moved(act: &Act, loaded: &Loaded, part: &PartSpec) -> bool {
    let (id, tag, cover) = match act {
        Act::Put(Some((i, e)), _) => (*i, e, Cover::Content),
        Act::Move(i, e, _) | Act::Remove(i, e) => (*i, e, Cover::Full),
        Act::Put(None, _) => return true,
    };
    loaded
        .rows
        .iter()
        .any(|r| id_of(part, r).is_ok_and(|x| x == id) && etag(part, r, cover) == *tag)
}

impl ObjectHost {
    /// Creates a part of `container` (`item = None`, placed by `place`) or replaces the named fields of an existing part (`item = Some((id,
    /// content_etag))`, the `content_etag` of the part as read: the one for field edits, which a move does not make stale, `place` must then be `Place::Last`: a replace keeps the part where it is, `place-invalid` otherwise), as the person of
    /// `grant`. Returns the part as it is now.
    ///
    /// The etag covers every column of the row. A spread of the container's order keys (when none fits) changes the etag of EVERY part of
    /// the container, so an unrelated insert can make an old etag stale: on `changed`, read the part again and try again.
    ///
    /// # Errors
    /// `record-unseen`, `part-unknown`, `part-full`, `item-unseen`, `changed` (the etag is not the part's), `field-unknown`,
    /// `field-read-only`, `field-missing`, `value-invalid`, and the refusals of an order key.
    #[allow(clippy::too_many_arguments)]
    pub async fn item_put(
        &self,
        kind: &str,
        container: ObjectId,
        part: &str,
        item: Option<(ObjectId, &str)>,
        place: Place,
        given: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Item, Refusal> {
        // A replace keeps the part where it is: a place other than `Last` would be ignored without a word, so it is refused.
        if item.is_some() && place != Place::Last {
            return Err(Refusal::Container(
                fs_core_objects::ContainerError::BadPlace,
            ));
        }
        let act = Act::Put(item.map(|(i, e)| (i, e.to_owned())), place);
        self.item_word(kind, container, part, &act, given, grant, now)
            .await
    }

    /// Puts the part `item` (with the etag the caller read) at `place` inside the same container.
    ///
    /// # Errors
    /// As [`ObjectHost::item_put`].
    #[allow(clippy::too_many_arguments)]
    pub async fn item_move(
        &self,
        kind: &str,
        container: ObjectId,
        part: &str,
        item: (ObjectId, &str),
        place: Place,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Item, Refusal> {
        let act = Act::Move(item.0, item.1.to_owned(), place);
        self.item_word(kind, container, part, &act, &[], grant, now)
            .await
    }

    /// Removes the part `item` (with the etag the caller read).
    ///
    /// # Errors
    /// As [`ObjectHost::item_put`].
    pub async fn item_remove(
        &self,
        kind: &str,
        container: ObjectId,
        part: &str,
        item: (ObjectId, &str),
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<(), Refusal> {
        let act = Act::Remove(item.0, item.1.to_owned());
        self.item_word(kind, container, part, &act, &[], grant, now)
            .await
            .map(|_| ())
    }

    #[allow(clippy::too_many_arguments)]
    async fn item_word(
        &self,
        kind: &str,
        container: ObjectId,
        part: &str,
        act: &Act,
        given: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Item, Refusal> {
        let spec = self.kind(kind)?;
        spec.offers("update")?;
        let actor = caller::person_or_run(grant.call())?;
        let part = part_of(&spec, part)?;
        if part.native_only {
            return Err(Refusal::PartNativeOnly(part.name));
        }
        let given = checked_fields(&spec, &part, given, &[])?;
        let stamp = caller::stamp_of(grant.call());
        let mut tries = 0;
        loop {
            let loaded = self.load(&spec, &part, container, &actor, false).await?;
            let ctx = Ctx {
                part: &part,
                container,
                loaded: &loaded,
                given: &given,
                now,
                max_key_len: self.limits.max_key_len,
            };
            match self.item_attempt(&spec, &ctx, act, &actor, &stamp).await {
                Err(Refusal::Changed | Refusal::OrderRaced)
                    if tries < self.limits.max_retries
                        && only_the_container_moved(act, &loaded, &part) =>
                {
                    tries += 1;
                }
                other => return other,
            }
        }
    }

    async fn item_attempt(
        &self,
        spec: &KindData,
        ctx: &Ctx<'_>,
        act: &Act,
        actor: &PersonRef,
        stamp: &fs_core_objects_store::Stamp,
    ) -> Result<Item, Refusal> {
        let plan = match act {
            Act::Put(None, place) => ctx.create(*place)?,
            Act::Put(Some((id, tag)), _) => ctx.replace(*id, tag)?,
            Act::Move(id, tag, place) => ctx.reorder(*id, tag, *place)?,
            Act::Remove(id, tag) => ctx.remove(*id, tag)?,
        };
        // The item to answer is the row THIS unit wrote: what a later writer does cannot turn a committed write into an error.
        let written = plan
            .rows
            .iter()
            .find(|r| id_of(ctx.part, &r.values).is_ok_and(|x| x == plan.target))
            .map(|r| item_of(ctx.part, &r.values))
            .transpose()?;
        crate::part_rules::verify(spec, ctx.loaded.all.clone(), &plan.rows, &plan.gone)?;
        let mut requires = vec![record(spec, ctx.container, Need::Live, actor)];
        requires.extend(self.part_requirements(spec, ctx.part, ctx.given, actor)?);
        let unit = Unit {
            object: ctx.container,
            put: Put::Update {
                expect: ctx.loaded.revision,
                name: None,
            },
            activity: Kind::Update,
            actor,
            now: ctx.now,
            rows: plan.rows,
            changes: plan.changes,
            stamp: stamp.clone(),
            requires,
            readings: Vec::new(),
            removes: plan.gone,
        };
        put_and_log(&self.store, &unit).await.map_err(|e| match e {
            fs_core_objects_store::Error::Required { field } if field == RECORD => {
                Refusal::RecordUnseen
            }
            fs_core_objects_store::Error::Required { field } => Refusal::ReferenceUnseen(field),
            fs_core_objects_store::Error::NotFound(_) => Refusal::RecordUnseen,
            fs_core_objects_store::Error::Changed { .. } => Refusal::Changed,
            other if is_rank_clash(&other) => Refusal::OrderRaced,
            other => other.into(),
        })?;
        if let Some(item) = written {
            return Ok(item);
        }
        // A remove has no row left: the answer names the id only.
        Ok(Item {
            id: plan.target,
            key: OrderKey::first(),
            etag: String::new(),
            content_etag: String::new(),
            values: Vec::new(),
        })
    }
}
