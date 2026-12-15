//! `xychart` / `xychart-beta` parser.
//!
//! Only the documented grammar is accepted:
//!
//! ```text
//! xychart-beta [horizontal]
//! title "Chart title"
//! x-axis [jan, feb, mar]                 // categories
//! x-axis "Quarter" 0 --> 100             // numeric range
//! y-axis "Revenue" 0 --> 100
//! bar [10, 20, 30]
//! line [12, 18, 33]
//! ```
//!
//! Anything else — an `%%{init: ...}%%` block, YAML frontmatter, an unknown directive, or a
//! chart with no series — returns [`XYParseOutcome::FallbackToMerman`] so the caller can use
//! the Merman pipeline instead of guessing. That keeps the native renderer strictly additive.

use super::types::{SeriesKind, XYAxis, XYChart, XYChartSeries};

/// Result of a native XY chart parse.
#[derive(Debug, Clone, PartialEq)]
pub enum XYParseOutcome<T = XYChart> {
    /// The native renderer understands this chart.
    Parsed(T),
    /// Use the Merman pipeline for this source.
    FallbackToMerman,
}

/// Splits the inside of `[a, b, "c d"]` into its items, keeping commas inside quotes.
fn split_items(raw: &str) -> Option<Vec<String>> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in raw.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                current.push(ch);
            }
            ',' if !in_quotes => {
                items.push(current.trim().to_string());
                current.clear();
            }
            ch => current.push(ch),
        }
    }
    if in_quotes {
        return None;
    }
    items.push(current.trim().to_string());
    Some(
        items
            .into_iter()
            .map(|item| {
                let item = item.trim();
                let stripped = item.strip_prefix('"').and_then(|i| i.strip_suffix('"'));
                stripped.unwrap_or(item).to_string()
            })
            .collect(),
    )
}

/// The quoted text at the start of `rest`, and whatever follows it.
fn take_quoted(rest: &str) -> Option<(String, &str)> {
    let trimmed = rest.trim_start();
    let inner = trimmed.strip_prefix('"')?;
    let end = inner.find('"')?;
    Some((inner[..end].to_string(), &inner[end + 1..]))
}

/// The bracketed list at the start of `rest` (after optional whitespace), and what follows.
///
/// Only a list that starts right here counts: searching for the first `[` anywhere picked up the
/// one inside a quoted axis title (`x-axis "月份 [UTC]" [Jan, Feb]`) and read `UTC` as the only
/// category. Brackets inside a quoted item do not close the list, so `["a]b"]` stays intact.
fn take_bracket(rest: &str) -> Option<(Vec<String>, &str)> {
    let rest = rest.trim_start();
    let body = rest.strip_prefix('[')?;
    let mut in_quotes = false;
    let mut close = None;
    for (index, ch) in body.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ']' if !in_quotes => {
                close = Some(index);
                break;
            }
            _ => {}
        }
    }
    let close = close?;
    let items = split_items(&body[..close])?;
    Some((items, &body[close + 1..]))
}

/// Whether the rest of a directive holds nothing but whitespace or a trailing `%%` comment.
///
/// Anything else is unknown syntax, and the native renderer must hand the chart back to Merman
/// rather than silently drop what it did not read.
fn is_blank_or_comment(rest: &str) -> bool {
    let rest = rest.trim();
    rest.is_empty() || rest.starts_with("%%")
}

fn parse_numbers(items: &[String]) -> Option<Vec<f64>> {
    let mut values = Vec::with_capacity(items.len());
    for item in items {
        let value: f64 = item.trim().parse().ok()?;
        if !value.is_finite() {
            return None;
        }
        values.push(value);
    }
    Some(values)
}

/// Parses `"Title" min --> max` or `min --> max` into a title and a range.
///
/// The title is consumed once, from the front. Scanning for any quoted token used to let a
/// trailing quote overwrite it (`y-axis "USD" 0 --> 10 "oops"` titled the chart `oops`), and
/// splitting on `-->` while skipping empty parts accepted a third arrow. The shape is now exactly
/// `<min> --> <max>`, with nothing but whitespace or a trailing `%%` comment after it.
fn parse_range(rest: &str) -> Option<(Option<String>, (f64, f64))> {
    let (title, after_title) = match take_quoted(rest) {
        Some((title, after)) => (Some(title), after),
        None => (None, rest),
    };

    // A trailing comment may itself contain an arrow (`%% a --> b`), so it is removed before the
    // range is split: otherwise a comment changed how the chart parsed.
    let body = after_title.split("%%").next().unwrap_or_default();
    let mut parts = body.split("-->");
    let min = parts.next()?.trim();
    let max = parts.next()?.trim();
    if parts.next().is_some() {
        // A second arrow is unknown syntax, not a range with a trailing number.
        return None;
    }
    let min: f64 = min.parse().ok()?;
    let max: f64 = max.parse().ok()?;
    if !min.is_finite() || !max.is_finite() {
        return None;
    }
    Some((title, (min, max)))
}

/// Parses Mermaid source into an [`XYChart`], or asks for the Merman fallback.
pub fn parse(source: &str) -> XYParseOutcome {
    let trimmed = source.trim();
    if trimmed.starts_with("---") {
        // YAML frontmatter may override chart config; leave it to Merman.
        return XYParseOutcome::FallbackToMerman;
    }
    if trimmed.to_ascii_lowercase().contains("%%{init") {
        return XYParseOutcome::FallbackToMerman;
    }

    let mut chart = XYChart {
        title: None,
        horizontal: false,
        x_axis: XYAxis::default(),
        y_axis: XYAxis::default(),
        series: Vec::new(),
    };
    let mut saw_header = false;

    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        let lower = line.to_ascii_lowercase();

        if let Some(horizontal) = parse_chart_header(line, &lower) {
            // Two headers are two diagrams, not one multi-series chart that the second header
            // silently reorients; let Merman judge the input instead of merging it.
            if saw_header {
                return XYParseOutcome::FallbackToMerman;
            }
            saw_header = true;
            chart.horizontal = horizontal;
            continue;
        }
        // A line that only starts with `xychart` is not a header: `xycharts`, or a header with
        // words the renderer does not know, must reach Merman instead of being half-read.
        if lower.starts_with("xychart") {
            return XYParseOutcome::FallbackToMerman;
        }

        if let Some(rest) = strip_keyword(line, &lower, "title") {
            // Keep the original line so the title keeps its case.
            let Some((text, trailing)) = take_quoted(rest) else {
                return XYParseOutcome::FallbackToMerman;
            };
            if !is_blank_or_comment(trailing) {
                return XYParseOutcome::FallbackToMerman;
            }
            chart.title = Some(text);
            continue;
        }

        if lower.starts_with("x-axis") {
            let rest = &line["x-axis".len()..];
            // The optional quoted title comes first, so a `[` inside it is not the list.
            let (title, after_title) = match take_quoted(rest) {
                Some((title, after)) => (Some(title), after),
                None => (None, rest),
            };
            if let Some((items, trailing)) = take_bracket(after_title) {
                if !is_blank_or_comment(trailing) {
                    return XYParseOutcome::FallbackToMerman;
                }
                if let Some(title) = title {
                    chart.x_axis.title = Some(title);
                }
                chart.x_axis.categories = Some(items);
                continue;
            }
            if let Some((title, range)) = parse_range(rest) {
                if let Some(title) = title {
                    chart.x_axis.title = Some(title);
                }
                chart.x_axis.range = Some(range);
                continue;
            }
            return XYParseOutcome::FallbackToMerman;
        }

        if lower.starts_with("y-axis") {
            let rest = &line["y-axis".len()..];
            if let Some((title, range)) = parse_range(rest) {
                if let Some(title) = title {
                    chart.y_axis.title = Some(title);
                }
                chart.y_axis.range = Some(range);
                continue;
            }
            // A title without a range is allowed; the range comes from the data.
            if let Some((title, trailing)) = take_quoted(rest) {
                if !is_blank_or_comment(trailing) {
                    return XYParseOutcome::FallbackToMerman;
                }
                chart.y_axis.title = Some(title);
                continue;
            }
            return XYParseOutcome::FallbackToMerman;
        }

        if let Some(rest) = strip_keyword(line, &lower, "bar") {
            match parse_series_numbers(rest) {
                Some(data) => chart.series.push(XYChartSeries {
                    kind: SeriesKind::Bar,
                    data,
                }),
                None => return XYParseOutcome::FallbackToMerman,
            }
            continue;
        }

        if let Some(rest) = strip_keyword(line, &lower, "line") {
            match parse_series_numbers(rest) {
                Some(data) => chart.series.push(XYChartSeries {
                    kind: SeriesKind::Line,
                    data,
                }),
                None => return XYParseOutcome::FallbackToMerman,
            }
            continue;
        }

        // An unknown directive is exactly what the fallback exists for.
        return XYParseOutcome::FallbackToMerman;
    }

    if !saw_header || chart.series.is_empty() {
        return XYParseOutcome::FallbackToMerman;
    }
    // A chart where every series is empty has nothing to draw.
    if chart.series.iter().all(|series| series.data.is_empty()) {
        return XYParseOutcome::FallbackToMerman;
    }
    if chart.series.iter().any(|series| series.data.is_empty()) {
        return XYParseOutcome::FallbackToMerman;
    }

    if chart.y_axis.range.is_none() {
        chart.y_axis.range = Some(derive_y_range(&chart));
    }
    XYParseOutcome::Parsed(chart)
}

/// Parses the `xychart[-beta] [horizontal]` header, returning whether the chart is horizontal.
///
/// `None` means the line is not a header this renderer understands. The rest of the line must be
/// empty (or a comment), so an unknown word cannot be read as a header and then ignored.
fn parse_chart_header(line: &str, lower: &str) -> Option<bool> {
    if !lower.starts_with("xychart") {
        return None;
    }
    let rest = &line["xychart".len()..];
    let rest = rest.strip_prefix("-beta").unwrap_or(rest);
    let rest = rest.trim_start();
    let (horizontal, rest) = match rest.strip_prefix("horizontal") {
        Some(after) => (true, after),
        None => (false, rest),
    };
    is_blank_or_comment(rest).then_some(horizontal)
}

/// Matches `keyword` only at a word/bracket boundary so `barfoo` is not mistaken for `bar`.
fn strip_keyword<'a>(line: &'a str, lower: &str, keyword: &str) -> Option<&'a str> {
    if !lower.starts_with(keyword) {
        return None;
    }
    let rest = &line[keyword.len()..];
    if rest.is_empty()
        || rest.starts_with(char::is_whitespace)
        || rest.starts_with('[')
        || rest.starts_with('"')
    {
        Some(rest)
    } else {
        None
    }
}

/// Parses `[n1, n2, ...]` only when nothing (such as a named series label `"Sales"`) precedes `[`
/// and nothing but whitespace follows the list.
///
/// Named series fall back to Merman rather than silently discarding their label, and trailing
/// content is rejected rather than ignored.
fn parse_series_numbers(rest: &str) -> Option<Vec<f64>> {
    let (items, trailing) = take_bracket(rest)?;
    if !is_blank_or_comment(trailing) {
        return None;
    }
    parse_numbers(&items)
}

/// Pads the data range by 10%, snapping to zero when the values are all clearly positive.
///
/// Constant data keeps a range of its own magnitude instead of the historical fixed `1.0`, and
/// bars always include the zero baseline so a tiny non-zero bar still has a visible height.
fn derive_y_range(chart: &XYChart) -> (f64, f64) {
    let mut min: f64 = f64::INFINITY;
    let mut max: f64 = f64::NEG_INFINITY;
    let mut saw_value = false;
    for value in chart.series.iter().flat_map(|series| series.data.iter()) {
        if !value.is_finite() {
            continue;
        }
        saw_value = true;
        min = min.min(*value);
        max = max.max(*value);
    }
    if !saw_value {
        return (0.0, 100.0);
    }
    let has_bars = chart
        .series
        .iter()
        .any(|series| series.kind == SeriesKind::Bar);
    if max == min {
        let value = min;
        if value == 0.0 {
            return if has_bars { (0.0, 1.0) } else { (-0.5, 0.5) };
        }
        let pad = value.abs() * 0.1;
        let mut lo = value - pad;
        let mut hi = value + pad;
        if !(lo.is_finite() && hi.is_finite()) {
            // Near `f64::MAX` the padding itself overflows; zero-anchored bounds stay finite.
            if value > 0.0 {
                lo = 0.0;
                hi = value;
            } else {
                lo = value;
                hi = 0.0;
            }
        }
        if has_bars {
            lo = lo.min(0.0);
            hi = hi.max(0.0);
        }
        if hi <= lo {
            hi = lo + 1.0;
        }
        return (lo, hi);
    }
    // Padding has to scale with the data: an epsilon test collapsed a 1e-16 spread to 1.0.
    // Halving first keeps the subtraction finite when the values are near `f64::MAX`.
    let half_span = max / 2.0 - min / 2.0;
    let pad = half_span * 0.2;
    let mut lo = min - pad;
    let mut hi = max + pad;
    if !(lo.is_finite() && hi.is_finite() && hi > lo) {
        // Padding overflowed an extreme range: use the range itself, which is still finite.
        lo = min;
        hi = max;
    }
    if lo > 0.0 && lo < half_span {
        lo = 0.0;
    }
    (lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(source: &str) -> XYChart {
        match parse(source) {
            XYParseOutcome::Parsed(chart) => chart,
            XYParseOutcome::FallbackToMerman => panic!("expected a native parse: {source}"),
        }
    }

    #[test]
    fn parses_categories_title_and_mixed_series() {
        let chart = parsed(
            "xychart-beta\n  title \"Quarterly revenue\"\n  x-axis \"Quarter\" [\"Q1 2026\", Q2]\n  y-axis \"Revenue\" 0 --> 100\n  bar [30, 60]\n  line [45, 80]",
        );
        assert_eq!(chart.title.as_deref(), Some("Quarterly revenue"));
        assert!(!chart.horizontal);
        assert_eq!(chart.x_axis.title.as_deref(), Some("Quarter"));
        assert_eq!(
            chart.x_axis.categories.as_deref().unwrap(),
            ["Q1 2026".to_string(), "Q2".to_string()]
        );
        assert_eq!(chart.y_axis.range, Some((0.0, 100.0)));
        assert_eq!(chart.series.len(), 2);
        assert_eq!(chart.series[0].kind, SeriesKind::Bar);
        assert_eq!(chart.series[1].data, vec![45.0, 80.0]);
    }

    #[test]
    fn derives_the_y_range_from_the_data() {
        let chart = parsed("xychart-beta\n  x-axis [a, b]\n  bar [10, 20]");
        let (min, max) = chart.y_axis.range.expect("range");
        assert!((min - 9.0).abs() < 1e-9, "min was {min}");
        assert!((max - 21.0).abs() < 1e-9, "max was {max}");

        // A range whose padded floor sits near zero is snapped to zero.
        let grounded = parsed("xychart-beta\n  x-axis [a, b]\n  bar [10, 100]");
        let (min, max) = grounded.y_axis.range.expect("range");
        assert_eq!(min, 0.0);
        assert!((max - 109.0).abs() < 1e-9, "max was {max}");

        let negative = parsed("xychart-beta\n  x-axis [a, b]\n  bar [-40, 20]");
        let (min, max) = negative.y_axis.range.expect("range");
        assert!(min < -40.0 && max > 20.0);
    }

    #[test]
    fn parses_numeric_x_axes_and_horizontal_charts() {
        let chart = parsed("xychart-beta horizontal\n  x-axis 0 --> 30\n  bar [1, 2, 3]");
        assert!(chart.horizontal);
        assert_eq!(chart.x_axis.range, Some((0.0, 30.0)));
        assert_eq!(chart.category_labels(3), vec!["0", "15", "30"]);
    }

    #[test]
    fn falls_back_on_anything_it_does_not_understand() {
        for source in [
            "xychart-beta\n  %%{init: {\"themeVariables\": {\"xyChart\": {}}}}%%\n  bar [1]",
            "---\ntitle: x\n---\nxychart-beta\n  bar [1]",
            "xychart-beta\n  bar [1]\n  bazooka [2]",
            "xychart-beta\n  title \"no series\"",
            "xychart-beta\n  bar []",
            "xychart-beta\n  bar [1, oops]",
            "xychart-beta\n  bar \"Revenue\" [1, 2]",
            "xychart-beta\n  line \"Target\" [1, 2]",
            "flowchart LR\n  A --> B",
        ] {
            assert_eq!(
                parse(source),
                XYParseOutcome::FallbackToMerman,
                "{source} must fall back"
            );
        }
    }

    #[test]
    fn keeps_comments_out_of_the_parse() {
        let chart = parsed("xychart-beta\n  %% a note\n  x-axis [a, b]\n  bar [1, 2] %% trailing");
        assert_eq!(chart.series[0].data, vec![1.0, 2.0]);
    }

    /// A `[` inside the quoted axis title is title text, not the category list.
    #[test]
    fn a_bracket_inside_the_axis_title_does_not_swallow_the_categories() {
        let chart = parsed(
            "xychart-beta\n  x-axis \"月份 [UTC]\" [Jan, Feb]\n  y-axis 0 --> 10\n  bar [1, 2]",
        );
        assert_eq!(chart.x_axis.title.as_deref(), Some("月份 [UTC]"));
        assert_eq!(
            chart.x_axis.categories.as_deref().unwrap(),
            ["Jan".to_string(), "Feb".to_string()]
        );
    }

    /// Text after a list used to be dropped silently, which hides a syntax the native renderer
    /// does not understand instead of handing the chart to Merman.
    #[test]
    fn trailing_content_after_a_list_falls_back() {
        for source in [
            "xychart-beta\n  x-axis [a, b]\n  bar [1, 2] unexpected",
            "xychart-beta\n  x-axis [a, b] trailing\n  bar [1, 2]",
            "xychart-beta\n  x-axis [a, b]\n  y-axis 0 --> 10\n  bar [1, 2] junk [3]",
            "xychart-beta\n  title \"Test\" trailing\n  x-axis [a]\n  bar [1]",
            "xychart-beta horizontal extra\n  x-axis [a]\n  bar [1]",
            "xychart-beta\n  x-axis \"T\" [a]\n  bar [1] extra",
            "xycharts\n  bar [1]",
        ] {
            assert_eq!(
                parse(source),
                XYParseOutcome::FallbackToMerman,
                "{source} must fall back"
            );
        }
    }

    /// A numeric axis has exactly one optional title and exactly one arrow. Extra quoted text used
    /// to overwrite the title, and a second arrow used to be skipped.
    #[test]
    fn numeric_axes_consume_exactly_one_title_and_one_arrow() {
        let titled = parsed("xychart-beta\n  y-axis \"USD\" 0 --> 10\n  bar [3]");
        assert_eq!(titled.y_axis.title.as_deref(), Some("USD"));
        assert_eq!(titled.y_axis.range, Some((0.0, 10.0)));

        let x_numeric = parsed("xychart-beta\n  x-axis \"Quarter\" 0 --> 30\n  bar [1]");
        assert_eq!(x_numeric.x_axis.title.as_deref(), Some("Quarter"));
        assert_eq!(x_numeric.x_axis.range, Some((0.0, 30.0)));

        for source in [
            "xychart-beta\n  y-axis \"USD\" 0 --> 10 \"oops\"\n  bar [3]",
            "xychart-beta\n  y-axis 0 --> 10 \"oops\"\n  bar [3]",
            "xychart-beta\n  y-axis \"USD\" \"oops\" 0 --> 10\n  bar [3]",
            "xychart-beta\n  y-axis 0 --> 10 --> 20\n  bar [3]",
            "xychart-beta\n  y-axis 0 --> 10 junk\n  bar [3]",
            "xychart-beta\n  x-axis \"Q\" 0 --> 30 \"oops\"\n  bar [1]",
            "xychart-beta\n  x-axis 0 --> 30 --> 60\n  bar [1]",
            "xychart-beta\n  x-axis \"Q\" \"R\" 0 --> 30\n  bar [1]",
        ] {
            assert_eq!(
                parse(source),
                XYParseOutcome::FallbackToMerman,
                "{source} must fall back"
            );
        }

        // A trailing comment is still part of the directive, not trailing junk.
        let commented = parsed("xychart-beta\n  y-axis 0 --> 10 %% max\n  bar [3]");
        assert_eq!(commented.y_axis.range, Some((0.0, 10.0)));
    }

    /// A `%%` comment is not part of the range, even when it contains an arrow.
    #[test]
    fn a_comment_may_contain_an_arrow() {
        let chart = parsed("xychart-beta\n  y-axis 0 --> 10 %% a --> b\n  bar [3]");
        assert_eq!(chart.y_axis.range, Some((0.0, 10.0)));
        assert!(chart.y_axis.title.is_none());

        let x_axis = parsed("xychart-beta\n  x-axis \"Q\" 0 --> 30 %% 0 --> 60\n  bar [1]");
        assert_eq!(x_axis.x_axis.range, Some((0.0, 30.0)));
        assert_eq!(x_axis.x_axis.title.as_deref(), Some("Q"));
    }

    #[test]
    fn a_bracket_inside_a_quoted_category_stays_in_the_item() {
        let chart = parsed("xychart-beta\n  x-axis [\"a]b\", c]\n  bar [1, 2]");
        assert_eq!(
            chart.x_axis.categories.as_deref().unwrap(),
            ["a]b".to_string(), "c".to_string()]
        );
    }
}
