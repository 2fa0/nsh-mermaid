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
    source: &str,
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

    let source_lower = source.to_ascii_lowercase();
    mapping.retain(|(old, _)| !source_mentions_color(&source_lower, old));
    if mapping.is_empty() {
        return svg.to_owned();
    }
    replace_hex_colors(svg, &mapping)
}

fn source_mentions_color(source_lower: &str, color: &str) -> bool {
    if source_lower.contains(color) {
        return true;
    }
    // Check both 3->6 expansion (`#666` -> `#666666`) and 6->3 contraction
    // (`#666666` -> `#666`) so shorthand colors in user source are always respected.
    let digits = color.trim_start_matches('#').as_bytes();
    match digits.len() {
        3 => {
            let expanded = [
                b'#', digits[0], digits[0], digits[1], digits[1], digits[2], digits[2],
            ];
            let Ok(s) = std::str::from_utf8(&expanded) else {
                return false;
            };
            source_lower.contains(s)
        }
        6 if digits[0] == digits[1] && digits[2] == digits[3] && digits[4] == digits[5] => {
            let short = [b'#', digits[0], digits[2], digits[4]];
            let Ok(s) = std::str::from_utf8(&short) else {
                return false;
            };
            source_lower.contains(s)
        }
        _ => false,
    }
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

    #[test]
    fn replaces_three_and_six_digit_hex_tokens_case_insensitively() {
        let input = r##"<svg><rect fill="#191970"/><circle stroke="#8FBC8F"/><path stroke="#666" d="#666"/><text>#191970</text></svg>"##;
        let mapping = vec![
            ("#191970", "#111111".to_string()),
            ("#8fbc8f", "#222222".to_string()),
            ("#666", "#333333".to_string()),
        ];
        let out = replace_hex_colors(input, &mapping);
        assert!(out.contains("#111111"));
        assert!(out.contains("#222222"));
        assert!(out.contains("#333333"));
        assert!(out.contains(r##"d="#666""##));
        assert!(out.contains("<text>#191970</text>"));
    }

    #[test]
    fn respects_explicit_source_colors_including_shorthand() {
        let palette = crate::theme::DiagramColors::mono("#1a1b26", "#a9b1d6").resolve();
        let svg = r##"<svg><path stroke="#444444"/></svg>"##;
        let out = recolor_family_defaults(
            svg,
            DiagramType::C4,
            &palette,
            "C4Context\n UpdateElementStyle(x, $bgColor=\"#444444\")",
        );
        assert!(out.contains("#444444"));

        // 3-digit shorthand `#444` in user source must also protect `#444444` in rendered SVG.
        let out_short = recolor_family_defaults(
            svg,
            DiagramType::C4,
            &palette,
            "C4Context\n UpdateElementStyle(x, $bgColor=\"#444\")",
        );
        assert!(out_short.contains("#444444"));
    }
}
