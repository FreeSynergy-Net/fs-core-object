//! The reads of a layered kind: per slot the ONE entry of the highest layer the asker may resolve (own over installation over
//! shipped), whole, never a field merge. The resolution is part of the SAME query as the sight: a row is kept when no row of the same
//! slot, a higher layer, the asker's sight and not in the trash covers it, so there is no filter after the query and a page boundary
//! inside many slots gives each slot once.
//!
//! Resolution takes the asker's OWN entry only (`holder` is the asker): another person's own entry, seen or not, never shadows.
//!
//! Pattern: Specification as a query (the precedence is a condition of the SQL), with Keyset paging on (sort key, id).

use fs_core_objects_store::codec::{get_id, get_int, get_text, id_text, id_value, text};
use fs_core_objects_store::read::Cursor;
use fs_core_value::{ObjectId, PersonRef};
use fs_door_client::Verified;
use turso::Value;

use crate::kind_data::KindData;
use crate::layer::LayerSpec;
use crate::sight::Seen;
use crate::{ObjectHost, Refusal, caller};

/// An entry a resolved answer names below the winner: where it is and which version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerRef {
    /// The layer word (`shipped`, `installation`, `own`).
    pub layer: String,
    /// The entry.
    pub id: ObjectId,
    /// Its revision.
    pub revision: u64,
}

/// The resolved entry of a slot: the winner, the lower entries it covers, and whether a copy's original is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// The winning entry.
    pub entry: LayerRef,
    /// The slot (the name of the entry).
    pub slot: String,
    /// The entries of lower layers the asker may resolve, highest first.
    pub covers: Vec<LayerRef>,
    /// The entry is an own copy whose `base` is not stored any more (the package was removed and its entries destroyed): it still wins
    /// and stays the person's own.
    pub base_gone: bool,
    /// The entry is an own copy whose `base` is in the trash (restorable, so not gone): the module may say so apart from `base_gone`.
    pub base_trashed: bool,
}

/// A page of resolved slots in name order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPage {
    /// The slots.
    pub slots: Vec<Resolved>,
    /// Where the next page starts; `None` = the end.
    pub next: Option<Cursor>,
}

const RANK: &str = "CASE {a}.layer WHEN 'shipped' THEN 1 WHEN 'installation' THEN 2 ELSE 3 END";

/// The condition that an entry on the typed table aliased `t` over the envelope aliased `o` may be resolved by `asker`: shipped and
/// installation entries by every person, own entries only the asker's own (and seen).
pub(crate) fn eligible(
    spec: &KindData,
    l: &LayerSpec,
    asker: &PersonRef,
    t: &str,
    o: &str,
    now: i64,
) -> (String, Vec<Value>) {
    let (seen, mut values) = Seen::of_kind(spec, asker, now).clause_on(o);
    let sql = format!(
        "({t}.{layer} IN ('shipped','installation') OR ({t}.{layer} = 'own' AND {t}.{holder} = ?{seen}))",
        layer = l.layer,
        holder = l.holder
    );
    values.insert(0, text(&asker.id.canonical()));
    (sql, values)
}

impl ObjectHost {
    /// The kind and its layer spec, or `not-layered` (the kind is no shelf).
    pub(crate) fn layered_kind(
        &self,
        kind: &str,
    ) -> Result<(std::sync::Arc<KindData>, LayerSpec), Refusal> {
        let spec = self.kind(kind)?;
        let l = spec
            .layered
            .clone()
            .ok_or_else(|| Refusal::NotLayered(kind.to_owned()))?;
        Ok((spec, l))
    }

    /// One page of the resolved slots of `kind` for the asker of `call`, in name order, `limit` at most, after `after`.
    pub async fn layer_list(
        &self,
        kind: &str,
        after: Option<&Cursor>,
        limit: usize,
        call: &Verified,
    ) -> Result<ResolvedPage, Refusal> {
        let (spec, l) = self.layered_kind(kind)?;
        spec.offers("list")?;
        let asker = caller::person(call)?;
        let n = limit.clamp(1, self.limits.max_page);
        let (outer, mut params) = eligible(&spec, &l, &asker, "t", "o", self.now_ms());
        let (inner, inner_values) = eligible(&spec, &l, &asker, "t2", "o2", self.now_ms());
        let rank = |a: &str| RANK.replace("{a}", a);
        let mut sql = format!(
            "SELECT o.id, o.name_sort, t.{title} FROM objects o JOIN {table} t ON t.object = o.id \
             WHERE o.type = ? AND o.deleted IS NULL AND {outer} AND NOT EXISTS (\
               SELECT 1 FROM objects o2 JOIN {table} t2 ON t2.object = o2.id \
               WHERE o2.type = ? AND o2.deleted IS NULL AND t2.{title} = t.{title} AND {r2} > {r1} AND {inner})",
            title = spec.title,
            table = spec.table.name,
            r1 = rank("t"),
            r2 = rank("t2"),
        );
        params.insert(0, text(&spec.kind));
        params.push(text(&spec.kind));
        params.extend(inner_values);
        if let Some(c) = after {
            let bytes = c.to_bytes();
            let at = String::from_utf8_lossy(&bytes).into_owned();
            let (id, sort) = at.split_once('/').ok_or(Refusal::Unavailable)?;
            sql.push_str(" AND (o.name_sort > ? OR (o.name_sort = ? AND o.id > ?))");
            let id = fs_core_objects_store::codec::parse_id(id).ok_or(Refusal::Unavailable)?;
            params.extend([text(sort), text(sort), id_value(id)]);
        }
        sql.push_str(" ORDER BY o.name_sort, o.id LIMIT ?");
        params.push(Value::Integer(i64::try_from(n + 1).unwrap_or(i64::MAX)));
        let rows = self.store.read().await.query(&sql, params).await?;
        let mut slots = Vec::new();
        let mut last = None;
        for (i, r) in rows.iter().enumerate() {
            if i == n {
                break;
            }
            let (id, sort) = (get_id(r, 0)?, get_text(r, 1)?);
            last = Some((id, sort));
            let slot = get_text(r, 2)?;
            // A slot that vanished between the page query and its resolution (a trash in between) is left out, not an error.
            if let Some(resolved) = self.resolve_slot(&spec, &l, &asker, &slot).await? {
                slots.push(resolved);
            }
        }
        let next = if rows.len() > n {
            last.and_then(|(id, sort)| {
                Cursor::from_bytes(format!("{}/{sort}", id_text(id)).as_bytes())
            })
        } else {
            None
        };
        Ok(ResolvedPage { slots, next })
    }

    /// The resolved entry of one slot, or `record-unseen` (an unseen slot answers exactly like a missing one).
    pub async fn layer_get(
        &self,
        kind: &str,
        slot: &str,
        call: &Verified,
    ) -> Result<Resolved, Refusal> {
        let (spec, l) = self.layered_kind(kind)?;
        spec.offers("list")?;
        let asker = caller::person(call)?;
        self.resolve_slot(&spec, &l, &asker, slot)
            .await?
            .ok_or(Refusal::RecordUnseen)
    }

    /// Every entry of the slot the asker may resolve, in precedence order (highest first): the "where does this come from" view.
    pub async fn layer_entries(
        &self,
        kind: &str,
        slot: &str,
        call: &Verified,
    ) -> Result<Vec<LayerRef>, Refusal> {
        let (spec, l) = self.layered_kind(kind)?;
        spec.offers("list")?;
        let asker = caller::person(call)?;
        Ok(self
            .slot_entries(&spec, &l, &asker, slot)
            .await?
            .into_iter()
            .map(|(entry, _)| entry)
            .collect())
    }

    /// The winner of a slot and the entries it covers; `None` when the asker may resolve no entry of the slot.
    async fn resolve_slot(
        &self,
        spec: &KindData,
        l: &LayerSpec,
        asker: &PersonRef,
        slot: &str,
    ) -> Result<Option<Resolved>, Refusal> {
        let mut all = self.slot_entries(spec, l, asker, slot).await?.into_iter();
        let Some((entry, base)) = all.next() else {
            return Ok(None);
        };
        let (base_gone, base_trashed) = match base {
            Some(b) if entry.layer == "own" => match self.entry_state(spec, &b).await? {
                None => (true, false),
                Some(trashed) => (false, trashed),
            },
            _ => (false, false),
        };
        Ok(Some(Resolved {
            entry,
            slot: slot.to_owned(),
            covers: all.map(|(e, _)| e).collect(),
            base_gone,
            base_trashed,
        }))
    }

    /// The live entries of `slot` the asker may resolve, highest layer first, each with its `base`.
    async fn slot_entries(
        &self,
        spec: &KindData,
        l: &LayerSpec,
        asker: &PersonRef,
        slot: &str,
    ) -> Result<Vec<(LayerRef, Option<String>)>, Refusal> {
        let (cond, values) = eligible(spec, l, asker, "t", "o", self.now_ms());
        let sql = format!(
            "SELECT o.id, t.{layer}, o.rev, t.{base} FROM objects o JOIN {table} t ON t.object = o.id \
             WHERE o.type = ? AND o.deleted IS NULL AND t.{title} = ? AND {cond} ORDER BY {rank} DESC",
            layer = l.layer,
            base = l.base,
            table = spec.table.name,
            title = spec.title,
            rank = RANK.replace("{a}", "t"),
        );
        let mut params = vec![text(&spec.kind), text(slot)];
        params.extend(values);
        let rows = self.store.read().await.query(&sql, params).await?;
        rows.iter()
            .map(|r| {
                let base = match r.get(3) {
                    Some(Value::Text(t)) => Some(t.clone()),
                    _ => None,
                };
                Ok((
                    LayerRef {
                        layer: get_text(r, 1)?,
                        id: get_id(r, 0)?,
                        revision: u64::try_from(get_int(r, 2)?)
                            .map_err(|_| Refusal::Unavailable)?,
                    },
                    base,
                ))
            })
            .collect()
    }

    /// The state of the entry named by `id_text_value`: `None` when no such entry is stored, else whether it is in the trash.
    async fn entry_state(
        &self,
        spec: &KindData,
        id_text_value: &str,
    ) -> Result<Option<bool>, Refusal> {
        let c = self.store.read().await;
        let rows = c
            .query(
                "SELECT deleted IS NOT NULL FROM objects WHERE id = ? AND type = ?",
                vec![text(id_text_value), text(&spec.kind)],
            )
            .await?;
        rows.first().map(|r| Ok(get_int(r, 0)? != 0)).transpose()
    }
}
