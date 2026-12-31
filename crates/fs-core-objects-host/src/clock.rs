//! The host clock: milliseconds since 1970, read where a rule of sight depends on the time (a membership in force now).
//!
//! Pattern: Strategy - the clock is a function the composition root may replace (a test fixes it).

use std::sync::Arc;

use crate::ObjectHost;

/// The clock of a host.
#[derive(Clone)]
pub(crate) struct Clock(pub(crate) Arc<dyn Fn() -> i64 + Send + Sync>);

impl Default for Clock {
    fn default() -> Self {
        Self(Arc::new(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|d| i64::try_from(d.as_millis()).ok())
                .unwrap_or(0)
        }))
    }
}

impl ObjectHost {
    /// Replaces the clock of the host (the composition root; a test).
    #[must_use]
    pub fn with_clock(mut self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        self.clock = Clock(Arc::new(clock));
        self
    }

    /// The host time in milliseconds.
    pub(crate) fn now_ms(&self) -> i64 {
        (self.clock.0)()
    }
}
