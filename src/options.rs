//! Rendering options builder modeled after `beautiful-mermaid`'s `RenderOptions`,
//! extended with typed [`SvgStyleOptions`] overrides for `resvg` polish.

use std::time::Duration;

use crate::svg::SvgStyleOptions;
use crate::theme::{DiagramColors, MermaidTheme, ResolvedPalette};

/// Default diagram canvas padding (in logical points) applied around `beautiful-mermaid` themes.
pub const DEFAULT_PADDING: f32 = 16.0;

/// Default cap on how much Mermaid source one render accepts (128 KiB).
///
/// Diagram source usually comes from a model, so it is treated as untrusted input: a fence
/// larger than this is refused before any parsing starts.
pub const DEFAULT_MAX_SOURCE_BYTES: usize = 128 * 1024;

/// Default cap on the SVG markup one render may produce (4 MiB).
///
/// The check runs before the base64 `data:` URI is built, so an oversized diagram costs one
/// string, not two.
pub const DEFAULT_MAX_SVG_BYTES: usize = 4 * 1024 * 1024;

/// Default cap on the nodes one SVG may contain (500).
///
/// Counted on the rendered markup (groups carrying `class="node"`), so it also covers node
/// families a caller never named: a model that emits thousands of boxes is refused before the
/// host has to lay out and cache the result. Families that draw no node groups (sequence,
/// pie, …) are governed by the byte and canvas budgets instead.
pub const DEFAULT_MAX_NODES: usize = 500;

/// Default cap on expanded flowchart edges parsed by Merman (1,000).
///
/// Independent of [`DEFAULT_MAX_NODES`]: edge groups such as `A & B --> C & D` count by their
/// expanded edges (4) during parsing before layout runs.
pub const DEFAULT_MAX_EDGES: usize = 1_000;

/// Default cap on the diagram canvas in logical points squared (24 MP).
///
/// `width * height` of the rendered `viewBox`. A rasterizer asked for this diagram at scale 2
/// allocates four times this many pixels, which is why the cap sits well under the PNG
/// rasterizer's own 16 MP ceiling: the point canvas is the diagram's own size, not one
/// export's raster.
pub const DEFAULT_MAX_CANVAS_PIXELS: u64 = 24_000_000;

/// Default wall-clock budget for one render, from parse to finished SVG (2 seconds).
///
/// Enforced by Merman at its own checkpoints; see [`RenderLimits`].
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(2);

/// Source ceiling of the confirmed budget (512 KiB).
///
/// "Render anyway" raises the ceiling; it does not remove it. An untrusted fence is still an
/// untrusted fence after a user pressed a button.
pub const CONFIRMED_MAX_SOURCE_BYTES: usize = 512 * 1024;

/// SVG ceiling of the confirmed budget (16 MiB).
pub const CONFIRMED_MAX_SVG_BYTES: usize = 16 * 1024 * 1024;

/// Node ceiling of the confirmed budget (2,000).
pub const CONFIRMED_MAX_NODES: usize = 2_000;

/// Expanded flowchart edge ceiling of the confirmed budget (4,000).
pub const CONFIRMED_MAX_EDGES: usize = 4_000;

/// Canvas ceiling of the confirmed budget (96 MP).
pub const CONFIRMED_MAX_CANVAS_PIXELS: u64 = 96_000_000;

/// Time budget of the confirmed budget (10 seconds).
pub const CONFIRMED_TIMEOUT: Duration = Duration::from_secs(10);

/// Resource budget for a single render.
///
/// Every field is an optional ceiling; `None` turns that ceiling off. A render that trips one
/// of them fails fast instead of finishing:
///
/// * `max_source_bytes` — measured on the trimmed source, checked before any parsing and
///   before the cache is consulted, and reported as
///   [`RenderError::SourceTooLarge`](crate::RenderError::SourceTooLarge).
/// * `max_svg_bytes` — measured on the generated SVG before the base64 URI is encoded,
///   reported as [`RenderError::OutputTooLarge`](crate::RenderError::OutputTooLarge). A cache
///   hit is subject to the same ceiling as a fresh render.
/// * `timeout` — a deadline on the whole Merman operation. Merman only observes it at its own
///   checkpoints (cooperative cancellation), so an operation can overrun by the work between
///   two of them. Tripping it is reported as
///   [`RenderError::Timeout`](crate::RenderError::Timeout).
/// * `max_nodes` — node count of the finished SVG, reported as
///   [`RenderError::TooLarge`](crate::RenderError::TooLarge). Enforced when a diagram is
///   rendered and checked again on cache hits.
/// * `max_canvas_pixels` — `width * height` of the finished `viewBox`, reported as
///   [`RenderError::TooLarge`](crate::RenderError::TooLarge). Enforced on cache hits too.
///
/// Limits are not part of the cache key: the same source under the same style renders the
/// same bytes, whichever budget admitted it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct RenderLimits {
    /// Maximum source size in bytes, after trimming.
    pub max_source_bytes: Option<usize>,
    /// Maximum generated SVG size in bytes.
    pub max_svg_bytes: Option<usize>,
    /// Maximum number of nodes in the rendered SVG.
    pub max_nodes: Option<usize>,
    /// Maximum number of expanded flowchart edges admitted during parsing.
    pub max_edges: Option<usize>,
    /// Maximum `width * height` of the rendered canvas, in logical points squared.
    pub max_canvas_pixels: Option<u64>,
    /// Deadline for the whole render operation.
    pub timeout: Option<Duration>,
}

/// Which budget a request runs under.
///
/// Two named tiers instead of "default or nothing": a user pressing **Render anyway** in the
/// UI raises the ceilings ([`RenderBudget::Confirmed`]), and only a batch job that controls its
/// own input — the offline tier — renders without them at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RenderBudget {
    /// What an untrusted AI-generated fence gets: 128 KiB source, 4 MiB SVG, 24 MP canvas,
    /// 500 nodes, 1,000 flowchart edges, 2 s.
    #[default]
    Default,
    /// What the user asked for explicitly: 512 KiB source, 16 MiB SVG, 96 MP canvas, 2,000
    /// nodes, 4,000 flowchart edges, 10 s. Still bounded.
    Confirmed,
    /// No ceilings: offline batch jobs whose input the caller produced itself.
    Offline,
}

impl RenderBudget {
    /// The [`RenderLimits`] this tier stands for.
    pub const fn limits(self) -> RenderLimits {
        match self {
            Self::Default => RenderLimits {
                max_source_bytes: Some(DEFAULT_MAX_SOURCE_BYTES),
                max_svg_bytes: Some(DEFAULT_MAX_SVG_BYTES),
                max_nodes: Some(DEFAULT_MAX_NODES),
                max_edges: Some(DEFAULT_MAX_EDGES),
                max_canvas_pixels: Some(DEFAULT_MAX_CANVAS_PIXELS),
                timeout: Some(DEFAULT_TIMEOUT),
            },
            Self::Confirmed => RenderLimits {
                max_source_bytes: Some(CONFIRMED_MAX_SOURCE_BYTES),
                max_svg_bytes: Some(CONFIRMED_MAX_SVG_BYTES),
                max_nodes: Some(CONFIRMED_MAX_NODES),
                max_edges: Some(CONFIRMED_MAX_EDGES),
                max_canvas_pixels: Some(CONFIRMED_MAX_CANVAS_PIXELS),
                timeout: Some(CONFIRMED_TIMEOUT),
            },
            Self::Offline => RenderLimits::offline(),
        }
    }
}

impl RenderLimits {
    /// No ceilings at all, for offline batch jobs that control their own input.
    pub const fn offline() -> Self {
        Self {
            max_source_bytes: None,
            max_svg_bytes: None,
            max_nodes: None,
            max_edges: None,
            max_canvas_pixels: None,
            timeout: None,
        }
    }

    /// The user-confirmed tier: higher ceilings, every one of them still enforced.
    pub const fn confirmed() -> Self {
        RenderBudget::Confirmed.limits()
    }

    /// The unbounded tier under its old name.
    ///
    /// Kept so existing call sites compile; new code says [`offline`](Self::offline), which
    /// spells out that no ceilings is a choice for batch jobs, not a button in a chat UI.
    #[deprecated(
        since = "0.7.0",
        note = "use `RenderLimits::offline()`: unbounded rendering is for batch jobs that own their input"
    )]
    pub const fn unlimited() -> Self {
        Self::offline()
    }

    /// Keeps the default byte ceilings and drops the time budget.
    pub const fn without_timeout(self) -> Self {
        Self {
            timeout: None,
            ..self
        }
    }
}

impl Default for RenderLimits {
    fn default() -> Self {
        RenderBudget::Default.limits()
    }
}

/// How the rendered SVG expresses its colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SvgColorMode {
    /// Concrete sRGB hex computed in Rust: 100% compatible with `resvg` and native desktop
    /// rendering (default).
    #[default]
    Resolved,
    /// CSS custom properties on the root `<svg>`, with `color-mix()` derivations, so a browser
    /// can switch themes by editing the variables without re-rendering.
    ///
    /// `resvg` does not resolve CSS variables or `color-mix()`, so PNG export rejects this mode.
    CssVars,
}

/// Flowchart layout engine selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FlowchartLayout {
    /// Uses Merman's fast Shoal layout by default, automatically switching to Dagre when
    /// custom `node_spacing` / `layer_spacing`, a `curve`, or source-level flowchart config is
    /// present.
    #[default]
    Auto,
    /// Prefers Merman's fast Shoal layout engine (fixed spacing, low latency).
    ///
    /// Shoal has no curve interpolation and fixed spacing, so `curve`, `node_spacing` and
    /// `layer_spacing` are ignored under it. The CLI, the JSON / NDJSON protocol and the
    /// `MermaidBridge` export entry points reject that combination; the Rust API and the view
    /// props stay lenient and simply drop those fields.
    Shoal,
    /// Uses Dagre layered layout, which often produces cleaner edge routing and supports
    /// custom `node_spacing` / `layer_spacing`.
    Dagre,
}

impl FlowchartLayout {
    /// Parses a layout engine name (`"auto"`, `"shoal"`, `"dagre"`), case-insensitively.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "shoal" => Some(Self::Shoal),
            "dagre" => Some(Self::Dagre),
            _ => None,
        }
    }

    /// Canonical lowercase name for CLI, JSON, and config serialization.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Shoal => "shoal",
            Self::Dagre => "dagre",
        }
    }
}

/// Flowchart edge curve interpolation style (mirrors Mermaid's `flowchart.curve`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EdgeCurve {
    Basis,
    Linear,
    Step,
    StepBefore,
    StepAfter,
    Natural,
    Cardinal,
    MonotoneX,
    MonotoneY,
}

impl EdgeCurve {
    /// Parses a Mermaid curve name (case-insensitive; accepts camelCase, kebab-case, or snake_case).
    pub fn from_name(name: &str) -> Option<Self> {
        let normalized: String = name
            .trim()
            .chars()
            .filter(|ch| *ch != '-' && *ch != '_' && !ch.is_ascii_whitespace())
            .map(|ch| ch.to_ascii_lowercase())
            .collect();
        match normalized.as_str() {
            "basis" => Some(Self::Basis),
            "linear" => Some(Self::Linear),
            "step" => Some(Self::Step),
            "stepbefore" => Some(Self::StepBefore),
            "stepafter" => Some(Self::StepAfter),
            "natural" => Some(Self::Natural),
            "cardinal" => Some(Self::Cardinal),
            "monotonex" => Some(Self::MonotoneX),
            "monotoney" => Some(Self::MonotoneY),
            _ => None,
        }
    }

    /// Exact Mermaid `flowchart.curve` value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Basis => "basis",
            Self::Linear => "linear",
            Self::Step => "step",
            Self::StepBefore => "stepBefore",
            Self::StepAfter => "stepAfter",
            Self::Natural => "natural",
            Self::Cardinal => "cardinal",
            Self::MonotoneX => "monotoneX",
            Self::MonotoneY => "monotoneY",
        }
    }
}

/// Options controlling Mermaid diagram rendering.
///
/// Headless rendering has no host appearance signal: if `theme` is [`MermaidTheme::Auto`],
/// it defaults to light mode (`TokyoNightLight`) unless resolved explicitly with
/// [`RenderOptions::resolve_theme`] or [`RenderOptions::resolve_theme_with`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct RenderOptions {
    /// Built-in theme preset (`Auto`, any of the 15 `beautiful-mermaid` themes, or 5 classic Mermaid themes).
    pub theme: MermaidTheme,
    /// Palette overrides. Unset slots inherit from the resolved theme.
    pub colors: Option<DiagramColors>,
    /// Optional font family override (e.g. `"Inter, sans-serif"`).
    pub font: Option<String>,
    /// When `true`, omits the opaque `<rect>` canvas backdrop so the diagram blends into its host UI.
    pub transparent: bool,
    /// Extra margin in logical points added around the SVG `viewBox` (defaults to `16.0` for
    /// `beautiful-mermaid` / custom color renders, `0.0` for legacy Mermaid presets unless set).
    pub padding: Option<f32>,
    /// Optional horizontal spacing between sibling nodes (mirrors `beautiful-mermaid`'s `nodeSpacing`).
    pub node_spacing: Option<f32>,
    /// Optional vertical spacing between layers/ranks (mirrors `beautiful-mermaid`'s `layerSpacing`).
    pub layer_spacing: Option<f32>,
    /// Flowchart layout engine selection (`Auto`, `Shoal`, or `Dagre`).
    pub layout: FlowchartLayout,
    /// Optional flowchart edge curve style (e.g. `EdgeCurve::Linear`, `EdgeCurve::StepAfter`).
    pub curve: Option<EdgeCurve>,
    /// Custom SVG style overrides (`custom_css`, `stroke_width`, `border_radius`, `font_size`, etc.).
    pub svg_style: SvgStyleOptions,
    /// Emit colors as CSS variables instead of resolved hex (web-only; see [`SvgColorMode`]).
    pub color_mode: SvgColorMode,
    /// Add hover tooltips to native XY charts. Ignored by every other diagram family.
    pub interactive: bool,
    /// Render XY charts with the native pipeline. `false` keeps Merman's chart renderer, which
    /// is what a caller comparing against Mermaid v12 pixel output wants.
    pub xychart_native: bool,
    /// Resource budget for this render ([`RenderLimits::default`] unless set).
    pub limits: RenderLimits,
}

/// Optional per-request overrides applied onto a [`RenderOptions`] via
/// [`RenderOptions::with_overrides`]. Shared by UI component props and CLI payloads.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RenderOptionOverrides {
    pub bg: Option<String>,
    pub fg: Option<String>,
    pub line: Option<String>,
    pub accent: Option<String>,
    pub muted: Option<String>,
    pub surface: Option<String>,
    pub border: Option<String>,
    pub font: Option<String>,
    pub padding: Option<f32>,
    pub node_spacing: Option<f32>,
    pub layer_spacing: Option<f32>,
    pub layout: Option<FlowchartLayout>,
    pub curve: Option<EdgeCurve>,
    pub custom_css: Option<String>,
    pub stroke_width: Option<f32>,
    pub border_radius: Option<f32>,
    pub font_size: Option<f32>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            theme: MermaidTheme::Auto,
            colors: None,
            font: None,
            transparent: false,
            padding: None,
            node_spacing: None,
            layer_spacing: None,
            layout: FlowchartLayout::Auto,
            curve: None,
            svg_style: SvgStyleOptions::default(),
            color_mode: SvgColorMode::Resolved,
            interactive: false,
            xychart_native: true,
            limits: RenderLimits::default(),
        }
    }
}

impl RenderOptions {
    /// Creates options starting from a built-in [`MermaidTheme`] preset.
    pub fn with_theme(theme: MermaidTheme) -> Self {
        Self {
            theme,
            ..Self::default()
        }
    }

    /// Resolves [`MermaidTheme::Auto`] against an explicit `dark` flag (`TokyoNight` / `TokyoNightLight`).
    /// Explicit themes are left unchanged.
    pub fn resolve_theme(mut self, dark: bool) -> Self {
        self.theme = self.theme.resolve(dark);
        self
    }

    /// Resolves [`MermaidTheme::Auto`] against an explicit `dark` flag using custom light/dark presets.
    /// Explicit themes are left unchanged.
    pub fn resolve_theme_with(
        mut self,
        dark: bool,
        light: MermaidTheme,
        dark_theme: MermaidTheme,
    ) -> Self {
        self.theme = self.theme.resolve_with(dark, light, dark_theme);
        self
    }

    /// Creates Mono Mode options from just background and foreground hex colors.
    pub fn mono(bg: impl Into<String>, fg: impl Into<String>) -> Self {
        Self {
            theme: MermaidTheme::Base,
            colors: Some(DiagramColors::mono(bg, fg)),
            ..Self::default()
        }
    }

    /// Replaces the preset with a custom [`DiagramColors`] palette based on Mermaid's base theme.
    pub fn colors(mut self, colors: DiagramColors) -> Self {
        self.theme = MermaidTheme::Base;
        self.colors = Some(colors);
        self
    }

    /// Sets a custom font family.
    pub fn font(mut self, font: impl Into<String>) -> Self {
        self.font = Some(font.into());
        self
    }

    /// Toggles transparent background mode (omits the solid `<rect>` backdrop).
    pub fn transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    /// Sets explicit canvas padding around the diagram `viewBox` in logical points.
    pub fn padding(mut self, padding: f32) -> Self {
        if padding.is_finite() {
            self.padding = Some(padding.max(0.0));
        }
        self
    }

    /// Sets horizontal spacing between sibling nodes.
    pub fn node_spacing(mut self, spacing: f32) -> Self {
        if spacing.is_finite() {
            self.node_spacing = Some(spacing.max(0.0));
        }
        self
    }

    /// Sets vertical spacing between diagram layers / ranks.
    pub fn layer_spacing(mut self, spacing: f32) -> Self {
        if spacing.is_finite() {
            self.layer_spacing = Some(spacing.max(0.0));
        }
        self
    }

    /// Selects the flowchart layout engine (`Auto`, `Shoal`, or `Dagre`).
    pub fn layout(mut self, layout: FlowchartLayout) -> Self {
        self.layout = layout;
        self
    }

    /// Sets the flowchart edge curve interpolation style.
    pub fn curve(mut self, curve: EdgeCurve) -> Self {
        self.curve = Some(curve);
        self
    }

    /// Replaces the entire [`SvgStyleOptions`] configuration.
    pub fn svg_style(mut self, style: SvgStyleOptions) -> Self {
        self.svg_style = style;
        self
    }

    /// Chooses resolved hex or CSS variables for the SVG colors.
    pub fn color_mode(mut self, mode: SvgColorMode) -> Self {
        self.color_mode = mode;
        self
    }

    /// Enables hover tooltips on native XY charts.
    pub fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    /// Turns the native XY chart renderer on or off.
    pub fn xychart_native(mut self, native: bool) -> Self {
        self.xychart_native = native;
        self
    }

    /// Replaces the whole resource budget (see [`RenderLimits`]).
    pub fn limits(mut self, limits: RenderLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Sets the deadline for this render; `None` removes the time budget.
    pub fn timeout(mut self, timeout: Option<Duration>) -> Self {
        self.limits.timeout = timeout;
        self
    }

    /// Sets the source byte ceiling; `None` removes it.
    pub fn max_source_bytes(mut self, max: Option<usize>) -> Self {
        self.limits.max_source_bytes = max;
        self
    }

    /// Sets the SVG byte ceiling; `None` removes it.
    pub fn max_svg_bytes(mut self, max: Option<usize>) -> Self {
        self.limits.max_svg_bytes = max;
        self
    }

    /// Sets the rendered node ceiling; `None` removes it.
    pub fn max_nodes(mut self, max: Option<usize>) -> Self {
        self.limits.max_nodes = max;
        self
    }

    /// Sets the expanded flowchart edge ceiling; `None` removes it.
    pub fn max_edges(mut self, max: Option<usize>) -> Self {
        self.limits.max_edges = max;
        self
    }

    /// Sets the canvas ceiling in logical points squared; `None` removes it.
    pub fn max_canvas_pixels(mut self, max: Option<u64>) -> Self {
        self.limits.max_canvas_pixels = max;
        self
    }

    /// Replaces the budget with one of the named tiers (see [`RenderBudget`]).
    pub fn budget(mut self, budget: RenderBudget) -> Self {
        self.limits = budget.limits();
        self
    }

    /// Injects custom CSS rules into the rendered SVG `<style>` block.
    pub fn custom_css(mut self, css: impl Into<String>) -> Self {
        self.svg_style.custom_css = Some(css.into());
        self
    }

    /// Overrides stroke width (in px) for edges and shapes.
    pub fn stroke_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.svg_style.stroke_width = Some(width.max(0.0));
        }
        self
    }

    /// Overrides node rectangle corner radius (`rx`/`ry`, in px).
    pub fn border_radius(mut self, radius: f32) -> Self {
        if radius.is_finite() {
            self.svg_style.border_radius = Some(radius.max(0.0));
        }
        self
    }

    /// Overrides diagram label font size (in px).
    pub fn font_size(mut self, size: f32) -> Self {
        if size.is_finite() {
            self.svg_style.font_size = Some(size.max(1.0));
        }
        self
    }

    /// Applies individual optional color overrides (e.g. from component props) onto the active theme.
    #[allow(clippy::too_many_arguments)]
    pub fn with_color_overrides(
        mut self,
        bg: Option<String>,
        fg: Option<String>,
        line: Option<String>,
        accent: Option<String>,
        muted: Option<String>,
        surface: Option<String>,
        border: Option<String>,
    ) -> Self {
        let has_any = bg.is_some()
            || fg.is_some()
            || line.is_some()
            || accent.is_some()
            || muted.is_some()
            || surface.is_some()
            || border.is_some();

        if !has_any {
            return self;
        }

        let mut base = self
            .colors
            .take()
            .unwrap_or_else(|| DiagramColors::mono("", ""));
        if let Some(v) = bg {
            base.bg = v;
        }
        if let Some(v) = fg {
            base.fg = v;
        }
        if line.is_some() {
            base.line = line;
        }
        if accent.is_some() {
            base.accent = accent;
        }
        if muted.is_some() {
            base.muted = muted;
        }
        if surface.is_some() {
            base.surface = surface;
        }
        if border.is_some() {
            base.border = border;
        }

        self.colors = Some(base);
        self
    }

    /// Applies a structured set of optional overrides (colors, font, spacing, padding,
    /// and SVG styles) in a single call — useful for component props and JSON/CLI payloads.
    pub fn with_overrides(mut self, overrides: RenderOptionOverrides) -> Self {
        self = self.with_color_overrides(
            overrides.bg,
            overrides.fg,
            overrides.line,
            overrides.accent,
            overrides.muted,
            overrides.surface,
            overrides.border,
        );
        if let Some(font) = overrides.font {
            self = self.font(font);
        }
        if let Some(padding) = overrides.padding {
            self = self.padding(padding);
        }
        if let Some(ns) = overrides.node_spacing {
            self = self.node_spacing(ns);
        }
        if let Some(ls) = overrides.layer_spacing {
            self = self.layer_spacing(ls);
        }
        if let Some(layout) = overrides.layout {
            self = self.layout(layout);
        }
        if let Some(curve) = overrides.curve {
            self = self.curve(curve);
        }
        if let Some(css) = overrides.custom_css {
            self = self.custom_css(css);
        }
        if let Some(sw) = overrides.stroke_width {
            self = self.stroke_width(sw);
        }
        if let Some(br) = overrides.border_radius {
            self = self.border_radius(br);
        }
        if let Some(fs) = overrides.font_size {
            self = self.font_size(fs);
        }
        self
    }

    /// Resolves the merged [`DiagramColors`] if using a `beautiful-mermaid` preset or custom colors,
    /// preserving which optional enrichment slots (`line`, `accent`, `muted`, `surface`, `border`)
    /// were explicitly provided versus left to derive from `bg` + `fg`.
    pub(crate) fn resolved_colors(&self) -> Option<DiagramColors> {
        let effective_theme = self.theme.resolve(false);
        let theme_colors = effective_theme.colors();
        let Some(colors) = self.colors.as_ref() else {
            return theme_colors;
        };

        let defaults = theme_colors.unwrap_or_else(|| {
            if effective_theme.is_dark() {
                DiagramColors::mono("#18181B", "#FAFAFA")
            } else {
                DiagramColors::mono("#FFFFFF", "#27272A")
            }
        });
        let mut merged = colors.clone();
        if merged.bg.trim().is_empty() {
            merged.bg = defaults.bg;
        }
        if merged.fg.trim().is_empty() {
            merged.fg = defaults.fg;
        }
        merged.line = merged.line.or(defaults.line);
        merged.accent = merged.accent.or(defaults.accent);
        merged.muted = merged.muted.or(defaults.muted);
        merged.surface = merged.surface.or(defaults.surface);
        merged.border = merged.border.or(defaults.border);
        Some(merged)
    }

    /// Resolves the active [`ResolvedPalette`] if using a `beautiful-mermaid` preset or custom colors.
    /// Unresolved [`MermaidTheme::Auto`] defaults to `TokyoNightLight` in headless mode.
    pub fn resolved_palette(&self) -> Option<ResolvedPalette> {
        self.resolved_colors().map(|colors| colors.resolve())
    }

    /// Computes effective canvas padding in logical points.
    pub(crate) fn effective_padding(&self, has_palette: bool) -> f32 {
        match self.padding {
            Some(p) if p.is_finite() && p >= 0.0 => p,
            _ if has_palette => DEFAULT_PADDING,
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_named_tiers_escalate_instead_of_removing_ceilings() {
        let default = RenderBudget::Default.limits();
        let confirmed = RenderBudget::Confirmed.limits();
        assert_eq!(default, RenderLimits::default());
        assert_eq!(default.max_source_bytes, Some(DEFAULT_MAX_SOURCE_BYTES));
        assert_eq!(default.max_nodes, Some(DEFAULT_MAX_NODES));
        assert_eq!(default.max_edges, Some(DEFAULT_MAX_EDGES));
        assert_eq!(default.max_canvas_pixels, Some(DEFAULT_MAX_CANVAS_PIXELS));

        // Every confirmed ceiling is higher, and none of them is gone.
        assert!(confirmed.max_source_bytes > default.max_source_bytes);
        assert!(confirmed.max_svg_bytes > default.max_svg_bytes);
        assert!(confirmed.max_nodes > default.max_nodes);
        assert!(confirmed.max_edges > default.max_edges);
        assert!(confirmed.max_canvas_pixels > default.max_canvas_pixels);
        assert!(confirmed.timeout > default.timeout);
        assert!(confirmed.max_svg_bytes.is_some());
        assert!(confirmed.max_edges.is_some());
        assert!(confirmed.max_canvas_pixels.is_some());

        // Only the offline tier is without ceilings, and it stays that way.
        let offline = RenderBudget::Offline.limits();
        assert_eq!(offline, RenderLimits::offline());
        assert_eq!(offline.max_source_bytes, None);
        assert_eq!(offline.max_edges, None);
        assert_eq!(offline.timeout, None);

        // The builders touch one ceiling each: changing max_nodes must not alter max_edges.
        let options = RenderOptions::default()
            .max_nodes(Some(10))
            .max_canvas_pixels(Some(1_000));
        assert_eq!(options.limits.max_nodes, Some(10));
        assert_eq!(options.limits.max_edges, Some(DEFAULT_MAX_EDGES));
        assert_eq!(options.limits.max_canvas_pixels, Some(1_000));
        let options = options.max_edges(Some(25));
        assert_eq!(options.limits.max_nodes, Some(10));
        assert_eq!(options.limits.max_edges, Some(25));
        assert_eq!(
            RenderOptions::default()
                .budget(RenderBudget::Confirmed)
                .limits,
            RenderLimits::confirmed()
        );
    }

    #[test]
    fn color_overrides_merge_cleanly_over_active_theme() {
        let opts = RenderOptions::with_theme(MermaidTheme::TokyoNight).with_color_overrides(
            None,
            None,
            None,
            Some("#ff00ff".into()),
            None,
            None,
            None,
        );
        let p = opts.resolved_palette().expect("palette resolved");
        assert_eq!(p.bg, "#1a1b26");
        assert_eq!(p.accent, "#ff00ff");
    }

    #[test]
    fn effective_padding_clamps_invalid_values_and_honors_explicit_zero() {
        let default_beautiful = RenderOptions::with_theme(MermaidTheme::ZincLight);
        assert_eq!(default_beautiful.effective_padding(true), DEFAULT_PADDING);
        assert_eq!(default_beautiful.effective_padding(false), 0.0);

        let zero_pad = RenderOptions::with_theme(MermaidTheme::ZincLight).padding(0.0);
        assert_eq!(zero_pad.effective_padding(true), 0.0);

        let nan_pad = RenderOptions {
            padding: Some(f32::NAN),
            ..Default::default()
        };
        assert_eq!(nan_pad.effective_padding(true), DEFAULT_PADDING);
    }

    #[test]
    fn nonfinite_styles_do_not_erase_valid_settings() {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let options = RenderOptions::default()
                .stroke_width(2.)
                .stroke_width(value)
                .font_size(value)
                .border_radius(value);
            assert_eq!(options.svg_style.stroke_width, Some(2.));
            assert!(
                options.svg_style.font_size.is_none() && options.svg_style.border_radius.is_none()
            );
            assert!(
                crate::svg::SvgStyleOptions::default()
                    .stroke_width(value)
                    .font_size(value)
                    .border_radius(value)
                    .is_empty()
            );
        }
    }
}
