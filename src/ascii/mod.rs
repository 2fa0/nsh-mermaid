//! ASCII / Unicode terminal diagram rendering subsystem modeled after `beautiful-mermaid/src/ascii/`.
//!
//! Renders Mermaid diagrams into clean Unicode box-drawing or pure ASCII art with optional
//! 16-color, 256-color, 24-bit TrueColor ANSI, or HTML `<span>` colorization derived from any
//! [`MermaidTheme`] or [`DiagramColors`].
//!
//! Merman's terminal renderer draws flowcharts, state, sequence, class, ER, pie, gantt,
//! mindmap and XY charts; other types report an error rather than a partial drawing.

pub mod ansi;
pub mod canvas;

use merman::ascii::{
    AsciiColorMode, AsciiColorRole, AsciiColorTheme, AsciiRenderOptions as TerminalOptions,
    AsciiRgb,
};
use merman::{AsciiRequest, OperationControl, RenderOutput, RenderRequest};

use crate::engine::renderer;
use crate::error::RenderError;
use crate::preprocess::parse_input;
use crate::theme::{DiagramColors, MermaidTheme, parse_hex_rgb};

pub use ansi::{AsciiTheme, CharRole, ColorMode, diagram_colors_to_ascii_theme};
pub use canvas::{AsciiCanvas, Glyphs};

/// Options controlling ASCII / Unicode terminal rendering, mirroring `beautiful-mermaid`'s
/// `AsciiRenderOptions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsciiRenderOptions {
    /// `true` = pure ASCII (`+`, `-`, `|`, `>`), `false` = Unicode box-drawing (`┌`, `─`, `│`, `►`).
    pub use_ascii: bool,
    /// Horizontal spacing between nodes / columns (default: `5`).
    pub padding_x: usize,
    /// Vertical spacing between layers (default: `3`).
    pub padding_y: usize,
    /// Horizontal padding inside node boxes (default: `1`).
    pub box_border_padding: usize,
    /// Terminal / HTML color mode (default: [`ColorMode::None`]).
    pub color_mode: ColorMode,
    /// Optional explicit ASCII theme palette.
    pub theme: Option<AsciiTheme>,
}

impl Default for AsciiRenderOptions {
    fn default() -> Self {
        Self {
            use_ascii: false,
            padding_x: 5,
            padding_y: 3,
            box_border_padding: 1,
            color_mode: ColorMode::None,
            theme: None,
        }
    }
}

impl AsciiRenderOptions {
    /// Toggles pure ASCII (`+`, `-`, `|`) vs Unicode box-drawing (`┌`, `─`, `│`).
    pub fn use_ascii(mut self, use_ascii: bool) -> Self {
        self.use_ascii = use_ascii;
        self
    }

    /// Sets horizontal spacing between nodes/columns.
    pub fn padding_x(mut self, padding_x: usize) -> Self {
        self.padding_x = padding_x;
        self
    }

    /// Sets vertical spacing between vertical layers.
    pub fn padding_y(mut self, padding_y: usize) -> Self {
        self.padding_y = padding_y;
        self
    }

    /// Sets horizontal padding inside node boxes.
    pub fn box_border_padding(mut self, pad: usize) -> Self {
        self.box_border_padding = pad;
        self
    }

    /// Sets the ANSI / HTML color mode.
    pub fn color_mode(mut self, mode: ColorMode) -> Self {
        self.color_mode = mode;
        self
    }

    /// Derives an [`AsciiTheme`] from any built-in [`MermaidTheme`].
    /// Unresolved [`MermaidTheme::Auto`] defaults to `TokyoNightLight`.
    pub fn with_mermaid_theme(mut self, theme: MermaidTheme) -> Self {
        if let Some(colors) = theme.resolve(false).colors() {
            self.theme = Some(diagram_colors_to_ascii_theme(&colors));
        }
        self
    }

    /// Derives an [`AsciiTheme`] from a custom [`DiagramColors`] palette.
    pub fn with_colors(mut self, colors: &DiagramColors) -> Self {
        self.theme = Some(diagram_colors_to_ascii_theme(colors));
        self
    }

    /// Sets an explicit [`AsciiTheme`].
    pub fn theme(mut self, theme: AsciiTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

/// Renders Mermaid source text into a Unicode or pure-ASCII diagram string.
pub fn render_mermaid_ascii(
    source: &str,
    options: &AsciiRenderOptions,
) -> Result<String, RenderError> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err(RenderError::EmptySource);
    }

    let color_mode = match options.color_mode {
        ColorMode::None => AsciiColorMode::Plain,
        ColorMode::Ansi16 => AsciiColorMode::Ansi16,
        ColorMode::Ansi256 => AsciiColorMode::Ansi256,
        ColorMode::TrueColor => AsciiColorMode::TrueColor,
        ColorMode::Html => AsciiColorMode::Html,
    };
    let mut terminal = if options.use_ascii {
        TerminalOptions::ascii()
    } else {
        TerminalOptions::unicode()
    }
    .with_color_mode(color_mode)
    .with_graph_padding_x(options.padding_x)
    .with_graph_padding_y(options.padding_y)
    .with_node_padding_x(options.box_border_padding)
    .with_sequence_participant_spacing(options.padding_x);
    terminal.sequence_message_spacing = options.padding_y;

    if let Some(theme) = &options.theme {
        let mut palette = AsciiColorTheme::default();
        for (role, hex) in [
            (AsciiColorRole::Text, theme.fg.as_str()),
            (AsciiColorRole::EdgeLabel, theme.fg.as_str()),
            (AsciiColorRole::Title, theme.fg.as_str()),
            (AsciiColorRole::Section, theme.fg.as_str()),
            (AsciiColorRole::NodeBorder, theme.border.as_str()),
            (AsciiColorRole::GroupBorder, theme.corner.as_str()),
            (AsciiColorRole::EdgeLine, theme.line.as_str()),
            (AsciiColorRole::EdgeArrow, theme.arrow.as_str()),
            (AsciiColorRole::Junction, theme.junction.as_str()),
            (AsciiColorRole::SequenceLifeline, theme.line.as_str()),
        ] {
            if let Some((r, g, b)) = parse_hex_rgb(hex) {
                palette = palette.with_role(role, AsciiRgb::new(r, g, b));
            }
        }
        if let Some((r, g, b)) = theme.bg.as_deref().and_then(parse_hex_rgb) {
            palette = palette.with_role(AsciiColorRole::Surface, AsciiRgb::new(r, g, b));
        }
        terminal = terminal.with_color_theme(palette);
    }

    let render = |source: &str| {
        renderer().render(RenderRequest::ascii(
            source,
            OperationControl::new(),
            AsciiRequest {
                options: terminal,
                ..AsciiRequest::default()
            },
        ))
    };
    let input = parse_input(source).ok_or(RenderError::EmptySource)?;
    let output = render(input.first())
        .or_else(|error| {
            // A crash or a layout failure is not something decoding entities can fix.
            if !matches!(
                error,
                merman::RenderError::Parse(_) | merman::RenderError::NoDiagram
            ) {
                return Err(error);
            }
            match input.second() {
                Some(decoded) => render(decoded).map_err(|_| error),
                None => Err(error),
            }
        })
        .map_err(|error| match error {
            merman::RenderError::NoDiagram => RenderError::NoDiagramDetected,
            error => RenderError::Engine(error.to_string()),
        })?;

    match output {
        RenderOutput::Ascii(Some(output)) => {
            let mut text = output.into_text();
            text.truncate(text.trim_end_matches('\n').len());
            Ok(text)
        }
        _ => Err(RenderError::NoDiagramDetected),
    }
}
