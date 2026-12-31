//! The ONE place that decides who sees the records of a kind beyond their owner.
//!
//! A kind's `sees` is a LIST read as an OR of shapes (the owner always sees; an empty list = the owner only): `Shared` every person, `Flag`
//! every person while the flag column is set, `Via` a person with a membership in force (see `sight_rules.rs`). Every read path (`list`,
//! `items`, the feed, a reference check) takes its condition from here, so nothing can read wider than another path does.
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

/// What an asker sees over the envelopes of one or several kinds: their own records, and every record a kind's `sees` list admits them to.
/// The ONE rendering of that rule as the `AND ...` part of a query on the envelope aliased `o`: `items`, the feed and the shape of the
/// asker's own `list` all take their condition from here, so one change of the rule shows in all of them together.
#[derive(Default)]
pub(crate) struct Seen {
    asker: String,
    now: i64,
    /// The kinds with a non-empty `sees` list (a kind seen by its owner only needs no entry).
    kinds: Vec<KindData>,
    /// The kinds that follow a parent: their records are seen only while the parent is live and seen (see `follows.rs`).
    followers: Vec<(String, String, crate::follows::Follows)>,
}

impl Seen {
    /// What `person` sees of the records of `spec` alone, at the host time `now` (milliseconds).
    pub(crate) fn of_kind(spec: &KindData, person: &PersonRef, now: i64) -> Self {
        Self::of_kinds(std::slice::from_ref(spec), person, now)
    }

    /// What `person` sees over the records of all of `specs` (a feed over several kinds).
    pub(crate) fn of_kinds(specs: &[KindData], person: &PersonRef, now: i64) -> Self {
        Self {
            asker: person.id.canonical(),
            now,
            kinds: specs
                .iter()
                .filter(|k| !k.sees.is_empty())
                .cloned()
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
            ..Self::default()
        }
    }

    /// The condition that admits the records of `spec` beyond their owner, on the envelope aliased `alias`: one `o.type = kind AND (entry OR
    /// ...)` branch, or `None` when no entry of the list gives sight through the generic words.
    pub(crate) fn admits(
        spec: &KindData,
        alias: &str,
        asker: &str,
        now: i64,
    ) -> Option<(String, Vec<Value>)> {
        let mut via = 0;
        let mut ors = Vec::new();
        let mut values = vec![text(&spec.kind)];
        for entry in &spec.sees {
            if let Some((sql, more)) =
                crate::sight_rules::entry_sql(spec, entry, &mut via, alias, asker, now)
            {
                ors.push(sql);
                values.extend(more);
            }
        }
        if ors.is_empty() {
            return None;
        }
        Some((
            format!("({alias}.type = ? AND ({}))", ors.join(" OR ")),
            values,
        ))
    }

    /// The `AND ...` part and its values, the asker's text first, for the envelope aliased `o`.
    pub(crate) fn clause(&self) -> (String, Vec<Value>) {
        self.clause_on("o")
    }

    /// The same condition for the envelope aliased `alias` (a sub-query over the same kind).
    pub(crate) fn clause_on(&self, alias: &str) -> (String, Vec<Value>) {
        let mut ors = vec![format!("{alias}.attributed_to_id = ?")];
        let mut values = vec![text(&self.asker)];
        for spec in &self.kinds {
            if let Some((sql, more)) = Self::admits(spec, alias, &self.asker, self.now) {
                ors.push(sql);
                values.extend(more);
            }
        }
        let mut sql = format!(" AND ({})", ors.join(" OR "));
        for (kind, table, follows) in &self.followers {
            let (rule, more) = follows.clause(alias, kind, table, &self.asker, self.now);
            sql.push_str(&rule);
            values.extend(more);
        }
        (sql, values)
    }
}
