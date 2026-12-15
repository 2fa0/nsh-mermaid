//! Coalescing for source that changes faster than it can be rendered.
//!
//! While an agent types a fence, `code` changes every few milliseconds and each change costs a
//! full render. [`Coalescer`] decides when the newest text is worth committing: after a short
//! quiet period, and no later than a fixed cap so continuous typing still shows a preview.
//!
//! The type is pure — a clock is passed in, no timer is created — so the scheduling rules are
//! testable without a host. The component owns the actual timer.

use std::time::{Duration, Instant};

/// Quiet period after the last input, used when the host sets no `debounceMs`.
pub const DEFAULT_QUIET_MS: u32 = 150;

/// Longest time a pending commit may wait while input keeps arriving.
pub const DEFAULT_MAX_WAIT_MS: u32 = 600;

/// Quiet period and hard cap for coalescing.
///
/// The cap is raised to the quiet period when it is shorter, so the two settings cannot
/// contradict each other: `quiet = 1000 ms` commits at most once per second while input keeps
/// arriving, not once per 600 ms. The component documents this rule next to `debounceMs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DebouncePolicy {
    quiet: Duration,
    max_wait: Duration,
}

impl Default for DebouncePolicy {
    fn default() -> Self {
        Self::from_quiet_ms(DEFAULT_QUIET_MS)
    }
}

impl DebouncePolicy {
    /// A policy with an explicit quiet period and cap. The cap is raised to the quiet period
    /// when it is shorter, so a large `quiet` never schedules past its own window.
    pub fn new(quiet: Duration, max_wait: Duration) -> Self {
        Self {
            quiet,
            max_wait: max_wait.max(quiet),
        }
    }

    /// A policy from the host's `debounceMs`; `0` commits immediately.
    pub fn from_quiet_ms(quiet_ms: u32) -> Self {
        Self::new(
            Duration::from_millis(u64::from(quiet_ms)),
            Duration::from_millis(u64::from(DEFAULT_MAX_WAIT_MS)),
        )
    }

    pub fn quiet(&self) -> Duration {
        self.quiet
    }

    pub fn max_wait(&self) -> Duration {
        self.max_wait
    }

    /// Whether every input commits at once (`debounceMs = 0`).
    pub fn is_immediate(&self) -> bool {
        self.quiet.is_zero()
    }

    /// How long to wait from `now`, given that the first unattended input arrived at
    /// `first_pending`. Quiet periods restart per input; the cap does not.
    pub fn delay(&self, now: Instant, first_pending: Instant) -> Option<Duration> {
        if self.is_immediate() {
            return None;
        }
        let elapsed = now.saturating_duration_since(first_pending);
        let remaining = self.max_wait.saturating_sub(elapsed);
        let delay = self.quiet.min(remaining);
        (!delay.is_zero()).then_some(delay)
    }
}

/// What the caller should do with the newest input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// Commit the text now.
    Now,
    /// Commit the newest text once this delay has passed, unless another input arrives first.
    After(Duration),
}

/// The pending window of one input stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coalescer {
    policy: DebouncePolicy,
    first_pending: Option<Instant>,
}

impl Coalescer {
    pub fn new(policy: DebouncePolicy) -> Self {
        Self {
            policy,
            first_pending: None,
        }
    }

    pub fn policy(&self) -> DebouncePolicy {
        self.policy
    }

    /// Follows a host that changes `debounceMs` at runtime.
    pub fn set_policy(&mut self, policy: DebouncePolicy) {
        self.policy = policy;
    }

    /// Whether a commit is pending.
    pub fn is_pending(&self) -> bool {
        self.first_pending.is_some()
    }

    /// Records an input at `now` and says whether to commit it now or after a delay.
    pub fn on_input(&mut self, now: Instant) -> Due {
        if self.policy.is_immediate() {
            self.first_pending = None;
            return Due::Now;
        }
        let first = *self.first_pending.get_or_insert(now);
        match self.policy.delay(now, first) {
            Some(delay) => Due::After(delay),
            None => {
                // The cap was reached: commit now instead of waiting past it.
                self.first_pending = None;
                Due::Now
            }
        }
    }

    /// The pending commit ran (or its input was dropped): the next input starts a new window.
    pub fn on_fire(&mut self) {
        self.first_pending = None;
    }

    /// Forgets the pending window without committing: generation ended, the block changed, or
    /// the component went away.
    pub fn reset(&mut self) {
        self.first_pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(millis: u64) -> Instant {
        // A single origin for the whole test keeps the arithmetic exact.
        static ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        *ORIGIN.get_or_init(Instant::now) + Duration::from_millis(millis)
    }

    #[test]
    fn a_burst_commits_once_after_the_quiet_period() {
        let mut coalescer = Coalescer::new(DebouncePolicy::default());

        // Ten inputs, 10 ms apart: none of them commit.
        for step in 0..10u64 {
            let due = coalescer.on_input(at(step * 10));
            assert!(
                matches!(due, Due::After(_)),
                "input {step} must wait, got {due:?}"
            );
        }
        // The quiet period counts from the first unattended input, so the last schedule is
        // 150 ms after it and the cap has not been reached.
        let due = coalescer.on_input(at(90));
        assert_eq!(due, Due::After(Duration::from_millis(150)));

        // The timer fires once, at 240 ms, and commits the newest text.
        assert!(coalescer.is_pending());
        coalescer.on_fire();
        assert!(!coalescer.is_pending());
    }

    #[test]
    fn continuous_input_still_previews_at_the_cap() {
        let mut coalescer = Coalescer::new(DebouncePolicy::default());
        let mut committed_at = None;

        // Two seconds of input every 100 ms: the cap forces a commit at 600 ms.
        for step in 0..20u64 {
            match coalescer.on_input(at(step * 100)) {
                Due::Now => {
                    committed_at = Some(step * 100);
                    coalescer.on_fire();
                }
                Due::After(delay) => {
                    assert!(delay <= Duration::from_millis(600), "{delay:?}");
                }
            }
            if committed_at.is_some() {
                break;
            }
        }

        assert_eq!(committed_at, Some(600), "the cap commits while typing");
    }

    #[test]
    fn zero_quiet_commits_every_input() {
        let mut coalescer = Coalescer::new(DebouncePolicy::from_quiet_ms(0));
        for step in 0..3u64 {
            assert_eq!(coalescer.on_input(at(step * 5)), Due::Now);
            assert!(!coalescer.is_pending());
        }
    }

    #[test]
    fn ending_generation_drops_the_pending_window() {
        let mut coalescer = Coalescer::new(DebouncePolicy::default());
        assert!(matches!(coalescer.on_input(at(0)), Due::After(_)));
        coalescer.reset();
        assert!(!coalescer.is_pending());
        // The next burst gets its own quiet period, not the previous one's remaining cap.
        assert_eq!(
            coalescer.on_input(at(590)),
            Due::After(Duration::from_millis(150))
        );
    }

    #[test]
    fn a_shorter_cap_is_raised_to_the_quiet_period() {
        let policy = DebouncePolicy::new(Duration::from_millis(400), Duration::from_millis(100));
        assert_eq!(policy.max_wait(), Duration::from_millis(400));
        assert_eq!(policy.delay(at(0), at(0)), Some(Duration::from_millis(400)));
    }
}
