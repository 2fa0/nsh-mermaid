//! File mode: Mermaid source in, a file or stdout out, in one command.

use std::io::{self, Read, Write};
use std::path::Path;

use nsh_mermaid::{
    AsciiRenderOptions, ColorMode, RenderOptions, render_mermaid, render_mermaid_ascii,
};

use crate::args::{ColorChoice, Format, Input, Output, RenderArgs};

/// Converts one input to one output. Every failure is reported to the caller, which writes it
/// to stderr and exits non-zero; nothing is created before the render succeeds.
pub fn run(args: &RenderArgs) -> Result<(), String> {
    let source = read_source(args)?;
    if source.trim().is_empty() {
        return Err(format!(
            "`{}` holds no Mermaid source",
            input_name(&args.input)
        ));
    }

    let bytes = match args.format {
        Format::Svg => render_svg(args, &source)?.into_bytes(),
        Format::Png => render_png(args, &source)?,
        Format::Unicode | Format::Ascii => terminal_text(args, &source)?.into_bytes(),
    };

    write_output(&args.output, &bytes)
}

fn input_name(input: &Input) -> String {
    match input {
        Input::Stdin => "stdin".to_string(),
        Input::Path(path) => path.display().to_string(),
    }
}

fn read_source(args: &RenderArgs) -> Result<String, String> {
    match &args.input {
        Input::Stdin => {
            let mut source = String::new();
            std::io::stdin()
                .read_to_string(&mut source)
                .map_err(|err| format!("cannot read stdin: {err}"))?;
            Ok(source)
        }
        Input::Path(path) => std::fs::read_to_string(path)
            .map_err(|err| format!("cannot read `{}`: {err}", path.display())),
    }
}

fn options(args: &RenderArgs) -> RenderOptions {
    RenderOptions::with_theme(args.theme).transparent(args.transparent)
}

fn render_svg(args: &RenderArgs, source: &str) -> Result<String, String> {
    render_mermaid(source, &options(args))
        .map(|diagram| diagram.svg)
        .map_err(|err| err.to_string())
}

#[cfg(feature = "png")]
fn render_png(args: &RenderArgs, source: &str) -> Result<Vec<u8>, String> {
    use nsh_mermaid::PngOptions;

    let diagram = render_mermaid(source, &options(args)).map_err(|err| err.to_string())?;
    let png = PngOptions {
        font_files: args.font_files.clone(),
    };
    // A container with no CJK font draws boxes; say which families have no face at all instead
    // of leaving the user to guess. Glyph-level coverage inside a face is not checked.
    let missing = diagram.missing_font_families(&png);
    if !missing.is_empty() {
        eprintln!(
            "nsh-mermaid-cli: no installed font for {}; the PNG uses fallback faces (pass --font-file to add one)",
            missing
                .iter()
                .map(|family| format!("`{family}`"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    diagram
        .to_png_with(args.scale.unwrap_or(1.0), &png)
        .map_err(|err| err.to_string())
}

#[cfg(not(feature = "png"))]
fn render_png(_args: &RenderArgs, _source: &str) -> Result<Vec<u8>, String> {
    Err("this build has no PNG support: rebuild with `--features cli,png`".to_string())
}

fn terminal_text(args: &RenderArgs, source: &str) -> Result<String, String> {
    let color_mode = match args.color {
        ColorChoice::Plain => ColorMode::None,
        ColorChoice::Ansi16 => ColorMode::Ansi16,
        ColorChoice::Ansi256 => ColorMode::Ansi256,
        ColorChoice::TrueColor => ColorMode::TrueColor,
    };
    let options = AsciiRenderOptions::default()
        .use_ascii(args.format == Format::Ascii)
        .color_mode(color_mode)
        .with_mermaid_theme(args.theme);

    let mut text = render_mermaid_ascii(source, &options).map_err(|err| {
        format!(
            "{err}\nthe terminal renderer cannot draw this diagram type; use `--format svg` or `--format png` instead"
        )
    })?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

/// Writes `bytes` into a file this call created.
///
/// The file is created exclusively first, so an existing path is never touched. A failure part
/// way through (a full disk, say) removes what was written: a truncated file would otherwise
/// block the retry that `create_new` allows for exactly that reason.
fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|err| {
            if err.kind() == io::ErrorKind::AlreadyExists {
                format!(
                    "`{}` already exists; remove it or choose another path",
                    path.display()
                )
            } else {
                format!("cannot create `{}`: {err}", path.display())
            }
        })?;

    if let Err(err) = write_all_then_flush(&mut file, bytes) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(format!("cannot write `{}`: {err}", path.display()));
    }
    Ok(())
}

/// Writes every byte and flushes, so a short write or a failed flush is reported instead of
/// looking like a finished file.
fn write_all_then_flush(writer: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    writer.write_all(bytes)?;
    writer.flush()
}

fn write_output(output: &Output, bytes: &[u8]) -> Result<(), String> {
    match output {
        Output::Stdout => {
            let mut stdout = std::io::stdout().lock();
            stdout
                .write_all(bytes)
                .and_then(|()| stdout.flush())
                .map_err(|err| format!("cannot write to stdout: {err}"))
        }
        // Written only after a successful render, and never over an existing file.
        Output::Path(path) => write_new_file(path, bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A writer that accepts `ok_bytes` and then fails, like a full disk.
    struct ShortWriter {
        ok_bytes: usize,
        written: usize,
        fail_flush: bool,
    }

    impl ShortWriter {
        fn new(ok_bytes: usize) -> Self {
            Self {
                ok_bytes,
                written: 0,
                fail_flush: false,
            }
        }

        fn failing_flush() -> Self {
            Self {
                ok_bytes: usize::MAX,
                written: 0,
                fail_flush: true,
            }
        }
    }

    impl Write for ShortWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let left = self.ok_bytes.saturating_sub(self.written);
            if left == 0 {
                return Err(io::Error::new(io::ErrorKind::StorageFull, "no space"));
            }
            let take = left.min(buf.len());
            self.written += take;
            Ok(take)
        }

        fn flush(&mut self) -> io::Result<()> {
            if self.fail_flush {
                return Err(io::Error::other("flush failed"));
            }
            Ok(())
        }
    }

    #[test]
    fn a_partial_write_is_an_error() {
        let mut writer = ShortWriter::new(4);
        assert!(write_all_then_flush(&mut writer, b"0123456789").is_err());
    }

    #[test]
    fn a_failed_flush_is_an_error() {
        let mut writer = ShortWriter::failing_flush();
        assert!(write_all_then_flush(&mut writer, b"0123456789").is_err());
    }

    #[test]
    fn a_failed_write_leaves_no_file_behind() {
        let dir = std::env::temp_dir().join(format!("nsh-mermaid-partial-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");

        // A directory as the path makes `create_new` fail before anything is written.
        let blocked = dir.join("blocked");
        std::fs::create_dir_all(&blocked).expect("blocked dir");
        assert!(write_new_file(&blocked, b"data").is_err());
        assert!(blocked.is_dir(), "the directory is untouched");

        // An existing file is never replaced, and a successful retry after removing it works.
        let target = dir.join("out.svg");
        std::fs::write(&target, "keep me").expect("existing file");
        assert!(write_new_file(&target, b"new").is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep me");
        std::fs::remove_file(&target).expect("remove");
        write_new_file(&target, b"new").expect("retry succeeds");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
