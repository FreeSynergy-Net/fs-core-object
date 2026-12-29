//! GROUPS, a kind of the sheet whose people are kept in host-owned tables: a kind of groups says so with a [`GroupSpec`]. Two columns
//! of the kind are host-written (`origin`: who is the truth, `external`: the identity service's id of the group) and the generic words
//! refuse them (`field-read-only`); the group words write them.
//!
//! Pattern: Specification (the description of a kind of groups, checked once when the host starts) with a Value Object for the data.

use crate::Refusal;
use crate::host::kebab;
use crate::kind_data::KindData;

/// The compiled ceiling of `max_depth`: a nesting is never deeper than this, whatever a kind asks for.
pub const MAX_DEPTH_CEILING: u8 = 64;

/// The two words of `origin`: the host is the truth of an own group, the identity service of a mirrored one.
pub(crate) const ORIGIN_OWN: &str = "own";
/// The word of a group the identity service is the truth of.
pub(crate) const ORIGIN_MIRRORED: &str = "mirrored";

/// What a kind of groups names: the columns the host writes and how deep a nesting may go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupSpec {
    /// The name space: kinds that name the same space may be nested in each other; `None` is the kind's own name. The module builder
    /// qualifies it `<module>:<word>`.
    pub space: Option<String>,
    /// How many levels a nesting may have (data; 1 to [`MAX_DEPTH_CEILING`]).
    pub max_depth: u8,
    /// The enum column (`own` or `mirrored`) that says who is the truth of the group.
    pub origin: String,
    /// The nullable text column that holds the identity service's id of the group (unique when set).
    pub external: String,
}

impl GroupSpec {
    /// A spec over the two columns, with the default depth 8 and the kind as its own space.
    #[must_use]
    pub fn new(origin: &str, external: &str) -> Self {
        Self {
            space: None,
            max_depth: 8,
            origin: origin.to_owned(),
            external: external.to_owned(),
        }
    }

    /// Kinds that name the same `space` may be nested in each other.
    #[must_use]
    pub fn with_space(mut self, space: &str) -> Self {
        self.space = Some(space.to_owned());
        self
    }

    /// The most levels a nesting may have.
    #[must_use]
    pub fn with_max_depth(mut self, max_depth: u8) -> Self {
        self.max_depth = max_depth;
        self
    }

    /// The name space of `kind`: the one the spec names, or the kind itself.
    pub(crate) fn space_of(&self, kind: &str) -> String {
        self.space.clone().unwrap_or_else(|| kind.to_owned())
    }

    /// The two columns, as the table names them.
    pub(crate) fn columns(&self) -> impl Iterator<Item = &str> {
        [&self.origin, &self.external]
            .into_iter()
            .map(String::as_str)
    }

    /// The two columns as the wire spells them: the fields the group words may write although they are read-only.
    pub(crate) fn trusted(&self) -> Vec<String> {
        self.columns().map(kebab).collect()
    }
}

/// Every kind of groups names columns that exist with the right type, and a depth inside 1 to the ceiling.
pub(crate) fn check(kinds: &[KindData]) -> Result<(), Refusal> {
    use fs_core_objects_store::spec::Logical::{Enum, Text};
    for k in kinds {
        let Some(g) = &k.group else { continue };
        if g.max_depth == 0 || g.max_depth > MAX_DEPTH_CEILING {
            return Err(Refusal::GroupDepthInvalid(k.kind.clone()));
        }
        let col = |name: &str| k.table.col(name).filter(|c| !c.derived);
        let ok = col(&g.origin).is_some_and(|c| {
            !c.null && matches!(c.logical, Enum(words) if words == [ORIGIN_OWN, ORIGIN_MIRRORED])
        }) && col(&g.external).is_some_and(|c| c.null && matches!(c.logical, Text));
        if !ok || k.members.is_some() {
            return Err(Refusal::NotAGroup(k.kind.clone()));
        }
    }
    Ok(())
}

impl crate::ObjectHost {
    /// The kind and its group spec, or `not-a-group`.
    pub(crate) fn group_of_kind(
        &self,
        kind: &str,
    ) -> Result<(std::sync::Arc<KindData>, GroupSpec), Refusal> {
        let spec = self.kind(kind)?;
        let g = spec
            .group
            .clone()
            .ok_or_else(|| Refusal::NotAGroup(kind.to_owned()))?;
        Ok((spec, g))
    }
}
