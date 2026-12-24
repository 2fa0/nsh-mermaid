use std::sync::Arc;
use std::time::{Duration, Instant};

use nsh_core::element::{
    Arg, ImageSrc, JsHost, JsIn, JsKind, JsOwned, JsValue, PropError, SharedString, TsTypes,
};
use nsh_core::prelude::*;
use nsh_core::{JsonValue, element::Callback};

use crate::debounce::{Coalescer, DEFAULT_QUIET_MS, DebouncePolicy, Due};
use crate::diagnostic::Diagnostic;
#[cfg(target_arch = "wasm32")]
use crate::engine;
#[cfg(any(test, target_arch = "wasm32"))]
use crate::engine::OperationControl;
use crate::engine::{RenderedDiagram, cached_mermaid};
use crate::error::RenderError;
use crate::layout::{DisplayBounds, display_size};
use crate::options::{
    EdgeCurve, FlowchartLayout, RenderLimits, RenderOptionOverrides, RenderOptions,
};
use crate::render_task::{self, RenderPriority, Seq};
use crate::stream::{Commit, ViewContent, ViewState};
use crate::theme::MermaidTheme;

/// A snapshot of the text and its optional host revision.
///
/// The two live together because a revision alone cannot tell whether the text it names has
/// arrived, and the text alone cannot tell two blocks with the same diagram apart.
#[derive(Debug, Clone, PartialEq)]
struct SeenText {
    version: Option<u64>,
    code: String,
}

#[derive(Default)]
struct TextHistory {
    observed: Option<SeenText>,
    committed: Option<SeenText>,
}

impl TextHistory {
    fn observe(&mut self, code: String, version: Option<u64>, block_changed: bool) -> Commit {
        // A pending edit still belongs to the old block. Within a block, it stays
        // new until the timer fires or the host flushes the final text.
        let baseline = if block_changed {
            &self.observed
        } else {
            &self.committed
        };
        let commit = plan_commit(code, version, baseline.as_ref());
        self.observed = Some(SeenText {
            version,
            code: commit.code.clone(),
        });
        commit
    }
}

/// Turns a prop update into a commit, deciding whether the text is new for its block.
///
/// With a host-supplied revision the answer is exact: two messages that happen to hold the
/// same diagram carry different revisions, so the second one renders immediately instead of
/// waiting for a text change that may never come. Without a revision only the string is
/// available, which cannot tell "a new block with this text" from "a new block whose text has
/// not arrived"; the block stays a placeholder in that case rather than showing the previous
/// block's diagram.
fn plan_commit(code: String, version: Option<u64>, seen: Option<&SeenText>) -> Commit {
    let text_changed = match seen {
        None => true,
        Some(seen) => match (version, seen.version) {
            (Some(now), Some(before)) => now != before,
            // The host started or stopped passing a revision mid-stream: treat the text as new
            // rather than leaving the view waiting for a change that already happened.
            (Some(_), None) | (None, Some(_)) => true,
            (None, None) => code != seen.code,
        },
    };
    if text_changed {
        Commit::new(code, None, false)
    } else {
        Commit::unchanged_text(code, None, false)
    }
}

/// Records a commit that actually reached the view.
///
/// Only committed text is remembered: a debounced update is still pending, and advancing the
/// baseline when it arrives would mark the eventual commit as unchanged text, leaving the view
/// waiting for text it already has (the last commit of a generated block is the common case).
fn remember_commit(seen: &mut Option<SeenText>, commit: &Commit, version: Option<u64>) {
    *seen = Some(SeenText {
        version,
        code: commit.code.clone(),
    });
}

/// The host's function for a render event, as a prop.
///
/// A prop crosses to JS and back, so a callback needs a type of its own: it is written
/// `(event: { width: number; height: number }) => void` in TSX and refused when the host
/// passes anything but a function. Two events have two payloads, so there are two of these.
#[derive(Clone)]
pub struct MermaidRenderReport {
    callback: Callback<JsonValue>,
}

/// The host's function for a failed render, as a prop (TSX
/// `(event: MermaidErrorEvent) => void`).
#[derive(Clone)]
pub struct MermaidErrorReport {
    callback: Callback<JsonValue>,
}

/// A prop's value as a callback of one JSON argument.
fn report_from_js(value: JsIn<'_>) -> Result<Callback<JsonValue>, PropError> {
    match value.kind() {
        JsKind::Function => <Callback<JsonValue> as Arg>::from_js(value),
        _ => Err(value.expected("a function")),
    }
}

/// Two reports are never equal: the functions cannot be compared, and treating them as
/// different only re-renders when the host sets one again.
impl PartialEq for MermaidRenderReport {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

impl PartialEq for MermaidErrorReport {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

impl std::fmt::Debug for MermaidRenderReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MermaidRenderReport")
    }
}

impl std::fmt::Debug for MermaidErrorReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MermaidErrorReport")
    }
}

impl JsValue for MermaidRenderReport {
    fn ts_type(_types: &mut TsTypes) -> String {
        "(event: { width: number; height: number }) => void".into()
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        report_from_js(value).map(|callback| Self { callback })
    }

    /// A function stays the host's: it is not handed back.
    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        Ok(JsOwned::new(host, host.undefined()))
    }
}

impl JsValue for MermaidErrorReport {
    fn ts_type(_types: &mut TsTypes) -> String {
        "(event: { kind: \"empty\" | \"no_diagram\" | \"source_too_large\" | \"output_too_large\" | \"too_large\" | \"timeout\" | \"cancelled\" | \"queue_full\" | \"queue_timeout\" | \"parse\" | \"engine\"; message: string; parserMessage?: string; code?: string; help?: string; line?: number; column?: number }) => void"
            .into()
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        report_from_js(value).map(|callback| Self { callback })
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        Ok(JsOwned::new(host, host.undefined()))
    }
}

/// The host's callbacks for one commit, ready to report either outcome.
#[derive(Clone, Default)]
struct Reporter {
    rendered: Option<MermaidRenderReport>,
    failed: Option<MermaidErrorReport>,
}

impl Reporter {
    fn from_props(props: &MermaidViewProps) -> Self {
        Self {
            rendered: props.on_render.get(),
            failed: props.on_error.get(),
        }
    }

    /// Reports a diagram the view now shows.
    ///
    /// The payload is the natural size, not the markup: a whole SVG serialized across the
    /// bridge on every render costs more than it gives. A host that needs the markup reads it
    /// with [`cached_mermaid`], which returns the same diagram without copying it.
    fn rendered(&self, diagram: &RenderedDiagram) {
        let Some(report) = &self.rendered else {
            return;
        };
        report.callback.post(render_event(diagram));
    }

    /// Reports a failure the view is showing, with the parser's own diagnostic when it has
    /// one. Only then: while streaming, a half-written source that does not parse keeps the
    /// previous diagram and is not an error the host should show.
    fn failed(&self, error: &RenderError, diagnostic: Option<&Diagnostic>) {
        let Some(report) = &self.failed else {
            return;
        };
        report
            .callback
            .post(error_event_with_diagnostic(error, diagnostic));
    }
}

/// Runs the parser diagnostic for a failure the view is about to show, and only for that.
///
/// A streaming failure is not an error the view shows: a half-written source keeps the previous
/// diagram, so a diagnostic computed here would be thrown away. Empty input, oversized sources
/// and cancelled or timed-out renders have nothing to diagnose either. What is left runs under
/// the control of the render that failed, so superseding that render stops the diagnostic with
/// it instead of spending another parse and another deadline budget.
#[cfg(any(test, target_arch = "wasm32"))]
fn diagnose_for_error(
    source: &str,
    error: &RenderError,
    streaming: bool,
    control: &OperationControl,
) -> Option<Diagnostic> {
    match error {
        RenderError::Engine(_) if !streaming => {
            crate::diagnostic::diagnose_with_control(source, control)
        }
        _ => None,
    }
}

fn error_kind(error: &RenderError, diagnostic: Option<&Diagnostic>) -> &'static str {
    match error {
        RenderError::EmptySource => "empty",
        RenderError::NoDiagramDetected => "no_diagram",
        RenderError::SourceTooLarge { .. } => "source_too_large",
        RenderError::OutputTooLarge { .. } => "output_too_large",
        RenderError::TooLarge(_) => "too_large",
        RenderError::Timeout => "timeout",
        RenderError::Cancelled => "cancelled",
        RenderError::QueueFull { .. } => "queue_full",
        RenderError::QueueTimeout { .. } => "queue_timeout",
        RenderError::Engine(_) => {
            if diagnostic.is_some() {
                "parse"
            } else {
                "engine"
            }
        }
    }
}

/// The payload `on_render` reports: the size the view draws at, nothing else.
fn render_event(diagram: &RenderedDiagram) -> JsonValue {
    serde_json::json!({
        "width": diagram.width(),
        "height": diagram.height(),
    })
}

/// Builds the `on_error` payload from an already-computed diagnostic so the UI thread never
/// re-parses the source a second time.
fn error_event_with_diagnostic(error: &RenderError, diagnostic: Option<&Diagnostic>) -> JsonValue {
    let mut event = serde_json::Map::new();
    event.insert(
        "kind".to_owned(),
        JsonValue::String(error_kind(error, diagnostic).to_owned()),
    );
    event.insert("message".to_owned(), JsonValue::String(error.to_string()));
    if let Some(diagnostic) = diagnostic {
        event.insert(
            "parserMessage".to_owned(),
            JsonValue::String(diagnostic.message.clone()),
        );
        if let Some(code) = &diagnostic.code {
            event.insert("code".to_owned(), JsonValue::String(code.clone()));
        }
        if let Some(help) = &diagnostic.help {
            event.insert("help".to_owned(), JsonValue::String(help.clone()));
        }
        if let Some(line) = diagnostic.line {
            event.insert("line".to_owned(), JsonValue::from(line));
        }
        if let Some(column) = diagnostic.column {
            event.insert("column".to_owned(), JsonValue::from(column));
        }
    }
    JsonValue::Object(event)
}

/// The payload `on_error` reports: the render error, and the parser's own diagnostic when the
/// failure came from parsing.
///
/// The keys are a contract with `tsx/index.tsx`'s `MermaidErrorEvent`; `diagnose` adds only
/// the ones it has, so a host treats every field but `message` as optional.
#[cfg(test)]
fn error_event(source: &str, error: &RenderError) -> JsonValue {
    let diagnostic = diagnose_for_error(source, error, false, &OperationControl::new());
    error_event_with_diagnostic(error, diagnostic.as_ref())
}

fn same_svg(current: &Arc<String>, diagram: &RenderedDiagram) -> bool {
    Arc::ptr_eq(current, &diagram.svg_shared()) || current.as_str() == diagram.svg()
}

/// Coarse display slot rendered by [`MermaidView`].
///
/// Keeping this separate from the image source and display bounds means switching between two
/// diagrams or changing size/fit/label never remounts the `<Image>` node.
#[derive(Clone, PartialEq)]
enum DisplaySlot {
    Diagram,
    Placeholder,
    Error(RenderError),
}

#[cfg(test)]
mod test_counters {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static URI_ENCODES: AtomicUsize = AtomicUsize::new(0);
    static SRC_SUBMISSIONS: AtomicUsize = AtomicUsize::new(0);
    static IMAGE_CREATES: AtomicUsize = AtomicUsize::new(0);

    pub(super) fn record_encode() {
        URI_ENCODES.fetch_add(1, Ordering::SeqCst);
    }

    pub(super) fn record_src_submit() {
        SRC_SUBMISSIONS.fetch_add(1, Ordering::SeqCst);
    }

    pub(super) fn record_image_create() {
        IMAGE_CREATES.fetch_add(1, Ordering::SeqCst);
    }

    pub(super) fn snapshot() -> (usize, usize, usize) {
        (
            URI_ENCODES.load(Ordering::SeqCst),
            SRC_SUBMISSIONS.load(Ordering::SeqCst),
            IMAGE_CREATES.load(Ordering::SeqCst),
        )
    }
}

fn encode_image_src(diagram: &RenderedDiagram) -> ImageSrc {
    #[cfg(test)]
    test_counters::record_encode();
    ImageSrc::from(diagram.to_data_uri())
}

/// Display-side reactive state separated from render scheduling.
///
/// Only actual SVG changes encode a new `ImageSrc` and update `image_src`; size, fit, and label
/// updates read `natural_size` and props directly without touching `slot` or `image_src`.
#[derive(Clone, Copy)]
struct DisplayState {
    slot: Signal<DisplaySlot>,
    last_slot: Stored<DisplaySlot>,
    active_svg: Stored<Option<Arc<String>>>,
    image_src: Signal<ImageSrc>,
    natural_size: Signal<(f32, f32)>,
    last_natural_size: Stored<(f32, f32)>,
}

impl DisplayState {
    fn new(initial: &ViewContent) -> Self {
        let (slot_val, active_svg, src, size) = match initial {
            ViewContent::Diagram(diagram) => {
                let src = encode_image_src(diagram);
                (
                    DisplaySlot::Diagram,
                    Some(diagram.svg_shared()),
                    src,
                    (diagram.width(), diagram.height()),
                )
            }
            ViewContent::Placeholder => (
                DisplaySlot::Placeholder,
                None,
                ImageSrc::from(""),
                (0.0, 0.0),
            ),
            ViewContent::Error(err) => (
                DisplaySlot::Error(err.clone()),
                None,
                ImageSrc::from(""),
                (0.0, 0.0),
            ),
        };
        Self {
            slot: signal(slot_val.clone()),
            last_slot: stored(slot_val),
            active_svg: stored(active_svg),
            image_src: signal(src),
            natural_size: signal(size),
            last_natural_size: stored(size),
        }
    }

    fn apply(&self, content: &ViewContent) {
        match content {
            ViewContent::Diagram(diagram) => {
                let changed_src = self.active_svg.with(|held| match held {
                    Some(current) if same_svg(current, diagram) => None,
                    _ => {
                        let src = encode_image_src(diagram);
                        *held = Some(diagram.svg_shared());
                        Some(src)
                    }
                });
                if let Some(src) = changed_src {
                    self.image_src.set(src);
                }
                let size = (diagram.width(), diagram.height());
                if self.last_natural_size.with(|prev| {
                    if *prev != size {
                        *prev = size;
                        true
                    } else {
                        false
                    }
                }) {
                    self.natural_size.set(size);
                }
                self.set_slot(DisplaySlot::Diagram);
            }
            ViewContent::Placeholder => {
                self.release_image();
                self.set_slot(DisplaySlot::Placeholder);
            }
            ViewContent::Error(err) => {
                self.release_image();
                self.set_slot(DisplaySlot::Error(err.clone()));
            }
        }
    }

    fn release_image(&self) {
        let had_image = self.active_svg.with(|held| held.take().is_some());
        if had_image {
            self.image_src.set(ImageSrc::from(""));
        }
    }

    fn set_slot(&self, next: DisplaySlot) {
        let changed = self.last_slot.with(|prev| {
            if *prev != next {
                *prev = next.clone();
                true
            } else {
                false
            }
        });
        if changed {
            self.slot.set(next);
        }
    }
}

fn display_bounds(props: &MermaidViewProps) -> DisplayBounds {
    DisplayBounds {
        fit_contain: props.fit.get().as_deref() == Some("contain"),
        width: props.width.get(),
        height: props.height.get(),
        max_width: props.max_width.get(),
        max_height: props.max_height.get(),
    }
}

/// Reactive handles a background render writes back into on the engine thread.
#[derive(Clone, Copy)]
struct RenderTarget {
    state: Stored<ViewState>,
    display: DisplayState,
    last_diagnostic: Stored<Option<Diagnostic>>,
    request: Stored<Seq>,
    reporter: Stored<Reporter>,
}

/// Everything one render needs: what to draw, for which request, and where to report.
struct RenderJob {
    seq: u64,
    commit: Commit,
    options: RenderOptions,
    priority: RenderPriority,
    target: RenderTarget,
}

/// The render a view is waiting for, kept so the next request or an unmount cancels its
/// subscription (and cancels the underlying `OperationControl` once no subscriber remains).
struct PendingRender {
    task: Option<Spawned<()>>,
}

impl Drop for PendingRender {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.cancel();
        }
    }
}

/// The render options a prop update asks for, with `theme = "auto"` resolved against the host's
/// current appearance.
///
/// Reads props and `dark()` on purpose: called from an effect, every read subscribes that
/// effect to the value, so a theme switch re-renders exactly like a text change does.
fn view_options(props: &MermaidViewProps) -> RenderOptions {
    let requested = MermaidTheme::from_str_lossy(&props.theme.get());
    let theme = if requested == MermaidTheme::Auto {
        let is_dark = dark();
        let light = MermaidTheme::from_name(&props.light_theme.get())
            .filter(|t| *t != MermaidTheme::Auto)
            .unwrap_or(MermaidTheme::TokyoNightLight);
        let dark_t = MermaidTheme::from_name(&props.dark_theme.get())
            .filter(|t| *t != MermaidTheme::Auto)
            .unwrap_or(MermaidTheme::TokyoNight);
        requested.resolve_with(is_dark, light, dark_t)
    } else {
        requested
    };
    let opts = RenderOptions::with_theme(theme)
        .transparent(props.transparent.get())
        .with_overrides(RenderOptionOverrides {
            bg: props.bg.get(),
            fg: props.fg.get(),
            line: props.line.get(),
            accent: props.accent.get(),
            muted: props.muted.get(),
            surface: props.surface.get(),
            border: props.border.get(),
            font: props.font.get(),
            padding: props.padding.get(),
            node_spacing: props.node_spacing.get(),
            layer_spacing: props.layer_spacing.get(),
            layout: props
                .layout
                .get()
                .as_deref()
                .and_then(FlowchartLayout::from_name),
            curve: props.curve.get().as_deref().and_then(EdgeCurve::from_name),
            custom_css: props.custom_css.get(),
            stroke_width: props.stroke_width.get(),
            border_radius: props.border_radius.get(),
            font_size: props.font_size.get(),
        });
    if props.bypass_limits.get() {
        // "Render anyway" raises the budget; it never removes it. The offline tier is for batch
        // jobs that own their input, not for a fence a model wrote.
        opts.limits(crate::options::RenderLimits::confirmed())
    } else {
        opts
    }
}

/// Records a finished render, unless a newer request has taken over.
///
/// The check is the whole point: a slow render that finishes after the text moved on must not
/// put its diagram back on screen. Nothing else is written, and the state machine keeps the
/// diagram that belongs to the block the host is showing.
fn deliver(
    seq: u64,
    commit: &Commit,
    result: Result<Arc<RenderedDiagram>, RenderError>,
    diagnostic: Option<Diagnostic>,
    target: RenderTarget,
) {
    if !target.request.with(|request| request.is_current(seq)) {
        return;
    }
    let content = target
        .state
        .with(|state| state.content(commit, result.clone()));
    let shown_diagnostic = if matches!(content, ViewContent::Error(_)) {
        diagnostic
    } else {
        None
    };
    target
        .last_diagnostic
        .with(|slot| *slot = shown_diagnostic.clone());
    let current_reporter = target.reporter.with(|r| r.clone());
    report(
        &current_reporter,
        &result,
        &content,
        shown_diagnostic.as_ref(),
    );
    target.display.apply(&content);
}

/// Tells the host what the view now shows: a diagram it just rendered, or an error it is
/// showing. A failure that left the previous diagram in place (streaming) is not reported.
fn report(
    reporter: &Reporter,
    result: &Result<Arc<RenderedDiagram>, RenderError>,
    content: &ViewContent,
    diagnostic: Option<&Diagnostic>,
) {
    match content {
        ViewContent::Diagram(diagram) if result.is_ok() => reporter.rendered(diagram),
        ViewContent::Error(error) => reporter.failed(error, diagnostic),
        _ => {}
    }
}

/// How urgent a view's render is.
///
/// A fence that is still being generated, or a diagram the user explicitly asked to render
/// again (`bypass_limits`), is what someone is watching; anything else is a mounted diagram
/// and must not get in front of it.
fn render_priority(commit: &Commit, options: &RenderOptions) -> RenderPriority {
    // The exact confirmed tier, not "any budget that is not the default": a host that sets its
    // own ceilings for every diagram is not pressing "Render anyway" on all of them.
    let retried = options.limits == RenderLimits::confirmed();
    if commit.streaming || retried {
        RenderPriority::Interactive
    } else {
        RenderPriority::Visible
    }
}

/// Whether the queue answered "not now" rather than "this diagram is broken".
///
/// A refusal nothing was parsed for is not an error a view should paint over a diagram: it is
/// worth another attempt once the backlog moves.
#[cfg(not(target_arch = "wasm32"))]
fn is_queue_rejection(result: &Result<Arc<RenderedDiagram>, RenderError>) -> bool {
    matches!(
        result,
        Err(RenderError::QueueFull { .. } | RenderError::QueueTimeout { .. })
    )
}

/// How long the first retry of a queue-rejected render waits; doubled for each attempt after.
#[cfg(not(target_arch = "wasm32"))]
const QUEUE_RETRY_BACKOFF: Duration = Duration::from_millis(250);

/// The longest a retry waits between attempts.
#[cfg(not(target_arch = "wasm32"))]
const QUEUE_RETRY_MAX_BACKOFF: Duration = Duration::from_secs(2);

/// How many times a queue-rejected view render is retried before the failure is shown.
#[cfg(not(target_arch = "wasm32"))]
const QUEUE_RETRY_ATTEMPTS: u32 = 5;

/// Starts the render for `job` on the dedicated [`render_task::scheduler()`] without occupying
/// `nsh_core::blocking` while queued.
///
/// The priority is the difference between a transcript that feels alive and one that stalls:
/// the fence being generated (and a diagram the user retried) is [`RenderPriority::Interactive`],
/// while diagrams that are merely mounted are [`RenderPriority::Visible`] and cannot get in
/// front of it.
#[cfg(not(target_arch = "wasm32"))]
fn start_render(job: RenderJob) -> Spawned<()> {
    let RenderJob {
        seq,
        commit,
        options,
        priority,
        target,
    } = job;
    let streaming = commit.streaming;
    let subscription = render_task::scheduler().schedule_with_priority(
        commit.code.clone(),
        options.clone(),
        streaming,
        priority,
    );
    spawn(async move {
        let mut outcome = subscription.await;
        let mut backoff = QUEUE_RETRY_BACKOFF;
        for _ in 0..QUEUE_RETRY_ATTEMPTS {
            if !is_queue_rejection(&outcome.result) {
                break;
            }
            // A queue refusal is "not now", not "this diagram is broken". Retry while the view
            // still wants this text, so a saturated queue never paints an error over a diagram
            // that would have rendered a moment later. A newer request drops this one the usual
            // way: `deliver` refuses a stale seq, and replacing `PendingRender` cancels the task.
            if !target.request.with(|request| request.is_current(seq)) {
                return;
            }
            timer(backoff).await;
            backoff = (backoff * 2).min(QUEUE_RETRY_MAX_BACKOFF);
            outcome = render_task::scheduler()
                .schedule_with_priority(commit.code.clone(), options.clone(), streaming, priority)
                .await;
        }
        deliver(seq, &commit, outcome.result, outcome.diagnostic, target);
    })
}

/// The web build has no Worker, so there is no background path to schedule: the render runs
/// synchronously on the engine thread and the result is delivered in the same turn.
///
/// Known limitation, not an oversight: the native builds use the scheduler above. Splitting
/// this needs a Web Worker (or wasm threads) and a transferable SVG, which is its own piece of
/// work. What is here keeps the debounce between the streaming text and the render, so a
/// token-by-token feed still collapses into one render per quiet window.
#[cfg(target_arch = "wasm32")]
fn start_render(job: RenderJob) -> Spawned<()> {
    let RenderJob {
        seq,
        commit,
        options,
        target,
        ..
    } = job;
    let control = engine::control(&options);
    let (result, diagnostic) = match engine::render_mermaid_shared_controlled_diagnosed(
        &commit.code,
        &options,
        &control,
    ) {
        Ok(diagram) => (Ok(diagram), None),
        Err(failure) => {
            let diagnostic = if commit.streaming {
                None
            } else {
                crate::diagnostic::resolve_failure_diagnostic(
                    &commit.code,
                    &failure.error,
                    failure.diagnostic,
                    &control,
                )
            };
            (Err(failure.error), diagnostic)
        }
    };
    deliver(seq, &commit, result, diagnostic, target);
    spawn(async {})
}

/// Props for [`MermaidView`], shared across Rust and TSX callers.
///
/// Mirrors `beautiful-mermaid`'s theming ergonomics: pick any of the 15 built-in presets
/// (e.g. `"zinc-light"`, `"tokyo-night"`, `"catppuccin-mocha"`, `"dracula"`, `"github-dark"`),
/// use `theme = "base"` with `bg` + `fg` for Mono Mode, and optionally apply SVG style overrides
/// (`custom_css`, `stroke_width`, `border_radius`, `font_size`).
#[derive(Debug, Clone, PartialEq, Props)]
pub struct MermaidViewProps {
    /// Mermaid diagram source text (e.g. `flowchart TD\nA --> B`).
    pub code: Prop<String>,
    /// Theme preset name: `"auto"` (default, tracks NSH `dark()` signal), any of the 15
    /// `beautiful-mermaid` themes, or 5 classic Mermaid themes.
    #[prop(default = "auto".to_string())]
    pub theme: Prop<String>,
    /// Light preset used when `theme` is `"auto"` (default: `"tokyo-night-light"`).
    #[prop(default = "tokyo-night-light".to_string())]
    pub light_theme: Prop<String>,
    /// Dark preset used when `theme` is `"auto"` (default: `"tokyo-night"`).
    #[prop(default = "tokyo-night".to_string())]
    pub dark_theme: Prop<String>,
    /// Optional background hex color override.
    pub bg: Prop<Option<String>>,
    /// Optional foreground hex color override.
    pub fg: Prop<Option<String>>,
    /// Optional connector / edge line hex color override.
    pub line: Prop<Option<String>>,
    /// Optional arrowhead / highlight hex color override.
    pub accent: Prop<Option<String>>,
    /// Optional secondary text / label hex color override.
    pub muted: Prop<Option<String>>,
    /// Optional node surface fill hex color override.
    pub surface: Prop<Option<String>>,
    /// Optional node border stroke hex color override.
    pub border: Prop<Option<String>>,
    /// Optional font family override (e.g. `"Inter, sans-serif"`).
    pub font: Prop<Option<String>>,
    /// Omit the opaque `<rect>` canvas backdrop so the diagram blends into the host container.
    #[prop(default = true)]
    pub transparent: Prop<bool>,
    /// Optional canvas padding in logical points around the SVG `viewBox`.
    pub padding: Prop<Option<f32>>,
    /// Optional horizontal spacing between sibling nodes.
    pub node_spacing: Prop<Option<f32>>,
    /// Optional vertical spacing between layers / ranks.
    pub layer_spacing: Prop<Option<f32>>,
    /// Optional flowchart layout engine (`"auto"`, `"shoal"`, or `"dagre"`). Like `theme`, an
    /// unknown name falls back to `"auto"` instead of failing the view; the export bridge and
    /// the CLI reject unknown names.
    pub layout: Prop<Option<String>>,
    /// Optional flowchart edge curve (`"basis"`, `"linear"`, `"step"`, `"step-after"`, etc.).
    /// An unknown name falls back to no curve, matching `layout`.
    pub curve: Prop<Option<String>>,
    /// Optional raw CSS rules injected into the SVG `<style>` block.
    pub custom_css: Prop<Option<String>>,
    /// Optional stroke width override (in px) for edges and shapes.
    pub stroke_width: Prop<Option<f32>>,
    /// Optional corner radius (`rx`/`ry`, in px) for node rectangles.
    pub border_radius: Prop<Option<f32>>,
    /// Optional base text font size override (in px).
    pub font_size: Prop<Option<f32>>,
    /// Optional explicit width in logical points; defaults to the SVG's natural width.
    pub width: Prop<Option<f32>>,
    /// Optional explicit height in logical points; defaults to the SVG's natural height.
    pub height: Prop<Option<f32>>,
    /// `"contain"` scales the diagram down to fit `max_width` / `max_height`; omitted keeps
    /// the explicit or natural size. A diagram is never enlarged.
    pub fit: Prop<Option<String>>,
    /// Upper bound on the width in logical points, used by `fit = "contain"`.
    pub max_width: Prop<Option<f32>>,
    /// Upper bound on the height in logical points, used by `fit = "contain"`.
    pub max_height: Prop<Option<f32>>,
    /// Optional accessible label for screen readers.
    pub label: Prop<Option<String>>,
    /// Revision of the current text, bumped by the host every time it writes `code` for this
    /// block.
    ///
    /// Two blocks can hold identical text (the same diagram in two messages), and a string is
    /// no evidence of which block it belongs to. Passing a revision makes the contract exact:
    /// a new block whose revision differs owns the text and renders at once, while a block that
    /// arrives with the previous revision waits for its own text. Hosts that leave it unset are
    /// compared by string, which cannot tell those two cases apart.
    pub stream_version: Prop<Option<u64>>,
    /// Treat `code` as still being generated: a source that does not parse keeps the last
    /// valid diagram instead of replacing it with an error. Default: `false`.
    #[prop(default = false)]
    pub streaming: Prop<bool>,
    /// Identity of the code block being shown. A new id drops the retained diagram, so a
    /// component reused for another block never shows the previous block's diagram.
    pub stream_id: Prop<Option<String>>,
    /// Quiet period in milliseconds before a change is committed while `streaming` (default:
    /// 150). `0` commits every change.
    ///
    /// The commit cap is the larger of 600 ms and this value, so a quiet period is never
    /// scheduled past its own window: `debounce_ms = 1000` on a fence that changes every 50 ms
    /// commits about once per second, not once per 600 ms.
    pub debounce_ms: Prop<Option<u32>>,
    /// Draw a caption with the number of committed renders, what the view is currently showing
    /// and the time since the first commit. Measurement aid for hosts tuning `debounce_ms`;
    /// off by default.
    #[prop(default = false)]
    pub show_stream_stats: Prop<bool>,
    /// Called with `{ width, height }` after the view draws a diagram it just rendered.
    ///
    /// The markup is not passed: it is in the render cache already, and serializing a whole
    /// diagram across the bridge on every render costs more than it gives. A host that needs
    /// it reads the same diagram with `cached_mermaid(code, options)`.
    ///
    /// TSX: `onRender?: (event: { width: number; height: number }) => void`.
    pub on_render: Prop<Option<MermaidRenderReport>>,
    /// Called when a render fails and the view is showing that error, with `message` and,
    /// when the parser has one, `code` / `help` / `line` / `column`.
    ///
    /// Not called while `streaming`: a source that is still being written and does not parse
    /// yet keeps the previous diagram, which is not something the host should report.
    ///
    /// TSX: `onError?: (event: MermaidErrorEvent) => void`.
    pub on_error: Prop<Option<MermaidErrorReport>>,
    /// Ask for the confirmed budget instead of the default one (TSX `bypassLimits`).
    ///
    /// It raises the ceilings — 512 KiB source / 16 MiB SVG / 96 MP canvas / 2,000 nodes /
    /// 10 s instead of 128 KiB / 4 MiB / 24 MP / 500 / 2 s — and keeps every one of them.
    /// Set from the UI when the user presses "Render anyway"; the unbounded tier
    /// (`RenderLimits::offline()`) is for batch jobs that own their input.
    #[prop(default = false)]
    pub bypass_limits: Prop<bool>,
}

/// Native Mermaid diagram view rendered headlessly via Merman + NSH's built-in `resvg` `<Image>`.
#[component]
pub fn MermaidView(props: MermaidViewProps) -> impl IntoElement {
    // The last valid diagram belongs to this component instance, not to a global cache:
    // two blocks that render the same source must not guess each other's state.
    let state = stored(ViewState::default());

    // One value carries the text, the block and the generation flag: a render never pairs one
    // block's text with another block's identity.
    let committed = signal(Commit::new(
        props.code.get(),
        props.stream_id.get(),
        props.streaming.get(),
    ));
    // Monotonic commit counter so retrying with an identical `Commit` (e.g. bumping
    // `stream_version` after a timeout) still re-triggers the render effect.
    let commit_seq = signal(0u64);
    let history = stored(TextHistory::default());
    let coalescer = stored(Coalescer::new(DebouncePolicy::default()));
    let pending_timer = stored(None::<Spawned<()>>);
    let bound_block = stored(props.stream_id.get());
    // `show_stream_stats` counts commits in plain state and mirrors them into a signal, so
    // reading the counter never subscribes the effect that writes it.
    let commit_stats = stored((0u32, 0u64));
    let stats_text = signal((0u32, 0u64));
    let first_commit = stored(None::<Instant>);

    // Whether the previous effect run was already streaming: the stats describe one run of
    // generation, so starting another one starts a new count.
    let was_streaming = stored(props.streaming.get());

    let commit_now = move |commit: Commit, version| {
        history.with(|h| remember_commit(&mut h.committed, &commit, version));
        committed.set(commit);
        commit_seq.update(|seq| *seq = seq.wrapping_add(1));
        let elapsed_ms = first_commit
            .with(|first| first.get_or_insert_with(Instant::now).elapsed().as_millis() as u64);
        commit_stats.with(|stats| *stats = (stats.0 + 1, elapsed_ms));
        stats_text.set(commit_stats.get());
    };

    // What the view draws. A diagram already in the cache is shown on the first frame, so
    // scrolling back through a transcript never flashes an empty box for a diagram that is
    // one lookup away.
    let initial_commit = committed.get();
    let initial_content =
        state.with(
            |state| match cached_mermaid(&initial_commit.code, &view_options(&props)) {
                Ok(Some(diagram)) => state.content(&initial_commit, Ok(diagram)),
                _ => state.begin(&initial_commit),
            },
        );
    let display = DisplayState::new(&initial_content);

    // The request the view is on, so a render that finishes late cannot overwrite a newer
    // one; the render in flight, so a newer request (or an unmount) can stop it; and the
    // parser diagnostic computed off the UI thread for the current error card.
    let request = stored(Seq::default());
    let pending_render = stored(None::<PendingRender>);
    let last_diagnostic = stored(None::<Diagnostic>);

    // Keep the latest callbacks in plain state so updating an inline JS function prop never
    // subscribes the render effect, cancels an in-flight render, or re-fires callbacks.
    let reporter = stored(Reporter::from_props(&props));
    let reporter_props = props.clone();
    effect(move || {
        let latest = Reporter::from_props(&reporter_props);
        reporter.with(|slot| *slot = latest);
    });

    let target = RenderTarget {
        state,
        display,
        last_diagnostic,
        request,
        reporter,
    };

    // Rendering is the expensive part of a Mermaid view: parsing, layout and SVG generation all
    // happen here. The cache answers most updates synchronously (that is what streaming and
    // scrolling mostly do); a miss goes to the shared scheduler, and
    // the reactive thread stays free while it runs.
    let option_props = props.clone();
    effect(move || {
        let _ = commit_seq.get();
        let commit = committed.get();
        let options = view_options(&option_props);

        // Always advance the sequence number, even on synchronous hits or admission errors, so
        // a racing background render from an earlier request is always dropped.
        let seq = request.with(Seq::claim);

        // A newer request supersedes the one in flight: dropping `PendingRender` cancels the task
        // and releases its subscription to the shared render.
        pending_render.with(|slot| {
            slot.take();
        });

        // Fill the gap while the render runs: a new block shows nothing, the same block keeps
        // the diagram it already has.
        let gap = state.with(|state| state.begin(&commit));
        if state.with(|state| state.is_awaiting_text()) {
            last_diagnostic.with(|slot| *slot = None);
            display.apply(&gap);
            return;
        }

        match cached_mermaid(&commit.code, &options) {
            Ok(None) => {
                display.apply(&gap);
                let priority = render_priority(&commit, &options);
                let job = RenderJob {
                    seq,
                    commit,
                    options,
                    priority,
                    target,
                };
                let task = start_render(job);
                pending_render.with(|slot| {
                    *slot = Some(PendingRender { task: Some(task) });
                });
            }
            // A hit, or an admission failure the caller can see at once: shown on this frame by
            // the same path a finished background render takes.
            Ok(Some(diagram)) => deliver(seq, &commit, Ok(diagram), None, target),
            Err(error) => deliver(seq, &commit, Err(error), None, target),
        }
    });

    // While streaming, bursts of `code` changes collapse into one commit. Everything the timer
    // needs lives in signals, and a cancelled timeout never writes: only the newest text ever
    // reaches `committed`, which is what the render effect above reads.
    effect(move || {
        let code = props.code.get();
        let streaming = props.streaming.get();
        let stream_id = props.stream_id.get();
        let quiet_ms = props.debounce_ms.get().unwrap_or(DEFAULT_QUIET_MS);

        let version = props.stream_version.get();
        let block_changed = bound_block.with(|bound| bound.as_deref() != stream_id.as_deref());
        let commit = history
            .with(|h| h.observe(code, version, block_changed))
            .with_block(stream_id.clone(), streaming);

        pending_timer.with(|timer| {
            if let Some(timer) = timer.take() {
                timer.cancel();
            }
        });

        // Another block drops the previous block's pending work; generation ending commits the
        // pending text at once, so the final source is shown without waiting for a quiet period.
        let started = streaming && !was_streaming.with(|was| *was);
        was_streaming.with(|was| *was = streaming);
        if block_changed {
            bound_block.with(|bound| *bound = stream_id.clone());
        }
        if block_changed || started {
            // The stats describe one block and one run of generation.
            commit_stats.with(|stats| *stats = (0, 0));
            first_commit.with(|first| *first = None);
            stats_text.set((0, 0));
        }
        if block_changed || !streaming || quiet_ms == 0 {
            coalescer.with(Coalescer::reset);
            commit_now(commit, version);
            return;
        }

        let policy = DebouncePolicy::from_quiet_ms(quiet_ms);
        let due = coalescer.with(|coalescer| {
            coalescer.set_policy(policy);
            coalescer.on_input(Instant::now())
        });
        match due {
            Due::Now => commit_now(commit, version),
            Due::After(delay) => {
                // `stream_id` and `streaming` are captured as scheduled: any change to them
                // re-runs this effect and cancels the timer, and an unmount cancels the task
                // with its owner, so a late commit can neither write nor show a stale block.
                let timer = set_timeout(delay, move || {
                    pending_timer.with(|timer| {
                        timer.take();
                    });
                    coalescer.with(Coalescer::on_fire);
                    commit_now(commit, version);
                });
                pending_timer.with(|slot| *slot = Some(timer));
            }
        }
    });

    let view_props = props.clone();
    view()
        .child(dynamic(move || match display.slot.get() {
            DisplaySlot::Diagram => {
                #[cfg(test)]
                test_counters::record_image_create();
                let width_props = view_props.clone();
                let height_props = view_props.clone();
                let label_props = view_props.clone();

                // Isolate the `<Image>` node's `bound_attrs` from size and label updates:
                // `nsh-core` evaluates all bound attributes on an element together, so placing
                // bounds and accessibility label on the wrapper guarantees resizing or relabeling
                // never even re-reads `image_src`.
                view()
                    .w(move || {
                        let (nw, nh) = display.natural_size.get();
                        let bounds = display_bounds(&width_props);
                        let (w, _) = display_size(nw, nh, &bounds).unwrap_or((nw, nh));
                        px(w)
                    })
                    .h(move || {
                        let (nw, nh) = display.natural_size.get();
                        let bounds = display_bounds(&height_props);
                        let (_, h) = display_size(nw, nh, &bounds).unwrap_or((nw, nh));
                        px(h)
                    })
                    .label(move || {
                        SharedString::from(
                            label_props
                                .label
                                .get()
                                .unwrap_or_else(|| "Mermaid diagram".to_string()),
                        )
                    })
                    .child(
                        image(move || {
                            #[cfg(test)]
                            test_counters::record_src_submit();
                            display.image_src.get()
                        })
                        .w_full()
                        .h_full(),
                    )
                    .into_element()
            }
            DisplaySlot::Placeholder => view().p_3().into_element(),
            DisplaySlot::Error(err) => {
                // Use the diagnostic computed off the UI thread when the render failed, so the
                // reactive thread never re-parses large or timed-out inputs.
                let diagnostic = last_diagnostic.with(|d| d.clone());
                let mut message = match &diagnostic {
                    Some(diagnostic) => format!("Mermaid render error: {}", diagnostic.message),
                    None => format!("Mermaid render error: {err}"),
                };
                if let Some((Some(line), Some(column))) =
                    diagnostic.as_ref().map(|d| (d.line, d.column))
                {
                    message.push_str(&format!(" (line {line}, column {column})"));
                }
                let card = view().p_3().rounded_md().child(text(message));
                let card = match diagnostic.and_then(|diagnostic| diagnostic.help) {
                    Some(help) => card.child(text(help)),
                    None => card,
                };
                card.into_element()
            }
        }))
        .child(dynamic(move || {
            if !props.show_stream_stats.get() {
                return view().into_element();
            }
            let (commits, elapsed_ms) = stats_text.get();
            // What the view is showing right now, so a headless check can tell a diagram from
            // a placeholder without reading pixels.
            let state = match display.slot.get() {
                DisplaySlot::Diagram => "diagram",
                DisplaySlot::Placeholder => "placeholder",
                DisplaySlot::Error(_) => "error",
            };
            view()
                .p_1()
                .child(text(format!(
                    "stream: {commits} commits · {state} · last {elapsed_ms} ms after the first"
                )))
                .into_element()
        }))
}

fn parse_bridge_options(raw_json: &str) -> Result<(RenderOptions, f32), String> {
    let parsed = if raw_json.trim().is_empty() {
        None
    } else {
        serde_json::from_str::<JsonValue>(raw_json).ok()
    };
    let Some(obj) = parsed.as_ref().and_then(JsonValue::as_object) else {
        return Ok((RenderOptions::default(), 2.0));
    };
    let scale = obj
        .get("scale")
        .and_then(JsonValue::as_f64)
        .map(|v| v as f32)
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(2.0);

    let theme_name = obj
        .get("theme")
        .and_then(JsonValue::as_str)
        .unwrap_or("auto");
    let requested = MermaidTheme::from_str_lossy(theme_name);
    let theme = if requested == MermaidTheme::Auto {
        let is_dark = obj
            .get("isDark")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let light = obj
            .get("lightTheme")
            .and_then(JsonValue::as_str)
            .and_then(MermaidTheme::from_name)
            .filter(|t| *t != MermaidTheme::Auto)
            .unwrap_or(MermaidTheme::TokyoNightLight);
        let dark_t = obj
            .get("darkTheme")
            .and_then(JsonValue::as_str)
            .and_then(MermaidTheme::from_name)
            .filter(|t| *t != MermaidTheme::Auto)
            .unwrap_or(MermaidTheme::TokyoNight);
        requested.resolve_with(is_dark, light, dark_t)
    } else {
        requested
    };

    let str_opt = |key: &str| obj.get(key).and_then(JsonValue::as_str).map(str::to_owned);
    let f32_opt = |key: &str| obj.get(key).and_then(JsonValue::as_f64).map(|v| v as f32);
    // Unlike the component props (which stay lossy like `theme`), an export call is an explicit
    // request: a misspelled or non-string layout or curve is an error instead of a silent fallback.
    let layout = match obj.get("layout") {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::String(raw)) => FlowchartLayout::from_name(raw)
            .map(Some)
            .ok_or_else(|| format!("Unknown layout `{raw}`")),
        Some(other) => Err(format!("`layout` must be a string, got `{other}`")),
    }?;
    let curve = match obj.get("curve") {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::String(raw)) => EdgeCurve::from_name(raw)
            .map(Some)
            .ok_or_else(|| format!("Unknown curve `{raw}`")),
        Some(other) => Err(format!("`curve` must be a string, got `{other}`")),
    }?;
    let node_spacing = f32_opt("nodeSpacing");
    let layer_spacing = f32_opt("layerSpacing");
    if layout == Some(FlowchartLayout::Shoal)
        && (curve.is_some() || node_spacing.is_some() || layer_spacing.is_some())
    {
        return Err(
            "`layout: \"shoal\"` has fixed spacing and no curve support, so `curve`, `nodeSpacing` and `layerSpacing` would be ignored: use `layout: \"dagre\"` or `layout: \"auto\"`"
                .to_string(),
        );
    }
    let colors = obj.get("colors").and_then(JsonValue::as_object);
    let color_str = |key: &str| {
        colors
            .and_then(|c| c.get(key))
            .and_then(JsonValue::as_str)
            .map(str::to_owned)
            .or_else(|| str_opt(key))
    };

    let opts = RenderOptions::with_theme(theme)
        .transparent(
            obj.get("transparent")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true),
        )
        .with_overrides(RenderOptionOverrides {
            bg: color_str("bg"),
            fg: color_str("fg"),
            line: color_str("line"),
            accent: color_str("accent"),
            muted: color_str("muted"),
            surface: color_str("surface"),
            border: color_str("border"),
            font: str_opt("font"),
            padding: f32_opt("padding"),
            node_spacing,
            layer_spacing,
            layout,
            curve,
            custom_css: str_opt("customCss"),
            stroke_width: f32_opt("strokeWidth"),
            border_radius: f32_opt("borderRadius"),
            font_size: f32_opt("fontSize"),
        });
    let opts = if obj
        .get("bypassLimits")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false)
    {
        // The user pressed "Render anyway": higher ceilings, still bounded.
        opts.limits(crate::options::RenderLimits::confirmed())
    } else {
        opts
    };
    Ok((opts, scale))
}

#[cfg(all(feature = "png", not(target_arch = "wasm32")))]
async fn run_bridge_work(
    work: impl FnOnce() -> Result<String, String> + Send + 'static,
    failed_msg: &'static str,
) -> Result<String, String> {
    blocking(work)
        .await
        .unwrap_or_else(|_| Err(failed_msg.to_owned()))
}

#[cfg(all(feature = "png", target_arch = "wasm32"))]
async fn run_bridge_work(
    work: impl FnOnce() -> Result<String, String> + Send + 'static,
    _failed_msg: &'static str,
) -> Result<String, String> {
    work()
}

/// Renders an export request through the same scheduler as the views.
///
/// Before this, `MermaidBridge` went straight to the engine on the blocking pool: the global
/// concurrency budget only governed `MermaidView`, so an export could lay out a diagram at the
/// same time as a viewer and double the peak cost. An export is [`RenderPriority::Interactive`]
/// because a person pressed the button, and it still hits the shared cache first — the scheduled
/// render consults it before parsing.
#[cfg(not(target_arch = "wasm32"))]
async fn render_for_export(
    code: String,
    opts: RenderOptions,
) -> Result<Arc<RenderedDiagram>, String> {
    // Same reasoning as a view: a full queue is "not now", and a person is waiting on this.
    let mut delay = Duration::from_millis(300);
    for attempt in 0..3 {
        let outcome = render_task::scheduler()
            .schedule_with_priority(
                code.clone(),
                opts.clone(),
                false,
                RenderPriority::Interactive,
            )
            .await;
        if !is_queue_rejection(&outcome.result) || attempt == 2 {
            return outcome.result.map_err(|err| err.to_string());
        }
        timer(delay).await;
        delay *= 3;
    }
    Err("render queue stayed full".to_owned())
}

/// The web build has no worker threads; the export runs on the engine thread as before.
#[cfg(target_arch = "wasm32")]
async fn render_for_export(
    code: String,
    opts: RenderOptions,
) -> Result<Arc<RenderedDiagram>, String> {
    engine::render_mermaid_shared(&code, &opts).map_err(|err| err.to_string())
}

/// Native bridge exposed to TSX for on-demand SVG and PNG export without serializing markup
/// across the JS bridge on every render.
#[module]
pub struct MermaidBridge;

#[module]
impl MermaidBridge {
    /// Reports optional native capabilities compiled into this build as a JSON string.
    pub fn capabilities() -> String {
        if cfg!(feature = "png") {
            "{\"png\":true}".to_owned()
        } else {
            "{\"png\":false}".to_owned()
        }
    }

    /// Returns the rendered SVG markup for `code` (hitting the shared LRU cache when available).
    ///
    /// Rejects with an error when `options_json` names an unknown `layout` / `curve`, or pairs
    /// `layout: "shoal"` with `curve` / `nodeSpacing` / `layerSpacing`.
    pub async fn get_svg(code: String, options_json: String) -> Result<String, String> {
        let (options, _scale) = parse_bridge_options(&options_json)?;
        render_for_export(code, options)
            .await
            .map(|diagram| diagram.svg().to_owned())
    }

    /// Rasterizes `code` to a Base64-encoded PNG data URI (`data:image/png;base64,...`).
    ///
    /// Rejects with an error when `options_json` names an unknown `layout` / `curve`, or pairs
    /// `layout: "shoal"` with `curve` / `nodeSpacing` / `layerSpacing`.
    pub async fn export_png_base64(code: String, options_json: String) -> Result<String, String> {
        #[cfg(feature = "png")]
        {
            // Layout goes through the scheduler like any render; only the rasterization runs on
            // the blocking pool, behind its own gate: its memory profile (a full RGBA buffer)
            // is different from Mermaid's, so it gets a budget of its own instead of sharing the
            // render one.
            let (opts, scale) = parse_bridge_options(&options_json)?;
            let diagram = render_for_export(code, opts).await?;
            run_bridge_work(
                move || {
                    let gate = render_task::raster_gate();
                    let _permit = gate.acquire(|| false);
                    let png_bytes = diagram.to_png(scale).map_err(|err| err.to_string())?;
                    Ok(format!(
                        "data:image/png;base64,{}",
                        crate::svg::base64::encode_base64(&png_bytes)
                    ))
                },
                "PNG export task failed",
            )
            .await
        }
        #[cfg(not(feature = "png"))]
        {
            let _ = (code, options_json);
            Err("PNG export is not enabled in this build (missing `png` feature)".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::RenderedDiagram;
    use crate::stream::{ViewContent, ViewState};

    fn diagram(width: f32) -> std::sync::Arc<RenderedDiagram> {
        std::sync::Arc::new(
            RenderedDiagram::new(format!("<svg width=\"{width}\"/>"), width, width / 2.0)
                .expect("valid test diagram"),
        )
    }

    #[test]
    fn bridge_options_validate_layout_curve_and_shoal_conflicts() {
        assert!(parse_bridge_options(r#"{"layout":"typo"}"#).is_err());
        assert!(parse_bridge_options(r#"{"curve":"typo"}"#).is_err());
        assert!(parse_bridge_options(r#"{"layout":123}"#).is_err());
        assert!(parse_bridge_options(r#"{"curve":true}"#).is_err());
        for conflict in [
            r#"{"layout":"shoal","curve":"linear"}"#,
            r#"{"layout":"shoal","nodeSpacing":40}"#,
            r#"{"layout":"shoal","layerSpacing":40}"#,
        ] {
            assert!(
                parse_bridge_options(conflict).is_err(),
                "{conflict} must be rejected"
            );
        }
        let (opts, _) = parse_bridge_options(r#"{"layout":"shoal"}"#).expect("shoal alone ok");
        assert_eq!(opts.layout, FlowchartLayout::Shoal);
        let (opts, _) = parse_bridge_options(
            r#"{"layout":"dagre","curve":"step-after","nodeSpacing":40,"layerSpacing":50}"#,
        )
        .expect("dagre with spacing and curve ok");
        assert_eq!(opts.layout, FlowchartLayout::Dagre);
        assert_eq!(opts.curve, Some(EdgeCurve::StepAfter));
        assert_eq!(opts.node_spacing, Some(40.0));
        assert_eq!(opts.layer_spacing, Some(50.0));
    }

    /// The event a host receives is a contract with the TS types: `{ width, height }` about the
    /// diagram it will draw, and a message plus the parser's position about a failure.
    #[test]
    fn the_reported_events_carry_what_the_ts_types_promise() {
        let event = render_event(&diagram(120.0));
        assert_eq!(event["width"], serde_json::json!(120.0));
        assert_eq!(event["height"], serde_json::json!(60.0));
        assert_eq!(event.as_object().expect("an object").len(), 2);

        let error = RenderError::Engine("unclosed bracket".into());
        let event = error_event("flowchart LR\n  A[unclosed", &error);
        assert_eq!(event["kind"], serde_json::json!("parse"));
        assert_eq!(
            event["message"],
            serde_json::json!("Merman render error: unclosed bracket")
        );
        assert_eq!(event["line"], serde_json::json!(2));
        assert_eq!(event["column"], serde_json::json!(4));
        assert!(
            event["code"].is_string(),
            "the parser's code travels with it"
        );
        assert!(
            event["help"].as_str().unwrap_or_default().contains("`]`"),
            "the parser's hint travels with it: {event:?}"
        );

        // A failure the parser has no position for still reports its message, without inventing
        // the fields it does not know.
        let event = error_event("", &RenderError::EmptySource);
        assert_eq!(event["kind"], serde_json::json!("empty"));
        assert_eq!(
            event["message"],
            serde_json::json!("Mermaid source is empty")
        );
        assert!(event.get("line").is_none());
        assert!(event.get("code").is_none());

        // Oversized, timed-out and cancelled renders must not re-parse the source.
        let broken = "flowchart LR\n  A[unclosed";
        let too_large = error_event(
            broken,
            &RenderError::SourceTooLarge {
                bytes: 200,
                limit: 128,
            },
        );
        assert_eq!(too_large["kind"], serde_json::json!("source_too_large"));
        assert!(too_large.get("line").is_none());
        assert!(too_large.get("code").is_none());
        assert!(too_large.get("parserMessage").is_none());

        let timed_out = error_event(broken, &RenderError::Timeout);
        assert_eq!(timed_out["kind"], serde_json::json!("timeout"));
        assert!(timed_out.get("line").is_none());
        assert!(timed_out.get("code").is_none());
        assert!(timed_out.get("parserMessage").is_none());

        let cancelled = error_event(broken, &RenderError::Cancelled);
        assert_eq!(cancelled["kind"], serde_json::json!("cancelled"));
        assert!(cancelled.get("line").is_none());
        assert!(cancelled.get("code").is_none());
        assert!(cancelled.get("parserMessage").is_none());
    }

    /// A source that does not parse is diagnosed only when the view will show the error. While
    /// streaming it keeps the previous diagram, so the second parse would be wasted work on
    /// every half-written keystroke.
    #[test]
    fn a_streaming_failure_is_not_diagnosed() {
        const BROKEN: &str = "flowchart LR\n  A[unclosed";
        let control = OperationControl::new();
        let error = RenderError::Engine("unclosed bracket".into());

        let shown = diagnose_for_error(BROKEN, &error, false, &control)
            .expect("a shown failure carries the parser's diagnostic");
        assert_eq!(shown.line, Some(2), "{shown:?}");
        assert_eq!(
            diagnose_for_error(BROKEN, &error, true, &control),
            None,
            "a streaming failure is not the view's error to explain"
        );

        // The render's own cancellation reaches the diagnostic too, so a superseded render does
        // not keep a parse and its deadline going in the background.
        control.cancel();
        assert_eq!(
            diagnose_for_error(BROKEN, &error, false, &control),
            None,
            "a cancelled render stops diagnosing"
        );
    }

    /// One prop update, the way the effect sees it: the commit is planned and then committed.
    fn update(
        code: &str,
        stream_id: &str,
        version: Option<u64>,
        streaming: bool,
        seen: &mut Option<SeenText>,
    ) -> Commit {
        let commit = plan_commit(code.to_string(), version, seen.as_ref())
            .with_block(Some(stream_id.to_string()), streaming);
        remember_commit(seen, &commit, version);
        commit
    }

    /// §01 of the audit: two finished messages holding the exact same diagram. With a revision
    /// the second block renders on its first commit instead of waiting for a change.
    #[test]
    fn a_new_block_with_identical_text_renders_when_the_host_versions_text() {
        let text = "flowchart LR\n  A --> B";
        let mut seen = None;
        let mut state = ViewState::default();

        let a = update(text, "A", Some(1), false, &mut seen);
        assert_eq!(
            state.content(&a, Ok(diagram(1.0))),
            ViewContent::Diagram(diagram(1.0))
        );

        let b = update(text, "B", Some(2), false, &mut seen);
        assert!(b.text_changed, "a new revision owns the text");
        assert_eq!(
            state.content(&b, Ok(diagram(2.0))),
            ViewContent::Diagram(diagram(2.0)),
            "B shows its own diagram at once, not a placeholder"
        );

        // The same while B is still generating: the diagram is there from the first commit.
        let mut seen = None;
        let mut state = ViewState::default();
        state.content(
            &update(text, "A", Some(1), true, &mut seen),
            Ok(diagram(1.0)),
        );
        let b = update(text, "B", Some(2), true, &mut seen);
        assert_eq!(
            state.content(&b, Ok(diagram(2.0))),
            ViewContent::Diagram(diagram(2.0))
        );
    }

    /// Without a revision the string is all there is: a switch with unchanged text waits, which
    /// is the safe half of the trade-off and what the docs promise for hosts that pass none.
    #[test]
    fn without_a_revision_a_switch_with_unchanged_text_waits_for_its_text() {
        let text = "flowchart LR\n  A --> B";
        let mut seen = None;
        let mut state = ViewState::default();

        state.content(&update(text, "A", None, false, &mut seen), Ok(diagram(1.0)));
        let b = update(text, "B", None, false, &mut seen);
        assert!(!b.text_changed);
        assert_eq!(
            state.content(&b, Ok(diagram(2.0))),
            ViewContent::Placeholder
        );
        assert!(state.is_awaiting_text());

        // B's own text (a different source) ends the wait.
        let b = update("flowchart LR\n  B --> C", "B", None, false, &mut seen);
        assert!(b.text_changed);
        assert_eq!(
            state.content(&b, Ok(diagram(3.0))),
            ViewContent::Diagram(diagram(3.0))
        );
    }

    /// A theme change while the view waits for B's text must not let A's diagram in.
    #[test]
    fn a_render_during_the_wait_does_not_fill_the_new_block() {
        let text = "flowchart LR\n  A --> B";
        let mut seen = None;
        let mut state = ViewState::default();
        state.content(
            &update(text, "A", Some(1), true, &mut seen),
            Ok(diagram(1.0)),
        );

        // B arrives with A's revision: the text is not B's.
        let b = update(text, "B", Some(1), true, &mut seen);
        assert_eq!(
            state.content(&b, Ok(diagram(1.0))),
            ViewContent::Placeholder
        );
        // A theme change re-renders the same commit (same revision, no new text).
        assert_eq!(
            state.content(&b, Ok(diagram(1.0))),
            ViewContent::Placeholder
        );
        assert_eq!(state.last_ok(), None);
    }

    #[test]
    fn a_first_commit_is_always_new_text() {
        let mut seen = None;
        assert!(plan_commit("flowchart LR\nA-->B".into(), None, seen.as_ref()).text_changed);
        remember_commit(
            &mut seen,
            &Commit::new("flowchart LR\nA-->B", None, false),
            None,
        );
        // A host that starts passing revisions mid-stream: the text is taken as new once.
        assert!(plan_commit("flowchart LR\nA-->B".into(), Some(1), seen.as_ref()).text_changed);
        remember_commit(
            &mut seen,
            &Commit::new("flowchart LR\nA-->B", None, false),
            Some(1),
        );
        // Then revisions decide.
        assert!(!plan_commit("flowchart LR\nA-->B".into(), Some(1), seen.as_ref()).text_changed);
        assert!(plan_commit("flowchart LR\nA-->B".into(), Some(2), seen.as_ref()).text_changed);
    }

    /// The end of a generated block must not be swallowed by the debouncer's pending text.
    ///
    /// A queued update used to advance the "seen text" baseline before it was committed, so
    /// when generation ended the final commit looked unchanged and the view waited forever for
    /// text it already had.
    #[test]
    fn a_pending_edit_does_not_cross_blocks_and_the_final_text_still_lands() {
        for versioned in [true, false] {
            let rev = |n| versioned.then_some(n);
            let mut history = TextHistory::default();
            let mut state = ViewState::default();
            let a = history
                .observe("A".into(), rev(1), false)
                .with_block(Some("A".into()), true);
            remember_commit(&mut history.committed, &a, rev(1));
            state.content(&a, Ok(diagram(1.0)));
            assert!(history.observe("A2".into(), rev(2), false).text_changed);
            let switch = history
                .observe("A2".into(), rev(2), true)
                .with_block(Some("B".into()), true);
            remember_commit(&mut history.committed, &switch, rev(2));
            assert!(!switch.text_changed);
            assert_eq!(state.begin(&switch), ViewContent::Placeholder);
            assert!(state.is_awaiting_text());
            assert!(history.observe("B".into(), rev(3), false).text_changed);
            let end = history
                .observe("B".into(), rev(3), false)
                .with_block(Some("B".into()), false);
            assert_eq!(
                state.content(&end, Ok(diagram(2.0))),
                ViewContent::Diagram(diagram(2.0))
            );
        }
    }

    #[test]
    fn the_last_commit_of_a_generated_block_still_carries_its_text() {
        let mut seen = None;
        let mut state = ViewState::default();

        // A's first commit.
        let a = update("flowchart LR\n  A --> B", "A", Some(1), true, &mut seen);
        assert_eq!(
            state.content(&a, Ok(diagram(1.0))),
            ViewContent::Diagram(diagram(1.0))
        );

        // The host switches to B before writing B's text: A's text must not be filed under B.
        let b = plan_commit("flowchart LR\n  A --> B".into(), Some(1), seen.as_ref())
            .with_block(Some("B".into()), true);
        assert!(!b.text_changed);
        assert_eq!(state.begin(&b), ViewContent::Placeholder);
        assert!(state.is_awaiting_text());

        // B's text arrives during the quiet window, so the effect defers it and must not
        // remember it yet.
        let queued = plan_commit("flowchart LR\n  B --> C".into(), Some(2), seen.as_ref())
            .with_block(Some("B".into()), true);
        assert!(queued.text_changed);
        assert!(state.is_awaiting_text());

        // Generation ends before the timer fires: the final commit still says the text is new.
        let end = plan_commit("flowchart LR\n  B --> C".into(), Some(2), seen.as_ref())
            .with_block(Some("B".into()), false);
        assert!(end.text_changed, "the final text is not already committed");
        assert_eq!(
            state.content(&end, Ok(diagram(2.0))),
            ViewContent::Diagram(diagram(2.0))
        );
    }

    /// The late result of a superseded request must never reach the screen.
    ///
    /// Rendered here instead of raced through a live app: a background render that is
    /// superseded is cancelled before it can deliver at all, so a real race would prove the
    /// cancellation and leave the ordering check below untested.
    mod delivery {
        use super::*;

        /// A diagram whose width names it, so the screen says which one arrived.
        fn named(width: f32) -> Arc<RenderedDiagram> {
            Arc::new(
                RenderedDiagram::new(format!("<svg width=\"{width}\"/>"), width, width / 2.0)
                    .expect("valid test diagram"),
            )
        }

        /// Shows the width of the diagram it ended up with: 2 when the newest request wins.
        #[component]
        fn OutOfOrder() -> impl IntoElement {
            let state = stored(ViewState::default());
            let display = DisplayState::new(&ViewContent::Placeholder);
            let request = stored(Seq::default());
            let target = RenderTarget {
                state,
                display,
                last_diagnostic: stored(None::<Diagnostic>),
                request,
                reporter: stored(Reporter::default()),
            };

            let commit = Commit::new("flowchart LR\n  A --> B".to_string(), None, false);
            let superseded = request.with(Seq::claim);
            let newest = request.with(Seq::claim);
            let settled = stored(false);
            effect(move || {
                if settled.with(|done| *done) {
                    return;
                }
                settled.with(|done| *done = true);
                // The newest request commits first; the one it superseded finishes afterwards.
                deliver(newest, &commit, Ok(named(2.0)), None, target);
                deliver(superseded, &commit, Ok(named(1.0)), None, target);
            });

            view().child(dynamic(move || {
                let width = match display.slot.get() {
                    DisplaySlot::Diagram => display.natural_size.get().0,
                    _ => 0.0,
                };
                text(format!("width:{width}")).into_element()
            }))
        }

        static COUNTER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

        #[test]
        fn a_late_result_never_replaces_the_newest_diagram() {
            let _guard = COUNTER_LOCK.lock().unwrap_or_else(|err| err.into_inner());
            let config = nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<OutOfOrder>());
            let mut app = nsh_testing::Headless::start(config).expect("the app starts");
            app.first_render().expect("the first frame mounts");
            app.wait_for_within("text:width:2", std::time::Duration::from_secs(20))
                .expect("the newest diagram stays on screen");
        }

        const SAMPLE_A: &str = "flowchart LR\n  A[Start] --> B[End]";
        const SAMPLE_B: &str = "flowchart TD\n  X[One] --> Y[Two] --> Z[Three]";

        #[component]
        fn ReuseHarness() -> impl IntoElement {
            let code = signal(SAMPLE_A.to_string());
            let max_width = signal(Some(240.0f32));
            let label = signal(Some("lbl-0".to_string()));
            let step = signal("init".to_string());

            view()
                .child(MermaidView::element(MermaidViewProps {
                    code: code.into(),
                    theme: MermaidTheme::TokyoNightLight.as_str().to_string().into(),
                    fit: Some("contain".to_string()).into(),
                    max_width: max_width.into(),
                    label: label.into(),
                    show_stream_stats: true.into(),
                    ..Default::default()
                }))
                .child(view().child(text("Resize100")).on_press(move || {
                    for i in 1..=100u32 {
                        max_width.set(Some(100.0 + i as f32));
                        label.set(Some(format!("lbl-{i}")));
                    }
                    step.set("resized".to_string());
                }))
                .child(view().child(text("SwapB")).on_press(move || {
                    code.set(SAMPLE_B.to_string());
                    step.set("swapped".to_string());
                }))
                .child(view().child(text("ToError")).on_press(move || {
                    code.set("flowchart LR\n  A[unclosed".to_string());
                    step.set("errored".to_string());
                }))
                .child(view().child(text("ToEmpty")).on_press(move || {
                    code.set(String::new());
                    step.set("empty".to_string());
                }))
                .child(dynamic(move || {
                    text(format!("step:{}", step.get())).into_element()
                }))
        }

        #[test]
        fn layout_and_label_updates_reuse_image_src_and_node_across_100_resizes() {
            let _guard = COUNTER_LOCK.lock().unwrap_or_else(|err| err.into_inner());
            let config =
                nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<ReuseHarness>());
            let mut app = nsh_testing::Headless::start(config).expect("the app starts");
            app.first_render().expect("the first frame mounts");
            app.wait_for_within(
                "text:/stream: 1 commits · diagram/",
                Duration::from_secs(20),
            )
            .expect("initial diagram renders");

            let before_resize = test_counters::snapshot();
            app.press("Resize100").expect("resize press lands");
            app.wait_for_within("text:step:resized", Duration::from_secs(20))
                .expect("100 resize updates complete");
            app.wait_until("final label applied", Duration::from_secs(20), |screen| {
                screen.layout("label:lbl-100").ok().flatten().is_some()
            })
            .expect("label updated to lbl-100");
            let after_resize = test_counters::snapshot();

            assert_eq!(
                after_resize.0 - before_resize.0,
                0,
                "100 size/label updates must not re-encode SVG data URI"
            );
            assert_eq!(
                after_resize.1 - before_resize.1,
                0,
                "100 size/label updates must not re-submit image src"
            );
            assert_eq!(
                after_resize.2 - before_resize.2,
                0,
                "100 size/label updates must not recreate the <Image> node"
            );

            // Switching to a different diagram encodes once, submits once, and reuses the <Image> node.
            let initial_height = app
                .screen()
                .layout("label:lbl-100")
                .ok()
                .flatten()
                .expect("diagram layout exists")
                .bounds
                .size
                .height
                .0;
            app.press("SwapB").expect("swap press lands");
            app.wait_until("second diagram lands", Duration::from_secs(20), |screen| {
                screen
                    .layout("label:lbl-100")
                    .ok()
                    .flatten()
                    .is_some_and(|l| (l.bounds.size.height.0 - initial_height).abs() > 1.0)
            })
            .expect("second diagram replaces the first");
            let after_swap = test_counters::snapshot();
            assert_eq!(
                after_swap.0 - after_resize.0,
                1,
                "switching diagram must encode the new SVG exactly once"
            );
            assert_eq!(
                after_swap.1 - after_resize.1,
                1,
                "switching diagram must submit the new image src once"
            );
            assert_eq!(
                after_swap.2 - after_resize.2,
                0,
                "switching between two diagrams must reuse the existing <Image> node"
            );

            // Transitioning to error and then empty releases the image cleanly without extra encodes.
            app.press("ToError").expect("error press lands");
            app.wait_for_within("text:/stream: 3 commits · error/", Duration::from_secs(20))
                .expect("error state shown");
            let after_error = test_counters::snapshot();
            assert_eq!(
                after_error.0 - after_swap.0,
                0,
                "transitioning to error must not encode a data URI"
            );

            app.press("ToEmpty").expect("empty press lands");
            app.wait_for_within("text:/stream: 4 commits · error/", Duration::from_secs(20))
                .expect("empty error state shown");
            let after_empty = test_counters::snapshot();
            assert_eq!(
                after_empty.0 - after_error.0,
                0,
                "clearing to empty must not encode a data URI"
            );
        }
    }
}
