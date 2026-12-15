//! Native XY chart pipeline: parser, layout, SVG and terminal renderers.
//!
//! `xychart-beta` is the one Mermaid family where Merman's output and this crate's theme system
//! disagree the most (rainbow series colors, visible axes, no smooth curves). This module
//! renders it directly — bars, lines, a dot grid, a legend and optional CSS-only hover
//! tooltips — and falls back to Merman for any syntax it does not understand, so the native
//! path can only ever add diagrams, never lose one.

pub mod ascii;
pub mod layout;
pub mod parser;
pub mod svg;
pub mod types;

use crate::options::RenderOptions;
use crate::theme::{DiagramColors, ResolvedPalette};

pub use layout::{estimate_text_width, layout, layout_with, metrics, nice_tick_values, nice_ticks};
pub use parser::{XYParseOutcome, parse};
pub use types::{
    AxisTick, LegendItem, LinePoint, PositionedAxis, PositionedBar, PositionedLine, PositionedText,
    PositionedXYChart, Rect, SeriesKind, Typography, XYAxis, XYChart, XYChartSeries,
    format_axis_value, format_data_value, format_tip_value,
};

/// Result of a native XY chart render.
#[derive(Debug, Clone, PartialEq)]
pub enum XychartOutcome<T> {
    /// This renderer produced the output.
    Rendered(T),
    /// Hand the source to the Merman pipeline.
    FallbackToMerman,
}

impl<T> XychartOutcome<T> {
    pub fn rendered(self) -> Option<T> {
        match self {
            Self::Rendered(value) => Some(value),
            Self::FallbackToMerman => None,
        }
    }
}

/// Renders a `xychart` source to SVG, or reports that Merman should take it.
///
/// The caller's `font_size` is resolved into a [`Typography`] and reaches layout, measurement and
/// painting together; the axis labels are therefore drawn at the size their space was reserved for.
pub fn render_xychart_svg(
    source: &str,
    palette: &ResolvedPalette,
    explicit_colors: Option<&DiagramColors>,
    options: &RenderOptions,
) -> XychartOutcome<String> {
    match parser::parse(source) {
        XYParseOutcome::FallbackToMerman => XychartOutcome::FallbackToMerman,
        XYParseOutcome::Parsed(chart) => {
            let typography = options
                .svg_style
                .font_size
                .filter(|size| size.is_finite() && *size > 0.0)
                .map(Typography::scaled)
                .unwrap_or_default();
            let positioned = layout_with(&chart, typography);
            XychartOutcome::Rendered(svg::render(
                &positioned,
                &svg::SvgChartOptions {
                    palette,
                    explicit_colors,
                    font: options.font.as_deref(),
                    color_mode: options.color_mode,
                    interactive: options.interactive,
                },
            ))
        }
    }
}
