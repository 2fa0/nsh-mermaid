//! The compatibility matrix: each sample is detected, rendered, and (where the terminal
//! renderer supports it) drawn as text. `docs/compatibility.md` is generated from this table —
//! run `cargo test --test compatibility_test -- --ignored --nocapture` after changing it.
//!
//! Two kinds of record live here and must stay apart:
//!
//! * what the code can prove — detection, SVG rendering and terminal rendering, measured by the
//!   generator on every run;
//! * what a human saw next to official Mermaid, in `MANUAL_CHECKS`, keyed by sample id and
//!   recorded together with the official version, theme and font it was compared under.
//!
//! A human record is never derived from a render, so regenerating the table cannot invent or
//! drop one: the generator joins the two by id, and a sample without a record shows as
//! not-yet-compared instead of borrowing a neighbour's result.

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

/// A human comparison against official Mermaid for one sample.
#[derive(Debug, Clone, Copy)]
struct ManualCheck {
    /// The sample id this record belongs to.
    id: &'static str,
    /// Official Mermaid version the comparison used; `None` when the old comparison did not
    /// record one, `Some` once it is repeated under a pinned version.
    official_version: Option<&'static str>,
    /// Theme and font set on both sides, `None` when unrecorded.
    setup: Option<&'static str>,
    /// What differs, as the person doing the comparison wrote it.
    differences: &'static str,
}

impl ManualCheck {
    /// Whether the row can claim a human comparison: a version and a setup were recorded.
    fn is_recorded(&self) -> bool {
        self.official_version.is_some() && self.setup.is_some()
    }
}

/// The human side of the matrix. Add a row here after comparing a sample by hand; leave the
/// sample out of this table until then.
const MANUAL_CHECKS: &[ManualCheck] = &[
    ManualCheck {
        id: "flowchart-basic",
        official_version: None,
        setup: None,
        differences: "无",
    },
    ManualCheck {
        id: "flowchart-subgraph",
        official_version: None,
        setup: None,
        differences: "无",
    },
    ManualCheck {
        id: "flowchart-classdef",
        official_version: None,
        setup: None,
        differences: "终端不体现手写样式",
    },
    ManualCheck {
        id: "flowchart-chinese",
        official_version: None,
        setup: None,
        differences: "终端按字符宽度重新排版",
    },
    ManualCheck {
        id: "flowchart-linebreak",
        official_version: None,
        setup: None,
        differences: "换行保留为多行文本，不保证逐行基线一致",
    },
    ManualCheck {
        id: "sequence-basic",
        official_version: None,
        setup: None,
        differences: "无",
    },
    ManualCheck {
        id: "sequence-note",
        official_version: None,
        setup: None,
        differences: "无",
    },
    ManualCheck {
        id: "class-basic",
        official_version: None,
        setup: None,
        differences: "无",
    },
    ManualCheck {
        id: "state-basic",
        official_version: None,
        setup: None,
        differences: "无",
    },
    ManualCheck {
        id: "state-choice",
        official_version: None,
        setup: None,
        differences: "无",
    },
    ManualCheck {
        id: "er-basic",
        official_version: None,
        setup: None,
        differences: "无",
    },
    ManualCheck {
        id: "xychart-vertical",
        official_version: None,
        setup: None,
        differences: "原生渲染器：无坐标轴线与刻度线、点阵网格、同色系多系列色板",
    },
    ManualCheck {
        id: "xychart-horizontal",
        official_version: None,
        setup: None,
        differences: "原生渲染器：右侧圆角横向柱、分类标签按中文字宽右对齐",
    },
    ManualCheck {
        id: "quadrant-chart",
        official_version: None,
        setup: None,
        differences: "终端渲染器不支持该类型，SVG 正常",
    },
];

fn manual_check(id: &str) -> Option<&'static ManualCheck> {
    MANUAL_CHECKS.iter().find(|check| check.id == id)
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
        syntax: "`classDef` / `class` / `linkStyle` 手写样式",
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
        syntax: "参与者别名、消息、`loop` / `alt` 片段",
        source: "sequenceDiagram\n  participant App as NSH App\n  participant Ext as nsh-mermaid\n  App->>Ext: <MermaidDiagram code />\n  loop every change\n    Ext-->>App: SVG data URI\n  end\n  alt parse error\n    Ext-->>App: message\n  end",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "sequence-note",
        kind: DiagramType::Sequence,
        syntax: "`Note over` 与自消息",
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
        syntax: "`choice` 与 `note`",
        source: "stateDiagram-v2\n  state check <<choice>>\n  [*] --> check\n  check --> Ok : valid\n  check --> Bad : invalid\n  note right of Bad : keep the last diagram",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "xychart-vertical",
        kind: DiagramType::XYChart,
        syntax: "竖向柱 + 折线、坐标轴标题、图例",
        source: "xychart-beta\n  title \"Revenue\"\n  x-axis \"Quarter\" [Q1, Q2, Q3]\n  y-axis \"USD (k)\" 0 --> 100\n  bar [42, 68, 55]\n  line [30, 55, 70]",
        terminal: Terminal::Supported,
    },
    Sample {
        id: "xychart-horizontal",
        kind: DiagramType::XYChart,
        syntax: "横向柱状图与中文分类标签",
        source: "xychart-beta horizontal\n  x-axis \"月份\" [一月, 二月, 三月]\n  y-axis 0 --> 50\n  bar [12, 28, 41]",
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

/// One record per sample, no duplicates, no record for a sample that no longer exists.
#[test]
fn the_manual_records_cover_every_sample_once() {
    for sample in SAMPLES {
        let records = MANUAL_CHECKS
            .iter()
            .filter(|check| check.id == sample.id)
            .count();
        assert_eq!(records, 1, "{} needs exactly one manual record", sample.id);
    }
    for check in MANUAL_CHECKS {
        assert!(
            SAMPLES.iter().any(|sample| sample.id == check.id),
            "`{}` has a manual record but no sample",
            check.id
        );
    }
    for check in MANUAL_CHECKS.iter().filter(|check| check.is_recorded()) {
        assert!(
            !check.differences.is_empty(),
            "`{}` claims a comparison without writing down what differs",
            check.id
        );
    }
}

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
            diagram.svg().contains("<svg"),
            "{} produces SVG markup",
            sample.id
        );
        assert!(
            diagram.svg().contains("<text")
                || diagram.svg().contains("<path")
                || diagram.svg().contains("<rect"),
            "{} draws something",
            sample.id
        );
        assert!(
            diagram.width() > 0.0 && diagram.height() > 0.0,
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

/// Regenerates the tables in `docs/compatibility.md`:
/// `cargo test --test compatibility_test -- --ignored --nocapture`.
///
/// The SVG and terminal columns come from actually rendering each sample here, not from a
/// constant, and the last two columns are joined in from `MANUAL_CHECKS`, so the human record
/// survives every regeneration.
#[test]
#[ignore]
fn print_matrix() {
    let options = RenderOptions::with_theme(MermaidTheme::ZincLight);

    println!("| 图表类型 | 语法点 | 样例 | SVG | 终端 | 已对照 | 已知差异 |");
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    for sample in SAMPLES {
        let svg = render_mermaid_uncached(sample.source, &options)
            .ok()
            .is_some_and(|diagram| {
                diagram.width() > 0.0 && diagram.height() > 0.0 && diagram.svg().contains("<svg")
            });
        let terminal = render_mermaid_ascii(sample.source, &AsciiRenderOptions::default()).is_ok();
        let mark = |ok: bool| if ok { "✅" } else { "❌" };
        let check = manual_check(sample.id);
        println!(
            "| {:?} | {} | `{}` | {} | {} | {} | {} |",
            sample.kind,
            sample.syntax,
            sample.id,
            mark(svg),
            mark(terminal),
            match check {
                Some(check) if check.is_recorded() => "是",
                Some(_) => "待补版本",
                None => "否",
            },
            check.map_or("—", |check| check.differences),
        );
    }

    println!();
    println!("| 样例 | 官方 Mermaid 版本 | 主题 / 字体 | 差异 |");
    println!("| --- | --- | --- | --- |");
    for check in MANUAL_CHECKS {
        println!(
            "| `{}` | {} | {} | {} |",
            check.id,
            check.official_version.unwrap_or("未记录"),
            check.setup.unwrap_or("未记录"),
            check.differences,
        );
    }
}
