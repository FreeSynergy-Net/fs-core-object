//! The order key of the container protocol: a FRACTIONAL TEXT key with a logarithmic integer head. A key is a string over `0-9A-Za-z`
//! (byte order = sort order, so the store orders it with its default BINARY collation) and a new key between two neighbours never
//! changes either of them: a reorder writes ONE row, whatever the number of rows.
//!
//! A key is an INTEGER PART and a fraction. The first character of the integer part names its length: `a` = 2 characters, `b` = 3, ... up to
//! `z`, and `Z` = 2 characters, `Y` = 3, ... down to `A` (the keys before the first). The first key of an empty container is `a0`; an append
//! or a prepend adds one to the integer part (a list of n rows grows by about log62(n) characters, 100 000 appends stay under 6 characters).
//! The fraction (never ending in `0`) is only used by an insert between two neighbours: about 750 inserts at ONE inner spot reach the bound
//! [`OrderKey::MAX_LEN`], and a key longer than that is refused (`rank-too-long`), never stored.
//!
//! Pattern: Value Object with smart constructors; the integer-head and midpoint rules of fractional indexing over base-62 digits.

use crate::container::ContainerError;

const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const BASE: usize = 62;

/// A fractional order key (see the module).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrderKey(String);

fn index(digit: u8) -> usize {
    DIGITS.iter().position(|d| *d == digit).unwrap_or(0)
}

/// The length of the integer part a head character names (`None` for a digit: not a head).
fn integer_len(head: u8) -> Option<usize> {
    match head {
        b'a'..=b'z' => Some(usize::from(head - b'a') + 2),
        b'A'..=b'Z' => Some(usize::from(b'Z' - head) + 2),
        _ => None,
    }
}

/// The key between the fractions `a` (empty = the very front) and `b` (`None` = the very end): the midpoint rule on the common prefix and
/// the first digits that differ.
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

/// The integer one above `int` (`None` at the very last integer).
fn increment(int: &[u8]) -> Option<Vec<u8>> {
    let mut out = int.to_vec();
    let mut i = out.len();
    while i > 1 {
        i -= 1;
        let d = index(out[i]) + 1;
        if d < BASE {
            out[i] = DIGITS[d];
            return Some(out);
        }
        out[i] = DIGITS[0];
    }
    // Carried into the head.
    match out[0] {
        b'Z' => Some(vec![b'a', DIGITS[0]]),
        b'z' => None,
        h => {
            let head = h + 1;
            if head > b'a' {
                out.push(DIGITS[0]);
            } else {
                out.pop();
            }
            out[0] = head;
            Some(out)
        }
    }
}

/// The integer one below `int` (`None` at the very first integer).
fn decrement(int: &[u8]) -> Option<Vec<u8>> {
    let mut out = int.to_vec();
    let mut i = out.len();
    while i > 1 {
        i -= 1;
        let d = index(out[i]);
        if d > 0 {
            out[i] = DIGITS[d - 1];
            return Some(out);
        }
        out[i] = DIGITS[BASE - 1];
    }
    match out[0] {
        b'a' => Some(vec![b'Z', DIGITS[BASE - 1]]),
        b'A' => None,
        h => {
            let head = h - 1;
            if head < b'Z' {
                out.push(DIGITS[BASE - 1]);
            } else {
                out.pop();
            }
            out[0] = head;
            Some(out)
        }
    }
}

/// A checked key split into its integer part and its fraction.
fn split(key: &[u8]) -> (&[u8], &[u8]) {
    let n = key
        .first()
        .and_then(|h| integer_len(*h))
        .map_or(key.len(), |n| n.min(key.len()));
    key.split_at(n)
}

/// The key between `a` and `b` (either may be absent), on checked keys.
fn generate(a: Option<&[u8]>, b: Option<&[u8]>) -> Option<Vec<u8>> {
    match (a, b) {
        (None, None) => Some(vec![b'a', DIGITS[0]]),
        (None, Some(b)) => {
            let (ib, _) = split(b);
            if ib < b {
                return Some(ib.to_vec());
            }
            decrement(ib)
        }
        (Some(a), None) => {
            let (ia, fa) = split(a);
            increment(ia).or_else(|| {
                let mut out = ia.to_vec();
                out.extend(midpoint(fa, None));
                Some(out)
            })
        }
        (Some(a), Some(b)) => {
            let ((ia, fa), (ib, fb)) = (split(a), split(b));
            if ia == ib {
                let mut out = ia.to_vec();
                out.extend(midpoint(fa, Some(fb)));
                return Some(out);
            }
            if let Some(i) = increment(ia).filter(|i| i.as_slice() < b) {
                return Some(i);
            }
            let mut out = ia.to_vec();
            out.extend(midpoint(fa, None));
            Some(out)
        }
    }
}

impl OrderKey {
    /// The longest key stored, in characters.
    pub const MAX_LEN: usize = 128;

    /// The key of the first child of an empty container.
    pub fn first() -> Self {
        Self("a0".to_owned())
    }

    /// A key read back from the store or from a cursor; refused when it is empty, too long, has a character outside `0-9A-Za-z`, does not
    /// start with a head letter that fits its length, or has a fraction ending in `0`.
    pub fn from_stored(text: &str) -> Result<Self, ContainerError> {
        let bytes = text.as_bytes();
        let fits = bytes
            .first()
            .and_then(|h| integer_len(*h))
            .filter(|n| *n <= bytes.len());
        let ok = text.len() <= Self::MAX_LEN
            && bytes.iter().all(|b| DIGITS.contains(b))
            && fits.is_some_and(|n| n == bytes.len() || !text.ends_with('0'))
            && !(bytes[0] == b'A' && bytes[1..].iter().all(|b| *b == b'0'));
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

    fn made(bytes: Option<Vec<u8>>) -> Result<Self, ContainerError> {
        let bytes = bytes.ok_or(ContainerError::KeyTooLong)?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if text.len() > Self::MAX_LEN {
            return Err(ContainerError::KeyTooLong);
        }
        Self::from_stored(&text)
    }

    /// The key after `last` (`None` = the container is empty): the integer part goes up by one.
    pub fn after(last: Option<&Self>) -> Result<Self, ContainerError> {
        Self::made(generate(last.map(|k| k.0.as_bytes()), None))
    }

    /// The key before `first`: the integer part goes down by one.
    pub fn before(first: &Self) -> Result<Self, ContainerError> {
        Self::made(generate(None, Some(first.0.as_bytes())))
    }

    /// The key for a child between `low` (the neighbour before it, `None` = at the front) and `high` (the neighbour after it, `None` = at
    /// the end). Refused with `order-key-invalid` when `low` is not below `high`, with `rank-too-long` when the key would pass the bound.
    pub fn between(low: Option<&Self>, high: Option<&Self>) -> Result<Self, ContainerError> {
        if let (Some(low), Some(high)) = (low, high)
            && low >= high
        {
            return Err(ContainerError::BadKey);
        }
        Self::made(generate(
            low.map(|k| k.0.as_bytes()),
            high.map(|k| k.0.as_bytes()),
        ))
    }
}
