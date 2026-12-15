//! Sequencing and concurrency for renders that run off the reactive thread.
//!
//! A view renders a diagram when its text, theme or size changes. Doing that inside the
//! reactive update holds the whole frame for as long as Merman takes, so the component moves
//! the work to a blocking thread and keeps two invariants here, away from the UI plumbing:
//!
//! * **Only the newest request may commit.** [`Seq`] numbers requests; a result that arrives
//!   after a newer one was issued is dropped, no matter how it finished. The text a view is
//!   showing must never go backwards.
//! * **Only a few renders run at once.** [`gate`] is a counting gate: a transcript scrolling
//!   past ten diagrams queues them instead of starting ten layouts, and a queued render leaves
//!   the queue as soon as its caller cancels it.

use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// How many background renders may run at once by default.
///
/// Two keeps one diagram responsive while a second is laid out; the ceiling matters on mobile,
/// where the blocking pool has fewer cores to spend.
pub const MAX_CONCURRENT_RENDERS: usize = 2;

/// How often a queued render re-checks whether it was cancelled while waiting.
const CANCEL_POLL: Duration = Duration::from_millis(25);

/// The newest request a view has made.
///
/// `claim()` takes a number, `is_current()` says whether a finished result still belongs to the
/// newest request. A render started before a newer request must not write its result.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Seq {
    sent: u64,
}

impl Seq {
    /// Takes the next request number, starting at 1.
    pub fn claim(&mut self) -> u64 {
        self.sent += 1;
        self.sent
    }

    /// Whether `seq` is still the newest request.
    pub fn is_current(self, seq: u64) -> bool {
        seq != 0 && seq == self.sent
    }

    /// The last claimed number (`0` before the first request).
    pub fn sent(self) -> u64 {
        self.sent
    }
}

/// A counting gate with a cancellation-aware wait.
#[derive(Debug)]
pub struct RenderGate {
    permits: usize,
    running: Mutex<usize>,
    ready: Condvar,
}

impl RenderGate {
    /// A gate that lets `permits` renders run at once (`0` is treated as `1`).
    pub const fn new(permits: usize) -> Self {
        Self {
            permits: if permits == 0 { 1 } else { permits },
            running: Mutex::new(0),
            ready: Condvar::new(),
        }
    }

    /// Waits for a slot, or gives up when `cancelled()` turns true.
    ///
    /// The returned permit releases its slot when dropped. `None` means the caller gave up
    /// while queued: nothing was started, and nothing needs to be cleaned up.
    pub fn acquire(&self, cancelled: impl Fn() -> bool) -> Option<RenderPermit<'_>> {
        let mut running = self
            .running
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if *running < self.permits {
                *running += 1;
                return Some(RenderPermit { gate: self });
            }
            if cancelled() {
                return None;
            }
            running = match self.ready.wait_timeout(running, CANCEL_POLL) {
                Ok((guard, _)) => guard,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }

    /// How many renders hold a slot right now.
    pub fn running(&self) -> usize {
        *self
            .running
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn release(&self) {
        let mut running = self
            .running
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *running = running.saturating_sub(1);
        drop(running);
        self.ready.notify_one();
    }
}

/// One render's turn inside the gate.
#[derive(Debug)]
pub struct RenderPermit<'a> {
    gate: &'a RenderGate,
}

impl Drop for RenderPermit<'_> {
    fn drop(&mut self) {
        self.gate.release();
    }
}

/// The process-wide gate every view render passes through.
pub fn gate() -> &'static RenderGate {
    static GATE: RenderGate = RenderGate::new(MAX_CONCURRENT_RENDERS);
    &GATE
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn only_the_newest_request_is_current() {
        let mut seq = Seq::default();
        assert!(!seq.is_current(0));
        let first = seq.claim();
        assert!(seq.is_current(first));
        let second = seq.claim();
        assert!(!seq.is_current(first), "an older result is stale");
        assert!(seq.is_current(second));
        assert_eq!(seq.sent(), second);
    }

    #[test]
    fn a_gate_hands_out_at_most_its_permits() {
        let gate = Arc::new(RenderGate::new(2));
        let a = gate.acquire(|| false).expect("first slot");
        let b = gate.acquire(|| false).expect("second slot");
        assert_eq!(gate.running(), 2);

        // The third waits until one goes.
        let seen = Arc::new(AtomicUsize::new(0));
        let watcher = Arc::clone(&seen);
        let shared = Arc::clone(&gate);
        let waiter = std::thread::spawn(move || {
            let _permit = shared
                .acquire(|| false)
                .expect("third slot after a release");
            watcher.fetch_add(1, Ordering::SeqCst);
        });
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(seen.load(Ordering::SeqCst), 0, "the third render waits");
        drop(a);
        waiter.join().expect("waiter finishes");
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        drop(b);
        assert_eq!(gate.running(), 0);
    }

    #[test]
    fn a_queued_render_leaves_when_it_is_cancelled() {
        let gate = RenderGate::new(1);
        let held = gate.acquire(|| false).expect("slot");
        let started = std::time::Instant::now();
        let permit = gate.acquire(|| started.elapsed() > Duration::from_millis(30));
        assert!(permit.is_none(), "a cancelled waiter does not get a slot");
        assert!(started.elapsed() < Duration::from_secs(1));
        drop(held);
        assert_eq!(gate.running(), 0);
    }
}
