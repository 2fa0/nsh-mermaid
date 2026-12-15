//! Source preprocessing utilities modeled after `beautiful-mermaid/src/index.ts`:
//! - XML/HTML entity decoding so Markdown-escaped diagrams (`&lt;`, `&gt;`, `&amp;`) don't double-encode
//! - Diagram type detection (ignoring YAML frontmatter, directives, and `%%` comment lines)

/// Recognized Mermaid diagram family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagramType {
    Flowchart,
    State,
    Sequence,
    Class,
    Er,
    XYChart,
    Pie,
    Gantt,
    GitGraph,
    Mindmap,
    QuadrantChart,
    Timeline,
    Journey,
    C4,
    Other,
}

/// Detects the Mermaid diagram type, skipping YAML frontmatter, directives, and comments.
pub fn detect_diagram_type(source: &str) -> DiagramType {
    let body = merman::directives::strip_directives(strip_yaml_frontmatter(source.trim_start()));

    for raw_line in body.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        let first_stmt = line.split(';').next().unwrap_or(line).trim();
        let lower = first_stmt.to_ascii_lowercase();
        // `gitGraph:` is the same diagram as `gitGraph`: the colon is optional in that syntax.
        let keyword = lower
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_end_matches(':');

        return match keyword {
            "flowchart" | "graph" | "flowchart-v2" | "flowchart-elk" => DiagramType::Flowchart,
            "statediagram" | "statediagram-v2" => DiagramType::State,
            "sequencediagram" => DiagramType::Sequence,
            "classdiagram" | "classdiagram-v2" => DiagramType::Class,
            "erdiagram" => DiagramType::Er,
            "xychart" | "xychart-beta" => DiagramType::XYChart,
            "pie" => DiagramType::Pie,
            "gantt" => DiagramType::Gantt,
            "gitgraph" => DiagramType::GitGraph,
            "mindmap" => DiagramType::Mindmap,
            "quadrantchart" => DiagramType::QuadrantChart,
            "timeline" => DiagramType::Timeline,
            "journey" => DiagramType::Journey,
            "c4context" | "c4container" | "c4component" | "c4dynamic" | "c4deployment" => {
                DiagramType::C4
            }
            _ => DiagramType::Other,
        };
    }

    DiagramType::Other
}

/// The texts one parse should try, in order, plus whether the first one is still the caller's
/// text.
///
/// Every entry point — SVG rendering, terminal rendering and [`diagnose`](crate::diagnose) —
/// trims the source, normalizes flowchart quotes and, only when that fails to parse, retries
/// with XML/HTML entities decoded. Doing it here keeps the three orders identical, and tells
/// callers when byte offsets in the parsed text still point into what the user wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParseInput<'a> {
    first: std::borrow::Cow<'a, str>,
    second: Option<std::borrow::Cow<'a, str>>,
    faithful: bool,
}

impl<'a> ParseInput<'a> {
    /// The source as the caller wrote it, minus surrounding whitespace, with flowchart quotes
    /// normalized.
    pub(crate) fn first(&self) -> &str {
        &self.first
    }

    /// The entity-decoded retry, when decoding changes anything.
    pub(crate) fn second(&self) -> Option<&str> {
        self.second.as_deref()
    }

    /// `true` when [`Self::first`] is byte-for-byte what the caller wrote (after trimming), so
    /// parser offsets map straight back to their source; `false` once quotes were rewritten.
    pub(crate) fn faithful(&self) -> bool {
        self.faithful
    }
}

/// Prepares `source` for parsing; `None` when it holds nothing but whitespace.
pub(crate) fn parse_input(source: &str) -> Option<ParseInput<'_>> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return None;
    }

    let family = detect_diagram_type(trimmed);
    let normalized = normalize_flowchart_quotes(trimmed, family);
    let faithful = normalized == trimmed;
    let decoded = decode_mermaid_source(&normalized, family);
    let second = (decoded != normalized.as_ref()).then_some(std::borrow::Cow::Owned(decoded));

    Some(ParseInput {
        first: normalized,
        second,
        faithful,
    })
}

/// Decodes common XML/HTML entities (`&lt;`, `&gt;`, `&amp;`, `&quot;`, `&apos;`, `&#39;`,
/// `&#NNN;`, `&#xHHH;`) that may leak from Markdown parsers before Mermaid parsing.
pub fn decode_xml_entities(input: &str) -> String {
    decode_entities(input, false)
}

pub(crate) fn decode_mermaid_source(input: &str, family: DiagramType) -> String {
    decode_entities(input, family == DiagramType::Flowchart)
}

fn decode_entities(input: &str, preserve_quoted: bool) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }

    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = if preserve_quoted {
        frontmatter_end_offset(input).unwrap_or(0)
    } else {
        0
    };
    out.push_str(&input[..i]);

    let mut quoted = false;
    let mut escaped = false;
    let mut line_start = true;

    while i < bytes.len() {
        if preserve_quoted && !quoted && bytes[i] == b'%' {
            if let Some(body) = input[i..].strip_prefix("%%{") {
                let end = body
                    .find("}%%")
                    .map_or(bytes.len(), |offset| i + 3 + offset + 3);
                out.push_str(&decode_xml_entities(&input[i..end]));
                i = end;
                line_start = false;
                escaped = false;
                continue;
            }
            if line_start && input[i..].starts_with("%%") {
                let end = input[i..]
                    .find('\n')
                    .map_or(bytes.len(), |offset| i + offset);
                out.push_str(&input[i..end]);
                i = end;
                escaped = false;
                continue;
            }
        }

        if !quoted
            && bytes[i] == b'&'
            && let Some((decoded, consumed)) = parse_entity(&input[i..])
        {
            out.push(decoded);
            i += consumed;
            escaped = false;
            line_start = false;
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        if preserve_quoted && ch == '"' && !escaped {
            quoted = !quoted;
        }
        escaped = ch == '\\' && !escaped;
        line_start = ch == '\n' || (line_start && ch.is_whitespace());
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

/// Decode an escaped pair of structural label quotes without touching entities
/// inside already-quoted Mermaid labels.
pub(crate) fn normalize_flowchart_quotes(
    source: &str,
    family: DiagramType,
) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;

    if family != DiagramType::Flowchart || !source.contains('&') {
        return Cow::Borrowed(source);
    }

    let mut out = String::new();
    let mut copied = 0;
    let mut offset = frontmatter_end_offset(source).unwrap_or(0);
    let mut quoted = false;
    let mut escaped = false;
    for line in source[offset..].split_inclusive('\n') {
        if quoted || !line.trim_start().starts_with("%%") {
            let mut opening = None;
            for (index, ch) in line.char_indices() {
                if ch == '"' && !escaped {
                    quoted = !quoted;
                    opening = None;
                }
                escaped = ch == '\\' && !escaped;
                if quoted {
                    continue;
                }

                if let Some((start, open_len, open, close, depth)) = &mut opening {
                    if ch == *open {
                        *depth += 1;
                    } else if ch == *close {
                        if *depth == 0 {
                            opening = None;
                        } else {
                            *depth -= 1;
                        }
                    } else if ch == '&'
                        && *depth == 0
                        && index >= *start + *open_len
                        && let Some(('"', close_len)) = parse_entity(&line[index..])
                        && line[index + close_len..]
                            .trim_start_matches([' ', '\t'])
                            .starts_with(*close)
                    {
                        out.push_str(&source[copied..offset + *start]);
                        out.push('"');
                        out.push_str(&line[*start + *open_len..index]);
                        out.push('"');
                        copied = offset + index + close_len;
                        opening = None;
                    }
                    continue;
                }

                let close = match ch {
                    '[' => ']',
                    '(' => ')',
                    '{' => '}',
                    _ => continue,
                };
                let rest = line[index + 1..].trim_start_matches([' ', '\t']);
                if rest.starts_with('&')
                    && let Some(('"', len)) = parse_entity(rest)
                {
                    opening = Some((line.len() - rest.len(), len, ch, close, 0usize));
                }
            }
        }
        offset += line.len();
    }

    if copied == 0 {
        Cow::Borrowed(source)
    } else {
        out.push_str(&source[copied..]);
        Cow::Owned(out)
    }
}

fn parse_entity(slice: &str) -> Option<(char, usize)> {
    let semi = slice.as_bytes()[1..]
        .iter()
        .take(11)
        .position(|&b| b == b';')?;
    if semi == 0 {
        return None;
    }
    let entity = &slice[1..1 + semi];
    let consumed = semi + 2;

    let ch = match entity {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        s if s.starts_with("#x") || s.starts_with("#X") => {
            let code = u32::from_str_radix(&s[2..], 16).ok()?;
            char::from_u32(code)?
        }
        s if s.starts_with('#') => {
            let code = s[1..].parse::<u32>().ok()?;
            char::from_u32(code)?
        }
        _ => return None,
    };

    Some((ch, consumed))
}

/// Returns the byte offset immediately after the closing `---` line of a leading
/// YAML frontmatter block, or `None` if no valid frontmatter is present.
pub(crate) fn frontmatter_end_offset(source: &str) -> Option<usize> {
    let open_len = if source.starts_with("---\r\n") {
        5
    } else if source.starts_with("---\n") {
        4
    } else {
        return None;
    };

    let mut offset = 0;
    for line in source[open_len..].split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        offset += line.len();
        if trimmed == "---" {
            return Some(open_len + offset);
        }
    }
    None
}

pub(crate) fn strip_yaml_frontmatter(source: &str) -> &str {
    match frontmatter_end_offset(source) {
        Some(end) => &source[end..],
        None => source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gitgraph_keyword_may_carry_a_colon_or_a_direction() {
        for source in [
            "gitGraph\n  commit",
            "gitGraph:\n  commit",
            "gitGraph LR:\n  commit",
            "  gitGraph:  \n  commit",
        ] {
            assert_eq!(
                detect_diagram_type(source),
                DiagramType::GitGraph,
                "{source:?}"
            );
        }
        assert_eq!(
            detect_diagram_type("nonsense:\n  commit"),
            DiagramType::Other
        );
        // A trailing colon elsewhere does not break the families that never use one.
        assert_eq!(
            detect_diagram_type("flowchart LR\n A-->B"),
            DiagramType::Flowchart
        );
    }

    #[test]
    fn decodes_named_decimal_and_hex_xml_entities_safely() {
        assert_eq!(
            decode_xml_entities("&lt;div&gt; &amp; &quot;hi&quot; &apos;ok&apos; &#65; &#x42;"),
            "<div> & \"hi\" 'ok' A B"
        );
        // Unknown or unterminated entities pass through untouched
        assert_eq!(decode_xml_entities("A & B &unknown;"), "A & B &unknown;");
    }

    #[test]
    fn strips_crlf_frontmatter_and_handles_unclosed_frontmatter() {
        assert_eq!(
            detect_diagram_type("---\r\ntitle: Demo\r\n---\r\n%% cmt\r\nclassDiagram\r\n  class A"),
            DiagramType::Class
        );
        // Unclosed frontmatter does not panic
        assert_eq!(
            detect_diagram_type("---\ntitle: Broken\n"),
            DiagramType::Other
        );
    }
}
