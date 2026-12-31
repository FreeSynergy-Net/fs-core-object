//! A record that FOLLOWS its parent (`follows = true` on a required, read-only reference of the same module): while the parent is trashed,
//! purged or not seen by the reader the follower is absent from every read (`get`, `list`, `items`, the feed: the one sight clause of
//! [`crate::sight::Seen`]), and no word writes it (`record-unseen`, one answer with an absent record). A restore of the parent shows the
//! followers unchanged; the follower's own sight (its owner, or shared) still applies on top, `follows` only narrows.
//!
//! The parent's sight is the parent kind's: its owner, or every person when the parent kind is shared.
//!
//! Pattern: Specification - one more condition of the sight rule, and one guard before a write.

use fs_core_objects_store::codec::{id_value, text};
use fs_core_value::ObjectId;
use turso::Value;

use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal};

/// How a kind follows its parent.
#[derive(Clone, Debug)]
pub struct Follows {
    /// The column of the follower's table that holds the parent (a required reference).
    pub column: String,
    /// The kind of the parent.
    pub parent: String,
    /// The parent kind of the same sheet, with its `sees` list: the follower is seen exactly when the parent is (its owner always, and
    /// whoever the list admits). `None` = the parent is outside the sheet: judged as owner-only (narrower, fail closed).
    pub(crate) parent_spec: Option<Box<KindData>>,
}

impl Follows {
    /// The `AND ...` condition for the envelope aliased `alias` of a record of `kind`: any other kind passes, a follower needs a live parent
    /// that the asker sees (the sight of the PARENT's kind, the same rule as a direct read of it). The values come in the order of the marks.
    pub(crate) fn clause(
        &self,
        alias: &str,
        kind: &str,
        table: &str,
        asker: &str,
        now: i64,
    ) -> (String, Vec<Value>) {
        let mut tail = vec![text(asker)];
        let admitted = self
            .parent_spec
            .as_deref()
            .and_then(|p| crate::sight::Seen::admits(p, "p", asker, now));
        let parent_sight = if let Some((sql, more)) = admitted {
            tail.extend(more);
            format!(" AND (p.attributed_to_id = ? OR {sql})")
        } else {
            " AND p.attributed_to_id = ?".to_owned()
        };
        let sql = format!(
            " AND ({alias}.type <> ? OR EXISTS (SELECT 1 FROM {table} f JOIN objects p ON p.id = f.{col} \
             WHERE f.object = {alias}.id AND p.type = ? AND p.deleted IS NULL{parent_sight}))",
            col = self.column
        );
        let mut values = vec![text(kind), text(&self.parent)];
        values.extend(tail);
        (sql, values)
    }
}

impl ObjectHost {
    /// Refuses a write of the record `id` of a follower kind unless its parent is live AND seen by `actor` (the same condition as the read
    /// clause; `record-unseen`, one answer with an absent record); any other kind passes.
    pub(crate) async fn follower_guard(
        &self,
        spec: &KindData,
        id: ObjectId,
        actor: &fs_core_value::PersonRef,
    ) -> Result<(), Refusal> {
        let Some(f) = &spec.follows else {
            return Ok(());
        };
        let (clause, values) = f.clause(
            "o",
            &spec.kind,
            spec.table.name,
            &actor.id.canonical(),
            self.now_ms(),
        );
        let sql = format!("SELECT 1 FROM objects o WHERE o.id = ? AND o.type = ?{clause}");
        let mut params = vec![id_value(id), text(&spec.kind)];
        params.extend(values);
        let c = self.store.read().await;
        if c.query(&sql, params).await?.is_empty() {
            return Err(Refusal::RecordUnseen);
        }
        Ok(())
    }
}

/// A kind that follows its parent is a plain record kind: members, groups, shelves and run logs have their own writers that do not pass
/// the write guard, so the combination is refused when the kind is registered.
///
/// # Errors
/// [`Refusal::FollowsKindWrong`] naming the kind.
pub(crate) fn check(kinds: &[KindData]) -> Result<(), Refusal> {
    for k in kinds {
        let plain =
            k.members.is_none() && k.group.is_none() && k.layered.is_none() && k.run_log.is_none();
        if k.follows.is_some() && !plain {
            return Err(Refusal::FollowsKindWrong(k.kind.clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Follows, check};
    use crate::{KindData, RunLogSpec};
    use fs_core_objects_store::spec::Logical::{Ref, Text};
    use fs_core_objects_store::{Col, Table};

    const T: Table = Table {
        name: "fw_t",
        cols: &[
            Col::req("id", Ref),
            Col::req("object", Ref),
            Col::req("title", Text),
        ],
        constraints: &["PRIMARY KEY (id)"],
        indexes: &[],
    };

    #[test]
    fn a_follower_that_logs_runs_is_refused() {
        let mut kind = KindData::new("K", &T, "title").run_log(RunLogSpec::new(
            "steps",
            "state",
            &["a", "b"],
            1,
            "b",
        ));
        kind.follows = Some(rule(false));
        assert_eq!(check(&[kind]).unwrap_err().code(), "follows-kind-wrong");
        let mut plain = KindData::new("K", &T, "title");
        plain.follows = Some(rule(false));
        assert!(check(&[plain]).is_ok());
    }

    fn rule(shared: bool) -> Follows {
        Follows {
            column: "group_ref".to_owned(),
            parent: "Group".to_owned(),
            parent_spec: shared.then(|| Box::new(KindData::new("Group", &T, "title").shared())),
        }
    }

    #[test]
    fn the_condition_names_the_asker_and_adds_what_the_parent_kind_admits() {
        let (owner_only, values) = rule(false).clause("o", "Membership", "t", "me", 0);
        assert!(owner_only.contains("p.attributed_to_id = ?"));
        assert!(!owner_only.contains("1 = 1"));
        assert_eq!(values.len(), 3);
        let (shared, values) = rule(true).clause("o", "Membership", "t", "me", 0);
        assert!(shared.contains("p.attributed_to_id = ? OR (p.type = ? AND (1 = 1))"));
        assert_eq!(values.len(), 4);
    }
}
