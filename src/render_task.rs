//! Sequencing, bounded scheduling, in-flight deduplication and concurrency for renders that
//! run off the reactive thread.
//!
//! A view renders a diagram when its text, theme or size changes. Doing that inside the
//! reactive update holds the whole frame for as long as Merman takes, so the component submits
//! the work to [`scheduler()`] and keeps three invariants here, away from the UI plumbing:
//!
//! * **Only the newest request may commit.** [`Seq`] numbers requests; a result that arrives
//!   after a newer one was issued is dropped, no matter how it finished. The text a view is
//!   showing must never go backwards.
//! * **Only a few renders run at once, without parking the host pool.** [`RenderScheduler`]
//!   runs [`MAX_CONCURRENT_RENDERS`] dedicated worker threads behind a bounded queue
//!   ([`MAX_QUEUED_RENDERS`]), so waiting renders never occupy `nsh_core::blocking` threads.
//! * **Identical in-flight renders are shared.** If two views request the same diagram while
//!   it is queued or running, they subscribe to the same job; the underlying [`OperationControl`]
//!   is only cancelled once every subscriber drops.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use crate::cache::{in_flight_hash, same_in_flight_request};
use crate::diagnostic::Diagnostic;
use crate::engine::{self, OperationControl, RenderedDiagram};
use crate::error::RenderError;
use crate::options::RenderOptions;

/// How many background renders may run at once by default.
///
/// Two keeps one diagram responsive while a second is laid out; the ceiling matters on mobile,
/// where the device has fewer cores to spend.
pub const MAX_CONCURRENT_RENDERS: usize = 2;

/// Maximum number of queued (not yet running) render jobs in [`RenderScheduler`].
pub const MAX_QUEUED_RENDERS: usize = 128;

/// How often a queued render re-checks whether it was cancelled while waiting.
const CANCEL_POLL: Duration = Duration::from_millis(25);

/// Result produced by a scheduled render (plus an optional parser diagnostic on failure).
#[derive(Debug, Clone)]
pub struct ScheduledOutcome {
    pub result: Result<Arc<RenderedDiagram>, RenderError>,
    pub diagnostic: Option<Diagnostic>,
}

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

struct SubscriberSlot {
    outcome: Option<ScheduledOutcome>,
    waker: Option<Waker>,
    dropped: bool,
}

struct InFlightJob {
    id: u64,
    hash: u64,
    source: String,
    options: RenderOptions,
    streaming: bool,
    control: OperationControl,
    subscribers: Mutex<Vec<Arc<Mutex<SubscriberSlot>>>>,
}

impl InFlightJob {
    fn active_subscribers(&self) -> usize {
        self.subscribers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .len()
    }

    fn finish(&self, outcome: ScheduledOutcome) {
        let slots = {
            let mut guard = self.subscribers.lock().unwrap_or_else(|p| p.into_inner());
            std::mem::take(&mut *guard)
        };
        for slot in slots {
            let mut s = slot.lock().unwrap_or_else(|p| p.into_inner());
            if !s.dropped {
                s.outcome = Some(outcome.clone());
                if let Some(waker) = s.waker.take() {
                    drop(s);
                    waker.wake();
                }
            }
        }
    }
}

struct SchedulerState {
    next_id: u64,
    queue: VecDeque<Arc<InFlightJob>>,
    active: Vec<Arc<InFlightJob>>,
    workers_started: usize,
}

/// Bounded background render scheduler with in-flight deduplication and subscriber-tracked
/// cancellation.
pub struct RenderScheduler {
    max_workers: usize,
    max_queued: usize,
    state: Mutex<SchedulerState>,
    #[cfg(test)]
    fail_spawn: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    panic_render: std::sync::atomic::AtomicBool,
    wake_worker: Condvar,
}

/// Awaitable handle for a scheduled render. Dropping this handle unsubscribes the caller; if
/// no other subscriber remains, the underlying render is cancelled.
pub struct RenderSubscription {
    scheduler: &'static RenderScheduler,
    job: Option<Arc<InFlightJob>>,
    slot: Arc<Mutex<SubscriberSlot>>,
    ready_outcome: Option<ScheduledOutcome>,
}

impl RenderSubscription {
    fn immediate(scheduler: &'static RenderScheduler, outcome: ScheduledOutcome) -> Self {
        Self {
            scheduler,
            job: None,
            slot: Arc::new(Mutex::new(SubscriberSlot {
                outcome: None,
                waker: None,
                dropped: true,
            })),
            ready_outcome: Some(outcome),
        }
    }
}

impl Future for RenderSubscription {
    type Output = ScheduledOutcome;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(outcome) = self.ready_outcome.take() {
            return Poll::Ready(outcome);
        }
        let mut slot = self.slot.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(outcome) = slot.outcome.take() {
            return Poll::Ready(outcome);
        }
        slot.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl Drop for RenderSubscription {
    fn drop(&mut self) {
        {
            let mut slot = self.slot.lock().unwrap_or_else(|p| p.into_inner());
            slot.dropped = true;
            slot.waker = None;
        }
        if let Some(job) = self.job.take() {
            self.scheduler.release_subscriber(&job, &self.slot);
        }
    }
}

impl RenderScheduler {
    fn new(max_workers: usize, max_queued: usize) -> Self {
        Self {
            max_workers: max_workers.max(1),
            max_queued: max_queued.max(1),
            state: Mutex::new(SchedulerState {
                next_id: 1,
                queue: VecDeque::new(),
                active: Vec::new(),
                workers_started: 0,
            }),
            #[cfg(test)]
            fail_spawn: false.into(),
            #[cfg(test)]
            panic_render: false.into(),
            wake_worker: Condvar::new(),
        }
    }

    /// Schedules a render on the background worker pool, deduplicating identical in-flight
    /// requests.
    pub fn schedule(
        &'static self,
        source: String,
        options: RenderOptions,
        streaming: bool,
    ) -> RenderSubscription {
        let hash = in_flight_hash(&source, &options);
        let slot = Arc::new(Mutex::new(SubscriberSlot {
            outcome: None,
            waker: None,
            dropped: false,
        }));

        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if let Err(err) = self.ensure_workers_locked(&mut state) {
            return RenderSubscription::immediate(
                self,
                ScheduledOutcome {
                    result: Err(RenderError::Engine(format!(
                        "cannot start render worker: {err}"
                    ))),
                    diagnostic: None,
                },
            );
        }

        // Deduplicate against currently running or queued jobs with the exact same request
        // (and compatible streaming diagnostic mode).
        if let Some(existing) = state
            .active
            .iter()
            .chain(state.queue.iter())
            .find(|job| {
                job.hash == hash
                    && job.streaming == streaming
                    && !job.control.is_cancelled()
                    && same_in_flight_request(&job.source, &job.options, &source, &options)
            })
            .cloned()
        {
            existing
                .subscribers
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(Arc::clone(&slot));
            return RenderSubscription {
                scheduler: self,
                job: Some(existing),
                slot,
                ready_outcome: None,
            };
        }

        if state.queue.len() >= self.max_queued {
            return RenderSubscription::immediate(
                self,
                ScheduledOutcome {
                    result: Err(RenderError::Engine(format!(
                        "render queue full ({} pending renders)",
                        self.max_queued
                    ))),
                    diagnostic: None,
                },
            );
        }

        let id = state.next_id;
        state.next_id += 1;
        // Attach the per-render deadline only when a worker actually starts executing this
        // job, so bursts of queued renders do not time out while waiting in the queue.
        let control = OperationControl::new();
        let job = Arc::new(InFlightJob {
            id,
            hash,
            source,
            options,
            streaming,
            control,
            subscribers: Mutex::new(vec![Arc::clone(&slot)]),
        });
        state.queue.push_back(Arc::clone(&job));
        drop(state);
        self.wake_worker.notify_one();

        RenderSubscription {
            scheduler: self,
            job: Some(job),
            slot,
            ready_outcome: None,
        }
    }

    fn release_subscriber(&self, job: &InFlightJob, slot: &Arc<Mutex<SubscriberSlot>>) {
        // Serialize the last removal with schedule() joining this job.
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut slots = job.subscribers.lock().unwrap_or_else(|p| p.into_inner());
        let Some(index) = slots.iter().position(|s| Arc::ptr_eq(s, slot)) else {
            return; // finish() already took the subscribers.
        };
        slots.swap_remove(index);
        if slots.is_empty() {
            job.control.cancel();
            state.queue.retain(|queued| queued.id != job.id);
        }
    }

    fn ensure_workers_locked(&'static self, state: &mut SchedulerState) -> std::io::Result<()> {
        while state.workers_started < self.max_workers {
            let index = state.workers_started;
            match self.spawn_worker(index) {
                Ok(_) => state.workers_started += 1,
                Err(err) if index == 0 => return Err(err),
                Err(_) => break, // Keep serving with fewer workers and retry next time.
            }
        }
        Ok(())
    }

    fn spawn_worker(&'static self, index: usize) -> std::io::Result<std::thread::JoinHandle<()>> {
        #[cfg(test)]
        if self
            .fail_spawn
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            return Err(std::io::Error::other("simulated spawn failure"));
        }
        std::thread::Builder::new()
            .name(format!("nsh-mermaid-worker-{index}"))
            .spawn(move || self.worker_loop())
    }

    fn worker_loop(&self) {
        loop {
            let job = {
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                loop {
                    if let Some(candidate) = state.queue.pop_front() {
                        if candidate.active_subscribers() == 0 || candidate.control.is_cancelled() {
                            continue;
                        }
                        state.active.push(Arc::clone(&candidate));
                        break candidate;
                    }
                    state = self
                        .wake_worker
                        .wait(state)
                        .unwrap_or_else(|p| p.into_inner());
                }
            };

            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                #[cfg(test)]
                assert!(
                    !self
                        .panic_render
                        .swap(false, std::sync::atomic::Ordering::Relaxed),
                    "simulated render panic"
                );
                let run_control = match job.options.limits.timeout {
                    Some(timeout) => job.control.clone().with_deadline(timeout),
                    None => job.control.clone(),
                };
                let result = engine::render_mermaid_shared_controlled(
                    &job.source,
                    &job.options,
                    &run_control,
                );
                let diagnostic = match &result {
                    Err(RenderError::Engine(_)) if !job.streaming => {
                        crate::diagnostic::diagnose_with_control(&job.source, &run_control)
                    }
                    _ => None,
                };

                ScheduledOutcome { result, diagnostic }
            }))
            .unwrap_or_else(|_| ScheduledOutcome {
                result: Err(RenderError::Engine("render worker panicked".into())),
                diagnostic: None,
            });
            {
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                state.active.retain(|active| active.id != job.id);
            }

            job.finish(outcome);
        }
    }

    /// Number of queued (not yet started) jobs.
    pub fn queued_len(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .queue
            .len()
    }

    /// Number of currently executing jobs.
    pub fn active_len(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .active
            .len()
    }
}

/// Process-wide render scheduler shared across all `MermaidView` instances.
pub fn scheduler() -> &'static RenderScheduler {
    static SCHEDULER: OnceLock<RenderScheduler> = OnceLock::new();
    SCHEDULER.get_or_init(|| RenderScheduler::new(MAX_CONCURRENT_RENDERS, MAX_QUEUED_RENDERS))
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

    #[test]
    fn scheduler_rejects_when_queue_is_full() {
        let sched = Box::leak(Box::new(RenderScheduler::new(1, 2)));
        {
            let mut state = sched.state.lock().unwrap_or_else(|p| p.into_inner());
            state.workers_started = 1;
        }

        let opts = RenderOptions::default();
        let _s1 = sched.schedule("flowchart LR\n  A --> B".into(), opts.clone(), false);
        let _s2 = sched.schedule("flowchart LR\n  B --> C".into(), opts.clone(), false);
        assert_eq!(sched.queued_len(), 2);

        // Identical request deduplicates instead of hitting the queue limit.
        let s1_dup = sched.schedule("flowchart LR\n  A --> B".into(), opts.clone(), false);
        assert_eq!(sched.queued_len(), 2);
        drop(s1_dup);
        assert_eq!(sched.queued_len(), 2, "one subscriber remains on job 1");

        // A third distinct request exceeds `max_queued` (2) and fails immediately.
        let mut overflow = sched.schedule("flowchart LR\n  C --> D".into(), opts, false);
        let outcome = overflow
            .ready_outcome
            .take()
            .expect("overflow returns an immediate error");
        assert!(matches!(outcome.result, Err(RenderError::Engine(_))));
    }

    #[test]
    fn scheduler_cancels_only_when_last_subscriber_drops() {
        let sched = Box::leak(Box::new(RenderScheduler::new(1, 8)));
        {
            let mut state = sched.state.lock().unwrap_or_else(|p| p.into_inner());
            state.workers_started = 1;
        }

        let opts = RenderOptions::default();
        let sub1 = sched.schedule("flowchart LR\n  A --> B".into(), opts.clone(), false);
        let sub2 = sched.schedule("flowchart LR\n  A --> B".into(), opts, false);
        let job = Arc::clone(sub1.job.as_ref().expect("job attached"));
        assert_eq!(job.active_subscribers(), 2);
        assert_eq!(sched.queued_len(), 1);

        drop(sub1);
        assert_eq!(job.active_subscribers(), 1);
        assert!(!job.control.is_cancelled());
        assert_eq!(sched.queued_len(), 1);

        drop(sub2);
        assert_eq!(job.active_subscribers(), 0);
        assert!(job.control.is_cancelled());
        assert_eq!(sched.queued_len(), 0);
    }

    #[test]
    fn worker_recovers_after_spawn_failure_and_render_panic() {
        let sched = Box::leak(Box::new(RenderScheduler::new(1, 2)));
        let submit = || sched.schedule(String::new(), RenderOptions::default(), false);
        sched.fail_spawn.store(true, Ordering::Relaxed);
        let failed = submit().ready_outcome.take().expect("immediate error");
        assert!(matches!(failed.result, Err(RenderError::Engine(_))));
        assert_eq!(sched.queued_len(), 0);

        let wait = |mut sub: RenderSubscription| {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            let mut cx = Context::from_waker(Waker::noop());
            loop {
                if let Poll::Ready(outcome) = Pin::new(&mut sub).poll(&mut cx) {
                    return outcome.result;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "worker did not finish"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        sched.panic_render.store(true, Ordering::Relaxed);
        assert!(matches!(wait(submit()), Err(RenderError::Engine(_))));
        assert_eq!(sched.active_len(), 0);
        assert!(matches!(wait(submit()), Err(RenderError::EmptySource)));
    }
}
