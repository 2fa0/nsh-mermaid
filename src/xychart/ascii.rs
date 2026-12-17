//! Terminal XY charts: bars, staircase lines, an axis grid and a legend.
//!
//! Ported from `beautiful-mermaid/src/ascii/xychart.ts`, but drawn on this crate's
//! [`AsciiCanvas`] so wide CJK labels line up and each series can carry its own color.

use crate::ascii::ansi::{AsciiTheme, CharRole, ColorMode};
use crate::ascii::canvas::{AsciiCanvas, str_display_width};
use crate::ascii::{AsciiRenderOptions, effective_mode};
use crate::error::RenderError;
use crate::theme::color::{CHART_ACCENT_FALLBACK, monochromatic_series_hexes};

use super::layout::{bar_baseline, nice_ticks};
use super::types::{XYChart, format_axis_value};

const PLOT_WIDTH: usize = 60;
const PLOT_HEIGHT: usize = 20;

/// Box-drawing glyphs for one terminal mode.
struct Glyphs {
    h: char,
    v: char,
    origin: char,
    y_tick: char,
    x_tick: char,
    bar: char,
    grid: char,
    corner_tl: char,
    corner_tr: char,
    corner_bl: char,
    corner_br: char,
}

const UNICODE: Glyphs = Glyphs {
    h: '─',
    v: '│',
    origin: '┼',
    y_tick: '┤',
    x_tick: '┬',
    bar: '█',
    grid: '·',
    corner_tl: '╭',
    corner_tr: '╮',
    corner_bl: '╰',
    corner_br: '╯',
};

const ASCII: Glyphs = Glyphs {
    h: '-',
    v: '|',
    origin: '+',
    y_tick: '+',
    x_tick: '+',
    bar: '#',
    grid: '.',
    corner_tl: '+',
    corner_tr: '+',
    corner_bl: '+',
    corner_br: '+',
};

/// Renders a parsed chart to terminal text.
///
/// Fails with [`RenderError::TooLarge`] instead of allocating a canvas sized by the data: a chart
/// with thousands of categories times thousands of series would otherwise ask for gigabytes and
/// die in the allocator.
pub fn render(chart: &XYChart, options: &AsciiRenderOptions) -> Result<String, RenderError> {
    render_controlled(
        chart,
        options,
        &crate::engine::limits_control(&options.limits),
    )
}

pub(crate) fn render_controlled(
    chart: &XYChart,
    options: &AsciiRenderOptions,
    control: &crate::OperationControl,
) -> Result<String, RenderError> {
    crate::engine::control_cancelled(control)?;
    let glyphs = if options.use_ascii { &ASCII } else { &UNICODE };
    let theme = options.theme.clone().unwrap_or_default();
    let mut series_colors = monochromatic_series_hexes(
        theme.accent.as_deref().unwrap_or(CHART_ACCENT_FALLBACK),
        theme.bg.as_deref().unwrap_or("#ffffff"),
        chart.series.len(),
    );
    if series_colors.len() < chart.series.len() {
        series_colors.resize(chart.series.len(), theme.fg.clone());
    }
    let colors = Palette {
        theme: &theme,
        series: &series_colors,
    };
    let color_mode = effective_mode(options.color_mode);
    if chart.horizontal {
        render_horizontal(chart, glyphs, &colors, color_mode, control)
    } else {
        render_vertical(chart, glyphs, &colors, color_mode, control)
    }
}

/// The canvas a chart needs, before anything is allocated.
///
/// `text_width` is the widest line of text the renderer writes outside the plot (title, axis
/// title, legend, value labels). Measuring it here is what keeps a long title from growing the
/// canvas past the budget one write at a time.
fn canvas_size(
    width: usize,
    height: usize,
    text_width: usize,
) -> Result<(usize, usize), RenderError> {
    let width = width.max(text_width.saturating_add(2));
    let too_large = || {
        RenderError::TooLarge(format!(
            "terminal chart needs a {width}\u{00d7}{height} canvas, above the {} cell / {} column budget",
            AsciiCanvas::MAX_CELLS,
            AsciiCanvas::MAX_DIMENSION
        ))
    };
    if width > AsciiCanvas::MAX_DIMENSION || height > AsciiCanvas::MAX_DIMENSION {
        return Err(too_large());
    }
    match width.checked_mul(height) {
        Some(cells) if cells <= AsciiCanvas::MAX_CELLS => Ok((width, height)),
        _ => Err(too_large()),
    }
}

/// One canvas, allocated only if the requested size fits the shared budget.
fn chart_canvas(width: usize, height: usize) -> AsciiCanvas {
    AsciiCanvas::new(width, height)
}

struct Palette<'a> {
    theme: &'a AsciiTheme,
    series: &'a [String],
}

impl Palette<'_> {
    fn series(&self, index: usize) -> Option<&str> {
        if index == 0 && self.series.is_empty() {
            return None;
        }
        self.series.get(index).map(String::as_str)
    }
}

fn axis_range(chart: &XYChart) -> (f64, f64) {
    chart.y_axis.range.unwrap_or((0.0, 100.0))
}

fn value_to_step(value: f64, range: (f64, f64), steps: usize) -> usize {
    // `(value - min) / (max - min)` is `inf / inf` for a `-1e308 ..= 1e308` axis; the shared
    // fraction computes the same position without overflowing.
    let t = super::layout::axis_fraction(value, range.0, range.1);
    let last = steps.saturating_sub(1);
    ((t * last as f64).round() as usize).min(last)
}

fn bar_series_of(chart: &XYChart) -> Vec<(usize, &Vec<f64>)> {
    chart
        .series
        .iter()
        .enumerate()
        .filter(|(_, series)| series.kind == super::types::SeriesKind::Bar)
        .map(|(index, series)| (index, &series.data))
        .collect()
}

fn line_series_of(chart: &XYChart) -> Vec<(usize, &Vec<f64>)> {
    chart
        .series
        .iter()
        .enumerate()
        .filter(|(_, series)| series.kind == super::types::SeriesKind::Line)
        .map(|(index, series)| (index, &series.data))
        .collect()
}

/// Side-by-side bar widths for one category: `(one bar, the whole group)`.
///
/// The separators come out of the band before the bars are split. Splitting first and adding the
/// separators afterwards made a 4-series group 11 cells wide inside a 10-cell band, so the last
/// bar of one category landed in the next category.
fn vertical_bar_metrics(band_w: usize, bar_count: usize) -> (usize, usize) {
    let usable = band_w.saturating_sub(2).max(1);
    let gaps = bar_count.saturating_sub(1);
    let single = (usable.saturating_sub(gaps) / bar_count.max(1)).clamp(1, 8);
    (single, single.saturating_mul(bar_count) + gaps)
}

/// Rows one category owns in a horizontal chart.
///
/// A group is stacked vertically, so the band must be at least as tall as the number of bar
/// series; otherwise two categories share a row and the later bars overwrite the earlier ones.
fn horizontal_band_height(plot_height: usize, data_count: usize, bar_count: usize) -> usize {
    (plot_height / data_count.max(1)).max(2).max(bar_count)
}

fn render_vertical(
    chart: &XYChart,
    glyphs: &Glyphs,
    palette: &Palette<'_>,
    color_mode: ColorMode,
    control: &crate::OperationControl,
) -> Result<String, RenderError> {
    let data_count = chart.data_count();
    if data_count == 0 {
        return Ok(String::new());
    }
    let range = axis_range(chart);
    let (y_ticks, y_step) = nice_ticks(range.0, range.1);
    let y_labels: Vec<String> = y_ticks
        .iter()
        .map(|value| format_axis_value(*value, y_step))
        .collect();
    let y_gutter = y_labels
        .iter()
        .map(|label| str_display_width(label))
        .max()
        .unwrap_or(1)
        + 1;

    let bar_count = chart
        .series
        .iter()
        .filter(|series| series.kind == super::types::SeriesKind::Bar)
        .count();
    let labels = chart.category_labels(data_count);
    // Each bar needs two cells (one block plus a gap), the group needs its separators, and the
    // widest category label needs room to sit inside its own band. A six-column band printed
    // `SeptemNovembDecemb` for ten month names.
    let widest_label = labels
        .iter()
        .map(|label| str_display_width(label))
        .max()
        .unwrap_or(0);
    let min_band_w = 6
        .max(bar_count.saturating_mul(2).saturating_add(1))
        .max(widest_label.saturating_add(1));
    let plot_w = PLOT_WIDTH.max(data_count.saturating_mul(min_band_w));
    let plot_h = PLOT_HEIGHT;
    let band_w = (plot_w / data_count).max(1);

    let has_title = chart.title.is_some();
    let has_x_title = chart.x_axis.title.is_some();
    let has_y_title = chart.y_axis.title.is_some();
    let has_legend = chart.series.len() > 1;
    // The value axis title has no room to be rotated, so it sits above the plot instead of
    // being dropped: the terminal output keeps every label the SVG output shows.
    let plot_top = usize::from(has_title) * 2 + usize::from(has_legend) + usize::from(has_y_title);
    let plot_left = y_gutter + 1;
    let total_w = plot_left
        .saturating_add(band_w.saturating_mul(data_count))
        .saturating_add(2);
    let x_axis_row = plot_top.saturating_add(plot_h);
    let x_label_row = x_axis_row.saturating_add(1);
    let x_title_row = x_label_row.saturating_add(1);
    let total_h = x_label_row
        .saturating_add(1)
        .saturating_add(usize::from(has_x_title));

    // Where the last category label actually ends, not just how wide it is: a centred label
    // reaches half its width past its band, so sizing on the width alone let the canvas edge
    // clip the far end without any error.
    let band_center = |index: usize| plot_left + band_w * index + band_w / 2;
    let mut content_w = text_width(chart);
    for (index, label) in labels.iter().enumerate() {
        let width = str_display_width(label);
        content_w = content_w.max(band_center(index).saturating_sub(width / 2) + width);
    }
    if let Some(title) = &chart.y_axis.title {
        let start = centered_start(plot_left, band_w.saturating_mul(data_count), title);
        content_w = content_w.max(start + str_display_width(title));
    }
    let (total_w, total_h) = canvas_size(total_w, total_h, content_w)?;
    crate::engine::control_cancelled(control)?;
    let mut canvas = chart_canvas(total_w, total_h);

    if let Some(title) = &chart.title {
        let start = total_w.saturating_sub(str_display_width(title)) / 2;
        canvas.write_text(start, 0, title, CharRole::Text);
    }
    if has_legend {
        let row = usize::from(has_title);
        draw_legend(&mut canvas, chart, glyphs, palette, row, total_w);
    }
    if let Some(title) = &chart.y_axis.title {
        let start = centered_start(plot_left, band_w.saturating_mul(data_count), title);
        canvas.write_text(start, plot_top.saturating_sub(1), title, CharRole::Text);
    }

    // Y axis and its tick labels, right-aligned in the gutter.
    for step in 0..plot_h {
        let row = plot_top + (plot_h - 1 - step);
        canvas.set(plot_left - 1, row, glyphs.v, CharRole::Border);
    }
    canvas.set(plot_left - 1, x_axis_row, glyphs.origin, CharRole::Border);
    for (tick, label) in y_ticks.iter().zip(y_labels.iter()) {
        let step = value_to_step(*tick, range, plot_h);
        let row = plot_top + (plot_h - 1 - step);
        canvas.set(
            plot_left - 1,
            row,
            if step == 0 {
                glyphs.origin
            } else {
                glyphs.y_tick
            },
            CharRole::Border,
        );
        let start = y_gutter.saturating_sub(str_display_width(label));
        canvas.write_text(start, row, label, CharRole::Text);
    }

    // X axis and category labels.
    for col in plot_left..plot_left.saturating_add(band_w.saturating_mul(data_count)) {
        canvas.set(col, x_axis_row, glyphs.h, CharRole::Border);
    }
    for (index, label) in labels.iter().enumerate() {
        let center = band_center(index);
        canvas.set(center, x_axis_row, glyphs.x_tick, CharRole::Border);
        let start = center.saturating_sub(str_display_width(label) / 2);
        canvas.write_text(start, x_label_row, label, CharRole::Text);
    }
    if let Some(title) = &chart.x_axis.title {
        let start = total_w.saturating_sub(str_display_width(title)) / 2;
        canvas.write_text(start, x_title_row, title, CharRole::Text);
    }

    // Grid dots at each y tick, only in empty cells.
    for tick in &y_ticks {
        let step = value_to_step(*tick, range, plot_h);
        let row = plot_top + (plot_h - 1 - step);
        for col in plot_left..plot_left.saturating_add(band_w.saturating_mul(data_count)) {
            if canvas.get(col, row) == ' ' {
                canvas.set(col, row, glyphs.grid, CharRole::Line);
            }
        }
    }

    // Bars: one block per series, grouped inside a band.
    let bar_series = bar_series_of(chart);
    if !bar_series.is_empty() {
        let bar_count = bar_series.len();
        // The separators come out of the band before the bars are split, so a group can never
        // reach into the neighbouring category or the value axis.
        let (single_bar_w, group_w) = vertical_bar_metrics(band_w, bar_count);
        let baseline = bar_baseline(range.0, range.1);
        let base_step = value_to_step(baseline, range, plot_h);
        for (bar_index, (color_index, data)) in bar_series.iter().enumerate() {
            crate::engine::control_cancelled(control)?;
            for (index, value) in data.iter().enumerate() {
                // A bar exactly on the baseline has no height; drawing one cell for it made a
                // zero bar indistinguishable from a small positive one.
                if *value == baseline {
                    continue;
                }
                let center = band_center(index);
                let group_left = center.saturating_sub(group_w / 2);
                let bar_left = group_left + bar_index * (single_bar_w + 1);
                let value_step = value_to_step(*value, range, plot_h);
                let (from, to) = (base_step.min(value_step), base_step.max(value_step));
                for step in from..=to {
                    let row = plot_top + (plot_h - 1 - step);
                    for col in bar_left..bar_left + single_bar_w {
                        if col >= plot_left
                            && col < plot_left.saturating_add(band_w.saturating_mul(data_count))
                        {
                            canvas.set_colored(
                                col,
                                row,
                                glyphs.bar,
                                CharRole::Arrow,
                                palette.series(*color_index),
                            );
                        }
                    }
                }
            }
        }
    }

    // Lines: staircase routing with rounded corners.
    for (color_index, data) in line_series_of(chart) {
        crate::engine::control_cancelled(control)?;
        if data.is_empty() {
            continue;
        }
        draw_staircase_vertical(
            &mut canvas,
            data,
            glyphs,
            &band_center,
            range,
            plot_top,
            plot_h,
            plot_left,
            band_w * data_count,
            palette.series(color_index),
        );
    }

    crate::engine::control_cancelled(control)?;
    Ok(canvas.render_to_string(palette.theme, color_mode))
}

fn render_horizontal(
    chart: &XYChart,
    glyphs: &Glyphs,
    palette: &Palette<'_>,
    color_mode: ColorMode,
    control: &crate::OperationControl,
) -> Result<String, RenderError> {
    let data_count = chart.data_count();
    if data_count == 0 {
        return Ok(String::new());
    }
    let range = axis_range(chart);
    let (value_ticks, value_step) = nice_ticks(range.0, range.1);
    let labels = chart.category_labels(data_count);
    let cat_gutter = labels
        .iter()
        .map(|label| str_display_width(label))
        .max()
        .unwrap_or(1)
        + 1;

    let bar_count = chart
        .series
        .iter()
        .filter(|series| series.kind == super::types::SeriesKind::Bar)
        .count();
    let mut plot_w = PLOT_WIDTH.max(40);
    // Every category row must fit one bar per series, or a group is drawn over its neighbours.
    let band_h = horizontal_band_height(PLOT_HEIGHT, data_count, bar_count);
    let plot_h = band_h.saturating_mul(data_count);

    let has_title = chart.title.is_some();
    let has_x_title = chart.x_axis.title.is_some();
    let has_y_title = chart.y_axis.title.is_some();
    let has_legend = chart.series.len() > 1;
    // The category axis title would be rotated on the left in SVG; in a terminal cell grid it
    // sits above the plot instead, so the horizontal chart keeps both titles.
    let plot_top = usize::from(has_title) * 2 + usize::from(has_legend) + usize::from(has_x_title);
    let plot_left = cat_gutter + 1;
    let x_axis_row = plot_top.saturating_add(plot_h);
    let total_h = plot_top
        .saturating_add(plot_h)
        .saturating_add(2)
        .saturating_add(usize::from(has_y_title));

    // Measure the exact centred spans, including the left edge where labels clamp to zero.
    let tick_labels: Vec<_> = value_ticks
        .iter()
        .map(|tick| format_axis_value(*tick, value_step))
        .collect();
    let mut text_w = text_width(chart);
    if let Some(title) = &chart.x_axis.title {
        text_w = text_w.max(plot_left.saturating_add(str_display_width(title)));
    }
    let (total_w, total_h) = loop {
        let mut end = 0;
        let mut fits = true;
        for (tick, label) in value_ticks.iter().zip(&tick_labels) {
            let col = plot_left + value_to_step(*tick, range, plot_w);
            let width = str_display_width(label);
            let start = col.saturating_sub(width / 2);
            if start <= end && end != 0 {
                fits = false;
                break;
            }
            end = start + width;
        }
        let size = canvas_size(plot_left + plot_w + 2, total_h, text_w.max(end))?;
        if fits {
            break size;
        }
        plot_w += 1;
    };
    let value_to_col = |value: f64| value_to_step(value, range, plot_w) + plot_left;
    crate::engine::control_cancelled(control)?;
    let mut canvas = chart_canvas(total_w, total_h);

    if let Some(title) = &chart.title {
        let start = total_w.saturating_sub(str_display_width(title)) / 2;
        canvas.write_text(start, 0, title, CharRole::Text);
    }
    if has_legend {
        let row = usize::from(has_title);
        draw_legend(&mut canvas, chart, glyphs, palette, row, total_w);
    }
    if let Some(title) = &chart.x_axis.title {
        let start = centered_start(plot_left, plot_w, title);
        canvas.write_text(start, plot_top.saturating_sub(1), title, CharRole::Text);
    }

    let band_mid = |index: usize| plot_top + band_h * index + band_h / 2;

    for row in plot_top..plot_top.saturating_add(plot_h) {
        canvas.set(plot_left - 1, row, glyphs.v, CharRole::Border);
    }
    canvas.set(plot_left - 1, x_axis_row, glyphs.origin, CharRole::Border);

    for (index, label) in labels.iter().enumerate() {
        let row = band_mid(index);
        let start = cat_gutter.saturating_sub(str_display_width(label));
        canvas.write_text(start, row, label, CharRole::Text);
    }

    for col in plot_left..plot_left.saturating_add(plot_w) {
        canvas.set(col, x_axis_row, glyphs.h, CharRole::Border);
    }
    for (tick, label) in value_ticks.iter().zip(&tick_labels) {
        let col = value_to_col(*tick);
        if col < plot_left || col >= plot_left.saturating_add(plot_w) {
            continue;
        }
        canvas.set(col, x_axis_row, glyphs.x_tick, CharRole::Border);
        let start = col.saturating_sub(str_display_width(label) / 2);
        canvas.write_text(start, x_axis_row + 1, label, CharRole::Text);
    }
    if let Some(title) = &chart.y_axis.title {
        let start = total_w.saturating_sub(str_display_width(title)) / 2;
        canvas.write_text(start, total_h - 1, title, CharRole::Text);
    }

    for tick in &value_ticks {
        let col = value_to_col(*tick);
        if col < plot_left || col >= plot_left.saturating_add(plot_w) {
            continue;
        }
        for row in plot_top..plot_top.saturating_add(plot_h) {
            if canvas.get(col, row) == ' ' {
                canvas.set(col, row, glyphs.grid, CharRole::Line);
            }
        }
    }

    // Bars grow away from the zero baseline, which stays inside the plot for an all-negative
    // range too.
    let bar_series = bar_series_of(chart);
    if !bar_series.is_empty() {
        let bar_count = bar_series.len();
        let group_h = bar_count;
        let baseline = bar_baseline(range.0, range.1);
        let base_col = value_to_col(baseline);
        for (bar_index, (color_index, data)) in bar_series.iter().enumerate() {
            crate::engine::control_cancelled(control)?;
            for (index, value) in data.iter().enumerate() {
                // A bar exactly on the baseline has no length; see the vertical renderer.
                if *value == baseline {
                    continue;
                }
                let center = band_mid(index);
                let group_top = center.saturating_sub(group_h / 2);
                let row = group_top + bar_index;
                let value_col = value_to_col(*value);
                let (from, to) = (base_col.min(value_col), base_col.max(value_col));
                for col in from..=to {
                    canvas.set_colored(
                        col,
                        row,
                        glyphs.bar,
                        CharRole::Arrow,
                        palette.series(*color_index),
                    );
                }
            }
        }
    }

    for (color_index, data) in line_series_of(chart) {
        crate::engine::control_cancelled(control)?;
        if data.is_empty() {
            continue;
        }
        draw_staircase_horizontal(
            &mut canvas,
            data,
            glyphs,
            &band_mid,
            range,
            plot_top,
            plot_h,
            plot_left,
            plot_w,
            palette.series(color_index),
        );
    }

    crate::engine::control_cancelled(control)?;
    Ok(canvas.render_to_string(palette.theme, color_mode))
}

/// Flat segments at each value's row, vertical steps midway between points.
#[allow(clippy::too_many_arguments)]
fn draw_staircase_vertical(
    canvas: &mut AsciiCanvas,
    data: &[f64],
    glyphs: &Glyphs,
    band_center: &dyn Fn(usize) -> usize,
    range: (f64, f64),
    plot_top: usize,
    plot_h: usize,
    plot_left: usize,
    plot_width: usize,
    hex: Option<&str>,
) {
    let points: Vec<(usize, usize)> = data
        .iter()
        .enumerate()
        .map(|(index, value)| (band_center(index), value_to_step(*value, range, plot_h)))
        .collect();

    let mut draw = |col: usize, step: usize, ch: char| {
        let row = plot_top + (plot_h - 1 - step);
        if col >= plot_left && col < plot_left + plot_width {
            canvas.set_colored(col, row, ch, CharRole::Arrow, hex);
        }
    };

    if points.len() == 1 {
        draw(points[0].0, points[0].1, glyphs.h);
        return;
    }

    for index in 0..points.len() - 1 {
        let (p1, p2) = (points[index], points[index + 1]);
        if p1.1 == p2.1 {
            for col in p1.0..=p2.0 {
                draw(col, p1.1, glyphs.h);
            }
            continue;
        }
        let mid = ((p1.0 + p2.0) as f64 / 2.0).round() as usize;
        let going_up = p2.1 > p1.1;

        for col in p1.0..mid {
            draw(col, p1.1, glyphs.h);
        }
        draw(
            mid,
            p1.1,
            if going_up {
                glyphs.corner_br
            } else {
                glyphs.corner_tr
            },
        );
        let (min_step, max_step) = (p1.1.min(p2.1), p1.1.max(p2.1));
        for step in min_step + 1..max_step {
            draw(mid, step, glyphs.v);
        }
        draw(
            mid,
            p2.1,
            if going_up {
                glyphs.corner_tl
            } else {
                glyphs.corner_bl
            },
        );
        for col in mid + 1..=p2.0 {
            draw(col, p2.1, glyphs.h);
        }

        if index == 0 {
            let lead = p2.0.saturating_sub(p1.0) / 4;
            for col in p1.0.saturating_sub(lead)..p1.0 {
                draw(col, p1.1, glyphs.h);
            }
        }
        if index == points.len() - 2 {
            let trail = p2.0.saturating_sub(p1.0) / 4;
            for col in p2.0 + 1..=p2.0 + trail {
                draw(col, p2.1, glyphs.h);
            }
        }
    }
}

/// Same staircase, rotated: values on columns, categories on rows.
#[allow(clippy::too_many_arguments)]
fn draw_staircase_horizontal(
    canvas: &mut AsciiCanvas,
    data: &[f64],
    glyphs: &Glyphs,
    band_mid: &dyn Fn(usize) -> usize,
    range: (f64, f64),
    plot_top: usize,
    plot_h: usize,
    plot_left: usize,
    plot_w: usize,
    hex: Option<&str>,
) {
    let points: Vec<(usize, usize)> = data
        .iter()
        .enumerate()
        .map(|(index, value)| {
            (
                band_mid(index),
                value_to_step(*value, range, plot_w) + plot_left,
            )
        })
        .collect();

    let mut draw = |row: usize, col: usize, ch: char| {
        if row >= plot_top
            && row < plot_top + plot_h
            && col >= plot_left
            && col < plot_left + plot_w
        {
            canvas.set_colored(col, row, ch, CharRole::Arrow, hex);
        }
    };

    if points.len() == 1 {
        draw(points[0].0, points[0].1, glyphs.v);
        return;
    }

    for index in 0..points.len() - 1 {
        let (p1, p2) = (points[index], points[index + 1]);
        if p1.1 == p2.1 {
            for row in p1.0..=p2.0 {
                draw(row, p1.1, glyphs.v);
            }
            continue;
        }
        let mid = ((p1.0 + p2.0) as f64 / 2.0).round() as usize;
        let going_right = p2.1 > p1.1;

        for row in p1.0..mid {
            draw(row, p1.1, glyphs.v);
        }
        draw(
            mid,
            p1.1,
            if going_right {
                glyphs.corner_bl
            } else {
                glyphs.corner_br
            },
        );
        let (min_col, max_col) = (p1.1.min(p2.1), p1.1.max(p2.1));
        for col in min_col + 1..max_col {
            draw(mid, col, glyphs.h);
        }
        draw(
            mid,
            p2.1,
            if going_right {
                glyphs.corner_tr
            } else {
                glyphs.corner_tl
            },
        );
        for row in mid + 1..=p2.0 {
            draw(row, p2.1, glyphs.v);
        }
    }
}

/// One legend entry per series: its glyph, its label and the series index that picks its color.
fn legend_items(chart: &XYChart, glyphs: &Glyphs) -> Vec<(char, String, usize)> {
    let mut items: Vec<(char, String, usize)> = Vec::new();
    let (mut bar_index, mut line_index) = (0, 0);
    for (index, series) in chart.series.iter().enumerate() {
        match series.kind {
            super::types::SeriesKind::Bar => {
                bar_index += 1;
                items.push((glyphs.bar, format!("Bar {bar_index}"), index));
            }
            super::types::SeriesKind::Line => {
                line_index += 1;
                items.push((glyphs.h, format!("Line {line_index}"), index));
            }
        }
    }
    items
}

/// Display width of the legend row.
fn legend_width(items: &[(char, String, usize)]) -> usize {
    items
        .iter()
        .map(|(_, label, _)| 2 + str_display_width(label))
        .sum::<usize>()
        + items.len().saturating_sub(1) * 2
}

/// Widest line of text the renderer writes outside the plot: title, bottom axis title, legend.
///
/// The canvas budget counts these, so a very long title is refused instead of growing the canvas
/// one write at a time.
fn text_width(chart: &XYChart) -> usize {
    let mut width = 0;
    if let Some(title) = &chart.title {
        width = width.max(str_display_width(title));
    }
    // Both axis titles count: one is drawn above the plot and the other below it.
    for title in [&chart.x_axis.title, &chart.y_axis.title]
        .into_iter()
        .flatten()
    {
        width = width.max(str_display_width(title));
    }
    width.max(legend_width(&legend_items(chart, &UNICODE)))
}

/// Left edge of an axis title centred over `[plot_left, plot_left + plot_width)`.
fn centered_start(plot_left: usize, plot_width: usize, title: &str) -> usize {
    plot_left + plot_width.saturating_sub(str_display_width(title)) / 2
}

fn draw_legend(
    canvas: &mut AsciiCanvas,
    chart: &XYChart,
    glyphs: &Glyphs,
    palette: &Palette<'_>,
    row: usize,
    total_w: usize,
) {
    let items = legend_items(chart, glyphs);
    let total_len = legend_width(&items);
    let mut col = total_w.saturating_sub(total_len) / 2;

    for (index, (symbol, label, color_index)) in items.iter().enumerate() {
        if index > 0 {
            col += 2;
        }
        canvas.set_colored(
            col,
            row,
            *symbol,
            CharRole::Arrow,
            palette.series(*color_index),
        );
        col += 2;
        canvas.write_text(col, row, label, CharRole::Text);
        col += str_display_width(label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ascii::validate::assert_no_diagonals;
    use crate::xychart::parser::{XYParseOutcome, parse};

    fn chart(source: &str) -> XYChart {
        match parse(source) {
            XYParseOutcome::Parsed(chart) => chart,
            XYParseOutcome::FallbackToMerman => panic!("expected a chart"),
        }
    }

    fn drawn(source: &str) -> String {
        render(&chart(source), &AsciiRenderOptions::default()).expect("chart renders")
    }

    #[test]
    fn draws_bars_and_axes_in_unicode() {
        let source = "xychart-beta\n  title \"Sales\"\n  x-axis \"Quarter\" [Jan, Feb, Mar]\n  y-axis 0 --> 100\n  bar [20, 60, 100]";
        let output = drawn(source);
        assert!(output.contains("Sales"), "{output}");
        assert!(output.contains('█'), "{output}");
        assert!(output.contains('┬'), "{output}");
        assert!(output.contains("Jan") && output.contains("Mar"), "{output}");
        assert!(output.contains("Quarter"), "{output}");
        assert_no_diagonals(&output, "xychart bars");
    }

    #[test]
    fn draws_staircase_lines_with_rounded_corners() {
        let output = drawn("xychart-beta\n  x-axis [a, b, c]\n  y-axis 0 --> 10\n  line [2, 8, 4]");
        assert!(output.contains('╭') || output.contains('╰'), "{output}");
        assert!(output.contains('─'), "{output}");
        assert_no_diagonals(&output, "xychart line");
    }

    #[test]
    fn horizontal_charts_put_categories_on_the_left() {
        let output = drawn(
            "xychart-beta horizontal\n  x-axis [alpha, beta]\n  y-axis 0 --> 10\n  bar [3, 9]",
        );
        let lines: Vec<&str> = output.lines().collect();
        let alpha = lines
            .iter()
            .position(|line| line.contains("alpha"))
            .expect("alpha label");
        let beta = lines
            .iter()
            .position(|line| line.contains("beta"))
            .expect("beta label");
        assert!(alpha < beta, "{output}");
        assert!(output.contains('█'), "{output}");
        assert_no_diagonals(&output, "xychart horizontal");
    }

    #[test]
    fn multi_series_get_their_own_colors() {
        let source =
            "xychart-beta\n  x-axis [a, b]\n  y-axis 0 --> 10\n  bar [4, 8]\n  line [3, 9]";
        let theme = AsciiTheme {
            accent: Some("#7aa2f7".to_string()),
            bg: Some("#1a1b26".to_string()),
            ..AsciiTheme::default()
        };
        let options = AsciiRenderOptions::default()
            .theme(theme)
            .color_mode(ColorMode::TrueColor);
        let output = render(&chart(source), &options).expect("chart renders");
        let first = crate::ascii::ansi::colorize_line(
            &['█'],
            &[Some(CharRole::Arrow)],
            &AsciiTheme::default(),
            ColorMode::TrueColor,
        );
        assert!(!first.is_empty());
        // Two distinct RGB prefixes: the bar series and the line series.
        let mut colors: Vec<&str> = output
            .match_indices("\x1b[38;2;")
            .map(|(index, _)| {
                let rest = &output[index + 7..];
                &rest[..rest.find('m').unwrap_or(0)]
            })
            .collect();
        colors.sort_unstable();
        colors.dedup();
        assert!(colors.len() >= 2, "{output}");
    }

    #[test]
    fn plain_mode_has_no_escape_sequences() {
        let output = drawn("xychart-beta\n  x-axis [a, b]\n  bar [1, 2]");
        assert!(!output.contains('\x1b'));
    }

    #[test]
    fn many_bar_series_never_overwrite_y_axis_border() {
        let source = "xychart-beta\n  x-axis [c1, c2, c3, c4, c5, c6, c7, c8, c9, c10]\n  y-axis 0 --> 10\n  bar [8, 5, 6, 4, 7, 3, 9, 2, 5, 6]\n  bar [6, 7, 4, 8, 5, 6, 3, 7, 4, 5]\n  bar [4, 6, 8, 5, 3, 7, 6, 4, 8, 3]\n  bar [5, 4, 7, 6, 8, 5, 4, 6, 3, 7]\n  bar [7, 3, 5, 7, 4, 8, 5, 3, 6, 4]";
        let output = drawn(source);
        let border_rows = output
            .lines()
            .filter(|line| line.contains('│') || line.contains('┤') || line.contains('┼'))
            .count();
        assert!(
            border_rows >= PLOT_HEIGHT,
            "Y-axis border must remain intact across every plot row:\n{output}"
        );
    }

    /// Vertical groups used to be one cell wider than their band (`bar_count - 1` separators were
    /// added on top of a split that never removed them), so the last bar of a group overwrote the
    /// next category.
    #[test]
    fn a_vertical_group_always_fits_inside_its_band() {
        for bar_count in 1..=8usize {
            // `plot_w` guarantees at least this much room for the group (see `render_vertical`).
            let narrowest = (bar_count * 2 + 1).max(6);
            for band_w in narrowest..80usize {
                let (single, group) = vertical_bar_metrics(band_w, bar_count);
                assert!(single >= 1, "band {band_w}, {bar_count} series: {single}");
                assert!(
                    group <= band_w.saturating_sub(2),
                    "band {band_w}, {bar_count} series: group {group} does not fit"
                );
            }
        }
    }

    /// Every group, including the last one, must stay between its own band's borders: the last
    /// group used to reach the value axis.
    #[test]
    fn every_vertical_group_stays_between_its_band_borders() {
        // Same numbers `render_vertical` uses for a 10-category chart.
        let data_count = 10;
        let bar_count = 4;
        let band_w = (PLOT_WIDTH / data_count).max(6.max(bar_count * 2 + 1));
        let (single, group) = vertical_bar_metrics(band_w, bar_count);
        assert!(single >= 1);
        for index in 0..data_count {
            let band_start = band_w * index;
            let center = band_start + band_w / 2;
            let left = center.saturating_sub(group / 2);
            let right = left + group;
            assert!(
                left >= band_start,
                "group {index} starts at {left}, before its band at {band_start}"
            );
            assert!(
                right <= band_start + band_w,
                "group {index} ends at {right}, past its band at {}",
                band_start + band_w
            );
        }
    }

    /// Ten categories with three bar series used to share rows two at a time (a group is three
    /// rows tall but a category only owned two), so bars overwrote each other and the last group
    /// ran into the value axis.
    #[test]
    fn horizontal_groups_get_one_row_per_series() {
        let source = "xychart-beta horizontal\n  x-axis [c1, c2, c3, c4, c5, c6, c7, c8, c9, c10]\n  y-axis 0 --> 10\n  bar [8, 5, 6, 4, 7, 3, 9, 2, 5, 6]\n  bar [6, 7, 4, 8, 5, 6, 3, 7, 4, 5]\n  bar [4, 6, 8, 5, 3, 7, 6, 4, 8, 3]";
        let output = drawn(source);
        // Exclude the legend row: its bar swatch is the same glyph.
        let bar_rows = output
            .lines()
            .filter(|line| line.contains('█') && line.contains('│'))
            .count();
        assert_eq!(
            bar_rows, 30,
            "10 categories x 3 series must each own a row:\n{output}"
        );
        assert!(horizontal_band_height(20, 10, 3) >= 3);
        assert!(horizontal_band_height(20, 6, 4) >= 4);
    }

    /// The initial allocation was capped, but text could still grow the canvas row by row: a
    /// 17,000-character title produced a 17,000-column render.
    #[test]
    fn a_long_title_is_refused_instead_of_widening_the_canvas() {
        for horizontal in [false, true] {
            let header = if horizontal {
                "xychart-beta horizontal"
            } else {
                "xychart-beta"
            };
            for (field, title) in [("title", "x".repeat(17_000)), ("axis", "y".repeat(17_000))] {
                let source = if field == "title" {
                    format!(
                        "{header}\n  title \"{title}\"\n  x-axis [a]\n  y-axis 0 --> 10\n  bar [1]"
                    )
                } else if horizontal {
                    format!("{header}\n  x-axis [a]\n  y-axis \"{title}\" 0 --> 10\n  bar [1]")
                } else {
                    format!("{header}\n  x-axis \"{title}\" [a]\n  y-axis 0 --> 10\n  bar [1]")
                };
                let chart = chart(&source);
                match render(&chart, &AsciiRenderOptions::default()) {
                    Err(RenderError::TooLarge(message)) => {
                        assert!(message.contains("budget"), "{message}")
                    }
                    other => panic!(
                        "{field} ({horizontal}): expected TooLarge, got {:?}",
                        other.map(|text| text.len())
                    ),
                }
            }
        }
    }

    /// The size check covers the boundaries without allocating a canvas for them.
    #[test]
    fn canvas_size_counts_text_and_keeps_to_the_limits() {
        assert_eq!(canvas_size(20, 15, 100).expect("fits"), (102, 15));
        let max = AsciiCanvas::MAX_DIMENSION;
        assert!(
            canvas_size(20, 15, max - 2).is_ok(),
            "exactly at the column limit"
        );
        assert!(canvas_size(20, 15, max - 1).is_err(), "one column over");
        let tall = AsciiCanvas::MAX_CELLS / 1_000 + 1;
        assert!(tall <= max);
        assert!(
            canvas_size(1_000, tall, 0).is_err(),
            "one cell over the budget"
        );
    }

    /// Ten month names used to print `SeptemNovembDecemb`: every band was six columns wide.
    #[test]
    fn long_category_labels_keep_their_own_band() {
        let months = "xychart-beta\n  x-axis [January, February, March, April, May, June, July, August, September, October, November, December]\n  y-axis 0 --> 10\n  bar [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 9, 8]";
        let output = drawn(months);
        for label in ["January", "September", "October", "November", "December"] {
            assert!(output.contains(label), "{label} was overwritten:\n{output}");
        }
        assert!(!output.contains("SeptemNovemb"), "{output}");

        // Adjacent labels keep at least one blank column between them.
        let months = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let row = output
            .lines()
            .find(|line| line.contains("January"))
            .expect("a category label row");
        let mut spans: Vec<(usize, usize)> = months
            .iter()
            .filter_map(|label| row.find(label).map(|start| (start, start + label.len())))
            .collect();
        spans.sort_unstable();
        for pair in spans.windows(2) {
            assert!(pair[1].0 > pair[0].1, "labels touch each other: {row}");
        }

        let chinese = drawn(
            "xychart-beta\n  x-axis [一月, 二月, 三月, 四月]\n  y-axis 0 --> 10\n  bar [1, 2, 3, 4]",
        );
        for label in ["一月", "二月", "三月", "四月"] {
            assert!(
                chinese.contains(label),
                "{label} was overwritten:\n{chinese}"
            );
        }
    }

    /// The horizontal value labels are centred under the plot; a long category name pushed the
    /// rightmost one past the canvas edge and it was clipped to `10000000` with exit code 0.
    #[test]
    fn a_label_that_ends_past_the_canvas_is_refused() {
        let long_name = "x".repeat(16_320);
        let source = format!(
            "xychart-beta horizontal\n  x-axis [{long_name}]\n  y-axis 0 --> 1000000000\n  bar [1]"
        );
        let chart = chart(&source);
        match render(&chart, &AsciiRenderOptions::default()) {
            Err(RenderError::TooLarge(message)) => assert!(message.contains("budget"), "{message}"),
            other => panic!("expected TooLarge, got {:?}", other.map(|text| text.len())),
        }
    }

    #[test]
    fn the_rightmost_value_label_is_written_in_full() {
        let output = drawn(
            "xychart-beta horizontal\n  x-axis [a, b]\n  y-axis 0 --> 1000000000\n  bar [1, 2]",
        );
        assert!(
            output.contains("1000000000"),
            "the last tick is not truncated:\n{output}"
        );
        // Every line fits the canvas, i.e. the last visible tick label is complete.
        for line in output.lines() {
            assert!(
                !line.trim_end().ends_with("1000000"),
                "a label lost its last digits:\n{output}"
            );
        }
    }

    /// A canvas is sized by the data, so a pathological chart must be refused, not allocated.
    #[test]
    fn an_oversized_chart_reports_too_large_instead_of_allocating() {
        let categories: Vec<String> = (0..1_000).map(|index| format!("c{index}")).collect();
        let mut source = format!(
            "xychart-beta\n  x-axis [{}]\n  y-axis 0 --> 10\n",
            categories.join(", ")
        );
        for series in 0..60 {
            let values = (0..1_000).map(|index| (index % 7 + series) as f64 / 7.0);
            let values: Vec<String> = values.map(|value| format!("{value:.2}")).collect();
            source.push_str(&format!("  bar [{}]\n", values.join(", ")));
        }
        let chart = chart(&source);
        match render(&chart, &AsciiRenderOptions::default()) {
            Err(RenderError::TooLarge(message)) => {
                assert!(message.contains("canvas"), "{message}");
            }
            other => panic!("expected TooLarge, got {:?}", other.map(|_| "text")),
        }
    }
}
