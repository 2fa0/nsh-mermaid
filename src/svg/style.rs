//! Custom SVG style overrides (`custom_css`, `stroke_width`, `border_radius`, `font_size`,
//! `font_weight`, `opacity`) applied cleanly after Merman SVG generation with `resvg` compatibility.

use std::fmt::Write as _;

use super::{
    expand_self_closing_root, extract_attr, find_attr_value_span, find_svg_open_tag, format_num,
};

const RECT_STROKE_ATTR: &str = "data-nsh-stroke";

/// Class tokens that mark a rect as a node shape rather than a data mark or a band: Mermaid
/// gives flowchart, state and ER nodes `label-container`, sequence actors `actor`, clusters
/// `cluster`, and some families `node`. Bars, legend swatches, gantt tasks, journey sections
/// and chart canvases carry other classes (or none) and keep what the renderer drew.
const NODE_CLASS_TOKENS: [&str; 4] = ["label-container", "node", "actor", "cluster"];

fn is_node_rect(tag: &str) -> bool {
    extract_attr(tag, "class").is_some_and(|class| {
        class
            .split_whitespace()
            .any(|token| NODE_CLASS_TOKENS.contains(&token))
    })
}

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
        if width.is_finite() {
            self.stroke_width = Some(width.max(0.0));
        }
        self
    }

    pub fn border_radius(mut self, radius: f32) -> Self {
        if radius.is_finite() {
            self.border_radius = Some(radius.max(0.0));
        }
        self
    }

    pub fn font_size(mut self, size: f32) -> Self {
        if size.is_finite() {
            self.font_size = Some(size.max(1.0));
        }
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

    // A self-closing root has no "inside" to insert the style block into.
    let expanded = expand_self_closing_root(svg);
    let svg = expanded.as_ref();
    let radius = style.border_radius.filter(|r| r.is_finite() && *r >= 0.0);
    let stroke_width = style.stroke_width.filter(|w| w.is_finite() && *w >= 0.0);
    let css = build_override_css(style, stroke_width);
    let insert_pos = if !css.is_empty() {
        find_svg_open_tag(svg).map(|(_, tag_end)| tag_end + 1)
    } else {
        None
    };

    let need_rect_pass = radius.is_some() || stroke_width.is_some();
    if insert_pos.is_none() && !need_rect_pass {
        return expanded.into_owned();
    }

    let radius_str = radius.map(format_num);
    let extra_capacity = if insert_pos.is_some() {
        css.len() + 31
    } else {
        0
    } + if need_rect_pass {
        (svg.len() / 32).max(64)
    } else {
        0
    };

    if !need_rect_pass {
        let insert_pos = insert_pos.unwrap();
        let mut out = String::with_capacity(svg.len() + extra_capacity);
        out.push_str(&svg[..insert_pos]);
        push_escaped_style_block(&mut out, &css);
        out.push_str(&svg[insert_pos..]);
        return out;
    }

    let mut out = String::with_capacity(svg.len() + extra_capacity);
    let scan_start = match insert_pos {
        Some(pos) => {
            out.push_str(&svg[..pos]);
            push_escaped_style_block(&mut out, &css);
            pos
        }
        None => 0,
    };

    write_rect_styles_into(
        &mut out,
        &svg[scan_start..],
        radius_str.as_deref(),
        stroke_width.is_some(),
    );
    out
}

fn push_escaped_style_block(out: &mut String, css: &str) {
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

/// Scans `svg` once for `<rect ...>` tags and writes node rectangles with updated `rx`, `ry`, and
/// `data-nsh-stroke` attributes directly into `out` without per-tag temporary allocations.
fn write_rect_styles_into(out: &mut String, svg: &str, radius: Option<&str>, mark_stroke: bool) {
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
        if is_node_rect(tag) && extract_attr(tag, "data-nsh-backdrop").is_none() {
            write_rect_with_attrs(out, tag, radius, mark_stroke);
        } else {
            out.push_str(tag);
        }
        cursor = end;
    }

    out.push_str(&svg[cursor..]);
}

/// Writes `tag` directly into `out`, replacing any existing `rx` / `ry` / `data-nsh-stroke`
/// values in place and appending missing ones once before `>` / `/>`.
fn write_rect_with_attrs<'a>(
    out: &mut String,
    tag: &str,
    radius: Option<&'a str>,
    mark_stroke: bool,
) {
    let close_pos = if tag.ends_with("/>") {
        tag.len() - 2
    } else if tag.ends_with('>') {
        tag.len() - 1
    } else {
        out.push_str(tag);
        return;
    };

    // At most 3 attributes to upsert: rx, ry, data-nsh-stroke.
    let mut replacements: [(usize, usize, &str); 3] = [(0, 0, ""); 3];
    let mut rep_len = 0usize;
    let mut missing: [(&str, &str); 3] = [("", ""); 3];
    let mut missing_len = 0usize;

    let mut queue = |name: &'static str, value: &'a str| {
        if let Some((s, e)) = find_attr_value_span(tag, name) {
            replacements[rep_len] = (s, e, value);
            rep_len += 1;
        } else {
            missing[missing_len] = (name, value);
            missing_len += 1;
        }
    };

    if let Some(r) = radius {
        queue("rx", r);
        queue("ry", r);
    }
    if mark_stroke {
        queue(RECT_STROKE_ATTR, "true");
    }

    let reps = &mut replacements[..rep_len];
    reps.sort_unstable_by_key(|&(start, _, _)| start);

    let mut pos = 0usize;
    for &(start, end, value) in reps.iter() {
        out.push_str(&tag[pos..start]);
        out.push_str(value);
        pos = end;
    }
    out.push_str(&tag[pos..close_pos]);

    for &(name, value) in &missing[..missing_len] {
        out.push(' ');
        out.push_str(name);
        out.push_str("=\"");
        out.push_str(value);
        out.push('"');
    }
    out.push_str(&tag[close_pos..]);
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
    fn skips_non_rect_tags_and_updates_node_rectangles() {
        let svg = concat!(
            r#"<svg viewBox="0 0 20 20">"#,
            r#"<rectangle/>"#,
            r#"<rect class="node" x="1" rx="2" ry="2"/>"#,
            r#"<rect class="basic label-container" x="2"/>"#,
            r#"<rect data-nsh-backdrop="true" x="0"/>"#,
            r#"<rect x="3" width="4" height="4"/>"#,
            r#"</svg>"#,
        );
        let out = apply_svg_styles(svg, &SvgStyleOptions::default().border_radius(7.5));
        assert!(out.contains("<rectangle/>"));
        assert!(out.contains(r#"<rect class="node" x="1" rx="7.5" ry="7.5"/>"#));
        assert!(out.contains(r#"<rect class="basic label-container" x="2" rx="7.5" ry="7.5"/>"#));
        assert!(out.contains(r#"<rect data-nsh-backdrop="true" x="0"/>"#));
        // A rectangle with no node class is a data mark or a canvas: left alone.
        assert!(out.contains(r#"<rect x="3" width="4" height="4"/>"#));
    }

    /// §07 of the audit: radius and the stroke markers belong to node shapes only. The other
    /// rectangles in the sample are the offenders seen in real output.
    #[test]
    fn only_node_rects_get_the_radius_and_stroke_marker() {
        let svg = concat!(
            r##"<svg viewBox="0 0 100 100">"##,
            r##"<rect data-nsh-backdrop="true" x="0" y="0" width="100" height="100" fill="#ffffff"/>"##,
            r##"<rect class="background" width="100" height="100" fill="white"/>"##,
            r##"<rect class="basic label-container" x="10" y="10" width="40" height="20"/>"##,
            r##"<rect class="task task0" rx="3" x="0" y="50" width="80" height="10"/>"##,
            r##"<rect x="60" y="10" width="8" height="8" style="fill:rgb(236, 236, 255)"/>"##,
            r##"<rect class="actor actor-top" x="20" y="70" width="30" height="15"/>"##,
            r##"</svg>"##,
        );
        let out = apply_svg_styles(
            svg,
            &SvgStyleOptions::default()
                .border_radius(8.0)
                .stroke_width(3.0),
        );

        let rect_for = |needle: &str| -> String {
            let chunk = out
                .split("<rect")
                .find(|chunk| chunk.contains(needle))
                .unwrap_or_else(|| panic!("{needle} present in {out}"));
            chunk.split('>').next().unwrap_or_default().to_string()
        };

        // Nodes: rounded and marked for the stroke rule.
        for node in ["basic label-container", "actor actor-top"] {
            let tag = rect_for(node);
            assert!(tag.contains(r#"rx="8" ry="8""#), "{node}: {tag}");
            assert!(tag.contains("data-nsh-stroke"), "{node}: {tag}");
        }

        // Data marks, bands and canvases keep the renderer's own geometry and no marker.
        for other in [
            "data-nsh-backdrop",
            "class=\"background\"",
            "class=\"task task0\"",
            "width=\"8\" height=\"8\"",
        ] {
            let tag = rect_for(other);
            assert!(!tag.contains("data-nsh-stroke"), "{other}: {tag}");
            assert!(
                !tag.contains(r#"rx="8""#),
                "{other} must not be rounded: {tag}"
            );
        }
        // The gantt task keeps the radius its renderer chose.
        assert!(rect_for("task task0").contains(r#"rx="3""#));
    }

    /// §13 of the audit: a self-closing root has no children, so the style block must still end
    /// up inside the document.
    #[test]
    fn a_style_block_lands_inside_a_self_closing_root() {
        let out = apply_svg_styles(
            r#"<svg viewBox="0 0 100 100"/>"#,
            &SvgStyleOptions::default().stroke_width(2.0),
        );
        assert!(out.starts_with("<svg viewBox=\"0 0 100 100\">"), "{out}");
        assert!(out.contains("<style"), "{out}");
        assert!(out.ends_with("</svg>"), "{out}");
        assert_eq!(out.matches("<svg").count(), 1);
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

    #[test]
    fn handles_single_quotes_entities_reordered_existing_attrs_and_malformed_rect() {
        let svg = concat!(
            r#"<svg viewBox='0 0 100 100'>"#,
            r#"<rect class='node' ry='1' data-label="A &amp; B" rx='2'></rect>"#,
            r#"<rect class="cluster" data-nsh-stroke="false" x="5"/>"#,
            r#"<rect class="node" x="unclosed"#,
        );
        let out = apply_svg_styles(
            svg,
            &SvgStyleOptions::default()
                .border_radius(6.0)
                .stroke_width(2.5),
        );
        assert!(
            out.contains(
                r#"<rect class='node' ry='6' data-label="A &amp; B" rx='6' data-nsh-stroke="true"></rect>"#
            ),
            "single quotes, entities, and reversed rx/ry order preserved: {out}"
        );
        assert!(
            out.contains(r#"<rect class="cluster" data-nsh-stroke="true" x="5" rx="6" ry="6"/>"#),
            "existing data-nsh-stroke replaced in place and missing rx/ry appended once: {out}"
        );
        assert!(
            out.ends_with(r#"<rect class="node" x="unclosed"#),
            "unclosed malformed rect is copied verbatim without panicking: {out}"
        );
    }
}
