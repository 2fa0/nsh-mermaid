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
//! * **What the user is looking at renders first.** The queue is priority-ordered
//!   ([`RenderPriority`]) with an aging rule, so a diagram that is being generated now does not
//!   wait behind a hundred historical ones, and a historical one does not starve either.
//! * **Identical in-flight renders are shared.** If two views request the same diagram while
//!   it is queued or running, they subscribe to the same job; the underlying [`OperationControl`]
//!   is only cancelled once every subscriber drops.

use std::cmp::Reverse;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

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

/// How long a queued render waits before it is lifted one priority tier.
///
/// Aging stops at Visible. Interactive jobs retain precedence until older jobs expire.
pub const PRIORITY_AGING: Duration = Duration::from_millis(750);

/// How long a render may sit in the queue before it is dropped instead of run.
///
/// A result that arrives after this long describes text the host has very likely replaced, and
/// running it would only delay the renders that are still on screen.
pub const MAX_QUEUE_WAIT: Duration = Duration::from_secs(10);

/// How often a queued render re-checks whether it was cancelled while waiting.
const CANCEL_POLL: Duration = Duration::from_millis(25);

/// Which queued render runs first.
///
/// Ordered from least to most urgent, so `priority` comparisons and `Ord` agree:
/// [`Prefetch`](Self::Prefetch) < [`Normal`](Self::Normal) < [`Visible`](Self::Visible) <
/// [`Interactive`](Self::Interactive). The numeric order is part of the type: aging works by
/// stepping a job up these tiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(u8)]
pub enum RenderPriority {
    /// Speculative work: a diagram the host renders ahead of scrolling.
    Prefetch = 0,
    /// A mounted view that is not on screen right now.
    #[default]
    Normal = 1,
    /// A mounted view the host believes is on screen (the `MermaidView` default).
    Visible = 2,
    /// Work the user is waiting on: the fence being generated, a fullscreen retry, an export.
    Interactive = 3,
}

impl RenderPriority {
    /// The tier aging lifts a job to at most.
    ///
    /// [`Interactive`](Self::Interactive) is deliberately above it: work someone is waiting on
    /// right now must outrank a backlog however old that backlog is, or a transcript would push
    /// the live diagram to the back of the queue again — just 2.25 s later instead of 750 ms.
    pub const AGING_CEILING: Self = Self::Visible;

    /// Its place in the order, `0` for [`Prefetch`](Self::Prefetch).
    pub const fn index(self) -> u8 {
        self as u8
    }

    /// The tier at `index`, saturating at [`Interactive`](Self::Interactive).
    pub const fn from_index(index: u8) -> Self {
        match index {
            0 => Self::Prefetch,
            1 => Self::Normal,
            2 => Self::Visible,
            _ => Self::Interactive,
        }
    }

    /// This tier, raised by `steps` of aging, never past [`AGING_CEILING`](Self::AGING_CEILING).
    ///
    /// A tier already at or above the ceiling is left alone: aging only ever lifts work, it must
    /// never pull [`Interactive`](Self::Interactive) down to [`Visible`](Self::Visible).
    const fn uplifted(self, steps: u32) -> Self {
        if self.index() >= Self::AGING_CEILING.index() {
            return self;
        }
        let steps = if steps > 3 { 3 } else { steps } as u8;
        let index = self.index().saturating_add(steps);
        Self::from_index(if index > Self::AGING_CEILING.index() {
            Self::AGING_CEILING.index()
        } else {
            index
        })
    }
}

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

/// The gate PNG rasterization passes through.
///
/// One raster at a time: a full RGBA buffer costs more than a layout, and two exports running
/// together are two buffers at peak. Separate from [`gate`] so an export never takes a slot a
/// visible diagram needs.
pub fn raster_gate() -> &'static RenderGate {
    static GATE: RenderGate = RenderGate::new(1);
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
    /// Its tier. A second subscriber may be more urgent than the first, so joining a queued job
    /// can raise it (never lower it).
    priority: std::sync::atomic::AtomicU8,
    queued_at: Instant,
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

    /// The tier it was queued at (possibly raised by a later subscriber).
    fn priority(&self) -> RenderPriority {
        RenderPriority::from_index(self.priority.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Its priority, lifted one tier per [`PRIORITY_AGING`] it has waited.
    ///
    /// Stepping rather than jumping matters: if every job older than the window became
    /// [`Interactive`](RenderPriority::Interactive) at once, a backlog would flatten into one
    /// tier after 750 ms and the queue would be FIFO again — exactly when a live diagram needs
    /// to get in front of a transcript's worth of history. The ceiling is
    /// [`RenderPriority::AGING_CEILING`], so aged work still cannot pass what a user is waiting
    /// on, and the worst case for a queued job is two windows.
    fn effective_priority(&self, now: Instant) -> RenderPriority {
        let waited = now.saturating_duration_since(self.queued_at);
        let steps = (waited.as_millis() / PRIORITY_AGING.as_millis().max(1)) as u32;
        self.priority().uplifted(steps)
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
    workers: Vec<std::thread::JoinHandle<()>>,
    shutdown: bool,
}

struct SchedulerInner {
    max_workers: usize,
    max_queued: usize,
    max_queue_wait: Duration,
    state: Mutex<SchedulerState>,
    #[cfg(test)]
    fail_spawn: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    panic_render: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    live_workers: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    diagnostic_parses: std::sync::atomic::AtomicUsize,
    wake_worker: Condvar,
}

/// Bounded background render scheduler with in-flight deduplication and subscriber-tracked
/// cancellation.
///
/// Dropping a non-global [`RenderScheduler`] signals its worker threads to stop, cancels any
/// queued or in-flight work, and joins the worker threads cleanly.
pub struct RenderScheduler {
    inner: Arc<SchedulerInner>,
}

impl Drop for RenderScheduler {
    fn drop(&mut self) {
        let (queued, workers) = {
            let mut state = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
            state.shutdown = true;
            for job in &state.active {
                job.control.cancel();
            }
            let queued: Vec<_> = state.queue.drain(..).collect();
            for job in &queued {
                job.control.cancel();
            }
            let workers = std::mem::take(&mut state.workers);
            (queued, workers)
        };
        self.inner.wake_worker.notify_all();
        for job in queued {
            job.finish(ScheduledOutcome {
                result: Err(RenderError::Cancelled),
                diagnostic: None,
            });
        }
        let current = std::thread::current().id();
        for handle in workers {
            if handle.thread().id() != current {
                let _ = handle.join();
            }
        }
    }
}

/// Awaitable handle for a scheduled render. Dropping this handle unsubscribes the caller; if
/// no other subscriber remains, the underlying render is cancelled.
pub struct RenderSubscription {
    scheduler: Weak<SchedulerInner>,
    job: Option<Arc<InFlightJob>>,
    slot: Arc<Mutex<SubscriberSlot>>,
    ready_outcome: Option<ScheduledOutcome>,
}

impl RenderSubscription {
    fn immediate(outcome: ScheduledOutcome) -> Self {
        Self {
            scheduler: Weak::new(),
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
        if let Some(job) = self.job.take()
            && let Some(inner) = self.scheduler.upgrade()
        {
            inner.release_subscriber(&job, &self.slot);
        }
    }
}

impl SchedulerInner {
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

    fn ensure_workers_locked(self: &Arc<Self>, state: &mut SchedulerState) -> std::io::Result<()> {
        while state.workers_started < self.max_workers {
            let index = state.workers_started;
            match self.spawn_worker(index) {
                Ok(handle) => {
                    state.workers.push(handle);
                    state.workers_started += 1;
                }
                Err(err) if index == 0 => return Err(err),
                Err(_) => break, // Keep serving with fewer workers and retry next time.
            }
        }
        Ok(())
    }

    fn spawn_worker(
        self: &Arc<Self>,
        index: usize,
    ) -> std::io::Result<std::thread::JoinHandle<()>> {
        #[cfg(test)]
        if self
            .fail_spawn
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            return Err(std::io::Error::other("simulated spawn failure"));
        }
        let inner = Arc::clone(self);
        std::thread::Builder::new()
            .name(format!("nsh-mermaid-worker-{index}"))
            .spawn(move || inner.worker_loop())
    }

    fn worker_loop(self: Arc<Self>) {
        #[cfg(test)]
        struct WorkerCounter(Arc<SchedulerInner>);
        #[cfg(test)]
        impl Drop for WorkerCounter {
            fn drop(&mut self) {
                self.0
                    .live_workers
                    .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
        #[cfg(test)]
        let _worker_counter = {
            self.live_workers
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            WorkerCounter(Arc::clone(&self))
        };

        loop {
            let job = {
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                loop {
                    if state.shutdown {
                        return;
                    }
                    if let Some(index) =
                        next_job_index(&state.queue, Instant::now(), self.max_queue_wait)
                    {
                        let candidate = state
                            .queue
                            .remove(index)
                            .expect("the selected index is in the queue");
                        if candidate.active_subscribers() == 0 || candidate.control.is_cancelled() {
                            continue;
                        }
                        // A render that waited this long is describing text the host has moved
                        // past; drop it rather than delay what is on screen now. The subscribers
                        // are woken without the queue lock held: a host polled on its own
                        // executor may answer by scheduling the next render.
                        let waited = candidate.queued_at.elapsed();
                        if waited >= self.max_queue_wait {
                            drop(state);
                            candidate.finish(ScheduledOutcome {
                                result: Err(RenderError::QueueTimeout {
                                    waited_ms: waited.as_millis() as u64,
                                }),
                                diagnostic: None,
                            });
                            state = self.state.lock().unwrap_or_else(|p| p.into_inner());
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

            #[cfg(test)]
            let before = crate::diagnostic::diagnose_parse_count();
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
                let (result, diagnostic) = match engine::render_mermaid_shared_controlled_diagnosed(
                    &job.source,
                    &job.options,
                    &run_control,
                ) {
                    Ok(diagram) => (Ok(diagram), None),
                    Err(failure) => {
                        let diagnostic = if job.streaming {
                            None
                        } else {
                            crate::diagnostic::resolve_failure_diagnostic(
                                &job.source,
                                &failure.error,
                                failure.diagnostic,
                                &run_control,
                            )
                        };
                        (Err(failure.error), diagnostic)
                    }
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

            #[cfg(test)]
            self.diagnostic_parses.fetch_add(
                crate::diagnostic::diagnose_parse_count() - before,
                std::sync::atomic::Ordering::Relaxed,
            );
            job.finish(outcome);
        }
    }

    fn queued_len(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .queue
            .len()
    }

    fn active_len(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .active
            .len()
    }
}

impl RenderScheduler {
    fn new(max_workers: usize, max_queued: usize) -> Self {
        Self::with_max_queue_wait(max_workers, max_queued, MAX_QUEUE_WAIT)
    }

    fn with_max_queue_wait(
        max_workers: usize,
        max_queued: usize,
        max_queue_wait: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(SchedulerInner {
                max_workers: max_workers.max(1),
                max_queued: max_queued.max(1),
                max_queue_wait,
                state: Mutex::new(SchedulerState {
                    next_id: 1,
                    queue: VecDeque::new(),
                    active: Vec::new(),
                    workers_started: 0,
                    workers: Vec::new(),
                    shutdown: false,
                }),
                #[cfg(test)]
                fail_spawn: false.into(),
                #[cfg(test)]
                panic_render: false.into(),
                #[cfg(test)]
                live_workers: std::sync::atomic::AtomicUsize::new(0),
                #[cfg(test)]
                diagnostic_parses: Default::default(),
                wake_worker: Condvar::new(),
            }),
        }
    }

    /// Schedules a render on the background worker pool at [`RenderPriority::Normal`],
    /// deduplicating identical in-flight requests.
    pub fn schedule(
        &self,
        source: String,
        options: RenderOptions,
        streaming: bool,
    ) -> RenderSubscription {
        self.schedule_with_priority(source, options, streaming, RenderPriority::Normal)
    }

    /// Schedules a render with an explicit priority.
    ///
    /// Identical in-flight requests are still shared, whatever their priority: a job already
    /// running for the same diagram is better than a second copy of it. When the queue is full,
    /// a job of higher priority displaces the least important queued one instead of failing;
    /// the displaced subscribers receive [`RenderError::QueueFull`].
    pub fn schedule_with_priority(
        &self,
        source: String,
        options: RenderOptions,
        streaming: bool,
        priority: RenderPriority,
    ) -> RenderSubscription {
        let hash = in_flight_hash(&source, &options);
        let slot = Arc::new(Mutex::new(SubscriberSlot {
            outcome: None,
            waker: None,
            dropped: false,
        }));

        let mut state = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());
        if let Err(err) = self.inner.ensure_workers_locked(&mut state) {
            return RenderSubscription::immediate(ScheduledOutcome {
                result: Err(RenderError::Engine(format!(
                    "cannot start render worker: {err}"
                ))),
                diagnostic: None,
            });
        }

        // Deduplicate against currently running or queued jobs with the exact same request
        // (and compatible streaming diagnostic mode).
        let existing = state
            .active
            .iter()
            .chain(state.queue.iter())
            .find(|job| {
                job.hash == hash
                    && job.streaming == streaming
                    && !job.control.is_cancelled()
                    && same_in_flight_request(&job.source, &job.options, &source, &options)
            })
            .cloned();
        if let Some(existing) = existing {
            // A more urgent subscriber must not inherit the queued job's lower tier, or an
            // export could join a prefetch and be dropped behind the same work it should lead.
            existing
                .priority
                .fetch_max(priority.index(), std::sync::atomic::Ordering::Relaxed);
            existing
                .subscribers
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(Arc::clone(&slot));
            return RenderSubscription {
                scheduler: Arc::downgrade(&self.inner),
                job: Some(existing),
                slot,
                ready_outcome: None,
            };
        }

        let mut displaced = None;
        if state.queue.len() >= self.inner.max_queued {
            // Make room only when this request outranks something already waiting. Only
            // speculative work is displaceable: failing a new request is better than turning a
            // diagram the user can see into an error because something else wanted its slot.
            let now = Instant::now();
            let weakest = state
                .queue
                .iter()
                .enumerate()
                .filter(|(_, job)| job.effective_priority(now) < RenderPriority::Visible)
                .min_by_key(|(_, job)| (job.effective_priority(now), Reverse(job.queued_at)))
                .map(|(index, job)| (index, job.effective_priority(now)));
            match weakest {
                Some((index, queued_priority)) if priority > queued_priority => {
                    displaced = state.queue.remove(index);
                }
                _ => {
                    return RenderSubscription::immediate(ScheduledOutcome {
                        result: Err(RenderError::QueueFull {
                            queued: state.queue.len(),
                            limit: self.inner.max_queued,
                        }),
                        diagnostic: None,
                    });
                }
            }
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
            priority: std::sync::atomic::AtomicU8::new(priority.index()),
            queued_at: Instant::now(),
            control,
            subscribers: Mutex::new(vec![Arc::clone(&slot)]),
        });
        state.queue.push_back(Arc::clone(&job));
        drop(state);
        self.inner.wake_worker.notify_one();
        // A subscriber can schedule again from wake(). Publish the replacement first.
        if let Some(old) = displaced {
            old.finish(ScheduledOutcome {
                result: Err(RenderError::QueueFull {
                    queued: self.inner.max_queued,
                    limit: self.inner.max_queued,
                }),
                diagnostic: None,
            });
        }

        RenderSubscription {
            scheduler: Arc::downgrade(&self.inner),
            job: Some(job),
            slot,
            ready_outcome: None,
        }
    }

    /// Number of queued (not yet started) jobs.
    pub fn queued_len(&self) -> usize {
        self.inner.queued_len()
    }

    /// Number of currently executing jobs.
    pub fn active_len(&self) -> usize {
        self.inner.active_len()
    }
}

/// Index of the job a worker should take next.
///
/// The queue stays in insertion order. Drain expired jobs before ranking live ones.
fn next_job_index(
    queue: &VecDeque<Arc<InFlightJob>>,
    now: Instant,
    max_wait: Duration,
) -> Option<usize> {
    if now.saturating_duration_since(queue.front()?.queued_at) >= max_wait {
        return Some(0);
    }
    queue
        .iter()
        .enumerate()
        .min_by_key(|(_, job)| (Reverse(job.effective_priority(now)), job.queued_at))
        .map(|(index, _)| index)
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

    /// Polls a subscription to completion, the way a spawned task would.
    fn block_on(mut sub: RenderSubscription) -> ScheduledOutcome {
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(outcome) = Pin::new(&mut sub).poll(&mut cx) {
                return outcome;
            }
            assert!(Instant::now() < deadline, "worker did not finish");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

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
        let sched = RenderScheduler::new(1, 2);
        {
            let mut state = sched.inner.state.lock().unwrap_or_else(|p| p.into_inner());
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

        // A third distinct request at the same priority exceeds `max_queued` (2) and fails
        // immediately with the structured error, not a generic engine failure.
        let mut overflow = sched.schedule("flowchart LR\n  C --> D".into(), opts, false);
        let outcome = overflow
            .ready_outcome
            .take()
            .expect("overflow returns an immediate error");
        assert!(matches!(
            outcome.result,
            Err(RenderError::QueueFull {
                queued: 2,
                limit: 2
            })
        ));
    }

    /// A user-facing render must not wait behind a transcript's worth of prefetch work, and a
    /// prefetch must not starve forever either.
    #[test]
    fn the_queue_orders_by_priority_and_ages_the_oldest_job() {
        let picked = |queue: &VecDeque<Arc<InFlightJob>>, now: Instant| {
            queue[next_job_index(queue, now, MAX_QUEUE_WAIT).expect("a queued job")].id
        };
        let now = Instant::now();
        let mut queue = VecDeque::new();
        // Queued in the order a transcript mounts them: prefetch, normal, then the diagram the
        // user is watching generate.
        queue.push_back(queued_job(
            1,
            RenderPriority::Prefetch,
            now - Duration::from_millis(5),
        ));
        queue.push_back(queued_job(
            2,
            RenderPriority::Normal,
            now - Duration::from_millis(4),
        ));
        queue.push_back(queued_job(
            3,
            RenderPriority::Interactive,
            now - Duration::from_millis(1),
        ));
        assert_eq!(picked(&queue, now), 3, "the interactive render goes first");

        // One window later the prefetch is a Normal and the normal is a Visible; the diagram
        // someone is watching is still first.
        let one_window = now + PRIORITY_AGING;
        assert_eq!(
            queue[0].effective_priority(one_window),
            RenderPriority::Normal
        );
        assert_eq!(
            queue[1].effective_priority(one_window),
            RenderPriority::Visible
        );
        assert_eq!(picked(&queue, one_window), 3);

        // Two windows later the prefetch has caught up to Visible and outranks the fresh
        // Normal it used to sit behind.
        let two_windows = now + PRIORITY_AGING * 2;
        assert_eq!(
            queue[0].effective_priority(two_windows),
            RenderPriority::Visible
        );
        let mut fresh = VecDeque::new();
        fresh.push_back(queued_job(
            4,
            RenderPriority::Prefetch,
            now - PRIORITY_AGING * 2,
        ));
        fresh.push_back(queued_job(5, RenderPriority::Normal, now));
        assert_eq!(
            picked(&fresh, now),
            4,
            "an aged prefetch outranks fresh normal work"
        );

        // Within one priority the oldest goes first.
        let mut queue = VecDeque::new();
        queue.push_back(queued_job(
            6,
            RenderPriority::Visible,
            now - Duration::from_millis(50),
        ));
        queue.push_back(queued_job(
            7,
            RenderPriority::Visible,
            now - Duration::from_millis(10),
        ));
        assert_eq!(picked(&queue, now), 6);
    }

    /// The regression the whole priority feature exists for: a transcript's worth of history
    /// that has been waiting long enough must not push the diagram being generated now to the
    /// back of the queue.
    #[test]
    fn a_live_diagram_outranks_a_backlog_however_old_it_is() {
        let now = Instant::now();
        let mut queue = VecDeque::new();
        for id in 0..100 {
            // Mounted history, waiting far past any aging window.
            queue.push_back(queued_job(
                id,
                RenderPriority::Visible,
                now - PRIORITY_AGING * 10,
            ));
        }
        queue.push_back(queued_job(100, RenderPriority::Interactive, now));

        let picked = next_job_index(&queue, now, MAX_QUEUE_WAIT).expect("a queued job");
        assert_eq!(
            queue[picked].id, 100,
            "the live diagram goes first, not last"
        );
        assert_eq!(
            queue[picked].effective_priority(now),
            RenderPriority::Interactive
        );
        assert!(
            queue[0].effective_priority(now) < RenderPriority::Interactive,
            "aged history stops below live work"
        );
    }

    /// A queued job, as the scheduler builds one.
    fn queued_job(id: u64, priority: RenderPriority, queued_at: Instant) -> Arc<InFlightJob> {
        Arc::new(InFlightJob {
            id,
            hash: id,
            source: format!("flowchart LR\n  A{id} --> B"),
            options: RenderOptions::default(),
            streaming: false,
            priority: std::sync::atomic::AtomicU8::new(priority.index()),
            queued_at,
            control: OperationControl::new(),
            subscribers: Mutex::new(vec![Arc::new(Mutex::new(SubscriberSlot {
                outcome: None,
                waker: None,
                dropped: false,
            }))]),
        })
    }

    /// A full queue still admits a more urgent request — but only by displacing speculative
    /// work. Turning a diagram the user can see into an error to make room is never the answer.
    #[test]
    fn expired_history_is_removed_before_new_interactive_work() {
        let now = Instant::now();
        let queue = VecDeque::from([
            queued_job(1, RenderPriority::Visible, now - MAX_QUEUE_WAIT),
            queued_job(2, RenderPriority::Interactive, now),
        ]);
        assert_eq!(
            next_job_index(&queue, now - Duration::from_millis(1), MAX_QUEUE_WAIT),
            Some(1)
        );
        assert_eq!(next_job_index(&queue, now, MAX_QUEUE_WAIT), Some(0));
    }

    #[test]
    fn displaced_subscriber_sees_the_replacement_when_woken() {
        struct Observe(Arc<SchedulerInner>, AtomicUsize);
        impl std::task::Wake for Observe {
            fn wake(self: Arc<Self>) {
                self.1.store(self.0.queued_len(), Ordering::SeqCst);
            }
        }
        let sched = RenderScheduler::new(1, 1);
        sched.inner.state.lock().unwrap().workers_started = 1;
        let mut old = sched.schedule("old".into(), RenderOptions::default(), false);
        let observer = Arc::new(Observe(Arc::clone(&sched.inner), AtomicUsize::new(0)));
        let waker = Waker::from(observer.clone());
        assert!(
            Pin::new(&mut old)
                .poll(&mut Context::from_waker(&waker))
                .is_pending()
        );
        let _new = sched.schedule_with_priority(
            "new".into(),
            RenderOptions::default(),
            false,
            RenderPriority::Interactive,
        );
        assert_eq!(observer.1.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn an_urgent_request_displaces_speculative_work_and_nothing_more() {
        let sched = RenderScheduler::new(1, 2);
        {
            let mut state = sched.inner.state.lock().unwrap_or_else(|p| p.into_inner());
            state.workers_started = 1;
        }
        let opts = RenderOptions::default();
        let prefetch = sched.schedule_with_priority(
            "flowchart LR\n  A --> B".into(),
            opts.clone(),
            false,
            RenderPriority::Prefetch,
        );
        let _visible = sched.schedule_with_priority(
            "flowchart LR\n  B --> C".into(),
            opts.clone(),
            false,
            RenderPriority::Visible,
        );
        assert_eq!(sched.queued_len(), 2);

        // The prefetch is displaced; the visible render keeps its place.
        let urgent = sched.schedule_with_priority(
            "flowchart LR\n  C --> D".into(),
            opts.clone(),
            false,
            RenderPriority::Interactive,
        );
        assert!(
            urgent.ready_outcome.is_none(),
            "the urgent request is queued"
        );
        assert_eq!(sched.queued_len(), 2);
        let displaced = block_on(prefetch);
        assert!(
            matches!(displaced.result, Err(RenderError::QueueFull { .. })),
            "the displaced subscriber is told, got {:?}",
            displaced.result
        );

        // With nothing speculative left, another urgent request is refused instead.
        let mut refused = sched.schedule_with_priority(
            "flowchart LR\n  D --> E".into(),
            opts,
            false,
            RenderPriority::Interactive,
        );
        let outcome = refused
            .ready_outcome
            .take()
            .expect("a full queue of visible work refuses");
        assert!(matches!(outcome.result, Err(RenderError::QueueFull { .. })));
    }

    /// A second, more urgent subscriber must not inherit the tier the job was queued at.
    #[test]
    fn joining_a_queued_request_raises_its_priority() {
        let sched = RenderScheduler::new(1, 8);
        {
            let mut state = sched.inner.state.lock().unwrap_or_else(|p| p.into_inner());
            state.workers_started = 1;
        }
        let opts = RenderOptions::default();
        let source = "flowchart LR\n  A --> B";
        let prefetch = sched.schedule_with_priority(
            source.into(),
            opts.clone(),
            false,
            RenderPriority::Prefetch,
        );
        let job = Arc::clone(prefetch.job.as_ref().expect("attached"));
        assert_eq!(job.priority(), RenderPriority::Prefetch);

        let _urgent = sched.schedule_with_priority(
            source.into(),
            opts.clone(),
            false,
            RenderPriority::Interactive,
        );
        assert_eq!(
            job.priority(),
            RenderPriority::Interactive,
            "the export joined the prefetch and lifted it"
        );
        assert_eq!(sched.queued_len(), 1, "still one shared job");
    }

    /// A queued render whose text the host has moved past is dropped instead of delaying what
    /// is on screen now. The first render is big enough that the second one is still waiting
    /// when the worker frees up.
    #[test]
    fn a_queued_render_past_the_queue_budget_is_dropped() {
        // A fresh scheduler waits the documented budget; the test then shrinks it so the drop
        // path is reached without a ten-second test.
        assert_eq!(
            RenderScheduler::new(1, 8).inner.max_queue_wait,
            MAX_QUEUE_WAIT
        );
        let sched = RenderScheduler::with_max_queue_wait(1, 8, Duration::ZERO);

        let busy = format!(
            "flowchart TD\n{}",
            (0..300)
                .map(|i| format!("  N{i}[Node {i}] --> N{}[Node {}]\n", i + 1, i + 1))
                .collect::<String>()
        );
        let first = sched.schedule(busy, RenderOptions::default(), false);
        let stale = sched.schedule(
            "flowchart LR\n  A --> B".into(),
            RenderOptions::default(),
            false,
        );

        match block_on(stale).result {
            Err(RenderError::QueueTimeout { waited_ms }) => {
                assert!(waited_ms < 60_000, "a plausible wait, got {waited_ms} ms");
            }
            other => panic!("the late render is dropped, got {other:?}"),
        }
        drop(first);
    }

    #[test]
    fn scheduler_cancels_only_when_last_subscriber_drops() {
        let sched = RenderScheduler::new(1, 8);
        {
            let mut state = sched.inner.state.lock().unwrap_or_else(|p| p.into_inner());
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
        let sched = RenderScheduler::new(1, 2);
        let submit = || sched.schedule(String::new(), RenderOptions::default(), false);
        sched.inner.fail_spawn.store(true, Ordering::Relaxed);
        let failed = submit().ready_outcome.take().expect("immediate error");
        assert!(matches!(failed.result, Err(RenderError::Engine(_))));
        assert_eq!(sched.queued_len(), 0);

        let wait = |sub: RenderSubscription| block_on(sub).result;
        sched.inner.panic_render.store(true, Ordering::Relaxed);
        assert!(matches!(wait(submit()), Err(RenderError::Engine(_))));
        assert_eq!(sched.active_len(), 0);
        assert!(matches!(wait(submit()), Err(RenderError::EmptySource)));
    }

    #[test]
    fn cancelling_one_subscriber_does_not_affect_sibling_subscriber() {
        let sched = RenderScheduler::new(1, 8);
        let opts = RenderOptions::default();
        let source = "flowchart LR\n  Sub1 --> Sub2".to_string();

        let sub1 = sched.schedule(source.clone(), opts.clone(), false);
        let sub2 = sched.schedule(source, opts, false);
        drop(sub1);

        let outcome = block_on(sub2);
        assert!(
            outcome.result.is_ok(),
            "sibling subscriber must still receive completed render, got {:?}",
            outcome.result
        );
    }

    #[test]
    fn repeated_create_and_drop_reclaims_workers_and_inner_without_leaks() {
        for round in 0..8 {
            let sched = RenderScheduler::new(2, 8);
            let weak = Arc::downgrade(&sched.inner);

            let sub = sched.schedule(
                format!("flowchart LR\n  R{round} --> Done"),
                RenderOptions::default(),
                false,
            );
            let outcome = block_on(sub);
            assert!(outcome.result.is_ok(), "round {round} render succeeds");

            // Queue one extra job with a parked worker count check or drop scheduler directly.
            drop(sched);

            assert!(
                weak.upgrade().is_none(),
                "round {round}: SchedulerInner and worker threads must be fully reclaimed on drop"
            );
        }

        // Dropping a scheduler while a job is still queued cancels it cleanly.
        let sched = RenderScheduler::new(1, 4);
        sched.inner.state.lock().unwrap().workers_started = 1;
        let queued_sub = sched.schedule(
            "flowchart LR\n  Queued --> Cancel".into(),
            RenderOptions::default(),
            false,
        );
        let weak = Arc::downgrade(&sched.inner);
        drop(sched);
        assert!(weak.upgrade().is_none());
        assert_eq!(
            block_on(queued_sub).result.unwrap_err(),
            RenderError::Cancelled
        );
    }

    #[test]
    fn scheduler_reuses_first_failure_diagnostic_and_skips_streaming_diagnostic() {
        let sched = RenderScheduler::new(1, 4);
        let broken = "\nflowchart LR\n  A[unclosed";

        let non_streaming =
            block_on(sched.schedule(broken.to_string(), RenderOptions::default(), false));
        assert!(matches!(non_streaming.result, Err(RenderError::Engine(_))));
        let diag = non_streaming
            .diagnostic
            .expect("non-streaming parse error carries diagnostic");
        assert_eq!(diag.line, Some(3));
        assert_eq!(diag.column, Some(4));

        let streaming =
            block_on(sched.schedule(broken.to_string(), RenderOptions::default(), true));
        assert!(matches!(streaming.result, Err(RenderError::Engine(_))));
        assert!(
            streaming.diagnostic.is_none(),
            "streaming failure must not attach a diagnostic"
        );

        let ok = block_on(sched.schedule(
            "flowchart LR\n  A --> B".to_string(),
            RenderOptions::default(),
            false,
        ));
        assert!(ok.result.is_ok());
        assert!(ok.diagnostic.is_none());

        assert_eq!(
            sched.inner.diagnostic_parses.load(Ordering::Relaxed),
            0,
            "scheduler must reuse first-failure diagnostic without running fallback diagnose_with_control"
        );
    }
}
