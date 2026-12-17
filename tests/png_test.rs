//! PNG export: decoded output, scales, backgrounds, and the limits that refuse a raster
//! before allocating it.

#![cfg(feature = "png")]

use nsh_mermaid::{MermaidTheme, PngError, RenderOptions, render_mermaid_uncached};

fn render(source: &str, transparent: bool) -> nsh_mermaid::RenderedDiagram {
    let options = RenderOptions::with_theme(MermaidTheme::ZincLight).transparent(transparent);
    render_mermaid_uncached(source, &options).expect("diagram renders")
}

struct Decoded {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Decoded {
    fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let offset = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[offset],
            self.rgba[offset + 1],
            self.rgba[offset + 2],
            self.rgba[offset + 3],
        ]
    }
}

fn decode(bytes: &[u8]) -> Decoded {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG header");
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).expect("valid PNG data");
    rgba.truncate(info.buffer_size());
    assert_eq!(
        info.color_type,
        png::ColorType::Rgba,
        "PNG export keeps an alpha channel"
    );
    Decoded {
        width: info.width,
        height: info.height,
        rgba,
    }
}

#[test]
fn a_transparent_diagram_keeps_transparent_corners() {
    let diagram = render("flowchart LR\n  A[Start] --> B[Done]", true);
    let png = diagram.to_png(1.0).expect("PNG is produced");
    let decoded = decode(&png);

    assert_eq!(decoded.width, diagram.width().ceil() as u32);
    assert_eq!(decoded.height, diagram.height().ceil() as u32);
    assert_eq!(decoded.pixel(0, 0)[3], 0, "the corner stays transparent");

    let drawn = (0..decoded.height)
        .flat_map(|y| (0..decoded.width).map(move |x| (x, y)))
        .filter(|&(x, y)| decoded.pixel(x, y)[3] > 0)
        .count();
    assert!(drawn > 0, "the diagram itself is drawn");
}

#[test]
fn an_opaque_diagram_fills_its_canvas() {
    let diagram = render("flowchart LR\n  A[Start] --> B[Done]", false);
    let png = diagram.to_png(1.0).expect("PNG is produced");
    let decoded = decode(&png);
    assert_eq!(decoded.pixel(0, 0)[3], 255, "the canvas is opaque");
}

#[test]
fn scale_multiplies_both_dimensions() {
    let diagram = render("flowchart LR\n  A[Start] --> B[Done]", true);
    for (scale, factor) in [(1.0, 1.0), (1.5, 1.5), (2.0, 2.0)] {
        let decoded = decode(&diagram.to_png(scale).expect("PNG is produced"));
        assert_eq!(decoded.width, (diagram.width() * factor).ceil() as u32);
        assert_eq!(decoded.height, (diagram.height() * factor).ceil() as u32);
    }
}

#[test]
fn scales_are_validated() {
    let diagram = render("flowchart LR\n  A --> B", true);
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            diagram.to_png(scale),
            Err(PngError::InvalidScale),
            "scale {scale} must be refused"
        );
    }
}

#[test]
fn chinese_labels_produce_a_non_empty_raster() {
    // Automatic check: the raster is produced and has content. Whether the glyphs are the
    // right ones is a font question — see the manual comparison note in docs/compatibility.md.
    let diagram = render("flowchart LR\n  开始 --> 结束", true);
    let png = diagram.to_png(2.0).expect("PNG is produced");
    let decoded = decode(&png);
    let drawn = (0..decoded.height)
        .flat_map(|y| (0..decoded.width).map(move |x| (x, y)))
        .filter(|&(x, y)| decoded.pixel(x, y)[3] > 0)
        .count();
    assert!(
        drawn > (decoded.width * decoded.height / 100) as usize,
        "text and shapes cover more than a stray pixel"
    );
}

/// The glyphs themselves, not just "some pixels were drawn": two labels of the same width
/// and the same layout must differ where the characters differ. A host with no CJK font draws
/// every one of them with the same fallback box, so the two rasters would be identical.
#[test]
fn chinese_glyphs_are_actually_drawn() {
    let first = render("flowchart LR\n  A[开始] --> B[完成]", true);
    let second = render("flowchart LR\n  A[甲乙] --> B[完成]", true);
    assert_eq!(
        (first.width(), first.height()),
        (second.width(), second.height()),
        "the two sources must keep the same layout for the comparison to mean anything"
    );

    let first = decode(&first.to_png(2.0).expect("PNG is produced"));
    let second = decode(&second.to_png(2.0).expect("PNG is produced"));
    assert_eq!((first.width, first.height), (second.width, second.height));

    let differing = (0..first.height)
        .flat_map(|y| (0..first.width).map(move |x| (x, y)))
        .filter(|&(x, y)| first.pixel(x, y) != second.pixel(x, y))
        .count();
    assert!(
        differing > (first.width * first.height / 1000) as usize,
        "different characters must draw differently ({differing} pixels); \
         a host without a CJK font draws both as the same fallback box, \
         so install one (for example `fonts-noto-cjk`) to run this check"
    );
}

/// The native XY chart has to survive the same rasterizer the host uses: opaque, with real
/// ink and the series colors present in the pixels.
#[test]
fn a_native_xy_chart_rasterizes_with_its_series_colors() {
    let source = "xychart-beta\n  title \"Revenue\"\n  x-axis [Q1, Q2, Q3]\n  y-axis 0 --> 100\n  bar [30, 60, 90]\n  line [45, 55, 95]";
    let diagram = render(source, false);
    assert!(
        diagram.svg().contains("data-xychart-colors"),
        "{}",
        diagram.svg()
    );

    for scale in [1.0, 2.0] {
        let png = diagram.to_png(scale).expect("native XY chart rasterizes");
        let decoded = decode(&png);
        assert_eq!(decoded.width, (diagram.width() * scale).ceil() as u32);
        assert_eq!(decoded.pixel(0, 0)[3], 255, "the canvas is opaque");

        let mut distinct = std::collections::HashSet::new();
        for y in 0..decoded.height {
            for x in 0..decoded.width {
                distinct.insert(decoded.pixel(x, y));
            }
        }
        assert!(
            distinct.len() > 16,
            "the chart drew almost nothing: {distinct:?}"
        );
    }
}

/// CJK labels go through `<text>`, so a native chart with Chinese labels keeps them as ink
/// instead of dropping the labels a browser-only path would.
#[test]
fn a_native_xy_chart_keeps_cjk_labels() {
    let source = "xychart-beta\n  title \"月度活跃\"\n  x-axis [一月, 二月]\n  y-axis \"万人\" 0 --> 50\n  bar [12, 41]";
    let diagram = render(source, false);
    assert!(diagram.svg().contains("月度活跃"));
    assert!(diagram.svg().contains("一月"));
    let png = diagram.to_png(1.0).expect("PNG is produced");
    assert!(!decode(&png).rgba.is_empty());
}

/// `resvg` cannot resolve CSS variables, so the PNG path refuses them rather than drawing a
/// diagram with missing fills.
#[test]
fn png_export_refuses_css_variable_output() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight)
        .color_mode(nsh_mermaid::SvgColorMode::CssVars);
    let diagram = render_mermaid_uncached("xychart-beta\n  x-axis [a, b]\n  bar [1, 2]", &options)
        .expect("diagram renders");
    assert!(diagram.svg().contains("var(--"));
    assert_eq!(diagram.to_png(1.0).unwrap_err(), PngError::CssVariables);
}

/// Interactive tooltips are hidden by a presentation attribute, not only by CSS: a rasterizer
/// that ignores `<style>` would otherwise bake every tooltip onto the chart.
#[test]
fn interactive_tooltips_do_not_leak_into_a_png() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight).interactive(true);
    let diagram = render_mermaid_uncached(
        "xychart-beta\n  x-axis [a, b]\n  y-axis 0 --> 10\n  bar [4, 8]",
        &options,
    )
    .expect("interactive chart renders");
    let tooltip_elements = diagram.svg().matches("class=\"xychart-tip").count();
    assert!(tooltip_elements > 0);
    assert_eq!(
        tooltip_elements,
        diagram.svg().matches("opacity=\"0\"").count(),
        "every tooltip element must stay hidden when CSS is ignored: {}",
        diagram.svg()
    );
    let png = diagram
        .to_png(1.0)
        .expect("interactive SVG still rasterizes");
    assert!(!decode(&png).rgba.is_empty());
}

/// §5 of the second review: a single-point series next to a long one kept only its `M` command,
/// so nothing was drawn. Its marker must survive into the raster too.
#[test]
fn a_single_point_series_leaves_a_marker_in_the_png() {
    // Different first values keep the two series apart, so sampling one cannot pass by accident
    // because the other series happens to be there.
    let source = "xychart-beta\n  line [2]\n  line [1,2,3,4,5,6,7,8,9,10,11,12,13]";
    let diagram = render(source, false);
    // The dot grid also emits `<circle>`, with r="1.5"; a data marker is r="5" and carries its
    // value. Picking the first circle sampled graph paper and proved nothing.
    let marker = diagram
        .svg()
        .split("<circle ")
        .find(|chunk| chunk.contains("r=\"5\"") && chunk.contains("data-value="))
        .expect("the lone point keeps a data marker");
    let marker = marker.split('>').next().unwrap_or_default();
    assert!(
        marker.contains(r#"data-value="2""#),
        "the marker belongs to the single-point series: {marker}"
    );
    let attribute = |name: &str| -> f32 {
        marker
            .split_once(&format!("{name}=\""))
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(value, _)| value.parse().expect("numeric attribute"))
            .unwrap_or_else(|| panic!("{name} on {marker}"))
    };
    let cx = attribute("cx");
    let cy = attribute("cy");

    // The padded viewBox tells us where chart-local (0,0) landed in the raster.
    let viewbox = diagram
        .svg()
        .split_once("viewBox=\"")
        .map(|(_, rest)| rest.split('"').next().unwrap_or_default())
        .expect("a viewBox");
    let min: Vec<f32> = viewbox
        .split_whitespace()
        .take(2)
        .map(|value| value.parse().expect("numeric viewBox"))
        .collect();
    assert_eq!(min.len(), 2);

    let decoded = decode(&diagram.to_png(1.0).expect("PNG is produced"));
    let x = (cx - min[0]).round() as u32;
    let y = (cy - min[1]).round() as u32;
    let marker = decoded.pixel(x, y);
    let backdrop = decoded.pixel(decoded.width - 3, 2);
    assert!(
        marker != backdrop,
        "the marker must be painted at ({x},{y}): {marker:?} vs backdrop {backdrop:?}"
    );
}

/// A larger font size must still rasterize: the layout reserves the space it asks for.
#[test]
fn a_native_xy_chart_at_a_large_font_size_still_rasterizes() {
    let options = RenderOptions::with_theme(MermaidTheme::ZincLight).font_size(42.0);
    let diagram = render_mermaid_uncached(
        "xychart-beta\n  title \"月度活跃\"\n  x-axis [\"一月\", \"二月\"]\n  y-axis \"万人\" 0 --> 50\n  bar [12, 41]",
        &options,
    )
    .expect("large-font chart renders");
    assert!(diagram.svg().contains("font-size=\"42\""));
    let png = diagram.to_png(1.0).expect("large-font chart rasterizes");
    assert!(!decode(&png).rgba.is_empty());
}

#[test]
fn resolved_diagram_with_css_text_in_labels_still_exports_png() {
    let source = "flowchart LR\n  A[\"var(--bg)\"] --> B[\"color-mix(in srgb, red, blue)\"]";
    let diagram = render(source, false);
    assert!(diagram.svg().contains("var(--bg)"));
    let png = diagram
        .to_png(1.0)
        .expect("Resolved diagram with CSS text in labels must export PNG");
    assert!(!decode(&png).rgba.is_empty());
}
