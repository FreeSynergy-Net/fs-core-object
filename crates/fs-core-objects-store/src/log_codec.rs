//! A typed log value as the column group of `activity_change`, and back (ADR 0086 item 2).
//!
//! Pattern: Adapter (one column group per value kind; no JSON, no blob).

use fs_core_time::Utc;
use fs_core_value::{ObjectId, PersonRef, Reference};
use turso::Value;

use super::codec::{
    Row, damaged, get_int, get_text, id_text, parse_id, person_of, person_values, reference_of,
    text,
};
use super::error::Result;

/// Number of columns of one side (old or new).
pub const SIDE: usize = 6;

/// A typed value in the log. `Object` is an object id in the own store, `Reference` a foreign or cross-program IRI;
/// enumerations are `Text` with their canonical word.
#[derive(Clone, Debug, PartialEq)]
pub enum LogValue {
    /// A whole number.
    Int(i64),
    /// A finite number.
    Real(f64),
    /// Text.
    Text(String),
    /// A flag.
    Bool(bool),
    /// An instant.
    Utc(Utc),
    /// A wall-clock moment without a zone: seconds since 1970-01-01T00:00:00 read as a wall clock.
    Local(i64),
    /// A calendar day: days since 1970-01-01.
    Date(i64),
    /// An object of the own store.
    Object(ObjectId),
    /// A foreign reference.
    Reference(Reference),
    /// A person.
    Person(PersonRef),
}

/// The kind word and the six columns of a value (`None` = the side is absent: all null).
///
/// # Errors
/// Never today (the `Result` stays for the values that can be refused).
pub fn encode(v: Option<&LogValue>) -> Result<(Option<&'static str>, [Value; SIDE])> {
    let mut c: [Value; SIDE] = std::array::from_fn(|_| Value::Null);
    let Some(v) = v else { return Ok((None, c)) };
    let kind = match v {
        LogValue::Int(i) => {
            c[0] = Value::Integer(*i);
            "int"
        }
        LogValue::Bool(b) => {
            c[0] = Value::Integer(i64::from(*b));
            "bool"
        }
        LogValue::Utc(u) => {
            c[0] = Value::Integer(u.millis());
            "utc"
        }
        LogValue::Local(n) => {
            c[0] = Value::Integer(*n);
            "local"
        }
        LogValue::Date(n) => {
            c[0] = Value::Integer(*n);
            "date"
        }
        LogValue::Real(f) => {
            c[1] = Value::Real(*f);
            "real"
        }
        LogValue::Text(t) => {
            c[2] = text(t);
            "text"
        }
        LogValue::Object(o) => {
            c[2] = text(&id_text(*o));
            "object"
        }
        LogValue::Reference(r) => {
            c[2] = text(&r.canonical());
            "iri"
        }
        LogValue::Person(p) => {
            let [a, b, d] = person_values(p)?;
            (c[3], c[4], c[5]) = (a, b, d);
            "person"
        }
    };
    Ok((Some(kind), c))
}

/// The value of a kind word and six columns starting at `at` of `row`; all null = absent.
///
/// # Errors
/// `Unavailable` for a row that does not read back.
pub fn decode(kind: &str, row: &[Value], at: usize) -> Result<Option<LogValue>> {
    let r: Row = row
        .get(at..at + SIDE)
        .ok_or_else(|| damaged("change"))?
        .to_vec();
    if r.iter().all(|v| matches!(v, Value::Null)) {
        return Ok(None);
    }
    Ok(Some(match kind {
        "int" => LogValue::Int(get_int(&r, 0)?),
        "bool" => LogValue::Bool(get_int(&r, 0)? != 0),
        "utc" => LogValue::Utc(Utc::from_millis(get_int(&r, 0)?)),
        "local" => LogValue::Local(get_int(&r, 0)?),
        "date" => LogValue::Date(get_int(&r, 0)?),
        "real" => match r.get(1) {
            Some(Value::Real(f)) => LogValue::Real(*f),
            _ => return Err(damaged("real")),
        },
        "text" => LogValue::Text(get_text(&r, 2)?),
        "object" => LogValue::Object(parse_id(&get_text(&r, 2)?).ok_or_else(|| damaged("object"))?),
        "iri" => LogValue::Reference(reference_of(&get_text(&r, 2)?)?),
        "person" => LogValue::Person(person_of(&r, 3)?),
        _ => return Err(damaged("value kind")),
    }))
}
