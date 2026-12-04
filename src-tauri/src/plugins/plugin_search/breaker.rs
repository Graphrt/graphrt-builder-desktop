//! Skips the service for a while after it failed twice in a row, so every build does not wait
//! for the timeout of a service that is down.

use std::time::{Duration, Instant};

/// Failures in a row that open the breaker.
const FAILURES_TO_OPEN: u32 = 2;
/// How long the service is skipped.
pub(super) const PAUSE: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Default)]
pub(super) struct Breaker {
    failures: u32,
    skip_until: Option<Instant>,
}

impl Breaker {
    /// Whether the service may be asked at `now`.
    pub fn allows(&self, now: Instant) -> bool {
        self.skip_until.is_none_or(|until| now >= until)
    }

    pub fn succeeded(&mut self) {
        *self = Self::default();
    }

    /// Counts a failure. After the pause one more failure opens the breaker again at once.
    pub fn failed(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= FAILURES_TO_OPEN {
            self.skip_until = Some(now + PAUSE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_failures_in_a_row_skip_the_service_for_five_minutes() {
        let start = Instant::now();
        let mut breaker = Breaker::default();
        breaker.failed(start);
        assert!(breaker.allows(start), "one failure is not enough");
        breaker.failed(start);
        assert!(!breaker.allows(start));
        assert!(!breaker.allows(start + PAUSE - Duration::from_secs(1)));
        assert!(breaker.allows(start + PAUSE));
    }

    #[test]
    fn a_success_between_failures_keeps_it_closed() {
        let start = Instant::now();
        let mut breaker = Breaker::default();
        breaker.failed(start);
        breaker.succeeded();
        breaker.failed(start);
        assert!(breaker.allows(start));
    }

    #[test]
    fn one_more_failure_after_the_pause_opens_it_again_at_once() {
        let start = Instant::now();
        let later = start + PAUSE;
        let mut breaker = Breaker::default();
        breaker.failed(start);
        breaker.failed(start);
        assert!(breaker.allows(later));
        breaker.failed(later);
        assert!(!breaker.allows(later));
        assert!(breaker.allows(later + PAUSE));
    }
}
