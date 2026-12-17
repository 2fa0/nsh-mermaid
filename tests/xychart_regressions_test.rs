//! Regressions for the 2026-12-15 workspace review, exercised through the public API.
//!
//! Each test names the finding it covers, so a failure points back at the audit entry instead of
//! at an internal helper.

use nsh_mermaid::{
    AsciiRenderOptions, MermaidTheme, RenderOptions, SvgColorMode, render_mermaid_ascii,
    render_mermaid_uncached,
};

fn svg(source: &str, options: &RenderOptions) -> String {
    render_mermaid_uncached(source, options)
        .unwrap_or_else(|err| panic!("{source} should render: {err}"))
        .svg()
        .to_owned()
}

/// §1: at 1e16 a 0.5 step cannot advance the value, so the tick loop never ended and the process
/// kept appending ticks until allocation failed.
#[test]
fn a_tiny_range_at_a_huge_magnitude_renders_instead_of_looping() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight);
    let out = svg(
        "xychart-beta\n  x-axis [a, b]\n  y-axis 10000000000000000 --> 10000000000000002\n  bar [10000000000000000, 10000000000000002]",
        &options,
    );
    assert!(out.ends_with("</svg>"));
    let labels: Vec<&str> = out
        .split("<text ")
        .skip(1)
        .filter_map(|chunk| chunk.split_once('>'))
        .map(|(_, text)| text.split('<').next().unwrap_or_default())
        .collect();
    assert!(
        labels
            .iter()
            .any(|label| label.contains("10000000000000000")),
        "the axis still names its ticks: {labels:?}"
    );
    // Two bars, both drawn: the chart is not degenerate.
    assert_eq!(out.matches("data-value=").count(), 2, "{out}");
}

/// §4: the first `[` used to be taken as the category list even when it sat inside the quoted axis
/// title, so `Jan` and `Feb` disappeared and `UTC` became the only category.
#[test]
fn a_bracket_in_the_axis_title_keeps_the_categories() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight);
    let out = svg(
        "xychart-beta\n  x-axis \"月份 [UTC]\" [Jan, Feb]\n  y-axis 0 --> 10\n  bar [1, 2]",
        &options,
    );
    assert!(out.contains(">Jan<"), "{out}");
    assert!(out.contains(">Feb<"), "{out}");
    assert!(out.contains("月份 [UTC]"), "{out}");
}

/// §7: an explicit font size used to be dropped on the native path, so labels stayed at 14px.
#[test]
fn an_explicit_font_size_reaches_native_chart_labels() {
    let source = "xychart-beta\n  title \"Test\"\n  x-axis \"Quarter\" [A, B]\n  y-axis \"Value\" 0 --> 10\n  bar [2, 3]";
    let small =
        render_mermaid_uncached(source, &RenderOptions::with_theme(MermaidTheme::TokyoNight))
            .expect("default size renders");
    let large = render_mermaid_uncached(
        source,
        &RenderOptions::with_theme(MermaidTheme::TokyoNight).font_size(42.0),
    )
    .expect("large size renders");

    assert!(large.svg().contains("font-size=\"42\""), "{}", large.svg());
    assert!(
        large.svg().contains("font-size=\"54\""),
        "the title scales too"
    );
    // The axis labels the reader sees are the ones drawn at 42, not at 14.
    let (before_label, _) = large.svg().split_once(">A</text>").expect("A label");
    assert!(
        before_label
            .rsplit_once("<text ")
            .expect("label start")
            .1
            .contains("font-size=\"42\""),
        "{}",
        large.svg()
    );
    assert!(
        large.height() > small.height() && large.width() > small.width(),
        "reserved space grows with the glyphs: {}x{} vs {}x{}",
        large.width(),
        large.height(),
        small.width(),
        small.height()
    );
}

/// §8: every tick read `0` for a 0..0.004 range, and both bars tipped `0.0`.
#[test]
fn interactive_values_keep_their_significant_digits() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight).interactive(true);
    let out = svg(
        "xychart-beta\n  x-axis [a, b]\n  y-axis 0 --> 0.004\n  bar [0.001, 0.003]",
        &options,
    );

    // `data-value` round-trips; the tooltip is for reading.
    assert!(out.contains(r#"data-value="0.001""#), "{out}");
    assert!(out.contains(r#"data-value="0.003""#), "{out}");
    let values: Vec<f64> = out
        .match_indices("data-value=\"")
        .map(|(index, _)| {
            let rest = &out[index + "data-value=\"".len()..];
            rest[..rest.find('"').expect("closing quote")]
                .parse()
                .expect("parses back to a float")
        })
        .collect();
    assert_eq!(values, vec![0.001, 0.003], "values must round-trip");

    // Ticks within the range no longer collapse onto the same label.
    let labels: Vec<&str> = out
        .split("<text ")
        .skip(1)
        .filter(|chunk| {
            chunk
                .split('>')
                .next()
                .unwrap_or_default()
                .contains("text-anchor=\"end\"")
        })
        .filter_map(|chunk| chunk.split_once('>'))
        .map(|(_, text)| text.split('<').next().unwrap_or_default())
        .collect();
    assert!(labels.len() >= 4, "expected several ticks: {labels:?}");
    let unique: std::collections::HashSet<&&str> = labels.iter().collect();
    assert_eq!(
        unique.len(),
        labels.len(),
        "duplicate tick labels: {labels:?}"
    );
    assert!(labels.contains(&"0.0005"), "{labels:?}");
    assert!(out.contains("0.001"), "the tooltip keeps the value: {out}");
}

/// §3 and §9: the CSS-variable pass must not slice through a character, must leave user CSS alone,
/// and must not turn a hex-like selector into `var(…)`.
#[test]
fn css_vars_survive_unicode_selectors_and_user_colors() {
    let options = RenderOptions::mono("#18181b", "#fafafa")
        .color_mode(SvgColorMode::CssVars)
        .custom_css("#a中文 { fill: red } #fafafa { fill: #18181b }");
    let out = svg("flowchart LR\n  A[Start] --> B[Done]", &options);

    // The renderer's own colors became variables…
    assert!(out.contains("var(--"), "{out}");
    // …and the user's rules kept both their selector and their explicit color.
    assert!(out.contains("#a中文 { fill: red }"), "{out}");
    assert!(out.contains("#fafafa { fill: #18181b }"), "{out}");
    assert!(!out.contains("#fafafa { fill: var("), "{out}");
}

/// §5: an all-negative automatic range has no zero inside the plot, so the baseline used to sit
/// above the plot and the bars were drawn over the title.
#[test]
fn an_all_negative_bar_chart_keeps_its_bars_inside_the_plot() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight);
    for horizontal in [false, true] {
        let header = if horizontal {
            "xychart-beta horizontal"
        } else {
            "xychart-beta"
        };
        let source = format!("{header}\n  x-axis [a, b]\n  bar [-20, -10]");
        let out = svg(&source, &options);
        // The plot area starts below the title row; no bar path may start above its top edge.
        let plot_top: f32 = out
            .split_once("<circle cx=")
            .and_then(|(_, rest)| rest.split_once("cy=\""))
            .and_then(|(_, rest)| rest.split_once('"'))
            .and_then(|(value, _)| value.parse().ok())
            .expect("the dot grid marks the plot origin");
        for chunk in out.split("<path d=\"M").skip(1) {
            let start = chunk.split(' ').next().unwrap_or_default();
            let (x, y) = start.split_once(',').expect("M has x,y");
            let y: f32 = y.parse().expect("numeric y");
            let x: f32 = x.parse().expect("numeric x");
            assert!(
                y >= plot_top - 1.0,
                "a bar top at y={y} sits above the plot ({plot_top}): {out}"
            );
            assert!(x <= 1000.0, "bar x={x} is outside the canvas: {out}");
        }
    }
}

/// §3 of the second review: a 2.5 interpolation step printed "2" because the decimal count came
/// from the step's magnitude. SVG, terminal and tooltip title must all read 2.5.
#[test]
fn a_half_step_reaches_svg_terminal_and_tooltip() {
    let source = "xychart-beta\n  x-axis 0 --> 5\n  y-axis 0 --> 10\n  bar [1, 2, 3]";

    let interactive = RenderOptions::with_theme(MermaidTheme::TokyoNight).interactive(true);
    let svg = svg(source, &interactive);
    assert!(
        svg.contains(">2.5<"),
        "the category label keeps its digit: {svg}"
    );
    assert!(
        svg.contains("2.5: 2"),
        "the tooltip title uses the same label: {svg}"
    );

    let terminal = render_mermaid_ascii(source, &AsciiRenderOptions::default())
        .expect("terminal chart renders");
    assert!(terminal.contains("2.5"), "{terminal}");
}

/// §4 of the second review: a step below 1e-6 was rounded to six decimals, so every tick and
/// both tooltips read "0". Each bubble and `data-value` must carry its own value.
#[test]
fn sub_micro_values_reach_every_tooltip_and_data_attribute() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight).interactive(true);
    let svg = svg(
        "xychart-beta\n  x-axis [a, b]\n  y-axis 0 --> 0.0000005\n  bar [1e-10, 2e-10]",
        &options,
    );

    // The last tick is written in scientific notation and parses back exactly.
    let ticks: Vec<f64> = svg
        .split("<text ")
        .skip(1)
        .filter(|chunk| {
            chunk
                .split('>')
                .next()
                .unwrap_or_default()
                .contains("text-anchor=\"end\"")
        })
        .filter_map(|chunk| chunk.split_once('>'))
        .map(|(_, text)| text.split('<').next().unwrap_or_default().to_owned())
        .filter_map(|text| text.parse::<f64>().ok())
        .collect();
    assert!(
        ticks.iter().any(|value| (value - 5e-7).abs() < 1e-15),
        "a tick must be 5e-7: {ticks:?}"
    );
    let unique: std::collections::HashSet<u64> =
        ticks.iter().map(|value| value.to_bits()).collect();
    assert_eq!(
        unique.len(),
        ticks.len(),
        "ticks must stay distinguishable: {ticks:?}"
    );

    // Both bars keep their own value in `data-value`...
    let values: Vec<f64> = svg
        .match_indices("data-value=\"")
        .map(|(index, _)| {
            let rest = &svg[index + "data-value=\"".len()..];
            rest[..rest.find('"').expect("closing quote")]
                .parse()
                .expect("round-trips")
        })
        .collect();
    assert_eq!(values, vec![1e-10, 2e-10]);

    // ...and in their tooltip titles, which used to both read "0".
    let titles: Vec<f64> = svg
        .match_indices("<title>")
        .map(|(index, _)| {
            let rest = &svg[index + "<title>".len()..];
            let text = &rest[..rest.find("</title>").expect("closing tag")];
            text.rsplit_once(": ")
                .map(|(_, value)| value)
                .unwrap_or(text)
                .parse()
                .expect("a number")
        })
        .collect();
    assert_eq!(
        titles,
        vec![1e-10, 2e-10],
        "each bubble keeps its own value"
    );
}

/// §6 of the second review: a value outside an explicit range was drawn at `y=-318`, over the
/// title. Bar paths and their hover rects must stay inside the canvas in both orientations.
#[test]
fn out_of_range_data_keeps_paths_and_hit_areas_inside_the_canvas() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight).interactive(true);
    for horizontal in [false, true] {
        let header = if horizontal {
            "xychart-beta horizontal"
        } else {
            "xychart-beta"
        };
        let source = format!("{header}\n  x-axis [a, b]\n  y-axis 0 --> 10\n  bar [20, -5]");
        let out = svg(&source, &options);

        let mut checked = 0;
        for chunk in out.split("<path d=\"M").skip(1) {
            let start = chunk.split(' ').next().unwrap_or_default();
            let (x, y) = start.split_once(',').expect("M takes x,y");
            let x: f32 = x.parse().expect("numeric x");
            let y: f32 = y.parse().expect("numeric y");
            assert!(x >= 0.0, "path starts left of the canvas at x={x}");
            assert!(y >= 0.0, "path starts above the canvas at y={y}");
            checked += 1;
        }
        assert!(checked >= 2, "the bars are drawn: {checked}");

        let mut hits = 0;
        for chunk in out.split("class=\"xychart-bar-group\"").skip(1) {
            let rect = chunk
                .split_once('>')
                .and_then(|(_, rest)| rest.split_once('>'))
                .map(|(tag, _)| tag)
                .unwrap_or_default();
            let attribute = |name: &str| -> Option<f32> {
                rect.split_once(&format!("{name}=\""))
                    .and_then(|(_, rest)| rest.split_once('"'))
                    .map(|(value, _)| value.parse().expect("numeric attribute"))
            };
            if let Some(y) = attribute("y") {
                assert!(y >= 0.0, "hit area above the canvas at y={y}");
                hits += 1;
            }
            if let Some(x) = attribute("x") {
                assert!(x >= 0.0, "hit area left of the canvas at x={x}");
            }
        }
        assert_eq!(hits, 2, "one hit area per bar");
    }
}

#[test]
fn horizontal_tick_labels_remain_separate() {
    for (min, max) in [
        (0., 1e-16),
        (1., 1.0000000005),
        (1., 1.000000000001),
        (100000., 100000.00000005),
    ] {
        let source =
            format!("xychart-beta horizontal\n y-axis {min} --> {max}\n bar [{min}, {max}]");
        let output = render_mermaid_ascii(&source, &AsciiRenderOptions::default()).unwrap();
        let labels: Vec<f64> = output
            .lines()
            .last()
            .unwrap()
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        assert_eq!(
            labels,
            nsh_mermaid::xychart::nice_tick_values(min, max),
            "{output}"
        );
    }
}

/// §2: every input value was finite, but `max - min` overflowed to infinity, so the normalization
/// divided infinity by infinity and the SVG carried `NaN` coordinates behind a successful render.
#[test]
fn extreme_finite_values_keep_every_coordinate_finite() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight);
    let out = svg(
        "xychart-beta\n  x-axis [a, b, c]\n  bar [-1e308, 0, 1e308]",
        &options,
    );
    assert!(!out.contains("NaN"), "{out}");
    assert!(!out.contains("inf"), "{out}");
    for chunk in out.split("<path d=\"M").skip(1) {
        let start = chunk.split(' ').next().unwrap_or_default();
        let (x, y) = start.split_once(',').expect("M takes x,y");
        assert!(x.parse::<f32>().expect("numeric x").is_finite(), "{x}");
        assert!(y.parse::<f32>().expect("numeric y").is_finite(), "{y}");
    }

    let ascii = render_mermaid_ascii(
        "xychart-beta\n  x-axis [a, b, c]\n  bar [-1e308, 0, 1e308]",
        &AsciiRenderOptions::default(),
    )
    .expect("the terminal renderer keeps the same axis finite");
    assert!(!ascii.contains("NaN"), "{ascii}");
}

/// §3: constant data used a fixed `1.0` range, so `bar [0.00001, 0.00001]` was drawn against
/// -0.1..0.1 and both bars had zero visible height.
#[test]
fn constant_small_values_keep_a_visible_bar_height() {
    use nsh_mermaid::xychart::{XYParseOutcome, layout, parse};

    for source in [
        "xychart-beta\n  bar [0.00001, 0.00001]",
        "xychart-beta\n  bar [-0.00001, -0.00001]",
        "xychart-beta\n  line [0.5, 0.5]",
    ] {
        let XYParseOutcome::Parsed(chart) = parse(source) else {
            panic!("{source} should parse natively");
        };
        let positioned = layout(&chart);
        if chart.series[0].kind == nsh_mermaid::xychart::SeriesKind::Bar {
            assert!(
                positioned.bars.iter().all(|bar| bar.height > 1.0),
                "{source}: {:?}",
                positioned.bars
            );
        } else {
            assert!(!positioned.lines.is_empty(), "{source}");
        }
    }
}

/// §4: the terminal renderer drew only one of the two axis titles: vertical dropped the value
/// axis, horizontal dropped the category axis.
#[test]
fn terminal_charts_keep_both_axis_titles() {
    for (source, expected) in [
        (
            "xychart-beta\n  x-axis \"Month\" [Jan, Feb]\n  y-axis \"Revenue\" 0 --> 100\n  bar [20, 50]",
            ["Month", "Revenue"],
        ),
        (
            "xychart-beta horizontal\n  x-axis \"Month\" [Jan, Feb]\n  y-axis \"Revenue\" 0 --> 100\n  bar [20, 50]",
            ["Month", "Revenue"],
        ),
    ] {
        let out =
            render_mermaid_ascii(source, &AsciiRenderOptions::default()).expect("terminal chart");
        for title in expected {
            assert!(out.contains(title), "{title} is missing from:\n{out}");
        }
    }
}

/// §8: a bar whose value equals the baseline was drawn as one solid cell, which made zero look
/// identical to a small positive value.
#[test]
fn a_zero_bar_draws_no_cell() {
    let out = render_mermaid_ascii(
        "xychart-beta\n  x-axis [A]\n  y-axis 0 --> 100\n  bar [0]",
        &AsciiRenderOptions::default(),
    )
    .expect("terminal chart");
    assert!(!out.contains('█') && !out.contains('#'), "{out}");
}

/// §9: a second chart header used to be swallowed, merging two independent charts into one and
/// letting the second header reorient it.
#[test]
fn a_second_chart_header_falls_back_instead_of_merging() {
    use nsh_mermaid::xychart::{XYParseOutcome, parse};

    assert_eq!(
        parse("xychart-beta\n  bar [1, 2, 3]\nxychart-beta\n  bar [4, 5, 6]"),
        XYParseOutcome::FallbackToMerman
    );
    // One header is still the normal path.
    assert!(matches!(
        parse("xychart-beta\n  bar [1, 2, 3]"),
        XYParseOutcome::Parsed(_)
    ));
}

#[test]
fn extreme_axes_preserve_endpoints_and_clip_outliers() {
    use nsh_mermaid::xychart::{XYParseOutcome, layout, parse};
    for orientation in ["", " horizontal"] {
        for data in [
            "y-axis 0 --> 1e-10\nbar [1e308]",
            "bar [5e-324,5e-324]",
            "bar [-5e-324,-5e-324]",
        ] {
            let source = format!("xychart-beta{orientation}\n{data}");
            let XYParseOutcome::Parsed(chart) = parse(&source) else {
                panic!("{source}")
            };
            let positioned = layout(&chart);
            for bar in &positioned.bars {
                let length = if chart.horizontal {
                    bar.width
                } else {
                    bar.height
                };
                assert!(length >= 300.0, "{source}: {bar:?}");
            }
        }
    }
    let source = "xychart-beta\nx-axis -1e308 --> 1e308\nbar [1,2,3]";
    let XYParseOutcome::Parsed(chart) = parse(source) else {
        panic!("{source}")
    };
    assert_eq!(chart.category_labels(3), ["-1e308", "0", "1e308"]);
    assert_eq!(chart.category_labels(1), ["-1e308"]);
    let output = svg(source, &RenderOptions::default());
    assert!(output.contains(">-1e308<") && output.contains(">1e308<"));
}
