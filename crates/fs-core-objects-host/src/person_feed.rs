//! The timeline of one person across containers: what happened to the records the asker may see, newest first, by cursor.
//!
//! The sight is decided HERE, in the query, from the asker's person and the kinds the host serves (the renderer of every other read): an
//! entry whose record the asker cannot see is not in the page and not in any count. A kind that says `in_timeline = false` in its own
//! sheet is not in the query's kind list at all, so it never shows, also not in a page that was read before the flip. The trash of a
//! record shows to its owner only, as in the feed of a container. A record of a kind this host does not serve is not in the list either
//! (closed: the unknown is left out, never shown).
//!
//! The order is the order of the activity ids, which sort by time (they are UUID version 7): newest first is the descending id. Nobody but
//! the asker is shown as the actor of an entry.
//!
//! Pattern: Keyset paging over the activity id (descending); sight and kind list as conditions of the query (never a filter after it).

use fs_core_objects_store::codec::{get_id, get_int, get_text, text};
use fs_core_objects_store::log::changes_of;
use fs_door_client::Verified;
use turso::Value;

use crate::feed::{FeedCursor, FeedEntry, FeedPage, PAGE_MAX, shown_actor};
use crate::{KindData, ObjectHost, Refusal, caller};

impl ObjectHost {
    /// The timeline of the asker: the entries of every record the asker may see, newest first, `limit` at most (more than the page bound
    /// is cut to it, and the page then returns the cursor of the next one: nothing is lost), after `after`. An AI seat gets no timeline (`caller::person` refuses it).
    ///
    /// # Errors
    /// The refusal of a caller that is no person, or a store error.
    pub async fn person_feed(
        &self,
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
        let shown: Vec<&KindData> = specs.iter().filter(|k| k.in_timeline).collect();
        if shown.is_empty() {
            return Ok(FeedPage {
                entries: Vec::new(),
                next: None,
            });
        }
        let (clause, seen_values) =
            crate::sight::Seen::of_kinds(&specs, &actor, self.now_ms()).clause();
        let n = limit.clamp(1, PAGE_MAX);
        let marks = vec!["?"; shown.len()].join(",");
        let bound = if after.is_some() { " AND a.id < ?" } else { "" };
        let mut params: Vec<Value> = shown.iter().map(|k| text(&k.kind)).collect();
        if let Some(cursor) = after {
            params.push(text(&cursor.as_text()));
        }
        params.extend(seen_values.iter().cloned());
        params.push(owner);
        params.push(Value::Integer(i64::try_from(n + 1).unwrap_or(i64::MAX)));
        let sql = format!(
            "SELECT a.id, a.object, a.kind, a.actor_id, a.at, a.redacted, o.type FROM activity a JOIN objects o ON o.id = a.object \
             WHERE o.type IN ({marks}){bound}{clause} AND (o.deleted IS NULL OR o.attributed_to_id = ?) ORDER BY a.id DESC LIMIT ?"
        );
        let c = self.store.read().await;
        let mut found = Vec::new();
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
        let more = found.len() > n;
        found.truncate(n);
        let next = if more {
            found.last().map(|e| FeedCursor::of(&e.0))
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
