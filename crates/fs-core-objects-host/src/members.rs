//! MEMBERS, the second storage form of the container protocol: a node is an object of its own (own life, own revision), has ONE parent and a
//! name, and is found by the folder it is in. A kind of members says so with a [`MemberSpec`]: three host-written columns (the parent, the
//! compare key of the name and, on a root only, the name format) and a unique index over (parent, key) in its table.
//!
//! The format of a tree is fixed at its root and every name is checked against it, with the compare key it decides (card 72). Only the
//! member words write the three columns: the generic words refuse them (`field-read-only`).
//!
//! Pattern: Unit of work (the member words are the generic create and update with the host's columns trusted), Specification for the kinds.

use fs_core_objects_store::codec::{get_text, id_value};
use fs_core_value::{BasicValue, ObjectId};
use fs_door_client::WriteGrant;
use fs_object_path::PathFormat;

use crate::extra::Extra;
use crate::host::{Created, kebab};
use crate::kind_data::KindData;
use crate::member_tables::name_row;
use crate::{ObjectHost, Refusal, caller};

/// The columns a kind of members keeps, by their table names: the reference to the parent (empty on a root), the compare key of the name
/// (text, never empty) and the name format (text, set on a root only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberSpec {
    /// The reference column that holds the parent; the kind declares it with `reference`.
    pub parent: String,
    /// The text column that holds the compare key of the name.
    pub key: String,
    /// The text column that holds the format word of a root.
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

/// Every kind of members names columns that exist with the right type, and declares its parent reference.
pub(crate) fn check(kinds: &[KindData]) -> Result<(), Refusal> {
    use fs_core_objects_store::spec::Logical::{Ref, Text};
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
        format: Option<PathFormat>,
        extra: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (spec, m) = self.members_of(kind)?;
        let actor = &caller::person(grant.call())?;
        self.member_tables(now).await?;
        self.keys_current()?;
        let (parent_text, format) = match (parent, format) {
            // Only a format the host reads back is accepted for a root (`from_word`): a format it can store but not read would make a
            // tree that no walk or re-key can ever use.
            (None, Some(f)) => {
                crate::member_format::from_word(crate::member_format::word(f))
                    .ok_or(Refusal::FormatUnknown)?;
                (None, f)
            }
            (None, None) => return Err(Refusal::MissingField(kebab(&m.format))),
            (Some(_), Some(_)) => return Err(Refusal::ReadOnly(kebab(&m.format))),
            (Some(p), None) => {
                let up = self.walk(&spec, &m, p, true, actor).await?;
                (Some(p.canonical()), up.format)
            }
        };
        let (name, compare) = crate::member_format::stored(format, name)?;
        let mut given = extra.to_vec();
        given.push((kebab(&spec.title), name));
        given.push((kebab(&m.key), compare.clone()));
        if let Some(p) = parent_text {
            given.push((kebab(&m.parent), p));
        } else {
            given.push((
                kebab(&m.format),
                crate::member_format::word(format).to_owned(),
            ));
        }
        let object = fs_core_objects_store::new_id(now)?;
        let mut extra = Extra {
            object: Some(object),
            ..Extra::default()
        };
        if let Some(p) = parent {
            extra
                .rows
                .push(name_row(object, &m.space_of(kind), p, &compare));
        }
        let made = self
            .create_trusted(kind, &given, actor, now, &m.trusted(), extra)
            .await;
        match made {
            Err(e) => Err(self
                .name_refusal(e, &m.space_of(kind), parent, &compare)
                .await),
            ok => ok,
        }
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
        self.keys_current()?;
        let up = self.walk(&spec, &m, id, false, actor).await?;
        let (name, compare) = crate::member_format::stored(up.format, name)?;
        let given = [(kebab(&spec.title), name), (kebab(&m.key), compare.clone())];
        let mut extra = Extra::default();
        if let Some(p) = up.ids.get(1) {
            extra
                .rows
                .push(name_row(id, &m.space_of(kind), *p, &compare));
        }
        let done = self
            .update_trusted(kind, id, expect, &given, actor, now, &m.trusted(), extra)
            .await;
        match done {
            Err(e) => Err(self
                .name_refusal(e, &m.space_of(kind), up.ids.get(1).copied(), &compare)
                .await),
            ok => ok,
        }
    }

    /// The compare key a member stores.
    pub(crate) async fn member_key(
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
    pub(crate) fn is_container(spec: &KindData, m: &MemberSpec) -> bool {
        spec.refs
            .iter()
            .any(|r| r.field == kebab(&m.parent) && r.target == spec.kind)
    }

    /// The kind and its member spec, or `kind-not-members`.
    pub(crate) fn members_of(
        &self,
        kind: &str,
    ) -> Result<(std::sync::Arc<KindData>, MemberSpec), Refusal> {
        let spec = self.kind(kind)?;
        let m = spec
            .members
            .clone()
            .ok_or_else(|| Refusal::NotMembers(kind.to_owned()))?;
        Ok((spec, m))
    }
}

/// A refusal of the store's unique index over (parent, key) is a taken name; any other refusal stays what it is.
pub(crate) fn name_taken(e: Refusal) -> Refusal {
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
