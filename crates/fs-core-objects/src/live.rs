//! The port of a LIVE FIELD: a field of a kind that no write sets and that the object host fills at read time from a registered native source.
//!
//! Pattern: Port (the seam between the host that serves the object and the program that knows the value, for example the clock of the
//! starter). The source answers a text or a named refusal state; it never answers a stale value.

/// Why a live field could not be read. The host returns it as the read's error, never the stored part alone as if complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveRefusal {
    /// The source went backwards past its bound (or lags): the value cannot be vouched for.
    Behind,
    /// The source did not answer or has no value to give.
    Silent,
    /// The object or the source was removed.
    Gone,
}

impl LiveRefusal {
    /// The fixed word of the state.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Behind => "live-behind",
            Self::Silent => "live-silent",
            Self::Gone => "live-gone",
        }
    }
}

/// A native source of ONE live field of a kind. The host asks it at read time, AFTER the sight check, and shows the answer as text like any
/// field. A source is `Send + Sync` and answers without waiting on the host.
pub trait LiveSource: Send + Sync {
    /// The text of the field now.
    ///
    /// # Errors
    /// [`LiveRefusal`]: the state word; never a stale value.
    fn read(&self) -> Result<String, LiveRefusal>;
}
