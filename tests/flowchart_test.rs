//! End-to-end flowchart integration tests modeled after `beautiful-mermaid/src/__tests__/integration.test.ts`.
//! Covers directions, all 12 node shapes, edge styles, subgraphs, inline styles, multiline labels,
//! XML entity decoding, YAML frontmatter, and layout spacing.

use nsh_mermaid::{
    MermaidTheme, RenderOptions, decode_xml_entities, render_mermaid_svg_uncached,
    render_mermaid_uncached,
};

#[test]
fn renders_basic_flowchart_with_labeled_nodes_and_edges() {
    let src = r#"
flowchart TD
    A[Start] -->|Yes| B[Approve]
    A -->|No| C[Reject]
"#;
    let out = render_mermaid_uncached(src, &RenderOptions::with_theme(MermaidTheme::ZincLight))
        .expect("basic flowchart should render");
    assert!(out.svg().contains("<svg"));
    assert!(out.svg().contains("</svg>"));
    assert!(out.svg().contains("Start"));
    assert!(out.svg().contains("Approve"));
    assert!(out.svg().contains("Reject"));
    assert!(out.svg().contains("Yes"));
    assert!(out.svg().contains("No"));
    assert!(out.width() > 0.0 && out.height() > 0.0);
}

#[test]
fn respects_all_five_flowchart_directions() {
    let lr =
        render_mermaid_svg_uncached("graph LR\n  A --> B --> C --> D", MermaidTheme::ZincLight)
            .expect("LR should render");
    let td =
        render_mermaid_svg_uncached("graph TD\n  A --> B --> C --> D", MermaidTheme::ZincLight)
            .expect("TD should render");

    assert!(
        lr.width() > td.width(),
        "LR chain should be wider than TD chain"
    );
    assert!(
        td.height() > lr.height(),
        "TD chain should be taller than LR chain"
    );

    for dir in ["TB", "BT", "RL"] {
        let src = format!("flowchart {dir}\n  A[One] --> B[Two]");
        let out = render_mermaid_svg_uncached(&src, MermaidTheme::ZincDark)
            .unwrap_or_else(|e| panic!("direction {dir} failed: {e}"));
        assert!(out.svg().contains("<svg"));
        assert!(out.width() > 0.0 && out.height() > 0.0);
    }
}

#[test]
fn renders_all_12_flowchart_node_shapes_combined() {
    let src = r#"
graph LR
    A[Rectangle] --> B(Rounded)
    B --> C{Diamond}
    C --> D([Stadium])
    D --> E((Circle))
    E --> F[[Subroutine]]
    F --> G(((DoubleCircle)))
    G --> H{{Hexagon}}
    H --> I[(Cylinder)]
    I --> J>Flag]
    J --> K[/Trapezoid\]
    K --> L[\TrapAlt/]
"#;
    let out = render_mermaid_svg_uncached(src, MermaidTheme::TokyoNight)
        .expect("all 12 node shapes should render");

    for label in [
        "Rectangle",
        "Rounded",
        "Diamond",
        "Stadium",
        "Circle",
        "Subroutine",
        "DoubleCircle",
        "Hexagon",
        "Cylinder",
        "Flag",
        "Trapezoid",
        "TrapAlt",
    ] {
        assert!(out.svg().contains(label), "missing shape label {label}");
    }
}

#[test]
fn renders_all_edge_styles_bidirectional_parallel_and_self_loops() {
    let src = r#"
flowchart TD
    A[Solid] -->|solid| B[Dotted]
    B -.->|dotted| C[Thick]
    C ==>|thick| D[NoArrow]
    D --- E[BiDir]
    E <--> F[Parallel]
    G & H --> F
    F -->|retry| F
"#;
    let out = render_mermaid_svg_uncached(src, MermaidTheme::CatppuccinMocha)
        .expect("all edge variants should render");
    assert!(out.svg().contains("solid"));
    assert!(out.svg().contains("dotted"));
    assert!(out.svg().contains("thick"));
    assert!(out.svg().contains("retry"));
}

#[test]
fn renders_nested_subgraphs_and_empty_subgraphs() {
    let nested = r#"
flowchart TD
    subgraph Outer [Outer Cluster]
        subgraph Middle [Middle Cluster]
            subgraph Inner [Inner Cluster]
                A[Deep Node] --> B[Also Deep]
            end
        end
    end
    C[Outside] --> A
"#;
    let out = render_mermaid_svg_uncached(nested, MermaidTheme::Nord)
        .expect("3-level nested subgraphs should render");
    for label in [
        "Outer Cluster",
        "Middle Cluster",
        "Inner Cluster",
        "Deep Node",
        "Outside",
    ] {
        assert!(out.svg().contains(label), "missing subgraph label {label}");
    }

    let empty_sg = r#"
flowchart TD
    subgraph EmptyGroup
    end
    A[Alpha] --> B[Beta]
"#;
    let out_empty = render_mermaid_svg_uncached(empty_sg, MermaidTheme::ZincLight)
        .expect("empty subgraph should not crash");
    assert!(out_empty.svg().contains("<svg"));
}

#[test]
fn renders_inline_styles_classdef_and_linkstyle() {
    let src = r#"
flowchart LR
    A[Success]:::ok --> B[Warning]
    classDef ok fill:#22c55e,stroke:#15803d,color:#ffffff
    style B fill:#f59e0b,stroke:#b45309
    linkStyle 0 stroke:#ef4444,stroke-width:2px
"#;
    let out = render_mermaid_svg_uncached(src, MermaidTheme::GithubDark)
        .expect("styled flowchart should render");
    assert!(out.svg().contains("Success"));
    assert!(out.svg().contains("Warning"));

    // The labels proving the source parsed say nothing about the styles being applied. Merman
    // writes classDef/style as inline `style="fill:… !important"`, so look for either form.
    let lower = out.svg().to_ascii_lowercase();
    let has_paint = |chunk: &str, property: &str, value: &str| {
        chunk.contains(&format!("{property}=\"{value}\""))
            || chunk.contains(&format!("{property}:{value}"))
    };
    let chunks: Vec<&str> = lower
        .split("<path")
        .chain(lower.split("<rect"))
        .chain(lower.split("<polygon"))
        .collect();

    assert!(
        chunks
            .iter()
            .any(|chunk| has_paint(chunk, "fill", "#22c55e")
                && has_paint(chunk, "stroke", "#15803d")),
        "classDef ok must reach a node shape"
    );
    assert!(
        chunks
            .iter()
            .any(|chunk| has_paint(chunk, "fill", "#f59e0b")
                && has_paint(chunk, "stroke", "#b45309")),
        "style B must reach a node shape"
    );

    // The edge carries the linkStyle color and width, not just the label.
    assert!(
        chunks.iter().any(|chunk| {
            has_paint(chunk, "stroke", "#ef4444")
                && (chunk.contains("stroke-width=\"2\"")
                    || chunk.contains("stroke-width=\"2px\"")
                    || chunk.contains("stroke-width:2"))
        }),
        "linkStyle must reach the edge path"
    );
}

#[test]
fn decodes_xml_entities_before_rendering() {
    assert_eq!(
        decode_xml_entities("A[Vec&lt;String&gt;] --&gt; B[&quot;OK&quot; &amp; &#39;Done&#x27;]"),
        r#"A[Vec<String>] --> B["OK" & 'Done']"#
    );

    let escaped_src = "flowchart LR\n  A[Start] --&gt; B[End]";
    let out = render_mermaid_svg_uncached(escaped_src, MermaidTheme::ZincLight)
        .expect("XML-escaped arrow should decode and render");
    assert!(out.svg().contains("Start"));
    assert!(out.svg().contains("End"));
}

#[test]
fn renders_flowchart_with_yaml_frontmatter_and_spacing_options() {
    let src =
        "---\ntitle: Spaced Pipeline\n---\nflowchart LR\n  A[Ingest] --> B[Transform] --> C[Store]";
    let compact = render_mermaid_uncached(
        src,
        &RenderOptions::with_theme(MermaidTheme::GithubLight)
            .node_spacing(20.0)
            .layer_spacing(20.0),
    )
    .expect("compact spaced flowchart should render");

    let wide = render_mermaid_uncached(
        src,
        &RenderOptions::with_theme(MermaidTheme::GithubLight)
            .node_spacing(80.0)
            .layer_spacing(100.0),
    )
    .expect("wide spaced flowchart should render");

    assert!(compact.svg().contains("Ingest"));
    assert!(wide.svg().contains("Store"));
    assert!(wide.width() >= compact.width());
}

#[test]
fn accepts_native_mermaid_entities_in_quoted_labels() {
    let source = r#"flowchart LR
A["literal &quot;quote&quot;"] --> B"#;
    let out = render_mermaid_svg_uncached(source, MermaidTheme::Default).unwrap();
    assert!(out.svg().contains("literal"));
    assert!(out.svg().contains("quote"));
    assert!(out.svg().contains("flowchart-link"));
}

#[test]
fn host_defaults_and_source_init_apply_together() {
    let source = "%%{init: {flowchart: {curve: 'linear'}}}%%\nflowchart LR\nA[Start] --> B[Done]";
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight);
    let tight = render_mermaid_uncached(source, &options.clone().layer_spacing(20.0)).unwrap();
    let wide = render_mermaid_uncached(source, &options.clone().layer_spacing(150.0)).unwrap();
    assert!(wide.width() > tight.width());
    assert!(wide.svg().contains(r##"fill="#1a1b26""##));
    assert!(wide.svg().contains(r##"fill="#a9b1d6""##));

    let authored = source.replacen("curve: 'linear'", "curve: 'linear', rankSpacing: 80", 1);
    let tight = render_mermaid_uncached(&authored, &options.clone().layer_spacing(20.0)).unwrap();
    let wide = render_mermaid_uncached(&authored, &options.clone().layer_spacing(150.0)).unwrap();
    assert_eq!(wide.width(), tight.width());

    let forest = source.replacen("flowchart: {", "theme: 'forest', flowchart: {", 1);
    let overridden = render_mermaid_uncached(&forest, &options).unwrap();
    assert!(!overridden.svg().contains("#a9b1d6"));
    assert!(overridden.svg().contains("data-nsh-backdrop"));
    assert!(!overridden.svg().contains(r##"fill="#1a1b26""##));
}

#[test]
fn decodes_markup_delimiters_but_keeps_native_quoted_text() {
    for (label, connector, expected) in [
        (r#"&quot;ACME, Inc.&quot;"#, "-->", "ACME, Inc."),
        (r#"&quot;array[0]&quot;"#, "-->", "array[0]"),
        (
            r#""literal &quot;quote&quot;""#,
            "--&gt;",
            "literal \"quote\"",
        ),
        (
            r#""nested [&quot;label&quot;]""#,
            "-->",
            "nested [\"label\"]",
        ),
    ] {
        let source = format!("flowchart LR\nA[{label}] {connector} B");
        let out = render_mermaid_svg_uncached(&source, MermaidTheme::Default).unwrap();
        assert!(
            out.svg().contains(&format!(">{expected}</text>")),
            "missing exact label {expected}"
        );
        assert!(out.svg().contains("flowchart-link"));
    }
}

#[test]
fn decodes_escaped_edges_after_metadata_with_unpaired_quotes() {
    for source in [
        "flowchart LR\n%% A note says \"hello\nA --&gt; B",
        "---\ntitle: Height in 2\" units\n---\nflowchart LR\nA --&gt; B",
        "%%{init: {themeVariables: {fontFamily: 'A\" B'}}}%%\nflowchart LR\nA --&gt; B",
    ] {
        let diagram = render_mermaid_svg_uncached(source, MermaidTheme::Default).unwrap();
        assert!(diagram.svg().contains("flowchart-link"));
    }
}
