//! Export the same diagram as a PNG.
//!
//! ```sh
//! cargo run --example png -- --features png -- diagram.png
//! ```

use std::process::ExitCode;

use nsh_mermaid::{MermaidTheme, PngOptions, RenderOptions, render_mermaid};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| "diagram.png".to_string());
    let font = args.next();

    let source = "flowchart LR\n  A[输入] --> B[渲染] --> C[完成]";
    let diagram = match render_mermaid(source, &RenderOptions::with_theme(MermaidTheme::ZincLight))
    {
        Ok(diagram) => diagram,
        Err(err) => {
            eprintln!("cannot render: {err}");
            return ExitCode::FAILURE;
        }
    };

    let mut options = PngOptions::default();
    if let Some(font) = font {
        options = options.with_font_files([font]);
    }
    let missing = diagram.missing_font_families(&options);
    if !missing.is_empty() {
        eprintln!(
            "no installed font for {}; the PNG uses fallback faces (pass a font file as the second argument)",
            missing.join(", ")
        );
    }

    match diagram.to_png_with(2.0, &options) {
        Ok(bytes) => {
            if let Err(err) = std::fs::write(&path, bytes) {
                eprintln!("cannot write {path}: {err}");
                return ExitCode::FAILURE;
            }
            println!("wrote {path} at 2x");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("cannot export PNG: {err}");
            ExitCode::FAILURE
        }
    }
}
