//! The compatibility matrix: each sample is detected, rendered, and (where the terminal
//! renderer supports it) drawn as text. `docs/compatibility.md` is generated from this table —
//! run `cargo test --test compatibility_test -- --ignored --nocapture` after changing it.

use nsh_mermaid::{
    AsciiRenderOptions, DiagramType, MermaidTheme, RenderOptions, detect_diagram_type,
    render_mermaid_ascii, render_mermaid_uncached,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Terminal {
    /// The ASCII/Unicode renderer draws this sample.
    Supported,
    /// The renderer rejects this sample; the matrix says so instead of promising it.
    Unsupported,
}

struct Sample {
    id: &'static str,
    kind: DiagramType,
    syntax: &'static str,
    source: &'static str,
    terminal: Terminal,
}

const SAMPLES: &[Sample] = &[
    Sample {
        id: "flowchart-basic",
        kind: DiagramType::Flowchart,
        syntax: "方向、节点形状、带标签连线",
        source: "flowchart LR\n  A[Input] -->|parse| B{Valid?}\n  B -->|yes| C[(Store)]\n  B -->|no| D((Retry))",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "flowchart-subgraph",
        kind: DiagramType::Flowchart,
        syntax: "嵌套子图与跨子图连线",
        source: "flowchart TD\n  subgraph Edge[Edge layer]\n    subgraph Inner[Inner]\n      A[Parse] --> B[Layout]\n    end\n    B --> C[Render]\n  end\n  C --> D[(Cache)]",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "flowchart-classdef",
        kind: DiagramType::Flowchart,
        syntax: "classDef / class / linkStyle 手写样式",
        source: "flowchart LR\n  A[Start] --> B[Done]\n  classDef hot fill:#ffe0e0,stroke:#c00,stroke-width:2px\n  class B hot\n  linkStyle 0 stroke:#c00,stroke-width:3px",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "flowchart-chinese",
        kind: DiagramType::Flowchart,
        syntax: "长中文标签与中文边标签",
        source: "flowchart LR\n  A[接收用户输入的自然语言需求] -->|解析为流程图| B[渲染成原生的 SVG 图片]\n  B --> C{是否还在生成中？}",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "flowchart-linebreak",
        kind: DiagramType::Flowchart,
        syntax: "标签内换行（<br/>）",
        source: "flowchart LR\n  A[第一行<br/>第二行] --> B[Single line]",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "sequence-basic",
        kind: DiagramType::Sequence,
        syntax: "参与者别名、消息、loop / alt 片段",
        source: "sequenceDiagram\n  participant App as NSH App\n  participant Ext as nsh-mermaid\n  App->>Ext: <MermaidDiagram code />\n  loop every change\n    Ext-->>App: SVG data URI\n  end\n  alt parse error\n    Ext-->>App: message\n  end",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "sequence-note",
        kind: DiagramType::Sequence,
        syntax: "Note over 与自消息",
        source: "sequenceDiagram\n  participant A\n  participant B\n  Note over A,B: shared state\n  A->>A: retry\n  A->>B: send",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "class-basic",
        kind: DiagramType::Class,
        syntax: "成员、方法、关系与泛型",
        source: "classDiagram\n  class Order {\n    +String id\n    +total() Decimal\n  }\n  class Item {\n    +String sku\n  }\n  Order \"1\" o-- \"many\" Item : contains\n  Order <|-- PaidOrder",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "state-basic",
        kind: DiagramType::State,
        syntax: "初始状态、带标签迁移、复合状态",
        source: "stateDiagram-v2\n  [*] --> Idle\n  state Working {\n    [*] --> Parsing\n    Parsing --> Rendering\n  }\n  Idle --> Working : start\n  Working --> [*] : done",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "state-choice",
        kind: DiagramType::State,
        syntax: "choice 与 note",
        source: "stateDiagram-v2\n  state check <<choice>>\n  [*] --> check\n  check --> Ok : valid\n  check --> Bad : invalid\n  note right of Bad : keep the last diagram",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "quadrant-chart",
        kind: DiagramType::QuadrantChart,
        syntax: "象限图（终端不支持，SVG 支持）",
        source: "quadrantChart\n  title Reach and engagement\n  x-axis Low reach --> High reach\n  y-axis Low engagement --> High engagement\n  Campaign A: [0.3, 0.6]\n  Campaign B: [0.45, 0.23]",
        terminal: Terminal::Unsupported,
    },
    Sample {
        id: "er-basic",
        kind: DiagramType::Er,
        syntax: "关系基数与实体属性",
        source: "erDiagram\n  APP ||--o{ DIAGRAM : renders\n  DIAGRAM ||--|| CACHE_ENTRY : stores\n  CACHE_ENTRY {\n    string source\n    string theme\n  }",
        terminal: Terminal::Supported,
    },
];

#[test]
fn every_sample_is_detected_as_its_documented_type() {
    for sample in SAMPLES {
        assert_eq!(
            detect_diagram_type(sample.source),
            sample.kind,
            "{} must be detected as {:?}",
            sample.id,
            sample.kind
        );
    }
}

#[test]
fn every_sample_renders_to_svg() {
    let options = RenderOptions::with_theme(MermaidTheme::ZincLight);
    for sample in SAMPLES {
        let diagram = render_mermaid_uncached(sample.source, &options)
            .unwrap_or_else(|err| panic!("{} failed to render: {err}", sample.id));
        assert!(
            diagram.svg.contains("<svg"),
            "{} produces SVG markup",
            sample.id
        );
        assert!(
            diagram.svg.contains("<text")
                || diagram.svg.contains("<path")
                || diagram.svg.contains("<rect"),
            "{} draws something",
            sample.id
        );
        assert!(
            diagram.width > 0.0 && diagram.height > 0.0,
            "{} has a measurable size",
            sample.id
        );
    }
}

#[test]
fn the_documented_terminal_support_matches() {
    for sample in SAMPLES {
        let rendered = render_mermaid_ascii(sample.source, &AsciiRenderOptions::default());
        match sample.terminal {
            Terminal::Supported => {
                let text = rendered.unwrap_or_else(|err| {
                    panic!("{} should render in a terminal: {err}", sample.id)
                });
                assert!(
                    text.lines().count() > 1,
                    "{} renders more than one line",
                    sample.id
                );
            }
            Terminal::Unsupported => {
                assert!(
                    rendered.is_err(),
                    "{} is documented as unsupported in the terminal",
                    sample.id
                );
            }
        }
    }
}

/// Regenerates the table in `docs/compatibility.md`:
/// `cargo test --test compatibility_test -- --ignored --nocapture`.
#[test]
#[ignore]
fn print_matrix() {
    println!("| 图表类型 | 语法点 | 样例 | SVG | 终端 |");
    println!("| --- | --- | --- | --- | --- |");
    for sample in SAMPLES {
        println!(
            "| {:?} | {} | `{}` | ✅ | {} |",
            sample.kind,
            sample.syntax,
            sample.id,
            match sample.terminal {
                Terminal::Supported => "✅",
                Terminal::Unsupported => "—",
            }
        );
    }
}
