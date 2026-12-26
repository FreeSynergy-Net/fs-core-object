//! Where an item goes: a new sparse order key among the neighbours of one container, and the spread of the container's keys when none fits.
//!
//! Pattern: Pure function over the ordered rows of one container (no store).

use fs_core_value::ObjectId;
use fs_object::{ContainerError, OrderKey, Place};
use turso::Value;

use crate::Refusal;
use crate::items::{id_of, key_of};
use crate::parts::PartSpec;

/// A new key for a part placed `place` among the other rows, and the rows to rewrite when the keys had to be spread again.
pub(crate) fn placed(
    part: &PartSpec,
    rows: &[Vec<Value>],
    moving: Option<ObjectId>,
    place: Place,
) -> Result<(OrderKey, Vec<(ObjectId, OrderKey)>), Refusal> {
    let others: Vec<(ObjectId, OrderKey)> = rows
        .iter()
        .map(|r| Ok((id_of(part, r)?, key_of(part, r)?)))
        .collect::<Result<Vec<_>, Refusal>>()?
        .into_iter()
        .filter(|(id, _)| Some(*id) != moving)
        .collect();
    let slot = |others: &[(ObjectId, OrderKey)]| -> Result<(usize, Option<OrderKey>, Option<OrderKey>), Refusal> {
        let at = match place {
            Place::First => 0,
            Place::Last => others.len(),
            Place::After(id) => others
                .iter()
                .position(|(o, _)| *o == id)
                .map(|i| i + 1)
                .ok_or(Refusal::ItemUnseen)?,
            _ => return Err(Refusal::Container(ContainerError::BadCursor)),
        };
        let low = at.checked_sub(1).and_then(|i| others.get(i)).map(|(_, k)| *k);
        let high = others.get(at).map(|(_, k)| *k);
        Ok((at, low, high))
    };
    let (_, low, high) = slot(&others)?;
    match OrderKey::between(low, high) {
        Ok(key) => Ok((key, Vec::new())),
        Err(ContainerError::NoRoom) => {
            // One bounded rewrite of this container's parts: every key spread by the gap, the moving part not among them.
            let spread: Vec<(ObjectId, OrderKey)> = others
                .iter()
                .enumerate()
                .map(|(i, (id, _))| {
                    let n = i64::try_from(i + 1).unwrap_or(i64::MAX);
                    OrderKey::from_stored(n.saturating_mul(OrderKey::GAP)).map(|k| (*id, k))
                })
                .collect::<Result<_, _>>()?;
            let (_, low, high) = slot(&spread)?;
            Ok((OrderKey::between(low, high)?, spread))
        }
        Err(e) => Err(e.into()),
    }
}

impl From<ContainerError> for Refusal {
    fn from(e: ContainerError) -> Self {
        Self::Container(e)
    }
}
