//! Custom SVG style overrides (`custom_css`, `stroke_width`, `border_radius`, `font_size`,
//! `font_weight`, `opacity`) applied cleanly after Merman SVG generation with `resvg` compatibility.

use std::borrow::Cow;
use std::fmt::Write as _;

use super::{extract_attr, find_svg_open_tag, format_num, upsert_attr};

const RECT_STROKE_ATTR: &str = "data-nsh-stroke";

/// Custom SVG styling overrides applied on top of any theme preset or custom palette.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SvgStyleOptions {
    /// Raw CSS rules injected into an embedded `<style>` block inside the SVG.
    pub custom_css: Option<String>,
    /// Override stroke width (in px) for edges and node borders.
    pub stroke_width: Option<f32>,
    /// Override corner radius (`rx`/`ry`, in px) for node `<rect>` elements (never touches canvas backdrop).
    pub border_radius: Option<f32>,
    /// Override base text font size (in px).
    pub font_size: Option<f32>,
    /// Override label font weight (e.g. `500`, `600`).
    pub font_weight: Option<u16>,
    /// Optional global SVG opacity clamped to `0.0..=1.0`.
    pub opacity: Option<f32>,
}

impl SvgStyleOptions {
    /// Returns `true` if no style overrides are configured.
    pub fn is_empty(&self) -> bool {
        self.custom_css
            .as_deref()
            .is_none_or(|css| css.trim().is_empty())
            && self.stroke_width.is_none()
            && self.border_radius.is_none()
            && self.font_size.is_none()
            && self.font_weight.is_none()
            && self.opacity.is_none()
    }

    pub fn custom_css(mut self, css: impl Into<String>) -> Self {
        self.custom_css = Some(css.into());
        self
    }

    pub fn stroke_width(mut self, width: f32) -> Self {
        self.stroke_width = Some(width.max(0.0));
        self
    }

    pub fn border_radius(mut self, radius: f32) -> Self {
        self.border_radius = Some(radius.max(0.0));
        self
    }

    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = Some(size.max(1.0));
        self
    }

    pub fn font_weight(mut self, weight: u16) -> Self {
        self.font_weight = Some(weight);
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = Some(opacity.clamp(0.0, 1.0));
        self
    }
}

/// Applies [`SvgStyleOptions`] to an SVG string:
/// - Injects a `<style type="text/css">...</style>` block with typed rules + `custom_css`
/// - Applies `rx`/`ry` directly and scopes the stroke rule to non-backdrop rectangles for `resvg` parity
pub fn apply_svg_styles(svg: &str, style: &SvgStyleOptions) -> String {
    if style.is_empty() {
        return svg.to_owned();
    }

    let radius = style.border_radius.filter(|r| r.is_finite() && *r >= 0.0);
    let stroke_width = style.stroke_width.filter(|w| w.is_finite() && *w >= 0.0);
    let working = if radius.is_some() || stroke_width.is_some() {
        Cow::Owned(apply_rect_styles(svg, radius, stroke_width.is_some()))
    } else {
        Cow::Borrowed(svg)
    };

    let css = build_override_css(style, stroke_width);
    if !css.is_empty()
        && let Some((_, tag_end)) = find_svg_open_tag(&working)
    {
        let insert_pos = tag_end + 1;
        let mut out = String::with_capacity(working.len() + css.len() + 31);
        out.push_str(&working[..insert_pos]);
        out.push_str("<style type=\"text/css\">");
        for ch in css.chars() {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                ch if ch.is_control() && !matches!(ch, '\t' | '\n' | '\r') => {}
                '\u{fffe}' | '\u{ffff}' => {}
                ch => out.push(ch),
            }
        }
        out.push_str("</style>");
        out.push_str(&working[insert_pos..]);
        return out;
    }

    working.into_owned()
}

fn build_override_css(style: &SvgStyleOptions, stroke_width: Option<f32>) -> String {
    let mut rules = String::new();

    if let Some(sw) = stroke_width {
        // usvg does not match :not(), so select only rectangles marked for the override.
        let _ = write!(
            rules,
            "path, line, polyline, polygon, rect[{RECT_STROKE_ATTR}], circle, ellipse {{ stroke-width: {sw}px !important; }} "
        );
    }

    let valid_fs = style.font_size.filter(|v| v.is_finite() && *v > 0.0);
    if valid_fs.is_some() || style.font_weight.is_some() {
        rules.push_str("text, tspan { ");
        if let Some(fs) = valid_fs {
            let _ = write!(rules, "font-size: {fs}px; ");
        }
        if let Some(fw) = style.font_weight {
            let _ = write!(rules, "font-weight: {fw}; ");
        }
        rules.push_str("} ");
    }

    if let Some(op) = style.opacity.filter(|v| v.is_finite()) {
        let clamped = op.clamp(0.0, 1.0);
        let _ = write!(rules, "svg {{ opacity: {clamped}; }} ");
    }

    if let Some(raw_css) = style.custom_css.as_deref() {
        rules.push_str(raw_css.trim());
    }

    rules.trim().to_owned()
}

fn apply_rect_styles(svg: &str, radius: Option<f32>, mark_stroke: bool) -> String {
    let radius = radius.map(format_num);
    let mut out = String::with_capacity(svg.len() + 64);
    let mut cursor = 0;

    while let Some(rel) = svg[cursor..].find("<rect") {
        let start = cursor + rel;
        let next_byte = svg.as_bytes().get(start + 5).copied();
        let is_rect_tag = matches!(next_byte, Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/'));
        if !is_rect_tag {
            out.push_str(&svg[cursor..start + 5]);
            cursor = start + 5;
            continue;
        }

        let Some(end_rel) = svg[start..].find('>') else {
            break;
        };
        let end = start + end_rel + 1;
        let tag = &svg[start..end];

        out.push_str(&svg[cursor..start]);
        let mut updated = Cow::Borrowed(tag);
        if extract_attr(tag, "data-nsh-backdrop").is_none() {
            if let Some(radius) = radius.as_deref() {
                let rounded = upsert_attr(&updated, "rx", radius);
                updated = Cow::Owned(upsert_attr(&rounded, "ry", radius));
            }
            if mark_stroke {
                updated = Cow::Owned(upsert_attr(&updated, RECT_STROKE_ATTR, "true"));
            }
        }
        out.push_str(&updated);
        cursor = end;
    }

    out.push_str(&svg[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_options_is_noop() {
        let svg = r#"<svg viewBox="0 0 10 10"><rect width="5" height="5"/></svg>"#;
        assert!(SvgStyleOptions::default().is_empty());
        assert_eq!(apply_svg_styles(svg, &SvgStyleOptions::default()), svg);
    }

    #[test]
    fn skips_non_rect_tags_and_updates_existing_rx_ry() {
        let svg = r#"<svg viewBox="0 0 20 20"><rectangle/><rect x="1" rx="2" ry="2"/><rect data-nsh-backdrop="true" x="0"/></svg>"#;
        let out = apply_svg_styles(svg, &SvgStyleOptions::default().border_radius(7.5));
        assert!(out.contains("<rectangle/>"));
        assert!(out.contains(r#"<rect x="1" rx="7.5" ry="7.5"/>"#));
        assert!(out.contains(r#"<rect data-nsh-backdrop="true" x="0"/>"#));
    }

    #[test]
    fn clamps_opacity_and_escapes_style_close_tag() {
        let opts = SvgStyleOptions::default()
            .opacity(2.5)
            .custom_css("text{}</style><evil/>");
        let css = apply_svg_styles("<svg></svg>", &opts);
        assert!(css.contains("opacity: 1;"));
        assert_eq!(css.matches("</style>").count(), 1);
        assert!(css.contains("&lt;/style&gt;"));
    }
}
