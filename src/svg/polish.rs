//! Visual polish post-processing for Merman SVG output:
//! - Expands edge label background pills with opaque fill so lines never bleed through text
//! - Left-aligns `classDiagram` member and method labels (`text-anchor="start"`) with `overflow:visible`
//! - Fixes Gantt chart `stroke="currentColor"` / `fill="#000"` gridlines and tick labels
//! - Recenters `pie` chart titles over the full diagram (pie + legend) `viewBox`
//! - Applies subtle default corner rounding and crisp stroke weights on palette-backed renders

use std::fmt::Write as _;

use crate::preprocess::DiagramType;
use crate::svg::canvas::extract_svg_viewbox;
use crate::svg::style::SvgStyleOptions;
use crate::theme::ResolvedPalette;

use super::{expand_self_closing_root, extract_attr, find_svg_open_tag, format_num, upsert_attr};

const EDGE_LABEL_PAD_X: f32 = 8.0;
const EDGE_LABEL_PAD_Y: f32 = 2.0;
const DEFAULT_NODE_RADIUS: &str = "6";

/// Applies visual polish refinements to a Merman-rendered SVG before CSS-variable conversion
/// and user style overrides.
pub(crate) fn polish_svg(
    svg: &str,
    family: DiagramType,
    palette: Option<&ResolvedPalette>,
    transparent: bool,
    user_style: &SvgStyleOptions,
) -> String {
    let expanded = expand_self_closing_root(svg);
    let mut out = expanded.into_owned();

    // 1. Expand edge label background rects into rounded opaque pills so edge lines never bleed
    //    through text.
    if out.contains("merman-foreignobject-label-") {
        out = polish_foreignobject_labels(&out, family, palette, transparent);
    }

    // 2. Replace Gantt `stroke="currentColor"` / `fill="#000"` ticks that rasterize as stark
    //    black lines in `resvg`.
    if family == DiagramType::Gantt
        && let Some(palette) = palette
    {
        out = polish_gantt_grid(&out, palette);
    }

    // 3. Center pie chart title across the full `viewBox` (pie + legend), not just the circle.
    if family == DiagramType::Pie && out.contains("pieTitleText") {
        out = center_pie_title(&out);
    }

    // 4. Soft default node rounding on palette-backed flowcharts/state diagrams when the caller
    //    did not explicitly specify `border_radius`.
    if palette.is_some()
        && user_style.border_radius.is_none()
        && matches!(family, DiagramType::Flowchart | DiagramType::State)
    {
        out = apply_default_node_rounding(&out);
    }

    // 5. Inject polish CSS rules (scoped to elements actually present in this diagram).
    let css = build_polish_css(&out, family, palette, user_style);
    if !css.is_empty()
        && let Some((_, open_end)) = find_svg_open_tag(&out)
    {
        let mut with_css = String::with_capacity(out.len() + css.len() + 32);
        with_css.push_str(&out[..=open_end]);
        with_css.push_str("<style type=\"text/css\">");
        with_css.push_str(&css);
        with_css.push_str("</style>");
        with_css.push_str(&out[open_end + 1..]);
        out = with_css;
    }

    out
}

fn build_polish_css(
    svg: &str,
    family: DiagramType,
    palette: Option<&ResolvedPalette>,
    user_style: &SvgStyleOptions,
) -> String {
    let mut css = String::new();

    // Override Merman's `opacity: 0.5` on edge label backdrops so lines never show through text.
    if svg.contains("edgeLabel") || svg.contains("relationshipLabelBox") {
        css.push_str(
            ".edgeLabel rect, .edgeLabel .labelBkg, .relationshipLabelBox, .relationshipLabelBox rect { opacity: 1 !important; }",
        );
    }

    if let Some(palette) = palette {
        if family == DiagramType::Gantt {
            if !css.is_empty() {
                css.push(' ');
            }
            let _ = write!(
                css,
                ".grid .tick line {{ stroke: {}; stroke-dasharray: 2 3; }} .grid path {{ stroke: {}; }} .grid .tick text {{ fill: {}; }}",
                palette.inner_stroke, palette.inner_stroke, palette.text_muted
            );
        }

        if user_style.stroke_width.is_none()
            && matches!(
                family,
                DiagramType::Flowchart | DiagramType::State | DiagramType::Class | DiagramType::Er
            )
        {
            if !css.is_empty() {
                css.push(' ');
            }
            css.push_str(
                "#merman .flowchart-link, #merman .edge-pattern-solid, #merman .edge-pattern-dotted, #merman .edge-pattern-dashed, #merman .transition { stroke-width: 1.5px; } #merman .node rect, #merman .node polygon, #merman .node circle, #merman .node ellipse { stroke-width: 1.25px; }",
            );
        }
    }

    css
}

/// Inspects `<g id="merman-foreignobject-label-...">...</g>` blocks produced by Merman's
/// `SvgPipeline::resvg_safe()`:
/// - Expands the visible backdrop `<rect>` of edge labels into a rounded opaque pill
/// - Restores `text-anchor="start"` / `x="0"` on `classDiagram` member & method rows (which
///   Merman's foreignObject fallback defaults to `text-anchor="middle"`, causing wider system
///   fonts to spill across the left border)
///
/// Every other label block is copied through unchanged.
fn polish_foreignobject_labels(
    svg: &str,
    family: DiagramType,
    palette: Option<&ResolvedPalette>,
    transparent: bool,
) -> String {
    const MARKER: &str = r#"<g id="merman-foreignobject-label-"#;
    let mut out = String::with_capacity(svg.len() + 256);
    let mut cursor = 0;

    while let Some(rel) = svg[cursor..].find(MARKER) {
        let start = cursor + rel;
        let Some(end) = find_matching_g_close(svg, start) else {
            break;
        };
        let block = &svg[start..end];

        out.push_str(&svg[cursor..start]);

        if is_edge_label_block(block) {
            out.push_str(&polish_edge_label_block(block, palette, transparent));
        } else if family == DiagramType::Class && is_class_member_label_block(block) {
            out.push_str(&left_align_class_member_block(block));
        } else {
            out.push_str(block);
        }

        cursor = end;
    }

    out.push_str(&svg[cursor..]);
    out
}

/// Finds the byte offset right after the matching `</g>` for a `<g ...>` opening at `start`,
/// tracking nested `<g>` elements so inner groups cannot truncate the block early.
fn find_matching_g_close(svg: &str, start: usize) -> Option<usize> {
    let open_end = svg[start..].find('>')? + start + 1;
    if svg[start..open_end].trim_end().ends_with("/>") {
        return Some(open_end);
    }

    let mut depth = 1usize;
    let mut pos = open_end;
    while pos < svg.len() {
        let next_open = svg[pos..].find("<g");
        let next_close = svg[pos..].find("</g>");
        match (next_open, next_close) {
            (_, None) => return None,
            (Some(o), Some(c)) if o < c => {
                let tag_start = pos + o;
                let after = svg.as_bytes().get(tag_start + 2).copied();
                if matches!(after, Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')) {
                    let tag_end = svg[tag_start..].find('>')? + tag_start + 1;
                    if !svg[tag_start..tag_end].trim_end().ends_with("/>") {
                        depth += 1;
                    }
                    pos = tag_end;
                } else {
                    pos = tag_start + 2;
                }
            }
            (_, Some(c)) => {
                depth -= 1;
                pos = pos + c + 4;
                if depth == 0 {
                    return Some(pos);
                }
            }
        }
    }
    None
}

fn is_edge_label_block(block: &str) -> bool {
    let Some(classes) = extract_source_classes(block) else {
        return false;
    };
    classes.split_whitespace().any(|token| {
        matches!(
            token,
            "edgeLabel"
                | "edgeLabels"
                | "labelBkg"
                | "relationshipLabel"
                | "relationshipLabelBox"
                | "transitionLabel"
        )
    })
}

fn is_class_member_label_block(block: &str) -> bool {
    let Some(classes) = extract_source_classes(block) else {
        return false;
    };
    classes
        .split_whitespace()
        .any(|token| matches!(token, "members-group" | "methods-group"))
}

fn is_rtl_text_tag(tag: &str) -> bool {
    if extract_attr(tag, "direction").is_some_and(|dir| dir.trim().eq_ignore_ascii_case("rtl")) {
        return true;
    }
    extract_attr(tag, "style").is_some_and(|style| {
        style.split(';').any(|decl| {
            decl.split_once(':').is_some_and(|(k, v)| {
                k.trim().eq_ignore_ascii_case("direction") && v.trim().eq_ignore_ascii_case("rtl")
            })
        })
    })
}

/// Rewrites `<text>` (and any positioned `<tspan x="...">`) inside a `classDiagram`
/// `members-group` / `methods-group` foreignObject fallback block from Merman's default
/// `text-anchor="middle"` back to `text-anchor="start"` aligned to the group origin (`0` for
/// LTR, nested `<svg>` width for RTL), ensuring `overflow:visible` so wider system fonts never clip.
fn left_align_class_member_block(block: &str) -> String {
    let mut svg_width: Option<String> = None;
    let mut out = String::with_capacity(block.len() + 32);
    let mut cursor = 0;

    let mut work_block = std::borrow::Cow::Borrowed(block);
    if let Some((open_start, open_end)) = find_svg_open_tag(block) {
        let svg_tag = &block[open_start..=open_end];
        if let Some(w) = extract_attr(svg_tag, "width") {
            let trimmed = w.trim();
            let numeric = trimmed.strip_suffix("px").unwrap_or(trimmed).trim();
            if let Ok(v) = numeric.parse::<f32>()
                && v.is_finite()
                && v >= 0.0
            {
                svg_width = Some(format_num(v));
            }
        }
        // Nested `<svg>` defaults to `overflow:hidden` per SVG spec, so enforce `overflow:visible`
        // whether `overflow` was omitted, set via presentation attribute, or set in inline `style`.
        let overflow_attr = extract_attr(svg_tag, "overflow");
        let has_visible_attr =
            overflow_attr.is_some_and(|v| v.trim().eq_ignore_ascii_case("visible"));
        let style_attr = extract_attr(svg_tag, "style");
        let style_overflow = style_attr.and_then(|style| {
            style.split(';').rev().find_map(|decl| {
                let (k, v) = decl.split_once(':')?;
                k.trim().eq_ignore_ascii_case("overflow").then(|| v.trim())
            })
        });
        let has_visible_style = style_overflow.is_some_and(|v| v.eq_ignore_ascii_case("visible"));
        let needs_attr_fix = overflow_attr.is_some() && !has_visible_attr;
        let needs_style_fix = match style_overflow {
            Some(_) => !has_visible_style,
            None => !has_visible_attr,
        };
        if needs_attr_fix || needs_style_fix {
            let mut updated_svg = svg_tag.to_owned();
            if needs_attr_fix {
                updated_svg = upsert_attr(&updated_svg, "overflow", "visible");
            }
            if needs_style_fix {
                let new_style = match style_attr {
                    Some(style) => upsert_inline_style_prop(style, "overflow", "visible"),
                    None => "overflow:visible".to_owned(),
                };
                updated_svg = upsert_attr(&updated_svg, "style", &new_style);
            }
            let mut owned = String::with_capacity(block.len() + 32);
            owned.push_str(&block[..open_start]);
            owned.push_str(&updated_svg);
            owned.push_str(&block[open_end + 1..]);
            work_block = std::borrow::Cow::Owned(owned);
        }
    }

    let src = work_block.as_ref();
    let mut current_target_x = "0";
    while cursor < src.len() {
        let next_text = src[cursor..].find("<text");
        let next_tspan = src[cursor..].find("<tspan");
        let (rel, is_text) = match (next_text, next_tspan) {
            (Some(t), Some(s)) if t < s => (t, true),
            (Some(t), None) => (t, true),
            (_, Some(s)) => (s, false),
            (None, None) => break,
        };
        let start = cursor + rel;
        let tag_len = if is_text { 5 } else { 6 };
        let next_byte = src.as_bytes().get(start + tag_len).copied();
        if !matches!(next_byte, Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')) {
            out.push_str(&src[cursor..start + tag_len]);
            cursor = start + tag_len;
            continue;
        }
        let Some(end_rel) = src[start..].find('>') else {
            break;
        };
        let end = start + end_rel + 1;
        let tag = &src[start..end];

        out.push_str(&src[cursor..start]);
        if is_text {
            let target_x = if is_rtl_text_tag(tag) {
                svg_width.as_deref().unwrap_or("0")
            } else {
                "0"
            };
            current_target_x = target_x;
            let mut updated = upsert_attr(tag, "x", target_x);
            updated = upsert_attr(&updated, "text-anchor", "start");
            if let Some(style) = extract_attr(&updated, "style") {
                let new_style = upsert_inline_style_prop(style, "text-anchor", "start");
                updated = upsert_attr(&updated, "style", &new_style);
            }
            out.push_str(&updated);
        } else {
            let mut updated: Option<String> = None;
            if extract_attr(tag, "x").is_some() {
                updated = Some(upsert_attr(tag, "x", current_target_x));
            }
            if extract_attr(tag, "text-anchor").is_some() {
                let base = updated.as_deref().unwrap_or(tag);
                updated = Some(upsert_attr(base, "text-anchor", "start"));
            }
            if let Some(style) = extract_attr(updated.as_deref().unwrap_or(tag), "style")
                && style.split(';').any(|decl| {
                    decl.split_once(':')
                        .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case("text-anchor"))
                })
            {
                let new_style = upsert_inline_style_prop(style, "text-anchor", "start");
                let base = updated.as_deref().unwrap_or(tag);
                updated = Some(upsert_attr(base, "style", &new_style));
            }
            out.push_str(updated.as_deref().unwrap_or(tag));
        }
        cursor = end;
    }

    out.push_str(&src[cursor..]);
    out
}

fn extract_source_classes(block: &str) -> Option<&str> {
    let mut search = 0;
    while let Some(rel) = block[search..].find("<text") {
        let start = search + rel;
        let end = block[start..].find('>')? + start + 1;
        let tag = &block[start..end];
        if let Some(classes) = extract_attr(tag, "data-merman-source-classes") {
            return Some(classes);
        }
        search = end;
    }
    None
}

/// Returns `true` for Merman's invisible placeholder `<rect fill="none" style="...opacity:0...">`
/// that precedes the actual visible backdrop `<rect>` in foreignObject edge-label fallbacks.
fn is_invisible_rect(rect_tag: &str) -> bool {
    if extract_attr(rect_tag, "fill").is_some_and(|f| f.trim().eq_ignore_ascii_case("none")) {
        return true;
    }
    if let Some(style) = extract_attr(rect_tag, "style") {
        for decl in style.split(';') {
            let Some((prop, val)) = decl.split_once(':') else {
                continue;
            };
            let prop = prop.trim();
            let val = val.trim();
            if prop.eq_ignore_ascii_case("fill") && val.eq_ignore_ascii_case("none") {
                return true;
            }
            if prop.eq_ignore_ascii_case("opacity")
                && val.parse::<f32>().ok().is_some_and(|v| v <= 0.0)
            {
                return true;
            }
        }
    }
    false
}

/// Updates or appends a CSS property inside an inline `style="..."` string, preserving all other
/// declarations.
fn upsert_inline_style_prop(style: &str, prop: &str, value: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut replaced = false;

    for raw in style.split(';') {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, _)) = trimmed.split_once(':')
            && k.trim().eq_ignore_ascii_case(prop)
        {
            if !replaced {
                parts.push(format!("{prop}:{value}"));
                replaced = true;
            }
            continue;
        }
        parts.push(trimmed.to_owned());
    }

    if !replaced {
        parts.push(format!("{prop}:{value}"));
    }

    parts.join(";")
}

fn polish_edge_label_block(
    block: &str,
    palette: Option<&ResolvedPalette>,
    transparent: bool,
) -> String {
    // Merman emits an invisible `<rect fill="none" style="...opacity:0...">` before the real
    // backdrop `<rect>`. Target the visible backdrop rect (falling back to the first rect if
    // only one exists).
    let mut first_rect: Option<(usize, usize)> = None;
    let mut target_rect: Option<(usize, usize)> = None;
    let mut search = 0;

    while let Some(rel) = block[search..].find("<rect") {
        let start = search + rel;
        let next_byte = block.as_bytes().get(start + 5).copied();
        if !matches!(next_byte, Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')) {
            search = start + 5;
            continue;
        }
        let Some(end_rel) = block[start..].find('>') else {
            break;
        };
        let end = start + end_rel + 1;
        if first_rect.is_none() {
            first_rect = Some((start, end));
        }
        if !is_invisible_rect(&block[start..end]) {
            target_rect = Some((start, end));
            break;
        }
        search = end;
    }

    let Some((rect_rel, rect_end)) = target_rect.or(first_rect) else {
        return block.to_owned();
    };
    let rect_tag = &block[rect_rel..rect_end];

    let x = extract_attr(rect_tag, "x")
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0);
    let y = extract_attr(rect_tag, "y")
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0);
    let Some(width) = extract_attr(rect_tag, "width").and_then(|v| v.trim().parse::<f32>().ok())
    else {
        return block.to_owned();
    };
    let Some(height) = extract_attr(rect_tag, "height").and_then(|v| v.trim().parse::<f32>().ok())
    else {
        return block.to_owned();
    };
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return block.to_owned();
    }

    let mut updated = upsert_attr(rect_tag, "x", &format_num(x - EDGE_LABEL_PAD_X));
    updated = upsert_attr(&updated, "y", &format_num(y - EDGE_LABEL_PAD_Y));
    updated = upsert_attr(
        &updated,
        "width",
        &format_num(width + EDGE_LABEL_PAD_X * 2.0),
    );
    updated = upsert_attr(
        &updated,
        "height",
        &format_num(height + EDGE_LABEL_PAD_Y * 2.0),
    );
    updated = upsert_attr(&updated, "rx", "4");
    updated = upsert_attr(&updated, "ry", "4");
    updated = upsert_attr(&updated, "opacity", "1");

    // Keep inline `style="..."` synchronized with presentation attributes so neither browsers
    // nor `resvg` let stale inline declarations override the pill fill/stroke/opacity.
    let mut inline_style = extract_attr(&updated, "style").map(str::to_owned);
    if let Some(ref mut style) = inline_style {
        *style = upsert_inline_style_prop(style, "opacity", "1");
        *style = upsert_inline_style_prop(style, "fill-opacity", "1");
    }

    if let Some(palette) = palette {
        // Transparent hosts put the pill on `surface` with no border: two adjacent labels then
        // merge into one blob instead of stacking their borders on top of each other.
        let fill = if transparent {
            &palette.surface
        } else {
            &palette.bg
        };
        updated = upsert_attr(&updated, "fill", fill);
        updated = upsert_attr(&updated, "stroke", "none");
        if let Some(ref mut style) = inline_style {
            *style = upsert_inline_style_prop(style, "fill", fill);
            *style = upsert_inline_style_prop(style, "stroke", "none");
        }
    }

    if let Some(style) = inline_style {
        updated = upsert_attr(&updated, "style", &style);
    }

    let mut out = String::with_capacity(block.len() + 96);
    out.push_str(&block[..rect_rel]);
    out.push_str(&updated);
    out.push_str(&block[rect_end..]);

    // Expand the enclosing nested `<svg>` viewport and `viewBox` by the same padding so `resvg`
    // never clips the pill padding or rounded corners while keeping inner `<text>` coordinates
    // pixel-identical.
    expand_nested_svg_viewport(&out, EDGE_LABEL_PAD_X, EDGE_LABEL_PAD_Y)
}

fn expand_nested_svg_viewport(block: &str, pad_x: f32, pad_y: f32) -> String {
    let Some((open_start, open_end)) = find_svg_open_tag(block) else {
        return block.to_owned();
    };
    let svg_tag = &block[open_start..=open_end];

    let svg_x = extract_attr(svg_tag, "x")
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0);
    let svg_y = extract_attr(svg_tag, "y")
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0);
    let Some(svg_w) = extract_attr(svg_tag, "width").and_then(|v| v.trim().parse::<f32>().ok())
    else {
        return block.to_owned();
    };
    let Some(svg_h) = extract_attr(svg_tag, "height").and_then(|v| v.trim().parse::<f32>().ok())
    else {
        return block.to_owned();
    };
    if !svg_x.is_finite()
        || !svg_y.is_finite()
        || !svg_w.is_finite()
        || !svg_h.is_finite()
        || svg_w <= 0.0
        || svg_h <= 0.0
    {
        return block.to_owned();
    }

    let (vb_x, vb_y, vb_w, vb_h) = match extract_attr(svg_tag, "viewBox") {
        Some(raw) => match parse_viewbox_nums(raw) {
            Some(vb) => vb,
            None => return block.to_owned(),
        },
        None => (0.0, 0.0, svg_w, svg_h),
    };
    let scale_x = svg_w / vb_w;
    let scale_y = svg_h / vb_h;

    let mut updated = upsert_attr(svg_tag, "x", &format_num(svg_x - pad_x * scale_x));
    updated = upsert_attr(&updated, "y", &format_num(svg_y - pad_y * scale_y));
    updated = upsert_attr(
        &updated,
        "width",
        &format_num(svg_w + pad_x * 2.0 * scale_x),
    );
    updated = upsert_attr(
        &updated,
        "height",
        &format_num(svg_h + pad_y * 2.0 * scale_y),
    );
    let new_vb = format!(
        "{} {} {} {}",
        format_num(vb_x - pad_x),
        format_num(vb_y - pad_y),
        format_num(vb_w + pad_x * 2.0),
        format_num(vb_h + pad_y * 2.0),
    );
    updated = upsert_attr(&updated, "viewBox", &new_vb);

    let mut out = String::with_capacity(block.len() + 64);
    out.push_str(&block[..open_start]);
    out.push_str(&updated);
    out.push_str(&block[open_end + 1..]);
    out
}

fn parse_viewbox_nums(raw: &str) -> Option<(f32, f32, f32, f32)> {
    let mut nums = raw
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<f32>().ok());
    let x = nums.next()??;
    let y = nums.next()??;
    let w = nums.next()??;
    let h = nums.next()??;
    if nums.next().is_some()
        || !x.is_finite()
        || !y.is_finite()
        || !w.is_finite()
        || !h.is_finite()
        || w <= 0.0
        || h <= 0.0
    {
        return None;
    }
    Some((x, y, w, h))
}

/// Replaces `stroke="currentColor"` and `fill="#000"` inside Gantt `.tick` / `.grid` elements
/// so `resvg` paints subtle themed gridlines and legible axis labels instead of stark black.
fn polish_gantt_grid(svg: &str, palette: &ResolvedPalette) -> String {
    let mut out = String::with_capacity(svg.len() + 128);
    let mut cursor = 0;

    while let Some(rel) = svg[cursor..].find("<g ") {
        let start = cursor + rel;
        let Some(open_end_rel) = svg[start..].find('>') else {
            break;
        };
        let open_end = start + open_end_rel + 1;
        let open_tag = &svg[start..open_end];
        let is_tick = extract_attr(open_tag, "class")
            .is_some_and(|class| class.split_whitespace().any(|tok| tok == "tick"));

        if !is_tick {
            out.push_str(&svg[cursor..open_end]);
            cursor = open_end;
            continue;
        }

        let Some(close_end) = find_matching_g_close(svg, start) else {
            break;
        };
        let tick_block = &svg[start..close_end];

        out.push_str(&svg[cursor..start]);
        out.push_str(&rewrite_gantt_tick_block(tick_block, palette));
        cursor = close_end;
    }

    out.push_str(&svg[cursor..]);
    // Also soften the outer `.domain` path in `.grid` if it uses `stroke="currentColor"`.
    if out.contains(r#"class="domain""#) {
        out = rewrite_gantt_domain_path(&out, palette);
    }
    out
}

fn rewrite_gantt_tick_block(block: &str, palette: &ResolvedPalette) -> String {
    let mut out = String::with_capacity(block.len() + 48);
    let mut cursor = 0;

    while cursor < block.len() {
        let next_line = block[cursor..].find("<line");
        let next_text = block[cursor..].find("<text");
        let (rel, is_line) = match (next_line, next_text) {
            (Some(l), Some(t)) if l < t => (l, true),
            (Some(l), None) => (l, true),
            (_, Some(t)) => (t, false),
            (None, None) => break,
        };
        let start = cursor + rel;
        let Some(end_rel) = block[start..].find('>') else {
            break;
        };
        let end = start + end_rel + 1;
        let tag = &block[start..end];

        out.push_str(&block[cursor..start]);
        if is_line {
            let mut updated = if extract_attr(tag, "stroke")
                .is_some_and(|s| s.eq_ignore_ascii_case("currentcolor"))
            {
                upsert_attr(tag, "stroke", &palette.inner_stroke)
            } else {
                tag.to_owned()
            };
            if extract_attr(&updated, "stroke-dasharray").is_none() {
                updated = upsert_attr(&updated, "stroke-dasharray", "2 3");
            }
            out.push_str(&updated);
        } else {
            let is_default_black = extract_attr(tag, "fill").is_some_and(|f| {
                f.eq_ignore_ascii_case("#000")
                    || f.eq_ignore_ascii_case("#000000")
                    || f.eq_ignore_ascii_case("currentcolor")
            });
            if is_default_black {
                out.push_str(&upsert_attr(tag, "fill", &palette.text_muted));
            } else {
                out.push_str(tag);
            }
        }
        cursor = end;
    }

    out.push_str(&block[cursor..]);
    out
}

fn rewrite_gantt_domain_path(svg: &str, palette: &ResolvedPalette) -> String {
    let mut out = String::with_capacity(svg.len() + 32);
    let mut cursor = 0;

    while let Some(rel) = svg[cursor..].find("<path") {
        let start = cursor + rel;
        let Some(end_rel) = svg[start..].find('>') else {
            break;
        };
        let end = start + end_rel + 1;
        let tag = &svg[start..end];

        out.push_str(&svg[cursor..start]);
        let is_domain = extract_attr(tag, "class")
            .is_some_and(|class| class.split_whitespace().any(|tok| tok == "domain"));
        if is_domain
            && extract_attr(tag, "stroke").is_some_and(|s| s.eq_ignore_ascii_case("currentcolor"))
        {
            out.push_str(&upsert_attr(tag, "stroke", &palette.inner_stroke));
        } else {
            out.push_str(tag);
        }
        cursor = end;
    }

    out.push_str(&svg[cursor..]);
    out
}

/// Centers `.pieTitleText` horizontally across the full SVG `viewBox`, accounting for the
/// parent `<g transform="translate(tx, ty)">` offset that Merman wraps pie content in.
fn center_pie_title(svg: &str) -> String {
    let Some(vb) = extract_svg_viewbox(svg) else {
        return svg.to_owned();
    };
    // Scan `<text` tags directly so CSS rules like `.pieTitleText { ... }` inside `<style>`
    // are never mistaken for the title element.
    let Some((text_start, text_end)) = find_pie_title_text_tag(svg) else {
        return svg.to_owned();
    };
    let text_tag = &svg[text_start..text_end];

    let parent_tx = find_enclosing_translate_x(&svg[..text_start]).unwrap_or(0.0);
    let target_x = (vb.min_x + vb.width / 2.0) - parent_tx;
    if !target_x.is_finite() {
        return svg.to_owned();
    }

    let mut updated = upsert_attr(text_tag, "x", &format_num(target_x));
    if extract_attr(&updated, "text-anchor").is_none() {
        updated = upsert_attr(&updated, "text-anchor", "middle");
    }

    let mut out = String::with_capacity(svg.len() + 32);
    out.push_str(&svg[..text_start]);
    out.push_str(&updated);
    out.push_str(&svg[text_end..]);
    out
}

fn find_pie_title_text_tag(svg: &str) -> Option<(usize, usize)> {
    let mut cursor = 0;
    while let Some(rel) = svg[cursor..].find("<text") {
        let start = cursor + rel;
        let next_byte = svg.as_bytes().get(start + 5).copied();
        if !matches!(next_byte, Some(b' ' | b'\t' | b'\n' | b'\r' | b'>')) {
            cursor = start + 5;
            continue;
        }
        let end = svg[start..].find('>')? + start + 1;
        let tag = &svg[start..end];
        if extract_attr(tag, "class")
            .is_some_and(|class| class.split_whitespace().any(|tok| tok == "pieTitleText"))
        {
            return Some((start, end));
        }
        cursor = end;
    }
    None
}

/// Walks `<g>` ancestors that remain open at the end of `prefix` and sums their `translate(x, …)`
/// offsets (skipping already-closed sibling `<g>...</g>` groups).
fn find_enclosing_translate_x(prefix: &str) -> Option<f32> {
    let mut stack: Vec<f32> = Vec::new();
    let mut pos = 0;

    while pos < prefix.len() {
        let next_open = prefix[pos..].find("<g");
        let next_close = prefix[pos..].find("</g>");
        match (next_open, next_close) {
            (None, None) => break,
            (Some(o), Some(c)) if c <= o => {
                stack.pop();
                pos = pos + c + 4;
            }
            (None, Some(c)) => {
                stack.pop();
                pos = pos + c + 4;
            }
            (Some(o), _) => {
                let tag_start = pos + o;
                let after = prefix.as_bytes().get(tag_start + 2).copied();
                if matches!(after, Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')) {
                    let Some(tag_end_rel) = prefix[tag_start..].find('>') else {
                        break;
                    };
                    let tag_end = tag_start + tag_end_rel + 1;
                    let tag = &prefix[tag_start..tag_end];
                    if !tag.trim_end().ends_with("/>") {
                        let tx = extract_attr(tag, "transform")
                            .and_then(parse_translate_x)
                            .unwrap_or(0.0);
                        stack.push(tx);
                    }
                    pos = tag_end;
                } else {
                    pos = tag_start + 2;
                }
            }
        }
    }

    if stack.is_empty() {
        None
    } else {
        Some(stack.into_iter().sum())
    }
}

fn parse_translate_x(transform: &str) -> Option<f32> {
    let inner = transform
        .split("translate(")
        .nth(1)?
        .split(')')
        .next()?
        .trim();
    let x_str = inner.split([',', ' ']).next()?.trim();
    x_str.parse::<f32>().ok().filter(|v| v.is_finite())
}

/// Applies subtle default corner rounding (`rx="6" ry="6"`) to unrounded flowchart/state node
/// rectangles when the caller has not configured an explicit `border_radius`.
fn apply_default_node_rounding(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() + 128);
    let mut cursor = 0;

    while let Some(rel) = svg[cursor..].find("<rect") {
        let start = cursor + rel;
        let next_byte = svg.as_bytes().get(start + 5).copied();
        if !matches!(next_byte, Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')) {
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
        let is_label_container = extract_attr(tag, "class")
            .is_some_and(|class| class.split_whitespace().any(|tok| tok == "label-container"));
        let is_backdrop = extract_attr(tag, "data-nsh-backdrop").is_some();
        let has_nonzero_rx = extract_attr(tag, "rx")
            .and_then(|v| v.trim().parse::<f32>().ok())
            .is_some_and(|v| v > 0.0);

        if is_label_container && !is_backdrop && !has_nonzero_rx {
            let mut updated = upsert_attr(tag, "rx", DEFAULT_NODE_RADIUS);
            updated = upsert_attr(&updated, "ry", DEFAULT_NODE_RADIUS);
            out.push_str(&updated);
        } else {
            out.push_str(tag);
        }
        cursor = end;
    }

    out.push_str(&svg[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DiagramColors;

    #[test]
    fn expands_visible_edge_label_pill_and_syncs_inline_style() {
        let palette = DiagramColors::mono("#1a1b26", "#a9b1d6").resolve();
        // Mirrors real Merman output: an invisible `fill="none"` container rect precedes the
        // actual backdrop rect that carries inline `style="..."`.
        let svg = concat!(
            r##"<svg viewBox="0 0 200 100"><defs>"##,
            r##"<g id="merman-foreignobject-label-0"><svg x="0" y="0" width="58.5" height="24">"##,
            r##"<rect x="0" y="0" width="58.5" height="24" fill="none" style="fill:none;stroke:none;opacity:0;display:inline"/>"##,
            r##"<rect x="0" y="0" width="58.5" height="24" fill="#1a1b26" style="fill:#1a1b26;fill-opacity:1;stroke:none;opacity:0.5"/>"##,
            r##"<text x="29.25" y="12" data-merman-source-classes="flowchart root edgeLabels edgeLabel label labelBkg">Tool Call</text>"##,
            r##"</svg></g></defs></svg>"##,
        );

        let opaque = polish_svg(
            svg,
            DiagramType::Flowchart,
            Some(&palette),
            false,
            &SvgStyleOptions::default(),
        );
        // The first invisible rect stays untouched, while the visible backdrop rect expands.
        assert!(
            opaque.contains(r##"<rect x="0" y="0" width="58.5" height="24" fill="none""##),
            "{opaque}"
        );
        assert!(opaque.contains(r#"viewBox="-8 -2 74.5 28""#), "{opaque}");
        assert!(opaque.contains(r#"x="-8""#), "{opaque}");
        assert!(opaque.contains(r#"y="-2""#), "{opaque}");
        assert!(opaque.contains(r#"width="74.5""#), "{opaque}");
        assert!(opaque.contains(r#"height="28""#), "{opaque}");
        assert!(opaque.contains(r#"rx="4""#), "{opaque}");
        assert!(opaque.contains(r#"opacity="1""#), "{opaque}");
        assert!(opaque.contains("opacity:1"), "{opaque}");
        assert!(opaque.contains("opacity: 1 !important"), "{opaque}");

        let transparent = polish_svg(
            svg,
            DiagramType::Flowchart,
            Some(&palette),
            true,
            &SvgStyleOptions::default(),
        );
        // Same padding as the opaque pill: a borderless pill needs no extra stroke margin.
        assert!(
            transparent.contains(r#"viewBox="-8 -2 74.5 28""#),
            "{transparent}"
        );
        assert!(
            transparent.contains(&format!(r#"fill="{}""#, palette.surface)),
            "{transparent}"
        );
        assert!(
            transparent.contains(&format!("fill:{}", palette.surface)),
            "inline style fill must also update for resvg: {transparent}"
        );
        assert!(
            transparent.contains(r#"stroke="none""#) && transparent.contains("stroke:none"),
            "transparent pills stay borderless so adjacent labels do not stack borders: {transparent}"
        );
        assert!(
            !transparent.contains(r#"stroke-width="0.75""#),
            "no border means no stroke width to keep: {transparent}"
        );
    }

    #[test]
    fn softens_gantt_currentcolor_grid_and_black_tick_text() {
        let palette = DiagramColors::mono("#1a1b26", "#a9b1d6").resolve();
        let svg = concat!(
            r##"<svg viewBox="0 0 400 200"><g class="grid">"##,
            r##"<path class="domain" stroke="currentColor" d="M0,0H400"/>"##,
            r##"<g class="tick" opacity="1"><line stroke="currentColor" y2="-63"/><text fill="#000" y="3">2026-10-01</text></g>"##,
            r##"</g></svg>"##,
        );
        let out = polish_svg(
            svg,
            DiagramType::Gantt,
            Some(&palette),
            false,
            &SvgStyleOptions::default(),
        );
        assert!(!out.contains(r#"stroke="currentColor""#), "{out}");
        assert!(!out.contains(r##"fill="#000""##), "{out}");
        assert!(
            out.contains(&format!(r#"stroke="{}""#, palette.inner_stroke)),
            "{out}"
        );
        assert!(out.contains(r#"stroke-dasharray="2 3""#), "{out}");
        assert!(
            out.contains(&format!(r#"fill="{}""#, palette.text_muted)),
            "{out}"
        );
    }

    #[test]
    fn left_aligns_class_member_and_method_labels_without_touching_titles() {
        let svg = concat!(
            r#"<svg viewBox="0 0 200 100"><defs>"#,
            r#"<g id="merman-foreignobject-label-0"><svg x="0" y="0" width="90" height="24" style="overflow:visible">"#,
            r#"<text x="45" y="12" text-anchor="middle" style="text-anchor:middle;font-size:16px" data-merman-source-classes="classDiagram root nodes node default label-group text label nodeLabel">RenderOptions</text>"#,
            r#"</svg></g>"#,
            r#"<g id="merman-foreignobject-label-1"><svg x="0" y="0" width="120" height="24" style="overflow:hidden">"#,
            r#"<text x="60" y="12" text-anchor="middle" style="text-anchor:middle;font-size:16px;direction:ltr" direction="ltr" data-merman-source-classes="classDiagram root nodes node default members-group text label nodeLabel">+MermaidTheme theme</text>"#,
            r#"</svg></g>"#,
            r#"<g id="merman-foreignobject-label-2"><svg x="0" y="0" width="88" height="24" overflow="hidden">"#,
            r#"<text x="44" y="12" text-anchor="middle" style="text-anchor:middle;font-size:16px" direction="ltr" data-merman-source-classes="classDiagram root nodes node default methods-group text label nodeLabel"><tspan x="44" y="12" style="font-weight:700">+mono</tspan><tspan>(bg, fg)</tspan></text>"#,
            r#"</svg></g>"#,
            r#"<g id="merman-foreignobject-label-3"><svg x="0" y="0" width="80px" height="24">"#,
            r#"<text x="40" y="12" text-anchor="middle" style="text-anchor:middle;direction:rtl" direction="rtl" data-merman-source-classes="classGroup members-group label">אבג</text>"#,
            r#"</svg></g>"#,
            r#"</defs></svg>"#,
        );
        let out = polish_svg(
            svg,
            DiagramType::Class,
            None,
            false,
            &SvgStyleOptions::default(),
        );
        // Title stays centered.
        assert!(
            out.contains(r#"<text x="45" y="12" text-anchor="middle""#),
            "class title must stay centered: {out}"
        );
        // Member row snaps to x="0", text-anchor="start" (both attr and inline style), overflow:visible.
        assert!(
            out.contains(r#"style="overflow:visible""#)
                && !out.contains("overflow:hidden")
                && !out.contains(r#"overflow="hidden""#),
            "class member nested svg must allow overflow: {out}"
        );
        assert!(
            out.contains(r#"width="80px" height="24" style="overflow:visible""#),
            "nested svg with omitted overflow must also enforce overflow:visible: {out}"
        );
        assert!(
            out.contains(
                r#"<text x="0" y="12" text-anchor="start" style="text-anchor:start;font-size:16px;direction:ltr" direction="ltr" data-merman-source-classes="classDiagram root nodes node default members-group text label nodeLabel">+MermaidTheme theme</text>"#
            ),
            "member label must be left-aligned: {out}"
        );
        // Positioned tspan updates x to "0"; unpositioned tspan stays untouched.
        assert!(
            out.contains(r#"<tspan x="0" y="12" style="font-weight:700">+mono</tspan><tspan>(bg, fg)</tspan>"#),
            "method label positioned tspan must align to x=0: {out}"
        );
        // RTL member anchors to the right start edge (`width="80px"` -> `80`).
        assert!(
            out.contains(
                r#"<text x="80" y="12" text-anchor="start" style="text-anchor:start;direction:rtl" direction="rtl""#
            ),
            "RTL member label must anchor at nested svg width: {out}"
        );
    }

    #[test]
    fn centers_pie_title_ignoring_style_block_and_closed_siblings() {
        let svg = concat!(
            r#"<svg viewBox="-16 -16 576 482">"#,
            r#"<style>.pieTitleText { font-size: 25px; }</style>"#,
            r#"<g transform="translate(225,225)">"#,
            r#"<g class="slice" transform="translate(10,0)"><path d="M0,0"/></g>"#,
            r#"<text x="0" y="-200" class="pieTitleText">Distribution</text>"#,
            r#"</g></svg>"#,
        );
        // Full center = -16 + 576/2 = 272; open ancestor translate x = 225 (closed sibling ignored) => local x = 47.
        let out = polish_svg(
            svg,
            DiagramType::Pie,
            None,
            false,
            &SvgStyleOptions::default(),
        );
        assert!(out.contains(r#"x="47""#), "{out}");
        assert!(out.contains(r#"text-anchor="middle""#), "{out}");
        assert!(
            !out.contains(".edgeLabel"),
            "pie diagrams must not get unrelated flowchart CSS: {out}"
        );
    }

    #[test]
    fn applies_default_rounding_only_when_user_did_not_override_border_radius() {
        let palette = DiagramColors::mono("#ffffff", "#27272a").resolve();
        let svg = r#"<svg viewBox="0 0 100 50"><rect class="basic label-container" style="fill:#fafafa" x="0" y="0" width="50" height="30"/></svg>"#;

        let default_out = polish_svg(
            svg,
            DiagramType::Flowchart,
            Some(&palette),
            false,
            &SvgStyleOptions::default(),
        );
        assert!(
            default_out.contains(r#"<rect class="basic label-container" style="fill:#fafafa""#),
            "existing attribute prefix must remain intact: {default_out}"
        );
        assert!(default_out.contains(r#"rx="6" ry="6""#), "{default_out}");

        let overridden = polish_svg(
            svg,
            DiagramType::Flowchart,
            Some(&palette),
            false,
            &SvgStyleOptions::default().border_radius(0.0),
        );
        assert!(!overridden.contains(r#"rx="6""#), "{overridden}");
    }
}
