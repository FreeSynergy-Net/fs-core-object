//! Between values and the engine: ids, rows, readers, and the typed time values of `fs-kernel-types`.
//!
//! Pattern: Adapter (typed values to engine values and back). A stored value that cannot be read back is
//! `Unavailable("damaged row ...")`, never a guess.

use fs_core_value::{ObjectId, PartyKind, PersonRef, Reference, Revision};
use turso::Value;

use super::error::{Error, Problem, Result};

/// One engine row.
pub type Row = Vec<Value>;

/// A one-field `Invalid`.
#[must_use]
pub fn invalid(field: &str, reason: &str) -> Error {
    Error::Invalid(vec![Problem {
        field: field.to_owned(),
        reason: reason.to_owned(),
    }])
}

/// A stored value that cannot be read back.
#[must_use]
pub fn damaged(what: &str) -> Error {
    Error::Unavailable(format!("damaged row: {what}"))
}

/// The UUID text of an object id (`8-4-4-4-12`, lower case).
#[must_use]
pub fn id_text(id: ObjectId) -> String {
    id.to_string()
}

/// The object id of UUID text; `None` when it is not one.
#[must_use]
pub fn parse_id(text: &str) -> Option<ObjectId> {
    let h: String = text.chars().filter(|c| *c != '-').collect();
    if text.len() != 36 || h.len() != 32 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0_u8; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).ok()?;
    }
    ObjectId::from_bytes(out).ok()
}

/// The revision of a stored number; 0 or a negative number is a damaged row.
pub fn revision_of(n: i64) -> Result<Revision> {
    u64::try_from(n)
        .ok()
        .and_then(Revision::from_number)
        .ok_or_else(|| damaged("revision"))
}

/// An integer value.
#[must_use]
pub fn int(v: i64) -> Value {
    Value::Integer(v)
}
/// A text value.
#[must_use]
pub fn text(v: &str) -> Value {
    Value::Text(v.to_owned())
}
/// 0 or 1.
#[must_use]
pub fn boolean(v: bool) -> Value {
    Value::Integer(i64::from(v))
}
/// Text or null.
#[must_use]
pub fn opt_text(v: Option<&str>) -> Value {
    v.map_or(Value::Null, text)
}
/// Integer or null.
#[must_use]
pub fn opt_int(v: Option<i64>) -> Value {
    v.map_or(Value::Null, Value::Integer)
}
/// An object id as UUID text.
#[must_use]
pub fn id_value(id: ObjectId) -> Value {
    Value::Text(id_text(id))
}

/// An integer column of a row.
pub fn get_int(row: &Row, i: usize) -> Result<i64> {
    match row.get(i) {
        Some(Value::Integer(v)) => Ok(*v),
        _ => Err(damaged("expected an integer")),
    }
}
/// A text column of a row.
pub fn get_text(row: &Row, i: usize) -> Result<String> {
    match row.get(i) {
        Some(Value::Text(v)) => Ok(v.clone()),
        _ => Err(damaged("expected text")),
    }
}
/// A text column that may be null.
pub fn get_opt_text(row: &Row, i: usize) -> Result<Option<String>> {
    match row.get(i) {
        Some(Value::Null) => Ok(None),
        _ => get_text(row, i).map(Some),
    }
}
/// An integer column that may be null.
pub fn get_opt_int(row: &Row, i: usize) -> Result<Option<i64>> {
    match row.get(i) {
        Some(Value::Null) => Ok(None),
        _ => get_int(row, i).map(Some),
    }
}
/// A boolean column.
pub fn get_bool(row: &Row, i: usize) -> Result<bool> {
    Ok(get_int(row, i)? != 0)
}
/// An object-id column.
pub fn get_id(row: &Row, i: usize) -> Result<ObjectId> {
    parse_id(&get_text(row, i)?).ok_or_else(|| damaged("not an object id"))
}

/// A stored reference.
pub fn reference_of(text: &str) -> Result<Reference> {
    Reference::parse(text).map_err(|_| damaged("reference"))
}

/// The person kind of a stored word.
pub fn kind_of_word(word: &str) -> Result<PartyKind> {
    PartyKind::from_word(word).ok_or_else(|| damaged("person kind"))
}
/// The three columns of a `PERSON` (id, kind, `frozen_copy`).
///
/// # Errors
/// `Invalid` for a person kind without a stored word, never today.
pub fn person_values(p: &PersonRef) -> Result<[Value; 3]> {
    Ok([
        text(&p.id.canonical()),
        text(p.kind.word()),
        p.frozen_copy.map_or(Value::Null, id_value),
    ])
}
/// The `PERSON` stored from column `at` on.
pub fn person_of(row: &Row, at: usize) -> Result<PersonRef> {
    let frozen_copy = match row.get(at + 2) {
        Some(Value::Null) | None => None,
        _ => Some(get_id(row, at + 2)?),
    };
    Ok(PersonRef {
        id: reference_of(&get_text(row, at)?)?,
        kind: kind_of_word(&get_text(row, at + 1)?)?,
        frozen_copy,
    })
}
