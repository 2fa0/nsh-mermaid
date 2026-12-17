//! Render a Mermaid diagram to an SVG file.
//!
//! Run from the repository root:
//!
//! ```sh
//! cargo run --example svg -- diagram.svg
//! ```

use std::process::ExitCode;

use nsh_mermaid::{MermaidTheme, RenderOptions, render_mermaid};

fn main() -> ExitCode {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "diagram.svg".to_string());

    let source = "flowchart LR\n  A[输入] --> B[渲染] --> C[完成]";
    let options = RenderOptions::with_theme(MermaidTheme::ZincLight);

    match render_mermaid(source, &options) {
        Ok(diagram) => match std::fs::write(&path, &diagram.svg()) {
            Ok(()) => {
                println!(
                    "wrote {path} ({} x {} points)",
                    diagram.width(),
                    diagram.height()
                );
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("cannot write {path}: {err}");
                ExitCode::FAILURE
            }
        },
        Err(err) => {
            eprintln!("cannot render: {err}");
            ExitCode::FAILURE
        }
    }
}
