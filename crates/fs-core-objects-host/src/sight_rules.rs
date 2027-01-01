//! One entry of a kind's `sees` list as the host reads it: who besides the owner sees a record.
//!
//! The list is an OR of shapes (the owner always sees). The host evaluates `Shared` (every person), `Flag` (every person, while the flag column
//! of the record is set) and `Via` (a person with a membership record in force). `FlagThrough` and `Native` give no sight through the generic
//! words (fail closed, never wider); a `Via` with a window on a record field (`at`) or a lifting flag (`unless`) is not evaluated yet and also
//! gives none.
//!
//! Pattern: Specification - each entry is one condition on the envelope aliased `o`; `Seen` joins them with OR.

use fs_core_objects_store::codec::text;
use fs_core_objects_store::spec::Logical;
use fs_format_fsp::Sees;
use turso::Value;

use crate::Refusal;
use crate::kind_data::KindData;

/// A `via` entry resolved against the membership kind it names (the tables and the columns).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViaRule {
    /// The membership kind's table.
    pub(crate) table: &'static str,
    /// The membership column that points at the container.
    pub(crate) link: String,
    /// The membership column that points at the person.
    pub(crate) who: String,
    /// The start and the end columns of the stay (both or none); with them the membership counts only while it is in force now.
    pub(crate) stay: Option<(String, String)>,
    /// The record's own column that holds the container; `None` = the record is the container.
    pub(crate) on: Option<String>,
    /// The record's own table (for `on`).
    pub(crate) own: &'static str,
    /// An entry the host does not evaluate (a window on a record field, a lifting flag): it gives no sight.
    pub(crate) evaluated: bool,
}

/// The column spelling of a kebab field name.
fn column(field: &str) -> String {
    field.replace('-', "_")
}

fn has(table: &fs_core_objects_store::Table, name: &str, logical: &Logical) -> bool {
    table.cols.iter().any(|c| {
        c.name == name && std::mem::discriminant(&c.logical) == std::mem::discriminant(logical)
    })
}

/// The `via` entries of `kind` resolved against `serves` (the kinds already served).
///
/// # Errors
/// [`Refusal::SeesViaWrong`] naming the kind: the membership kind is not served, or a named field is missing or of the wrong type.
pub(crate) fn resolve(kind: &KindData, serves: &[&KindData]) -> Result<Vec<ViaRule>, Refusal> {
    let wrong = || Refusal::SeesViaWrong(kind.kind.clone());
    let mut out = Vec::new();
    for entry in &kind.sees {
        if matches!(entry, Sees::Flag(field) if !has(kind.table, &column(field), &Logical::Bool)) {
            return Err(wrong());
        }
        let Sees::Via {
            module,
            membership,
            link,
            who,
            on,
            at,
            from,
            until,
            unless,
            ..
        } = entry
        else {
            continue;
        };
        let home = module.clone().or_else(|| kind.module.clone());
        // A membership row grants sight, so it must not be forgeable by a person: the kind is another kind than this one, and it offers no
        // generic create (`Records`); its rows come only from the words of its own module.
        let found = serves
            .iter()
            .find(|k| k.kind == *membership && k.module == home && k.kind != kind.kind)
            .ok_or_else(wrong)?;
        // Only the reads, as an allow-list: `records.read` and `records.versions` pass, every other set (trash, which would let the member
        // RESTORE a row the module ended, records, and any set a later format adds) is refused. An end goes by the stay's end field or by
        // the module's own words, never by the trash.
        if found.sets.iter().any(|w| {
            !matches!(
                w,
                fs_format_fsp::WordSet::Read | fs_format_fsp::WordSet::Versions
            )
        }) {
            return Err(wrong());
        }
        // The container match: what the membership's `link` points at is what the record points at with `on`, or the record's own kind.
        let target_of = |k: &KindData, field: &str| {
            k.refs
                .iter()
                .find(|r| r.field == field)
                .map(|r| r.target.clone())
        };
        let container = match on {
            Some(c) => target_of(kind, c),
            None => Some(kind.kind.clone()),
        };
        if container.is_none()
            || target_of(found, link) != container
            || target_of(found, who).is_none()
        {
            return Err(wrong());
        }
        let (link, who) = (column(link), column(who));
        if !has(found.table, &link, &Logical::Ref) || !has(found.table, &who, &Logical::Ref) {
            return Err(wrong());
        }
        let stay = match (from, until) {
            (Some(f), Some(u)) => {
                let (f, u) = (column(f), column(u));
                if !has(found.table, &f, &Logical::Utc) || !has(found.table, &u, &Logical::Utc) {
                    return Err(wrong());
                }
                Some((f, u))
            }
            (None, None) => None,
            // A window is both ends or none: one end alone would leave the stay without the other test.
            _ => return Err(wrong()),
        };
        let on = on.as_deref().map(column);
        if on
            .as_ref()
            .is_some_and(|c| !has(kind.table, c, &Logical::Ref))
        {
            return Err(wrong());
        }
        out.push(ViaRule {
            table: found.table.name,
            link,
            who,
            stay,
            on,
            own: kind.table.name,
            evaluated: at.is_none() && unless.is_none(),
        });
    }
    Ok(out)
}

/// The SQL of ONE entry of the list for the envelope aliased `alias` and its values, or `None` when the entry gives no sight through the
/// generic words. `vias` are the resolved `via` entries in list order; `now` is the host clock in milliseconds.
pub(crate) fn entry_sql(
    kind: &KindData,
    entry: &Sees,
    via_index: &mut usize,
    alias: &str,
    asker: &str,
    now: i64,
) -> Option<(String, Vec<Value>)> {
    match entry {
        Sees::Shared => Some(("1 = 1".to_owned(), Vec::new())),
        Sees::Flag(field) => Some((
            format!(
                "EXISTS (SELECT 1 FROM {t} t WHERE t.object = {alias}.id AND t.{c} = 1)",
                t = kind.table.name,
                c = column(field)
            ),
            Vec::new(),
        )),
        Sees::Via { .. } => {
            let rule = kind.via.get(*via_index);
            *via_index += 1;
            rule.filter(|r| r.evaluated)
                .map(|r| r.sql(alias, asker, now))
        }
        // `Parent` (seeing the parent by the parent kind's own list) is not served yet: no sight through the generic words, the owner only
        // (fail closed) until the card of A1's ruling is built.
        Sees::FlagThrough { .. } | Sees::Native | Sees::Parent => None,
    }
}

impl ViaRule {
    fn sql(&self, alias: &str, asker: &str, now: i64) -> (String, Vec<Value>) {
        let container = match &self.on {
            None => format!("{alias}.id"),
            Some(c) => format!(
                "(SELECT t.{c} FROM {own} t WHERE t.object = {alias}.id)",
                own = self.own
            ),
        };
        // The asker arrives as `urn:uuid:<id>` (the spelling `attributed_to_id` holds); a reference column holds the bare id of the person's
        // object, so the prefix is cut before the comparison.
        let who = asker.strip_prefix("urn:uuid:").unwrap_or(asker);
        let mut values = vec![text(who)];
        let window = if let Some((from, until)) = &self.stay {
            values.push(Value::Integer(now));
            values.push(Value::Integer(now));
            format!(" AND m.{from} <= ? AND (m.{until} IS NULL OR m.{until} > ?)")
        } else {
            String::new()
        };
        let sql = format!(
            "EXISTS (SELECT 1 FROM {table} m JOIN objects mo ON mo.id = m.object WHERE mo.deleted IS NULL \
             AND m.{link} = {container} AND m.{who} = ?{window})",
            table = self.table,
            link = self.link,
            who = self.who
        );
        (sql, values)
    }
}
