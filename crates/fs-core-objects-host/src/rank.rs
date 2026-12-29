//! The order key of a part row written by its NUMBER (`step-3-title` on the wire): the key follows the number, so the order by key equals
//! the order by number. The item words choose their keys between neighbours instead ([`crate::item_place`]).
//!
//! Pattern: Pure function over `OrderKey::after`.

use fs_core_objects::{ContainerError, OrderKey};

/// The key of part number `number` (1 for the first): `number - 1` times `after` from the first key; strictly increasing in `number`.
pub(crate) fn of_number(number: u32) -> Result<String, ContainerError> {
    let mut key = OrderKey::first();
    for _ in 1..number {
        key = OrderKey::after(Some(&key))?;
    }
    Ok(key.as_str().to_owned())
}

#[cfg(test)]
mod tests {
    use super::of_number;

    #[test]
    fn the_keys_follow_the_numbers_and_never_repeat() {
        let keys: Vec<String> = (1..=5_000).map(|n| of_number(n).unwrap()).collect();
        assert!(keys.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(keys[0], "a0");
    }
}
