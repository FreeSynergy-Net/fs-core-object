//! The order key of a part row written by its NUMBER (`step-3-title` on the wire): the key follows the number, so the order by key equals
//! the order by number. The item words choose their keys between neighbours instead ([`crate::item_place`]).
//!
//! Pattern: Pure function over `OrderKey::after`.

use fs_object::OrderKey;

/// The key of part number `number` (1 for the first): the chain `V`, `W`, ..., `z`, `zV`, ... of repeated `after`.
pub(crate) fn of_number(number: u32) -> String {
    let mut key = OrderKey::first();
    for _ in 1..number {
        match OrderKey::after(Some(&key)) {
            Ok(next) => key = next,
            Err(_) => break,
        }
    }
    key.as_str().to_owned()
}

#[cfg(test)]
mod tests {
    use super::of_number;

    #[test]
    fn the_keys_follow_the_numbers() {
        let keys: Vec<String> = (1..=300).map(of_number).collect();
        assert!(keys.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(keys[0], "V");
    }
}
