use std::fs::OpenOptions;
use std::io::{self, BufRead, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use nsh_mermaid::{MermaidTheme, RenderError, RenderOptionOverrides, RenderOptions, diagnose, render_mermaid};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenderRequestJson {
    #[serde(default)]
    id: Option<serde_json::Value>,
    code: String,
    #[serde(default)]
    theme: Option<String>,
    /// Ask for machine-readable failures: an unknown theme is an error instead of silently
    /// falling back, and failures carry an `errorCode` (plus a position when it maps).
    #[serde(default)]
    strict: Option<bool>,
    #[serde(default)]
    transparent: Option<bool>,
    #[serde(default)]
    padding: Option<f32>,
    #[serde(default)]
    node_spacing: Option<f32>,
    #[serde(default)]
    layer_spacing: Option<f32>,
    #[serde(default)]
    font: Option<String>,
    #[serde(default)]
    custom_css: Option<String>,
    #[serde(default)]
    stroke_width: Option<f32>,
    #[serde(default)]
    border_radius: Option<f32>,
    #[serde(default)]
    font_size: Option<f32>,
    #[serde(default)]
    bg: Option<String>,
    #[serde(default)]
    fg: Option<String>,
    #[serde(default)]
    line: Option<String>,
    #[serde(default)]
    accent: Option<String>,
    #[serde(default)]
    muted: Option<String>,
    #[serde(default)]
    surface: Option<String>,
    #[serde(default)]
    border: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RenderResponseJson {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<serde_json::Value>,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    data_uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<u32>,
}

impl RenderResponseJson {
    fn success(id: Option<serde_json::Value>, diagram: nsh_mermaid::RenderedDiagram) -> Self {
        Self {
            id,
            ok: true,
            data_uri: Some(diagram.data_uri),
            width: Some(diagram.width),
            height: Some(diagram.height),
            error: None,
            error_code: None,
            line: None,
            column: None,
        }
    }

    fn failure(
        id: Option<serde_json::Value>,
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
}

/// The error code and position a strict request gets for a failed render.
fn strict_failure(code: &str, err: &RenderError) -> (Option<String>, Option<u32>, Option<u32>) {
    let named = |name: &str| Some(name.to_string());
    match err {
        RenderError::EmptySource => (named("empty_source"), None, None),
        RenderError::NoDiagramDetected => (named("no_diagram"), None, None),
        RenderError::Engine(_) => match diagnose(code) {
            Some(diagnostic) => (
                diagnostic.code.or_else(|| named("render_error")),
                diagnostic.line,
                diagnostic.column,
            ),
            None => (named("render_error"), None, None),
        },
    }
}

fn handle_request(req: RenderRequestJson) -> RenderResponseJson {
    let id = req.id;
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
    let options = RenderOptions::with_theme(theme)
        .transparent(req.transparent.unwrap_or(false))
        .with_overrides(RenderOptionOverrides {
            bg: req.bg,
            fg: req.fg,
            line: req.line,
            accent: req.accent,
            muted: req.muted,
            surface: req.surface,
            border: req.border,
            font: req.font,
            padding: req.padding,
            node_spacing: req.node_spacing,
            layer_spacing: req.layer_spacing,
            custom_css: req.custom_css,
            stroke_width: req.stroke_width,
            border_radius: req.border_radius,
            font_size: req.font_size,
        });

    let rendered = catch_unwind(AssertUnwindSafe(|| render_mermaid(&req.code, &options)));
    match rendered {
        Ok(Ok(diagram)) => RenderResponseJson::success(id, diagram),
        Ok(Err(err)) => {
            let (error_code, line, column) = if strict {
                strict_failure(&req.code, &err)
            } else {
                (None, None, None)
            };
            RenderResponseJson::failure(id, err.to_string(), error_code, line, column)
        }
        Err(_) => RenderResponseJson::failure(
            id,
            "Mermaid renderer panicked while processing diagram".to_string(),
            strict.then(|| "renderer_panic".to_string()),
            None,
            None,
        ),
    }
}

fn write_response(out: &mut impl Write, resp: &RenderResponseJson) -> io::Result<()> {
    serde_json::to_writer(&mut *out, resp)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn run_worker() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line in stdin.lock().split(b'\n') {
        let line = line?;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let resp = match serde_json::from_slice::<RenderRequestJson>(&line) {
            Ok(req) => handle_request(req),
            Err(err) => RenderResponseJson::failure(
                None,
                format!("Invalid JSON request: {err}"),
                Some("invalid_json".to_string()),
                None,
                None,
            ),
        };
        write_response(&mut out, &resp)?;
    }

    Ok(())
}

fn run_oneshot() -> io::Result<()> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let resp = match serde_json::from_str::<RenderRequestJson>(input.trim()) {
        Ok(req) => handle_request(req),
        Err(err) => RenderResponseJson::failure(
            None,
            format!("Invalid JSON request: {err}"),
            Some("invalid_json".to_string()),
            None,
            None,
        ),
    };
    write_response(&mut out, &resp)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("nsh-mermaid-cli {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if args.first().is_some_and(|arg| arg == "render") {
        if args.iter().any(|arg| arg == "--worker") {
            fail("`render` and `--worker` are different modes; pass one");
        }
        match run_render(&args[1..]) {
            Ok(()) => return,
            Err(err) => fail(&err),
        }
    }

    // Unknown arguments used to fall back to the stdin modes and hang waiting for input.
    if let Some(unknown) = args
        .iter()
        .find(|arg| arg.as_str() != "--worker" && !arg.starts_with("--worker="))
    {
        fail(&format!(
            "unknown argument `{unknown}`\n{USAGE}"
        ));
    }

    let result = if args.iter().any(|a| a == "--worker") {
        run_worker()
    } else {
        run_oneshot()
    };

    if let Err(err) = result {
        if err.kind() != io::ErrorKind::BrokenPipe {
            eprintln!("nsh-mermaid-cli error: {err}");
            std::process::exit(1);
        }
    }
}

const USAGE: &str = "\
usage:
  nsh-mermaid-cli                                  read one JSON request from stdin
  nsh-mermaid-cli --worker                         serve NDJSON requests
  nsh-mermaid-cli render <input.mmd> -o <out.svg|out.png> [--scale <n>]
  nsh-mermaid-cli --version";

fn fail(message: &str) -> ! {
    eprintln!("nsh-mermaid-cli: {message}");
    std::process::exit(2);
}

struct RenderArgs {
    input: PathBuf,
    output: PathBuf,
    scale: f32,
}

fn parse_render_args(args: &[String]) -> Result<RenderArgs, String> {
    let mut input = None;
    let mut output = None;
    let mut scale = 1.0f32;
    let mut index = 0;

    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-o" | "--output" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| format!("`{arg}` needs a path\n{USAGE}"))?;
                output = Some(PathBuf::from(value));
            }
            "--scale" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| format!("`--scale` needs a number\n{USAGE}"))?;
                scale = value
                    .parse::<f32>()
                    .map_err(|_| format!("`--scale` is not a number: `{value}`"))?;
                if !scale.is_finite() || scale <= 0.0 {
                    return Err("`--scale` must be a finite positive number".to_string());
                }
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option `{other}`\n{USAGE}"));
            }
            other => {
                if input.is_some() {
                    return Err(format!("unexpected second input `{other}`\n{USAGE}"));
                }
                input = Some(PathBuf::from(other));
            }
        }
        index += 1;
    }

    let input = input.ok_or_else(|| format!("`render` needs an input file\n{USAGE}"))?;
    let output = output.ok_or_else(|| format!("`render` needs `-o <output>`\n{USAGE}"))?;
    Ok(RenderArgs {
        input,
        output,
        scale,
    })
}

/// The format `render` writes, from the output extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Svg,
    Png,
}

fn output_format(path: &Path) -> Result<OutputFormat, String> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("svg") => Ok(OutputFormat::Svg),
        Some("png") => Ok(OutputFormat::Png),
        _ => Err(format!(
            "unknown output extension for `{}`: use `.svg` or `.png`",
            path.display()
        )),
    }
}

fn run_render(args: &[String]) -> Result<(), String> {
    let args = parse_render_args(args)?;
    let format = output_format(&args.output)?;

    if format == OutputFormat::Svg && args.scale != 1.0 {
        return Err("`--scale` only applies to PNG output".to_string());
    }

    #[cfg(not(feature = "png"))]
    if format == OutputFormat::Png {
        return Err(
            "this build has no PNG support: rebuild with `--features cli,png`".to_string(),
        );
    }

    let source = std::fs::read_to_string(&args.input)
        .map_err(|err| format!("cannot read `{}`: {err}", args.input.display()))?;
    if source.trim().is_empty() {
        return Err(format!("`{}` is empty", args.input.display()));
    }

    let options = RenderOptions::with_theme(MermaidTheme::Default);
    let diagram = render_mermaid(&source, &options).map_err(|err| err.to_string())?;

    let bytes = match format {
        OutputFormat::Svg => diagram.svg.into_bytes(),
        OutputFormat::Png => {
            #[cfg(feature = "png")]
            {
                diagram.to_png(args.scale).map_err(|err| err.to_string())?
            }
            #[cfg(not(feature = "png"))]
            {
                unreachable!("PNG output was rejected above")
            }
        }
    };

    // Written only after a successful render, and never over an existing file.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args.output)
        .map_err(|err| {
            if err.kind() == io::ErrorKind::AlreadyExists {
                format!(
                    "`{}` already exists; remove it or choose another path",
                    args.output.display()
                )
            } else {
                format!("cannot create `{}`: {err}", args.output.display())
            }
        })?;
    file.write_all(&bytes)
        .and_then(|()| file.flush())
        .map_err(|err| format!("cannot write `{}`: {err}", args.output.display()))
}
