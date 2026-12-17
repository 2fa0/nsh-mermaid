//! Regression tests for NSH's resvg-backed `<Image>` pipeline: resvg ignores
//! `<foreignObject>` HTML labels, so the engine must emit `<text>` instead.

use nsh_mermaid::{MermaidTheme, RenderOptions, render_mermaid_uncached};

#[test]
fn html_labels_are_converted_to_svg_text_for_resvg() {
    let charts = [
        (
            "flowchart",
            "flowchart LR\n  A[Start] --> B{Ready?}\n  B -->|Yes| C[Done]",
        ),
        (
            "classDiagram",
            "classDiagram\n  class Order {\n    +String id\n    +total() Decimal\n  }",
        ),
        (
            "stateDiagram-v2",
            "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Done : finish",
        ),
        (
            "erDiagram",
            "erDiagram\n  USER ||--o{ ORDER : places\n  USER {\n    uuid id PK\n    string email\n  }",
        ),
        ("mindmap", "mindmap\n  root((Root))\n    Themes\n    Engine"),
        (
            "block-beta",
            "block-beta\n  columns 2\n  a[\"Client\"] b[\"Server\"]",
        ),
        ("kanban", "kanban\n  Todo\n    Task one\n    Task two"),
    ];

    for (name, src) in charts {
        let out = render_mermaid_uncached(src, &RenderOptions::with_theme(MermaidTheme::ZincLight))
            .unwrap_or_else(|e| panic!("{name} should render: {e}"));

        assert!(
            !out.svg().contains("<foreignObject"),
            "{name} still emits <foreignObject>, which resvg silently drops"
        );
        assert!(
            out.svg().contains("<text"),
            "{name} has no SVG <text> labels for resvg to draw"
        );
    }
}

#[test]
fn chinese_labels_preserve_svg_text_and_cjk_font_fallback() {
    let src = "flowchart LR\n  A[用户输入] -->|校验| B[核心引擎] --> C[渲染输出]";
    let out = render_mermaid_uncached(src, &RenderOptions::with_theme(MermaidTheme::TokyoNight))
        .expect("Chinese flowchart should render");

    assert!(!out.svg().contains("<foreignObject"));
    assert!(out.svg().contains("用户输入"));
    assert!(out.svg().contains("核心引擎"));
    assert!(out.svg().contains("PingFang SC"));
}

/// The native XY chart writes plain `<text>` and concrete colors, so `resvg` draws the same
/// chart the browser shows. Layout variants are covered so none of them regresses quietly.
#[test]
fn native_xy_charts_stay_resvg_safe_in_every_layout() {
    let charts = [
        (
            "vertical bars",
            "xychart-beta\n  title \"Sales\"\n  x-axis [Q1, Q2, Q3]\n  y-axis 0 --> 100\n  bar [30, 60, 90]",
        ),
        (
            "horizontal bars",
            "xychart-beta horizontal\n  x-axis [alpha, beta]\n  y-axis 0 --> 10\n  bar [3, 9]",
        ),
        (
            "mixed",
            "xychart-beta\n  x-axis [a, b, c]\n  y-axis 0 --> 10\n  bar [4, 8, 6]\n  line [3, 9, 5]",
        ),
        (
            "chinese",
            "xychart-beta\n  title \"月度活跃\"\n  x-axis [一月, 二月]\n  y-axis \"万人\" 0 --> 50\n  bar [12, 41]",
        ),
        (
            "transparent-dark",
            "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]",
        ),
    ];

    for (name, source) in charts {
        let options = RenderOptions::with_theme(MermaidTheme::TokyoNight)
            .transparent(name == "transparent-dark");
        let out = render_mermaid_uncached(source, &options)
            .unwrap_or_else(|err| panic!("{name} should render: {err}"));

        assert!(!out.svg().contains("<foreignObject"), "{name}");
        assert!(out.svg().contains("<text"), "{name} has no text labels");
        assert!(out.svg().contains("data-xychart-colors"), "{name}");
        assert!(
            !out.svg().contains("var(--"),
            "{name}: resvg drops CSS variables"
        );
        assert!(!out.svg().contains("color-mix("), "{name}");
        assert!(out.width() > 100.0 && out.height() > 100.0, "{name}");
        assert!(out.to_data_uri().starts_with("data:image/svg+xml;base64,"));
    }
}

/// Turning the native renderer off keeps Merman's chart path byte-for-byte available.
#[test]
fn xychart_native_can_be_turned_off() {
    let source = "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]";
    let merman = render_mermaid_uncached(
        source,
        &RenderOptions::with_theme(MermaidTheme::TokyoNight).xychart_native(false),
    )
    .expect("Merman renders the chart");
    assert!(!merman.svg().contains("data-xychart-colors"));

    let native =
        render_mermaid_uncached(source, &RenderOptions::with_theme(MermaidTheme::TokyoNight))
            .expect("native render");
    assert!(native.svg().contains("data-xychart-colors"));
    assert_ne!(native.svg(), merman.svg());
}

#[test]
fn horizontal_line_charts_with_flat_or_reversing_values_emit_finite_paths() {
    for source in [
        "xychart-beta horizontal\n  x-axis [A, B, C]\n  y-axis 0 --> 100\n  line [50, 50, 50]",
        "xychart-beta horizontal\n  x-axis [A, B, C]\n  y-axis 0 --> 100\n  line [10, 50, 10]",
    ] {
        let diagram =
            render_mermaid_uncached(source, &RenderOptions::with_theme(MermaidTheme::TokyoNight))
                .expect("horizontal line chart renders");
        assert!(!diagram.svg().contains("NaN"), "{}", diagram.svg());
        assert!(!diagram.svg().contains("inf"), "{}", diagram.svg());
        assert!(diagram.svg().contains("<path d=\"M"), "{}", diagram.svg());
    }
}

#[test]
fn mixed_bar_and_multi_line_interactive_tooltips_keep_line_labels() {
    let source = "xychart-beta\n  x-axis [Jan, Feb]\n  y-axis 0 --> 30\n  bar [10, 20]\n  line [5, 15]\n  line [8, 12]";
    let diagram = render_mermaid_uncached(
        source,
        &RenderOptions::with_theme(MermaidTheme::TokyoNight).interactive(true),
    )
    .expect("mixed interactive chart renders");
    assert!(diagram.svg().contains(">Line 1<"), "{}", diagram.svg());
    assert!(diagram.svg().contains(">Line 2<"), "{}", diagram.svg());
    assert!(!diagram.svg().contains(">Line 3<"), "{}", diagram.svg());
}

#[test]
fn horizontal_multi_line_interactive_groups_by_category() {
    let source = "xychart-beta horizontal\n  x-axis [Alpha, Beta]\n  y-axis 0 --> 100\n  line [20, 60]\n  line [40, 20]";
    let diagram = render_mermaid_uncached(
        source,
        &RenderOptions::with_theme(MermaidTheme::TokyoNight).interactive(true),
    )
    .expect("horizontal multi-line interactive chart renders");
    assert_eq!(
        diagram.svg().matches("class=\"xychart-dot-group\"").count(),
        2,
        "one hover group per category: {}",
        diagram.svg()
    );
    assert!(
        diagram.svg().contains("<title>Alpha: 20 · 40</title>"),
        "{}",
        diagram.svg()
    );
    assert!(
        diagram.svg().contains("<title>Beta: 60 · 20</title>"),
        "{}",
        diagram.svg()
    );
}
