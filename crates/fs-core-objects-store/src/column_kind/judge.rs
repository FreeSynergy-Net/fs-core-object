//! The judgements of the kinds, one function each (a value is never null here: the column decides that).
//!
//! Pattern: Strategy (function values for [`super::ColumnKind`]).

use chrono::{DateTime, NaiveDate};
use fs_core_value::Reference;
use turso::Value;

use super::Why;
use crate::codec::parse_id;
use crate::spec::Logical;

type Verdict = Result<(), Why>;

pub(super) fn integer(_: &Logical, v: &Value) -> Verdict {
    matches!(v, Value::Integer(_))
        .then_some(())
        .ok_or(Why::StorageClass)
}

pub(super) fn text(_: &Logical, v: &Value) -> Verdict {
    matches!(v, Value::Text(_))
        .then_some(())
        .ok_or(Why::StorageClass)
}

pub(super) fn blob(_: &Logical, v: &Value) -> Verdict {
    matches!(v, Value::Blob(_))
        .then_some(())
        .ok_or(Why::StorageClass)
}

pub(super) fn flag(_: &Logical, v: &Value) -> Verdict {
    matches!(v, Value::Integer(0 | 1))
        .then_some(())
        .ok_or(Why::NotZeroOrOne)
}

pub(super) fn real(_: &Logical, v: &Value) -> Verdict {
    matches!(v, Value::Real(f) if f.is_finite())
        .then_some(())
        .ok_or(Why::NotFinite)
}

pub(super) fn local(_: &Logical, v: &Value) -> Verdict {
    match v {
        Value::Integer(s) if DateTime::from_timestamp(*s, 0).is_some() => Ok(()),
        _ => Err(Why::NotCalendar),
    }
}

pub(super) fn date(_: &Logical, v: &Value) -> Verdict {
    match v {
        Value::Integer(d) if date_in_range(*d) => Ok(()),
        _ => Err(Why::NotCalendar),
    }
}

/// Days since 1970-01-01 that the calendar can name.
fn date_in_range(days: i64) -> bool {
    const EPOCH_DAYS: i64 = 719_163;
    days.checked_add(EPOCH_DAYS)
        .and_then(|d| i32::try_from(d).ok())
        .and_then(NaiveDate::from_num_days_from_ce_opt)
        .is_some()
}

pub(super) fn reference(_: &Logical, v: &Value) -> Verdict {
    match v {
        Value::Text(r) if parse_id(r).is_some() => Ok(()),
        _ => Err(Why::NotObjectId),
    }
}

pub(super) fn iri(_: &Logical, v: &Value) -> Verdict {
    match v {
        Value::Text(i) if Reference::parse(i).is_ok() => Ok(()),
        _ => Err(Why::NotIri),
    }
}

pub(super) fn word(logical: &Logical, v: &Value) -> Verdict {
    match (logical, v) {
        (Logical::Enum(words), Value::Text(w)) if words.contains(&w.as_str()) => Ok(()),
        _ => Err(Why::NotAllowedWord),
    }
}
