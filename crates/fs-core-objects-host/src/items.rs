//! The container protocol on OWNED PARTS: the words `items`, `item.put`, `item.move` and `item.remove` over the part tables of a kind.
//!
//! A part has no life and no revision of its own and dies with its container, so: reading needs the container to be seen, every write needs
//! write on the CONTAINER (here: its owner), a part is compared by an ETAG, a digest of the full canonical bytes of its row (position and
//! every field), and a part never leaves its container (a move is a reorder inside the one container; there is no target container).
//!
//! The etag and the container's revision are read in ONE locked read; the unit then writes under that revision, so a racing writer makes the
//! write answer `changed`, and the word retries a bounded number of times (the bound is [`crate::Limits::max_retries`]) only while the part
//! still has the etag the caller handed in. Order keys are fractional text keys ([`OrderKey`]) in the `rank` column; a move writes ONE row.
//!
//! A page cursor is bound to its container: it holds the container, the order key and the part id, and a cursor handed to another container
//! is refused (`cursor-invalid`); every read of a container needs the caller's sight of THAT container first as well.
//!
//! Pattern: Unit of work over the store (the same spine as `update`), keyset paging by (order key, id).

use fs_core_objects::{OrderKey, Page, PageCursor, PageLimit};
use fs_core_objects_store::codec::{get_int, id_value, text};
use fs_core_value::{ObjectId, Revision};
use fs_door_client::Verified;
use sha2::{Digest, Sha256};
use turso::Value;

use crate::change_rows::{all_columns, rank_of};
use crate::host::kebab;
use crate::kind_data::KindData;
use crate::parts::PartSpec;
use crate::{ObjectHost, Refusal, caller, fields};

/// One part of a container as the words show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The id of the part row.
    pub id: ObjectId,
    /// Where it sits among its neighbours.
    pub key: OrderKey,
    /// The digest of the full row; hand it back to change, move or remove this part.
    pub etag: String,
    /// The digest of the row without its position: hand it back to change the part's fields (a move of the order keys does not make it
    /// stale).
    pub content_etag: String,
    /// The part's own fields, by their kebab names, as text.
    pub values: Vec<(String, String)>,
}

/// The state of one container's part rows, read in one locked read.
pub(crate) struct Loaded {
    pub(crate) revision: Revision,
    pub(crate) rows: Vec<Vec<Value>>,
    /// The rows of EVERY part of the container (only when the kind declares part rules), for the rules on the end state.
    pub(crate) all: crate::part_rules::PartRows,
}

pub(crate) fn part_of(spec: &KindData, name: &str) -> Result<PartSpec, Refusal> {
    spec.parts
        .iter()
        .find(|p| p.name == name)
        .cloned()
        .ok_or_else(|| Refusal::PartUnknown(name.to_owned()))
}

pub(crate) fn col(part: &PartSpec, name: &str) -> usize {
    part.table
        .cols
        .iter()
        .position(|c| c.name == name)
        .unwrap_or(usize::MAX)
}

pub(crate) fn key_of(part: &PartSpec, row: &[Value]) -> Result<OrderKey, Refusal> {
    match row.get(rank_of(part)) {
        Some(Value::Text(k)) => Ok(OrderKey::from_stored(k)?),
        _ => Err(Refusal::Unavailable),
    }
}

pub(crate) fn id_of(part: &PartSpec, row: &[Value]) -> Result<ObjectId, Refusal> {
    match row.get(col(part, "id")) {
        Some(Value::Text(t)) => {
            fs_core_objects_store::codec::parse_id(t).ok_or(Refusal::Unavailable)
        }
        _ => Err(Refusal::Unavailable),
    }
}

/// What an etag covers: the whole row (a move and a remove compare this), or the row without its position (a content edit compares this,
/// so a spread or a move of the order keys does not refuse an unrelated text edit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cover {
    /// Every column.
    Full,
    /// Every column except the position.
    Content,
}

/// The digest of the canonical bytes of a row: the covered columns in table order, each with its name, its kind and its length.
pub(crate) fn etag(part: &PartSpec, row: &[Value], cover: Cover) -> String {
    let mut h = Sha256::new();
    for (c, v) in part.table.cols.iter().zip(row) {
        if cover == Cover::Content && matches!(c.name, "position" | "rank") {
            continue;
        }
        h.update((c.name.len() as u64).to_be_bytes());
        h.update(c.name.as_bytes());
        match v {
            Value::Null => h.update([0_u8]),
            Value::Integer(n) => {
                h.update([1_u8]);
                h.update(n.to_be_bytes());
            }
            Value::Real(f) => {
                h.update([2_u8]);
                h.update(f.to_bits().to_be_bytes());
            }
            Value::Text(t) => {
                h.update([3_u8]);
                h.update((t.len() as u64).to_be_bytes());
                h.update(t.as_bytes());
            }
            Value::Blob(b) => {
                h.update([4_u8]);
                h.update((b.len() as u64).to_be_bytes());
                h.update(b);
            }
        }
    }
    h.finalize()
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            use std::fmt::Write;
            let _ = write!(s, "{b:02x}");
            s
        })
}

pub(crate) fn item_of(part: &PartSpec, row: &[Value]) -> Result<Item, Refusal> {
    let values = part
        .table
        .cols
        .iter()
        .zip(row)
        .filter(|(c, _)| !matches!(c.name, "id" | "object" | "position" | "rank"))
        .filter_map(|(c, v)| fields::show_col(c, v).map(|t| (kebab(c.name), t)))
        .collect();
    Ok(Item {
        id: id_of(part, row)?,
        key: key_of(part, row)?,
        etag: etag(part, row, Cover::Full),
        content_etag: etag(part, row, Cover::Content),
        values,
    })
}

impl ObjectHost {
    /// The container's revision and the part rows (ordered by key, then id), read in one locked read. The container must be a live record of
    /// `kind` that `owner_only` or a shared kind allows the caller to see.
    pub(crate) async fn load(
        &self,
        spec: &KindData,
        part: &PartSpec,
        container: ObjectId,
        who: &fs_core_value::PersonRef,
        reading: bool,
    ) -> Result<Loaded, Refusal> {
        if !reading {
            self.layer_guard(spec, container, who).await?;
        }
        let c = self.store.read().await;
        let seen_by = if reading {
            crate::sight::Seen::of_kind(spec, who, self.now_ms())
        } else {
            crate::sight::Seen::own(who)
        };
        let (clause, values) = seen_by.clause();
        let sql = format!(
            "SELECT o.rev FROM objects o WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL{clause}"
        );
        let mut params = vec![id_value(container), text(&spec.kind)];
        params.extend(values);
        let seen = c.query(&sql, params).await?;
        let Some(row) = seen.first() else {
            return Err(Refusal::RecordUnseen);
        };
        let revision = u64::try_from(get_int(row, 0)?)
            .ok()
            .and_then(Revision::from_number)
            .ok_or(Refusal::Unavailable)?;
        let psql = format!(
            "SELECT {} FROM {} WHERE object = ? ORDER BY rank, id",
            all_columns(part.table),
            part.table.name
        );
        let rows = c.query(&psql, vec![id_value(container)]).await?;
        let all = if crate::part_rules::has_rules(spec) {
            crate::part_rules::load(&c, spec, container).await?
        } else {
            Vec::new()
        };
        Ok(Loaded {
            all,
            revision,
            rows: rows
                .iter()
                .map(|r| {
                    (0..part.table.cols.len())
                        .filter_map(|i| r.get(i).cloned())
                        .collect()
                })
                .collect(),
        })
    }

    /// One page of the parts `part` of the record `container`, in order, after `after`.
    ///
    /// # Errors
    /// `record-unseen` for a container the caller may not see, `part-unknown`, and the refusals of the cursor.
    pub async fn items(
        &self,
        kind: &str,
        container: ObjectId,
        part: &str,
        call: &Verified,
        after: Option<&PageCursor>,
        limit: PageLimit,
    ) -> Result<Page<Item>, Refusal> {
        let spec = self.kind(kind)?;
        spec.offers("items")?;
        let who = caller::person_or_run(call)?;
        let part = part_of(&spec, part)?;
        if after.is_some_and(|a| a.container() != container) {
            return Err(fs_core_objects::ContainerError::BadCursor.into());
        }
        let loaded = self.load(&spec, &part, container, &who, true).await?;
        let cap = limit.get().min(self.limits.max_page.max(1));
        let mut items = Vec::new();
        let mut more = false;
        for row in &loaded.rows {
            let (key, id) = (key_of(&part, row)?, id_of(&part, row)?);
            if after.is_some_and(|a| (&key, id) <= (a.key(), a.id())) {
                continue;
            }
            if items.len() == cap {
                more = true;
                break;
            }
            items.push(item_of(&part, row)?);
        }
        let next = if more {
            items
                .last()
                .map(|i| PageCursor::after(container, i.key.clone(), i.id))
        } else {
            None
        };
        Ok(Page { items, next })
    }
}
