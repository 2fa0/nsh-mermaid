//! File mode: Mermaid source in, a file or stdout out, in one command.

use std::io::{self, Read, Write};
use std::path::Path;

use nsh_mermaid::{
    AsciiRenderOptions, ColorMode, DEFAULT_MAX_SOURCE_BYTES, DiagramColors, MermaidTheme,
    RenderError, RenderOptionOverrides, RenderOptions, SvgColorMode, from_shiki_theme_json,
    render_mermaid, render_mermaid_ascii,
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
        Format::Svg => {
            let diagram =
                render_mermaid(&source, &options(args)?).map_err(|err| render_error(err, args))?;
            return write_output(&args.output, diagram.svg().as_bytes());
        }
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

/// Read cap for a source file or stdin.
///
/// Independent of the render budget, including offline mode.
const MAX_SOURCE_READ_BYTES: usize = DEFAULT_MAX_SOURCE_BYTES * 4;

fn read_source(args: &RenderArgs) -> Result<String, String> {
    match &args.input {
        Input::Stdin => read_limited(std::io::stdin().lock(), "stdin", "cannot read stdin"),
        Input::Path(path) => {
            let name = format!("`{}`", path.display());
            let file =
                std::fs::File::open(path).map_err(|err| format!("cannot read {name}: {err}"))?;
            read_limited(file, &name, &format!("cannot read {name}"))
        }
    }
}

/// Reads at most [`MAX_SOURCE_READ_BYTES`] and reports the two failure modes the old
/// `read_to_string` call folded into one message.
fn read_limited(reader: impl Read, name: &str, read_error: &str) -> Result<String, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_SOURCE_READ_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("{read_error}: {err}"))?;
    if bytes.len() > MAX_SOURCE_READ_BYTES {
        return Err(format!(
            "{name} is larger than the {MAX_SOURCE_READ_BYTES}-byte source read limit"
        ));
    }
    String::from_utf8(bytes).map_err(|err| format!("{read_error}: {err}"))
}

fn options(args: &RenderArgs) -> Result<RenderOptions, String> {
    let colors = diagram_colors(args)?;
    let options = match (&args.shiki_theme, &colors) {
        // A theme file is the whole palette: it replaces the preset (with any --bg/--fg applied).
        (Some(_), Some(colors)) => RenderOptions::with_theme(args.theme).colors(colors.clone()),
        // `--bg` / `--fg` alone means Mono Mode; on top of a preset they only override slots.
        (None, Some(colors)) if args.bg.is_some() || args.fg.is_some() => {
            if args.theme == MermaidTheme::Default {
                RenderOptions::mono(colors.bg.clone(), colors.fg.clone())
            } else {
                RenderOptions::with_theme(args.theme).with_color_overrides(
                    args.bg.clone(),
                    args.fg.clone(),
                    None,
                    None,
                    None,
                    None,
                    None,
                )
            }
        }
        _ => RenderOptions::with_theme(args.theme),
    };
    let mut overrides = RenderOptionOverrides::default();
    overrides.font = args.font.clone();
    overrides.padding = args.padding;
    overrides.node_spacing = args.node_spacing;
    overrides.layer_spacing = args.layer_spacing;
    overrides.layout = Some(args.layout);
    overrides.curve = args.curve;
    overrides.stroke_width = args.stroke_width;
    overrides.border_radius = args.border_radius;
    overrides.font_size = args.font_size;

    Ok(options
        .limits(super::args::limits(args.budget))
        .transparent(args.transparent)
        .interactive(args.interactive)
        .color_mode(if args.css_vars {
            SvgColorMode::CssVars
        } else {
            SvgColorMode::Resolved
        })
        .with_overrides(overrides))
}

/// The palette the command line asked for: a Shiki theme file, or `--bg` / `--fg` overrides.
fn diagram_colors(args: &RenderArgs) -> Result<Option<DiagramColors>, String> {
    if let Some(path) = &args.shiki_theme {
        let json = std::fs::read_to_string(path)
            .map_err(|err| format!("cannot read `{}`: {err}", path.display()))?;
        let mut colors = from_shiki_theme_json(&json).map_err(|err| err.to_string())?;
        if let Some(bg) = &args.bg {
            colors.bg = bg.clone();
        }
        if let Some(fg) = &args.fg {
            colors.fg = fg.clone();
        }
        return Ok(Some(colors));
    }
    if args.bg.is_none() && args.fg.is_none() {
        return Ok(None);
    }
    // Preserve enriched slots (accent/line/border) when tinting a curated preset; only fall back
    // to pure Mono Mode when no preset palette exists.
    let mut base = args
        .theme
        .resolve(false)
        .colors()
        .unwrap_or_else(|| DiagramColors::mono("#FFFFFF", "#27272A"));
    if let Some(bg) = &args.bg {
        base.bg = bg.clone();
    }
    if let Some(fg) = &args.fg {
        base.fg = fg.clone();
    }
    Ok(Some(base))
}

fn render_error(err: RenderError, args: &RenderArgs) -> String {
    let can_raise_limit = match err {
        RenderError::SourceTooLarge { .. } | RenderError::OutputTooLarge { .. } => true,
        RenderError::TooLarge(ref message) => {
            matches!(args.format, Format::Svg | Format::Png)
                || message.contains("Flowchart edge limit exceeded:")
        }
        _ => false,
    };
    if can_raise_limit && args.budget == nsh_mermaid::RenderBudget::Default {
        format!("{err}\nfor larger trusted diagrams, try `--budget confirmed`")
    } else {
        err.to_string()
    }
}

#[cfg(feature = "png")]
fn render_png(args: &RenderArgs, source: &str) -> Result<Vec<u8>, String> {
    use nsh_mermaid::PngOptions;

    let diagram = render_mermaid(source, &options(args)?).map_err(|err| render_error(err, args))?;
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
        ColorChoice::Auto => ColorMode::Auto,
        ColorChoice::Ansi16 => ColorMode::Ansi16,
        ColorChoice::Ansi256 => ColorMode::Ansi256,
        ColorChoice::TrueColor => ColorMode::TrueColor,
        ColorChoice::Html => ColorMode::Html,
    };
    let mut options = AsciiRenderOptions::default()
        .limits(super::args::limits(args.budget))
        .use_ascii(args.format == Format::Ascii)
        .color_mode(color_mode)
        .with_mermaid_theme(args.theme);
    // The same palette the SVG would use, so a terminal chart and its export agree.
    if let Some(colors) = diagram_colors(args)? {
        options = options.with_colors(&colors);
    }

    let mut text = render_mermaid_ascii(source, &options).map_err(|err| match err {
        RenderError::Engine(ref message) if message.starts_with("ASCII rendering does not support diagram type ") => format!(
            "{err}\nthe terminal renderer cannot draw this diagram type; use `--format svg`{} instead",
            if cfg!(feature = "png") { " or `--format png`" } else { "" }
        ),
        _ => render_error(err, args),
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

pub fn write_stdout(bytes: &[u8]) -> Result<(), String> {
    match write_all_then_flush(&mut io::stdout().lock(), bytes) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(err) => Err(format!("cannot write to stdout: {err}")),
    }
}

fn write_output(output: &Output, bytes: &[u8]) -> Result<(), String> {
    match output {
        Output::Stdout => write_stdout(bytes),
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
