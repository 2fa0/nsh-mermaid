//! SVG `viewBox` extraction, padding expansion, and `resvg`-compatible canvas backdrop injection.

use super::{expand_self_closing_root, extract_attr, find_svg_open_tag, format_num, upsert_attr};

/// Parsed SVG `viewBox` rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SvgViewBox {
    pub min_x: f32,
    pub min_y: f32,
    pub width: f32,
    pub height: f32,
}

/// Extracts `(width, height)` from the opening `<svg ...>` tag's `viewBox` or
/// explicit `width` / `height` attributes.
pub fn extract_svg_dimensions(svg: &str) -> Option<(f32, f32)> {
    extract_svg_viewbox(svg).map(|vb| (vb.width, vb.height))
}

/// Extracts the opening `<svg ...>` `viewBox` (falling back to `(0, 0, width, height)`).
pub fn extract_svg_viewbox(svg: &str) -> Option<SvgViewBox> {
    let (tag_start, tag_end) = find_svg_open_tag(svg)?;
    let tag = &svg[tag_start..=tag_end];

    if let Some(vb) = extract_attr(tag, "viewBox") {
        let mut nums = [0.0f32; 4];
        let mut count = 0usize;
        for token in vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
        {
            let Ok(v) = token.parse::<f32>() else {
                count = 0;
                break;
            };
            if count < 4 {
                nums[count] = v;
            }
            count += 1;
        }
        if count == 4 && nums.into_iter().all(f32::is_finite) && nums[2] > 0.0 && nums[3] > 0.0 {
            return Some(SvgViewBox {
                min_x: nums[0],
                min_y: nums[1],
                width: nums[2],
                height: nums[3],
            });
        }
    }

    let w = extract_attr(tag, "width").and_then(parse_svg_length);
    let h = extract_attr(tag, "height").and_then(parse_svg_length);
    match (w, h) {
        (Some(w), Some(h)) if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 => {
            Some(SvgViewBox {
                min_x: 0.0,
                min_y: 0.0,
                width: w,
                height: h,
            })
        }
        _ => None,
    }
}

/// Applies `beautiful-mermaid` canvas polish to a rendered SVG:
/// - Expands `viewBox` (and numeric `width`/`height` attributes) by `padding` on all four sides.
/// - When `bg_fill` is `Some(hex)`, injects a concrete `<rect>` backdrop right after `<svg ...>`
///   so `resvg` renders the exact theme canvas color.
///
/// Returns `(processed_svg, width, height)`.
pub fn apply_svg_canvas(svg: &str, bg_fill: Option<&str>, padding: f32) -> (String, f32, f32) {
    try_apply_svg_canvas(svg, bg_fill, padding).unwrap_or_else(|| {
        let (width, height) = extract_svg_dimensions(svg).unwrap_or((640.0, 360.0));
        (svg.to_owned(), width, height)
    })
}

pub(crate) fn try_apply_svg_canvas(
    svg: &str,
    bg_fill: Option<&str>,
    padding: f32,
) -> Option<(String, f32, f32)> {
    // A self-closing root has no "inside": expand it before adding a backdrop.
    let expanded = expand_self_closing_root(svg);
    let svg = expanded.as_ref();
    let pad = if padding.is_finite() && padding > 0.0 {
        padding
    } else {
        0.0
    };

    let Some((tag_start, tag_end)) = find_svg_open_tag(svg) else {
        return Some((svg.to_owned(), 640.0, 360.0));
    };

    let vb = extract_svg_viewbox(svg).unwrap_or(SvgViewBox {
        min_x: 0.0,
        min_y: 0.0,
        width: 640.0,
        height: 360.0,
    });

    let new_vb = SvgViewBox {
        min_x: vb.min_x - pad,
        min_y: vb.min_y - pad,
        width: vb.width + pad * 2.0,
        height: vb.height + pad * 2.0,
    };

    if ![new_vb.min_x, new_vb.min_y, new_vb.width, new_vb.height]
        .into_iter()
        .all(f32::is_finite)
    {
        return None;
    }

    if pad == 0.0 && bg_fill.is_none() {
        return Some((svg.to_owned(), vb.width, vb.height));
    }

    let mut open_tag = svg[tag_start..=tag_end].to_owned();
    if pad > 0.0 {
        let vb_val = format!(
            "{} {} {} {}",
            format_num(new_vb.min_x),
            format_num(new_vb.min_y),
            format_num(new_vb.width),
            format_num(new_vb.height),
        );
        open_tag = upsert_attr(&open_tag, "viewBox", &vb_val);
        if extract_attr(&open_tag, "width")
            .and_then(parse_svg_length)
            .is_some()
        {
            open_tag = upsert_attr(&open_tag, "width", &format_num(new_vb.width));
        }
        if extract_attr(&open_tag, "height")
            .and_then(parse_svg_length)
            .is_some()
        {
            open_tag = upsert_attr(&open_tag, "height", &format_num(new_vb.height));
        }
    }

    let backdrop = bg_fill
        .map(|hex| {
            format!(
                "<rect data-nsh-backdrop=\"true\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
                format_num(new_vb.min_x),
                format_num(new_vb.min_y),
                format_num(new_vb.width),
                format_num(new_vb.height),
                hex,
            )
        })
        .unwrap_or_default();

    let mut out = String::with_capacity(svg.len() + backdrop.len() + 64);
    out.push_str(&svg[..tag_start]);
    out.push_str(&open_tag);
    out.push_str(&backdrop);
    out.push_str(&svg[tag_end + 1..]);

    Some((out, new_vb.width, new_vb.height))
}

fn parse_svg_length(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    if trimmed.ends_with('%') {
        return None;
    }
    let numeric = trimmed.trim_end_matches("px").trim_end_matches("pt").trim();
    numeric.parse::<f32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_viewbox_dimensions() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 420.5 180"><g/></svg>"#;
        assert_eq!(extract_svg_dimensions(svg), Some((420.5, 180.0)));
    }

    #[test]
    fn falls_back_to_width_height_attributes() {
        let svg = r#"<svg width="320px" height="240px"></svg>"#;
        assert_eq!(extract_svg_dimensions(svg), Some((320.0, 240.0)));
    }

    #[test]
    fn ignores_percentage_dimensions() {
        let svg = r#"<svg width="100%" height="100%"></svg>"#;
        assert_eq!(extract_svg_dimensions(svg), None);
    }

    #[test]
    fn injects_backdrop_and_padding() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 200 100"><g/></svg>"#;
        let (out, w, h) = apply_svg_canvas(svg, Some("#1a1b26"), 16.0);
        assert_eq!(w, 232.0);
        assert_eq!(h, 132.0);
        assert!(out.contains(r#"viewBox="-16 -16 232 132""#));
        assert!(out.contains(r##"<rect data-nsh-backdrop="true" x="-16" y="-16" width="232" height="132" fill="#1a1b26"/>"##));
    }

    #[test]
    fn omits_backdrop_when_transparent() {
        let svg = r#"<svg viewBox="0 0 100 50"><g/></svg>"#;
        let (out, w, h) = apply_svg_canvas(svg, None, 10.0);
        assert_eq!(w, 120.0);
        assert_eq!(h, 70.0);
        assert!(!out.contains("<rect"));
    }

    #[test]
    fn does_not_confuse_stroke_width_with_width_attribute() {
        let svg = r#"<svg stroke-width="2" width="180" height="90"><g/></svg>"#;
        assert_eq!(extract_svg_dimensions(svg), Some((180.0, 90.0)));
    }
}
