//! Structured diagnostics for a failed parse.
//!
//! [`RenderError`](crate::error::RenderError) stays a plain enum with a display string: adding a
//! variant would break downstream exhaustive matches. Hosts that need machine-readable details
//! ask for them here instead, and only on the failure path.

use merman::{OperationControl, PrepareSourceRequest};

use crate::preprocess::{decode_mermaid_source, detect_diagram_type, normalize_flowchart_quotes};

/// What the parser said about a source that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Stable namespaced code from the engine (for example `"merman.parse.syntax"`).
    pub code: Option<String>,
    /// Human-readable message, safe to print.
    pub message: String,
    /// Recovery hint, when the engine has one.
    pub help: Option<String>,
    /// 1-based line of the failing construct, when the span is known and maps to the source
    /// exactly as the caller wrote it.
    pub line: Option<u32>,
    /// 1-based column (in characters) of the failing construct, under the same condition.
    pub column: Option<u32>,
}

/// The first structured parse diagnostic for `source`, if the engine reports one.
///
/// The engine parses normalized text: flowchart quotes are re-quoted and entities are decoded
/// before it runs. When either step changed the source, byte spans no longer point into what the
/// caller wrote, so line and column are omitted instead of being guessed. The code, message and
/// help are reported either way.
pub fn diagnose(source: &str) -> Option<Diagnostic> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return None;
    }

    let family = detect_diagram_type(trimmed);
    let normalized = normalize_flowchart_quotes(trimmed, family);
    let decoded = decode_mermaid_source(&normalized, family);
    let parsed = if decoded == normalized {
        normalized
    } else {
        std::borrow::Cow::Owned(decoded)
    };
    let faithful = parsed == trimmed;

    let error = crate::engine::renderer()
        .prepare_source(PrepareSourceRequest::new(&parsed, OperationControl::new()))
        .err()?;
    let merman::RenderError::Parse(diagnostic) = error else {
        return None;
    };

    let details = diagnostic.terminal_diagnostic_details();
    let position = if faithful {
        details.span.and_then(|span| position(trimmed, span.start))
    } else {
        None
    };
    let (line, column) = match position {
        Some((line, column)) => (Some(line), Some(column)),
        None => (None, None),
    };

    Some(Diagnostic {
        code: Some(details.code),
        message: diagnostic.terminal_safe_message(),
        help: details.help,
        line,
        column,
    })
}

/// 1-based line and column of a byte offset, when it lands on a character boundary.
fn position(source: &str, offset: usize) -> Option<(u32, u32)> {
    if offset > source.len() || !source.is_char_boundary(offset) {
        return None;
    }
    let before = &source[..offset];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before
        .rsplit('\n')
        .next()
        .map(|line| line.chars().count())? as u32
        + 1;
    Some((line, column))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parse_error_carries_a_code_and_the_user_position() {
        let diagnostic = diagnose("flowchart LR\n  A[broken\n").expect("parser reports a span");
        assert!(
            diagnostic
                .code
                .as_deref()
                .is_some_and(|code| code.contains("parse")),
            "code: {:?}",
            diagnostic.code
        );
        assert!(!diagnostic.message.is_empty());
        assert_eq!(diagnostic.line, Some(2), "{diagnostic:?}");
        assert!(diagnostic.column.is_some(), "{diagnostic:?}");
    }

    #[test]
    fn a_valid_source_has_no_diagnostic() {
        assert_eq!(diagnose("flowchart LR\n  A --> B\n"), None);
    }

    #[test]
    fn empty_source_has_no_engine_diagnostic() {
        assert_eq!(diagnose("   \n"), None);
    }

    #[test]
    fn positions_count_lines_and_characters() {
        assert_eq!(position("abc", 0), Some((1, 1)));
        assert_eq!(position("abc", 2), Some((1, 3)));
        assert_eq!(position("ab\ncd", 3), Some((2, 1)));
        assert_eq!(position("中文\n结束", 3), Some((1, 2)));
        assert_eq!(position("中文\n结束", 7), Some((2, 1)));
        assert_eq!(position("中文", 1), None, "not a character boundary");
        assert_eq!(position("abc", 9), None, "past the end");
    }
}
