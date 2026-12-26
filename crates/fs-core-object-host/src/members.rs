//! MEMBERS, the second storage form of the container protocol: a node is an object of its own (own life, own revision), has ONE parent and a
//! name, and is found by the folder it is in. A kind of members says so with a [`MemberSpec`]: three host-written columns (the parent, the
//! compare key of the name and, on a root only, the name format) and a unique index over (parent, key) in its table.
//!
//! The format of a tree is fixed at its root and every name is checked against it, with the compare key it decides (card 72). Only the
//! member words write the three columns: the generic words refuse them (`field-read-only`).
//!
//! Pattern: Unit of work (the member words are the generic create and update with the host's columns trusted), Specification for the kinds.

use fs_core_door_client::{Verified, WriteGrant};
use fs_core_value::{BasicValue, ObjectId};
use fs_object::NameFormat;
use fs_objects::codec::{get_id, get_int, get_text, id_value, text};
use fs_objects::read::Cursor;
use turso::Value;

use crate::extra::Extra;
use crate::host::{Created, kebab};
use crate::kind_data::KindData;
use crate::member_tables::{bump, name_row};
use crate::{ObjectHost, Refusal, caller};

/// The columns a kind of members keeps, by their table names: the reference to the parent (empty on a root), the compare key of the name
/// (text, never empty) and the name format (text, set on a root only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberSpec {
    /// The reference column that readings the parent; the kind declares it with `reference`.
    pub parent: String,
    /// The text column that readings the compare key of the name.
    pub key: String,
    /// The text column that readings the format word of a root.
    pub format: String,
    /// The name space: kinds of members that name the same space share ONE namespace per folder (a name is unique across them); `None`
    /// is the kind's own name, so the kind is a namespace of its own.
    pub space: Option<String>,
}

impl MemberSpec {
    /// A spec over the three columns.
    #[must_use]
    pub fn new(parent: &str, key: &str, format: &str) -> Self {
        Self {
            parent: parent.to_owned(),
            key: key.to_owned(),
            format: format.to_owned(),
            space: None,
        }
    }

    /// The kinds that name the same `space` share one namespace per folder.
    #[must_use]
    pub fn with_space(mut self, space: &str) -> Self {
        self.space = Some(space.to_owned());
        self
    }

    /// The name space of `kind`: the one the spec names, or the kind itself.
    pub(crate) fn space_of(&self, kind: &str) -> String {
        self.space.clone().unwrap_or_else(|| kind.to_owned())
    }

    /// The three columns.
    pub(crate) fn columns(&self) -> impl Iterator<Item = &str> {
        [&self.parent, &self.key, &self.format]
            .into_iter()
            .map(String::as_str)
    }

    /// The three columns as the wire spells them: the fields the member words may write although they are read-only.
    pub(crate) fn trusted(&self) -> Vec<String> {
        self.columns().map(kebab).collect()
    }
}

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

/// The most members one page readings.
const PAGE_MAX: usize = 200;

/// Every kind of members names columns that exist with the right type, and declares its parent reference.
pub(crate) fn check(kinds: &[KindData]) -> Result<(), Refusal> {
    use fs_objects::spec::Logical::{Ref, Text};
    for k in kinds {
        let Some(m) = &k.members else { continue };
        let bad = || Refusal::NotMembers(k.kind.clone());
        let col = |name: &str| k.table.col(name).filter(|c| !c.derived);
        let ok = col(&m.parent).is_some_and(|c| c.null && matches!(c.logical, Ref))
            && col(&m.key).is_some_and(|c| !c.null && matches!(c.logical, Text))
            && col(&m.format).is_some_and(|c| c.null && matches!(c.logical, Text))
            && k.refs.iter().any(|r| r.field == kebab(&m.parent));
        if !ok {
            return Err(bad());
        }
    }
    Ok(())
}

impl ObjectHost {
    /// Makes a member of `kind` named `name` in the folder `parent`, or a ROOT when `parent` is `None` (a root needs its `format`; a member
    /// takes the format of its tree and refuses one). `extra` are the kind's other fields. A name that does not fit the format is refused
    /// with the rule's code; a name with the same compare key in the same folder is `name-taken`.
    #[allow(clippy::too_many_arguments)]
    pub async fn member_create(
        &self,
        kind: &str,
        parent: Option<ObjectId>,
        name: &str,
        format: Option<NameFormat>,
        extra: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (spec, m) = self.members_of(kind)?;
        let actor = &caller::person(grant.call())?;
        self.member_tables(now).await?;
        let (parent_text, format) = match (parent, format) {
            (None, Some(f)) => (None, f),
            (None, None) => return Err(Refusal::MissingField(kebab(&m.format))),
            (Some(_), Some(_)) => return Err(Refusal::ReadOnly(kebab(&m.format))),
            (Some(p), None) => {
                let up = self.walk(&spec, &m, p, true, actor).await?;
                (Some(p.canonical()), up.format)
            }
        };
        format
            .check(name)
            .map_err(|e| Refusal::NameInvalid(e.code()))?;
        let mut given = extra.to_vec();
        given.push((kebab(&spec.title), name.to_owned()));
        given.push((kebab(&m.key), format.compare_key(name)));
        if let Some(p) = parent_text {
            given.push((kebab(&m.parent), p));
        } else {
            given.push((kebab(&m.format), format.word().to_owned()));
        }
        let object = fs_objects::new_id(now)?;
        let mut extra = Extra {
            object: Some(object),
            ..Extra::default()
        };
        if let Some(p) = parent {
            extra.rows.push(name_row(
                object,
                &m.space_of(kind),
                p,
                &format.compare_key(name),
            ));
        }
        let made = self
            .create_trusted(kind, &given, actor, now, &m.trusted(), extra)
            .await;
        made.map_err(name_taken)
    }

    /// Gives the member `id` another name under the revision `expect`: the name is checked against the format of its tree and the key follows.
    pub async fn member_rename(
        &self,
        kind: &str,
        id: ObjectId,
        expect: u64,
        name: &str,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (spec, m) = self.members_of(kind)?;
        let actor = &caller::person(grant.call())?;
        self.member_tables(now).await?;
        let up = self.walk(&spec, &m, id, false, actor).await?;
        up.format
            .check(name)
            .map_err(|e| Refusal::NameInvalid(e.code()))?;
        let given = [
            (kebab(&spec.title), name.to_owned()),
            (kebab(&m.key), up.format.compare_key(name)),
        ];
        let mut extra = Extra::default();
        if let Some(p) = up.ids.get(1) {
            extra.rows.push(name_row(
                id,
                &m.space_of(kind),
                *p,
                &up.format.compare_key(name),
            ));
        }
        let done = self
            .update_trusted(kind, id, expect, &given, actor, now, &m.trusted(), extra)
            .await;
        done.map_err(name_taken)
    }

    /// Moves the member `id` into the folder `parent` under the revision `expect`. A folder cannot move below itself (`move-cycle`; a
    /// root has nowhere to move), and the new folder must be in a tree of the same name format (`format-differs`). The unique name of the
    /// target folder decides at the write (`name-taken`).
    pub async fn member_move(
        &self,
        kind: &str,
        id: ObjectId,
        expect: u64,
        parent: ObjectId,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (spec, m) = self.members_of(kind)?;
        let actor = &caller::person(grant.call())?;
        self.member_tables(now).await?;
        for _ in 0..=self.limits.max_retries {
            let own = self.walk(&spec, &m, id, false, actor).await?;
            if own.ids.len() == 1 {
                return Err(Refusal::MoveCycle);
            }
            let target = self.walk(&spec, &m, parent, true, actor).await?;
            if target.ids.contains(&id) {
                return Err(Refusal::MoveCycle);
            }
            if target.format != own.format {
                return Err(Refusal::FormatDiffers);
            }
            let mut extra = Extra::default();
            let key = self.member_key(&spec, &m, id).await?;
            extra
                .rows
                .push(name_row(id, &m.space_of(kind), parent, &key));
            // A move of a folder reads the sequence of every tree it touches and writes the next one under that hold: of two crossing
            // moves one commits, the other is `Moved`, reads again and finds the cycle.
            if Self::is_container(&spec, &m) {
                let mut roots = vec![own.root(), target.root()];
                roots.dedup();
                for root in roots {
                    let seen = self.tree_seq(root).await?;
                    let (row, reading) = bump(root, seen);
                    extra.rows.push(row);
                    extra.readings.push(reading);
                }
            }
            let given = [(kebab(&m.parent), parent.canonical())];
            let done = self
                .update_trusted(kind, id, expect, &given, actor, now, &m.trusted(), extra)
                .await;
            match done {
                Err(Refusal::TreeMoved) => {}
                other => return other.map_err(name_taken),
            }
        }
        Err(Refusal::TreeMoved)
    }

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
            self.walk(&spec, &m, p, true, &actor).await?;
        }
        let n = limit.clamp(1, PAGE_MAX);
        let mut params = vec![text(&spec.kind), text(&actor.id.canonical())];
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
             WHERE o.type = ? AND o.deleted IS NULL AND o.attributed_to_id = ? AND t.{parent} {under}{past} \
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

    /// The sequence of the tree whose root is `root` (a root of `kind` the caller owns): how many moves of folders the tree has taken, 0 when
    /// none. Every such move reads it and writes the next under it, which is what keeps two crossing moves from making a cycle.
    pub async fn tree_sequence(
        &self,
        kind: &str,
        root: ObjectId,
        call: &Verified,
    ) -> Result<u64, Refusal> {
        let (spec, m) = self.members_of(kind)?;
        let actor = caller::person(call)?;
        let up = self.walk(&spec, &m, root, false, &actor).await?;
        if up.ids.len() != 1 {
            return Err(Refusal::RecordUnseen);
        }
        Ok(u64::try_from(self.tree_seq(root).await?.unwrap_or(0)).unwrap_or(0))
    }

    /// The compare key a member stores.
    async fn member_key(
        &self,
        spec: &KindData,
        m: &MemberSpec,
        id: ObjectId,
    ) -> Result<String, Refusal> {
        let c = self.store.read().await;
        let sql = format!("SELECT {} FROM {} WHERE object = ?", m.key, spec.table.name);
        let rows = c.query(&sql, vec![id_value(id)]).await?;
        let row = rows.first().ok_or(Refusal::RecordUnseen)?;
        Ok(get_text(row, 0)?)
    }

    /// Whether the kind's members can hold members of their own kind (a folder), so a move can make a cycle.
    fn is_container(spec: &KindData, m: &MemberSpec) -> bool {
        spec.refs
            .iter()
            .any(|r| r.field == kebab(&m.parent) && r.target == spec.kind)
    }

    /// The kind and its member spec, or `kind-not-members`.
    fn members_of(&self, kind: &str) -> Result<(std::sync::Arc<KindData>, MemberSpec), Refusal> {
        let spec = self.kind(kind)?;
        let m = spec
            .members
            .clone()
            .ok_or_else(|| Refusal::NotMembers(kind.to_owned()))?;
        Ok((spec, m))
    }
}

/// A refusal of the store's unique index over (parent, key) is a taken name; any other refusal stays what it is.
fn name_taken(e: Refusal) -> Refusal {
    match e {
        Refusal::Invalid(problems)
            if problems
                .iter()
                .any(|p| p.field == "store" && p.reason.to_lowercase().contains("unique")) =>
        {
            Refusal::NameTaken
        }
        other => other,
    }
}

/// The compare key and the id a cursor readings (its bytes are the id text, a slash and the key).
fn split_cursor(c: &Cursor) -> Option<(String, ObjectId)> {
    let bytes = c.to_bytes();
    let text = std::str::from_utf8(&bytes).ok()?;
    let (id, sort) = text.split_once('/')?;
    Some((sort.to_owned(), fs_objects::codec::parse_id(id)?))
}
