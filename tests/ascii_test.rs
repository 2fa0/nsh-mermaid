//! Tests for ASCII / Unicode terminal rendering and ANSI / HTML colorization.

use nsh_mermaid::{
    AsciiRenderOptions, ColorMode, DiagramColors, MermaidTheme, RenderError,
    diagram_colors_to_ascii_theme, render_mermaid_ascii,
};

#[test]
fn renders_horizontal_and_vertical_flowcharts_in_unicode_and_pure_ascii() {
    let lr = "flowchart LR\n  A[Input] -->|parse| B[Engine] --> C[Output]";
    let unicode = render_mermaid_ascii(lr, &AsciiRenderOptions::default())
        .expect("Unicode LR flowchart should render");
    assert!(unicode.contains('┌') && unicode.contains('┘'));
    assert!(unicode.contains('►'));
    assert!(unicode.contains("Input"));
    assert!(unicode.contains("parse"));
    assert!(unicode.contains("Output"));

    let ascii = render_mermaid_ascii(lr, &AsciiRenderOptions::default().use_ascii(true))
        .expect("ASCII LR flowchart should render");
    assert!(ascii.contains('+') && ascii.contains('-') && ascii.contains('>'));
    assert!(!ascii.contains('┌'));

    let td = "flowchart TD\n  A[Start] -->|ok| B[Done]";
    let vertical = render_mermaid_ascii(td, &AsciiRenderOptions::default())
        .expect("Unicode TD flowchart should render");
    assert!(vertical.contains('▼'));
    assert!(vertical.contains("Start"));
    assert!(vertical.contains("Done"));
}

#[test]
fn renders_state_sequence_class_and_er_diagrams_to_unicode() {
    let state = "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Running : start";
    let s_out = render_mermaid_ascii(state, &AsciiRenderOptions::default())
        .expect("state diagram should render");
    assert!(s_out.contains("Idle"));
    assert!(s_out.contains("Running"));
    assert!(s_out.contains("start"));

    let seq = "sequenceDiagram\n  participant A as Client\n  participant B as Server\n  A->>B: Request\n  B-->>A: Response";
    let seq_out = render_mermaid_ascii(seq, &AsciiRenderOptions::default())
        .expect("sequence diagram should render");
    assert!(seq_out.contains("Client"));
    assert!(seq_out.contains("Server"));
    assert!(seq_out.contains("Request"));
    assert!(seq_out.contains("Response"));
    assert!(seq_out.contains('►'));
    assert!(seq_out.contains('◄'));

    let cls = "classDiagram\n  class MermaidView {\n    +String code\n    +String theme\n  }";
    let cls_out = render_mermaid_ascii(cls, &AsciiRenderOptions::default())
        .expect("class diagram should render");
    assert!(cls_out.contains("MermaidView"));
    assert!(cls_out.contains("+String code"));
    assert!(cls_out.contains('├'));

    let er =
        "erDiagram\n  USER ||--o{ ORDER : places\n  USER {\n    uuid id PK\n    string email\n  }";
    let er_out =
        render_mermaid_ascii(er, &AsciiRenderOptions::default()).expect("ER diagram should render");
    assert!(er_out.contains("USER"));
    assert!(er_out.contains("ORDER"));
    assert!(
        er_out.contains(r#"="uuid""#) && er_out.contains(r#"="id""#) && er_out.contains(r#""PK""#)
    );
    assert!(er_out.contains("||") && er_out.contains("o{"));
}

#[test]
fn supports_all_ansi_and_html_color_modes_with_beautiful_themes() {
    let src = "graph LR\n  A[Alpha] --> B[Beta]";
    let tokyo_theme = diagram_colors_to_ascii_theme(&MermaidTheme::TokyoNight.colors().unwrap());
    assert_eq!(tokyo_theme.arrow, "#7aa2f7");
    assert_eq!(tokyo_theme.line, "#3d59a1");

    let truecolor = render_mermaid_ascii(
        src,
        &AsciiRenderOptions::default()
            .with_mermaid_theme(MermaidTheme::TokyoNight)
            .color_mode(ColorMode::TrueColor),
    )
    .expect("truecolor ASCII render");
    assert!(truecolor.contains("\x1b[38;2;"));
    assert!(truecolor.contains("\x1b[0m"));

    let ansi256 = render_mermaid_ascii(
        src,
        &AsciiRenderOptions::default()
            .with_colors(&DiagramColors::mono("#18181B", "#FAFAFA"))
            .color_mode(ColorMode::Ansi256),
    )
    .expect("ansi256 render");
    assert!(ansi256.contains("\x1b[38;5;"));

    let ansi16 = render_mermaid_ascii(
        src,
        &AsciiRenderOptions::default().color_mode(ColorMode::Ansi16),
    )
    .expect("ansi16 render");
    assert!(ansi16.contains("\x1b["));

    let html = render_mermaid_ascii(
        src,
        &AsciiRenderOptions::default()
            .with_mermaid_theme(MermaidTheme::Dracula)
            .color_mode(ColorMode::Html),
    )
    .expect("HTML span render");
    assert!(html.contains("<span style=\"color:"));
    assert!(html.contains("</span>"));
}

#[test]
fn rejects_empty_source_for_ascii_render() {
    assert_eq!(
        render_mermaid_ascii("   \n\t ", &AsciiRenderOptions::default()).unwrap_err(),
        RenderError::EmptySource
    );
}

#[test]
fn renders_right_side_parallel_fan_out_and_cross_arrows() {
    let out = render_mermaid_ascii(
        "flowchart TD\n  A --> B & C",
        &AsciiRenderOptions::default(),
    )
    .expect("fan-out should render");
    assert!(
        out.contains('B') && out.contains('C'),
        "both fan-out targets must render:\n{out}"
    );
    assert!(
        out.matches('▼').count() >= 2,
        "both fan-out edges need arrowheads:\n{out}"
    );

    let cross = render_mermaid_ascii("flowchart TD\n  A --x B", &AsciiRenderOptions::default())
        .expect("cross arrow should render");
    assert!(
        cross.contains('B'),
        "cross-arrow target must render:\n{cross}"
    );
}

#[test]
fn renders_cycle_back_edges_without_blank_rank_inflation() {
    let out = render_mermaid_ascii(
        "flowchart TD\n  A --> B\n  B --> A",
        &AsciiRenderOptions::default(),
    )
    .expect("cycle should render");
    assert!(out.contains('▼'), "forward edge missing:\n{out}");
    assert!(out.contains('▲'), "cycle back edge missing:\n{out}");
    assert!(
        out.starts_with('┌'),
        "ranks must not inflate empty layers:\n{out}"
    );

    let state = render_mermaid_ascii(
        "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Run\n  Run --> Idle",
        &AsciiRenderOptions::default(),
    )
    .expect("state cycle should render");
    assert!(
        state.contains('▲'),
        "state machine loop edge missing:\n{state}"
    );
}

#[test]
fn renders_bt_and_rl_edges_in_reverse_directions() {
    let bt = render_mermaid_ascii("flowchart BT\n  A --> B", &AsciiRenderOptions::default())
        .expect("BT should render");
    assert!(bt.contains('▲'), "BT edge must point up:\n{bt}");

    let rl = render_mermaid_ascii("flowchart RL\n  A --> B", &AsciiRenderOptions::default())
        .expect("RL should render");
    assert!(rl.contains('◄'), "RL edge must point left:\n{rl}");
}

#[test]
fn class_connector_keeps_independent_nodes_and_points_to_the_target() {
    let out = render_mermaid_ascii(
        "classDiagram\n  class A\n  class B\n  class C\n  A --> C",
        &AsciiRenderOptions::default(),
    )
    .expect("non-adjacent relation should render");
    assert!(
        out.contains("│ B │"),
        "middle box label must survive:\n{out}"
    );
    assert!(out.find("│ A │").unwrap() < out.find('▼').unwrap());
    assert!(out.find('▼').unwrap() < out.find("│ C │").unwrap());

    let rev = render_mermaid_ascii(
        "classDiagram\n  class A\n  class B\n  B --> A",
        &AsciiRenderOptions::default(),
    )
    .expect("reverse relation should render");
    assert!(rev.find("│ B │").unwrap() < rev.find('▼').unwrap());
    assert!(rev.find('▼').unwrap() < rev.find("│ A │").unwrap());
}

#[test]
fn sequence_async_cross_and_open_arrows_render_messages() {
    let out = render_mermaid_ascii(
        "sequenceDiagram\n  A-xB: async call\n  B--)A: reply",
        &AsciiRenderOptions::default(),
    )
    .expect("async arrows should render");
    assert!(
        out.contains("async call") && out.contains("reply"),
        "messages missing:\n{out}"
    );
    assert!(
        out.contains('×') && out.contains('('),
        "sequence connector types missing:\n{out}"
    );
    assert!(
        !out.contains("sequenceDiagram"),
        "must not degrade to source-text fallback:\n{out}"
    );
}

#[test]
fn html_color_mode_rejects_non_hex_theme_colors() {
    let evil = DiagramColors::mono("#ffffff", "red\"><img src=x onerror=alert(1)>");
    let out = render_mermaid_ascii(
        "graph LR\n  A --> B",
        &AsciiRenderOptions::default()
            .with_colors(&evil)
            .color_mode(ColorMode::Html),
    )
    .expect("HTML render");
    assert!(!out.contains("<img"), "injected HTML must not leak:\n{out}");
    assert!(
        out.contains("<span style=\"color:#"),
        "valid spans must remain:\n{out}"
    );
}

#[test]
fn renders_chinese_flowchart_and_sequence_with_aligned_box_borders() {
    let flow = "flowchart LR\n  A[输入] -->|处理| B[输出]";
    let flow_out = render_mermaid_ascii(flow, &AsciiRenderOptions::default())
        .expect("Chinese flowchart should render to Unicode");
    assert!(
        flow_out.contains("│ 输入 ├"),
        "left box misaligned:\n{flow_out}"
    );
    assert!(
        flow_out.contains("│ 输出 │"),
        "right box misaligned:\n{flow_out}"
    );

    let seq = "sequenceDiagram\n  participant A as 客户端\n  participant B as 服务端\n  A->>B: 请求\n  B-->>A: 响应";
    let seq_out = render_mermaid_ascii(seq, &AsciiRenderOptions::default())
        .expect("Chinese sequence diagram should render to Unicode");
    assert!(
        seq_out.contains("│ 客户端 │"),
        "participant A misaligned:\n{seq_out}"
    );
    assert!(
        seq_out.contains("│ 服务端 │"),
        "participant B misaligned:\n{seq_out}"
    );
    assert!(seq_out.contains("请求") && seq_out.contains("响应"));
}

#[test]
fn preserves_flowchart_and_class_semantics() {
    let options = AsciiRenderOptions::default();
    let inline = render_mermaid_ascii("graph LR; A --> B", &options).unwrap();
    assert!(inline.contains('►') && !inline.contains("graph LR"));

    let label = render_mermaid_ascii("flowchart LR\nA[\"R&D\"] --> B", &options).unwrap();
    assert!(label.contains("R&D"));
    assert_eq!(label.matches('►').count(), 1);

    let self_loop = render_mermaid_ascii("flowchart LR\nA -->|retry| A", &options).unwrap();
    assert!(self_loop.contains("retry") && self_loop.contains('▲'));

    let inheritance = render_mermaid_ascii("classDiagram\nAnimal <|-- Dog", &options).unwrap();
    assert!(inheritance.find("Animal").unwrap() < inheritance.find('△').unwrap());
    assert!(inheritance.find('△').unwrap() < inheritance.find("Dog").unwrap());
}

#[test]
fn terminal_labels_use_the_selected_foreground() {
    let options = AsciiRenderOptions::default()
        .with_mermaid_theme(MermaidTheme::TokyoNight)
        .color_mode(ColorMode::Html);
    for source in [
        "flowchart LR\nA[Input] -->|RunJob| B[Result]",
        "sequenceDiagram\nAlice->>Bob: RunJob",
    ] {
        let html = render_mermaid_ascii(source, &options).unwrap();
        assert!(html.contains(r#"<span style="color:#a9b1d6">RunJob</span>"#));
    }
}

#[test]
fn renders_escaped_edges_after_comments_with_quotes() {
    let source = "flowchart LR\n%% A note says \"hello\nA --&gt; B";
    let output = render_mermaid_ascii(source, &AsciiRenderOptions::default()).unwrap();
    assert!(output.contains("►") && output.contains('A') && output.contains('B'));
}

/// Slash characters are legal in labels, so the check skips anything between two box borders.
/// Edges themselves must stay orthogonal: a diagonal there means a router regressed.
#[test]
fn standard_samples_route_edges_orthogonally() {
    let samples = [
        (
            "flowchart",
            "flowchart LR\n  A[Input] -->|parse| B[Engine] --> C[Output]",
        ),
        (
            "flowchart-slashes",
            "flowchart LR\n  A[feature/auth] --> B[v1.0/rc1]",
        ),
        (
            "state",
            "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Running : start\n  Running --> [*]",
        ),
        (
            "sequence",
            "sequenceDiagram\n  participant A as Client\n  participant B as Server\n  A->>B: Request\n  B-->>A: Response",
        ),
        (
            "class",
            "classDiagram\n  class MermaidView {\n    +String code\n  }\n  MermaidView <|-- Preview",
        ),
        (
            "er",
            "erDiagram\n  USER ||--o{ ORDER : places\n  USER {\n    uuid id PK\n  }",
        ),
        (
            "xychart",
            "xychart-beta\n  title \"Sales\"\n  x-axis [Q1, Q2, Q3]\n  y-axis \"Revenue\" 0 --> 100\n  bar [30, 60, 90]",
        ),
    ];
    for (name, source) in samples {
        let output = render_mermaid_ascii(source, &AsciiRenderOptions::default())
            .unwrap_or_else(|err| panic!("{name} should render: {err}"));
        nsh_mermaid::ascii::validate::assert_no_diagonals(&output, name);
    }
}

/// A terminal canvas is sized by the data, so a chart with thousands of categories times dozens
/// of series must be refused with a clear error instead of allocating gigabytes first.
#[test]
fn an_enormous_terminal_chart_is_refused_with_a_typed_error() {
    let categories: Vec<String> = (0..1_000).map(|index| format!("c{index}")).collect();
    let mut source = format!(
        "xychart-beta\n  x-axis [{}]\n  y-axis 0 --> 10\n",
        categories.join(", ")
    );
    for series in 0..20 {
        let values: Vec<String> = (0..1_000)
            .map(|index| format!("{:.2}", (index % 7 + series) as f64 / 7.0))
            .collect();
        source.push_str(&format!("  bar [{}]\n", values.join(", ")));
    }
    match render_mermaid_ascii(&source, &AsciiRenderOptions::default()) {
        Err(RenderError::TooLarge(message)) => assert!(message.contains("canvas"), "{message}"),
        other => panic!(
            "expected a typed TooLarge error, got {:?}",
            other.map(|text| text.len())
        ),
    }
}

/// Odd bar groups must have room for every series: a horizontal group used to be taller than its
/// category band, so the later bars overwrote the earlier category and the value axis.
#[test]
fn terminal_grouped_bars_keep_each_category_to_its_own_rows() {
    let source = "xychart-beta horizontal\n  x-axis [c1, c2, c3, c4, c5, c6, c7, c8, c9, c10]\n  y-axis 0 --> 10\n  bar [8, 5, 6, 4, 7, 3, 9, 2, 5, 6]\n  bar [6, 7, 4, 8, 5, 6, 3, 7, 4, 5]\n  bar [4, 6, 8, 5, 3, 7, 6, 4, 8, 3]";
    let output = render_mermaid_ascii(source, &AsciiRenderOptions::default()).expect("renders");
    let bar_rows = output
        .lines()
        .filter(|line| line.contains('█') && line.contains('│'))
        .count();
    assert_eq!(bar_rows, 30, "{output}");
}

#[test]
fn terminal_limits_cover_merman_and_native_charts() {
    use nsh_mermaid::{OperationControl, render_mermaid_ascii_controlled};
    for source in ["flowchart LR\n A-->B", "xychart-beta\n bar [2,3]"] {
        let mut options = AsciiRenderOptions::default();
        let control = OperationControl::new();
        control.cancel();
        assert!(matches!(
            render_mermaid_ascii_controlled(source, &options, &control),
            Err(RenderError::Cancelled)
        ));
        options.limits.max_source_bytes = Some(4);
        assert!(matches!(
            render_mermaid_ascii(source, &options),
            Err(RenderError::SourceTooLarge { .. })
        ));
        options.limits.max_source_bytes = None;
        options.limits.timeout = Some(std::time::Duration::ZERO);
        assert!(matches!(
            render_mermaid_ascii(source, &options),
            Err(RenderError::Timeout)
        ));
    }
}

#[test]
fn excessive_terminal_padding_is_clamped() {
    let draw = |n| {
        render_mermaid_ascii(
            "flowchart LR\n A-->B",
            &AsciiRenderOptions::default()
                .padding_x(n)
                .padding_y(n)
                .box_border_padding(n),
        )
        .unwrap()
    };
    assert_eq!(draw(usize::MAX), draw(64));
}

#[test]
fn terminal_edges_obey_the_caller_even_after_entity_decoding() {
    for source in ["flowchart LR\n A --> B", "flowchart LR\n A --&gt; B"] {
        let mut options = AsciiRenderOptions::default();
        options.limits.max_edges = Some(0);
        assert!(matches!(
            render_mermaid_ascii(source, &options),
            Err(RenderError::TooLarge(_))
        ));
        options.limits.max_edges = Some(1);
        render_mermaid_ascii(source, &options).unwrap();
    }
}

#[test]
fn large_terminal_budgets_reach_the_syntax_after_the_default_edge_limit() {
    // Stop during parsing so the independent ASCII layout budget cannot mask the result.
    let source = format!("flowchart LR\n{} A[unclosed", " A --> B\n".repeat(1001));
    for (budget, limited) in [
        (nsh_mermaid::RenderBudget::Default, true),
        (nsh_mermaid::RenderBudget::Confirmed, false),
        (nsh_mermaid::RenderBudget::Offline, false),
    ] {
        let options = AsciiRenderOptions::default().limits(budget.limits());
        let error = render_mermaid_ascii(&source, &options).unwrap_err();
        if limited {
            assert!(matches!(error, RenderError::TooLarge(_)), "{error}");
        } else {
            assert!(error.to_string().contains("Unterminated"), "{error}");
        }
    }
}
