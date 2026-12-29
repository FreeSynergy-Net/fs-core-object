//! What a write must find at the time of the write for each reference it sets: the declared kind, live, owned by the caller unless the target
//! kind is shared. Used by `create`, `update` and the item words.
//!
//! Pattern: Specification - the references of a unit as `Require` values, checked inside the transaction.

use std::sync::PoisonError;

use fs_core_objects_store::{Need, Require};
use fs_core_value::PersonRef;

use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal, parts};

impl ObjectHost {
    /// What the unit must find at the time of the write for each reference field: the declared kind, owned by the caller unless the
    /// target kind is shared. A reference field with no declared kind, or a malformed id, is refused here.
    pub(crate) fn requirements<'a>(
        &self,
        spec: &'a KindData,
        sorted: &parts::Sorted,
        actor: &'a PersonRef,
    ) -> Result<Vec<Require<'a>>, Refusal> {
        let mut out = Vec::new();
        for (name, generic, typed) in crate::ref_spec::references(spec, sorted) {
            let declared = spec
                .refs
                .iter()
                .find(|r| r.field == generic)
                .ok_or_else(|| Refusal::FieldTypeUnsupported(name.clone()))?;
            let object = fs_core_objects_store::codec::parse_id(&typed)
                .ok_or_else(|| Refusal::ReferenceUnseen(name.clone()))?;
            // A link may point at nothing: its target is not checked here (a read says `dangling`).
            if spec.links.contains(&generic) {
                continue;
            }
            let kinds = self.kinds.read().unwrap_or_else(PoisonError::into_inner);
            // A reference to an abstract host base (`Actor`) accepts an object of any registered kind whose ancestry holds the base; every
            // other reference names ONE kind. Sight is that of the real kind: a kind everybody sees is referred to by anyone, any other
            // only by its owner.
            let any_of: Vec<(String, bool)> = if crate::extends::is_poly_base(&declared.target) {
                kinds
                    .iter()
                    .filter(|k| k.ancestry.contains(&declared.target))
                    .map(|k| (k.kind.clone(), !crate::sight::sees_all(k)))
                    .collect()
            } else {
                Vec::new()
            };
            let shared = kinds
                .iter()
                .any(|k| k.kind == declared.target && crate::sight::sees_all(k));
            drop(kinds);
            // The entry a layered copy was made from is any entry the copy word saw: no owner is asked (the word checked the sight).
            let copy_base = spec
                .layered
                .as_ref()
                .is_some_and(|l| crate::host::kebab(&l.base) == generic);
            out.push(Require {
                field: name,
                need: Need::Live,
                object,
                kind: &declared.target,
                owner: (!shared && !copy_base).then_some(actor),
                any_of,
                revision: None,
            });
        }
        Ok(out)
    }

    /// What an item word must find at the time of the write for each reference column it sets in `part`: the same rule as for a field of a
    /// create (the declared kind, owned by the caller unless that kind is shared).
    pub(crate) fn part_requirements<'a>(
        &self,
        spec: &'a KindData,
        part: &parts::PartSpec,
        given: &[(&'static str, String)],
        actor: &'a PersonRef,
    ) -> Result<Vec<Require<'a>>, Refusal> {
        let group = parts::Group {
            part: part.clone(),
            number: 0,
            fields: given.to_vec(),
        };
        let sorted = parts::Sorted {
            top: Vec::new(),
            parts: vec![group],
        };
        self.requirements(spec, &sorted, actor)
    }
}
