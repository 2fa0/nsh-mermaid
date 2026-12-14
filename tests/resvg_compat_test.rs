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
            !out.svg.contains("<foreignObject"),
            "{name} still emits <foreignObject>, which resvg silently drops"
        );
        assert!(
            out.svg.contains("<text"),
            "{name} has no SVG <text> labels for resvg to draw"
        );
    }
}

#[test]
fn chinese_labels_preserve_svg_text_and_cjk_font_fallback() {
    let src = "flowchart LR\n  A[用户输入] -->|校验| B[核心引擎] --> C[渲染输出]";
    let out = render_mermaid_uncached(src, &RenderOptions::with_theme(MermaidTheme::TokyoNight))
        .expect("Chinese flowchart should render");

    assert!(!out.svg.contains("<foreignObject"));
    assert!(out.svg.contains("用户输入"));
    assert!(out.svg.contains("核心引擎"));
    assert!(out.svg.contains("PingFang SC"));
}
