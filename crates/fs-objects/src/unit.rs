//! One UNIT of write: the envelope of one object (made, or compare-and-set under the revision the caller saw), the rows of its typed
//! tables and its activity with the typed field changes, all in ONE transaction. Nothing of it is visible unless all of it is.
//!
//! Pattern: Unit of Work over `Store::begin` (a transaction script that a caller used to compose by hand: OV5-1 of the S-8 batch). The id
//! of the activity is made inside the transaction by `log` (strictly monotonic `UUIDv7`, writers are serialised by `BEGIN IMMEDIATE`), so the
//! order of the activity ids is the order of the commits. Deviation: none.

use fs_core_value::{ObjectId, PersonRef, Revision};
use turso::Value;

use super::codec::{id_value, text};
use super::conn::Conn;
use super::envelope;
use super::error::{Error, Result};
use super::log::{FieldChange, Kind, log_stamped};
use super::spec::Table;
use super::stamp::Stamp;
use super::store::Store;

/// What happens to the envelope of the object.
#[derive(Clone, Copy, Debug)]
pub enum Put<'a> {
    /// A new object of `kind` with `name` (revision 1).
    Create {
        /// The kind key of the object (`Note`).
        kind: &'a str,
        /// The name shown for it.
        name: &'a str,
    },
    /// The object changes: compare-and-set under `expect`, the new revision is `expect + 1`.
    Update {
        /// The revision the caller saw (a stale one is `Error::Changed`).
        expect: Revision,
        /// A new name, if the name changes.
        name: Option<&'a str>,
    },
    /// The object goes to the trash: compare-and-set under `expect`.
    Trash {
        /// The revision the caller saw.
        expect: Revision,
    },
    /// The object comes back out of the trash.
    Restore,
}

/// One row written into a typed table of the program (insert, or update on the primary key `key`).
#[derive(Clone, Debug)]
pub struct RowWrite<'a> {
    /// The table.
    pub table: &'a Table,
    /// The columns of the primary key.
    pub key: &'a [&'a str],
    /// The values, one per column of `table` in order.
    pub values: Vec<Value>,
}

/// In which state a required object must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// Live (not in the trash).
    Live,
    /// In the trash (a restore).
    Trashed,
}

/// A row of a typed table that the unit removes (a part of an object that goes away).
#[derive(Clone, Debug)]
pub struct RowRemove<'a> {
    /// The table.
    pub table: &'a Table,
    /// The `id` of the row to remove (the table's primary key column is `id`).
    pub id: ObjectId,
}

/// A precondition checked INSIDE the transaction: the object must be live, of this kind and (when `owner` is set) owned by that person.
/// A reference a unit writes is only valid if its target is, at the moment of the write; writers are serialised, so the target cannot be
/// trashed between the check and the commit.
#[derive(Clone, Debug)]
pub struct Require<'a> {
    /// The field of the unit that carries the reference (named in the error).
    pub field: String,
    /// The object the unit refers to.
    pub object: ObjectId,
    /// The kind it must have.
    pub kind: &'a str,
    /// Whether it must be live or in the trash.
    pub need: Need,
    /// Who must own it; `None` = anyone (a kind everybody may refer to).
    pub owner: Option<&'a PersonRef>,
    /// A reference to an abstract base accepts several kinds: when this is not empty the object must be of ONE of these kinds (and `kind`
    /// is not asked); each entry says whether `owner` must own an object of that kind (`true`) or anyone may refer to it (`false`).
    pub any_of: Vec<(String, bool)>,
    /// When set, the object must still be at exactly this revision (a read-guard: the record the caller decided on has not moved since).
    pub revision: Option<Revision>,
}

/// A value the unit read earlier and still relies on, checked INSIDE the transaction before anything is written: the integer `column`
/// of the row `id` of `table` must still be `value` (`None` = there must be no such row). Writers are serialised, so a unit that
/// decided on a value and writes it back (a counter, a sequence) is refused with `Moved` when someone wrote in between.
#[derive(Clone, Debug)]
pub struct Reading<'a> {
    /// The table.
    pub table: &'a Table,
    /// The `id` of the row.
    pub id: ObjectId,
    /// The integer column.
    pub column: &'a str,
    /// What the unit read: the value, or `None` for no row.
    pub value: Option<i64>,
}

/// One unit of write.
#[derive(Clone, Debug)]
pub struct Unit<'a> {
    /// The object.
    pub object: ObjectId,
    /// The envelope step. Every unit has exactly one, and every step of it gives the object a new revision (a create is the first, an
    /// update, a trash and a restore add one): the host reads part rows outside the transaction and relies on that. A way to write rows
    /// without a put would reopen that race, so there is none.
    pub put: Put<'a>,
    /// The kind of the activity (AS2 word).
    pub activity: Kind,
    /// Who acts; for a new object also its owner.
    pub actor: &'a PersonRef,
    /// The time, milliseconds since the epoch.
    pub now: i64,
    /// The rows of the typed tables.
    pub rows: Vec<RowWrite<'a>>,
    /// The field changes of the activity (the before and after images).
    pub changes: Vec<FieldChange>,
    /// Where the change came from, its command, run and step; the revision after the write is filled in by `put_and_log`.
    pub stamp: Stamp,
    /// The objects this unit refers to; each must hold at the time of the write, else `Required` (the same answer for absent, trashed,
    /// another kind and not owned) and nothing is written.
    pub requires: Vec<Require<'a>>,
    /// What the unit read and relies on; each must still hold at the time of the write, else `Moved` and nothing is written.
    pub readings: Vec<Reading<'a>>,
    /// The rows of typed tables this unit removes, after the rows it writes.
    pub removes: Vec<RowRemove<'a>>,
}

async fn require(c: &Conn<'_>, r: &Require<'_>) -> Result<()> {
    let state = match r.need {
        Need::Live => "o.deleted IS NULL",
        Need::Trashed => "o.deleted IS NOT NULL",
    };
    let mut sql = format!("SELECT 1 FROM objects o WHERE o.id = ? AND {state}");
    let mut params = vec![id_value(r.object)];
    if r.any_of.is_empty() {
        sql.push_str(" AND o.type = ?");
        params.push(text(r.kind));
        if let Some(owner) = r.owner {
            sql.push_str(" AND o.attributed_to_id = ?");
            params.push(text(&owner.id.canonical()));
        }
    } else {
        // One alternative per accepted kind; a kind that is not shared is accepted only when the caller owns the object. Without an owner
        // to ask, only the shared kinds are accepted.
        let mut alternatives = Vec::new();
        for (kind, owned) in &r.any_of {
            match (owned, r.owner) {
                (false, _) => {
                    alternatives.push("o.type = ?".to_owned());
                    params.push(text(kind));
                }
                (true, Some(owner)) => {
                    alternatives.push("(o.type = ? AND o.attributed_to_id = ?)".to_owned());
                    params.push(text(kind));
                    params.push(text(&owner.id.canonical()));
                }
                (true, None) => {}
            }
        }
        if alternatives.is_empty() {
            return Err(Error::Required {
                field: r.field.clone(),
            });
        }
        sql = format!("{sql} AND ({})", alternatives.join(" OR "));
    }
    if let Some(revision) = r.revision {
        sql.push_str(" AND o.rev = ?");
        params.push(Value::Integer(
            i64::try_from(revision.number()).unwrap_or(-1),
        ));
    }
    if c.query(&sql, params).await?.is_empty() {
        return Err(Error::Required {
            field: r.field.clone(),
        });
    }
    Ok(())
}

async fn check_reading(c: &Conn<'_>, h: &Reading<'_>) -> Result<()> {
    // The column name goes into the SQL text: it must be an integer column of this very table.
    let int = h.table.cols.iter().any(|col| {
        col.name == h.column && !col.derived && matches!(col.logical, super::spec::Logical::Int)
    });
    if !int {
        return Err(super::codec::invalid("reading", "column-not-integer"));
    }
    let sql = format!("SELECT {} FROM {} WHERE id = ?", h.column, h.table.name);
    let rows = c.query(&sql, vec![id_value(h.id)]).await?;
    let now = match rows.first().map(|r| r.first()) {
        None => None,
        Some(Some(Value::Integer(n))) => Some(*n),
        Some(_) => {
            return Err(Error::Unavailable(
                "a held column is not an integer".to_owned(),
            ));
        }
    };
    if now == h.value {
        Ok(())
    } else {
        Err(Error::Moved {
            field: format!("{}.{}", h.table.name, h.column),
        })
    }
}

async fn apply(c: &Conn<'_>, u: &Unit<'_>) -> Result<Revision> {
    for r in &u.requires {
        require(c, r).await?;
    }
    for h in &u.readings {
        check_reading(c, h).await?;
    }
    let revision = match u.put {
        Put::Create { kind, name } => {
            envelope::insert(c, u.object, kind, name, u.actor, u.now).await?;
            Revision::first()
        }
        Put::Update { expect, name } => envelope::bump(c, u.object, expect, name, u.now).await?,
        Put::Trash { expect } => envelope::trash(c, u.object, expect, u.now).await?.0,
        Put::Restore => envelope::untrash(c, u.object, u.now).await?,
    };
    for row in &u.rows {
        c.upsert(row.table, row.key, row.values.clone()).await?;
    }
    for gone in &u.removes {
        let sql = format!(
            "DELETE FROM {} WHERE id = ? AND object = ?",
            gone.table.name
        );
        c.exec(&sql, vec![id_value(gone.id), id_value(u.object)])
            .await?;
    }
    let stamp = Stamp {
        revision: Some(revision),
        ..u.stamp.clone()
    };
    log_stamped(c, u.object, u.activity, u.actor, u.now, &u.changes, &stamp).await?;
    Ok(revision)
}

/// Writes the whole unit in one transaction and answers the revision the object has after it.
///
/// # Errors
/// `Changed { current }` for a stale `expect`, `NotFound`, `Invalid` (a value that does not fit its column) or the engine's error; in each
/// case nothing of the unit is written.
pub async fn put_and_log(store: &Store, unit: &Unit<'_>) -> Result<Revision> {
    let c = store.begin().await?;
    let r = apply(&c, unit).await;
    let out = c.finish(r).await;
    if out.is_ok() {
        store.committed();
    }
    out
}

/// Writes several units in ONE transaction: all of them or none (a unit that is refused writes nothing of any unit). The revisions come back in
/// the order of the units. Each unit is checked and logged exactly as by [`put_and_log`]; the units must be about different objects.
///
/// # Errors
/// The error of the first unit that fails; nothing is written then.
pub async fn put_many_and_log(store: &Store, units: &[Unit<'_>]) -> Result<Vec<Revision>> {
    let c = store.begin().await?;
    let mut out = Vec::with_capacity(units.len());
    let mut failed = None;
    for unit in units {
        match apply(&c, unit).await {
            Ok(revision) => out.push(revision),
            Err(e) => {
                failed = Some(e);
                break;
            }
        }
    }
    let result = match failed {
        Some(e) => Err(e),
        None => Ok(out),
    };
    let out = c.finish(result).await;
    if out.is_ok() {
        store.committed();
    }
    out
}
