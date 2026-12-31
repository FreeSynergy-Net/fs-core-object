//! The change feed of one container: what happened to the container and everything it holds, by cursor over the activity ids.
//!
//! The scope is the container record (its owned parts are logged under its id) and every object below it in the tree of containers. The
//! sight is decided HERE, in the query, from the asker's person and the kinds the host serves: an entry whose object the asker cannot
//! see is not in the page and not in any count, and the cursor is only a place in the activity order (it names no container), so a
//! cursor handed to another container shows only that container's entries the asker may see. The before-image of a change is the old
//! value the log holds ([`FieldChange`]); nothing is kept anywhere else.
//!
//! The scope is the CURRENT tree: an object that was moved into the container brings its whole history with it, and one that was moved out
//! takes it along.
//!
//! Trash: a live object's entries are shown to whoever sees it; the entries of a TRASHED object are shown to its owner only (the owner sees
//! what was trashed, a stranger's trashed record is hidden as `list` hides it). The walk below the container descends through live
//! containers only, so everything below a trashed container is hidden with it.
//!
//! Pattern: Keyset paging over the activity id; sight as a condition of the query (never a filter after it).

use fs_core_objects_store::codec::{
    get_id, get_int, get_opt_int, get_text, id_value, parse_id, text,
};
use fs_core_objects_store::log::{FieldChange, changes_of};
use fs_core_value::ObjectId;
use fs_door_client::Verified;
use turso::Value;

use crate::{KindData, ObjectHost, Refusal, caller};

/// The most entries one page holds.
pub(crate) const PAGE_MAX: usize = 200;
/// The most objects one scope holds (a wider subtree is refused, not cut: the cost of a read is bounded).
const SCOPE_MAX: usize = 100_000;
/// The ids one `IN` list takes at once.
const CHUNK: usize = 200;

/// Where the next page of a feed starts: the last activity id of the page. It names a place in the order, never a container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedCursor(String);

/// The actor an asker may see: their own id, nobody else's.
pub(crate) fn shown_actor(by: String, asker: &str) -> String {
    if by == asker { by } else { String::new() }
}

impl FeedCursor {
    /// The cursor of an activity id (the last entry of a page).
    pub(crate) fn of(activity: &str) -> Self {
        Self(activity.to_owned())
    }

    /// The activity id the cursor names.
    pub(crate) fn as_text(&self) -> String {
        self.0.clone()
    }

    /// The cursor as bytes for a caller that keeps it.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.clone().into_bytes()
    }

    /// The cursor of bytes made by [`FeedCursor::to_bytes`]; `None` for anything else.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let t = std::str::from_utf8(bytes).ok()?;
        parse_id(t).map(|_| Self(t.to_owned()))
    }
}

/// One entry of a feed.
#[derive(Clone, Debug, PartialEq)]
pub struct FeedEntry {
    /// The id of the activity (the order of the feed).
    pub activity: String,
    /// The object the activity is about (the container or something it holds).
    pub object: ObjectId,
    /// The kind of the activity as its word (`Create`, `Update`, `Move`, ...).
    pub kind: String,
    /// Who acted, as the person's canonical id: the asker's own id when the asker did it, EMPTY for anybody else (in a shared record the
    /// feed must not tell who changed it; the id shows only when that person released it, a word that does not exist yet).
    pub actor: String,
    /// When, in milliseconds.
    pub at: i64,
    /// The changed fields with the value before and after (the before-image); empty for an entry whose changes were forgotten.
    pub changes: Vec<FieldChange>,
}

/// A page of a feed: oldest first for the feed of a container, newest first for the timeline of a person.
#[derive(Clone, Debug, PartialEq)]
pub struct FeedPage {
    /// The entries.
    pub entries: Vec<FeedEntry>,
    /// Where the next page starts; `None` = the end so far.
    pub next: Option<FeedCursor>,
}

impl ObjectHost {
    /// The feed of the container `container`: the entries of it and of everything below it that the caller may see, oldest first,
    /// `limit` at most, after `after`. A container the caller may not see, that is trashed or absent answers `record-unseen`.
    pub async fn feed(
        &self,
        container: ObjectId,
        call: &Verified,
        after: Option<&FeedCursor>,
        limit: usize,
    ) -> Result<FeedPage, Refusal> {
        let actor = caller::person(call)?;
        let asker = actor.id.canonical();
        let owner = text(&asker);
        let specs: Vec<KindData> = self
            .kinds
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|k| (**k).clone())
            .collect();
        let (clause, seen_values) =
            crate::sight::Seen::of_kinds(&specs, &actor, self.now_ms()).clause();
        // The kinds whose records are members of a tree: their rows below a container are part of its scope.
        let under: Vec<(String, String)> = self
            .kinds
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter_map(|k| {
                let m = k.members.as_ref()?;
                Some((k.table.name.to_owned(), m.parent.clone()))
            })
            .collect();
        let c = self.store.read().await;
        // The container itself: seen, live and present, or the one answer.
        let mut head = vec![id_value(container)];
        head.extend(seen_values.iter().cloned());
        let sql = format!("SELECT 1 FROM objects o WHERE o.id = ? AND o.deleted IS NULL{clause}");
        if c.query(&sql, head).await?.is_empty() {
            return Err(Refusal::RecordUnseen);
        }
        let scope = scope_of(&c, container, &owner, &under).await?;
        let n = limit.clamp(1, PAGE_MAX);
        let from = after.map_or(String::new(), |k| k.0.clone());
        let mut found: Vec<(String, ObjectId, String, String, i64, bool, String)> = Vec::new();
        for ids in scope.chunks(CHUNK) {
            let marks = vec!["?"; ids.len()].join(",");
            let mut params: Vec<Value> = ids.iter().map(|i| id_value(*i)).collect();
            params.push(text(&from));
            params.extend(seen_values.iter().cloned());
            params.push(owner.clone());
            params.push(Value::Integer(i64::try_from(n + 1).unwrap_or(i64::MAX)));
            let sql = format!(
                "SELECT a.id, a.object, a.kind, a.actor_id, a.at, a.redacted, o.type FROM activity a JOIN objects o ON o.id = a.object \
                 WHERE a.object IN ({marks}) AND a.id > ?{clause} AND (o.deleted IS NULL OR o.attributed_to_id = ?) ORDER BY a.id LIMIT ?"
            );
            for r in c.query(&sql, params).await? {
                found.push((
                    get_text(&r, 0)?,
                    get_id(&r, 1)?,
                    get_text(&r, 2)?,
                    get_text(&r, 3)?,
                    get_int(&r, 4)?,
                    get_int(&r, 5)? != 0,
                    get_text(&r, 6)?,
                ));
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        let more = found.len() > n;
        found.truncate(n);
        let next = if more {
            found.last().map(|e| FeedCursor(e.0.clone()))
        } else {
            None
        };
        let mut entries = Vec::with_capacity(found.len());
        for (activity, object, kind, by, at, redacted, object_type) in found {
            let mut changes = if redacted {
                Vec::new()
            } else {
                changes_of(&c, &activity).await?
            };
            if let Some(spec) = specs.iter().find(|k| k.kind == object_type) {
                self.clear_gone_changes(&c, spec, &actor, &mut changes)
                    .await?;
            }
            entries.push(FeedEntry {
                activity,
                object,
                kind,
                actor: shown_actor(by, &asker),
                at,
                changes,
            });
        }
        Ok(FeedPage { entries, next })
    }
}

/// The container and every object below it in the tree of containers, level by level.
async fn scope_of(
    c: &fs_core_objects_store::Conn<'_>,
    container: ObjectId,
    owner: &Value,
    under: &[(String, String)],
) -> Result<Vec<ObjectId>, Refusal> {
    let mut all = vec![container];
    // One container row per child makes the walk a tree; a second parent row (a damaged store) must not repeat an entry.
    let mut seen: std::collections::HashSet<ObjectId> =
        std::collections::HashSet::from([container]);
    let mut level = vec![container];
    while !level.is_empty() {
        let mut next = Vec::new();
        for ids in level.chunks(CHUNK) {
            let marks = vec!["?"; ids.len()].join(",");
            let mut params: Vec<Value> = ids.iter().map(|i| id_value(*i)).collect();
            params.push(owner.clone());
            let rows = c
                .query(
                    &format!(
                        "SELECT k.child, o.deleted FROM object_containment k JOIN objects o ON o.id = k.child \
                         WHERE k.parent IN ({marks}) AND (o.deleted IS NULL OR o.attributed_to_id = ?)"
                    ),
                    params,
                )
                .await?;
            let mut found = rows
                .iter()
                .map(|r| Ok((get_id(r, 0)?, get_opt_int(r, 1)?.is_none())))
                .collect::<Result<Vec<_>, Refusal>>()?;
            // The members of a tree (a row whose parent column names the container) are below it as well.
            for (table, parent) in under {
                let mut params: Vec<Value> = ids.iter().map(|i| id_value(*i)).collect();
                params.push(owner.clone());
                let rows = c
                    .query(
                        &format!(
                            "SELECT t.object, o.deleted FROM {table} t JOIN objects o ON o.id = t.object \
                             WHERE t.{parent} IN ({marks}) AND (o.deleted IS NULL OR o.attributed_to_id = ?)"
                        ),
                        params,
                    )
                    .await?;
                for r in &rows {
                    found.push((get_id(r, 0)?, get_opt_int(r, 1)?.is_none()));
                }
            }
            for (child, live) in found {
                if !seen.insert(child) {
                    continue;
                }
                all.push(child);
                // A trashed child (the asker's own) is shown, but the walk goes no deeper through it.
                if live {
                    next.push(child);
                }
            }
        }
        if all.len() > SCOPE_MAX {
            return Err(Refusal::TreeTooDeep);
        }
        level = next;
    }
    Ok(all)
}
