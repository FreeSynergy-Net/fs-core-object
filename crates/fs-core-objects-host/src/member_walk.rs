//! The walk from a node up to the root of its tree: the ids passed (the node first), and the name format the root carries.
//!
//! Every step reads one live node the caller owns; a node that is absent, trashed or not the caller's stops the walk with `record-unseen`
//! (one answer for all, so a folder below a trashed folder is hidden with it). The walk is bounded: a deeper tree is `tree-too-deep`, and a
//! node met twice (a stored cycle) stops the walk the same way.
//!
//! Pattern: Iterator over a chain with a visited set and a depth bound.

use fs_core_objects_store::codec::{get_text, id_value, parse_id, text};
use fs_core_value::{ObjectId, PersonRef};
use fs_object_path::PathFormat;
use turso::Value;

use crate::host::kebab;
use crate::members::MemberSpec;
use crate::{KindData, ObjectHost, Refusal};

/// The deepest tree the host walks.
pub(crate) const MAX_DEPTH: usize = 64;

/// What a walk found.
pub(crate) struct Walk {
    // `ids` is never empty: it holds at least the start node.
    /// The ids from the start node up to the root.
    pub(crate) ids: Vec<ObjectId>,
    /// The format of the root.
    pub(crate) format: PathFormat,
}

impl Walk {
    /// The root of the tree (the last node of the walk).
    pub(crate) fn root(&self) -> ObjectId {
        self.ids[self.ids.len() - 1]
    }
}

impl ObjectHost {
    /// Walks up from `start`. When `start_is_parent` is set, `start` is a node of the kind the `parent` field of `spec` points at; else it
    /// is a node of `spec` itself. The parent chain stays inside the parent kind (a folder's parent is a folder).
    pub(crate) async fn walk(
        &self,
        spec: &KindData,
        m: &MemberSpec,
        start: ObjectId,
        start_is_parent: bool,
        actor: &PersonRef,
    ) -> Result<Walk, Refusal> {
        self.walk_with(spec, m, start, start_is_parent, actor, false)
            .await
    }

    /// The walk of [`ObjectHost::walk`] for a READ (`reading`: the nodes are seen by the sight rule, a shared kind by everyone) or for a
    /// WRITE (`false`: the nodes must be the actor's own, whatever the kind shares).
    pub(crate) async fn walk_with(
        &self,
        spec: &KindData,
        m: &MemberSpec,
        start: ObjectId,
        start_is_parent: bool,
        actor: &PersonRef,
        reading: bool,
    ) -> Result<Walk, Refusal> {
        let parent_kind = spec
            .refs
            .iter()
            .find(|r| r.field == kebab(&m.parent))
            .map(|r| r.target.clone())
            .ok_or_else(|| Refusal::NotMembers(spec.kind.clone()))?;
        let mut kind = if start_is_parent {
            self.kind(&parent_kind)?
        } else {
            self.kind(&spec.kind)?
        };
        let mut ids: Vec<ObjectId> = Vec::new();
        let mut at = start;
        let c = self.store.read().await;
        loop {
            let Some(member) = kind.members.clone() else {
                return Err(Refusal::NotMembers(kind.kind.clone()));
            };
            if ids.contains(&at) || ids.len() >= MAX_DEPTH {
                return Err(Refusal::TreeTooDeep);
            }
            ids.push(at);
            let seen_by = if reading {
                crate::sight::Seen::of_kind(&kind, actor, self.now_ms())
            } else {
                crate::sight::Seen::own(actor)
            };
            let (seen, seen_values) = seen_by.clause();
            let sql = format!(
                "SELECT t.{parent}, t.{format} FROM {table} t JOIN objects o ON o.id = t.object \
                 WHERE t.object = ? AND o.type = ? AND o.deleted IS NULL{seen}",
                parent = member.parent,
                format = member.format,
                table = kind.table.name,
            );
            let mut params = vec![id_value(at), text(&kind.kind)];
            params.extend(seen_values);
            let rows = c.query(&sql, params).await?;
            let row = rows.first().ok_or(Refusal::RecordUnseen)?;
            match row.first() {
                Some(Value::Null) | None => {
                    let word = get_text(row, 1).map_err(|_| Refusal::Unavailable)?;
                    let format =
                        crate::member_format::from_word(&word).ok_or(Refusal::Unavailable)?;
                    return Ok(Walk { ids, format });
                }
                Some(Value::Text(t)) => {
                    at = parse_id(t).ok_or(Refusal::Unavailable)?;
                    let up = kind
                        .refs
                        .iter()
                        .find(|r| r.field == kebab(&member.parent))
                        .map(|r| r.target.clone())
                        .ok_or(Refusal::Unavailable)?;
                    kind = self.kind(&up)?;
                }
                Some(_) => return Err(Refusal::Unavailable),
            }
        }
    }
}
