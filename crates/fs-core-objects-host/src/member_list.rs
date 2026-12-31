//! The listing of a folder: the live members of one kind in one folder, in the order of their compare keys, paged by a keyset cursor.
//!
//! Pattern: Keyset paging over (compare key, id); the folder is checked by the same walk as every write (a trashed or foreign folder is
//! `record-unseen`, so everything below a trashed folder is hidden with it).

use fs_core_objects_store::codec::{get_id, get_int, get_text, id_value, text};
use fs_core_objects_store::read::Cursor;
use fs_core_value::{BasicValue, ObjectId};
use fs_door_client::Verified;
use turso::Value;

use crate::{ObjectHost, Refusal, caller};

/// One member as a listing shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The id.
    pub id: ObjectId,
    /// The name.
    pub name: String,
    /// The revision.
    pub revision: u64,
}

/// A page of the members of one folder, in the order of their compare keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MembersPage {
    /// The members.
    pub members: Vec<Member>,
    /// Where the next page starts; `None` = the end.
    pub next: Option<Cursor>,
}

/// The most members one page holds.
const PAGE_MAX: usize = 200;

impl ObjectHost {
    /// The live members of `kind` in the folder `parent` (the roots when `None`) that the caller owns, in the order of their compare keys,
    /// `limit` at most, after `after`. A folder the caller does not own, that is trashed or absent answers `record-unseen`, so everything
    /// below a trashed folder is hidden with it.
    pub async fn members(
        &self,
        kind: &str,
        parent: Option<ObjectId>,
        call: &Verified,
        after: Option<&Cursor>,
        limit: usize,
    ) -> Result<MembersPage, Refusal> {
        let (spec, m) = self.members_of(kind)?;
        let actor = caller::person(call)?;
        if let Some(p) = parent {
            self.walk_with(&spec, &m, p, true, &actor, true).await?;
        }
        let n = limit.clamp(1, PAGE_MAX);
        let (seen, seen_values) =
            crate::sight::Seen::of_kind(&spec, &actor, self.now_ms()).clause();
        let mut params = vec![text(&spec.kind)];
        params.extend(seen_values);
        let under = if let Some(p) = parent {
            params.push(id_value(p));
            "= ?"
        } else {
            "IS NULL"
        };
        let from = after.and_then(split_cursor);
        let past = if let Some((sort, id)) = from {
            params.extend([text(&sort), text(&sort), id_value(id)]);
            format!(
                " AND (t.{key} > ? OR (t.{key} = ? AND o.id > ?))",
                key = m.key
            )
        } else {
            String::new()
        };
        let sql = format!(
            "SELECT o.id, o.name, o.rev, t.{key} FROM {table} t JOIN objects o ON o.id = t.object \
             WHERE o.type = ? AND o.deleted IS NULL{seen} AND t.{parent} {under}{past} \
             ORDER BY t.{key}, o.id LIMIT ?",
            key = m.key,
            table = spec.table.name,
            parent = m.parent,
        );
        params.push(Value::Integer(i64::try_from(n + 1).unwrap_or(i64::MAX)));
        let c = self.store.read().await;
        let rows = c.query(&sql, params).await?;
        let mut members = Vec::new();
        let mut next = None;
        for (i, r) in rows.iter().enumerate().take(n) {
            let id = get_id(r, 0)?;
            members.push(Member {
                id,
                name: get_text(r, 1)?,
                revision: u64::try_from(get_int(r, 2)?).unwrap_or(0),
            });
            if i + 1 == n && rows.len() > n {
                let bytes = format!("{}/{}", id.canonical(), get_text(r, 3)?).into_bytes();
                next = Cursor::from_bytes(&bytes);
            }
        }
        Ok(MembersPage { members, next })
    }
}

/// The compare key and the id a cursor holds (its bytes are the id text, a slash and the key).
fn split_cursor(c: &Cursor) -> Option<(String, ObjectId)> {
    let bytes = c.to_bytes();
    let text = std::str::from_utf8(&bytes).ok()?;
    let (id, sort) = text.split_once('/')?;
    Some((sort.to_owned(), fs_core_objects_store::codec::parse_id(id)?))
}
