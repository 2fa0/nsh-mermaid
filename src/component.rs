use std::time::Instant;

use nsh_core::prelude::*;

use crate::debounce::{Coalescer, DEFAULT_QUIET_MS, DebouncePolicy, Due};
use crate::engine::render_mermaid;
use crate::layout::{DisplayBounds, display_size};
use crate::options::{RenderOptionOverrides, RenderOptions};
use crate::stream::{ViewContent, ViewState};
use crate::theme::MermaidTheme;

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
    /// Treat `code` as still being generated: a source that does not parse keeps the last
    /// valid diagram instead of replacing it with an error. Default: `false`.
    #[prop(default = false)]
    pub streaming: Prop<bool>,
    /// Identity of the code block being shown. A new id drops the retained diagram, so a
    /// component reused for another block never shows the previous block's diagram.
    pub stream_id: Prop<Option<String>>,
    /// Quiet period in milliseconds before a change is committed while `streaming` (default:
    /// 150). `0` commits every change. Continuous input still commits at least every 600 ms.
    pub debounce_ms: Prop<Option<u32>>,
}

/// Native Mermaid diagram view rendered headlessly via Merman + NSH's built-in `resvg` `<Image>`.
#[component]
pub fn MermaidView(props: MermaidViewProps) -> impl IntoElement {
    // The last valid diagram belongs to this component instance, not to a global cache:
    // two blocks that render the same source must not guess each other's state.
    let state = stored(ViewState::default());

    // Coalescing keeps its own copy of the newest text, so the timer commits what arrived
    // last, not what was current when it was scheduled.
    let committed = signal(props.code.get());
    let latest = stored(props.code.get());
    let coalescer = stored(Coalescer::new(DebouncePolicy::default()));
    let pending_timer = stored(None::<Spawned<()>>);
    let bound_block = stored(props.stream_id.get());

    let rendered = computed(move || {
        let source = committed.get();
        let stream_id = props.stream_id.get();
        let streaming = props.streaming.get();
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
        let options = RenderOptions::with_theme(theme)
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
            });
        let result = render_mermaid(&source, &options);
        state.with(|state| state.content(stream_id.as_deref(), streaming, result))
    });

    // While streaming, bursts of `code` changes collapse into one render. Everything the
    // timer needs lives in signals: a cancelled timeout never writes, and a render is always
    // synchronous with the text it shows, so no result can arrive out of order.
    effect(move || {
        let code = props.code.get();
        let streaming = props.streaming.get();
        let stream_id = props.stream_id.get();
        let quiet_ms = props.debounce_ms.get().unwrap_or(DEFAULT_QUIET_MS);

        latest.with(|latest| *latest = code.clone());

        // Another block: drop the previous block's pending work and show its text now.
        let block_changed = bound_block.with(|bound| bound.as_deref() != stream_id.as_deref());
        if block_changed {
            bound_block.with(|bound| *bound = stream_id.clone());
            pending_timer.with(|timer| {
                if let Some(timer) = timer.take() {
                    timer.cancel();
                }
            });
            coalescer.with(Coalescer::reset);
            committed.set(code);
            return;
        }

        pending_timer.with(|timer| {
            if let Some(timer) = timer.take() {
                timer.cancel();
            }
        });

        if !streaming || quiet_ms == 0 {
            coalescer.with(Coalescer::reset);
            committed.set(code);
            return;
        }

        let policy = DebouncePolicy::from_quiet_ms(quiet_ms);
        let due = coalescer.with(|coalescer| {
            coalescer.set_policy(policy);
            coalescer.on_input(Instant::now())
        });
        match due {
            Due::Now => committed.set(code),
            Due::After(delay) => {
                let timer = set_timeout(delay, move || {
                    pending_timer.with(|timer| {
                        timer.take();
                    });
                    coalescer.with(Coalescer::on_fire);
                    committed.set(latest.with(|latest| latest.clone()));
                });
                pending_timer.with(|slot| *slot = Some(timer));
            }
        }
    });

    view().child(dynamic(move || match rendered.get() {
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

            image(diagram.data_uri)
                .w(px(w))
                .h(px(h))
                .label(label)
                .into_element()
        }
        ViewContent::Placeholder => view().p_3().into_element(),
        ViewContent::Error(err) => view()
            .p_3()
            .rounded_md()
            .child(text(format!("Mermaid render error: {err}")))
            .into_element(),
    }))
}
