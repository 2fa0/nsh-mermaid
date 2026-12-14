use nsh_mermaid::{
    MermaidTheme, RenderError, clear_render_cache, render_mermaid_svg,
    render_mermaid_svg_uncached,
};

#[test]
fn renders_flowchart_to_svg_and_data_uri() {
    clear_render_cache();
    let src = r#"
flowchart TD
    A[User Prompt] --> B{Agent Loop}
    B -->|Tool| C[Native Rust]
    B -->|Done| D[Render Mermaid]
"#;

    let rendered = render_mermaid_svg(src, MermaidTheme::Default).expect("flowchart should render");
    assert!(rendered.svg.contains("<svg"), "expected SVG markup");
    assert!(
        rendered.data_uri.starts_with("data:image/svg+xml;base64,"),
        "expected base64 SVG data URI"
    );
    assert!(rendered.width > 0.0);
    assert!(rendered.height > 0.0);
}

#[test]
fn renders_sequence_diagram_with_dark_theme() {
    let src = r#"
sequenceDiagram
    participant U as User
    participant A as Agent
    U->>A: Render diagram
    A-->>U: Native SVG
"#;

    let rendered =
        render_mermaid_svg_uncached(src, MermaidTheme::Dark).expect("sequence diagram should render");
    assert!(rendered.svg.contains("<svg"));
    assert!(rendered.width > 0.0);
    assert!(rendered.height > 0.0);
}

#[test]
fn returns_empty_source_error() {
    let err = render_mermaid_svg("   \n\t ", MermaidTheme::Default).unwrap_err();
    assert_eq!(err, RenderError::EmptySource);
}

#[test]
fn caches_identical_diagram_requests() {
    clear_render_cache();
    let src = "stateDiagram-v2\n    [*] --> Idle\n    Idle --> Running";
    let first = render_mermaid_svg(src, MermaidTheme::Neutral).expect("first render");
    let second = render_mermaid_svg(src, MermaidTheme::Neutral).expect("cached render");
    assert_eq!(first, second);
}
