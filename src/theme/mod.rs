//! `beautiful-mermaid`–inspired theming subsystem:
//! - [`color`]: pure-Rust sRGB hex parsing, luminance detection, and color mixing
//! - [`presets`]: 15 curated `beautiful-mermaid` themes + 5 classic Mermaid themes
//! - [`shiki`]: VS Code / Shiki theme color extraction (`from_shiki_theme`, `from_shiki_theme_json`)
//! - [`directive`]: Mermaid `%%{init: ...}%%` serialization and frontmatter-safe injection

pub mod color;
pub mod directive;
pub mod presets;
pub mod shiki;

pub use color::{
    is_dark_hex, mix_hex, normalize_hex, normalize_hex_or_strip_alpha, parse_hex_rgb,
    parse_hex_rgba,
};
pub use presets::MermaidTheme;
pub use shiki::{ShikiTheme, ShikiTokenColor, from_shiki_theme, from_shiki_theme_json};

/// sRGB mixing weights tuned for crisp visual hierarchy in both `resvg` rasterization and
/// browser CSS-variable output (derived from `beautiful-mermaid`'s `MIX` table with stronger
/// surface, border, and connector contrast).
pub mod mix {
    pub const TEXT_SEC: f32 = 0.65;
    pub const TEXT_MUTED: f32 = 0.45;
    pub const TEXT_FAINT: f32 = 0.28;
    pub const LINE: f32 = 0.58;
    pub const ARROW: f32 = 0.85;
    pub const NODE_FILL: f32 = 0.04;
    pub const NODE_STROKE: f32 = 0.30;
    pub const GROUP_HEADER: f32 = 0.07;
    pub const INNER_STROKE: f32 = 0.18;
    pub const KEY_BADGE: f32 = 0.12;
}

/// Two-color foundation plus optional enrichment overrides, modeled after `beautiful-mermaid`'s
/// `DiagramColors` interface.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DiagramColors {
    /// Canvas background color (hex, e.g. `"#1a1b26"`).
    pub bg: String,
    /// Primary foreground / text color (hex, e.g. `"#a9b1d6"`).
    pub fg: String,
    /// Optional connector / edge line color (derived at 50% fg into bg when omitted).
    pub line: Option<String>,
    /// Optional arrowhead / highlight color (derived at 85% fg into bg when omitted).
    pub accent: Option<String>,
    /// Optional secondary text / edge label color (derived at 60% / 40% fg into bg when omitted).
    pub muted: Option<String>,
    /// Optional node fill surface color (derived at 3% fg into bg when omitted).
    pub surface: Option<String>,
    /// Optional node border stroke color (derived at 20% fg into bg when omitted).
    pub border: Option<String>,
}

impl DiagramColors {
    /// Creates a Mono Mode color scheme from just background and foreground hex colors.
    pub fn mono(bg: impl Into<String>, fg: impl Into<String>) -> Self {
        Self {
            bg: bg.into(),
            fg: fg.into(),
            line: None,
            accent: None,
            muted: None,
            surface: None,
            border: None,
        }
    }

    /// Sets the connector / edge line override.
    pub fn with_line(mut self, line: impl Into<String>) -> Self {
        self.line = Some(line.into());
        self
    }

    /// Sets the accent / arrowhead override.
    pub fn with_accent(mut self, accent: impl Into<String>) -> Self {
        self.accent = Some(accent.into());
        self
    }

    /// Sets the muted / secondary text override.
    pub fn with_muted(mut self, muted: impl Into<String>) -> Self {
        self.muted = Some(muted.into());
        self
    }

    /// Sets the node surface fill override.
    pub fn with_surface(mut self, surface: impl Into<String>) -> Self {
        self.surface = Some(surface.into());
        self
    }

    /// Sets the node border stroke override.
    pub fn with_border(mut self, border: impl Into<String>) -> Self {
        self.border = Some(border.into());
        self
    }

    /// Resolves all derived colors using pure-Rust sRGB mixing (matching `beautiful-mermaid`'s
    /// `color-mix(in srgb, ...)` derivation table so `resvg` renders identically without CSS vars).
    pub fn resolve(&self) -> ResolvedPalette {
        let bg = normalize_hex_or_strip_alpha(&self.bg, "#ffffff")
            .unwrap_or_else(|| "#ffffff".to_string());
        let fg =
            normalize_hex_or_strip_alpha(&self.fg, &bg).unwrap_or_else(|| "#27272a".to_string());

        // Optional slots accept the 8-digit hex a VS Code theme ships for its selection color;
        // the alpha is composited over the canvas so `resvg` still gets a solid color.
        let alpha_aware =
            |raw: Option<&str>| raw.and_then(|value| normalize_hex_or_strip_alpha(value, &bg));

        let text_sec =
            alpha_aware(self.muted.as_deref()).unwrap_or_else(|| mix_hex(&fg, &bg, mix::TEXT_SEC));
        let text_muted = alpha_aware(self.muted.as_deref())
            .unwrap_or_else(|| mix_hex(&fg, &bg, mix::TEXT_MUTED));
        let text_faint = mix_hex(&fg, &bg, mix::TEXT_FAINT);

        let line =
            alpha_aware(self.line.as_deref()).unwrap_or_else(|| mix_hex(&fg, &bg, mix::LINE));
        let accent =
            alpha_aware(self.accent.as_deref()).unwrap_or_else(|| mix_hex(&fg, &bg, mix::ARROW));
        let surface = alpha_aware(self.surface.as_deref())
            .unwrap_or_else(|| mix_hex(&fg, &bg, mix::NODE_FILL));
        let group_header = mix_hex(&fg, &bg, mix::GROUP_HEADER);
        let inner_stroke = mix_hex(&fg, &bg, mix::INNER_STROKE);
        let border = alpha_aware(self.border.as_deref())
            .unwrap_or_else(|| mix_hex(&fg, &bg, mix::NODE_STROKE));
        let key_badge = mix_hex(&fg, &bg, mix::KEY_BADGE);

        let dark_mode = is_dark_hex(&bg);
        ResolvedPalette {
            bg,
            fg,
            text_sec,
            text_muted,
            text_faint,
            line,
            accent,
            surface,
            group_header,
            inner_stroke,
            border,
            key_badge,
            dark_mode,
        }
    }
}

/// Fully resolved concrete hex palette ready for Mermaid `themeVariables` and `resvg`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResolvedPalette {
    pub bg: String,
    pub fg: String,
    pub text_sec: String,
    pub text_muted: String,
    pub text_faint: String,
    pub line: String,
    pub accent: String,
    pub surface: String,
    pub group_header: String,
    pub inner_stroke: String,
    pub border: String,
    pub key_badge: String,
    pub dark_mode: bool,
}

impl ResolvedPalette {
    /// Convenience wrapper around [`directive::palette_to_init_directive`].
    pub fn to_mermaid_init_directive(&self, font: Option<&str>) -> String {
        directive::palette_to_init_directive(self, font, None, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_gracefully_on_invalid_hex_and_preserves_overrides() {
        let p = DiagramColors::mono("invalid", "also-bad")
            .with_border("#123456")
            .resolve();
        assert_eq!(p.bg, "#ffffff");
        assert_eq!(p.fg, "#27272a");
        assert_eq!(p.border, "#123456");
        assert!(!p.dark_mode);
    }
}
