//! Terminal ANSI (16 / 256 / 24-bit truecolor) and HTML `<span>` colorizer for ASCII diagrams,
//! ported from `beautiful-mermaid/src/ascii/ansi.ts`.

use std::fmt::Write as _;
use std::io::IsTerminal;

use crate::theme::color::{mix_hex, normalize_hex, parse_hex_rgb};
use crate::theme::{DiagramColors, mix};

const ESC: &str = "\x1b[";
const RESET: &str = "\x1b[0m";

/// Semantic role of a single character cell on the ASCII canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CharRole {
    Text,
    Border,
    Line,
    Arrow,
    Corner,
    Junction,
}

/// Color output mode for ASCII / Unicode diagrams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ColorMode {
    /// Plain text without escape sequences.
    #[default]
    None,
    /// Pick a mode from the environment: [`ColorMode::None`] when stdout is not a terminal or
    /// `NO_COLOR` is set, otherwise the deepest mode `COLORTERM` / `TERM` advertises.
    Auto,
    /// Standard 16-color ANSI escape codes.
    Ansi16,
    /// 256-color xterm palette escape codes.
    Ansi256,
    /// 24-bit RGB truecolor escape codes.
    TrueColor,
    /// HTML `<span style="color:#rrggbb">` tags for rich web / preview surfaces.
    Html,
}

/// Detects the terminal's color depth from the environment.
///
/// `NO_COLOR` wins over everything, a redirected/piped stdout disables color, and then
/// `COLORTERM` and `TERM` decide the depth. `ColorMode::Auto` resolves through this; callers
/// that know their output surface (an HTML preview, say) pick a mode directly instead.
pub fn detect_color_mode() -> ColorMode {
    let no_color = std::env::var("NO_COLOR").ok();
    let color_term = std::env::var("COLORTERM").ok();
    let term = std::env::var("TERM").ok();
    detect_color_mode_with(
        std::io::stdout().is_terminal(),
        no_color.as_deref(),
        color_term.as_deref(),
        term.as_deref(),
    )
}

/// [`detect_color_mode`] with the environment passed in, so the rules can be tested.
pub fn detect_color_mode_with(
    is_tty: bool,
    no_color: Option<&str>,
    colorterm: Option<&str>,
    term: Option<&str>,
) -> ColorMode {
    if no_color.is_some_and(|value| !value.trim().is_empty()) {
        return ColorMode::None;
    }
    if !is_tty {
        return ColorMode::None;
    }
    let colorterm = colorterm.unwrap_or_default().trim().to_ascii_lowercase();
    let term = term.unwrap_or_default().trim().to_ascii_lowercase();

    if colorterm == "truecolor" || colorterm == "24bit" {
        return ColorMode::TrueColor;
    }
    if term.contains("256color") || term.contains("256") {
        return ColorMode::Ansi256;
    }
    if !term.is_empty() && term != "dumb" {
        return ColorMode::Ansi16;
    }
    ColorMode::None
}

/// Role-based color palette for ASCII/Unicode terminal diagrams.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AsciiTheme {
    pub fg: String,
    pub border: String,
    pub line: String,
    pub arrow: String,
    pub corner: String,
    pub junction: String,
    pub bg: Option<String>,
    /// Theme accent, kept so multi-series terminal charts can derive their own shade scale.
    pub accent: Option<String>,
}

impl Default for AsciiTheme {
    fn default() -> Self {
        Self {
            fg: "#27272a".to_string(),
            border: "#a1a1aa".to_string(),
            line: "#71717a".to_string(),
            arrow: "#52525b".to_string(),
            corner: "#71717a".to_string(),
            junction: "#a1a1aa".to_string(),
            bg: None,
            accent: None,
        }
    }
}

/// Bridges an SVG [`DiagramColors`] palette into a matching [`AsciiTheme`] using the exact
/// `beautiful-mermaid` sRGB mixing ratios.
pub fn diagram_colors_to_ascii_theme(colors: &DiagramColors) -> AsciiTheme {
    let line = colors
        .line
        .clone()
        .unwrap_or_else(|| mix_hex(&colors.fg, &colors.bg, mix::LINE));
    let border = colors
        .border
        .clone()
        .unwrap_or_else(|| mix_hex(&colors.fg, &colors.bg, mix::NODE_STROKE));
    let arrow = colors
        .accent
        .clone()
        .unwrap_or_else(|| mix_hex(&colors.fg, &colors.bg, mix::ARROW));

    AsciiTheme {
        fg: colors.fg.clone(),
        border: border.clone(),
        line: line.clone(),
        arrow,
        corner: line,
        junction: border,
        bg: Some(colors.bg.clone()),
        accent: colors.accent.clone(),
    }
}

fn role_color(role: CharRole, theme: &AsciiTheme) -> &str {
    match role {
        CharRole::Text => &theme.fg,
        CharRole::Border => &theme.border,
        CharRole::Line => &theme.line,
        CharRole::Arrow => &theme.arrow,
        CharRole::Corner => &theme.corner,
        CharRole::Junction => &theme.junction,
    }
}

fn rgb_to_256(r: u8, g: u8, b: u8) -> u8 {
    let avg = (r as f32 + g as f32 + b as f32) / 3.0;
    let max_diff = (r as f32 - avg)
        .abs()
        .max((g as f32 - avg).abs())
        .max((b as f32 - avg).abs());

    if max_diff < 10.0 {
        let gray = ((avg / 255.0) * 23.0).round().clamp(0.0, 23.0) as u8;
        return 232 + gray;
    }

    let to_idx = |v: u8| -> u8 {
        if v < 48 {
            0
        } else if v < 115 {
            1
        } else {
            (((v as u16).saturating_sub(35)) / 40).min(5) as u8
        }
    };

    16 + 36 * to_idx(r) + 6 * to_idx(g) + to_idx(b)
}

fn write_ansi_prefix(out: &mut String, hex: &str, mode: ColorMode) {
    let (r, g, b) = parse_hex_rgb(hex).unwrap_or((255, 255, 255));
    match mode {
        ColorMode::TrueColor => {
            let _ = write!(out, "{ESC}38;2;{r};{g};{b}m");
        }
        ColorMode::Ansi256 => {
            let _ = write!(out, "{ESC}38;5;{}m", rgb_to_256(r, g, b));
        }
        ColorMode::Ansi16 => {
            let luma = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
            let bright = if luma > 100.0 { 0 } else { 60 };
            let code = if r > 180 && g < 100 && b < 100 {
                31
            } else if g > 180 && r < 100 && b < 100 {
                32
            } else if r > 150 && g > 150 && b < 100 {
                33
            } else if b > 180 && r < 100 && g < 100 {
                34
            } else if r > 150 && b > 150 && g < 100 {
                35
            } else if g > 150 && b > 150 && r < 100 {
                36
            } else if luma < 50.0 {
                30
            } else {
                37
            };
            let _ = write!(out, "{ESC}{}m", code + bright);
        }
        ColorMode::None | ColorMode::Auto | ColorMode::Html => {}
    }
}

fn push_escaped_html(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

/// Colorizes a single canvas row by grouping consecutive same-role characters to keep escape codes compact.
pub fn colorize_line(
    chars: &[char],
    roles: &[Option<CharRole>],
    theme: &AsciiTheme,
    mode: ColorMode,
) -> String {
    colorize_line_with_hex(chars, roles, &[], theme, mode)
}

/// [`colorize_line`] with an optional per-cell hex override.
///
/// A cell with its own color (a chart series) is grouped by that color instead of its role, so
/// multi-series output stays compact and the axis keeps the theme palette. `hexes` may be
/// shorter than `chars`; missing entries fall back to the role color.
pub fn colorize_line_with_hex(
    chars: &[char],
    roles: &[Option<CharRole>],
    hexes: &[Option<&str>],
    theme: &AsciiTheme,
    mode: ColorMode,
) -> String {
    if matches!(mode, ColorMode::None | ColorMode::Auto) {
        return chars.iter().copied().filter(|&c| c != '\0').collect();
    }

    let mut out = String::with_capacity(chars.len() * 2);
    let mut current: Option<(Option<CharRole>, Option<&str>)> = None;
    let mut buf = String::new();

    let flush =
        |out: &mut String, buf: &mut String, key: &mut Option<(Option<CharRole>, Option<&str>)>| {
            if buf.is_empty() {
                return;
            }
            let (role, hex_override) = key.unwrap_or((None, None));
            // Theme colors may come from untrusted input: only emit validated hex.
            let hex = hex_override
                .and_then(normalize_hex)
                .or_else(|| role.and_then(|role| normalize_hex(role_color(role, theme))));
            match (mode, role) {
                (ColorMode::Html, _) => match hex {
                    Some(hex) => {
                        out.push_str("<span style=\"color:");
                        out.push_str(&hex);
                        out.push_str("\">");
                        push_escaped_html(out, buf);
                        out.push_str("</span>");
                    }
                    None => push_escaped_html(out, buf),
                },
                (_, _) => match hex {
                    Some(hex) => {
                        write_ansi_prefix(out, &hex, mode);
                        out.push_str(buf);
                        out.push_str(RESET);
                    }
                    None => out.push_str(buf),
                },
            }
            buf.clear();
            *key = None;
        };

    for (i, &ch) in chars.iter().enumerate() {
        if ch == '\0' {
            continue;
        }
        let role = roles.get(i).copied().flatten();
        let hex = hexes.get(i).copied().flatten();
        if ch == ' ' {
            flush(&mut out, &mut buf, &mut current);
            out.push(' ');
            continue;
        }
        let key = (role, hex);
        if current == Some(key) {
            buf.push(ch);
        } else {
            flush(&mut out, &mut buf, &mut current);
            buf.push(ch);
            current = Some(key);
        }
    }
    flush(&mut out, &mut buf, &mut current);

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_color_depth_from_the_environment() {
        assert_eq!(
            detect_color_mode_with(true, None, Some("truecolor"), Some("xterm-256color")),
            ColorMode::TrueColor
        );
        assert_eq!(
            detect_color_mode_with(true, None, Some("24BIT"), Some("xterm")),
            ColorMode::TrueColor
        );
        assert_eq!(
            detect_color_mode_with(true, None, None, Some("screen-256color")),
            ColorMode::Ansi256
        );
        assert_eq!(
            detect_color_mode_with(true, None, None, Some("xterm")),
            ColorMode::Ansi16
        );
        assert_eq!(
            detect_color_mode_with(true, None, None, Some("dumb")),
            ColorMode::None
        );
        // Piped stdout, or an explicit opt-out, is always plain.
        assert_eq!(
            detect_color_mode_with(false, None, Some("truecolor"), Some("xterm")),
            ColorMode::None
        );
        assert_eq!(
            detect_color_mode_with(true, Some("1"), Some("truecolor"), Some("xterm")),
            ColorMode::None
        );
    }

    #[test]
    fn maps_rgb_to_ansi256_cube_and_grayscale_ramp() {
        assert!((232..=255).contains(&rgb_to_256(128, 128, 128)));
        assert_eq!(rgb_to_256(0, 0, 0), 232);
        assert_eq!(rgb_to_256(255, 255, 255), 255);
        assert_eq!(rgb_to_256(255, 0, 0), 196);
    }

    #[test]
    fn groups_consecutive_same_role_chars_and_escapes_html() {
        let theme = AsciiTheme::default();
        let chars: Vec<char> = "A<B> C".chars().collect();
        let roles = vec![
            Some(CharRole::Text),
            Some(CharRole::Text),
            Some(CharRole::Text),
            Some(CharRole::Text),
            None,
            Some(CharRole::Arrow),
        ];

        let html = colorize_line(&chars, &roles, &theme, ColorMode::Html);
        assert_eq!(
            html,
            format!(
                "<span style=\"color:{}\">A&lt;B&gt;</span> <span style=\"color:{}\">C</span>",
                theme.fg, theme.arrow
            )
        );

        let tc = colorize_line(&chars, &roles, &theme, ColorMode::TrueColor);
        assert_eq!(tc.matches("\x1b[38;2;").count(), 2);
        assert_eq!(tc.matches("\x1b[0m").count(), 2);
    }

    #[test]
    fn derives_ascii_theme_from_mono_and_enriched_diagram_colors() {
        let mono = DiagramColors::mono("#FFFFFF", "#27272A");
        let ascii = diagram_colors_to_ascii_theme(&mono);
        assert_eq!(ascii.fg, "#27272A");
        assert_eq!(ascii.bg.as_deref(), Some("#FFFFFF"));
        assert!(ascii.border.starts_with('#'));
        assert!(ascii.line.starts_with('#'));
        assert!(ascii.arrow.starts_with('#'));
    }
}
