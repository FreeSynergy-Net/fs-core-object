//! The order key of the container protocol: a FRACTIONAL TEXT key. A key is a string over `0-9A-Za-z` (byte order = sort order, so the
//! store orders it with its default BINARY collation), never ends in `0`, and a new key between two neighbours never changes either of
//! them: a reorder writes ONE row, whatever the number of rows.
//!
//! The first key of an empty container is the middle digit `V`. An append or a prepend moves the first digit by one (a list filled at
//! the end grows by about one character per 62 appends); only repeated inserts at ONE inner spot lengthen a key, and a key longer than
//! [`OrderKey::MAX_LEN`] is refused (`rank-too-long`), never stored.
//!
//! Pattern: Value Object with smart constructors; the midpoint rule over base-62 fractions.

use crate::container::ContainerError;

const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const BASE: usize = 62;

/// A fractional order key (see the module).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrderKey(String);

fn index(digit: u8) -> usize {
    DIGITS.iter().position(|d| *d == digit).unwrap_or(0)
}

/// The key between `a` (a key, or empty for the very front) and `b` (a key, or `None` for the very end): the midpoint rule on the common
/// prefix and the first digits that differ.
fn midpoint(a: &[u8], b: Option<&[u8]>) -> Vec<u8> {
    if let Some(b) = b {
        let at = |i: usize| a.get(i).copied().unwrap_or(DIGITS[0]);
        let n = (0..b.len()).take_while(|i| at(*i) == b[*i]).count();
        if n > 0 {
            let mut out = b[..n].to_vec();
            out.extend(midpoint(a.get(n..).unwrap_or(&[]), Some(&b[n..])));
            return out;
        }
    }
    let da = a.first().map_or(0, |d| index(*d));
    let db = b.and_then(|b| b.first()).map_or(BASE, |d| index(*d));
    if db - da > 1 {
        return vec![DIGITS[usize::midpoint(da, db)]];
    }
    match b {
        Some(b) if b.len() > 1 => b[..1].to_vec(),
        _ => {
            let mut out = vec![DIGITS[da]];
            out.extend(midpoint(a.get(1..).unwrap_or(&[]), None));
            out
        }
    }
}

impl OrderKey {
    /// The longest key stored, in characters.
    pub const MAX_LEN: usize = 128;

    /// The key of the first child of an empty container.
    pub fn first() -> Self {
        Self("V".to_owned())
    }

    /// A key read back from the store or from a cursor; refused when it is empty, too long, has a character outside `0-9A-Za-z` or ends in `0`.
    pub fn from_stored(text: &str) -> Result<Self, ContainerError> {
        let ok = !text.is_empty()
            && text.len() <= Self::MAX_LEN
            && text.bytes().all(|b| DIGITS.contains(&b))
            && !text.ends_with('0');
        if ok {
            Ok(Self(text.to_owned()))
        } else {
            Err(ContainerError::BadKey)
        }
    }

    /// The text to store.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn made(bytes: &[u8]) -> Result<Self, ContainerError> {
        let text = String::from_utf8_lossy(bytes).into_owned();
        if text.len() > Self::MAX_LEN {
            return Err(ContainerError::KeyTooLong);
        }
        Self::from_stored(&text)
    }

    /// The key after `last` (`None` = the container is empty): the first digit moves up by one, or, at the top digit, the next digit does.
    pub fn after(last: Option<&Self>) -> Result<Self, ContainerError> {
        let Some(last) = last else {
            return Ok(Self::first());
        };
        let bytes = last.0.as_bytes();
        let i = index(bytes[0]);
        if i + 1 < BASE {
            return Self::made(&[DIGITS[i + 1]]);
        }
        let mut out = vec![bytes[0]];
        out.extend(Self::after_rest(&bytes[1..]));
        Self::made(&out)
    }

    fn after_rest(rest: &[u8]) -> Vec<u8> {
        match rest.first() {
            None => vec![DIGITS[BASE / 2]],
            Some(d) if index(*d) + 1 < BASE => vec![DIGITS[index(*d) + 1]],
            Some(d) => {
                let mut out = vec![*d];
                out.extend(Self::after_rest(&rest[1..]));
                out
            }
        }
    }

    /// The key before `first`: the first digit moves down by one; below `1` a `0` prefix and a middle digit make room, and below a `0`
    /// prefix the next digit moves down in the same way.
    pub fn before(first: &Self) -> Result<Self, ContainerError> {
        Self::made(&Self::before_rest(first.0.as_bytes()))
    }

    fn before_rest(bytes: &[u8]) -> Vec<u8> {
        let i = index(bytes[0]);
        match i {
            2.. => vec![DIGITS[i - 1]],
            1 => vec![DIGITS[0], DIGITS[BASE / 2]],
            _ => {
                let mut out = vec![DIGITS[0]];
                out.extend(Self::before_rest(&bytes[1..]));
                out
            }
        }
    }

    /// The key for a child between `low` (the neighbour before it, `None` = at the front) and `high` (the neighbour after it, `None` = at
    /// the end). Refused with `order-key-invalid` when `low` is not below `high`, with `rank-too-long` when the key would pass the bound.
    pub fn between(low: Option<&Self>, high: Option<&Self>) -> Result<Self, ContainerError> {
        match (low, high) {
            (low, None) => Self::after(low),
            (None, Some(high)) => Self::before(high),
            (Some(low), Some(high)) => {
                if low >= high {
                    return Err(ContainerError::BadKey);
                }
                Self::made(&midpoint(low.0.as_bytes(), Some(high.0.as_bytes())))
            }
        }
    }
}
