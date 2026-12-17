//! Tests for custom SVG style overrides (`custom_css`, `stroke_width`, `border_radius`,
//! `font_size`, `font_weight`, `opacity`), backdrop protection, and cache separation.

use nsh_mermaid::svg::apply_svg_styles;
use nsh_mermaid::{
    MermaidTheme, RenderOptions, SvgStyleOptions, clear_render_cache, render_mermaid,
    render_mermaid_uncached,
};

/// A custom rule that contradicts a typed one is not an error: both are emitted, the typed
/// first, so the custom rule wins by cascade order. This is what "the custom rule wins" means
/// for a conflict, and the test pins the order rather than trusting it.
#[test]
fn a_conflicting_custom_rule_comes_after_the_typed_one() {
    let out = apply_svg_styles(
        "<svg></svg>",
        &SvgStyleOptions::default()
            .font_size(12.0)
            .font_weight(700)
            .opacity(0.5)
            .custom_css("text { font-size: 20px; opacity: 1; }"),
    );
    let typed = out.find("font-size: 12px").expect("typed rule emitted");
    let custom = out
        .find("text { font-size: 20px; opacity: 1; }")
        .expect("custom rule emitted");
    assert!(typed < custom, "the custom rule must come last: {out}");
    // The typed rules still describe the same element, so the pair is a real conflict.
    assert!(out.contains("font-weight: 700;"));
    assert!(out.contains("svg { opacity: 0.5; }"));
}

#[test]
fn injects_custom_css_and_typed_style_overrides() {
    let src = "flowchart LR\n  A[Alpha] --> B[Beta]";
    let opts = RenderOptions::with_theme(MermaidTheme::TokyoNight)
        .stroke_width(2.0)
        .font_size(14.0)
        .border_radius(8.0)
        .custom_css(".node rect { filter: none; }");

    let rendered = render_mermaid_uncached(src, &opts).expect("styled diagram should render");
    assert!(rendered.svg().contains("<style type=\"text/css\">"));
    assert!(rendered.svg().contains(
        "path, line, polyline, polygon, rect[data-nsh-stroke], circle, ellipse { stroke-width: 2px !important; }"
    ));
    assert!(rendered.svg().contains("font-size:14px;"));
    assert!(rendered.svg().contains(".node rect { filter: none; }"));
    assert!(rendered.svg().contains("rx=\"8\""));
    assert!(rendered.svg().contains("ry=\"8\""));
}

#[test]
fn typed_rect_styles_preserve_custom_canvas_backdrop() {
    let raw = concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">"#,
        r##"<rect data-nsh-backdrop="true" x="0" y="0" width="100" height="100" fill="#18181b"/>"##,
        r#"<rect class="basic label-container" x="10" y="10" width="40" height="20" rx="2"/>"#,
        "</svg>"
    );
    let custom_css = "rect[data-nsh-backdrop] { stroke: red; stroke-width: 2px; }";
    let styled = apply_svg_styles(
        raw,
        &SvgStyleOptions::default()
            .border_radius(10.0)
            .stroke_width(8.0)
            .custom_css(custom_css),
    );

    assert!(
        styled.contains(
            r##"<rect data-nsh-backdrop="true" x="0" y="0" width="100" height="100" fill="#18181b"/>"##
        ),
        "backdrop rect must remain unrounded and outside the typed stroke rule"
    );
    assert!(
        styled.contains(
            r#"<rect class="basic label-container" x="10" y="10" width="40" height="20" rx="10" ry="10" data-nsh-stroke="true"/>"#
        ),
        "node rect should receive corner radii and match the typed stroke selector"
    );
    assert!(styled.contains(custom_css));
}

#[test]
fn sanitizes_closing_style_tag_in_custom_css() {
    let raw = r#"<svg viewBox="0 0 100 50"><g/></svg>"#;
    let styled = apply_svg_styles(
        raw,
        &SvgStyleOptions::default()
            .font_weight(600)
            .opacity(0.9)
            .custom_css("text { fill: red; }</style><script>alert(1)</script>"),
    );
    assert!(styled.contains("font-weight: 600;"));
    assert!(styled.contains("opacity: 0.9;"));
    assert!(!styled.contains("</style><script>"));
    assert!(styled.contains("&lt;/style&gt;"));
}

#[test]
fn cache_separates_distinct_svg_style_overrides() {
    clear_render_cache();
    let src = "flowchart TD\n  A --> B";
    let plain = render_mermaid(src, &RenderOptions::with_theme(MermaidTheme::ZincLight))
        .expect("plain render");
    let custom = render_mermaid(
        src,
        &RenderOptions::with_theme(MermaidTheme::ZincLight)
            .stroke_width(2.5)
            .border_radius(6.0),
    )
    .expect("styled render");

    assert_ne!(plain.svg(), custom.svg());
    assert!(custom.svg().contains("stroke-width: 2.5px !important;"));
}

#[test]
fn applies_font_size_before_layout_and_serializes_custom_css_as_xml_text() {
    let src = "flowchart LR\nA[Start] --> B[Done]";
    let opts = RenderOptions::with_theme(MermaidTheme::TokyoNight);
    let base = render_mermaid_uncached(src, &opts).unwrap();
    let styled = render_mermaid_uncached(
        src,
        &opts
            .font_size(42.0)
            .custom_css(r#"text { font-family: "A&B"; }"#),
    )
    .unwrap();
    assert!(styled.height() > base.height());
    assert!(styled.svg().contains("font-size:42px;"));
    assert!(styled.svg().contains(r#"font-family: "A&amp;B";"#));
}

#[test]
fn family_recoloring_preserves_the_final_backdrop_and_user_css() {
    let source = "journey\n title Demo\n section Step\n First: 4: User";
    let styled = render_mermaid_uncached(
        source,
        &RenderOptions::mono("#000000", "#ffffff").custom_css("text { fill: #ffffff; }"),
    )
    .unwrap();
    let backdrop = styled
        .svg()
        .split_once("<rect data-nsh-backdrop")
        .unwrap()
        .1;
    assert!(
        backdrop
            .split_once('>')
            .unwrap()
            .0
            .contains(r##"fill="#000000""##)
    );
    assert!(styled.svg().contains("text { fill: #ffffff; }"));
}

#[test]
fn uses_chart_specific_label_sizes() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight).font_size(42.0);
    let xy = "xychart-beta\n title Test\n x-axis [A, B]\n bar [2, 3]";
    let xy = render_mermaid_uncached(xy, &options).unwrap();
    let (before_label, _) = xy.svg().split_once(">A</text>").unwrap();
    assert!(
        before_label
            .rsplit_once("<text ")
            .unwrap()
            .1
            .contains(r#"font-size="42""#)
    );

    let gantt =
        "gantt\n title Plan\n dateFormat YYYY-MM-DD\n section Phase\n Item : 2026-12-01, 3d";
    let gantt = render_mermaid_uncached(gantt, &options).unwrap();
    let (before_label, _) = gantt.svg().split_once(">Item </text>").unwrap();
    assert!(
        before_label
            .rsplit_once("<text ")
            .unwrap()
            .1
            .contains(r#"font-size="42""#)
    );
}

#[test]
fn uses_the_same_xy_sizes_for_layout_and_paint() {
    let directives = [
        r#"%%{init: {"xyChart":{"titleFontSize":16,"xAxis":{"labelFontSize":12}}}}%%"#,
        r#"%%{init: {
            "xyChart": {
                "titleFontSize": 16,
                "xAxis": {"labelFontSize": 12}
            }
        }}%%"#,
    ];
    let chart = r#"xychart-beta
    title Plan
    x-axis ["January Report", "February Report"]
    bar [2, 3]"#;
    let opts = RenderOptions::with_theme(MermaidTheme::TokyoNight).font_size(42.0);
    for directive in directives {
        let source = format!("{directive}\n{chart}");
        let rendered = render_mermaid_uncached(&source, &opts).unwrap();
        let svg = rendered.svg();

        for (label, size) in [("Plan", 16), ("January Report", 12), ("3", 42)] {
            let (before, _) = svg.split_once(&format!(">{label}</text>")).unwrap();
            let attrs = before.rsplit_once("<text ").unwrap().1;
            assert!(
                attrs.contains(&format!(r#"font-size="{size}""#)),
                "{label}: {attrs}"
            );
        }
        assert!(!svg.contains("text, tspan { font-size:"));
    }
}
