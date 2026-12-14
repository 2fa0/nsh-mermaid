use nsh_core::prelude::*;

use crate::engine::render_mermaid;
use crate::options::{RenderOptionOverrides, RenderOptions};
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
    /// Optional accessible label for screen readers.
    pub label: Prop<Option<String>>,
}

/// Native Mermaid diagram view rendered headlessly via Merman + NSH's built-in `resvg` `<Image>`.
#[component]
pub fn MermaidView(props: MermaidViewProps) -> impl IntoElement {
    let rendered = computed(move || {
        let source = props.code.get();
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
        render_mermaid(&source, &options)
    });

    view().child(dynamic(move || match rendered.get() {
        Ok(diagram) => {
            let w = props.width.get().unwrap_or(diagram.width);
            let h = props.height.get().unwrap_or(diagram.height);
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
        Err(err) => view()
            .p_3()
            .rounded_md()
            .child(text(format!("Mermaid render error: {err}")))
            .into_element(),
    }))
}
