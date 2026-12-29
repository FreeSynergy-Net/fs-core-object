//! Where an item goes: a new order key between the neighbours of one container. A key never changes a neighbour, so no spread exists.
//!
//! Pattern: Pure function over the ordered rows of one container (no store).

use fs_core_objects::{ContainerError, OrderKey, Place};
use fs_core_value::ObjectId;
use turso::Value;

use crate::Refusal;
use crate::items::{id_of, key_of};
use crate::parts::PartSpec;

/// A new key for a part placed `place` among the other rows (the moving part, when there is one, is not among them).
pub(crate) fn placed(
    part: &PartSpec,
    rows: &[Vec<Value>],
    moving: Option<ObjectId>,
    place: Place,
) -> Result<OrderKey, Refusal> {
    let mut others: Vec<(ObjectId, OrderKey)> = rows
        .iter()
        .map(|r| Ok((id_of(part, r)?, key_of(part, r)?)))
        .collect::<Result<Vec<_>, Refusal>>()?
        .into_iter()
        .filter(|(id, _)| Some(*id) != moving)
        .collect();
    // A batch pushes its new rows at the end of the working copy: the neighbours are read in key order, not in row order.
    others.sort_by(|a, b| (&a.1, a.0).cmp(&(&b.1, b.0)));
    let at = match place {
        Place::First => 0,
        Place::Last => others.len(),
        Place::After(id) => others
            .iter()
            .position(|(o, _)| *o == id)
            .map(|i| i + 1)
            .ok_or(Refusal::ItemUnseen)?,
        _ => return Err(Refusal::Container(ContainerError::BadPlace)),
    };
    let low = at
        .checked_sub(1)
        .and_then(|i| others.get(i))
        .map(|(_, k)| k);
    let high = others.get(at).map(|(_, k)| k);
    Ok(OrderKey::between(low, high)?)
}

impl From<ContainerError> for Refusal {
    fn from(e: ContainerError) -> Self {
        Self::Container(e)
    }
}

/// Whether the store refused a write because two parts of one container took the same order key (the unique index on the key).
pub(crate) fn is_rank_clash(e: &fs_core_objects_store::Error) -> bool {
    matches!(e, fs_core_objects_store::Error::Invalid(problems) if problems.iter().any(|p| {
        let reason = p.reason.to_lowercase();
        p.field == "store" && reason.contains("unique") && reason.contains("rank")
    }))
}
