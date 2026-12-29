//! The reference fields of a kind: which kind each one points at, and the reference fields a create or an update names.
//!
//! Pattern: Value object (`RefSpec`), a small pure function over `KindData` data.

use fs_core_objects_store::Table;

use crate::host::kebab;
use crate::kind_data::KindData;
use crate::parts::Sorted;

/// The declared target of a reference field: which kind it must point at.
#[derive(Clone, Debug)]
pub struct RefSpec {
    /// The field, in kebab form: a top field (`parent`) or a part field of every number (`<part>-*-<field>`).
    pub field: String,
    /// The kind of the object it points at.
    pub target: String,
}

impl RefSpec {
    /// The reference field `field` points at records of kind `target`.
    #[must_use]
    pub fn new(field: &str, target: &str) -> Self {
        Self {
            field: field.to_owned(),
            target: target.to_owned(),
        }
    }
}

/// The reference fields of a create: the name as the caller spelled it, the generic name (`<part>-*-<field>`) and the target text.
pub(crate) fn references(spec: &KindData, sorted: &Sorted) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for (name, typed) in &sorted.top {
        if is_ref(spec.table, name) {
            let k = kebab(name);
            out.push((k.clone(), k, typed.clone()));
        }
    }
    for g in &sorted.parts {
        for (name, typed) in &g.fields {
            if is_ref(g.part.table, name) {
                let k = kebab(name);
                out.push((
                    format!("{}-{}-{k}", g.part.name, g.number),
                    format!("{}-*-{k}", g.part.name),
                    typed.clone(),
                ));
            }
        }
    }
    out
}

fn is_ref(table: &Table, name: &str) -> bool {
    table
        .cols
        .iter()
        .any(|c| c.name == name && matches!(c.logical, fs_core_objects_store::Logical::Ref))
}
