//! End-to-end integration tests across all major Mermaid diagram families
//! (Sequence, State, Class, ER, XYChart, Pie, Gantt, GitGraph, Mindmap, QuadrantChart)
//! plus full 15-theme matrix coverage.

use nsh_mermaid::{
    DiagramType, MermaidTheme, RenderOptions, detect_diagram_type, render_mermaid_svg_uncached,
    render_mermaid_uncached,
};

#[test]
fn detects_all_major_diagram_types_including_with_frontmatter_and_comments() {
    let cases = [
        ("flowchart TD\n  A --> B", DiagramType::Flowchart),
        ("graph LR; A --> B", DiagramType::Flowchart),
        ("stateDiagram-v2\n  [*] --> Idle", DiagramType::State),
        ("sequenceDiagram\n  A->>B: Hi", DiagramType::Sequence),
        ("classDiagram\n  class Foo", DiagramType::Class),
        ("erDiagram\n  USER ||--o{ ORDER : places", DiagramType::Er),
        (
            "xychart-beta\n  x-axis [A, B]\n  bar [1, 2]",
            DiagramType::XYChart,
        ),
        ("pie title Pets\n  \"Dogs\" : 80", DiagramType::Pie),
        ("gantt\n  title Plan", DiagramType::Gantt),
        ("gitGraph\n  commit", DiagramType::GitGraph),
        ("mindmap\n  root((Core))", DiagramType::Mindmap),
        (
            "quadrantChart\n  title Priority",
            DiagramType::QuadrantChart,
        ),
        ("timeline\n  title History", DiagramType::Timeline),
        ("journey\n  title Trip", DiagramType::Journey),
        ("C4Context\n  Person(a, \"A\", \"x\")", DiagramType::C4),
        (
            "---\ntitle: With Frontmatter\n---\n%% comment\nsequenceDiagram\n  A->>B: ok",
            DiagramType::Sequence,
        ),
        ("unknown syntax", DiagramType::Other),
    ];

    for (src, expected) in cases {
        assert_eq!(detect_diagram_type(src), expected, "failed for: {src}");
    }
}

#[test]
fn renders_rich_sequence_diagram_with_blocks_activation_and_notes() {
    let src = r#"
sequenceDiagram
    autonumber
    actor U as User
    participant API as Gateway
    participant DB as Postgres
    U->>+API: POST /login
    API->>+DB: SELECT user
    alt Found
        DB-->>API: UserRow
        API-->>U: 200 OK
    else Not Found
        DB-->>-API: Empty
        API-->>-U: 401 Unauthorized
    end
    Note right of API: JWT expires in 1h
"#;
    let out = render_mermaid_uncached(src, &RenderOptions::with_theme(MermaidTheme::TokyoNight))
        .expect("sequence diagram should render");
    assert!(out.svg().contains("<svg"));
    assert!(out.svg().contains("Gateway"));
    assert!(out.svg().contains("Postgres"));
    assert!(out.svg().contains("200 OK"));
    assert!(out.svg().contains(r##"fill="#1a1b26""##));
}

#[test]
fn renders_state_diagram_with_composite_states_and_cycles() {
    let src = r#"
stateDiagram-v2
    [*] --> Idle
    Idle --> Processing : submit
    state Processing {
        parse --> validate
        validate --> execute
    }
    Processing --> Paused : pause
    Paused --> Processing : resume
    Processing --> Complete : done
    Complete --> [*]
"#;
    let out = render_mermaid_svg_uncached(src, MermaidTheme::Dracula)
        .expect("state diagram should render");
    for label in [
        "Idle",
        "Processing",
        "parse",
        "validate",
        "Paused",
        "Complete",
    ] {
        assert!(out.svg().contains(label), "missing state label {label}");
    }
}

#[test]
fn renders_class_diagram_with_visibility_generics_and_relationships() {
    let src = r#"
classDiagram
    class Renderer {
        <<interface>>
        +render(source: String) Result~Svg~
        #validate() bool
        -cache: LruCache
    }
    class MermanEngine {
        +fast_mode: bool
        +render(source: String) Result~Svg~
    }
    class ThemePalette {
        +bg: String
        +fg: String
    }
    Renderer <|.. MermanEngine : implements
    MermanEngine *-- ThemePalette : uses
"#;
    let out = render_mermaid_svg_uncached(src, MermaidTheme::CatppuccinLatte)
        .expect("class diagram should render");
    assert!(out.svg().contains("Renderer"));
    assert!(out.svg().contains("MermanEngine"));
    assert!(out.svg().contains("ThemePalette"));
}

#[test]
fn renders_er_diagram_with_attributes_and_cardinalities() {
    let src = r#"
erDiagram
    CUSTOMER ||--o{ ORDER : places
    ORDER ||--|{ LINE_ITEM : contains
    CUSTOMER {
        uuid id PK
        string email UK
        string name
    }
    ORDER {
        uuid id PK
        uuid customer_id FK
        int total_cents
    }
"#;
    let out = render_mermaid_svg_uncached(src, MermaidTheme::SolarizedDark)
        .expect("ER diagram should render");
    assert!(out.svg().contains("CUSTOMER"));
    assert!(out.svg().contains("ORDER"));
    assert!(out.svg().contains("LINE_ITEM"));
}

#[test]
fn renders_xychart_bar_line_and_combined() {
    let bar = r#"
xychart-beta
    title "Quarterly Revenue"
    x-axis [Q1, Q2, Q3, Q4]
    y-axis "USD (k)" 0 --> 200
    bar [50, 80, 120, 165]
    line [40, 95, 110, 150]
"#;
    let out =
        render_mermaid_svg_uncached(bar, MermaidTheme::OneDark).expect("xychart should render");
    assert!(out.svg().contains("<svg"));
    assert!(out.svg().contains("Quarterly Revenue"));
}

#[test]
fn renders_additional_merman_diagram_families() {
    let samples = [
        (
            "pie",
            "pie title Runtime Split\n  \"Rust\" : 75\n  \"TSX\" : 25",
        ),
        (
            "gantt",
            "gantt\n  title Release\n  dateFormat YYYY-MM-DD\n  section Core\n  Theme Engine :done, 2026-12-01, 3d\n  Tests :active, 2026-12-04, 2d",
        ),
        (
            "gitGraph",
            "gitGraph\n  commit\n  branch feat/themes\n  checkout feat/themes\n  commit\n  checkout main\n  merge feat/themes",
        ),
        (
            "mindmap",
            "mindmap\n  root((nsh-mermaid))\n    Themes\n      Mono\n      Enriched\n    Engine\n      Merman",
        ),
    ];

    for (name, src) in samples {
        let out = render_mermaid_svg_uncached(src, MermaidTheme::GithubLight)
            .unwrap_or_else(|e| panic!("diagram family {name} failed: {e}"));
        assert!(out.svg().contains("<svg"), "{name} missing <svg>");
        assert!(
            out.width() > 0.0 && out.height() > 0.0,
            "{name} invalid dimensions"
        );
    }
}

#[test]
fn renders_all_15_beautiful_themes_across_flowchart_and_sequence() {
    let flow = "flowchart LR\n  A[Input] --> B[Output]";
    let seq = "sequenceDiagram\n  A->>B: Ping\n  B-->>A: Pong";

    for name in MermaidTheme::BEAUTIFUL_THEMES {
        let theme = MermaidTheme::from_name(name).expect("valid preset");
        let bg = theme.colors().unwrap().bg.to_ascii_lowercase();

        let f = render_mermaid_svg_uncached(flow, theme)
            .unwrap_or_else(|e| panic!("flowchart with {name} failed: {e}"));
        assert!(
            f.svg().contains(&format!(r#"fill="{bg}""#)),
            "{name} missing backdrop"
        );

        let s = render_mermaid_svg_uncached(seq, theme)
            .unwrap_or_else(|e| panic!("sequence with {name} failed: {e}"));
        assert!(
            s.svg().contains(&format!(r#"fill="{bg}""#)),
            "{name} sequence missing backdrop"
        );
    }
}
