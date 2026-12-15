use std::sync::Arc;
use std::time::Instant;

use nsh_core::element::{Arg, JsHost, JsIn, JsKind, JsOwned, JsValue, PropError, TsTypes};
use nsh_core::prelude::*;
use nsh_core::{JsonValue, element::Callback};

use crate::debounce::{Coalescer, DEFAULT_QUIET_MS, DebouncePolicy, Due};
use crate::engine::{self, OperationControl, RenderedDiagram, cached_mermaid};
use crate::error::RenderError;
use crate::layout::{DisplayBounds, display_size};
use crate::options::{RenderOptionOverrides, RenderOptions};
use crate::render_task::{self, Seq};
use crate::stream::{Commit, ViewContent, ViewState};
use crate::theme::MermaidTheme;

/// What the effect saw last: the host's revision when it passes one, the text otherwise.
///
/// The two live together because a revision alone cannot tell whether the text it names has
/// arrived, and the text alone cannot tell two blocks with the same diagram apart.
#[derive(Debug, Clone, PartialEq)]
struct SeenText {
    version: Option<u64>,
    code: String,
}

/// Turns a prop update into a commit, deciding whether the text is new for its block.
///
/// With a host-supplied revision the answer is exact: two messages that happen to hold the
/// same diagram carry different revisions, so the second one renders immediately instead of
/// waiting for a text change that may never come. Without a revision only the string is
/// available, which cannot tell "a new block with this text" from "a new block whose text has
/// not arrived"; the block stays a placeholder in that case rather than showing the previous
/// block's diagram. [`SeenText`] records what was seen so the next update can be compared.
fn plan_commit(code: String, version: Option<u64>, seen: &mut Option<SeenText>) -> Commit {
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
    *seen = Some(SeenText {
        version,
        code: code.clone(),
    });
    if text_changed {
        Commit::new(code, None, false)
    } else {
        Commit::unchanged_text(code, None, false)
    }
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
        "(event: { message: string; code?: string; help?: string; line?: number; column?: number }) => void"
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
    fn failed(&self, source: &str, error: &RenderError) {
        let Some(report) = &self.failed else {
            return;
        };
        report.callback.post(error_event(source, error));
    }
}

/// The payload `on_render` reports: the size the view draws at, nothing else.
fn render_event(diagram: &RenderedDiagram) -> JsonValue {
    serde_json::json!({
        "width": diagram.width,
        "height": diagram.height,
    })
}

/// The payload `on_error` reports: the render error, and the parser's own diagnostic when the
/// failure came from parsing.
///
/// The keys are a contract with `tsx/index.tsx`'s `MermaidErrorEvent`; `diagnose` adds only
/// the ones it has, so a host treats every field but `message` as optional.
fn error_event(source: &str, error: &RenderError) -> JsonValue {
    let mut event = serde_json::Map::new();
    event.insert("message".to_owned(), JsonValue::String(error.to_string()));
    if let Some(diagnostic) = crate::diagnostic::diagnose(source) {
        event.insert(
            "parserMessage".to_owned(),
            JsonValue::String(diagnostic.message),
        );
        if let Some(code) = diagnostic.code {
            event.insert("code".to_owned(), JsonValue::String(code));
        }
        if let Some(help) = diagnostic.help {
            event.insert("help".to_owned(), JsonValue::String(help));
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

/// Everything one render needs: what to draw, for which request, and where to report.
struct RenderJob {
    seq: u64,
    commit: Commit,
    options: RenderOptions,
    state: Stored<ViewState>,
    rendered: Signal<ViewContent>,
    request: Stored<Seq>,
    reporter: Reporter,
}

/// The render a view is waiting for, kept so the next request can stop it.
struct PendingRender {
    control: OperationControl,
    task: Spawned<()>,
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
    RenderOptions::with_theme(theme)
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
            custom_css: props.custom_css.get(),
            stroke_width: props.stroke_width.get(),
            border_radius: props.border_radius.get(),
            font_size: props.font_size.get(),
        })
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
    state: Stored<ViewState>,
    rendered: Signal<ViewContent>,
    request: Stored<Seq>,
    reporter: &Reporter,
) {
    if !request.with(|request| request.is_current(seq)) {
        return;
    }
    let content = state.with(|state| state.content(commit, result.clone()));
    report(reporter, commit, &result, &content);
    rendered.set(content);
}

/// Tells the host what the view now shows: a diagram it just rendered, or an error it is
/// showing. A failure that left the previous diagram in place (streaming) is not reported.
fn report(
    reporter: &Reporter,
    commit: &Commit,
    result: &Result<Arc<RenderedDiagram>, RenderError>,
    content: &ViewContent,
) {
    match content {
        ViewContent::Diagram(diagram) if result.is_ok() => reporter.rendered(diagram),
        ViewContent::Error(error) => reporter.failed(&commit.code, error),
        _ => {}
    }
}

/// Starts the render for `job` and returns what is needed to stop it.
///
/// On a platform with threads the work moves to the runtime's blocking pool, one gate slot at a
/// time, and the result is committed back on the engine thread. Without threads (the web) the
/// render runs inline: there is nothing to block, and the deadline in the control still applies.
#[cfg(not(target_arch = "wasm32"))]
fn start_render(job: RenderJob) -> (Spawned<()>, OperationControl) {
    let RenderJob {
        seq,
        commit,
        options,
        state,
        rendered,
        request,
        reporter,
    } = job;
    let control = engine::control(&options);
    let worker = control.clone();
    let worker_options = options.clone();
    let code = commit.code.clone();
    let task = spawn(async move {
        let joined = blocking(move || {
            let Some(_slot) = render_task::gate().acquire(|| worker.is_cancelled()) else {
                return Err(engine::RenderError::Engine(
                    "render cancelled: abandoned while waiting for a render slot".to_owned(),
                ));
            };
            engine::render_mermaid_shared_controlled(&code, &worker_options, &worker)
        })
        .await;
        let result = joined.unwrap_or_else(|_| {
            Err(engine::RenderError::Engine(
                "the render thread stopped without an answer".to_owned(),
            ))
        });
        deliver(seq, &commit, result, state, rendered, request, &reporter);
    });
    (task, control)
}

#[cfg(target_arch = "wasm32")]
fn start_render(job: RenderJob) -> (Spawned<()>, OperationControl) {
    let RenderJob {
        seq,
        commit,
        options,
        state,
        rendered,
        request,
        reporter,
    } = job;
    let control = engine::control(&options);
    let result = engine::render_mermaid_shared_controlled(&commit.code, &options, &control);
    deliver(seq, &commit, result, state, rendered, request, &reporter);
    (spawn(async {}), control)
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
    // Coalescing keeps its own copy of the newest text, so the timer commits what arrived
    // last, not what was current when it was scheduled.
    let latest = stored(props.code.get());
    let coalescer = stored(Coalescer::new(DebouncePolicy::default()));
    let pending_timer = stored(None::<Spawned<()>>);
    let bound_block = stored(props.stream_id.get());
    // `show_stream_stats` counts commits in plain state and mirrors them into a signal, so
    // reading the counter never subscribes the effect that writes it.
    let commit_stats = stored((0u32, 0u64));
    let stats_text = signal((0u32, 0u64));
    let first_commit = stored(None::<Instant>);

    // What the effect saw last: the host's revision when it passes one, the text otherwise.
    // A block change that arrives without new text is a half-applied switch, and the old text
    // must not be filed under the new block.
    let seen_text = stored(None::<SeenText>);
    // Whether the previous effect run was already streaming: the stats describe one run of
    // generation, so starting another one starts a new count.
    let was_streaming = stored(props.streaming.get());

    let commit_now = move |commit: Commit| {
        committed.set(commit);
        let elapsed_ms = first_commit
            .with(|first| first.get_or_insert_with(Instant::now).elapsed().as_millis() as u64);
        commit_stats.with(|stats| *stats = (stats.0 + 1, elapsed_ms));
        stats_text.set(commit_stats.get());
    };

    // What the view draws. A diagram already in the cache is shown on the first frame, so
    // scrolling back through a transcript never flashes an empty box for a diagram that is
    // one lookup away.
    let initial_commit = committed.get();
    let rendered = signal(state.with(|state| {
        match cached_mermaid(&initial_commit.code, &view_options(&props)) {
            Ok(Some(diagram)) => state.content(&initial_commit, Ok(diagram)),
            _ => state.begin(&initial_commit),
        }
    }));

    // The request the view is on, so a render that finishes late cannot overwrite a newer
    // one; and the render in flight, so a newer request (or an unmount) can stop it.
    let request = stored(Seq::default());
    let pending_render = stored(None::<PendingRender>);

    // Rendering is the expensive part of a Mermaid view: parsing, layout and SVG generation all
    // happen here. The cache answers most updates synchronously (that is what streaming and
    // scrolling mostly do); a miss goes to the blocking pool under a cancellable control, and
    // the reactive thread stays free while it runs.
    let option_props = props.clone();
    effect(move || {
        let commit = committed.get();
        let options = view_options(&option_props);
        let reporter = Reporter::from_props(&option_props);

        // A newer request supersedes the one in flight: stop it at Merman's next checkpoint
        // rather than letting it finish into a result nobody wants.
        pending_render.with(|slot| {
            if let Some(pending) = slot.take() {
                pending.control.cancel();
                pending.task.cancel();
            }
        });

        // Fill the gap while the render runs: a new block shows nothing, the same block keeps
        // the diagram it already has.
        rendered.set(state.with(|state| state.begin(&commit)));

        match cached_mermaid(&commit.code, &options) {
            Ok(Some(diagram)) => {
                let result = Ok(diagram);
                let content = state.with(|state| state.content(&commit, result.clone()));
                report(&reporter, &commit, &result, &content);
                rendered.set(content);
            }
            Err(error) => {
                let result = Err(error);
                let content = state.with(|state| state.content(&commit, result.clone()));
                report(&reporter, &commit, &result, &content);
                rendered.set(content);
            }
            Ok(None) => {
                let job = RenderJob {
                    seq: request.with(Seq::claim),
                    commit,
                    options,
                    state,
                    rendered,
                    request,
                    reporter,
                };
                let (task, control) = start_render(job);
                pending_render.with(|slot| *slot = Some(PendingRender { control, task }));
            }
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
        let commit = seen_text.with(|seen| plan_commit(code.clone(), version, seen));
        latest.with(|latest| *latest = code.clone());

        pending_timer.with(|timer| {
            if let Some(timer) = timer.take() {
                timer.cancel();
            }
        });

        // Another block drops the previous block's pending work; generation ending commits the
        // pending text at once, so the final source is shown without waiting for a quiet period.
        let block_changed = bound_block.with(|bound| bound.as_deref() != stream_id.as_deref());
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
            commit_now(commit.with_block(stream_id, streaming));
            return;
        }

        let policy = DebouncePolicy::from_quiet_ms(quiet_ms);
        let due = coalescer.with(|coalescer| {
            coalescer.set_policy(policy);
            coalescer.on_input(Instant::now())
        });
        match due {
            Due::Now => commit_now(commit.with_block(stream_id, streaming)),
            Due::After(delay) => {
                // `stream_id` and `streaming` are captured as scheduled: any change to them
                // re-runs this effect and cancels the timer, and an unmount cancels the task
                // with its owner, so a late commit can neither write nor show a stale block.
                let timer = set_timeout(delay, move || {
                    pending_timer.with(|timer| {
                        timer.take();
                    });
                    coalescer.with(Coalescer::on_fire);
                    // The timer only survives while the block, the flag and the text stay put,
                    // so the revision this commit was scheduled for still holds; only the text
                    // may have grown, which the `latest` copy has.
                    commit_now(latest.with(|latest| {
                        commit
                            .clone()
                            .with_text(latest.clone())
                            .with_block(stream_id, streaming)
                    }));
                });
                pending_timer.with(|slot| *slot = Some(timer));
            }
        }
    });

    view()
        .child(dynamic(move || match rendered.get() {
            ViewContent::Diagram(diagram) => {
                let bounds = DisplayBounds {
                    fit_contain: props.fit.get().as_deref() == Some("contain"),
                    width: props.width.get(),
                    height: props.height.get(),
                    max_width: props.max_width.get(),
                    max_height: props.max_height.get(),
                };
                // Sizing never invalidates a diagram that rendered: fall back to its own size.
                let (w, h) = display_size(diagram.width, diagram.height, &bounds)
                    .unwrap_or((diagram.width, diagram.height));
                let label = props
                    .label
                    .get()
                    .unwrap_or_else(|| "Mermaid diagram".to_string());

                image(diagram.data_uri.clone())
                    .w(px(w))
                    .h(px(h))
                    .label(label)
                    .into_element()
            }
            ViewContent::Placeholder => view().p_3().into_element(),
            ViewContent::Error(err) => {
                // Only on the failure path, and only while the card is showing: the parser is
                // asked for a position once per failed render, not once per frame.
                let diagnostic = crate::diagnostic::diagnose(&committed.get().code);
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
            let state = match rendered.get() {
                ViewContent::Diagram(_) => "diagram",
                ViewContent::Placeholder => "placeholder",
                ViewContent::Error(_) => "error",
            };
            view()
                .p_1()
                .child(text(format!(
                    "stream: {commits} commits · {state} · last {elapsed_ms} ms after the first"
                )))
                .into_element()
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::RenderedDiagram;
    use crate::stream::{ViewContent, ViewState};

    fn diagram(width: f32) -> std::sync::Arc<RenderedDiagram> {
        std::sync::Arc::new(RenderedDiagram {
            svg: format!("<svg width=\"{width}\"/>"),
            data_uri: format!("data:image/svg+xml;base64,{width}"),
            width,
            height: width / 2.0,
        })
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
        assert_eq!(
            event["message"],
            serde_json::json!("Mermaid source is empty")
        );
        assert!(event.get("line").is_none());
        assert!(event.get("code").is_none());
    }

    /// One prop update, the way the effect sees it.
    fn update(
        code: &str,
        stream_id: &str,
        version: Option<u64>,
        streaming: bool,
        seen: &mut Option<SeenText>,
    ) -> Commit {
        plan_commit(code.to_string(), version, seen)
            .with_block(Some(stream_id.to_string()), streaming)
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
        assert!(plan_commit("flowchart LR\nA-->B".into(), None, &mut seen).text_changed);
        // A host that starts passing revisions mid-stream: the text is taken as new once.
        let mut seen = Some(SeenText {
            version: None,
            code: "flowchart LR\nA-->B".into(),
        });
        assert!(plan_commit("flowchart LR\nA-->B".into(), Some(1), &mut seen).text_changed);
        // Then revisions decide.
        assert!(!plan_commit("flowchart LR\nA-->B".into(), Some(1), &mut seen).text_changed);
        assert!(plan_commit("flowchart LR\nA-->B".into(), Some(2), &mut seen).text_changed);
    }
}
