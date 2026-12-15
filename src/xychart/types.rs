//! Data model for the native XY chart pipeline: the parsed chart, and the same chart with
//! concrete pixel coordinates for the renderers.

/// Layout constants, in logical points, for the default 14px axis label.
pub mod metrics {
    pub const PLOT_WIDTH: f32 = 600.0;
    pub const PLOT_HEIGHT: f32 = 340.0;
    pub const PADDING: f32 = 22.0;
    pub const TITLE_FONT_SIZE: f32 = 18.0;
    pub const TITLE_FONT_WEIGHT: u16 = 600;
    pub const TITLE_HEIGHT: f32 = 42.0;
    pub const AXIS_LABEL_FONT_SIZE: f32 = 14.0;
    pub const AXIS_LABEL_FONT_WEIGHT: u16 = 400;
    pub const AXIS_TITLE_FONT_SIZE: f32 = 15.0;
    pub const AXIS_TITLE_FONT_WEIGHT: u16 = 500;
    pub const X_LABEL_HEIGHT: f32 = 38.0;
    pub const X_LABEL_OFFSET: f32 = 18.0;
    pub const Y_LABEL_WIDTH: f32 = 58.0;
    pub const Y_LABEL_GAP: f32 = 18.0;
    pub const CATEGORY_MIN_WIDTH: f32 = 40.0;
    pub const AXIS_TITLE_PAD: f32 = 30.0;
    pub const BAR_PAD_RATIO: f32 = 0.2;
    pub const BAR_GROUP_GAP: f32 = 0.0;
    pub const MAX_BAR_WIDTH: f32 = 40.0;
    pub const LEGEND_FONT_SIZE: f32 = 14.0;
    pub const LEGEND_FONT_WEIGHT: u16 = 400;
    pub const LEGEND_HEIGHT: f32 = 28.0;
    pub const LEGEND_SWATCH_W: f32 = 14.0;
    pub const LEGEND_SWATCH_H: f32 = 14.0;
    pub const LEGEND_GAP: f32 = 6.0;
    pub const LEGEND_ITEM_GAP: f32 = 16.0;
    pub const TIP_FONT_SIZE: f32 = 15.0;
}

/// Resolved type sizes and the whitespace derived from them.
///
/// One instance is computed per render and then shared by layout and painting, so the space
/// reserved for a label matches the size it is drawn at. [`Typography::default`] is the
/// historical 14px-axis-label design.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Typography {
    pub title_size: f32,
    pub axis_label_size: f32,
    pub axis_title_size: f32,
    pub legend_size: f32,
    pub tip_size: f32,
    pub padding: f32,
    pub title_height: f32,
    pub x_label_height: f32,
    /// Baseline offset of a category label below the plot.
    pub x_label_offset: f32,
    pub y_label_width: f32,
    /// Gap between a value label and the plot.
    pub label_gap: f32,
    pub axis_title_pad: f32,
    pub legend_height: f32,
    pub legend_swatch_w: f32,
    pub legend_swatch_h: f32,
    pub legend_gap: f32,
    pub legend_item_gap: f32,
    /// Smallest category gutter in a horizontal chart.
    pub category_min_width: f32,
}

impl Default for Typography {
    fn default() -> Self {
        Self::scaled(metrics::AXIS_LABEL_FONT_SIZE)
    }
}

impl Typography {
    /// Scales every size and reserved band from a base axis-label size.
    ///
    /// The scale is clamped so an absurd font size cannot overflow the plot geometry.
    pub fn scaled(base_font_size: f32) -> Self {
        let scale = if base_font_size.is_finite() && base_font_size > 0.0 {
            (base_font_size / metrics::AXIS_LABEL_FONT_SIZE).clamp(0.35, 10.0)
        } else {
            1.0
        };
        let scaled = |value: f32| {
            let scaled = value * scale;
            if scaled.is_finite() { scaled } else { value }
        };
        Self {
            title_size: scaled(metrics::TITLE_FONT_SIZE),
            axis_label_size: scaled(metrics::AXIS_LABEL_FONT_SIZE),
            axis_title_size: scaled(metrics::AXIS_TITLE_FONT_SIZE),
            legend_size: scaled(metrics::LEGEND_FONT_SIZE),
            tip_size: scaled(metrics::TIP_FONT_SIZE),
            padding: scaled(metrics::PADDING),
            title_height: scaled(metrics::TITLE_HEIGHT),
            x_label_height: scaled(metrics::X_LABEL_HEIGHT),
            x_label_offset: scaled(metrics::X_LABEL_OFFSET),
            y_label_width: scaled(metrics::Y_LABEL_WIDTH),
            label_gap: scaled(metrics::Y_LABEL_GAP),
            axis_title_pad: scaled(metrics::AXIS_TITLE_PAD),
            legend_height: scaled(metrics::LEGEND_HEIGHT),
            legend_swatch_w: scaled(metrics::LEGEND_SWATCH_W),
            legend_swatch_h: scaled(metrics::LEGEND_SWATCH_H),
            legend_gap: scaled(metrics::LEGEND_GAP),
            legend_item_gap: scaled(metrics::LEGEND_ITEM_GAP),
            category_min_width: scaled(metrics::CATEGORY_MIN_WIDTH),
        }
    }
}

/// Which mark a series draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeriesKind {
    Bar,
    Line,
}

impl SeriesKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Line => "line",
        }
    }
}

/// One `bar [...]` or `line [...]` series.
#[derive(Debug, Clone, PartialEq)]
pub struct XYChartSeries {
    pub kind: SeriesKind,
    pub data: Vec<f64>,
}

/// Axis configuration: category labels or a numeric range, plus an optional title.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct XYAxis {
    pub title: Option<String>,
    pub categories: Option<Vec<String>>,
    /// Inclusive numeric range `(min, max)`.
    pub range: Option<(f64, f64)>,
}

/// A parsed `xychart` / `xychart-beta` diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct XYChart {
    pub title: Option<String>,
    pub horizontal: bool,
    pub x_axis: XYAxis,
    pub y_axis: XYAxis,
    pub series: Vec<XYChartSeries>,
}

impl XYChart {
    /// Number of data points along the category axis.
    ///
    /// Longest of the explicit category list and the series: a source that lists one label but
    /// three values still has to give each value a column, or the extra bars would be drawn
    /// outside the plot.
    pub fn data_count(&self) -> usize {
        let longest_series = self
            .series
            .iter()
            .map(|series| series.data.len())
            .max()
            .unwrap_or(0);
        match &self.x_axis.categories {
            Some(categories) => categories.len().max(longest_series),
            None => longest_series.max(1),
        }
    }

    /// Labels for the category axis, synthesised from the numeric range when needed.
    pub fn category_labels(&self, count: usize) -> Vec<String> {
        if let Some(categories) = &self.x_axis.categories {
            return categories.clone();
        }
        if let Some((min, max)) = self.x_axis.range {
            let intervals = count.saturating_sub(1).max(1) as f64;
            let span = max - min;
            let step = if span.is_finite() {
                span / intervals
            } else {
                max / intervals - min / intervals
            };
            return (0..count)
                .map(|index| {
                    // Preserve both endpoints even when the full span overflows.
                    let t = index as f64 / intervals;
                    let value = if index == 0 {
                        min
                    } else if index == count - 1 {
                        max
                    } else if span.is_finite() {
                        min + span * t
                    } else {
                        min * (1.0 - t) + max * t
                    };
                    format_axis_value(value, step)
                })
                .collect();
        }
        (1..=count).map(|index| index.to_string()).collect()
    }
}

/// Text anchor for a tick label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAnchor {
    Start,
    Middle,
    End,
}

impl TextAnchor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Middle => "middle",
            Self::End => "end",
        }
    }
}

/// Rectangle in chart-local coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// A positioned title or axis title.
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedText {
    pub text: String,
    pub x: f32,
    pub y: f32,
    /// Rotation in degrees around `(x, y)`.
    pub rotate: Option<f32>,
}

/// One category tick on the axis.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisTick {
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub label_x: f32,
    pub label_y: f32,
    pub anchor: TextAnchor,
}

/// A positioned axis: its ticks, its line and an optional title.
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedAxis {
    pub title: Option<PositionedText>,
    pub ticks: Vec<AxisTick>,
    pub line: [f32; 4],
}

/// One drawn bar.
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedBar {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub value: f64,
    pub label: Option<String>,
    /// Index among bar series (for grouping).
    pub series_index: usize,
    /// Global series index, which picks the color.
    pub color_index: usize,
}

/// One point of a line series.
#[derive(Debug, Clone, PartialEq)]
pub struct LinePoint {
    pub x: f32,
    pub y: f32,
    pub value: f64,
    pub label: Option<String>,
}

/// One drawn line series.
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedLine {
    pub points: Vec<LinePoint>,
    pub series_index: usize,
    pub color_index: usize,
}

/// A dotted grid line (`x1 y1 -> x2 y2`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridLine {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

/// One legend entry.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendItem {
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub kind: SeriesKind,
    pub series_index: usize,
    pub color_index: usize,
}

/// A chart with every element placed in chart-local pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct PositionedXYChart {
    pub width: f32,
    pub height: f32,
    pub horizontal: bool,
    /// Type sizes shared by layout and painting.
    pub typography: Typography,
    pub title: Option<PositionedText>,
    pub x_axis: PositionedAxis,
    pub y_axis: PositionedAxis,
    pub plot_area: Rect,
    pub bars: Vec<PositionedBar>,
    pub lines: Vec<PositionedLine>,
    pub grid_lines: Vec<GridLine>,
    pub legend: Vec<LegendItem>,
}

impl PositionedXYChart {
    /// Highest color index used, or `0` for an empty chart.
    pub fn max_color_index(&self) -> usize {
        self.bars
            .iter()
            .map(|bar| bar.color_index)
            .chain(self.lines.iter().map(|line| line.color_index))
            .max()
            .unwrap_or(0)
    }

    /// Number of points in the longest line series.
    pub fn max_line_points(&self) -> usize {
        self.lines
            .iter()
            .map(|line| line.points.len())
            .max()
            .unwrap_or(0)
    }
}

/// Renders an axis value: integers plainly, decimals up to two places.
///
/// Two places matter for a narrow range (ticks around 7 at 0.05 apart would otherwise all read
/// "7"), and trimming keeps ordinary values short. Prefer [`format_axis_value`] when the tick
/// spacing is known: two places cannot separate ticks 0.0005 apart.
pub fn format_tick_value(value: f64) -> String {
    if value.fract().abs() < 1e-9 {
        return format!("{value:.0}");
    }
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Decimal places needed to write `step` exactly, capped at twelve.
///
/// The old `ceil(-log10(step))` read 2.5 as "no decimals" and printed the category axis as
/// 0, 2, 5; it also capped the result at six places, which zeroed every tick of a finer step.
pub fn decimals_for_step(step: f64) -> usize {
    const MAX_DECIMALS: usize = 12;
    if !step.is_finite() || step <= 0.0 {
        return 2;
    }
    let mut decimals = 0;
    let mut scaled = step;
    while decimals < MAX_DECIMALS {
        // A relative tolerance only: `1e-9 * max(scaled, 1.0)` called every step below 1e-9 an
        // integer, so a 1e-10 step was formatted with zero decimals and the whole axis read "1".
        let rounded = scaled.round();
        if (scaled - rounded).abs() <= 1e-9 * scaled.abs() {
            return decimals;
        }
        scaled *= 10.0;
        decimals += 1;
    }
    MAX_DECIMALS
}

/// Renders an axis value with enough precision to distinguish ticks `step` apart.
///
/// Large magnitudes use the shortest round-trip form instead of a fixed number of decimals, so
/// two neighbouring ticks above 1e9 stay distinguishable rather than both reading "1000000000".
pub fn format_axis_value(value: f64, step: f64) -> String {
    if !value.is_finite() {
        return "0".to_owned();
    }
    let magnitude = value.abs();
    if magnitude == 0.0 {
        return "0".to_owned();
    }
    if magnitude >= 1e9 {
        let text = format!("{value}");
        // A 1e308 tick is 309 digits: scientific notation keeps the label, and the plot width
        // it reserves, usable.
        return if text.len() > 24 {
            format!("{value:e}")
        } else {
            text
        };
    }
    // The step sets how many ticks are distinguishable, the value itself how many its own digits
    // need: an axis running 1.5, 3.5, 5.5 has an integer step and still needs one decimal.
    let step_decimals = decimals_for_step(step);
    let decimals = step_decimals.max(decimals_for_fraction(value));
    // A step finer than six decimals, or a value smaller than the printed step, is written as the
    // shortest string that parses back to it: `0.0000005` and `1.0000000001` keep every digit,
    // where a fixed decimal count would collapse the axis onto one number.
    if step_decimals > 6 || magnitude < 0.5 * 10f64.powi(-(decimals as i32)) {
        return shortest_number(value);
    }
    let mut text = format!("{value:.decimals$}");
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    if text == "-0" { "0".to_owned() } else { text }
}

/// Decimal places `value` needs for its own fractional part (`1.5` -> 1, `2` -> 0).
fn decimals_for_fraction(value: f64) -> usize {
    let fraction = value.fract().abs();
    if fraction == 0.0 {
        0
    } else {
        decimals_for_step(fraction)
    }
}

/// Grouped integer text (`1234567` -> `1,234,567`).
fn group_integer(value: f64) -> String {
    let negative = value < 0.0;
    let digits = format!("{:.0}", value.abs());
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if negative {
        grouped.push('-');
    }
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    grouped
}

/// Adds thousands separators to the integer part of a plain decimal string.
fn group_decimal(text: &str) -> String {
    let (integer, fraction) = match text.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (text, None),
    };
    let (sign, digits) = match integer.strip_prefix('-') {
        Some(digits) => ("-", digits),
        None => ("", integer),
    };
    let mut out = String::with_capacity(text.len() + digits.len() / 3 + 1);
    out.push_str(sign);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if let Some(fraction) = fraction.filter(|fraction| !fraction.is_empty()) {
        out.push('.');
        out.push_str(fraction);
    }
    out
}

/// Shortest round-trip form of a finite float, falling back to scientific notation only when the
/// plain spelling would be very long (`1e-30`).
fn shortest_number(value: f64) -> String {
    let text = format!("{value}");
    if text.len() > 24 {
        format!("{value:e}")
    } else {
        text
    }
}

/// Shortest round-trip rendering of a finite float, never wider than a tooltip can hold.
fn shortest_float(value: f64) -> String {
    let text = format!("{value}");
    if text.len() > 20 {
        format!("{value:e}")
    } else {
        text
    }
}

/// Renders a tooltip value: integers grouped by thousands, decimals kept rather than rounded away.
///
/// One decimal below 10 turned `0.001` and `0.003` into the same `0.0`, and rounding above 10
/// dropped the fraction entirely. This keeps the significant digits and stays short.
pub fn format_tip_value(value: f64) -> String {
    if !value.is_finite() {
        return format!("{value}");
    }
    // A fractional test with a 1e-9 tolerance called `1e-10` an integer and printed "0"; only an
    // exact round number is formatted with grouping.
    if value == value.trunc() && value.abs() < 1e15 {
        return group_integer(value);
    }
    let text = shortest_float(value);
    if text.contains(['e', 'E']) {
        // Scientific notation: an exponent is not part of a thousands group.
        return text;
    }
    group_decimal(&text)
}

/// A value string that parses back to exactly the same `f64`, for `data-value`.
///
/// Tooltip text is for reading; this attribute is for scripts, so it must round-trip and must not
/// carry thousands separators.
pub fn format_data_value(value: f64) -> String {
    if !value.is_finite() {
        return format!("{value}");
    }
    // Rust's `Display` for `f64` prints the shortest string that parses back to the same value.
    format!("{value}")
}

/// Escapes `& < > "` for XML text and attribute values.
pub fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            ch => out.push(ch),
        }
    }
    out
}

/// Shortest float rendering used in SVG coordinates: one decimal, trailing zeros dropped.
pub fn round_coord(value: f32) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 1e-4 {
        format!("{rounded:.0}")
    } else {
        let text = format!("{rounded:.1}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}
