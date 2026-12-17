//! Recolors Mermaid's stock family palettes that are baked into some renderers
//! and cannot be overridden through `themeVariables` or init-directive config.

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, Writer};

use crate::preprocess::DiagramType;
use crate::theme::ResolvedPalette;
use crate::theme::color::{categorical_hexes, mix_hex};

const JOURNEY_ACTORS: [&str; 6] = [
    "#8fbc8f", "#7cfc00", "#00ffff", "#20b2aa", "#b0e0e6", "#ffffe0",
];
const JOURNEY_SECTIONS: [&str; 7] = [
    "#191970", "#8b008b", "#4b0082", "#2f4f4f", "#800000", "#8b4513", "#00008b",
];

/// Replaces family-specific stock colors left behind by Mermaid's renderers.
pub(crate) fn recolor_family_defaults(
    svg: &str,
    family: DiagramType,
    palette: &ResolvedPalette,
    declarations: &str,
) -> String {
    let mut mapping = Vec::new();
    match family {
        DiagramType::Journey => {
            let categorical = categorical_hexes(&palette.accent, &palette.bg, 12);
            for (index, color) in JOURNEY_ACTORS.iter().enumerate() {
                mapping.push((*color, categorical[index % categorical.len()].clone()));
            }
            for (index, color) in JOURNEY_SECTIONS.iter().enumerate() {
                let base = &categorical[index % categorical.len()];
                // Mermaid draws section/task text with the theme foreground. Keep
                // the fill on the opposite side of the foreground's lightness.
                let fill = if palette.dark_mode {
                    mix_hex(base, "#000000", 0.55)
                } else {
                    mix_hex(base, "#ffffff", 0.35)
                };
                mapping.push((*color, fill));
            }
            mapping.push(("#666", palette.inner_stroke.clone()));
            mapping.push(("#666666", palette.inner_stroke.clone()));
        }
        DiagramType::C4 => {
            mapping.push(("#444444", palette.line.clone()));
            mapping.push(("#000000", palette.fg.clone()));
        }
        _ => return svg.to_owned(),
    }

    // Only declarations can opt out: a hex string in a comment or a label is text, and used to
    // switch the stock palette off by accident.
    let declarations = declarations.to_ascii_lowercase();
    mapping.retain(|(old, _)| !source_mentions_color(&declarations, old));
    if mapping.is_empty() {
        return svg.to_owned();
    }
    replace_hex_colors(svg, &mapping)
}

/// The parts of a source that can actually declare a color.
///
/// Mermaid declares colors in init directives (`%%{init: …}%%`), YAML frontmatter and the
/// `classDef` / `class` / `style` / `linkStyle` statements. Everything else — comments, node
/// text, task descriptions — merely contains characters, and a hex string there must not switch
/// off recoloring of a family's stock palette.
pub(crate) fn color_declarations(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut in_frontmatter = false;
    let mut in_directive = false;

    for line in source.lines() {
        let trimmed = line.trim();
        if in_directive {
            out.push_str(line);
            out.push('\n');
            in_directive = !trimmed.contains("}%%");
            continue;
        }
        if trimmed == "---" {
            // The first `---` opens the frontmatter, the next one closes it.
            in_frontmatter = !in_frontmatter;
            continue;
        }
        if in_frontmatter {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if trimmed.starts_with("%%{") {
            out.push_str(line);
            out.push('\n');
            in_directive = !trimmed.contains("}%%");
            continue;
        }
        // Comments never declare anything (directives were handled above).
        if trimmed.starts_with("%%") {
            continue;
        }

        // Mermaid accepts several statements on one line (`A --> B; style A fill:#f00`), so each
        // `;`-separated statement is checked on its own. Only the statements are kept, never the
        // node or edge text around them.
        for statement in trimmed.split(';') {
            let statement = statement.trim();
            if statement.is_empty() {
                continue;
            }
            let lower = statement.to_ascii_lowercase();
            let keyword = lower
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches(':');
            // `classDef` / `style` / `linkStyle`, plus family-specific statements such as C4's
            // `UpdateElementStyle(…)`; a task line (`foo: 3: …`) or a node (`A[label]`) is not one.
            let declares = matches!(
                keyword,
                "classdef" | "class" | "style" | "linkstyle" | "theme" | "themevariables"
            ) || keyword.contains("style");
            if declares {
                out.push_str(statement);
                out.push('\n');
            }
        }
    }
    out
}

/// `color` (or its 3/6-digit shorthand twin) appears as a whole color token in `declarations`.
fn source_mentions_color(declarations: &str, color: &str) -> bool {
    if contains_color_token(declarations, color) {
        return true;
    }
    // Check both 3->6 expansion (`#666` -> `#666666`) and 6->3 contraction
    // (`#666666` -> `#666`) so shorthand colors in user source are always respected.
    let digits = color.trim_start_matches('#').as_bytes();
    match digits.len() {
        3 => {
            let expanded = format!(
                "#{}{}{}{}{}{}",
                digits[0] as char,
                digits[0] as char,
                digits[1] as char,
                digits[1] as char,
                digits[2] as char,
                digits[2] as char
            );
            contains_color_token(declarations, &expanded)
        }
        6 if digits[0] == digits[1] && digits[2] == digits[3] && digits[4] == digits[5] => {
            let short = format!(
                "#{}{}{}",
                digits[0] as char, digits[2] as char, digits[4] as char
            );
            contains_color_token(declarations, &short)
        }
        _ => false,
    }
}

/// Whether `needle` occurs where a color ends: `#19197` inside `#1919700` is a different value.
fn contains_color_token(haystack: &str, needle: &str) -> bool {
    let mut from = 0;
    while let Some(at) = haystack[from..].find(needle) {
        let end = from + at + needle.len();
        let next = haystack[end..].chars().next();
        if !next.is_some_and(|ch| ch.is_ascii_hexdigit()) {
            return true;
        }
        from = end;
    }
    false
}

fn replace_hex_colors(svg: &str, mapping: &[(&str, String)]) -> String {
    let mut reader = Reader::from_str(svg);
    let mut writer = Writer::new(Vec::with_capacity(svg.len()));
    loop {
        let event = match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(tag)) => Event::Start(recolor_attributes(tag, mapping)),
            Ok(Event::Empty(tag)) => Event::Empty(recolor_attributes(tag, mapping)),
            Ok(event) => event,
            Err(_) => return svg.to_owned(),
        };
        if writer.write_event(event).is_err() {
            return svg.to_owned();
        }
    }
    String::from_utf8(writer.into_inner()).unwrap_or_else(|_| svg.to_owned())
}

fn recolor_attributes<'a>(tag: BytesStart<'a>, mapping: &[(&str, String)]) -> BytesStart<'a> {
    let lookup = |value: &str| {
        mapping
            .iter()
            .find_map(|(old, new)| old.eq_ignore_ascii_case(value).then_some(new.as_str()))
    };
    let Ok(attributes) = tag.attributes().collect::<Result<Vec<_>, _>>() else {
        return tag;
    };
    if !attributes
        .iter()
        .any(|attr| matches!(attr.key.as_ref(), "fill" | "stroke") && lookup(&attr.value).is_some())
    {
        return tag;
    }

    let mut updated = tag.clone().into_owned();
    updated.clear_attributes();
    for mut attr in attributes {
        if matches!(attr.key.as_ref(), "fill" | "stroke")
            && let Some(value) = lookup(&attr.value)
        {
            attr.value = std::borrow::Cow::Borrowed(value);
        }
        updated.push_attribute(attr);
    }
    updated
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::engine::render_mermaid_uncached;
    use crate::options::RenderOptions;
    use crate::theme::MermaidTheme;

    #[test]
    fn only_declarations_can_claim_a_color() {
        let source = concat!(
            "%% #191970 in a comment is text\n",
            "journey\n",
            "  section hi\n",
            "    foo: 3: #191970\n",
            "  %%{init: {\"theme\": \"base\"}}%%\n",
            "  classDef hot fill:#8b008b\n",
            "  style A fill:#666\n",
            "  linkStyle 0 stroke:#2f4f4f\n",
        );
        let declarations = color_declarations(source).to_ascii_lowercase();

        // Text: not declarations.
        assert!(!declarations.contains("#191970"), "{declarations}");
        // Explicit declarations: kept.
        for declared in ["#8b008b", "#666", "#2f4f4f", "theme"] {
            assert!(
                declarations.contains(declared),
                "{declared} missing from {declarations}"
            );
        }
    }

    #[test]
    fn a_longer_hex_value_is_not_the_same_color() {
        assert!(contains_color_token("fill:#666", "#666"));
        assert!(!contains_color_token("fill:#6666aa", "#666"));
        assert!(!contains_color_token("fill:#6666666", "#666666"));
        // Shorthand and long form are the same color, in either direction.
        assert!(source_mentions_color("fill:#666666", "#666"));
        assert!(source_mentions_color("fill:#666", "#666666"));
        assert!(!source_mentions_color("fill:#777", "#666"));
    }

    fn section_fill(svg: &str) -> String {
        let tag = svg
            .split("<rect")
            .find(|chunk| chunk.contains("journey-section"))
            .expect("journey section present");
        let fill = tag.split("fill=\"").nth(1).expect("fill attribute");
        fill.split('"').next().unwrap_or_default().to_string()
    }

    /// §08 of the audit: the same journey, with a comment that happens to hold a stock color.
    #[test]
    fn a_comment_does_not_change_the_derived_palette() {
        let plain = render_mermaid_uncached(
            "journey\n  section hi\n    foo: 3: me",
            &RenderOptions::with_theme(MermaidTheme::TokyoNight),
        )
        .expect("plain render");
        let commented = render_mermaid_uncached(
            "%% #191970\njourney\n  section hi\n    foo: 3: me",
            &RenderOptions::with_theme(MermaidTheme::TokyoNight),
        )
        .expect("commented render");

        assert_ne!(section_fill(plain.svg()), "#191970");
        assert_eq!(section_fill(plain.svg()), section_fill(commented.svg()));
    }

    /// The same text inside a label is still text.
    #[test]
    fn a_label_does_not_change_the_derived_palette() {
        let plain = render_mermaid_uncached(
            "journey\n  section hi\n    foo: 3: me",
            &RenderOptions::with_theme(MermaidTheme::TokyoNight),
        )
        .expect("plain render");
        let labelled = render_mermaid_uncached(
            "journey\n  section hi\n    foo: 3: #191970",
            &RenderOptions::with_theme(MermaidTheme::TokyoNight),
        )
        .expect("labelled render");

        assert_eq!(section_fill(plain.svg()), section_fill(labelled.svg()));
        assert_ne!(section_fill(labelled.svg()), "#191970");
    }

    /// A real declaration still wins over the derived palette: C4 states its colors in
    /// `UpdateElementStyle(…)`, which is a declaration even though it sits in parentheses.
    #[test]
    fn an_explicit_style_statement_counts_as_a_declaration() {
        let declarations =
            color_declarations("C4Context\n UpdateElementStyle(x, $bgColor=\"#444444\")")
                .to_ascii_lowercase();
        assert!(
            source_mentions_color(&declarations, "#444444"),
            "{declarations}"
        );
        // A journey task description is not a declaration, even in parentheses.
        let declarations =
            color_declarations("journey\n  section hi\n    foo: 3: (#191970)").to_ascii_lowercase();
        assert!(!source_mentions_color(&declarations, "#191970"));
    }

    #[test]
    fn respects_explicit_source_colors_including_shorthand() {
        let palette = crate::theme::DiagramColors::mono("#1a1b26", "#a9b1d6").resolve();
        let svg = r##"<svg><path stroke="#444444"/></svg>"##;
        let out = recolor_family_defaults(
            svg,
            DiagramType::C4,
            &palette,
            &color_declarations("C4Context\n UpdateElementStyle(x, $bgColor=\"#444444\")"),
        );
        assert!(out.contains("#444444"));

        // 3-digit shorthand `#444` in user source must also protect `#444444` in rendered SVG.
        let out_short = recolor_family_defaults(
            svg,
            DiagramType::C4,
            &palette,
            &color_declarations("C4Context\n UpdateElementStyle(x, $bgColor=\"#444\")"),
        );
        assert!(out_short.contains("#444444"));
    }
}
