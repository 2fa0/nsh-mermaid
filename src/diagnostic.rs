//! Structured diagnostics for a failed parse.
//!
//! [`RenderError`](crate::error::RenderError) stays a plain enum with a display string: adding a
//! variant would break downstream exhaustive matches. Hosts that need machine-readable details
//! ask for them here instead, and only on the failure path.

use merman::{OperationControl, PrepareSourceRequest};

use crate::preprocess::parse_input;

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
/// The engine first parses the caller's text (after flowchart quote normalization) and only
/// falls back to the entity-decoded form when that fails. This follows the same order, so the
/// reported error is the one the caller would see and its span belongs to text they wrote:
///
/// * The parse runs on `source` minus surrounding whitespace, exactly like the render path, so
///   a leading blank line shifts the reported line the same way it shifts the user's editor.
/// * When quote normalization replaced bytes, byte spans no longer point into the caller's text:
///   line and column are omitted instead of being guessed. The code, message and help are
///   reported either way. A failing fallback parse never loses the position it did have: the
///   reported error is always the one from the caller's own text, whose span still maps.
/// * A source that only fails after entity decoding is not a failure at all (the engine
///   succeeds), so no diagnostic is returned for it.
pub fn diagnose(source: &str) -> Option<Diagnostic> {
    let control = OperationControl::new().with_deadline(crate::options::DEFAULT_TIMEOUT);
    diagnose_with_control(source, &control)
}

#[cfg(test)]
static DIAGNOSE_PARSE_CALLS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
static DIAGNOSE_COUNTER_LOCK: std::sync::RwLock<()> = std::sync::RwLock::new(());

#[cfg(test)]
pub(crate) fn diagnose_parse_count() -> usize {
    DIAGNOSE_PARSE_CALLS.load(std::sync::atomic::Ordering::SeqCst)
}

#[cfg(test)]
pub(crate) fn lock_diagnose_counter() -> std::sync::RwLockWriteGuard<'static, ()> {
    DIAGNOSE_COUNTER_LOCK
        .write()
        .unwrap_or_else(|p| p.into_inner())
}

/// [`diagnose`] under a caller's own control.
///
/// A diagnostic belongs to the render that failed, so it must share that render's fate: the
/// same cancellation (nobody is waiting for the answer any more) and the same deadline (the
/// budget was already spent on the render, not restarted here). A view that calls this with the
/// control of an in-flight render therefore stops diagnosing the moment that render is
/// superseded or unmounted.
pub fn diagnose_with_control(source: &str, control: &OperationControl) -> Option<Diagnostic> {
    if control.is_cancelled() {
        return None;
    }

    let trimmed = source.trim();
    if trimmed.is_empty() || trimmed.len() > crate::options::DEFAULT_MAX_SOURCE_BYTES {
        return None;
    }

    let input = parse_input(source)?;
    let renderer = crate::engine::renderer();

    #[cfg(test)]
    let _counter_guard = DIAGNOSE_COUNTER_LOCK
        .read()
        .unwrap_or_else(|p| p.into_inner());
    #[cfg(test)]
    DIAGNOSE_PARSE_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);

    let error = prepare_error(renderer, input.first(), control)?;
    if let Some(decoded) = input.second()
        && prepare_error(renderer, decoded, control).is_none()
    {
        // The decoded form parses, so the render path succeeds: there is no error to explain.
        return None;
    }

    from_merman_parse_error(source, trimmed, input.faithful(), &error)
}

/// Builds a structured [`Diagnostic`] directly from Merman's first parse error without re-parsing.
pub(crate) fn from_merman_parse_error(
    source: &str,
    trimmed: &str,
    faithful: bool,
    error: &merman::RenderError,
) -> Option<Diagnostic> {
    let merman::RenderError::Parse(diagnostic) = error else {
        return None;
    };

    // Byte offset of the parsed text inside `source`: the parse skips leading whitespace,
    // which still counts for the caller's line and column.
    let prefix = source.len() - source.trim_start().len();
    let details = diagnostic.terminal_diagnostic_details();
    // The span is relative to the prepared text; it is only the caller's text when
    // normalization changed nothing.
    let position = details
        .span
        .filter(|span| faithful && span.start <= trimmed.len())
        .and_then(|span| position(source, prefix + span.start));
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

/// Returns the diagnostic already captured by a failed render, or runs at most one controlled
/// fallback parse when an engine failure did not carry one.
///
/// Non-engine errors (empty input, oversized source/output, edge/node/canvas limits, timeouts,
/// cancellations, queue rejections) never trigger a fallback parse.
#[doc(hidden)]
pub fn resolve_failure_diagnostic(
    source: &str,
    error: &crate::error::RenderError,
    diagnostic: Option<Diagnostic>,
    control: &OperationControl,
) -> Option<Diagnostic> {
    if !matches!(error, crate::error::RenderError::Engine(_)) {
        return None;
    }
    diagnostic.or_else(|| diagnose_with_control(source, control))
}

/// The engine's own parse error for `text`, if it has one.
fn prepare_error(
    renderer: &merman::Renderer,
    text: &str,
    control: &OperationControl,
) -> Option<merman::RenderError> {
    renderer
        .prepare_source(PrepareSourceRequest::new(text, control.clone()))
        .err()
}

/// 1-based line and column of a byte offset in `source`, when it lands on a character boundary.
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
    use crate::preprocess::{DiagramType, normalize_flowchart_quotes};

    /// The failure, with its position, for a source written the way a caller writes it.
    fn failure(source: &str) -> Diagnostic {
        diagnose(source).expect("the parser reports a diagnostic")
    }

    #[test]
    fn a_parse_error_carries_a_code_and_the_user_position() {
        let diagnostic = failure("flowchart LR\n  A[broken\n");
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
        assert_eq!(diagnostic.column, Some(4), "{diagnostic:?}");
    }

    #[test]
    fn a_valid_source_has_no_diagnostic() {
        assert_eq!(diagnose("flowchart LR\n  A --> B\n"), None);
    }

    #[test]
    fn empty_source_has_no_engine_diagnostic() {
        assert_eq!(diagnose("   \n"), None);
    }

    /// A diagnostic is only ever wanted by the render that asked for it: once that render is
    /// cancelled, no parse runs for it at all.
    #[test]
    fn a_cancelled_control_stops_the_diagnostic() {
        let cancelled = OperationControl::new();
        cancelled.cancel();
        assert_eq!(
            diagnose_with_control("flowchart LR\n  A[broken\n", &cancelled),
            None
        );

        let live = OperationControl::new();
        assert!(
            diagnose_with_control("flowchart LR\n  A[broken\n", &live).is_some(),
            "the same source still reports a diagnostic while the render is alive"
        );
    }

    #[test]
    fn oversized_source_is_skipped_without_parsing() {
        let mut oversized = String::from("flowchart LR\n  A[broken\n");
        oversized.push_str(&"x".repeat(crate::options::DEFAULT_MAX_SOURCE_BYTES));
        assert_eq!(diagnose(&oversized), None);
    }

    /// Leading blank lines move the line, never the column: the parse still starts at the
    /// first non-whitespace byte, but that byte is no longer line 1 for the caller.
    #[test]
    fn leading_blank_lines_shift_the_line_only() {
        let diagnostic = failure("\n\nflowchart LR\n  A[broken\n");
        assert_eq!(diagnostic.line, Some(4), "{diagnostic:?}");
        assert_eq!(diagnostic.column, Some(4), "{diagnostic:?}");

        let indented = failure("   \n\tflowchart LR\n  A[broken\n");
        assert_eq!(indented.line, Some(3), "{indented:?}");
        assert_eq!(indented.column, Some(4), "{indented:?}");
    }

    #[test]
    fn crlf_line_endings_report_the_same_position() {
        let diagnostic = failure("flowchart LR\r\n  A[broken\r\n");
        assert_eq!(diagnostic.line, Some(2), "{diagnostic:?}");
        assert_eq!(diagnostic.column, Some(4), "{diagnostic:?}");
    }

    /// §"诊断列号" of the audit: Chinese text *before* the error on the same line used to be
    /// counted by bytes when the span came from a re-encoded source. The column is the
    /// character the user sees.
    #[test]
    fn a_column_counts_chinese_characters_before_the_error() {
        // Line 2: `  A[中文] --> B[broken`; the `[` of B is the 14th character.
        let diagnostic = failure("flowchart LR\n  A[中文] --> B[broken\n");
        assert_eq!(diagnostic.line, Some(2), "{diagnostic:?}");
        assert_eq!(diagnostic.column, Some(14), "{diagnostic:?}");

        // The same line with two ASCII characters in place of each CJK pair keeps the column
        // only if the count is characters, so compare the two directly.
        let ascii = failure("flowchart LR\n  A[ab] --> B[broken\n");
        assert_eq!(ascii.column, Some(14), "{ascii:?}");
    }

    #[test]
    fn columns_count_characters_not_bytes() {
        // `中` and `文` are three bytes each; the caret sits after two characters.
        let diagnostic = failure("flowchart LR\n  A[中文标签\n");
        assert_eq!(diagnostic.line, Some(2), "{diagnostic:?}");
        assert_eq!(diagnostic.column, Some(4), "{diagnostic:?}");
    }

    /// An entity in the label makes the decoded retry differ, but the failing parse is the one
    /// on the caller's own text, so the position still maps.
    #[test]
    fn a_position_survives_an_entity_in_the_failing_label() {
        let diagnostic = failure("flowchart LR\n  A[&amp; broken\n");
        assert_eq!(diagnostic.line, Some(2), "{diagnostic:?}");
        assert_eq!(diagnostic.column, Some(4), "{diagnostic:?}");
    }

    /// Quote normalization rewrites the label before a `&quot;` that ends it, so the parser's
    /// span no longer points into the caller's text. The code survives, the position does not.
    #[test]
    fn a_rewritten_label_reports_no_position() {
        // `&quot;…&quot;` inside a label is re-quoted to `"…"` before parsing.
        let source = "flowchart LR\n  A[&quot;first&quot;] --> B[broken\n";
        let normalized = normalize_flowchart_quotes(source, DiagramType::Flowchart);
        assert_ne!(
            normalized.as_ref(),
            source.trim(),
            "the sample must exercise quote normalization"
        );

        let diagnostic = failure(source);
        assert!(diagnostic.code.is_some(), "{diagnostic:?}");
        assert_eq!(diagnostic.line, None, "{diagnostic:?}");
        assert_eq!(diagnostic.column, None, "{diagnostic:?}");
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
