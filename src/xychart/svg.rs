//! Native XY chart SVG renderer.
//!
//! Visual spec (ported from `beautiful-mermaid/src/xychart/renderer.ts`), with two constraints
//! from this crate's `resvg` baseline:
//!
//! - No axis lines and no tick marks: the labels float, so there is nothing a rasterizer has to
//!   render at a half pixel.
//! - In the default [`SvgColorMode::Resolved`] mode every color is a concrete hex written onto
//!   the element. CSS variables and `color-mix()` only appear in [`SvgColorMode::CssVars`],
//!   which targets browsers.
//!
//! Vertical text uses `dy="0.35em"` instead of `dominant-baseline`, because the latter drifts
//! between platforms once `resvg` picks a different font face.

use std::fmt::Write as _;

use crate::options::SvgColorMode;
use crate::theme::color::monochromatic_series_hexes;
use crate::theme::{DiagramColors, ResolvedPalette, mix_hex};

use super::layout::estimate_text_width;
use super::types::metrics;
use super::types::{
    LegendItem, LinePoint, PositionedBar, PositionedLine, PositionedText, PositionedXYChart, Rect,
    SeriesKind, Typography, escape_xml, format_data_value, format_tip_value, round_coord,
};

/// Default font stack: system faces only, no remote stylesheet (`resvg` cannot fetch one).
pub const DEFAULT_FONT: &str = "Inter, -apple-system, BlinkMacSystemFont, 'PingFang SC', 'Hiragino Sans GB', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif";

const BASELINE_SHIFT: &str = "0.35em";
const LINE_WIDTH: f32 = 2.5;
const DOT_RADIUS: f32 = 5.0;
const BAR_RADIUS: f32 = 8.0;
const ACCENT_FALLBACK: &str = "#3b82f6";
/// Above this many points a line series is dense enough to read without markers.
const SPARSE_POINT_LIMIT: usize = 12;

/// Tooltip box metrics, scaled with the chart's tip font size.
#[derive(Debug, Clone, Copy)]
struct TipMetrics {
    font_size: f32,
    font_weight: u16,
    height: f32,
    pad_x: f32,
    offset_y: f32,
    rx: f32,
    min_y: f32,
    pointer: f32,
    line_h: f32,
    pad_y: f32,
    label_gap: f32,
}

impl TipMetrics {
    const BASE_FONT_SIZE: f32 = 15.0;
    const BASE_FONT_WEIGHT: u16 = 500;

    fn new(font_size: f32) -> Self {
        let scale = if font_size.is_finite() && font_size > 0.0 {
            (font_size / Self::BASE_FONT_SIZE).clamp(0.5, 4.0)
        } else {
            1.0
        };
        let scaled = |value: f32| value * scale;
        Self {
            font_size: Self::BASE_FONT_SIZE * scale,
            font_weight: Self::BASE_FONT_WEIGHT,
            height: scaled(32.0),
            pad_x: scaled(14.0),
            offset_y: scaled(12.0),
            rx: scaled(8.0),
            min_y: scaled(4.0),
            pointer: scaled(6.0),
            line_h: scaled(20.0),
            pad_y: scaled(6.0),
            label_gap: scaled(10.0),
        }
    }
}

/// Everything the SVG renderer needs from the caller.
pub struct SvgChartOptions<'a> {
    pub palette: &'a ResolvedPalette,
    /// Optional explicit enrichment overrides so `CssVars` mode only emits root variables that
    /// were explicitly configured, leaving unset slots to derive via `color-mix()`.
    pub explicit_colors: Option<&'a DiagramColors>,
    pub font: Option<&'a str>,
    pub color_mode: SvgColorMode,
    pub interactive: bool,
}

/// Resolves every chart color once: concrete hex in `Resolved` mode, CSS expressions in
/// `CssVars` mode.
struct Paints {
    css: bool,
    palette: ResolvedPalette,
    series: Vec<String>,
}

impl Paints {
    fn new(options: &SvgChartOptions<'_>, chart: &PositionedXYChart) -> Self {
        let series = monochromatic_series_hexes(
            &options.palette.accent,
            &options.palette.bg,
            chart.max_color_index() + 1,
        );
        Self {
            css: options.color_mode == SvgColorMode::CssVars,
            palette: options.palette.clone(),
            series,
        }
    }

    fn text(&self) -> String {
        if self.css {
            "var(--_text)".to_string()
        } else {
            self.palette.fg.clone()
        }
    }

    fn text_sec(&self) -> String {
        if self.css {
            "var(--_text-sec)".to_string()
        } else {
            self.palette.text_sec.clone()
        }
    }

    fn text_muted(&self) -> String {
        if self.css {
            "var(--_text-muted)".to_string()
        } else {
            self.palette.text_muted.clone()
        }
    }

    fn inner_stroke(&self) -> String {
        if self.css {
            "var(--_inner-stroke)".to_string()
        } else {
            self.palette.inner_stroke.clone()
        }
    }

    fn bg(&self) -> String {
        if self.css {
            "var(--bg)".to_string()
        } else {
            self.palette.bg.clone()
        }
    }

    fn series(&self, index: usize) -> String {
        if self.css {
            return format!("var(--xychart-color-{index})");
        }
        self.series
            .get(index)
            .cloned()
            .unwrap_or_else(|| self.palette.accent.clone())
    }

    fn bar_fill(&self, index: usize) -> String {
        if self.css {
            return format!("color-mix(in srgb, var(--bg) 75%, var(--xychart-color-{index}) 25%)");
        }
        let series = self
            .series
            .get(index)
            .cloned()
            .unwrap_or_else(|| self.palette.accent.clone());
        mix_hex(&series, &self.palette.bg, 0.25)
    }
}

/// Renders a positioned chart into an SVG document.
pub fn render(chart: &PositionedXYChart, options: &SvgChartOptions<'_>) -> String {
    let paints = Paints::new(options, chart);
    let font = options.font.unwrap_or(DEFAULT_FONT);
    let typography = chart.typography;
    let tip = TipMetrics::new(typography.tip_size);
    let mut parts: Vec<String> = Vec::new();

    parts.push(open_tag(chart, options));
    parts.push(style_block(options));

    let plot = chart.plot_area;
    let sparse = chart.max_line_points() > 0 && chart.max_line_points() <= SPARSE_POINT_LIMIT;

    // 1. Dot grid, aligned to the tick spacing so it reads as graph paper rather than noise.
    let x_ticks: Vec<f32> = chart.x_axis.ticks.iter().map(|tick| tick.x).collect();
    let y_values: Vec<f32> = if chart.horizontal {
        chart.y_axis.ticks.iter().map(|tick| tick.y).collect()
    } else {
        chart.grid_lines.iter().map(|line| line.y1).collect()
    };
    let x_base = if x_ticks.len() > 1 {
        (x_ticks[1] - x_ticks[0]).abs()
    } else {
        plot.width / 6.0
    };
    let y_base = if y_values.len() > 1 {
        (y_values[1] - y_values[0]).abs()
    } else {
        plot.height / 6.0
    };
    // Roughly one dot every 20px; the floor keeps a pathological tick spacing from turning the
    // grid into hundreds of thousands of circles.
    let x_gap = (x_base / (x_base / 20.0).round().max(1.0)).max(0.5);
    let y_gap = (y_base / (y_base / 20.0).round().max(1.0)).max(0.5);
    let x_anchor = x_ticks.first().copied().unwrap_or(plot.x);
    let y_anchor = y_values.first().copied().unwrap_or(plot.y);
    let x_start = x_anchor - ((x_anchor - plot.x) / x_gap).ceil() * x_gap;
    let y_start = y_anchor - ((y_anchor - plot.y) / y_gap).ceil() * y_gap;

    if x_gap.is_finite() && y_gap.is_finite() && x_gap > 0.0 && y_gap > 0.0 {
        let mut y = y_start;
        while y <= plot.y + plot.height + 0.5 {
            let mut x = x_start;
            while x <= plot.x + plot.width + 0.5 {
                parts.push(format!(
                    "<circle cx=\"{}\" cy=\"{}\" r=\"1.5\" fill=\"{}\" opacity=\"0.65\"/>",
                    round_coord(x),
                    round_coord(y),
                    paints.inner_stroke()
                ));
                x += x_gap;
            }
            y += y_gap;
        }
    }

    // 2. Bars before lines, so a line series stays readable on top of its bars.
    let mut bar_overlays: Vec<String> = Vec::new();
    for bar in &chart.bars {
        parts.push(bar_element(bar, &paints, chart.horizontal));
        if options.interactive {
            bar_overlays.push(bar_overlay(bar, &paints, &tip));
        }
    }

    // 3. Lines: a soft shadow first, then the crisp stroke.
    for line in &chart.lines {
        if line.points.is_empty() {
            continue;
        }
        let path = smooth_curve_path(&line.points, chart.horizontal, plot);
        let stroke = paints.series(line.color_index);
        parts.push(format!("<path d=\"{path}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"5\" stroke-linecap=\"round\" stroke-linejoin=\"round\" opacity=\"0.12\" transform=\"translate(0,2)\"/>"));
        parts.push(format!("<path d=\"{path}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{LINE_WIDTH}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"));
    }

    // 4. Dots: quiet markers on sparse data, hover targets when interactive.
    //
    // Whether to mark a series is a per-series decision. One long series used to switch markers
    // off for the whole chart, and a single-point series draws no path at all — so `line [1]` next
    // to a 13-point series rendered nothing but a legend entry.
    let mut dot_overlays: Vec<String> = Vec::new();
    if options.interactive {
        let line_legend: Vec<(usize, String)> = chart
            .legend
            .iter()
            .filter(|item| item.kind == SeriesKind::Line)
            .map(|item| (item.color_index, item.label.clone()))
            .collect();
        for column in dot_columns(&chart.lines) {
            dot_overlays.push(dot_overlay(
                &column,
                &paints,
                sparse,
                plot,
                &line_legend,
                &tip,
            ));
        }
    } else {
        for line in &chart.lines {
            if line.points.len() > SPARSE_POINT_LIMIT {
                continue;
            }
            for point in &line.points {
                parts.push(dot_element(point, line.color_index, &paints));
            }
        }
    }

    // 5. Axis labels.
    for tick in chart.x_axis.ticks.iter().chain(chart.y_axis.ticks.iter()) {
        parts.push(format!("<text x=\"{}\" y=\"{}\" text-anchor=\"{}\" font-size=\"{}\" font-weight=\"{}\" dy=\"{BASELINE_SHIFT}\" fill=\"{}\" font-family=\"{}\">{}</text>",
            round_coord(tick.label_x),
            round_coord(tick.label_y),
            tick.anchor.as_str(),
            typography.axis_label_size,
            metrics::AXIS_LABEL_FONT_WEIGHT,
            paints.text_muted(),
            escape_xml(font),
            escape_xml(&tick.label)));
    }

    // 6. Axis titles.
    for axis_title in [&chart.x_axis.title, &chart.y_axis.title]
        .into_iter()
        .flatten()
    {
        parts.push(axis_title_element(axis_title, &paints, font, &typography));
    }

    // 7. Chart title.
    if let Some(title) = &chart.title {
        parts.push(format!("<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"{}\" font-weight=\"{}\" dy=\"{BASELINE_SHIFT}\" fill=\"{}\" font-family=\"{}\">{}</text>",
            round_coord(title.x),
            round_coord(title.y),
            typography.title_size,
            metrics::TITLE_FONT_WEIGHT,
            paints.text(),
            escape_xml(font),
            escape_xml(&title.text)));
    }

    // 8. Legend.
    for item in &chart.legend {
        parts.push(legend_element(item, &paints, font, &typography));
    }

    // 9. Hover overlays last, so a tooltip is never painted under data.
    parts.extend(bar_overlays);
    parts.extend(dot_overlays);

    parts.push("</svg>".to_string());
    parts.join("\n")
}

fn open_tag(chart: &PositionedXYChart, options: &SvgChartOptions<'_>) -> String {
    let mut tag = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\" width=\"{}\" height=\"{}\" data-xychart-colors=\"{}\"",
        round_coord(chart.width),
        round_coord(chart.height),
        round_coord(chart.width),
        round_coord(chart.height),
        chart.max_color_index(),
    );
    let palette = options.palette;
    let css = options.color_mode == SvgColorMode::CssVars;
    // Series colors belong to this chart only. A shared `svg { … }` rule would let the last
    // chart inlined into a page repaint every earlier one.
    let mut style = String::new();
    if css {
        let _ = write!(style, "--bg:{};--fg:{}", palette.bg, palette.fg);
        if let Some(explicit) = options.explicit_colors {
            for (name, present, resolved) in [
                ("--line", explicit.line.is_some(), &palette.line),
                ("--accent", explicit.accent.is_some(), &palette.accent),
                ("--muted", explicit.muted.is_some(), &palette.text_sec),
                ("--surface", explicit.surface.is_some(), &palette.surface),
                ("--border", explicit.border.is_some(), &palette.border),
            ] {
                if present {
                    let _ = write!(style, ";{name}:{resolved}");
                }
            }
        }
        let paints = Paints::new(options, chart);
        for index in 0..=chart.max_color_index() {
            let value = if index == 0 {
                format!("var(--accent, {ACCENT_FALLBACK})")
            } else {
                paints
                    .series
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| palette.accent.clone())
            };
            let _ = write!(style, ";--xychart-color-{index}:{value}");
        }
    }
    if !style.is_empty() {
        let _ = write!(tag, " style=\"{style}\"");
    }
    tag.push('>');
    tag
}

/// The chart's own `<style>`: CSS variables in `CssVars` mode, hover rules when interactive.
///
/// No rule carries a per-chart value — not a color, not a size. Fills and font sizes are
/// presentation attributes on each element, so two charts inlined into the same page cannot
/// restyle each other, and a rasterizer that ignores `<style>` still draws the chart correctly.
fn style_block(options: &SvgChartOptions<'_>) -> String {
    let mut css = String::new();
    if options.color_mode == SvgColorMode::CssVars {
        css.push_str(
            "\n  svg { --_text: var(--fg); --_text-sec: var(--muted, color-mix(in srgb, var(--fg) 60%, var(--bg))); --_text-muted: var(--muted, color-mix(in srgb, var(--fg) 40%, var(--bg))); --_inner-stroke: color-mix(in srgb, var(--fg) 12%, var(--bg)); }",
        );
    }
    if options.interactive {
        css.push_str(
            "\n  .xychart-tip { opacity: 0; pointer-events: none; }
  .xychart-dot-group circle { pointer-events: none; }
  .xychart-bar-group:hover .xychart-tip,
  .xychart-dot-group:hover .xychart-tip { opacity: 1; }",
        );
    }
    format!("<style>{css}\n</style>")
}

fn bar_element(bar: &PositionedBar, paints: &Paints, horizontal: bool) -> String {
    let path = if horizontal {
        rounded_right_bar_path(bar.x, bar.y, bar.width, bar.height, BAR_RADIUS)
    } else {
        rounded_top_bar_path(bar.x, bar.y, bar.width, bar.height, BAR_RADIUS)
    };
    format!(
        "<path d=\"{path}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1.5\"{} />",
        paints.bar_fill(bar.color_index),
        paints.series(bar.color_index),
        data_attrs(bar.value, bar.label.as_deref()),
    )
}

fn dot_element(point: &LinePoint, color_index: usize, paints: &Paints) -> String {
    format!(
        "<circle cx=\"{}\" cy=\"{}\" r=\"{DOT_RADIUS}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"2\"{} />",
        round_coord(point.x),
        round_coord(point.y),
        paints.series(color_index),
        paints.bg(),
        data_attrs(point.value, point.label.as_deref()),
    )
}

fn axis_title_element(
    title: &PositionedText,
    paints: &Paints,
    font: &str,
    typography: &Typography,
) -> String {
    let transform = title
        .rotate
        .map(|angle| {
            format!(
                " transform=\"rotate({angle},{},{})\"",
                round_coord(title.x),
                round_coord(title.y)
            )
        })
        .unwrap_or_default();
    format!(
        "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\"{transform} font-size=\"{}\" font-weight=\"{}\" dy=\"{BASELINE_SHIFT}\" fill=\"{}\" font-family=\"{}\">{}</text>",
        round_coord(title.x),
        round_coord(title.y),
        typography.axis_title_size,
        metrics::AXIS_TITLE_FONT_WEIGHT,
        paints.text_sec(),
        escape_xml(font),
        escape_xml(&title.text),
    )
}

fn legend_element(
    item: &LegendItem,
    paints: &Paints,
    font: &str,
    typography: &Typography,
) -> String {
    let swatch = match item.kind {
        SeriesKind::Bar => format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"3\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1.5\"/>",
            round_coord(item.x),
            round_coord(item.y - typography.legend_swatch_h / 2.0),
            round_coord(typography.legend_swatch_w),
            round_coord(typography.legend_swatch_h),
            paints.bar_fill(item.color_index),
            paints.series(item.color_index),
        ),
        SeriesKind::Line => format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{LINE_WIDTH}\" stroke-linecap=\"round\"/>",
            round_coord(item.x),
            round_coord(item.y),
            round_coord(item.x + typography.legend_swatch_w),
            round_coord(item.y),
            paints.series(item.color_index),
        ),
    };
    format!(
        "{swatch}\n<text x=\"{}\" y=\"{}\" text-anchor=\"start\" font-size=\"{}\" font-weight=\"{}\" dy=\"{BASELINE_SHIFT}\" fill=\"{}\" font-family=\"{}\">{}</text>",
        round_coord(item.x + typography.legend_swatch_w + typography.legend_gap),
        round_coord(item.y),
        typography.legend_size,
        metrics::LEGEND_FONT_WEIGHT,
        paints.text_muted(),
        escape_xml(font),
        escape_xml(&item.label),
    )
}

fn data_attrs(value: f64, label: Option<&str>) -> String {
    // `data-value` is read by scripts, so it round-trips; the tooltip formats for reading.
    let mut attrs = format!(" data-value=\"{}\"", format_data_value(value));
    if let Some(label) = label {
        let _ = write!(attrs, " data-label=\"{}\"", escape_xml(label));
    }
    attrs
}

/// Bar with a rounded top and a flat baseline (vertical charts).
fn rounded_top_bar_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> String {
    let r = round_coord;
    let rr = radius.min(w / 2.0).min(h / 2.0);
    if rr <= 0.0 {
        return format!("M{},{} h{} v{} h{} Z", r(x), r(y), r(w), r(h), r(-w));
    }
    format!(
        "M{},{} Q{},{} {},{} L{},{} Q{},{} {},{} L{},{} L{},{} Z",
        r(x),
        r(y + rr),
        r(x),
        r(y),
        r(x + rr),
        r(y),
        r(x + w - rr),
        r(y),
        r(x + w),
        r(y),
        r(x + w),
        r(y + rr),
        r(x + w),
        r(y + h),
        r(x),
        r(y + h),
    )
}

/// Bar with a rounded right end and a flat baseline (horizontal charts).
fn rounded_right_bar_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> String {
    let r = round_coord;
    let rr = radius.min(w / 2.0).min(h / 2.0);
    if rr <= 0.0 {
        return format!("M{},{} h{} v{} h{} Z", r(x), r(y), r(w), r(h), r(-w));
    }
    format!(
        "M{},{} L{},{} Q{},{} {},{} L{},{} Q{},{} {},{} L{},{} Z",
        r(x),
        r(y),
        r(x + w - rr),
        r(y),
        r(x + w),
        r(y),
        r(x + w),
        r(y + rr),
        r(x + w),
        r(y + h - rr),
        r(x + w),
        r(y + h),
        r(x + w - rr),
        r(y + h),
        r(x),
        r(y + h),
    )
}

/// Natural cubic spline through the points, expressed as cubic Béziers.
///
/// Vertical charts parameterise `y(x)`; horizontal charts parameterise `x(y)` so the category
/// axis is always strictly increasing and the tridiagonal system never divides by zero.
///
/// Control points are clamped into `bounds` on the value axis. A cubic Bézier stays inside the
/// convex hull of its control points, so this is what keeps an overshooting curve out of the
/// title and legend — clamping only the data points let the spline bulge past them.
fn smooth_curve_path(points: &[LinePoint], horizontal: bool, bounds: Rect) -> String {
    if points.is_empty() {
        return String::new();
    }
    if points.len() == 1 {
        return format!("M{},{}", round_coord(points[0].x), round_coord(points[0].y));
    }
    let polyline = || {
        let mut path = format!("M{},{}", round_coord(points[0].x), round_coord(points[0].y));
        for point in &points[1..] {
            let _ = write!(path, " L{},{}", round_coord(point.x), round_coord(point.y));
        }
        path
    };
    if points.len() == 2 {
        return polyline();
    }

    let axis = |point: &LinePoint| -> (f64, f64) {
        if horizontal {
            (f64::from(point.y), f64::from(point.x))
        } else {
            (f64::from(point.x), f64::from(point.y))
        }
    };

    let n = points.len();
    let mut h = Vec::with_capacity(n - 1);
    let mut delta = Vec::with_capacity(n - 1);
    for index in 0..n - 1 {
        let (t0, v0) = axis(&points[index]);
        let (t1, v1) = axis(&points[index + 1]);
        let step = t1 - t0;
        if !step.is_finite() || step <= 1e-9 {
            return polyline();
        }
        h.push(step);
        delta.push((v1 - v0) / step);
    }

    let mut c = vec![0.0f64; n];
    let mut cp = vec![0.0f64; n];
    let mut dp = vec![0.0f64; n];
    for index in 1..n - 1 {
        let diag = 2.0 * (h[index - 1] + h[index]);
        let rhs = 3.0 * (delta[index] - delta[index - 1]);
        if index == 1 {
            if diag.abs() < 1e-9 {
                return polyline();
            }
            cp[index] = h[index] / diag;
            dp[index] = rhs / diag;
        } else {
            let w = diag - h[index - 1] * cp[index - 1];
            if w.abs() < 1e-9 {
                return polyline();
            }
            cp[index] = h[index] / w;
            dp[index] = (rhs - h[index - 1] * dp[index - 1]) / w;
        }
    }
    for index in (1..n - 1).rev() {
        c[index] = dp[index] - cp[index] * c[index + 1];
    }

    let mut slopes = vec![0.0f64; n];
    for index in 0..n - 1 {
        slopes[index] = delta[index] - h[index] * (2.0 * c[index] + c[index + 1]) / 3.0;
    }
    slopes[n - 1] = delta[n - 2] + h[n - 2] * c[n - 2] / 3.0;

    let (value_min, value_max) = if horizontal {
        (bounds.x, bounds.x + bounds.width)
    } else {
        (bounds.y, bounds.y + bounds.height)
    };
    let within = |value: f64| {
        let value = value as f32;
        if value.is_finite() {
            value.clamp(value_min, value_max)
        } else {
            value_min
        }
    };

    let mut path = format!("M{},{}", round_coord(points[0].x), round_coord(points[0].y));
    for index in 0..n - 1 {
        let (t0, v0) = axis(&points[index]);
        let (t1, v1) = axis(&points[index + 1]);
        let segment = h[index] / 3.0;
        let cp1t = t0 + segment;
        let cp1v = f64::from(within(v0 + slopes[index] * segment));
        let cp2t = t1 - segment;
        let cp2v = f64::from(within(v1 - slopes[index + 1] * segment));
        if !(cp1t.is_finite() && cp1v.is_finite() && cp2t.is_finite() && cp2v.is_finite()) {
            return polyline();
        }
        let (cp1x, cp1y, cp2x, cp2y) = if horizontal {
            (cp1v, cp1t, cp2v, cp2t)
        } else {
            (cp1t, cp1v, cp2t, cp2v)
        };
        let _ = write!(
            path,
            " C{},{} {},{} {},{}",
            round_coord(cp1x as f32),
            round_coord(cp1y as f32),
            round_coord(cp2x as f32),
            round_coord(cp2y as f32),
            round_coord(points[index + 1].x),
            round_coord(points[index + 1].y),
        );
    }
    path
}

/// Line points grouped by data index, so one hover target covers every series at that category.
///
/// Grouping used to compare rounded pixel coordinates with a linear scan: on a 600px axis two
/// distinct categories could round to the same column, and every point re-checked every column
/// (quadratic on a 6,100-point chart). The data index is the category, at any density.
fn dot_columns(lines: &[PositionedLine]) -> Vec<Vec<(usize, LinePoint)>> {
    let mut columns: Vec<Vec<(usize, LinePoint)>> = Vec::new();
    for line in lines {
        for (index, point) in line.points.iter().enumerate() {
            if columns.len() <= index {
                columns.resize_with(index + 1, Vec::new);
            }
            columns[index].push((line.color_index, point.clone()));
        }
    }
    columns
        .into_iter()
        .filter(|column| !column.is_empty())
        .collect()
}

fn bar_overlay(bar: &PositionedBar, paints: &Paints, tip: &TipMetrics) -> String {
    let tip_text = format_tip_value(bar.value);
    let title = match bar.label.as_deref() {
        Some(label) => format!("{label}: {tip_text}"),
        None => tip_text.clone(),
    };
    let tooltip = tooltip_above(bar.x + bar.width / 2.0, bar.y, &tip_text, paints, tip);
    format!(
        "<g class=\"xychart-bar-group\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"transparent\"/><title>{}</title>{tooltip}</g>",
        round_coord(bar.x),
        round_coord(bar.y),
        round_coord(bar.width),
        round_coord(bar.height),
        escape_xml(&title),
    )
}

fn dot_overlay(
    entries: &[(usize, LinePoint)],
    paints: &Paints,
    sparse: bool,
    plot: Rect,
    line_legend: &[(usize, String)],
    tip: &TipMetrics,
) -> String {
    let Some((_, first)) = entries.first() else {
        return String::new();
    };
    let cx = first.x;
    let label = first.label.clone().unwrap_or_default();

    let mut group = String::from("<g class=\"xychart-dot-group\">");
    // Only the transparent target captures pointer events. Keep dots and tooltips
    // free to paint outside the plot without extending the hover area.
    let (mut left, mut right, mut top, mut bottom) = (cx, cx, first.y, first.y);
    for (_, point) in entries {
        left = left.min(point.x);
        right = right.max(point.x);
        top = top.min(point.y);
        bottom = bottom.max(point.y);
    }
    let pad = if sparse || entries.len() > 1 {
        DOT_RADIUS * 3.0
    } else {
        DOT_RADIUS
    };
    let x = (left - pad).max(plot.x);
    let y = (top - pad).max(plot.y);
    let width = (right + pad).min(plot.x + plot.width) - x;
    let height = (bottom + pad).min(plot.y + plot.height) - y;
    let _ = write!(
        group,
        r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" fill="transparent"/>"#
    );
    if entries.len() > 1 {
        let tip_cx = (left + right) / 2.0;
        let tip_top = top - DOT_RADIUS;
        let tip_entries: Vec<(String, String)> = entries
            .iter()
            .enumerate()
            .map(|(idx, (color_index, point))| {
                let legend = line_legend
                    .iter()
                    .find(|(legend_color_index, _)| legend_color_index == color_index)
                    .map(|(_, label)| label.clone())
                    .unwrap_or_else(|| format!("Line {}", idx + 1));
                (format_tip_value(point.value), legend)
            })
            .collect();
        let values = tip_entries
            .iter()
            .map(|(text, _)| text.clone())
            .collect::<Vec<_>>()
            .join(" · ");
        let title = if label.is_empty() {
            values
        } else {
            format!("{label}: {values}")
        };
        for (color_index, point) in entries {
            group.push_str(&dot_element(point, *color_index, paints));
        }
        let _ = write!(group, "<title>{}</title>", escape_xml(&title));
        group.push_str(&multi_tooltip_above(
            tip_cx,
            tip_top,
            &label,
            &tip_entries,
            paints,
            tip,
        ));
        group.push_str("</g>");
        return group;
    }

    let (color_index, point) = &entries[0];
    group.push_str(&dot_element(point, *color_index, paints));
    let tip_text = format_tip_value(point.value);
    let title = if label.is_empty() {
        tip_text.clone()
    } else {
        format!("{label}: {tip_text}")
    };
    let _ = write!(group, "<title>{}</title>", escape_xml(&title));
    group.push_str(&tooltip_above(
        cx,
        point.y - DOT_RADIUS,
        &tip_text,
        paints,
        tip,
    ));
    group.push_str("</g>");
    group
}

fn tooltip_above(cx: f32, top_y: f32, text: &str, paints: &Paints, tip: &TipMetrics) -> String {
    let text_width = estimate_text_width(text, tip.font_size);
    let bg_w = text_width + tip.pad_x * 2.0;
    let bg_h = tip.height;
    let tip_y = (top_y - tip.offset_y - bg_h - tip.pointer).max(tip.min_y);
    let bg_x = cx - bg_w / 2.0;
    let pointer_y = tip_y + bg_h;
    let size = tip.pointer;
    format!(
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\" opacity=\"0\" class=\"xychart-tip xychart-tip-bg\"/><polygon points=\"{},{} {},{} {},{}\" fill=\"{}\" opacity=\"0\" class=\"xychart-tip xychart-tip-ptr\"/><text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-size=\"{}\" font-weight=\"{}\" dy=\"{BASELINE_SHIFT}\" fill=\"{}\" opacity=\"0\" class=\"xychart-tip xychart-tip-text\">{}</text>",
        round_coord(bg_x),
        round_coord(tip_y),
        round_coord(bg_w),
        round_coord(bg_h),
        round_coord(tip.rx),
        paints.text(),
        round_coord(cx - size),
        round_coord(pointer_y),
        round_coord(cx + size),
        round_coord(pointer_y),
        round_coord(cx),
        round_coord(pointer_y + size),
        paints.text(),
        round_coord(cx),
        round_coord(tip_y + bg_h / 2.0),
        tip.font_size,
        tip.font_weight,
        paints.bg(),
        escape_xml(text),
    )
}

fn multi_tooltip_above(
    cx: f32,
    top_y: f32,
    label: &str,
    entries: &[(String, String)],
    paints: &Paints,
    tip: &TipMetrics,
) -> String {
    let line_h = tip.line_h;
    let pad_y = tip.pad_y;
    let label_gap = tip.label_gap;
    let heading_w = estimate_text_width(label, tip.font_size);
    let max_row_w = entries
        .iter()
        .map(|(text, legend)| {
            estimate_text_width(legend, tip.font_size)
                + label_gap
                + estimate_text_width(text, tip.font_size)
        })
        .fold(0.0, f32::max);
    let bg_w = heading_w.max(max_row_w) + tip.pad_x * 2.0;
    let bg_h = pad_y * 2.0 + line_h + entries.len() as f32 * line_h;

    let tip_y = (top_y - tip.offset_y - bg_h - tip.pointer).max(tip.min_y);
    let bg_x = cx - bg_w / 2.0;
    let pointer_y = tip_y + bg_h;
    let size = tip.pointer;

    let mut out = format!(
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\" opacity=\"0\" class=\"xychart-tip xychart-tip-bg\"/><polygon points=\"{},{} {},{} {},{}\" fill=\"{}\" opacity=\"0\" class=\"xychart-tip xychart-tip-ptr\"/>",
        round_coord(bg_x),
        round_coord(tip_y),
        round_coord(bg_w),
        round_coord(bg_h),
        round_coord(tip.rx),
        paints.text(),
        round_coord(cx - size),
        round_coord(pointer_y),
        round_coord(cx + size),
        round_coord(pointer_y),
        round_coord(cx),
        round_coord(pointer_y + size),
        paints.text(),
    );
    let mut text_y = tip_y + pad_y + line_h / 2.0;
    let _ = write!(
        out,
        "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-weight=\"600\" font-size=\"{}\" dy=\"{BASELINE_SHIFT}\" fill=\"{}\" class=\"xychart-tip xychart-tip-text\" opacity=\"0\">{}</text>",
        round_coord(cx),
        round_coord(text_y),
        tip.font_size,
        paints.bg(),
        escape_xml(label),
    );
    let row_left = bg_x + tip.pad_x;
    let row_right = bg_x + bg_w - tip.pad_x;
    for (text, legend) in entries {
        text_y += line_h;
        let _ = write!(
            out,
            "<text x=\"{}\" y=\"{}\" text-anchor=\"start\" font-size=\"{}\" font-weight=\"{}\" dy=\"{BASELINE_SHIFT}\" fill=\"{}\" opacity=\"0\" class=\"xychart-tip xychart-tip-text\">{}</text>",
            round_coord(row_left),
            round_coord(text_y),
            tip.font_size,
            tip.font_weight,
            paints.bg(),
            escape_xml(legend),
        );
        let _ = write!(
            out,
            "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" font-size=\"{}\" font-weight=\"{}\" dy=\"{BASELINE_SHIFT}\" fill=\"{}\" opacity=\"0\" class=\"xychart-tip xychart-tip-text\">{}</text>",
            round_coord(row_right),
            round_coord(text_y),
            tip.font_size,
            tip.font_weight,
            paints.bg(),
            escape_xml(text),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DiagramColors;
    use crate::xychart::layout::layout;
    use crate::xychart::parser::{XYParseOutcome, parse};

    fn render_chart(source: &str, mode: SvgColorMode, interactive: bool) -> String {
        let XYParseOutcome::Parsed(chart) = parse(source) else {
            panic!("expected a parse");
        };
        let positioned = layout(&chart);
        let colors = DiagramColors::mono("#18181B", "#FAFAFA");
        let palette = colors.resolve();
        render(
            &positioned,
            &SvgChartOptions {
                palette: &palette,
                explicit_colors: Some(&colors),
                font: None,
                color_mode: mode,
                interactive,
            },
        )
    }

    #[test]
    fn interactive_line_targets_stay_in_plot() {
        for direction in ["", " horizontal"] {
            for extra in ["", "\n line [10, 0, 10]"] {
                let source =
                    format!("xychart-beta{direction}\n y-axis 0 --> 10\n line [10, 20, -5]{extra}");
                let XYParseOutcome::Parsed(chart) = parse(&source) else {
                    panic!()
                };
                let plot = layout(&chart).plot_area;
                let svg = render_chart(&source, SvgColorMode::Resolved, true);
                let groups: Vec<_> = svg
                    .split(r#"<g class="xychart-dot-group">"#)
                    .skip(1)
                    .collect();
                assert_eq!(groups.len(), 3);
                for group in groups {
                    let tag = group.split_once('>').unwrap().0;
                    assert!(tag.starts_with("<rect ") && tag.contains("transparent"));
                    let attr = |key| {
                        crate::svg::extract_attr(tag, key)
                            .unwrap()
                            .parse::<f32>()
                            .unwrap()
                    };
                    assert!(attr("x") >= plot.x && attr("y") >= plot.y);
                    assert!(attr("x") + attr("width") <= plot.x + plot.width + 0.001);
                    assert!(attr("y") + attr("height") <= plot.y + plot.height + 0.001);
                    assert!(group.contains("xychart-tip"));
                }
            }
        }
    }

    #[test]
    fn resolved_output_has_no_css_variables() {
        let svg = render_chart(
            "xychart-beta\n  title \"Sales\"\n  x-axis [Jan, Feb]\n  y-axis 0 --> 100\n  bar [30, 60]\n  line [45, 80]",
            SvgColorMode::Resolved,
            false,
        );
        assert!(svg.starts_with("<svg"));
        assert!(svg.ends_with("</svg>"));
        assert!(!svg.contains("var(--"), "resvg ignores CSS variables");
        assert!(!svg.contains("color-mix("));
        assert!(svg.contains("data-xychart-colors=\"1\""));
        assert!(svg.contains(">Sales<"));
        assert!(svg.contains(">Jan<") && svg.contains(">Feb<"));
        // Two series: one bar fill plus one line stroke, both concrete colors.
        assert!(svg.contains("stroke-width=\"1.5\""));
        assert!(svg.contains("stroke-width=\"2.5\""));
    }

    #[test]
    fn css_var_output_exposes_theme_variables() {
        let svg = render_chart(
            "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]\n  line [2, 3]",
            SvgColorMode::CssVars,
            false,
        );
        assert!(svg.contains("--bg:#18181b"));
        assert!(svg.contains("--fg:#fafafa"));
        assert!(svg.contains("--xychart-color-0:var(--accent"), "{svg}");
        assert!(svg.contains("color-mix(in srgb, var(--bg) 75%"));
        // Series colors are this chart's own root variables, never a shared `svg { … }` rule
        // that would repaint a second chart inlined on the same page.
        assert!(!svg.contains("svg { --xychart-color"), "{svg}");
    }

    #[test]
    fn interactive_mode_adds_hover_overlays_only_when_asked() {
        let source = "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]";
        let plain = render_chart(source, SvgColorMode::Resolved, false);
        assert!(!plain.contains("xychart-bar-group"));
        assert!(!plain.contains("<title>"));

        let interactive = render_chart(source, SvgColorMode::Resolved, true);
        assert!(interactive.contains("xychart-bar-group"));
        assert!(interactive.contains("<title>a: 1</title>"));
        assert!(interactive.contains(".xychart-bar-group:hover .xychart-tip"));
    }

    /// A single-point series draws only a dot: if a long sibling series switched markers off, the
    /// whole series disappeared. Twelve points still mark, thirteen do not, and the short sibling
    /// keeps its marker either way.
    #[test]
    fn a_single_point_series_keeps_its_marker_next_to_a_long_one() {
        for tail in [
            "1,2,3,4,5,6,7,8,9,10,11,12",
            "1,2,3,4,5,6,7,8,9,10,11,12,13",
        ] {
            let source = format!("xychart-beta\n  line [1]\n  line [{tail}]");
            let positioned = match parse(&source) {
                XYParseOutcome::Parsed(chart) => layout(&chart),
                XYParseOutcome::FallbackToMerman => panic!("expected a parse"),
            };
            let colors = DiagramColors::mono("#18181B", "#FAFAFA");
            let palette = colors.resolve();
            let svg = render(
                &positioned,
                &SvgChartOptions {
                    palette: &palette,
                    explicit_colors: Some(&colors),
                    font: None,
                    color_mode: SvgColorMode::Resolved,
                    interactive: false,
                },
            );
            // One marker for the single-point series, plus one per point of the sibling series
            // while that series is still short enough to be marked.
            let markers = svg.matches(&format!("r=\"{DOT_RADIUS}\"")).count();
            let sibling_points = tail.split(',').count();
            let expected = if sibling_points <= SPARSE_POINT_LIMIT {
                sibling_points + 1
            } else {
                1
            };
            assert_eq!(
                markers, expected,
                "markers are decided per series (tail {tail}): {svg}"
            );
        }
    }

    /// Grouping is by data index, so two dense categories never merge and the scan stays linear.
    #[test]
    fn hover_columns_group_by_index_not_by_pixel_coordinate() {
        let geometry = |count: usize, horizontal: bool| -> Vec<PositionedLine> {
            let data: Vec<f64> = (0..count).map(|index| index as f64).collect();
            vec![PositionedLine {
                points: (0..count)
                    .map(|index| LinePoint {
                        x: index as f32,
                        y: if horizontal { index as f32 } else { 0.0 },
                        value: data[index],
                        label: Some(index.to_string()),
                    })
                    .collect(),
                series_index: 0,
                color_index: 0,
            }]
        };

        // 6,100 categories on a 600px axis: adjacent indexes are a tenth of a pixel apart.
        for horizontal in [false, true] {
            let columns = dot_columns(&geometry(6_100, horizontal));
            assert_eq!(columns.len(), 6_100, "every index keeps its own column");
            assert!(columns.iter().all(|column| column.len() == 1));
        }

        // Unequal series still group by position.
        let lines = vec![
            PositionedLine {
                points: vec![
                    LinePoint {
                        x: 0.0,
                        y: 10.0,
                        value: 1.0,
                        label: None,
                    },
                    LinePoint {
                        x: 10.0,
                        y: 20.0,
                        value: 2.0,
                        label: None,
                    },
                ],
                series_index: 0,
                color_index: 0,
            },
            PositionedLine {
                points: vec![LinePoint {
                    x: 0.0,
                    y: 30.0,
                    value: 9.0,
                    label: None,
                }],
                series_index: 1,
                color_index: 1,
            },
        ];
        let columns = dot_columns(&lines);
        assert_eq!(columns.len(), 2);
        assert_eq!(columns[0].len(), 2, "both series share index 0");
        assert_eq!(columns[1].len(), 1);
    }

    /// Two charts with different themes can be inlined into one page; a `<style>` rule carrying a
    /// literal color would paint both, and the later chart would win.
    #[test]
    fn shared_style_rules_carry_no_literal_color() {
        for mode in [SvgColorMode::Resolved, SvgColorMode::CssVars] {
            let svg = render_chart(
                "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]\n  line [2, 3]",
                mode,
                true,
            );
            let style = svg
                .split_once("<style>")
                .and_then(|(_, rest)| rest.split_once("</style>"))
                .map(|(css, _)| css)
                .expect("a style block");
            assert!(
                !style.contains('#'),
                "{mode:?} rules must not pin a color: {style}"
            );
            // Series colors are this chart's own root variables, never a shared rule.
            let open_tag = svg.split_once('>').expect("open tag").0;
            match mode {
                SvgColorMode::CssVars => assert!(
                    open_tag.contains("--xychart-color-0:"),
                    "series colors belong to the root element: {open_tag}"
                ),
                SvgColorMode::Resolved => {
                    assert!(
                        !open_tag.contains("var(--"),
                        "resolved output has no variables"
                    )
                }
            }
        }
    }

    #[test]
    fn smooth_curves_never_go_backwards_in_x() {
        let points: Vec<LinePoint> = [0.0f32, 100.0, 200.0]
            .into_iter()
            .zip([10.0f32, 300.0, 20.0])
            .map(|(x, y)| LinePoint {
                x,
                y,
                value: f64::from(y),
                label: None,
            })
            .collect();
        let bounds = Rect {
            x: 0.0,
            y: 0.0,
            width: 300.0,
            height: 400.0,
        };
        let path = smooth_curve_path(&points, false, bounds);
        assert!(path.starts_with("M0,10"));
        // Control points stay between their endpoints, so the curve cannot hook backwards.
        assert_eq!(path.matches(" C").count(), 2);
    }

    /// Every `x,y` pair in a path, in drawing order (`M` first, then three per `C`).
    fn path_numbers(path: &str) -> Vec<(f32, f32)> {
        path.split([' ', 'M', 'C'])
            .filter(|part| part.contains(','))
            .filter_map(|part| {
                let (x, y) = part.split_once(',')?;
                Some((x.parse().ok()?, y.parse().ok()?))
            })
            .collect()
    }

    /// Sample each cubic segment, which is where an overshoot actually shows up. Checking the
    /// data points alone (as the earlier regression test did) cannot see it.
    fn sampled_curve(path: &str) -> Vec<(f32, f32)> {
        let numbers = path_numbers(path);
        let mut samples = numbers.first().copied().into_iter().collect::<Vec<_>>();
        let mut start = numbers[0];
        for chunk in numbers[1..].chunks(3) {
            if chunk.len() != 3 {
                continue;
            }
            let (c1, c2, end) = (chunk[0], chunk[1], chunk[2]);
            for step in 1..=8 {
                let t = step as f32 / 8.0;
                let u = 1.0 - t;
                let px = u * u * u * start.0
                    + 3.0 * u * u * t * c1.0
                    + 3.0 * u * t * t * c2.0
                    + t * t * t * end.0;
                let py = u * u * u * start.1
                    + 3.0 * u * u * t * c1.1
                    + 3.0 * u * t * t * c2.1
                    + t * t * t * end.1;
                samples.push((px, py));
            }
            start = end;
        }
        samples
    }

    /// The spline used to bulge out of the plot between clamped data points.
    #[test]
    fn a_smooth_curve_never_leaves_the_plot() {
        for horizontal in [false, true] {
            let header = if horizontal {
                "xychart-beta horizontal"
            } else {
                "xychart-beta"
            };
            let source = format!(
                "{header}\n  title \"Title\"\n  y-axis 0 --> 10\n  line [20, 20, -5]\n  bar [1, 2, 3]"
            );
            let positioned = match parse(&source) {
                XYParseOutcome::Parsed(chart) => layout(&chart),
                XYParseOutcome::FallbackToMerman => panic!("expected a parse"),
            };
            let plot = positioned.plot_area;
            let colors = DiagramColors::mono("#18181B", "#FAFAFA");
            let palette = colors.resolve();
            let svg = render(
                &positioned,
                &SvgChartOptions {
                    palette: &palette,
                    explicit_colors: Some(&colors),
                    font: None,
                    color_mode: SvgColorMode::Resolved,
                    interactive: false,
                },
            );

            let mut checked = 0;
            for chunk in svg.split("<path d=\"M").skip(1) {
                let path = chunk.split('"').next().unwrap_or_default();
                if !path.contains(" C") {
                    continue;
                }
                for (x, y) in sampled_curve(path) {
                    let (value, low, high) = if horizontal {
                        (x, plot.x, plot.x + plot.width)
                    } else {
                        (y, plot.y, plot.y + plot.height)
                    };
                    assert!(
                        value >= low - 0.5 && value <= high + 0.5,
                        "the curve leaves the plot at {value} ({horizontal}): {path}"
                    );
                    checked += 1;
                }
            }
            assert!(checked > 0, "a curve was sampled ({horizontal})");
        }
    }
}
