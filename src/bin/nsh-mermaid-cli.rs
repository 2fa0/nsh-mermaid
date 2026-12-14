use std::io::{self, BufRead, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};

use nsh_mermaid::{MermaidTheme, RenderOptionOverrides, RenderOptions, render_mermaid};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenderRequestJson {
    #[serde(default)]
    id: Option<serde_json::Value>,
    code: String,
    #[serde(default)]
    theme: Option<String>,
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
}

fn handle_request(req: RenderRequestJson) -> RenderResponseJson {
    let id = req.id;
    let theme = req
        .theme
        .as_deref()
        .map(MermaidTheme::from_str_lossy)
        .unwrap_or(MermaidTheme::Default);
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
        Ok(Ok(diagram)) => RenderResponseJson {
            id,
            ok: true,
            data_uri: Some(diagram.data_uri),
            width: Some(diagram.width),
            height: Some(diagram.height),
            error: None,
        },
        Ok(Err(err)) => RenderResponseJson {
            id,
            ok: false,
            data_uri: None,
            width: None,
            height: None,
            error: Some(err.to_string()),
        },
        Err(_) => RenderResponseJson {
            id,
            ok: false,
            data_uri: None,
            width: None,
            height: None,
            error: Some("Mermaid renderer panicked while processing diagram".to_string()),
        },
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
            Err(err) => RenderResponseJson {
                id: None,
                ok: false,
                data_uri: None,
                width: None,
                height: None,
                error: Some(format!("Invalid JSON request: {err}")),
            },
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
        Err(err) => RenderResponseJson {
            id: None,
            ok: false,
            data_uri: None,
            width: None,
            height: None,
            error: Some(format!("Invalid JSON request: {err}")),
        },
    };
    write_response(&mut out, &resp)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("nsh-mermaid-cli {}", env!("CARGO_PKG_VERSION"));
        return;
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
