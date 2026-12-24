//! CSS-variable output mode for Merman-rendered diagrams.
//!
//! The default renderer writes resolved hex colors, because `resvg` (used by PNG export and by
//! native desktop hosts) cannot resolve CSS variables or `color-mix()`. For a browser, this
//! pass swaps those hex values for variable references and defines the derivations in a
//! `<style>` block, so changing `--bg` / `--fg` on the root restyles the diagram without
//! re-rendering it.
//!
//! Only `<style>` blocks and paint attributes (`fill`, `stroke`, `stop-color`, `color`, `style`)
//! are rewritten, so visible label text like `#1a1b26` and 8-digit hexes like `#1a1b2680` are
//! never corrupted.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use quick_xml::events::{BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

use crate::theme::{DiagramColors, ResolvedPalette, mix, mix_hex};

use super::{expand_self_closing_root, extract_attr, find_svg_open_tag, upsert_attr};

/// Rewrites `svg` to use CSS variables, with the palette values as the defaults on the root.
pub fn apply_css_vars(svg: &str, palette: &ResolvedPalette) -> String {
    apply_css_vars_with_colors(svg, palette, None)
}

/// Rewrites `svg` to use CSS variables, emitting only the root variables that were explicitly
/// configured on `explicit` (or that differ from the Mono derivation when `explicit` is `None`).
pub fn apply_css_vars_with_colors(
    svg: &str,
    palette: &ResolvedPalette,
    explicit: Option<&DiagramColors>,
) -> String {
    apply_css_vars_with_source(svg, palette, explicit, None)
}

/// [`apply_css_vars_with_colors`] for a render whose Mermaid source is known.
///
/// Colors the source declares itself (`style`, `classDef`, `linkStyle`, init directives,
/// frontmatter) stay literal: turning `style A fill:#18181b` into `var(--bg)` made a node follow
/// the background even though the author pinned it.
pub fn apply_css_vars_with_source(
    svg: &str,
    palette: &ResolvedPalette,
    explicit: Option<&DiagramColors>,
    source: Option<&str>,
) -> String {
    let declarations = source.map(super::recolor::color_declarations);
    apply_css_vars_with_declarations(
        svg,
        palette,
        explicit,
        declarations.as_deref().unwrap_or_default(),
    )
}

pub(crate) fn apply_css_vars_with_declarations(
    svg: &str,
    palette: &ResolvedPalette,
    explicit: Option<&DiagramColors>,
    declarations: &str,
) -> String {
    let pinned = PinnedStyles::parse(declarations);
    let lookup = palette_lookup(palette);
    let expanded = expand_self_closing_root(svg);
    let replaced = replace_palette_hexes(&expanded, &lookup, &pinned);
    inject_root_variables_and_style(&replaced, palette, explicit)
}

/// The paint declarations a Mermaid source pins with `style` / `linkStyle`.
///
/// Only those declarations keep their literal color. Removing the whole color from the palette
/// (the previous approach) also froze unrelated elements that happened to share the hex, so a
/// node styling itself `#fafafa` took the default text color with it.
#[derive(Debug, Default)]
struct PinnedStyles {
    /// Node id -> the paint properties the source pins on it.
    nodes: HashMap<String, HashSet<String>>,
    /// Edge index -> the paint properties the source pins on it.
    edges: HashMap<usize, HashSet<String>>,
    default_edge: HashSet<String>,
    /// Hexes the source pins. Mermaid names an edge's custom marker `<type>__<hex>`, so a marker
    /// carrying one of these belongs to a pinned edge.
    hexes: HashSet<String>,
}

impl PinnedStyles {
    fn parse(source: &str) -> Self {
        let mut pinned = Self::default();
        for line in source.lines() {
            for statement in line.split(';') {
                let statement = statement.trim();
                let Some((keyword, rest)) = statement.split_once(char::is_whitespace) else {
                    continue;
                };
                let rest = rest.trim();
                match keyword.to_ascii_lowercase().as_str() {
                    "style" => {
                        let Some((target, pairs)) = rest.split_once(char::is_whitespace) else {
                            continue;
                        };
                        let (properties, hexes) = pinned_declarations(pairs);
                        if properties.is_empty() {
                            continue;
                        }
                        pinned.hexes.extend(hexes);
                        pinned
                            .nodes
                            .entry(target.trim_matches('"').to_ascii_lowercase())
                            .or_default()
                            .extend(properties);
                    }
                    "linkstyle" => {
                        let Some((index, pairs)) = rest.split_once(char::is_whitespace) else {
                            continue;
                        };
                        let (properties, hexes) = pinned_declarations(pairs);
                        if properties.is_empty() {
                            continue;
                        }
                        pinned.hexes.extend(hexes);
                        if index.eq_ignore_ascii_case("default") {
                            pinned.default_edge.extend(properties);
                        } else {
                            for edge in index.split(',').filter_map(|id| id.parse::<usize>().ok()) {
                                pinned
                                    .edges
                                    .entry(edge)
                                    .or_default()
                                    .extend(properties.iter().cloned());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        for properties in pinned.edges.values_mut() {
            properties.extend(pinned.default_edge.iter().cloned());
        }
        pinned
    }

    /// The pinned properties of the node this tag opens, if it is a styled node.
    fn node_properties<'a>(&'a self, tag: &BytesStart<'_>) -> Option<&'a HashSet<String>> {
        if self.nodes.is_empty() {
            return None;
        }
        let id = attribute_value(tag, "data-id")?;
        self.nodes.get(&id.to_ascii_lowercase())
    }

    /// The pinned properties of the edge this tag draws, if it is a styled edge.
    fn edge_properties<'a>(&'a self, tag: &BytesStart<'_>) -> Option<&'a HashSet<String>> {
        if self.edges.is_empty() && self.default_edge.is_empty() {
            return None;
        }
        let id = attribute_value(tag, "id")?;
        let index = id
            .rsplit_once("edge-")
            .map(|(_, rest)| rest)
            .and_then(|rest| rest.split(|ch: char| !ch.is_ascii_digit()).next())
            .and_then(|digits| digits.parse::<usize>().ok())?;
        Some(self.edges.get(&index).unwrap_or(&self.default_edge))
    }

    /// Whether this `marker` exists only to carry a color the source pinned.
    fn marker_is_pinned(&self, tag: &BytesStart<'_>) -> bool {
        if self.hexes.is_empty() {
            return false;
        }
        let Some(id) = attribute_value(tag, "id") else {
            return false;
        };
        let Some((_, suffix)) = id.rsplit_once("__") else {
            return false;
        };
        let marker_hex = format!("#{}", suffix.to_ascii_lowercase());
        self.hexes.contains(&marker_hex)
    }
}

/// `fill:#18181b,stroke:#333` -> the properties this pass rewrites and the hexes they carry.
fn pinned_declarations(pairs: &str) -> (HashSet<String>, Vec<String>) {
    let mut properties = HashSet::new();
    let mut hexes = Vec::new();
    for pair in pairs.split(',') {
        let Some((property, value)) = pair.split_once(':') else {
            continue;
        };
        let property = property.trim().to_ascii_lowercase();
        if !is_paint_property(&property) {
            continue;
        }
        let value = value
            .trim()
            .trim_end_matches("!important")
            .trim()
            .to_ascii_lowercase();
        let is_hex = value.len() == 7
            && value.starts_with('#')
            && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit());
        if is_hex {
            properties.insert(property);
            hexes.push(value);
        }
    }
    (properties, hexes)
}

/// One attribute of a tag, as text.
fn attribute_value(tag: &BytesStart<'_>, name: &str) -> Option<String> {
    tag.attributes().flatten().find_map(|attribute| {
        if attribute
            .key
            .local_name()
            .as_ref()
            .eq_ignore_ascii_case(name)
        {
            Some(attribute.value.as_ref().to_owned())
        } else {
            None
        }
    })
}

fn is_paint_property(key: &str) -> bool {
    matches!(key, "fill" | "stroke" | "stop-color" | "color")
}

/// Priority-ordered `(hex, css_var)` lookup: earlier semantic slots win when two slots resolve
/// to the same hex (for example `tokyo-night-light` shares `#34548a` between `line` and `accent`).
fn palette_lookup(palette: &ResolvedPalette) -> HashMap<String, &'static str> {
    let entries = [
        (&palette.bg, "--bg"),
        (&palette.fg, "--_text"),
        (&palette.line, "--_line"),
        (&palette.accent, "--_arrow"),
        (&palette.text_sec, "--_text-sec"),
        (&palette.text_muted, "--_text-muted"),
        (&palette.surface, "--_node-fill"),
        (&palette.border, "--_node-stroke"),
        (&palette.group_header, "--_group-hdr"),
        (&palette.inner_stroke, "--_inner-stroke"),
        (&palette.key_badge, "--_key-badge"),
        (&palette.text_faint, "--_text-faint"),
    ];
    let mut lookup = HashMap::with_capacity(entries.len());
    for (hex, variable) in entries {
        lookup.entry(hex.to_ascii_lowercase()).or_insert(variable);
    }
    lookup
}

/// Replaces complete 6-digit palette hex tokens inside a paint value.
/// Leaves 8-digit hexes (`#1a1b2680`) and longer tokens untouched.
fn replace_hex_tokens(input: &str, lookup: &HashMap<String, &'static str>) -> Option<String> {
    if input
        .trim_start()
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("url("))
    {
        return None;
    }
    let bytes = input.as_bytes();
    if !bytes.contains(&b'#') {
        return None;
    }
    let mut out: Option<String> = None;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'#'
            && let Some((variable, token_len)) = palette_token(input, index, lookup)
        {
            let buf = out.get_or_insert_with(|| {
                let mut s = String::with_capacity(input.len() + 32);
                s.push_str(&input[..index]);
                s
            });
            buf.push_str("var(");
            buf.push_str(variable);
            buf.push(')');
            index += token_len;
            continue;
        }
        // Advance by a whole character: a `#` may be followed by a multi-byte character, and
        // slicing six bytes past it would land inside that character and panic.
        let Some(ch) = input[index..].chars().next() else {
            break;
        };
        if let Some(buf) = out.as_mut() {
            buf.push(ch);
        }
        index += ch.len_utf8();
    }
    out
}

/// `#abcdef` at `start`, if it is a whole palette token: six ASCII hex digits and no seventh.
///
/// The check runs on bytes, so a `#` followed by CJK text is simply not a token instead of being
/// sliced into an invalid UTF-8 boundary.
fn palette_token(
    input: &str,
    start: usize,
    lookup: &HashMap<String, &'static str>,
) -> Option<(&'static str, usize)> {
    const TOKEN_LEN: usize = 7;
    let bytes = input.as_bytes();
    let hex = bytes.get(start + 1..start + TOKEN_LEN)?;
    if !hex.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    if bytes
        .get(start + TOKEN_LEN)
        .is_some_and(u8::is_ascii_hexdigit)
    {
        return None;
    }
    let mut candidate = [0u8; TOKEN_LEN];
    candidate[0] = b'#';
    for (dst, &src) in candidate[1..].iter_mut().zip(hex) {
        *dst = src.to_ascii_lowercase();
    }
    let candidate = std::str::from_utf8(&candidate).ok()?;
    lookup
        .get(candidate)
        .copied()
        .map(|variable| (variable, TOKEN_LEN))
}

/// Swaps palette hexes for variables inside CSS declaration values only.
///
/// Selectors, `url(#…)` paint servers and everything outside a declaration are left alone: a
/// reskin must not rewrite a user's `#aabbcc { … }` selector into an invalid `var(…)`, nor break
/// a gradient reference.
fn replace_css_colors(css: &str, lookup: &HashMap<String, &'static str>) -> Option<String> {
    replace_declaration_colors(css, lookup, 0)
}

/// A `style` attribute is a bare declaration list with no braces, so it starts one level in.
fn replace_style_attribute_colors(
    style: &str,
    lookup: &HashMap<String, &'static str>,
) -> Option<String> {
    replace_declaration_colors(style, lookup, 1)
}

fn replace_declaration_colors(
    css: &str,
    lookup: &HashMap<String, &'static str>,
    initial_depth: usize,
) -> Option<String> {
    if !css.contains('#') {
        return None;
    }
    let bytes = css.as_bytes();
    let mut out: Option<String> = None;
    let mut index = 0;
    let mut depth = initial_depth;
    // Past the `:` of the current declaration, where a color value lives.
    let mut in_value = false;
    let mut in_url = false;

    while index < bytes.len() {
        let byte = bytes[index];

        // Comments and strings are copied verbatim.
        if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
            let end = css[index + 2..]
                .find("*/")
                .map(|rel| index + 2 + rel + 2)
                .unwrap_or(bytes.len());
            if let Some(buf) = out.as_mut() {
                buf.push_str(&css[index..end]);
            }
            index = end;
            continue;
        }
        if byte == b'"' || byte == b'\'' {
            let mut end = index + 1;
            while end < bytes.len() {
                if bytes[end] == b'\\' {
                    end += 1;
                    if let Some(next) = css.get(end..).and_then(|rest| rest.chars().next()) {
                        end += next.len_utf8();
                    }
                } else if bytes[end] == byte {
                    end += 1;
                    break;
                } else {
                    end += 1;
                }
            }
            let end = end.min(bytes.len());
            if let Some(buf) = out.as_mut() {
                buf.push_str(&css[index..end]);
            }
            index = end;
            continue;
        }

        match byte {
            b'{' => {
                depth += 1;
                in_value = false;
                if let Some(buf) = out.as_mut() {
                    buf.push('{');
                }
                index += 1;
                continue;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                in_value = false;
                if let Some(buf) = out.as_mut() {
                    buf.push('}');
                }
                index += 1;
                continue;
            }
            b';' => {
                in_value = false;
                if let Some(buf) = out.as_mut() {
                    buf.push(';');
                }
                index += 1;
                continue;
            }
            b':' if depth > 0 => {
                in_value = true;
                if let Some(buf) = out.as_mut() {
                    buf.push(':');
                }
                index += 1;
                continue;
            }
            _ => {}
        }

        if depth > 0 && in_value {
            if !in_url && bytes[index..].starts_with(b"url(") {
                in_url = true;
                if let Some(buf) = out.as_mut() {
                    buf.push_str("url(");
                }
                index += 4;
                continue;
            }
            if in_url {
                if byte == b')' {
                    in_url = false;
                }
                if let Some(ch) = css[index..].chars().next() {
                    if let Some(buf) = out.as_mut() {
                        buf.push(ch);
                    }
                    index += ch.len_utf8();
                    continue;
                }
            }
            if byte == b'#'
                && let Some((variable, token_len)) = palette_token(css, index, lookup)
            {
                let buf = out.get_or_insert_with(|| {
                    let mut s = String::with_capacity(css.len() + 32);
                    s.push_str(&css[..index]);
                    s
                });
                buf.push_str("var(");
                buf.push_str(variable);
                buf.push(')');
                index += token_len;
                continue;
            }
        }

        let Some(ch) = css[index..].chars().next() else {
            break;
        };
        if let Some(buf) = out.as_mut() {
            buf.push(ch);
        }
        index += ch.len_utf8();
    }
    out
}

fn is_paint_attr(key: &str) -> bool {
    matches!(key, "fill" | "stroke" | "stop-color" | "color" | "style")
}

fn rewrite_paint_attr_value(
    key: &str,
    value: &str,
    lookup: &HashMap<String, &'static str>,
    guard: Option<Guard<'_>>,
) -> Option<String> {
    if !is_paint_attr(key) {
        return None;
    }
    if let Some(guard) = guard {
        // A `style` attribute is a declaration list; when this element pins any of its
        // properties, leave the whole list as the author wrote it.
        if key == "style" || guard.protects(key) {
            return None;
        }
    }
    // `style` holds declarations, so it gets the same treatment as a `<style>` block; a plain
    // paint attribute holds exactly one value.
    if key == "style" {
        replace_style_attribute_colors(value, lookup)
    } else {
        replace_hex_tokens(value, lookup)
    }
}

fn rewrite_attributes<'a>(
    tag: BytesStart<'a>,
    lookup: &HashMap<String, &'static str>,
    guard: Option<Guard<'_>>,
) -> BytesStart<'a> {
    // Pass 1 (zero allocations): scan for the first attribute that needs rewriting.
    let mut first_change: Option<(usize, String)> = None;
    for (idx, attr) in tag.attributes().enumerate() {
        let Ok(attr) = attr else {
            return tag;
        };
        if first_change.is_none()
            && let Some(replaced) =
                rewrite_paint_attr_value(attr.key.as_ref(), attr.value.as_ref(), lookup, guard)
        {
            first_change = Some((idx, replaced));
        }
    }
    let Some((first_idx, first_replaced)) = first_change else {
        return tag;
    };

    // Pass 2: rebuild only when at least one attribute actually changed, preserving attribute
    // order and raw entity escaping on untouched attributes.
    let mut updated = BytesStart::new(tag.name().as_ref().to_owned());
    let mut first_replaced = Some(first_replaced);
    for (idx, attr) in tag.attributes().enumerate() {
        let Ok(mut attr) = attr else {
            return tag;
        };
        if idx == first_idx {
            attr.value = Cow::Owned(first_replaced.take().unwrap());
        } else if idx > first_idx
            && let Some(replaced) =
                rewrite_paint_attr_value(attr.key.as_ref(), attr.value.as_ref(), lookup, guard)
        {
            attr.value = Cow::Owned(replaced);
        }
        updated.push_attribute(attr);
    }
    updated
}

/// Swaps palette hexes for `var(--_xxx)` inside paint attributes and `<style>` blocks only.
fn replace_palette_hexes(
    svg: &str,
    lookup: &HashMap<String, &'static str>,
    pinned: &PinnedStyles,
) -> String {
    let mut reader = Reader::from_str(svg);
    let mut writer = Writer::new(Vec::with_capacity(svg.len() + 256));
    let mut style_depth: usize = 0;
    let mut depth: usize = 0;
    // The subtree of a node the source styles, and the `marker` Mermaid created for a pinned edge
    // color. Both keep what the author wrote; everything else is free to become a variable.
    let mut node_guard: Option<(usize, &HashSet<String>)> = None;
    let mut marker_guard: Option<usize> = None;

    loop {
        let event = match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(tag)) => {
                depth += 1;
                let name = tag.local_name();
                let is_style = name.as_ref().eq_ignore_ascii_case("style");
                if is_style {
                    style_depth += 1;
                }
                if node_guard.is_none()
                    && let Some(properties) = pinned.node_properties(&tag)
                {
                    node_guard = Some((depth, properties));
                }
                if marker_guard.is_none()
                    && name.as_ref().eq_ignore_ascii_case("marker")
                    && pinned.marker_is_pinned(&tag)
                {
                    marker_guard = Some(depth);
                }
                let guard = subtree_guard(node_guard, marker_guard);
                Event::Start(rewrite_attributes(tag, lookup, guard))
            }
            Ok(Event::Empty(tag)) => {
                // An edge path is one element, so its guard applies to this tag alone.
                let guard = subtree_guard(node_guard, marker_guard)
                    .or_else(|| pinned.edge_properties(&tag).map(Guard::Only));
                Event::Empty(rewrite_attributes(tag, lookup, guard))
            }
            Ok(Event::End(tag)) => {
                if tag.local_name().as_ref().eq_ignore_ascii_case("style") {
                    style_depth = style_depth.saturating_sub(1);
                }
                if node_guard.is_some_and(|(at, _)| at == depth) {
                    node_guard = None;
                }
                if marker_guard == Some(depth) {
                    marker_guard = None;
                }
                depth = depth.saturating_sub(1);
                Event::End(tag)
            }
            Ok(Event::Text(text))
                if style_depth > 0 && node_guard.is_none() && marker_guard.is_none() =>
            {
                if let Some(replaced) = replace_css_colors(text.as_ref(), lookup) {
                    Event::Text(BytesText::from_escaped(replaced))
                } else {
                    Event::Text(text)
                }
            }
            Ok(event) => event,
            Err(_) => return svg.to_owned(),
        };
        if writer.write_event(event).is_err() {
            return svg.to_owned();
        }
    }
    String::from_utf8(writer.into_inner()).unwrap_or_else(|_| svg.to_owned())
}

/// What an element or a subtree keeps as written.
#[derive(Clone, Copy)]
enum Guard<'a> {
    /// Every paint attribute of a marker created for a pinned edge color.
    All,
    /// Only these paint properties.
    Only(&'a HashSet<String>),
}

impl Guard<'_> {
    fn protects(self, property: &str) -> bool {
        match self {
            Self::All => true,
            Self::Only(properties) => properties.contains(property),
        }
    }
}

fn subtree_guard<'a>(
    node: Option<(usize, &'a HashSet<String>)>,
    marker: Option<usize>,
) -> Option<Guard<'a>> {
    if marker.is_some() {
        return Some(Guard::All);
    }
    node.map(|(_, properties)| Guard::Only(properties))
}

/// Inserts root `--bg` / `--fg` / explicit override variables on `<svg>` and the derived-variable
/// `<style>` block immediately after the root open tag in a single pass.
fn inject_root_variables_and_style(
    svg: &str,
    palette: &ResolvedPalette,
    explicit: Option<&DiagramColors>,
) -> String {
    let Some((start, end)) = find_svg_open_tag(svg) else {
        return svg.to_owned();
    };
    let tag = &svg[start..=end];
    let mut style = format!("--bg:{};--fg:{}", palette.bg, palette.fg);

    let (has_line, has_accent, has_muted, has_surface, has_border) = match explicit {
        Some(colors) => (
            colors.line.is_some(),
            colors.accent.is_some(),
            colors.muted.is_some(),
            colors.surface.is_some(),
            colors.border.is_some(),
        ),
        None => (
            palette.line != mix_hex(&palette.fg, &palette.bg, mix::LINE),
            palette.accent != mix_hex(&palette.fg, &palette.bg, mix::ARROW),
            palette.text_sec != mix_hex(&palette.fg, &palette.bg, mix::TEXT_SEC),
            palette.surface != mix_hex(&palette.fg, &palette.bg, mix::NODE_FILL),
            palette.border != mix_hex(&palette.fg, &palette.bg, mix::NODE_STROKE),
        ),
    };

    for (name, present, value) in [
        ("--line", has_line, &palette.line),
        ("--accent", has_accent, &palette.accent),
        ("--muted", has_muted, &palette.text_sec),
        ("--surface", has_surface, &palette.surface),
        ("--border", has_border, &palette.border),
    ] {
        if present {
            let _ = write!(style, ";{name}:{value}");
        }
    }
    if let Some(existing) = extract_attr(tag, "style") {
        let trimmed = existing.trim().trim_end_matches(';');
        if !trimmed.is_empty() {
            style = format!("{trimmed};{style}");
        }
    }
    let open_tag = upsert_attr(tag, "style", &style);

    const DERIVED_CSS: &str = "\n  svg {\n    --_text: var(--fg);\n    --_text-sec: var(--muted, color-mix(in srgb, var(--fg) 65%, var(--bg)));\n    --_text-muted: var(--muted, color-mix(in srgb, var(--fg) 45%, var(--bg)));\n    --_text-faint: color-mix(in srgb, var(--fg) 28%, var(--bg));\n    --_line: var(--line, color-mix(in srgb, var(--fg) 58%, var(--bg)));\n    --_arrow: var(--accent, color-mix(in srgb, var(--fg) 85%, var(--bg)));\n    --_node-fill: var(--surface, color-mix(in srgb, var(--fg) 4%, var(--bg)));\n    --_node-stroke: var(--border, color-mix(in srgb, var(--fg) 30%, var(--bg)));\n    --_group-hdr: color-mix(in srgb, var(--fg) 7%, var(--bg));\n    --_inner-stroke: color-mix(in srgb, var(--fg) 18%, var(--bg));\n    --_key-badge: color-mix(in srgb, var(--fg) 12%, var(--bg));\n  }\n";

    let mut out = String::with_capacity(svg.len() + open_tag.len() + DERIVED_CSS.len() + 16);
    out.push_str(&svg[..start]);
    out.push_str(&open_tag);
    out.push_str("<style>");
    out.push_str(DERIVED_CSS);
    out.push_str("</style>");
    out.push_str(&svg[end + 1..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_properties_inherit_defaults_in_either_order() {
        for (a, b) in [
            ("default stroke:#18181b", "0,2 fill:#fafafa"),
            ("0,2 fill:#fafafa", "default stroke:#18181b"),
        ] {
            let styles = PinnedStyles::parse(&format!(
                "flowchart LR\n A --> B --> C --> D\n linkStyle {a}\n linkStyle {b}"
            ));
            for index in 0..3 {
                let mut tag = BytesStart::new("path");
                tag.push_attribute(("id", format!("document-edge-{index}").as_str()));
                let props = styles.edge_properties(&tag).unwrap();
                assert!(props.contains("stroke"));
                assert_eq!(props.contains("fill"), index != 1);
            }
        }
    }

    #[test]
    fn swaps_palette_hexes_for_variables_and_keeps_other_colors() {
        let palette = DiagramColors::mono("#0d1117", "#e6edf3")
            .with_accent("#ff00aa")
            .resolve();
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect fill="{}"/><path stroke="{}"/><circle fill="#123456"/></svg>"##,
            palette.bg, palette.fg
        );
        let out = apply_css_vars(&svg, &palette);
        assert!(out.contains(r#"fill="var(--bg)""#), "{out}");
        assert!(out.contains(r#"stroke="var(--_text)""#), "{out}");
        // A color the palette never produced is left alone.
        assert!(out.contains(r##"fill="#123456""##), "{out}");
        assert!(out.contains("--bg:#0d1117;--fg:#e6edf3"), "{out}");
        assert!(out.contains("--accent:#ff00aa"), "{out}");
        // Unset Mono slots are omitted on the root so changing --bg/--fg re-derives them.
        assert!(!out.contains("--surface:"), "{out}");
        assert!(!out.contains("--border:"), "{out}");
        assert!(out.contains("--_text: var(--fg)"), "{out}");
    }

    #[test]
    fn preserves_label_text_and_8_digit_hex_colors() {
        let palette = DiagramColors::mono("#1a1b26", "#a9b1d6").resolve();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><rect fill="#1a1b26" stroke="#1a1b2680"/><text>bg is #1a1b26</text></svg>"##;
        let out = apply_css_vars(svg, &palette);
        assert!(out.contains(r#"fill="var(--bg)""#), "{out}");
        assert!(out.contains(r##"stroke="#1a1b2680""##), "{out}");
        assert!(out.contains("<text>bg is #1a1b26</text>"), "{out}");
    }

    #[test]
    fn matches_hex_case_insensitively() {
        let palette = DiagramColors::mono("#0D1117", "#E6EDF3").resolve();
        let svg = format!(r#"<svg><rect fill="{}"/></svg>"#, palette.bg.to_uppercase());
        let out = apply_css_vars(&svg, &palette);
        assert!(out.contains(r#"fill="var(--bg)""#), "{out}");
    }

    #[test]
    fn keeps_an_existing_root_style() {
        let palette = DiagramColors::mono("#ffffff", "#27272a").resolve();
        let svg = r#"<svg style="overflow:visible"><g/></svg>"#;
        let out = apply_css_vars(svg, &palette);
        assert!(out.contains("overflow:visible"), "{out}");
        assert!(out.contains("--bg:#ffffff"), "{out}");
    }

    /// A `#` followed by CJK text is not a color: slicing six bytes past it used to land inside a
    /// character and panic, so a library caller never got a render error it could handle.
    #[test]
    fn non_ascii_text_after_a_hash_is_not_sliced() {
        let palette = DiagramColors::mono("#0d1117", "#e6edf3").resolve();
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg"><style>#a中文 {{ fill: red }} .注释 {{ fill: {} }}</style><text>#中文</text></svg>"##,
            palette.fg
        );
        let out = apply_css_vars(&svg, &palette);
        assert!(out.contains("#a中文 { fill: red }"), "{out}");
        assert!(out.contains("var(--_text)"), "{out}");
    }

    /// The pass must rewrite declaration values only: selectors and paint servers keep their text.
    #[test]
    fn selectors_and_url_references_are_left_alone() {
        let palette = DiagramColors::mono("#18181b", "#fafafa").resolve();
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg"><style>{fg} {{ fill: {bg}; }} .a {{ fill: url({bg}); }} .b {{ fill: {fg}; }}</style></svg>"##,
            fg = palette.fg,
            bg = palette.bg
        );
        let out = apply_css_vars(&svg, &palette);
        assert!(out.contains("#fafafa { fill: var(--bg); }"), "{out}");
        assert!(out.contains("url(#18181b)"), "{out}");
        assert!(out.contains(".b { fill: var(--_text); }"), "{out}");
    }

    /// A `style` attribute is a declaration list too: its paint servers keep working and only the
    /// declaration values are rewritten.
    #[test]
    fn style_attributes_rewrite_values_but_not_url_references() {
        let palette = DiagramColors::mono("#18181b", "#fafafa").resolve();
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg"><rect fill="url({bg})" style="fill:{bg};stroke:url({bg})"/></svg>"##,
            bg = palette.bg
        );
        let out = apply_css_vars(&svg, &palette);
        assert!(out.contains("fill:var(--bg)"), "{out}");
        assert!(out.contains(r##"fill="url(#18181b)""##));
        assert!(out.contains("stroke:url(#18181b)"), "{out}");
    }

    /// A user's own color, written after the variable pass, is not the renderer's to rewrite —
    /// including when it is exactly the theme's own background.
    #[test]
    fn colours_written_by_a_user_are_not_rewritten() {
        let palette = DiagramColors::mono("#18181b", "#fafafa").resolve();
        let rendered = apply_css_vars(r##"<svg><rect fill="#18181b"/></svg>"##, &palette);
        // What `apply_svg_styles` does later: inject the caller's CSS after the pass.
        let styled = format!(
            "{}<style type=\"text/css\">#fafafa {{ fill: #18181b; }}</style></svg>",
            rendered.trim_end_matches("</svg>")
        );
        assert!(styled.contains(r#"fill="var(--bg)""#), "{styled}");
        assert!(styled.contains("#fafafa { fill: #18181b; }"), "{styled}");
    }

    /// Comments are not declarations: a color mentioned in one stays as written.
    #[test]
    fn colours_inside_comments_are_left_alone() {
        let palette = DiagramColors::mono("#18181b", "#fafafa").resolve();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><style>/* 背景 #18181b，正文 #fafafa */ .a { fill: #18181b; }</style></svg>"##;
        let out = apply_css_vars(svg, &palette);
        assert!(out.contains("/* 背景 #18181b，正文 #fafafa */"), "{out}");
        assert!(out.contains(".a { fill: var(--bg); }"), "{out}");
    }

    #[test]
    fn preserves_attribute_order_entities_single_quotes_and_malformed_fallback() {
        let palette = DiagramColors::mono("#18181b", "#fafafa").resolve();
        // Single-quoted attributes and pre-escaped XML entities must not be double-escaped,
        // and attribute order must be preserved when a sibling paint attribute is rewritten.
        let svg = r##"<svg viewBox='0 0 10 10'><rect data-label="A &amp; B" fill='#18181b' stroke="#fafafa" data-tail="1"/></svg>"##;
        let out = apply_css_vars(svg, &palette);
        assert!(
            out.contains(
                r#"data-label="A &amp; B" fill="var(--bg)" stroke="var(--_text)" data-tail="1""#
            ),
            "attribute order and single-escaped entities must be preserved: {out}"
        );
        assert!(
            !out.contains("&amp;amp;"),
            "must not double-escape entities: {out}"
        );

        // Self-closing root expands cleanly and receives root vars + derived style block.
        let self_closing = r#"<svg viewBox="0 0 10 10"/>"#;
        let expanded = apply_css_vars(self_closing, &palette);
        assert!(expanded.contains("--bg:#18181b;--fg:#fafafa"), "{expanded}");
        assert!(expanded.contains("<style>"), "{expanded}");
        assert!(expanded.ends_with("</svg>"), "{expanded}");

        // Malformed XML falls back without panicking.
        let malformed = r##"<svg><rect fill="#18181b" broken="unclosed</svg>"##;
        let fallback = apply_css_vars(malformed, &palette);
        assert!(fallback.contains("--bg:#18181b"), "{fallback}");
    }
}
