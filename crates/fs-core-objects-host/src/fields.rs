//! Between the text of a field and the value of its column.
//!
//! Pattern: Interpreter - the text of a field is read into the value of its column.

use fs_core_objects_store::codec::{parse_id, text};
use fs_core_objects_store::log_codec::LogValue;
use fs_core_objects_store::{Col, Logical};
use fs_core_time::{Date, Utc, WallTime};
use fs_core_value::Reference;
use turso::Value;

use crate::Refusal;

/// The column value and the log value of a field typed as `typed`; `Err` names the field when the text does not read as the column's type.
pub(crate) fn read(col: &Col, typed: &str) -> Result<(Value, LogValue), Refusal> {
    let bad = || {
        Refusal::Invalid(vec![fs_core_objects_store::Problem {
            field: col.name.to_owned(),
            reason: "wrong-type".to_owned(),
        }])
    };
    Ok(match col.logical {
        Logical::Int => {
            let n: i64 = typed.parse().map_err(|_| bad())?;
            (Value::Integer(n), LogValue::Int(n))
        }
        Logical::Bool => {
            let b = match typed {
                "true" | "1" => true,
                "false" | "0" => false,
                _ => return Err(bad()),
            };
            (Value::Integer(i64::from(b)), LogValue::Bool(b))
        }
        Logical::Utc => {
            let n: i64 = typed.parse().map_err(|_| bad())?;
            (Value::Integer(n), LogValue::Utc(Utc::from_millis(n)))
        }
        Logical::Local => {
            let seconds = WallTime::parse(typed).map_err(|_| bad())?.to_seconds();
            (Value::Integer(seconds), LogValue::Local(seconds))
        }
        Logical::Date => {
            let days = Date::parse(typed).map_err(|_| bad())?.to_days();
            (Value::Integer(days), LogValue::Date(days))
        }
        Logical::Real => {
            let f: f64 = typed
                .parse()
                .ok()
                .filter(|f: &f64| f.is_finite())
                .ok_or_else(bad)?;
            (Value::Real(f), LogValue::Real(f))
        }
        Logical::Enum(words) if !words.contains(&typed) => return Err(bad()),
        Logical::Text | Logical::FreeText | Logical::Enum(_) => {
            (text(typed), LogValue::Text(typed.to_owned()))
        }
        Logical::Ref => {
            let id = parse_id(typed).ok_or_else(bad)?;
            (text(typed), LogValue::Object(id))
        }
        Logical::Iri => {
            let r = Reference::parse(typed).map_err(|_| bad())?;
            (text(typed), LogValue::Reference(r))
        }
        Logical::Blob => return Err(Refusal::FieldTypeUnsupported(col.name.to_owned())),
    })
}

/// A stored column value as the text a reader sees.
pub(crate) fn show(v: &Value) -> Option<String> {
    match v {
        Value::Null | Value::Blob(_) => None,
        Value::Integer(n) => Some(n.to_string()),
        Value::Real(f) => Some(f.to_string()),
        Value::Text(t) => Some(t.clone()),
    }
}

/// A stored column value as the text a reader sees, by the column's type: a `Local` is `YYYY-MM-DDTHH:MM:SS`, a `Date` is `YYYY-MM-DD` (the
/// one wire form of each, from `fs-core-time`), never the number the store holds.
pub(crate) fn show_col(col: &Col, v: &Value) -> Option<String> {
    match (&col.logical, v) {
        (Logical::Local, Value::Integer(n)) => WallTime::from_seconds(*n).ok().map(|w| w.text()),
        (Logical::Date, Value::Integer(n)) => Date::from_days(*n).ok().map(|d| d.text()),
        _ => show(v),
    }
}

/// As [`show_col`] for the column of `table` called `name` (a column the table does not have is shown by its storage class).
pub(crate) fn show_named(
    table: &fs_core_objects_store::Table,
    name: &str,
    v: &Value,
) -> Option<String> {
    match table.cols.iter().find(|c| c.name == name) {
        Some(col) => show_col(col, v),
        None => show(v),
    }
}
