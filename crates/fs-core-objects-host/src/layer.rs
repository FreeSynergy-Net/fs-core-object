//! LAYERS, the record shelf of a kind: a LAYERED kind keeps, per slot (the name of the record), up to three entries of its own layers -
//! `shipped` (from a package), `installation` (of the installation's owner) and `own` (of a person). The layer, whose person holds it and
//! where a copy came from are host-written columns of the record, so every entry is a full record with its own owner, revision, log and
//! trash; precedence (own over installation over shipped) is a rule of the READ (a later head), never a field merge.
//!
//! A layered kind IMPLIES `secure` (its delete is the trash, "back to shipped" is the trash of an own entry), says its title is a `name`
//! (the slot) and carries the unique index over (title, layer, holder): one shipped and one installation entry per slot, one own entry
//! per slot per person.
//!
//! Pattern: Specification (the description of a layered kind, checked once when the host starts) with a Value Object for the data.

use fs_core_value::PersonRef;

use crate::Refusal;
use crate::host::Created;
use crate::host::kebab;
use crate::kind_data::KindData;

/// The three layers, lowest first: the order is the precedence (the last that applies wins).
pub(crate) const LAYER_WORDS: &[&str] = &["shipped", "installation", "own"];
/// The word of the layer a person writes.
pub(crate) const OWN: &str = "own";
/// The fixed `holder` of a shipped entry (never empty: a NULL would let a slot hold two shipped entries).
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the ship word, a later head, writes it")
)]
pub(crate) const SHIPPED_HOLDER: &str = "urn:freesynergy:layer:shipped";
/// The fixed `holder` of an installation entry.
pub(crate) const INSTALLATION_HOLDER: &str = "urn:freesynergy:layer:installation";

/// The columns a layered kind names, by their table names. All six are host-written: every generic word refuses them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerSpec {
    /// The enum column of the layer (`shipped`, `installation`, `own`).
    pub layer: String,
    /// The IRI column of who holds the entry: the person for `own`, a fixed word for the other two layers.
    pub holder: String,
    /// The optional reference column of the entry a copy was made from.
    pub base: String,
    /// The optional integer column of the revision of that entry when it was copied.
    pub base_revision: String,
    /// The optional text column of the package a shipped entry came from.
    pub origin: String,
    /// The optional text column of the version of that package.
    pub origin_version: String,
}

impl LayerSpec {
    /// A spec over the six columns.
    #[must_use]
    pub fn new(columns: [&str; 6]) -> Self {
        let [layer, holder, base, base_revision, origin, origin_version] =
            columns.map(str::to_owned);
        Self {
            layer,
            holder,
            base,
            base_revision,
            origin,
            origin_version,
        }
    }

    /// The six columns, as the table names them.
    pub(crate) fn columns(&self) -> impl Iterator<Item = &str> {
        [
            &self.layer,
            &self.holder,
            &self.base,
            &self.base_revision,
            &self.origin,
            &self.origin_version,
        ]
        .into_iter()
        .map(String::as_str)
    }

    /// The six columns as the wire spells them: the fields the layer words may write although they are read-only.
    pub(crate) fn trusted(&self) -> Vec<String> {
        self.columns().map(kebab).collect()
    }

    /// The fields a person's generic create gets: the `own` layer, held by the person.
    pub(crate) fn own_fields(&self, actor: &PersonRef) -> Vec<(String, String)> {
        vec![
            (kebab(&self.layer), OWN.to_owned()),
            (kebab(&self.holder), actor.id.canonical()),
        ]
    }
}

/// Every layered kind names columns that exist with the right type, says its title is a `name`, is `secure` and has the unique index.
pub(crate) fn check(kinds: &[KindData]) -> Result<(), Refusal> {
    use fs_core_objects_store::spec::Logical::{Enum, Int, Iri, Ref, Text};
    for k in kinds {
        let Some(l) = &k.layered else { continue };
        // The member words (create, rename, move) write below the guard of the layer words: a kind is a shelf or a tree, never both.
        if k.members.is_some() || k.group.is_some() {
            return Err(Refusal::LayeredNotMember(k.kind.clone()));
        }
        let col = |name: &str| k.table.col(name).filter(|c| !c.derived);
        let wrong = || Refusal::LayerSpecWrong(k.kind.clone());
        let typed = col(&l.layer)
            .is_some_and(|c| !c.null && matches!(c.logical, Enum(w) if w == LAYER_WORDS))
            && col(&l.holder).is_some_and(|c| !c.null && matches!(c.logical, Iri))
            && col(&l.base).is_some_and(|c| c.null && matches!(c.logical, Ref))
            && col(&l.base_revision).is_some_and(|c| c.null && matches!(c.logical, Int))
            && col(&l.origin).is_some_and(|c| c.null && matches!(c.logical, Text))
            && col(&l.origin_version).is_some_and(|c| c.null && matches!(c.logical, Text));
        if !typed {
            return Err(wrong());
        }
        if !k.name_columns.iter().any(|n| *n == kebab(&k.title)) {
            return Err(Refusal::LayeredNeedsName(k.kind.clone()));
        }
        if !k.secure {
            return Err(Refusal::LayeredNeedsSecure(k.kind.clone()));
        }
        let slot = [k.title.as_str(), l.layer.as_str(), l.holder.as_str()];
        let unique = k
            .table
            .indexes
            .iter()
            .any(|i| is_slot_index(i, k.table.name, &slot));
        if !unique {
            return Err(Refusal::LayeredIndexMissing(k.kind.clone()));
        }
    }
    Ok(())
}

/// Whether `sql` is `CREATE UNIQUE INDEX <name> ON <table> (<columns>)` over exactly the columns `slot` (in any order).
fn is_slot_index(sql: &str, table: &str, slot: &[&str; 3]) -> bool {
    let words: Vec<&str> = sql.split_whitespace().collect();
    let head_ok = words.len() > 6
        && words[..3]
            .join(" ")
            .eq_ignore_ascii_case("CREATE UNIQUE INDEX")
        && words[4].eq_ignore_ascii_case("ON");
    let (Some(open), Some(close)) = (sql.rfind('('), sql.rfind(')')) else {
        return false;
    };
    let on_table = words
        .get(5)
        .is_some_and(|w| w.trim_end_matches('(') == table);
    let mut columns: Vec<&str> = sql[open + 1..close].split(',').map(str::trim).collect();
    columns.sort_unstable();
    let mut want = slot.to_vec();
    want.sort_unstable();
    head_ok && on_table && columns == want
}

/// A refusal of the store's unique index over the slot (title, layer, holder) of `spec`'s table is a second entry for that slot, layer
/// and holder; any other refusal, also another unique index, stays what it is.
pub(crate) fn copy_exists(e: Refusal, spec: &KindData) -> Refusal {
    let Some(l) = &spec.layered else { return e };
    match e {
        Refusal::Invalid(problems)
            if problems.iter().any(|p| {
                let reason = p.reason.to_lowercase();
                p.field == "store"
                    && reason.contains("unique")
                    && reason.contains(spec.table.name)
                    && [&spec.title, &l.layer, &l.holder]
                        .iter()
                        .all(|c| reason.contains(c.as_str()))
            }) =>
        {
            Refusal::CopyExists
        }
        other => other,
    }
}

impl crate::ObjectHost {
    /// The create of a layered kind: a person's generic create makes an `own` entry held by them; the layer columns are never theirs to
    /// give, and a second own entry of the same slot is `copy-exists`.
    pub(crate) async fn create_layered(
        &self,
        spec: &KindData,
        given: &[(String, String)],
        actor: &PersonRef,
        now: i64,
        stamp: fs_core_objects_store::Stamp,
    ) -> Result<Created, Refusal> {
        let Some(layers) = &spec.layered else {
            return Err(Refusal::UnknownKind);
        };
        if let Some(name) = given
            .iter()
            .map(|(n, _)| n)
            .find(|n| layers.trusted().contains(n))
        {
            return Err(Refusal::ReadOnly(name.clone()));
        }
        let mut all = given.to_vec();
        all.extend(layers.own_fields(actor));
        self.create_trusted(
            &spec.kind,
            &all,
            actor,
            now,
            &layers.trusted(),
            crate::extra::Extra {
                stamp,
                ..crate::extra::Extra::default()
            },
        )
        .await
        .map_err(|e| copy_exists(e, spec))
    }
}
