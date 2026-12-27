//! The media finder of the object host: the host's `MediaFinder` port over the ONE sniffer of the formats (`fs-core-format-finding`). The
//! adapter holds the declarations of the installed formats, owned; the host asks it with the head of the stored bytes. It answers a media
//! type only when the bytes prove exactly one, from a declaration of an installed and verified package, and no weaker word (a name, a
//! claim) is ever passed in: what it cannot prove is no answer, and the host then stores `application/octet-stream`.
//!
//! Pattern: Adapter (a port of the host over a pure function); the declarations come from the composition root, this crate holds no list.

use fs_core_format::FormatSpec;
use fs_core_format_finding::{Evidence, PackageId, Presence, Source, Trust, find};
use fs_core_object_host::MediaFinder;

/// One declaration the finder may use, owned.
#[derive(Clone, Debug)]
pub struct Declared {
    package: PackageId,
    spec: FormatSpec,
    trust: Trust,
    presence: Presence,
}

impl Declared {
    /// A declaration of an installed, verified package: the one kind that can give an answer.
    #[must_use]
    pub const fn installed(package: PackageId, spec: FormatSpec) -> Self {
        Self::with(package, spec, Trust::Verified, Presence::Installed)
    }

    /// A declaration with the trust and the presence its package has (a catalog copy or an unverified package never gives an answer).
    #[must_use]
    pub const fn with(
        package: PackageId,
        spec: FormatSpec,
        trust: Trust,
        presence: Presence,
    ) -> Self {
        Self {
            package,
            spec,
            trust,
            presence,
        }
    }
}

/// The finder over the declared formats.
#[derive(Clone, Debug, Default)]
pub struct FindingMedia {
    declared: Vec<Declared>,
}

impl FindingMedia {
    /// A finder over `declared`.
    #[must_use]
    pub const fn new(declared: Vec<Declared>) -> Self {
        Self { declared }
    }
}

impl MediaFinder for FindingMedia {
    fn find(&self, head: &[u8]) -> Option<String> {
        let sources: Vec<Source<'_>> = self
            .declared
            .iter()
            .map(|one| Source {
                package: one.package.clone(),
                spec: &one.spec,
                trust: one.trust,
                presence: one.presence,
            })
            .collect();
        let finding = find(&sources, head, None, None);
        if finding.needs_person() {
            return None;
        }
        // exactly ONE counting candidate, and it is proven by the bytes of an installed, verified package
        let mut counting = finding.counting();
        let one = counting.next()?;
        if counting.next().is_some() {
            return None;
        }
        (one.evidence == Evidence::Content && one.is_installed_match())
            .then(|| one.media_type.as_str().to_owned())
    }
}
