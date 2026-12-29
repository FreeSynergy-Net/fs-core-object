//! The ONE place that decides who sees the records of a kind beyond their owner.
//!
//! Today a kind is seen by its owner only, or by every person when it is shared; `Sees::Flag` and `Sees::Via` fail closed to the owner
//! until cards 62 and 63 evaluate them HERE, so every read path (`list`, `items`, the feed, a reference check) changes together and
//! nothing can read wider than another path does.
//!
//! Pattern: Specification - one rule over (kind, asker), used by every reader.

use fs_core_objects_store::codec::text;
use fs_core_value::PersonRef;
use turso::Value;

use crate::kind_data::KindData;

/// Whether every person reads the records of `spec` (a shared kind), whoever owns them.
pub(crate) fn sees_all(spec: &KindData) -> bool {
    spec.is_shared()
}

/// What an asker sees over the envelopes of one or several kinds: their own records, and every record of a kind that `sees_all`. The
/// ONE rendering of that rule as the `AND ...` part of a query on the envelope aliased `o`: `items`, the feed and the shape of the
/// asker's own `list` all take their condition from here, so one change of the rule shows in all of them together.
pub(crate) struct Seen {
    asker: String,
    shared: Vec<String>,
    /// The kinds that follow a parent: their records are seen only while the parent is live and seen (see `follows.rs`).
    followers: Vec<(String, String, crate::follows::Follows)>,
}

impl Seen {
    /// What `person` sees of the records of `spec` alone.
    pub(crate) fn of_kind(spec: &KindData, person: &PersonRef) -> Self {
        Self::of_kinds(std::slice::from_ref(spec), person)
    }

    /// What `person` sees over the records of all of `specs` (a feed over several kinds).
    pub(crate) fn of_kinds(specs: &[KindData], person: &PersonRef) -> Self {
        Self {
            asker: person.id.canonical(),
            shared: specs
                .iter()
                .filter(|k| sees_all(k))
                .map(|k| k.kind.clone())
                .collect(),
            followers: specs
                .iter()
                .filter_map(|k| {
                    k.follows
                        .clone()
                        .map(|f| (k.kind.clone(), k.table.name.to_owned(), f))
                })
                .collect(),
        }
    }

    /// What `person` sees of their OWN records only (a write needs the owner, whatever the kind shares).
    pub(crate) fn own(person: &PersonRef) -> Self {
        Self {
            asker: person.id.canonical(),
            shared: Vec::new(),
            followers: Vec::new(),
        }
    }

    /// The `AND ...` part and its values, the asker's text first, for the envelope aliased `o`.
    pub(crate) fn clause(&self) -> (String, Vec<Value>) {
        self.clause_on("o")
    }

    /// The same condition for the envelope aliased `alias` (a sub-query over the same kind).
    pub(crate) fn clause_on(&self, alias: &str) -> (String, Vec<Value>) {
        let owner = text(&self.asker);
        let (mut sql, mut values) = if self.shared.is_empty() {
            (format!(" AND {alias}.attributed_to_id = ?"), vec![owner])
        } else {
            let marks = vec!["?"; self.shared.len()].join(",");
            let mut values = vec![owner];
            values.extend(self.shared.iter().map(|k| text(k)));
            (
                format!(" AND ({alias}.attributed_to_id = ? OR {alias}.type IN ({marks}))"),
                values,
            )
        };
        for (kind, table, follows) in &self.followers {
            let (rule, more) = follows.clause(alias, kind, table, &self.asker);
            sql.push_str(&rule);
            values.extend(more);
        }
        (sql, values)
    }
}
