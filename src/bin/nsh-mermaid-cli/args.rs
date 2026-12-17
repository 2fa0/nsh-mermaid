//! Argument parsing: the stdin modes, `render` and the help text.
//!
//! One matcher decides both what an argument means and whether it is allowed, so a flag cannot
//! pass validation and then be read as something else (the `--worker=true` bug of 0.3.0).

use std::path::PathBuf;
use std::time::Duration;

use nsh_mermaid::{MermaidTheme, RenderBudget, RenderLimits};

pub fn parse_budget(value: &str) -> Result<RenderBudget, String> {
    match value {
        "default" => Ok(RenderBudget::Default),
        "confirmed" => Ok(RenderBudget::Confirmed),
        "offline" => Ok(RenderBudget::Offline),
        _ => Err(format!(
            "unknown budget `{value}`; use default, confirmed or offline"
        )),
    }
}

pub fn limits(budget: RenderBudget) -> RenderLimits {
    let mut limits = budget.limits();
    limits.timeout = Some(RENDER_TIMEOUT);
    limits
}

/// How long one render may take before the CLI gives up.
///
/// The library default is two seconds, which is right for a view that redraws on every
/// keystroke. A batch command has nothing to keep responsive, and a large diagram on a busy
/// machine can exceed two seconds of layout without being wrong, so the CLI waits longer and
/// still refuses to hang forever.
pub const RENDER_TIMEOUT: Duration = Duration::from_secs(30);

/// The help text for this build.
///
/// PNG flags and examples only appear when the feature that can write PNG is compiled in: the
/// help used to promise a format the binary then rejected. The input is plain Mermaid source,
/// so the help says that instead of claiming `.md` support the CLI never had.
pub fn usage() -> String {
    let png = cfg!(feature = "png");
    let kind = if png {
        "SVG, PNG or terminal"
    } else {
        "SVG or terminal"
    };
    let formats = if png {
        "svg | png | unicode | ascii"
    } else {
        "svg | unicode | ascii"
    };
    let png_options = if png {
        "      --scale <n>          PNG scale factor, finite and positive (default: 1)\n"
    } else {
        ""
    };
    let png_font = if png {
        "      --font-file <path>   PNG only: load an extra font file, repeatable\n"
    } else {
        ""
    };
    let png_example = if png {
        "  nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2 --theme tokyo-night\n"
    } else {
        ""
    };
    let transparent = if png { " (SVG and PNG)" } else { "" };
    format!(
        "nsh-mermaid-cli — Mermaid to {kind} text, without a browser

usage:
  nsh-mermaid-cli                       one JSON request on stdin
  nsh-mermaid-cli --worker              NDJSON requests, one reply per line
  nsh-mermaid-cli render <input|-> [options]
  nsh-mermaid-cli --version | -h

render:
  <input>                  a Mermaid source file (.mmd), or `-` for stdin
  -o, --output <path>      write to a file instead of stdout; never overwrites
      --format <fmt>       {formats} (default: from the -o extension)
{png_options}      --theme <name>       auto, default, dark, forest, neutral, base, or a curated preset
                           such as tokyo-night, github-light, catppuccin-mocha
      --bg <hex>           canvas background color (implies Mono Mode unless --theme is given)
      --fg <hex>           primary text color (same rule as --bg)
      --shiki-theme <path> read a VS Code / Shiki theme JSON file for the palette
      --interactive        SVG only: hover tooltips on native XY charts
      --css-vars           SVG only: emit CSS variables for browser-side theme switching
      --transparent        omit the opaque canvas backdrop{transparent}
      --budget <tier>      default | confirmed | offline (trusted input only)
      --color <mode>       terminal color: plain | auto | ansi16 | ansi256 | truecolor | html
{png_font}  -h, --help               show this help

examples:
  echo '{{\"code\":\"flowchart LR\\nA-->B\"}}' | nsh-mermaid-cli
  nsh-mermaid-cli render diagram.mmd -o diagram.svg
  nsh-mermaid-cli render - --format svg < diagram.mmd > diagram.svg
  nsh-mermaid-cli render diagram.mmd --format unicode
{png_example}
exit codes: 0 success, 1 render or I/O failure, 2 usage error
"
    )
}

/// Which stdin mode the arguments ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdinMode {
    Oneshot,
    Worker,
}

/// What this invocation should do.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Help,
    Version,
    Stdin(StdinMode),
    Render(RenderArgs),
}

/// Where the Mermaid source comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Stdin,
    Path(PathBuf),
}

/// Where the result goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    Stdout,
    Path(PathBuf),
}

/// What `render` writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Svg,
    Png,
    Unicode,
    Ascii,
}

impl Format {
    fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "svg" => Some(Self::Svg),
            "png" => Some(Self::Png),
            "unicode" | "text" => Some(Self::Unicode),
            "ascii" => Some(Self::Ascii),
            _ => None,
        }
    }

    fn from_extension(path: &str) -> Option<Self> {
        let extension = path.rsplit_once('.').map(|(_, extension)| extension)?;
        match extension.to_ascii_lowercase().as_str() {
            "svg" => Some(Self::Svg),
            "png" => Some(Self::Png),
            "txt" | "unicode" => Some(Self::Unicode),
            "ascii" => Some(Self::Ascii),
            _ => None,
        }
    }

    fn is_terminal(self) -> bool {
        matches!(self, Self::Unicode | Self::Ascii)
    }
}

/// ANSI color for the terminal formats; plain unless asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorChoice {
    #[default]
    Plain,
    /// Pick the depth from the terminal (`NO_COLOR`, `COLORTERM`, `TERM`), plain when piped.
    Auto,
    Ansi16,
    Ansi256,
    TrueColor,
    /// HTML `<span>` markup instead of escape codes.
    Html,
}

impl ColorChoice {
    fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "plain" | "none" => Some(Self::Plain),
            "auto" => Some(Self::Auto),
            "ansi16" | "16" => Some(Self::Ansi16),
            "ansi256" | "256" => Some(Self::Ansi256),
            "truecolor" | "true-color" | "24bit" => Some(Self::TrueColor),
            "html" => Some(Self::Html),
            _ => None,
        }
    }
}

/// Everything `render` needs.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderArgs {
    pub input: Input,
    pub output: Output,
    pub format: Format,
    /// Set only when `--scale` was passed; only PNG has a use for it.
    pub scale: Option<f32>,
    pub budget: RenderBudget,
    pub theme: MermaidTheme,
    pub transparent: bool,
    pub color: ColorChoice,
    /// Mono Mode background (`--bg`).
    pub bg: Option<String>,
    /// Mono Mode foreground (`--fg`).
    pub fg: Option<String>,
    /// VS Code / Shiki theme JSON file (`--shiki-theme`).
    pub shiki_theme: Option<PathBuf>,
    /// `--interactive`: hover tooltips on native XY charts.
    pub interactive: bool,
    /// `--css-vars`: emit CSS variables instead of resolved hex.
    pub css_vars: bool,
    pub font_files: Vec<PathBuf>,
}

impl Command {
    /// Parses `args` (without the program name).
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let help_args = match args {
            [command, rest @ ..] if command == "render" => rest,
            _ => args,
        };
        if matches!(help_args, [flag] if flag == "-h" || flag == "--help") {
            return Ok(Self::Help);
        }
        // A version query is the whole command line, not a flag that skips validating the rest:
        // `--bad --version` is still a typo, and `render x -o --version` would silently write no
        // file after exiting successfully.
        if args.len() == 1 && (args[0] == "--version" || args[0] == "-V") {
            return Ok(Self::Version);
        }

        match args.first().map(String::as_str) {
            Some("render") => {
                if has_worker_flag(args) {
                    return Err(format!(
                        "`render` and `--worker` are different modes; pass one\n{}",
                        usage()
                    ));
                }
                parse_render(&args[1..]).map(Self::Render)
            }
            _ => stdin_mode(args).map(Self::Stdin),
        }
    }
}

fn has_worker_flag(args: &[String]) -> bool {
    args.iter()
        .any(|arg| arg == "--worker" || arg.starts_with("--worker="))
}

/// `--worker` is the bare flag or nothing: any other argument is a usage error, reported
/// before stdin is touched.
fn stdin_mode(args: &[String]) -> Result<StdinMode, String> {
    let mut worker = false;
    for arg in args {
        match arg.as_str() {
            "--worker" if !worker => worker = true,
            "--worker" => return Err(format!("`--worker` was passed twice\n{}", usage())),
            other if other.starts_with("--worker=") => {
                return Err(format!(
                    "`{other}` is not a valid flag: worker mode is the bare `--worker`\n{}",
                    usage()
                ));
            }
            other => return Err(format!("unknown argument `{other}`\n{}", usage())),
        }
    }
    Ok(if worker {
        StdinMode::Worker
    } else {
        StdinMode::Oneshot
    })
}

fn parse_render(args: &[String]) -> Result<RenderArgs, String> {
    let mut input: Option<Input> = None;
    let mut output: Option<Output> = None;
    let mut format: Option<Format> = None;
    let mut scale: Option<f32> = None;
    let mut budget = RenderBudget::Default;
    let mut theme: Option<MermaidTheme> = None;
    let mut transparent = false;
    let mut color: Option<ColorChoice> = None;
    let mut bg: Option<String> = None;
    let mut fg: Option<String> = None;
    let mut shiki_theme: Option<PathBuf> = None;
    let mut interactive = false;
    let mut css_vars = false;
    let mut font_files = Vec::new();
    let mut index = 0;

    let value = |index: usize, flag: &str| -> Result<&String, String> {
        let value = args
            .get(index)
            .ok_or_else(|| format!("`{flag}` needs a value\n{}", usage()))?;
        if value.starts_with("--") {
            // `-o --version` used to take `--version` as a path and exit 0 without a file.
            return Err(format!(
                "`{flag}` needs a value, not another option: `{value}`\n{}",
                usage()
            ));
        }
        Ok(value)
    };

    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "-o" | "--output" => {
                index += 1;
                let path = value(index, arg)?;
                if path == "-" {
                    output = Some(Output::Stdout);
                } else {
                    output = Some(Output::Path(PathBuf::from(path)));
                }
            }
            "--format" => {
                index += 1;
                let raw = value(index, arg)?;
                let parsed = Format::from_name(raw).ok_or_else(|| {
                    format!(
                        "unknown format `{raw}`: use {}\n{}",
                        format_list(false),
                        usage()
                    )
                })?;
                format = Some(parsed);
            }
            "--scale" => {
                index += 1;
                let raw = value(index, arg)?;
                let parsed = raw
                    .parse::<f32>()
                    .map_err(|_| format!("`--scale` is not a number: `{raw}`"))?;
                if !parsed.is_finite() || parsed <= 0.0 {
                    return Err("`--scale` must be a finite positive number".to_string());
                }
                scale = Some(parsed);
            }
            "--budget" => {
                index += 1;
                budget = parse_budget(value(index, arg)?)?;
            }
            "--theme" => {
                index += 1;
                let raw = value(index, arg)?;
                let parsed = MermaidTheme::from_name(raw).ok_or_else(|| {
                    format!(
                        "unknown theme `{raw}`; try one of {} or `auto`\n{}",
                        KNOWN_THEMES,
                        usage()
                    )
                })?;
                theme = Some(parsed);
            }
            "--transparent" => transparent = true,
            "--bg" => {
                index += 1;
                bg = Some(parse_hex_argument(value(index, arg)?, "--bg")?);
            }
            "--fg" => {
                index += 1;
                fg = Some(parse_hex_argument(value(index, arg)?, "--fg")?);
            }
            "--shiki-theme" => {
                index += 1;
                shiki_theme = Some(PathBuf::from(value(index, arg)?));
            }
            "--interactive" => interactive = true,
            "--css-vars" => css_vars = true,
            "--color" => {
                index += 1;
                let raw = value(index, arg)?;
                let parsed = ColorChoice::from_name(raw).ok_or_else(|| {
                    format!(
                        "unknown color mode `{raw}`: use plain, auto, ansi16, ansi256, truecolor or html\n{}",
                        usage()
                    )
                })?;
                color = Some(parsed);
            }
            "--font-file" => {
                index += 1;
                font_files.push(PathBuf::from(value(index, arg)?));
            }
            other if other.starts_with('-') && other != "-" => {
                return Err(format!("unknown option `{other}`\n{}", usage()));
            }
            other => {
                if input.is_some() {
                    return Err(format!("unexpected second input `{other}`\n{}", usage()));
                }
                input = Some(if other == "-" {
                    Input::Stdin
                } else {
                    Input::Path(PathBuf::from(other))
                });
            }
        }
        index += 1;
    }

    let input = input.ok_or_else(|| format!("`render` needs an input file or `-`\n{}", usage()))?;

    // The format comes from `--format`, otherwise from the output extension. Writing to stdout
    // has no extension, so it needs `--format`; an explicit format that contradicts the
    // extension is a mistake, not something to guess about.
    let format = match (&output, format) {
        (Some(Output::Path(path)), Some(explicit)) => {
            let extension = Format::from_extension(&path.to_string_lossy());
            if let Some(from_extension) = extension
                && from_extension != explicit
            {
                return Err(format!(
                    "`--format {}` contradicts the output extension of `{}`",
                    format_name(explicit),
                    path.display()
                ));
            }
            explicit
        }
        (Some(Output::Path(path)), None) => Format::from_extension(&path.to_string_lossy())
            .ok_or_else(|| {
                format!(
                    "cannot tell the format from `{}`: pass `--format {}`",
                    path.display(),
                    format_list(true)
                )
            })?,
        (Some(Output::Stdout), Some(explicit)) => explicit,
        (Some(Output::Stdout), None) => {
            return Err(format!(
                "writing to stdout needs `--format {}`\n{}",
                format_list(true),
                usage()
            ));
        }
        (None, Some(explicit)) => explicit,
        (None, None) => {
            return Err(format!(
                "`render` needs `-o <output>` or `--format`\n{}",
                usage()
            ));
        }
    };
    let output = output.unwrap_or(Output::Stdout);

    if format != Format::Png && scale.is_some() {
        return Err(format!(
            "`--scale` only applies to PNG output, not {}",
            format_name(format)
        ));
    }
    if !format.is_terminal() && color.is_some() {
        return Err(format!(
            "`--color` only applies to terminal output (unicode, ascii), not {}",
            format_name(format)
        ));
    }
    if format != Format::Png && !font_files.is_empty() {
        return Err("`--font-file` only applies to PNG output".to_string());
    }
    if interactive && format != Format::Svg {
        return Err(format!(
            "`--interactive` only applies to SVG output, not {}",
            format_name(format)
        ));
    }
    // `resvg` resolves neither `var()` nor `color-mix()`, so a PNG from this mode would have
    // missing fills rather than an error.
    if css_vars && format != Format::Svg {
        return Err(format!(
            "`--css-vars` only applies to SVG output: resvg cannot rasterize {} from CSS variables",
            format_name(format)
        ));
    }
    // CSS variables replace a resolved palette; the built-in Mermaid theme has none, and an
    // empty substitution would look like the flag did nothing.
    let uses_palette = theme.is_some_and(|theme| theme.resolve(false).colors().is_some())
        || bg.is_some()
        || fg.is_some()
        || shiki_theme.is_some();
    if css_vars && !uses_palette {
        return Err(format!(
            "`--css-vars` needs a palette: pass `--theme <preset>`, `--bg`/`--fg` or `--shiki-theme`\n{}",
            usage()
        ));
    }
    // Two palettes would silently overwrite each other; the caller has to pick one.
    if shiki_theme.is_some() && theme.is_some() {
        return Err(format!(
            "`--shiki-theme` and `--theme` are different palettes; pass one\n{}",
            usage()
        ));
    }
    if format == Format::Png && !cfg!(feature = "png") {
        return Err("this build has no PNG support: rebuild with `--features cli,png`".to_string());
    }

    Ok(RenderArgs {
        input,
        output,
        format,
        scale,
        budget,
        theme: theme.unwrap_or(MermaidTheme::Default),
        transparent,
        color: color.unwrap_or_default(),
        bg,
        fg,
        shiki_theme,
        interactive,
        css_vars,
        font_files,
    })
}

/// Accepts `#rrggbb`, `#rgb` or the bare digits: the same colors the theme API takes.
fn parse_hex_argument(raw: &str, flag: &str) -> Result<String, String> {
    let normalized = nsh_mermaid::theme::color::normalize_hex(raw)
        .ok_or_else(|| format!("`{flag}` needs a hex color such as #1a1b26, not `{raw}`"))?;
    Ok(normalized)
}

pub fn format_name(format: Format) -> &'static str {
    match format {
        Format::Svg => "svg",
        Format::Png => "png",
        Format::Unicode => "unicode",
        Format::Ascii => "ascii",
    }
}

/// The formats this build accepts, for error messages. `pipe` selects the `|` spelling.
pub fn format_list(pipe: bool) -> &'static str {
    match (cfg!(feature = "png"), pipe) {
        (true, false) => "svg, png, unicode or ascii",
        (true, true) => "svg|png|unicode|ascii",
        (false, false) => "svg, unicode or ascii",
        (false, true) => "svg|unicode|ascii",
    }
}

/// The theme names `--theme` accepts, for the error message.
const KNOWN_THEMES: &str = "default, dark, forest, neutral, base, zinc-light, zinc-dark, tokyo-night, tokyo-night-storm, tokyo-night-light, catppuccin-mocha, catppuccin-latte, nord, nord-light, dracula, github-light, github-dark, solarized-light, solarized-dark, one-dark";

/// Usage errors: the command line itself is wrong.
pub fn fail_usage(message: &str) -> ! {
    eprintln!("nsh-mermaid-cli: {message}");
    std::process::exit(2);
}

/// Render and I/O failures: the command line was fine, the work was not.
pub fn fail_run(message: &str) -> ! {
    eprintln!("nsh-mermaid-cli: {message}");
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Command, String> {
        Command::parse(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn help_does_not_need_a_subcommand() {
        assert_eq!(parse(&["--help"]).unwrap(), Command::Help);
        assert_eq!(parse(&["-h"]).unwrap(), Command::Help);
        assert_eq!(parse(&["render", "--help"]).unwrap(), Command::Help);
        assert_eq!(parse(&["--version"]).unwrap(), Command::Version);
    }

    #[test]
    fn version_is_only_a_version_query_on_its_own() {
        assert_eq!(parse(&["--version"]).unwrap(), Command::Version);
        assert_eq!(parse(&["-V"]).unwrap(), Command::Version);
        for args in [
            vec!["--bad", "--version"],
            vec!["--version", "--bad"],
            vec!["--worker", "--version"],
        ] {
            let error = parse(&args).unwrap_err();
            assert!(
                error.contains("unknown argument") || error.contains("bare"),
                "{args:?}: {error}"
            );
        }
        // `-o --version` is not a path to write to.
        let error = parse(&["render", "d.mmd", "-o", "--version"]).unwrap_err();
        assert!(error.contains("needs a value"), "{error}");
        let error = parse(&["render", "d.mmd", "--format", "--version"]).unwrap_err();
        assert!(error.contains("needs a value"), "{error}");
    }

    #[test]
    fn a_worker_flag_with_a_value_is_rejected() {
        for arg in ["--worker=true", "--worker="] {
            let error = parse(&[arg]).unwrap_err();
            assert!(error.contains("bare `--worker`"), "{error}");
        }
        assert!(parse(&["--worker", "--worker"]).is_err());
        assert_eq!(
            parse(&["--worker"]).unwrap(),
            Command::Stdin(StdinMode::Worker)
        );
        assert_eq!(parse(&[]).unwrap(), Command::Stdin(StdinMode::Oneshot));
    }

    #[test]
    fn the_format_follows_the_extension_or_an_explicit_flag() {
        let Command::Render(args) = parse(&["render", "diagram.mmd", "-o", "out.svg"]).unwrap()
        else {
            panic!("expected render");
        };
        assert_eq!(args.format, Format::Svg);

        let Command::Render(args) = parse(&["render", "-", "--format", "unicode"]).unwrap() else {
            panic!("expected render");
        };
        assert_eq!(args.format, Format::Unicode);
        assert_eq!(args.input, Input::Stdin);
        assert_eq!(args.output, Output::Stdout);

        // A contradiction is an error rather than a silent choice.
        assert!(parse(&["render", "d.mmd", "-o", "out.png", "--format", "svg"]).is_err());
        // Writing to stdout needs a format.
        assert!(parse(&["render", "d.mmd"]).is_err());
        // An unknown extension needs a format too.
        assert!(parse(&["render", "d.mmd", "-o", "out.bin"]).is_err());
    }

    #[test]
    fn flags_are_checked_against_the_format() {
        assert!(parse(&["render", "d.mmd", "-o", "out.svg", "--scale", "2"]).is_err());
        assert!(parse(&["render", "d.mmd", "-o", "out.svg", "--color", "ansi16"]).is_err());
        assert!(parse(&["render", "d.mmd", "-o", "out.svg", "--font-file", "f.ttf"]).is_err());
        assert!(parse(&["render", "d.mmd", "-o", "out.svg", "--theme", "typo"]).is_err());
        let Command::Render(args) = parse(&[
            "render",
            "d.mmd",
            "--format",
            "ascii",
            "--color",
            "truecolor",
        ])
        .unwrap() else {
            panic!("expected render");
        };
        assert_eq!(args.color, ColorChoice::TrueColor);
    }
}
