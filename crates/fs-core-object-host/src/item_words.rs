//! The writing words of the container protocol on owned parts: `item.put`, `item.move`, `item.remove`.
//!
//! Each word reads the container's revision and the part rows in ONE locked read, checks the etag the caller handed in against that read,
//! builds ONE unit (the row, a respread of the keys when none fits, the log) and writes it under the revision it read. A racing writer makes
//! the write answer `changed`; the word then retries, a bounded number of times (data), but only while the part still has the caller's etag.
//!
//! Pattern: Unit of work over the store (the same spine as `update`); one small plan per word.

use fs_core_door_client::WriteGrant;
use fs_core_value::{ObjectId, PersonRef};
use fs_object::{OrderKey, Place};
use fs_objects::log::Kind;
use fs_objects::{Need, Put, Stamp, Unit, put_and_log};

use crate::change_rows::{RECORD, record};
use crate::item_plans::{Act, Ctx};
use crate::items::{Item, Loaded, etag, id_of, item_of, part_of};
use crate::kind_data::KindData;
use crate::parts::{PartSpec, column};
use crate::{ObjectHost, Refusal, caller};

/// The given fields of an item word, checked against the part: a column of the part, not a host column, not read-only, not a reference.
fn checked_fields(
    spec: &KindData,
    part: &PartSpec,
    given: &[(String, String)],
) -> Result<Vec<(&'static str, String)>, Refusal> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    for (name, typed) in given {
        let unknown = || Refusal::UnknownField(name.clone());
        let c = column(part.table, name).ok_or_else(unknown)?;
        if spec.read_only.contains(&format!("{}-*-{name}", part.name)) {
            return Err(Refusal::ReadOnly(name.clone()));
        }
        if matches!(c.logical, fs_objects::Logical::Ref) {
            return Err(Refusal::FieldTypeUnsupported(name.clone()));
        }
        if out.iter().any(|(n, _)| *n == c.name) {
            return Err(unknown());
        }
        out.push((c.name, typed.clone()));
    }
    Ok(out)
}

/// Whether a `changed` may come from the container's revision alone: the part the caller names still has the caller's etag in what was read.
fn only_the_container_moved(act: &Act, loaded: &Loaded, part: &PartSpec) -> bool {
    let (id, tag) = match act {
        Act::Put(Some((i, e)), _) | Act::Move(i, e, _) | Act::Remove(i, e) => (*i, e),
        Act::Put(None, _) => return true,
    };
    loaded
        .rows
        .iter()
        .any(|r| id_of(part, r).is_ok_and(|x| x == id) && etag(part, r) == *tag)
}

impl ObjectHost {
    /// Creates a part of `container` (`item = None`, placed by `place`) or replaces the named fields of an existing part (`item = Some((id,
    /// etag))`), as the person of `grant`. Returns the part as it is now.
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
        let actor = caller::person(grant.call())?;
        let part = part_of(&spec, part)?;
        let given = checked_fields(&spec, &part, given)?;
        let mut tries = 0;
        loop {
            let loaded = self.load(&spec, &part, container, &actor, false).await?;
            let ctx = Ctx {
                part: &part,
                container,
                loaded: &loaded,
                given: &given,
                now,
            };
            match self.item_attempt(&spec, &ctx, act, &actor).await {
                Err(Refusal::Changed)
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
    ) -> Result<Item, Refusal> {
        let plan = match act {
            Act::Put(None, place) => ctx.create(*place)?,
            Act::Put(Some((id, tag)), _) => ctx.replace(*id, tag)?,
            Act::Move(id, tag, place) => ctx.reorder(*id, tag, *place)?,
            Act::Remove(id, tag) => ctx.remove(*id, tag)?,
        };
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
            stamp: Stamp::default(),
            requires: vec![record(spec, ctx.container, Need::Live, actor)],
            removes: plan.gone,
        };
        put_and_log(&self.store, &unit).await.map_err(|e| match e {
            fs_objects::Error::Required { field } if field == RECORD => Refusal::RecordUnseen,
            fs_objects::Error::Required { field } => Refusal::ReferenceUnseen(field),
            fs_objects::Error::NotFound(_) => Refusal::RecordUnseen,
            fs_objects::Error::Changed { .. } => Refusal::Changed,
            other => other.into(),
        })?;
        if matches!(act, Act::Remove(..)) {
            return Ok(Item {
                id: plan.target,
                key: OrderKey::first(),
                etag: String::new(),
                values: Vec::new(),
            });
        }
        // The part as it is now.
        let fresh = self
            .load(spec, ctx.part, ctx.container, actor, false)
            .await?;
        let row = fresh
            .rows
            .iter()
            .find(|r| id_of(ctx.part, r).is_ok_and(|x| x == plan.target))
            .ok_or(Refusal::ItemUnseen)?;
        item_of(ctx.part, row)
    }
}
