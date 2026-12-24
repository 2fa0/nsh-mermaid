//! SVG post-processing utilities: canvas padding, `resvg` backdrop injection,
//! custom style overrides, and Base64 encoding.

pub mod base64;
pub mod canvas;
pub mod css_vars;
pub(crate) mod polish;
pub mod recolor;
pub mod style;

pub use base64::{encode_base64, encode_svg_data_uri};
pub use canvas::{SvgViewBox, apply_svg_canvas, extract_svg_dimensions, extract_svg_viewbox};
pub use css_vars::{apply_css_vars, apply_css_vars_with_colors, apply_css_vars_with_source};
pub(crate) use polish::polish_svg;
pub(crate) use recolor::recolor_family_defaults;
pub use style::{SvgStyleOptions, apply_svg_styles};

/// Formats an f32 for SVG attributes: near-integers without decimals, others
/// trimmed to at most 2 decimal places.
pub(crate) fn format_num(v: f32) -> String {
    if v.fract().abs() < 1e-4 {
        format!("{v:.0}")
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// Locates the byte span `(start, end)` (inclusive of `>`) of the opening `<svg ...>` tag.
pub(crate) fn find_svg_open_tag(svg: &str) -> Option<(usize, usize)> {
    let start = svg.find("<svg")?;
    let end = svg[start..].find('>')? + start;
    Some((start, end))
}

/// The SVG with a self-closing root tag (`<svg …/>`) expanded to `<svg …></svg>`.
///
/// Children are inserted right after the open tag; with a self-closing root there is no
/// "inside", so whatever a canvas or style pass adds would land after the root element and the
/// document would have two.
pub(crate) fn expand_self_closing_root(svg: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;

    let Some((start, end)) = find_svg_open_tag(svg) else {
        return Cow::Borrowed(svg);
    };
    let tag = &svg[start..=end];
    let Some(stripped) = tag.strip_suffix("/>") else {
        return Cow::Borrowed(svg);
    };

    let mut out = String::with_capacity(svg.len() + 9);
    out.push_str(&svg[..start]);
    out.push_str(stripped.trim_end());
    out.push_str("></svg>");
    out.push_str(&svg[end + 1..]);
    Cow::Owned(out)
}

/// Removes chart-drawn background rectangles (`<rect class="background">`), which Mermaid
/// emits for some chart families and which would otherwise paint an opaque canvas inside a
/// transparent render.
pub(crate) fn remove_chart_background(svg: &str) -> String {
    if !svg.contains("background") {
        return svg.to_owned();
    }

    let mut out = String::with_capacity(svg.len());
    let mut cursor = 0;
    while let Some(rel) = svg[cursor..].find("<rect") {
        let start = cursor + rel;
        let Some(end_rel) = svg[start..].find('>') else {
            break;
        };
        let end = start + end_rel + 1;
        let tag = &svg[start..end];
        let is_background = extract_attr(tag, "class")
            .is_some_and(|class| class.split_whitespace().any(|token| token == "background"))
            && extract_attr(tag, "data-nsh-backdrop").is_none();
        out.push_str(&svg[cursor..start]);
        if is_background && tag.ends_with("/>") {
            // Dropped entirely: an empty rect with no fill is the same picture without the tag.
        } else if is_background {
            out.push_str(&upsert_attr(tag, "fill", "none"));
        } else {
            out.push_str(tag);
        }
        cursor = end;
    }
    out.push_str(&svg[cursor..]);
    out
}

/// Finds the value byte span `(start, end)` inside quotes for attribute `name` within a single XML tag.
/// Performs zero heap allocations while respecting attribute-name boundaries.
pub(crate) fn find_attr_value_span(tag: &str, name: &str) -> Option<(usize, usize)> {
    let bytes = tag.as_bytes();
    let name_len = name.len();
    let mut search_from = 0;

    while let Some(rel) = tag[search_from..].find(name) {
        let abs = search_from + rel;
        let preceded_ok =
            abs == 0 || bytes[abs - 1].is_ascii_whitespace() || bytes[abs - 1] == b'<';

        let after_name = abs + name_len;
        if preceded_ok && let Some(rest) = tag.get(after_name..) {
            let ws1 = rest.len() - rest.trim_start().len();
            if bytes.get(after_name + ws1) == Some(&b'=') {
                let after_eq = after_name + ws1 + 1;
                let rest2 = &tag[after_eq..];
                let ws2 = rest2.len() - rest2.trim_start().len();
                let quote_pos = after_eq + ws2;
                if let Some(&quote) = bytes.get(quote_pos)
                    && (quote == b'"' || quote == b'\'')
                {
                    let inner_start = quote_pos + 1;
                    let end_rel = tag[inner_start..].find(quote as char)?;
                    return Some((inner_start, inner_start + end_rel));
                }
            }
        }
        search_from = after_name;
    }
    None
}

/// Extracts the unquoted value slice for attribute `name` in a single XML tag.
pub(crate) fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let (val_start, val_end) = find_attr_value_span(tag, name)?;
    Some(&tag[val_start..val_end])
}

/// Updates an existing attribute value or inserts a new `name="value"` before `>` / `/>`.
pub(crate) fn upsert_attr(tag: &str, name: &str, value: &str) -> String {
    if let Some((start, end)) = find_attr_value_span(tag, name) {
        let mut out = String::with_capacity(tag.len() + value.len());
        out.push_str(&tag[..start]);
        out.push_str(value);
        out.push_str(&tag[end..]);
        return out;
    }

    let insert_at = if tag.ends_with("/>") {
        tag.len() - 2
    } else if tag.ends_with('>') {
        tag.len() - 1
    } else {
        return tag.to_owned();
    };

    let mut out = String::with_capacity(tag.len() + name.len() + value.len() + 4);
    out.push_str(&tag[..insert_at]);
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
    out.push_str(value);
    out.push('"');
    out.push_str(&tag[insert_at..]);
    out
}
