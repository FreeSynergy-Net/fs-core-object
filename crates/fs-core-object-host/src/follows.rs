//! A record that FOLLOWS its parent (`follows = true` on a required, read-only reference of the same module): while the parent is trashed,
//! purged or not seen by the reader the follower is absent from every read (`get`, `list`, `items`, the feed: the one sight clause of
//! [`crate::sight::Seen`]), and no word writes it (`record-unseen`, one answer with an absent record). A restore of the parent shows the
//! followers unchanged; the follower's own sight (its owner, or shared) still applies on top, `follows` only narrows.
//!
//! The parent's sight is the parent kind's: its owner, or every person when the parent kind is shared.
//!
//! Pattern: Specification - one more condition of the sight rule, and one guard before a write.

use fs_core_value::ObjectId;
use fs_objects::codec::{id_value, text};
use turso::Value;

use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal};

/// How a kind follows its parent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Follows {
    /// The column of the follower's table that holds the parent (a required reference).
    pub column: String,
    /// The kind of the parent.
    pub parent: String,
    /// Every person sees the records of the parent kind (a shared kind); else only their owner does.
    pub parent_shared: bool,
}

impl Follows {
    /// The `AND ...` condition for the envelope aliased `alias` of a record of `kind`: any other kind passes, a follower needs a live parent
    /// that the asker sees. The values come in the order of the marks.
    pub(crate) fn clause(
        &self,
        alias: &str,
        kind: &str,
        table: &str,
        asker: &str,
    ) -> (String, Vec<Value>) {
        let parent_sight = if self.parent_shared {
            String::new()
        } else {
            " AND p.attributed_to_id = ?".to_owned()
        };
        let sql = format!(
            " AND ({alias}.type <> ? OR EXISTS (SELECT 1 FROM {table} f JOIN objects p ON p.id = f.{col} \
             WHERE f.object = {alias}.id AND p.type = ? AND p.deleted IS NULL{parent_sight}))",
            col = self.column
        );
        let mut values = vec![text(kind), text(&self.parent)];
        if !self.parent_shared {
            values.push(text(asker));
        }
        (sql, values)
    }
}

impl ObjectHost {
    /// Refuses a write of the record `id` of a follower kind while its parent is gone (`record-unseen`); any other kind passes. The owner of
    /// the follower is the one who writes, so the parent is judged live only (the word's own owner check answers for the rest).
    pub(crate) async fn follower_guard(
        &self,
        spec: &KindData,
        id: ObjectId,
    ) -> Result<(), Refusal> {
        let Some(f) = &spec.follows else {
            return Ok(());
        };
        let sql = format!(
            "SELECT 1 FROM {} t JOIN objects p ON p.id = t.{} WHERE t.object = ? AND p.type = ? AND p.deleted IS NULL",
            spec.table.name, f.column
        );
        let c = self.store.read().await;
        let rows = c.query(&sql, vec![id_value(id), text(&f.parent)]).await?;
        if rows.is_empty() {
            return Err(Refusal::RecordUnseen);
        }
        Ok(())
    }
}
