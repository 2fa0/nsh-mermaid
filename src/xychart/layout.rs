//! XY chart layout: turns a parsed chart into pixel coordinates.
//!
//! The proportions follow `beautiful-mermaid/src/xychart/layout.ts` (Chart.js-like): a fixed
//! 600×340 plot area, room for the y tick labels, the category labels, the title and the legend.
//!
//! Type sizes come from [`Typography`] so a caller's font size reaches measurement, whitespace
//! and painting at the same time.

use crate::ascii::canvas::char_display_width;

pub use super::types::metrics;

use super::types::{
    AxisTick, GridLine, LegendItem, LinePoint, PositionedAxis, PositionedBar, PositionedLine,
    PositionedText, PositionedXYChart, Rect, SeriesKind, TextAnchor, Typography, XYChart,
    format_axis_value,
};

/// Approximate rendered width of `text` at `font_size`.
///
/// `resvg` needs a number before it draws, and a flat per-character width either clips wide
/// CJK labels or over-reserves for them. Full-width characters count as one em, narrow Latin
/// ones less, which keeps axis labels and legends centred for both.
pub fn estimate_text_width(text: &str, font_size: f32) -> f32 {
    text.chars()
        .map(|ch| {
            if char_display_width(ch) == 2 {
                1.0
            } else {
                match ch {
                    ' ' => 0.28,
                    'i' | 'l' | 'j' | 't' | 'f' | 'r' | 'I' | '.' | ',' | ':' | ';' | '\''
                    | '|' => 0.33,
                    '0'..='9' => 0.56,
                    'a'..='z' => 0.53,
                    'A'..='Z' => 0.66,
                    _ => 0.55,
                }
            }
        })
        .sum::<f32>()
        * font_size
}

/// Lays out a parsed chart for a vertical or horizontal render at the default type sizes.
pub fn layout(chart: &XYChart) -> PositionedXYChart {
    layout_with(chart, Typography::default())
}

/// Lays out a parsed chart with explicit type sizes.
pub fn layout_with(chart: &XYChart, typography: Typography) -> PositionedXYChart {
    if chart.horizontal {
        layout_horizontal(chart, typography)
    } else {
        layout_vertical(chart, typography)
    }
}

fn has_axis_range(chart: &XYChart) -> (f64, f64) {
    chart.y_axis.range.unwrap_or((0.0, 100.0))
}

/// Splits series into `(data, global index)` pairs of one kind.
fn series_of<'a>(
    chart: &'a XYChart,
    kind: SeriesKind,
) -> impl Iterator<Item = (usize, &'a Vec<f64>)> + 'a {
    chart
        .series
        .iter()
        .enumerate()
        .filter(move |(_, series)| series.kind == kind)
        .map(|(index, series)| (index, &series.data))
}

fn layout_vertical(chart: &XYChart, t: Typography) -> PositionedXYChart {
    let has_title = chart.title.is_some();
    let has_x_title = chart.x_axis.title.is_some();
    let has_y_title = chart.y_axis.title.is_some();
    let has_legend = chart.series.len() > 1;

    let (y_min, y_max) = has_axis_range(chart);
    let (y_ticks, y_step) = nice_ticks(y_min, y_max);
    let max_y_label_width = y_ticks
        .iter()
        .map(|value| estimate_text_width(&format_axis_value(*value, y_step), t.axis_label_size))
        .fold(t.y_label_width, f32::max);

    let top = t.padding
        + if has_title { t.title_height } else { 0.0 }
        + if has_legend { t.legend_height } else { 0.0 };
    let bottom = t.padding + t.x_label_height + if has_x_title { t.axis_title_pad } else { 0.0 };
    let left = t.padding
        + max_y_label_width
        + t.label_gap
        + if has_y_title { t.axis_title_pad } else { 0.0 };
    let right = t.padding;

    let plot_w = metrics::PLOT_WIDTH;
    let plot_h = metrics::PLOT_HEIGHT;
    let legend_y = t.padding + if has_title { t.title_height } else { 0.0 } + t.legend_height / 2.0;
    let (legend, total_w) = if has_legend {
        build_legend(chart, left + plot_w + right, legend_y, t)
    } else {
        (Vec::new(), left + plot_w + right)
    };
    let plot_w = total_w - left - right;
    let total_h = top + plot_h + bottom;

    let plot_area = Rect {
        x: left,
        y: top,
        width: plot_w,
        height: plot_h,
    };

    let data_count = chart.data_count().max(1);
    let x_scale = |index: usize| left + (index as f32 + 0.5) * (plot_w / data_count as f32);
    let band_width = plot_w / data_count as f32;
    // Data can exceed an explicit range (`y-axis 0 --> 10` with `bar [20]`). Clamping keeps bars,
    // lines and their hover areas inside the plot instead of painting over the title and legend;
    // the data value itself is untouched, so tooltips and `data-value` stay exact.
    let y_scale = |value: f64| {
        let offset = axis_fraction(value, y_min, y_max) as f32 * plot_h;
        let y = top + plot_h - offset;
        if y.is_finite() {
            y.clamp(top, top + plot_h)
        } else if offset > 0.0 {
            top
        } else {
            top + plot_h
        }
    };

    let category_labels = chart.category_labels(data_count);
    let x_ticks = category_labels
        .iter()
        .enumerate()
        .map(|(index, label)| AxisTick {
            label: label.clone(),
            x: x_scale(index),
            y: top + plot_h,
            label_x: x_scale(index),
            label_y: top + plot_h + t.x_label_offset,
            anchor: TextAnchor::Middle,
        })
        .collect();
    let y_axis_ticks = y_ticks
        .iter()
        .map(|value| AxisTick {
            label: format_axis_value(*value, y_step),
            x: left,
            y: y_scale(*value),
            label_x: left - t.label_gap,
            label_y: y_scale(*value),
            anchor: TextAnchor::End,
        })
        .collect();
    let grid_lines = y_ticks
        .iter()
        .map(|value| GridLine {
            x1: left,
            y1: y_scale(*value),
            x2: left + plot_w,
            y2: y_scale(*value),
        })
        .collect();

    let bars = layout_bars(
        chart,
        &x_scale,
        &y_scale,
        band_width,
        y_min,
        y_max,
        &category_labels,
    );
    let lines = layout_lines(chart, &x_scale, &y_scale, &category_labels);

    let x_axis_line = [left, top + plot_h, left + plot_w, top + plot_h];
    let y_axis_line = [left, top, left, top + plot_h];

    let x_axis = PositionedAxis {
        ticks: x_ticks,
        line: x_axis_line,
        title: chart.x_axis.title.as_ref().map(|text| PositionedText {
            text: text.clone(),
            x: left + plot_w / 2.0,
            y: total_h - t.padding,
            rotate: None,
        }),
    };
    let y_axis = PositionedAxis {
        ticks: y_axis_ticks,
        line: y_axis_line,
        title: chart.y_axis.title.as_ref().map(|text| PositionedText {
            text: text.clone(),
            x: t.padding + 4.0,
            y: top + plot_h / 2.0,
            rotate: Some(-90.0),
        }),
    };

    PositionedXYChart {
        width: total_w,
        height: total_h,
        horizontal: false,
        typography: t,
        title: chart.title.as_ref().map(|text| PositionedText {
            text: text.clone(),
            x: total_w / 2.0,
            y: t.padding + t.title_size,
            rotate: None,
        }),
        x_axis,
        y_axis,
        plot_area,
        bars,
        lines,
        grid_lines,
        legend,
    }
}

fn layout_horizontal(chart: &XYChart, t: Typography) -> PositionedXYChart {
    let has_title = chart.title.is_some();
    let has_x_title = chart.x_axis.title.is_some();
    let has_y_title = chart.y_axis.title.is_some();
    let has_legend = chart.series.len() > 1;

    let (y_min, y_max) = has_axis_range(chart);
    let (value_ticks, value_step) = nice_ticks(y_min, y_max);

    let data_count = chart.data_count().max(1);
    let category_labels = chart.category_labels(data_count);
    let max_cat_label_width = category_labels
        .iter()
        .map(|label| estimate_text_width(label, t.axis_label_size))
        .fold(t.category_min_width, f32::max);
    let max_value_label_width = value_ticks
        .iter()
        .map(|value| estimate_text_width(&format_axis_value(*value, value_step), t.axis_label_size))
        .fold(t.y_label_width, f32::max);

    let top = t.padding
        + if has_title { t.title_height } else { 0.0 }
        + if has_legend { t.legend_height } else { 0.0 };
    let bottom = t.padding + t.x_label_height + if has_y_title { t.axis_title_pad } else { 0.0 };
    let left = t.padding
        + max_cat_label_width
        + t.label_gap
        + if has_x_title { t.axis_title_pad } else { 0.0 };
    let right = t.padding;

    let plot_w = metrics::PLOT_WIDTH.max(max_value_label_width * 2.0);
    let plot_h = metrics::PLOT_HEIGHT;
    let legend_y = t.padding + if has_title { t.title_height } else { 0.0 } + t.legend_height / 2.0;
    let (legend, total_w) = if has_legend {
        build_legend(chart, left + plot_w + right, legend_y, t)
    } else {
        (Vec::new(), left + plot_w + right)
    };
    let plot_w = total_w - left - right;
    let total_h = top + plot_h + bottom;

    let plot_area = Rect {
        x: left,
        y: top,
        width: plot_w,
        height: plot_h,
    };

    // Only a true zero span is degenerate. Treating anything below f64::EPSILON as zero made a
    // 1e-16 range ("0 --> 1e-16") scale to 1.0, and the only non-zero bar got zero height.
    let value_scale = |value: f64| {
        let offset = axis_fraction(value, y_min, y_max) as f32 * plot_w;
        let x = left + offset;
        if x.is_finite() {
            x.clamp(left, left + plot_w)
        } else if offset < 0.0 {
            left
        } else {
            left + plot_w
        }
    };
    let band_height = plot_h / data_count as f32;
    let cat_scale = |index: usize| top + (index as f32 + 0.5) * band_height;

    let x_ticks = value_ticks
        .iter()
        .map(|value| AxisTick {
            label: format_axis_value(*value, value_step),
            x: value_scale(*value),
            y: top + plot_h,
            label_x: value_scale(*value),
            label_y: top + plot_h + t.x_label_offset,
            anchor: TextAnchor::Middle,
        })
        .collect();
    let y_axis_ticks = category_labels
        .iter()
        .enumerate()
        .map(|(index, label)| AxisTick {
            label: label.clone(),
            x: left,
            y: cat_scale(index),
            label_x: left - t.label_gap,
            label_y: cat_scale(index),
            anchor: TextAnchor::End,
        })
        .collect();
    let grid_lines = value_ticks
        .iter()
        .map(|value| GridLine {
            x1: value_scale(*value),
            y1: top,
            x2: value_scale(*value),
            y2: top + plot_h,
        })
        .collect();

    let bars = layout_bars_horizontal(
        chart,
        &cat_scale,
        &value_scale,
        band_height,
        y_min,
        y_max,
        &category_labels,
    );
    let lines = layout_lines_horizontal(chart, &cat_scale, &value_scale, &category_labels);

    let x_axis_line = [left, top + plot_h, left + plot_w, top + plot_h];
    let y_axis_line = [left, top, left, top + plot_h];

    // Rotated charts swap the reading order: values sit at the bottom, categories on the left.
    let x_axis = PositionedAxis {
        ticks: x_ticks,
        line: x_axis_line,
        title: chart.y_axis.title.as_ref().map(|text| PositionedText {
            text: text.clone(),
            x: left + plot_w / 2.0,
            y: total_h - t.padding,
            rotate: None,
        }),
    };
    let y_axis = PositionedAxis {
        ticks: y_axis_ticks,
        line: y_axis_line,
        title: chart.x_axis.title.as_ref().map(|text| PositionedText {
            text: text.clone(),
            x: t.padding + 4.0,
            y: top + plot_h / 2.0,
            rotate: Some(-90.0),
        }),
    };

    PositionedXYChart {
        width: total_w,
        height: total_h,
        horizontal: true,
        typography: t,
        title: chart.title.as_ref().map(|text| PositionedText {
            text: text.clone(),
            x: total_w / 2.0,
            y: t.padding + t.title_size,
            rotate: None,
        }),
        x_axis,
        y_axis,
        plot_area,
        bars,
        lines,
        grid_lines,
        legend,
    }
}

/// The value a bar grows from: zero when the range contains it, otherwise the nearer bound.
///
/// An all-negative range (`-21 .. -9`) has no zero inside the plot, so the historical
/// `y_min.max(0.0)` baseline sat above the plot's top edge and drew bars over the title.
pub(crate) fn bar_baseline(min: f64, max: f64) -> f64 {
    if min.is_finite() && max.is_finite() && min <= max {
        0.0f64.clamp(min, max)
    } else {
        min
    }
}

/// Where `value` sits between `min` and `max`, as a fraction of the axis, without overflowing.
///
/// Clip before dividing. Only halve overflowing spans, since halving subnormal
/// values can collapse a nonzero axis to a point.
pub(crate) fn axis_fraction(value: f64, min: f64, max: f64) -> f64 {
    if !min.is_finite() || !max.is_finite() || !value.is_finite() || max <= min || value <= min {
        return 0.0;
    }
    if value >= max {
        return 1.0;
    }
    let span = max - min;
    if span.is_finite() {
        (value - min) / span
    } else {
        (value / 2.0 - min / 2.0) / (max / 2.0 - min / 2.0)
    }
}

/// Bar geometry for a vertical chart: bars grow up/down from the zero baseline.
#[allow(clippy::too_many_arguments)]
fn layout_bars(
    chart: &XYChart,
    x_scale: &dyn Fn(usize) -> f32,
    y_scale: &dyn Fn(f64) -> f32,
    band_width: f32,
    y_min: f64,
    y_max: f64,
    labels: &[String],
) -> Vec<PositionedBar> {
    let bar_series: Vec<(usize, &Vec<f64>)> = series_of(chart, SeriesKind::Bar).collect();
    let bar_count = bar_series.len();
    if bar_count == 0 {
        return Vec::new();
    }

    let usable = band_width * (1.0 - metrics::BAR_PAD_RATIO);
    let raw_bar_width = if bar_count > 1 {
        (usable - (bar_count as f32 - 1.0) * metrics::BAR_GROUP_GAP) / bar_count as f32
    } else {
        usable
    };
    let single_bar_width = raw_bar_width.clamp(0.0, metrics::MAX_BAR_WIDTH);
    let group_width = single_bar_width * bar_count as f32
        + if bar_count > 1 {
            metrics::BAR_GROUP_GAP * (bar_count as f32 - 1.0)
        } else {
            0.0
        };

    let base_y = y_scale(bar_baseline(y_min, y_max));
    let mut bars = Vec::new();
    for (bar_index, (color_index, data)) in bar_series.iter().enumerate() {
        for (index, value) in data.iter().enumerate() {
            let center_x = x_scale(index);
            let group_left = center_x - group_width / 2.0;
            let x = group_left + bar_index as f32 * (single_bar_width + metrics::BAR_GROUP_GAP);
            let value_y = y_scale(*value);
            bars.push(PositionedBar {
                x,
                y: value_y.min(base_y),
                width: single_bar_width,
                height: (base_y - value_y).abs(),
                value: *value,
                label: labels.get(index).cloned(),
                series_index: bar_index,
                color_index: *color_index,
            });
        }
    }
    bars
}

/// Bar geometry for a horizontal chart: bars grow right/left from the zero baseline.
#[allow(clippy::too_many_arguments)]
fn layout_bars_horizontal(
    chart: &XYChart,
    cat_scale: &dyn Fn(usize) -> f32,
    value_scale: &dyn Fn(f64) -> f32,
    band_height: f32,
    y_min: f64,
    y_max: f64,
    labels: &[String],
) -> Vec<PositionedBar> {
    let bar_series: Vec<(usize, &Vec<f64>)> = series_of(chart, SeriesKind::Bar).collect();
    let bar_count = bar_series.len();
    if bar_count == 0 {
        return Vec::new();
    }

    let usable = band_height * (1.0 - metrics::BAR_PAD_RATIO);
    let raw_bar_height = if bar_count > 1 {
        (usable - (bar_count as f32 - 1.0) * metrics::BAR_GROUP_GAP) / bar_count as f32
    } else {
        usable
    };
    let single_bar_height = raw_bar_height.clamp(0.0, metrics::MAX_BAR_WIDTH);
    let group_height = single_bar_height * bar_count as f32
        + if bar_count > 1 {
            metrics::BAR_GROUP_GAP * (bar_count as f32 - 1.0)
        } else {
            0.0
        };

    let base_x = value_scale(bar_baseline(y_min, y_max));
    let mut bars = Vec::new();
    for (bar_index, (color_index, data)) in bar_series.iter().enumerate() {
        for (index, value) in data.iter().enumerate() {
            let center_y = cat_scale(index);
            let group_top = center_y - group_height / 2.0;
            let y = group_top + bar_index as f32 * (single_bar_height + metrics::BAR_GROUP_GAP);
            let value_x = value_scale(*value);
            bars.push(PositionedBar {
                x: base_x.min(value_x),
                y,
                width: (value_x - base_x).abs(),
                height: single_bar_height,
                value: *value,
                label: labels.get(index).cloned(),
                series_index: bar_index,
                color_index: *color_index,
            });
        }
    }
    bars
}

fn layout_lines(
    chart: &XYChart,
    x_scale: &dyn Fn(usize) -> f32,
    y_scale: &dyn Fn(f64) -> f32,
    labels: &[String],
) -> Vec<PositionedLine> {
    let mut lines = Vec::new();
    for (line_index, (color_index, data)) in series_of(chart, SeriesKind::Line).enumerate() {
        lines.push(PositionedLine {
            points: data
                .iter()
                .enumerate()
                .map(|(index, value)| LinePoint {
                    x: x_scale(index),
                    y: y_scale(*value),
                    value: *value,
                    label: labels.get(index).cloned(),
                })
                .collect(),
            series_index: line_index,
            color_index,
        });
    }
    lines
}

fn layout_lines_horizontal(
    chart: &XYChart,
    cat_scale: &dyn Fn(usize) -> f32,
    value_scale: &dyn Fn(f64) -> f32,
    labels: &[String],
) -> Vec<PositionedLine> {
    let mut lines = Vec::new();
    for (line_index, (color_index, data)) in series_of(chart, SeriesKind::Line).enumerate() {
        lines.push(PositionedLine {
            points: data
                .iter()
                .enumerate()
                .map(|(index, value)| LinePoint {
                    x: value_scale(*value),
                    y: cat_scale(index),
                    value: *value,
                    label: labels.get(index).cloned(),
                })
                .collect(),
            series_index: line_index,
            color_index,
        });
    }
    lines
}

/// "Nice" tick values across `[min, max]`, with at most about six intervals.
pub fn nice_tick_values(min: f64, max: f64) -> Vec<f64> {
    nice_ticks(min, max).0
}

/// Tick values plus the interval between them, which sets the label precision.
///
/// The loop is bounded three ways, because a step can be positive yet smaller than the float
/// resolution at this magnitude: at `1e16` adding `0.5` changes nothing, and an unbounded loop
/// would append the same tick until the allocation failed.
pub fn nice_ticks(min: f64, max: f64) -> (Vec<f64>, f64) {
    /// Far above the six intervals the algorithm aims for, and below any pathological count.
    const MAX_TICKS: usize = 64;

    if !min.is_finite() || !max.is_finite() {
        return (vec![0.0], 1.0);
    }
    let range = max - min;
    if range <= 0.0 {
        return (vec![min], 1.0);
    }
    let raw_interval = if range.is_finite() {
        range / 6.0
    } else {
        max / 6.0 - min / 6.0
    };
    if raw_interval == 0.0 {
        return (vec![min, max], range);
    }
    let magnitude = 10f64.powf(raw_interval.log10().floor());
    let residual = raw_interval / magnitude;
    let nice_interval = if residual <= 1.5 {
        magnitude
    } else if residual <= 3.0 {
        2.0 * magnitude
    } else if residual <= 7.0 {
        5.0 * magnitude
    } else {
        10.0 * magnitude
    };
    if !nice_interval.is_finite() || nice_interval <= 0.0 {
        return (vec![min, max], range);
    }

    let start = (min / nice_interval).ceil() * nice_interval;
    if !start.is_finite() {
        return (vec![min], nice_interval);
    }
    let limit = max + nice_interval * 0.001;
    let mut ticks = Vec::new();
    let mut value = start;
    // `false` while the step still advances the value at this magnitude.
    let mut stalled = false;
    while value <= limit && ticks.len() < MAX_TICKS {
        // Two raw values can round to the same cleaned tick; keeping only a strict increase makes
        // the label list readable and the "strictly increasing" guarantee hold.
        let tick = clean_tick(value, nice_interval);
        if ticks.last().is_none_or(|last| tick > *last) {
            ticks.push(tick);
        }
        let next = start + ticks.len() as f64 * nice_interval;
        if !next.is_finite() || next <= value {
            stalled = true;
            break;
        }
        value = next;
    }
    if ticks.is_empty() {
        ticks.push(min);
    }
    // A stalled loop stops at the first tick; add the far end so the axis still spans the range.
    if stalled {
        let endpoint = max;
        if ticks.last().is_none_or(|last| endpoint > *last) {
            ticks.push(endpoint);
        }
    }
    (ticks, nice_interval)
}

/// Nice intervals are 1, 2 or 5 times a power of ten. Round only to that grid's
/// decimal precision, and keep the raw tick if rounding would move it appreciably.
fn clean_tick(value: f64, step: f64) -> f64 {
    let decimals = (-step.log10().floor()) as usize;
    let rounded = format!("{value:.decimals$}")
        .parse::<f64>()
        .unwrap_or(value);
    if (rounded - value).abs() <= step * 0.001 {
        rounded
    } else {
        value
    }
}

/// Centred legend row for charts with more than one series.
fn build_legend(chart: &XYChart, min_width: f32, y: f32, t: Typography) -> (Vec<LegendItem>, f32) {
    let mut items = Vec::new();
    let mut bar_index = 0;
    let mut line_index = 0;
    for (color_index, series) in chart.series.iter().enumerate() {
        let (label, series_index) = match series.kind {
            SeriesKind::Bar => {
                bar_index += 1;
                (format!("Bar {bar_index}"), bar_index - 1)
            }
            SeriesKind::Line => {
                line_index += 1;
                (format!("Line {line_index}"), line_index - 1)
            }
        };
        items.push(LegendItem {
            label,
            x: 0.0,
            y,
            kind: series.kind,
            series_index,
            color_index,
        });
    }

    let widths: Vec<f32> = items
        .iter()
        .map(|item| {
            t.legend_swatch_w + t.legend_gap + estimate_text_width(&item.label, t.legend_size)
        })
        .collect();
    let total_width =
        widths.iter().sum::<f32>() + (items.len().saturating_sub(1) as f32) * t.legend_item_gap;
    let canvas_width = min_width.max(total_width + 2.0 * t.padding);
    let mut x = ((canvas_width - total_width) / 2.0).max(t.padding);
    for (item, width) in items.iter_mut().zip(widths) {
        item.x = x;
        x += width + t.legend_item_gap;
    }
    (items, canvas_width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xychart::parser::parse;

    fn chart(source: &str) -> XYChart {
        match parse(source) {
            crate::xychart::parser::XYParseOutcome::Parsed(chart) => chart,
            _ => panic!("expected a parse"),
        }
    }

    #[test]
    fn narrow_ranges_keep_distinct_ticks() {
        for (min, max) in [
            (1., 1.000000000001),
            (100000., 100000.00000005),
            (1., 1.0000000005),
        ] {
            let (ticks, step) = nice_ticks(min, max);
            assert_eq!(ticks.len(), 6, "{ticks:?}");
            assert_eq!(ticks.first(), Some(&min));
            assert_eq!(ticks.last(), Some(&max));
            assert!(ticks.windows(2).all(|w| w[1] > w[0]));
            for tick in ticks {
                assert_eq!(format_axis_value(tick, step).parse::<f64>().unwrap(), tick);
            }
        }
    }

    #[test]
    fn nice_ticks_cover_the_range() {
        assert_eq!(
            nice_tick_values(0.0, 100.0),
            vec![0.0, 20.0, 40.0, 60.0, 80.0, 100.0]
        );
        assert_eq!(nice_tick_values(0.0, 0.0), vec![0.0]);
        let ticks = nice_tick_values(-5.0, 5.0);
        assert_eq!(ticks.first(), Some(&-4.0));
        assert_eq!(ticks.last(), Some(&4.0));
    }

    /// The audit's stall case: at 1e16 a 0.5 step cannot advance, so the loop used to spin
    /// appending the same tick. The result must be bounded and strictly increasing.
    #[test]
    fn ticks_stay_bounded_and_strictly_increasing_at_huge_magnitudes() {
        for (min, max) in [
            (1.0e16, 1.0e16 + 2.0),
            (1.0e16, 1.0e16 + 1000.0),
            (-1.0e17, -1.0e17 + 4.0),
        ] {
            let (ticks, step) = nice_ticks(min, max);
            assert!(!ticks.is_empty(), "{min}..{max}");
            assert!(ticks.len() <= 64, "{min}..{max}: {} ticks", ticks.len());
            assert!(step.is_finite() && step > 0.0, "{min}..{max}: step {step}");
            assert!(
                ticks.windows(2).all(|pair| pair[1] > pair[0]),
                "{min}..{max}: {ticks:?}"
            );
            assert!(
                ticks.first().is_some_and(|first| *first >= min - step)
                    && ticks.last().is_some_and(|last| *last <= max + step),
                "{min}..{max}: {ticks:?}"
            );
        }
    }

    #[test]
    fn vertical_layout_places_bars_on_the_zero_baseline() {
        let positioned = layout(&chart(
            "xychart-beta\n  title \"Sales\"\n  x-axis [Q1, Q2]\n  y-axis 0 --> 100\n  bar [25, 75]",
        ));
        assert_eq!(positioned.bars.len(), 2);
        // 25 of 100 sits three quarters of the way down the plot.
        let plot = positioned.plot_area;
        assert!((positioned.bars[0].y - (plot.y + plot.height * 0.75)).abs() < 0.01);
        assert!((positioned.bars[1].y - (plot.y + plot.height * 0.25)).abs() < 0.01);
        assert!(positioned.title.is_some());
        assert!(positioned.legend.is_empty(), "one series needs no legend");
    }

    #[test]
    fn horizontal_layout_maps_categories_to_rows() {
        let positioned = layout(&chart(
            "xychart-beta horizontal\n  x-axis [a, b]\n  y-axis 0 --> 10\n  bar [2, 8]",
        ));
        assert!(positioned.horizontal);
        assert_eq!(positioned.bars.len(), 2);
        assert!(positioned.bars[0].y < positioned.bars[1].y);
        assert!(positioned.bars[0].width < positioned.bars[1].width);
    }

    #[test]
    fn extra_values_still_get_a_column_inside_the_plot() {
        let positioned = layout(&chart(
            "xychart-beta\n  x-axis [a]\n  y-axis 0 --> 3\n  bar [1, 2, 3]",
        ));
        let plot = positioned.plot_area;
        assert_eq!(positioned.bars.len(), 3);
        for bar in &positioned.bars {
            assert!(bar.x >= plot.x - 1.0, "bar left {}", bar.x);
            assert!(
                bar.x + bar.width <= plot.x + plot.width + 1.0,
                "bar right {}",
                bar.x + bar.width
            );
        }
    }

    #[test]
    fn wide_legends_fit_both_orientations() {
        let mut chart = chart(&format!(
            "xychart-beta\n x-axis [a, b]\n{}",
            " bar [2, 8]\n".repeat(20)
        ));
        for horizontal in [false, true] {
            chart.horizontal = horizontal;
            let p = layout(&chart);
            let t = p.typography;
            assert_eq!(p.legend.len(), 20);
            for item in p.legend {
                assert!(item.x >= t.padding);
                assert!(
                    item.x
                        + t.legend_swatch_w
                        + t.legend_gap
                        + estimate_text_width(&item.label, t.legend_size)
                        <= p.width - t.padding + 0.01
                );
            }
        }
    }

    #[test]
    fn multiple_series_are_grouped_and_legended() {
        let positioned = layout(&chart(
            "xychart-beta\n  x-axis [a, b]\n  y-axis 0 --> 10\n  bar [2, 8]\n  line [4, 6]",
        ));
        assert_eq!(positioned.bars.len(), 2);
        assert_eq!(positioned.lines.len(), 1);
        assert_eq!(positioned.legend.len(), 2);
        assert_eq!(positioned.lines[0].color_index, 1);
    }

    /// An all-negative range has no zero inside the plot; bars must still start inside it.
    #[test]
    fn negative_only_bars_stay_inside_the_plot_in_both_orientations() {
        let vertical = layout(&chart("xychart-beta\n  x-axis [a, b]\n  bar [-20, -10]"));
        let plot = vertical.plot_area;
        for bar in &vertical.bars {
            assert!(bar.y >= plot.y - 0.01, "bar top {} above {}", bar.y, plot.y);
            assert!(
                bar.y + bar.height <= plot.y + plot.height + 0.01,
                "bar bottom {} below the plot",
                bar.y + bar.height
            );
        }

        let horizontal = layout(&chart(
            "xychart-beta horizontal\n  x-axis [a, b]\n  bar [-20, -10]",
        ));
        let plot = horizontal.plot_area;
        for bar in &horizontal.bars {
            assert!(bar.x >= plot.x - 0.01, "bar left {} outside", bar.x);
            assert!(
                bar.x + bar.width <= plot.x + plot.width + 0.01,
                "bar right {} outside",
                bar.x + bar.width
            );
        }
    }

    /// A given font size must reach measurement, reserved space and the reported sizes.
    #[test]
    fn typography_scales_measurement_and_whitespace_together() {
        let source = "xychart-beta\n  title \"Test\"\n  x-axis [A, B]\n  y-axis \"Value\" 0 --> 10\n  bar [2, 3]";
        let default = layout(&chart(source));
        let large = layout_with(&chart(source), Typography::scaled(42.0));

        assert_eq!(default.typography.axis_label_size, 14.0);
        assert_eq!(large.typography.axis_label_size, 42.0);
        assert_eq!(large.typography.title_size, 54.0);
        assert!(
            large.width > default.width,
            "wider labels need a wider canvas: {} vs {}",
            large.width,
            default.width
        );
        assert!(large.height > default.height);
        // The title baseline follows the title size instead of the old fixed offset.
        assert_eq!(
            large.title.as_ref().unwrap().y,
            large.typography.padding + 54.0
        );
        // Category labels sit further below the plot as the label band grows.
        assert!(
            large.x_axis.ticks[0].label_y > default.x_axis.ticks[0].label_y,
            "label rows must move with the font size"
        );
    }

    /// A 2.5 step used to print 2.5 as "2": the decimal count came from the step's magnitude.
    #[test]
    fn a_half_step_keeps_its_digit_on_both_axes() {
        let positioned = layout(&chart(
            "xychart-beta\n  x-axis 0 --> 5\n  y-axis 0 --> 10\n  bar [1, 2, 3]",
        ));
        let labels: Vec<&str> = positioned
            .x_axis
            .ticks
            .iter()
            .map(|tick| tick.label.as_str())
            .collect();
        assert_eq!(labels, ["0", "2.5", "5"]);
        // The tooltip title comes from the same label, so it reads `2.5: 2`.
        assert_eq!(positioned.bars[1].label.as_deref(), Some("2.5"));

        // A decimal start with an integer step still needs the decimal.
        let decimal_start = layout(&chart(
            "xychart-beta\n  x-axis 1.5 --> 5.5\n  bar [1, 2, 3]",
        ));
        let labels: Vec<&str> = decimal_start
            .x_axis
            .ticks
            .iter()
            .map(|tick| tick.label.as_str())
            .collect();
        assert_eq!(labels, ["1.5", "3.5", "5.5"]);
    }

    /// A step below 1e-6 kept only six decimals, so every tick of a 0..5e-7 axis read "0".
    #[test]
    fn very_small_steps_keep_their_digits() {
        let positioned = layout(&chart(
            "xychart-beta\n  x-axis [a, b]\n  y-axis 0 --> 0.0000005\n  bar [1e-10, 2e-10]",
        ));
        let labels: Vec<&str> = positioned
            .y_axis
            .ticks
            .iter()
            .map(|tick| tick.label.as_str())
            .collect();
        let values: Vec<f64> = labels
            .iter()
            .map(|label| label.parse::<f64>().expect("every tick parses back"))
            .collect();
        assert!(
            values.iter().any(|value| (value - 5e-7).abs() < 1e-18),
            "the last tick is 5e-7: {labels:?}"
        );
        let unique: std::collections::HashSet<u64> =
            values.iter().map(|value| value.to_bits()).collect();
        assert_eq!(
            unique.len(),
            values.len(),
            "ticks stay distinct: {labels:?}"
        );
    }

    /// The audit's non-zero start: `1 --> 1.0000000005` printed six identical `1`s, because a
    /// 1e-9 absolute tolerance treated the step as an integer.
    #[test]
    fn a_tiny_step_at_a_non_zero_start_keeps_its_digits() {
        let positioned = layout(&chart(
            "xychart-beta\n  x-axis [a, b]\n  y-axis 1 --> 1.0000000005\n  line [1, 1.0000000005]",
        ));
        let labels: Vec<&str> = positioned
            .y_axis
            .ticks
            .iter()
            .map(|tick| tick.label.as_str())
            .collect();
        let values: Vec<f64> = labels
            .iter()
            .map(|label| label.parse::<f64>().expect("every tick parses back"))
            .collect();
        assert!(values.len() >= 4, "{labels:?}");
        let unique: std::collections::HashSet<u64> =
            values.iter().map(|value| value.to_bits()).collect();
        assert_eq!(unique.len(), values.len(), "labels collapse: {labels:?}");
        assert!(
            values
                .iter()
                .any(|value| (value - 1.0000000005).abs() < 1e-18),
            "the range end is present: {labels:?}"
        );

        // The same for a numeric category axis with three points.
        let categories = layout(&chart(
            "xychart-beta\n  x-axis 1 --> 1.0000000005\n  bar [1, 2, 3]",
        ));
        let labels: Vec<&str> = categories
            .x_axis
            .ticks
            .iter()
            .map(|tick| tick.label.as_str())
            .collect();
        let values: Vec<f64> = labels
            .iter()
            .map(|label| label.parse::<f64>().expect("parses"))
            .collect();
        let unique: std::collections::HashSet<u64> =
            values.iter().map(|value| value.to_bits()).collect();
        assert_eq!(unique.len(), values.len(), "{labels:?}");
    }

    /// A spread below `f64::EPSILON` is still a real range: `0 --> 1e-16` used to scale to 1.0
    /// and flatten the only non-zero bar.
    #[test]
    fn a_sub_epsilon_range_still_scales() {
        let positioned = layout(&chart(
            "xychart-beta\n  x-axis [a, b]\n  y-axis 0 --> 0.0000000000000001\n  bar [0, 0.0000000000000001]",
        ));
        let plot = positioned.plot_area;
        let flat = positioned
            .bars
            .iter()
            .find(|bar| bar.value == 0.0)
            .expect("the zero bar");
        let tall = positioned
            .bars
            .iter()
            .find(|bar| bar.value > 0.0)
            .expect("the non-zero bar");
        assert!(
            tall.height > plot.height * 0.9,
            "the non-zero bar spans the plot: {}",
            tall.height
        );
        assert!(flat.height.abs() < 0.01, "the zero bar stays flat");
    }

    /// Ticks 0.0005 apart must not all render as "0".
    #[test]
    fn small_ranges_get_labels_that_differ() {
        let positioned = layout(&chart(
            "xychart-beta\n  x-axis [a, b]\n  y-axis 0 --> 0.004\n  bar [0.001, 0.003]",
        ));
        let labels: Vec<&str> = positioned
            .y_axis
            .ticks
            .iter()
            .map(|tick| tick.label.as_str())
            .collect();
        assert!(labels.len() >= 4, "{labels:?}");
        let unique: std::collections::HashSet<&&str> = labels.iter().collect();
        assert_eq!(unique.len(), labels.len(), "duplicate labels: {labels:?}");
    }
}
