//! The JSON and NDJSON protocol: one request in, one response out, the same shape in both
//! modes. One-shot and worker share request decoding and error mapping so a caller cannot get
//! different answers from the same request depending on how it was sent.

use std::io::{self, BufRead, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};

use nsh_mermaid::diagnostic::resolve_failure_diagnostic;
use nsh_mermaid::engine::{RenderFailure, render_mermaid_shared_controlled_diagnosed};
use nsh_mermaid::{
    EdgeCurve, FlowchartLayout, MermaidTheme, OperationControl, RenderError, RenderOptionOverrides,
    RenderOptions, SvgColorMode, from_shiki_theme_json,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

fn present_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Box<RawValue>>, D::Error> {
    Box::<RawValue>::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderRequestJson {
    /// Echoed back exactly as it arrived: kept as raw JSON so a 64-bit identifier is never
    /// rounded through a float, and a string stays a string.
    #[serde(default, deserialize_with = "present_id")]
    pub id: Option<Box<RawValue>>,
    pub code: String,
    pub budget: Option<String>,
    #[serde(default)]
    pub theme: Option<String>,
    /// Ask for machine-readable failures: an unknown theme is an error instead of silently
    /// falling back, and failures carry an `errorCode` (plus a position when it maps).
    #[serde(default)]
    pub strict: Option<bool>,
    #[serde(default)]
    pub transparent: Option<bool>,
    #[serde(default)]
    pub padding: Option<f32>,
    #[serde(default)]
    pub node_spacing: Option<f32>,
    #[serde(default)]
    pub layer_spacing: Option<f32>,
    #[serde(default)]
    pub layout: Option<String>,
    #[serde(default)]
    pub curve: Option<String>,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub custom_css: Option<String>,
    #[serde(default)]
    pub stroke_width: Option<f32>,
    #[serde(default)]
    pub border_radius: Option<f32>,
    #[serde(default)]
    pub font_size: Option<f32>,
    #[serde(default)]
    pub bg: Option<String>,
    #[serde(default)]
    pub fg: Option<String>,
    #[serde(default)]
    pub line: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub muted: Option<String>,
    #[serde(default)]
    pub surface: Option<String>,
    #[serde(default)]
    pub border: Option<String>,
    /// Hover tooltips on native XY charts.
    #[serde(default)]
    pub interactive: Option<bool>,
    /// Emit CSS variables instead of resolved hex (browser-only; PNG rejects it).
    #[serde(default)]
    pub css_vars: Option<bool>,
    /// A VS Code / Shiki theme: either the theme object or its JSON text.
    #[serde(default)]
    pub shiki_theme: Option<serde_json::Value>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderResponseJson {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Box<RawValue>>,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

impl RenderResponseJson {
    fn success(id: Option<Box<RawValue>>, diagram: &nsh_mermaid::RenderedDiagram) -> Self {
        Self {
            id,
            ok: true,
            data_uri: Some(diagram.to_data_uri()),
            width: Some(diagram.width()),
            height: Some(diagram.height()),
            error: None,
            error_code: None,
            line: None,
            column: None,
        }
    }

    fn failure(
        id: Option<Box<RawValue>>,
        error: String,
        error_code: Option<String>,
        line: Option<u32>,
        column: Option<u32>,
    ) -> Self {
        Self {
            id,
            ok: false,
            data_uri: None,
            width: None,
            height: None,
            error: Some(error),
            error_code,
            line,
            column,
        }
    }

    /// A request that never reached the renderer: its `id` is unknown, only `errorCode` is.
    fn invalid_json(err: &serde_json::Error) -> Self {
        Self::failure(
            None,
            format!("Invalid JSON request: {err}"),
            Some("invalid_json".to_string()),
            None,
            None,
        )
    }
}

/// The error code and position a strict request gets for a failed render.
fn strict_failure(
    code: &str,
    failure: RenderFailure,
    control: &OperationControl,
) -> (Option<String>, Option<u32>, Option<u32>) {
    let named = |name: &str| Some(name.to_string());
    match &failure.error {
        RenderError::EmptySource => (named("empty_source"), None, None),
        RenderError::NoDiagramDetected => (named("no_diagram"), None, None),
        RenderError::SourceTooLarge { .. }
        | RenderError::OutputTooLarge { .. }
        | RenderError::TooLarge(_) => (named("too_large"), None, None),
        RenderError::Timeout | RenderError::Cancelled => (named("render_cancelled"), None, None),
        // The CLI renders synchronously and never queues; these can only arrive from a host
        // that reused the structured error, and they describe a busy scheduler.
        RenderError::QueueFull { .. } | RenderError::QueueTimeout { .. } => {
            (named("queue_busy"), None, None)
        }
        RenderError::Engine(_) => {
            match resolve_failure_diagnostic(code, &failure.error, failure.diagnostic, control) {
                Some(diagnostic) => (
                    diagnostic.code.or_else(|| named("render_error")),
                    diagnostic.line,
                    diagnostic.column,
                ),
                None => (named("render_error"), None, None),
            }
        }
        // `RenderError` is `#[non_exhaustive]`: a failure added later still gets a stable code
        // instead of breaking this match.
        _ => (named("render_error"), None, None),
    }
}

/// Renders one decoded request into one response.
pub fn handle_request(req: RenderRequestJson) -> RenderResponseJson {
    isolate_request(req, process_request)
}

fn isolate_request(
    req: RenderRequestJson,
    process: impl FnOnce(RenderRequestJson) -> RenderResponseJson,
) -> RenderResponseJson {
    let id = req.id.clone();
    let strict = req.strict.unwrap_or(false);
    catch_unwind(AssertUnwindSafe(|| process(req))).unwrap_or_else(|_| {
        RenderResponseJson::failure(
            id,
            "Mermaid renderer panicked while processing diagram".into(),
            strict.then(|| "renderer_panic".into()),
            None,
            None,
        )
    })
}

fn process_request(req: RenderRequestJson) -> RenderResponseJson {
    let id = req.id;
    let budget = match super::args::parse_budget(req.budget.as_deref().unwrap_or("default")) {
        Ok(budget) => budget,
        Err(message) => {
            return RenderResponseJson::failure(
                id,
                message,
                Some("invalid_budget".into()),
                None,
                None,
            );
        }
    };
    let control = OperationControl::new().with_deadline(super::args::RENDER_TIMEOUT);
    let strict = req.strict.unwrap_or(false);

    let theme = match req.theme.as_deref() {
        // Strict mode reports a typo instead of quietly rendering the default theme.
        Some(raw) if strict => match MermaidTheme::from_name(raw) {
            Some(theme) => theme,
            None => {
                return RenderResponseJson::failure(
                    id,
                    format!("Unknown theme `{raw}`"),
                    Some("unknown_theme".to_string()),
                    None,
                    None,
                );
            }
        },
        Some(raw) => MermaidTheme::from_str_lossy(raw),
        None => MermaidTheme::Default,
    };
    let mut options = RenderOptions::with_theme(theme)
        .limits(super::args::limits(budget))
        .transparent(req.transparent.unwrap_or(false))
        .interactive(req.interactive.unwrap_or(false))
        .color_mode(if req.css_vars.unwrap_or(false) {
            SvgColorMode::CssVars
        } else {
            SvgColorMode::Resolved
        });

    if let Some(theme_json) = req.shiki_theme {
        // A theme object arrives as JSON; a string is the theme's own JSON text.
        // Apply it before explicit slot overrides so callers can tint individual colors on top.
        let json = match &theme_json {
            serde_json::Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        match from_shiki_theme_json(&json) {
            Ok(colors) => options = options.colors(colors),
            Err(err) => {
                return RenderResponseJson::failure(
                    id,
                    format!("Invalid Shiki theme: {err}"),
                    strict.then(|| "invalid_shiki_theme".to_string()),
                    None,
                    None,
                );
            }
        }
    }

    let layout = match req.layout.as_deref() {
        Some(raw) if strict => match FlowchartLayout::from_name(raw) {
            Some(layout) => Some(layout),
            None => {
                return RenderResponseJson::failure(
                    id,
                    format!("Unknown layout `{raw}`"),
                    Some("unknown_layout".to_string()),
                    None,
                    None,
                );
            }
        },
        Some(raw) => FlowchartLayout::from_name(raw),
        None => None,
    };
    let curve = match req.curve.as_deref() {
        Some(raw) if strict => match EdgeCurve::from_name(raw) {
            Some(curve) => Some(curve),
            None => {
                return RenderResponseJson::failure(
                    id,
                    format!("Unknown curve `{raw}`"),
                    Some("unknown_curve".to_string()),
                    None,
                    None,
                );
            }
        },
        Some(raw) => EdgeCurve::from_name(raw),
        None => None,
    };

    // Shoal lays out with fixed spacing and no curve interpolation: accepting these fields next
    // to it would silently drop them, so the contradiction is reported in both modes.
    if layout == Some(FlowchartLayout::Shoal)
        && (curve.is_some() || req.node_spacing.is_some() || req.layer_spacing.is_some())
    {
        return RenderResponseJson::failure(
            id,
            "`layout: \"shoal\"` has fixed spacing and no curve support, so `curve`, `nodeSpacing` and `layerSpacing` would be ignored: use `layout: \"dagre\"` or `layout: \"auto\"`".to_string(),
            Some("layout_conflict".to_string()),
            None,
            None,
        );
    }

    let mut overrides = RenderOptionOverrides::default();
    overrides.bg = req.bg;
    overrides.fg = req.fg;
    overrides.line = req.line;
    overrides.accent = req.accent;
    overrides.muted = req.muted;
    overrides.surface = req.surface;
    overrides.border = req.border;
    overrides.font = req.font;
    overrides.padding = req.padding;
    overrides.node_spacing = req.node_spacing;
    overrides.layer_spacing = req.layer_spacing;
    overrides.layout = layout;
    overrides.curve = curve;
    overrides.custom_css = req.custom_css;
    overrides.stroke_width = req.stroke_width;
    overrides.border_radius = req.border_radius;
    overrides.font_size = req.font_size;

    let options = options.with_overrides(overrides);

    match render_mermaid_shared_controlled_diagnosed(&req.code, &options, &control) {
        Ok(diagram) => RenderResponseJson::success(id, &diagram),
        Err(failure) => {
            let message = failure.error.to_string();
            let (error_code, line, column) = if strict {
                strict_failure(&req.code, failure, &control)
            } else {
                (None, None, None)
            };
            RenderResponseJson::failure(id, message, error_code, line, column)
        }
    }
}

fn write_response(out: &mut impl Write, resp: &RenderResponseJson) -> io::Result<()> {
    serde_json::to_writer(&mut *out, resp)?;
    out.write_all(b"\n")?;
    out.flush()
}

/// Upper bound on one protocol request, in bytes.
///
/// Independent of the render budget. The limit applies to the
/// raw line, before JSON decoding, so it also bounds malformed input.
const MAX_PROTOCOL_LINE_BYTES: usize = 8 * 1024 * 1024;

/// One line read under the protocol limit.
enum BoundedLine {
    Line(Vec<u8>),
    /// The line outgrew [`MAX_PROTOCOL_LINE_BYTES`]; its bytes were read and dropped.
    TooLong,
    Eof,
}

/// Reads one newline-terminated line, stopping the buffered copy at `limit`.
///
/// `BufRead::read_until` grows its `Vec` to the size of the line, so a peer that sends a
/// multi-gigabyte request used to force the worker to hold all of it before the renderer could
/// report the source was too large. An over-long line is drained without being kept, so the
/// worker stays in sync and the next request is still readable.
fn read_bounded_line(reader: &mut impl BufRead, limit: usize) -> io::Result<BoundedLine> {
    let mut line = Vec::new();
    let mut over_limit = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(match (over_limit, line.is_empty()) {
                (false, true) => BoundedLine::Eof,
                (true, _) => BoundedLine::TooLong,
                (false, false) => BoundedLine::Line(line),
            });
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let chunk_len = newline.unwrap_or(available.len());
        if !over_limit {
            if line.len() + chunk_len > limit {
                over_limit = true;
                line = Vec::new();
            } else {
                line.extend_from_slice(&available[..chunk_len]);
            }
        }
        let consumed = chunk_len + usize::from(newline.is_some());
        reader.consume(consumed);
        if newline.is_some() {
            return Ok(if over_limit {
                BoundedLine::TooLong
            } else {
                BoundedLine::Line(line)
            });
        }
    }
}

fn request_too_large() -> RenderResponseJson {
    RenderResponseJson::failure(
        None,
        format!("Request line exceeds the {MAX_PROTOCOL_LINE_BYTES}-byte protocol limit"),
        Some("request_too_large".to_string()),
        None,
        None,
    )
}

/// NDJSON over stdin/stdout: one response per request line, in order.
pub fn run_worker() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let mut reader = stdin.lock();

    loop {
        let resp = match read_bounded_line(&mut reader, MAX_PROTOCOL_LINE_BYTES)? {
            BoundedLine::Eof => break,
            BoundedLine::TooLong => request_too_large(),
            BoundedLine::Line(line) => match serde_json::from_slice::<RenderRequestJson>(&line) {
                Ok(req) => handle_request(req),
                Err(err) => RenderResponseJson::invalid_json(&err),
            },
        };
        write_response(&mut out, &resp)?;
    }

    Ok(())
}

/// One request from the whole of stdin, one response on stdout.
pub fn run_oneshot() -> io::Result<()> {
    // Bytes, not text: invalid UTF-8 has to come back as one JSON error line like broken JSON
    // does, instead of failing the read and printing nothing.
    // Read one byte past the limit: that is enough to tell an over-long request without
    // buffering the rest of it.
    let mut input = Vec::new();
    io::stdin()
        .take(MAX_PROTOCOL_LINE_BYTES as u64 + 1)
        .read_to_end(&mut input)?;
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let resp = if input.len() > MAX_PROTOCOL_LINE_BYTES {
        request_too_large()
    } else {
        match serde_json::from_slice::<RenderRequestJson>(&input) {
            Ok(req) => handle_request(req),
            Err(err) => RenderResponseJson::invalid_json(&err),
        }
    };
    write_response(&mut out, &resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The response line for a request carrying `id` (raw JSON), as the protocol writes it.
    fn reply_with_id(id: &str) -> String {
        let request: RenderRequestJson = serde_json::from_str(&format!(
            "{{\"id\":{id},\"code\":\"flowchart LR\\nA-->B\"}}"
        ))
        .expect("request parses");
        let id = request.id;
        serde_json::to_string(&RenderResponseJson::failure(
            id,
            "boom".to_string(),
            None,
            None,
            None,
        ))
        .expect("response serializes")
    }

    #[test]
    fn a_panic_before_rendering_keeps_the_id_and_worker_alive() {
        let req = serde_json::from_str(r#"{"id":41,"code":"","strict":true}"#).unwrap();
        let response = isolate_request(req, |_| panic!("theme processing failed"));
        assert_eq!(response.error_code.as_deref(), Some("renderer_panic"));
        assert_eq!(response.id.unwrap().get(), "41");
        let next = serde_json::from_str(r#"{"id":42,"code":"flowchart LR\nA-->B"}"#).unwrap();
        let response = handle_request(next);
        assert!(response.ok);
        assert_eq!(response.id.unwrap().get(), "42");
    }

    /// §04 of the audit: identifiers beyond 2^53 used to be rounded to the same float, so two
    /// requests came back with one id. They are echoed verbatim now.
    #[test]
    fn large_integer_ids_come_back_verbatim() {
        for id in [
            "18446744073709551615",
            "18446744073709551617",
            "18446744073709551618",
            "-9223372036854775808",
        ] {
            let reply = reply_with_id(id);
            assert!(
                reply.contains(&format!("\"id\":{id}")),
                "id {id} must survive: {reply}"
            );
        }
    }

    #[test]
    fn string_ids_stay_strings() {
        let reply = reply_with_id("\"18446744073709551617\"");
        assert!(reply.contains("\"id\":\"18446744073709551617\""), "{reply}");
        let reply = reply_with_id("\"block-7\"");
        assert!(reply.contains("\"id\":\"block-7\""), "{reply}");
    }

    /// The same bytes drive both modes: broken UTF-8 is a parse error, not a dead pipe.
    #[test]
    fn invalid_utf8_and_broken_json_are_parse_errors() {
        for bytes in [&b"\xff"[..], &b"[1,2]"[..], &b"{}"[..]] {
            assert!(
                serde_json::from_slice::<RenderRequestJson>(bytes).is_err(),
                "{bytes:?} must be rejected"
            );
        }
        let request: RenderRequestJson =
            serde_json::from_slice("{\"code\":\"flowchart LR\\n  A-->B\"}".as_bytes())
                .expect("a valid request parses");
        assert!(request.id.is_none());
    }

    #[test]
    fn strict_failure_reports_render_cancelled_without_reparsing() {
        for err in [RenderError::Timeout, RenderError::Cancelled] {
            let failure = RenderFailure {
                error: err,
                diagnostic: None,
            };
            let (code, line, column) = strict_failure(
                "flowchart LR\n  A[unclosed",
                failure,
                &OperationControl::new(),
            );
            assert_eq!(code.as_deref(), Some("render_cancelled"));
            assert_eq!(line, None);
            assert_eq!(column, None);
        }
    }

    #[test]
    fn worker_error_followed_by_success_never_leaks_previous_diagnostic() {
        let err_json = serde_json::json!({
            "id": 1,
            "code": "\n\nflowchart LR\n  A[broken",
            "strict": true,
        });
        let err_req: RenderRequestJson =
            serde_json::from_value(err_json).expect("error request parses");
        let err_resp = handle_request(err_req);
        assert!(!err_resp.ok);
        assert_eq!(err_resp.line, Some(4));
        assert_eq!(err_resp.column, Some(4));
        assert!(err_resp.error_code.is_some());

        let ok_json = serde_json::json!({
            "id": 2,
            "code": "flowchart LR\n  A --> B",
            "strict": true,
        });
        let ok_req: RenderRequestJson = serde_json::from_value(ok_json).expect("ok request parses");
        let ok_resp = handle_request(ok_req);
        assert!(ok_resp.ok);
        assert!(ok_resp.error.is_none());
        assert!(ok_resp.error_code.is_none());
        assert!(ok_resp.line.is_none());
        assert!(ok_resp.column.is_none());
    }

    /// §6: a worker line over the protocol cap is drained without being kept, and the request
    /// after it is still read, so one malformed peer cannot desync the stream.
    #[test]
    fn an_over_long_line_is_drained_and_the_next_request_still_reads() {
        let mut input = vec![b'x'; 64];
        input.push(b'\n');
        input.extend_from_slice(b"{\"code\":\"flowchart LR\\nA-->B\"}\n");
        let mut reader = std::io::Cursor::new(input);

        assert!(matches!(
            read_bounded_line(&mut reader, 16).expect("read"),
            BoundedLine::TooLong
        ));
        match read_bounded_line(&mut reader, 1024).expect("read") {
            BoundedLine::Line(line) => assert!(line.starts_with(b"{"), "{line:?}"),
            _ => panic!("the next request must still be readable"),
        }
        assert!(matches!(
            read_bounded_line(&mut reader, 1024).expect("read"),
            BoundedLine::Eof
        ));
    }

    #[test]
    fn shoal_conflicts_return_layout_conflict_in_both_strict_and_lenient_modes() {
        for strict in [false, true] {
            for extra in [
                serde_json::json!({"curve": "linear"}),
                serde_json::json!({"nodeSpacing": 40}),
                serde_json::json!({"layerSpacing": 40}),
            ] {
                let mut payload = serde_json::json!({
                    "id": 7,
                    "code": "flowchart LR\n  A --> B",
                    "layout": "shoal",
                    "strict": strict,
                });
                for (k, v) in extra.as_object().unwrap() {
                    payload
                        .as_object_mut()
                        .unwrap()
                        .insert(k.clone(), v.clone());
                }
                let req: RenderRequestJson = serde_json::from_value(payload).unwrap();
                let resp = handle_request(req);
                assert!(!resp.ok, "strict={strict} extra={extra} must fail");
                assert_eq!(resp.error_code.as_deref(), Some("layout_conflict"));
                assert_eq!(resp.id.unwrap().get(), "7");
            }
        }
    }
}
