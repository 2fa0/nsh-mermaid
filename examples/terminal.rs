//! Draw the same diagram in the terminal, Unicode box drawing by default.
//!
//! ```sh
//! cargo run --example terminal
//! cargo run --example terminal -- --ascii
//! ```

use std::process::ExitCode;

use nsh_mermaid::{AsciiRenderOptions, MermaidTheme, render_mermaid_ascii};

fn main() -> ExitCode {
    let use_ascii = std::env::args().any(|arg| arg == "--ascii");
    let options = AsciiRenderOptions::default()
        .use_ascii(use_ascii)
        .with_mermaid_theme(MermaidTheme::TokyoNightLight);

    match render_mermaid_ascii("flowchart LR\n  A[输入] --> B[渲染] --> C[完成]", &options) {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("cannot render in the terminal: {err}");
            eprintln!(
                "terminal rendering covers flowcharts, state, sequence, class, ER, pie, gantt, mindmap and XY charts"
            );
            ExitCode::FAILURE
        }
    }
}
