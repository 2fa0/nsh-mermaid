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

/// Default wall-clock budget for one render, from parse to finished SVG (2 seconds).
///
/// Enforced by Merman at its own checkpoints; see [`RenderLimits`].
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(2);

/// Resource budget for a single render.
///
/// Every field is an optional ceiling; `None` turns that ceiling off. A render that trips one
/// of them fails fast instead of finishing:
///
/// * `max_source_bytes` — measured on the trimmed source, checked before any parsing and
///   before the cache is consulted, and reported as
///   [`RenderError::TooLarge`](crate::RenderError::TooLarge).
/// * `max_svg_bytes` — measured on the generated SVG before the base64 URI is encoded, also
///   reported as [`RenderError::TooLarge`](crate::RenderError::TooLarge). A cache hit is
///   subject to the same ceiling as a fresh render.
/// * `timeout` — a deadline on the whole Merman operation. Merman only observes it at its own
///   checkpoints (cooperative cancellation), so an operation can overrun by the work between
///   two of them. Tripping it is reported as
///   [`RenderError::Engine`](crate::RenderError::Engine) with a message starting with
///   "render cancelled".
///
/// Limits are not part of the cache key: the same source under the same style renders the
/// same bytes, whichever budget admitted it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RenderLimits {
    /// Maximum source size in bytes, after trimming.
    pub max_source_bytes: Option<usize>,
    /// Maximum generated SVG size in bytes.
    pub max_svg_bytes: Option<usize>,
    /// Deadline for the whole render operation.
    pub timeout: Option<Duration>,
}

impl RenderLimits {
    /// No ceilings at all, for offline batch jobs that control their own input.
    pub const fn unlimited() -> Self {
        Self {
            max_source_bytes: None,
            max_svg_bytes: None,
            timeout: None,
        }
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
        Self {
            max_source_bytes: Some(DEFAULT_MAX_SOURCE_BYTES),
            max_svg_bytes: Some(DEFAULT_MAX_SVG_BYTES),
            timeout: Some(DEFAULT_TIMEOUT),
        }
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

/// Options controlling Mermaid diagram rendering.
///
/// Headless rendering has no host appearance signal: if `theme` is [`MermaidTheme::Auto`],
/// it defaults to light mode (`TokyoNightLight`) unless resolved explicitly with
/// [`RenderOptions::resolve_theme`] or [`RenderOptions::resolve_theme_with`].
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
        self.padding = Some(padding.max(0.0));
        self
    }

    /// Sets horizontal spacing between sibling nodes.
    pub fn node_spacing(mut self, spacing: f32) -> Self {
        self.node_spacing = Some(spacing.max(0.0));
        self
    }

    /// Sets vertical spacing between diagram layers / ranks.
    pub fn layer_spacing(mut self, spacing: f32) -> Self {
        self.layer_spacing = Some(spacing.max(0.0));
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

    /// Injects custom CSS rules into the rendered SVG `<style>` block.
    pub fn custom_css(mut self, css: impl Into<String>) -> Self {
        self.svg_style.custom_css = Some(css.into());
        self
    }

    /// Overrides stroke width (in px) for edges and shapes.
    pub fn stroke_width(mut self, width: f32) -> Self {
        self.svg_style.stroke_width = Some(width.max(0.0));
        self
    }

    /// Overrides node rectangle corner radius (`rx`/`ry`, in px).
    pub fn border_radius(mut self, radius: f32) -> Self {
        self.svg_style.border_radius = Some(radius.max(0.0));
        self
    }

    /// Overrides diagram label font size (in px).
    pub fn font_size(mut self, size: f32) -> Self {
        self.svg_style.font_size = Some(size.max(1.0));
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
}
