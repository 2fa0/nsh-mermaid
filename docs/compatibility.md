# 兼容性清单 · Compatibility matrix

从官方 Mermaid 迁过来时，最想知道的是"我用的语法这里支持吗"。这份表把每个结论都挂到一个可运行的样例上，样例在 [`tests/compatibility_test.rs`](../tests/compatibility_test.rs)，改表的同时改代码。

Every row below points at a runnable sample in `tests/compatibility_test.rs`; changing a row means changing that file too.

## English summary

`nsh-mermaid` renders Mermaid through [Merman](https://github.com/Latias94/merman) and emits SVG that resvg and native `<Image>` elements rasterize directly. Support is recorded in three layers:

| Layer | Meaning | Guaranteed by |
| --- | --- | --- |
| Type detection | `detect_diagram_type` recognizes the documented type | test assertion |
| SVG output | non-empty SVG with a measurable size | test assertion |
| Terminal output | the ASCII/Unicode renderer draws the sample | test assertion per sample |
| Visual comparison | a human put the official Mermaid render next to ours | recorded in `MANUAL_CHECKS`, see the table below |

Diagram families with samples in the matrix: flowchart (including nested subgraphs, `classDef`, long CJK labels and `<br/>`), sequence, class, state, ER, XY chart (vertical and horizontal) and quadrant charts. Terminal rendering covers flowcharts, state, sequence, class, ER, pie, gantt, mindmap and XY charts; `quadrantChart` is SVG-only and says so. XY charts are drawn by the native pipeline (dot grid, rounded bars, smooth lines, monochromatic series colors) and fall back to Merman for any syntax it does not parse; set `RenderOptions::xychart_native(false)` to compare against Mermaid v12 pixel output. "已对照 = 待补版本" means a comparison exists but its official Mermaid version and font setup were not recorded, so it does not claim parity yet.

Known limits: PNG output is macOS-verified for CJK glyphs and unverified on Linux/Windows fonts; no cross-platform pixel-identity promise. Rows and samples live in [`tests/compatibility_test.rs`](../tests/compatibility_test.rs); regenerate the tables with `cargo test --test compatibility_test -- --ignored --nocapture`.

## 怎么看

结论分三层，表格里分开标注，不混在一起：

| 层次 | 含义 | 谁来保证 |
| --- | --- | --- |
| 类型识别 | `detect_diagram_type` 认出了预期类型 | 测试断言 |
| 渲染成功 | 产出非空 SVG、有可测尺寸 | 测试断言 |
| 人工视觉对照 | 和官方 Mermaid 的同图逐项比对 | 人工，记录在 `MANUAL_CHECKS` |

"终端"一列只看 ASCII / Unicode 渲染器：`✅` 表示渲染器出图，`❌` 表示渲染器明确拒绝，不假装支持。

"已对照"读法：

- **是**：人工对照过，且官方版本、主题、字体都记在下面的对照记录里。
- **待补版本**：本轮复查前对照过，但当时没有固定版本 / 字体，结论先保留、版本待补。补记时只改 `MANUAL_CHECKS`，表格重新生成不会丢。
- **否**：只有自动断言（类型识别 + 出图），没有做过逐格视觉对照。

## 矩阵

生成方式：`cargo test --test compatibility_test -- --ignored --nocapture`，改样例后重新跑一遍再贴。SVG 与终端两列由生成器当场渲染得出，不是写死的；"已对照"和"已知差异"来自 `MANUAL_CHECKS`，是按样例 ID 单独保存的人工记录，所以重新生成只会重排，不会覆盖。

| 图表类型 | 语法点 | 样例 | SVG | 终端 | 已对照 | 已知差异 |
| --- | --- | --- | --- | --- | --- | --- |
| Flowchart | 方向、节点形状、带标签连线 | `flowchart-basic` | ✅ | ✅ | 待补版本 | 无 |
| Flowchart | 嵌套子图与跨子图连线 | `flowchart-subgraph` | ✅ | ✅ | 待补版本 | 无 |
| Flowchart | `classDef` / `class` / `linkStyle` 手写样式 | `flowchart-classdef` | ✅ | ✅ | 待补版本 | 终端不体现手写样式 |
| Flowchart | 长中文标签与中文边标签 | `flowchart-chinese` | ✅ | ✅ | 待补版本 | 终端按字符宽度重新排版 |
| Flowchart | 标签内换行（`<br/>`） | `flowchart-linebreak` | ✅ | ✅ | 待补版本 | 换行保留为多行文本，不保证逐行基线一致 |
| Sequence | 参与者别名、消息、`loop` / `alt` 片段 | `sequence-basic` | ✅ | ✅ | 待补版本 | 无 |
| Sequence | `Note over` 与自消息 | `sequence-note` | ✅ | ✅ | 待补版本 | 无 |
| Class | 成员、方法、关系与泛型 | `class-basic` | ✅ | ✅ | 待补版本 | 无 |
| State | 初始状态、带标签迁移、复合状态 | `state-basic` | ✅ | ✅ | 待补版本 | 无 |
| State | `choice` 与 `note` | `state-choice` | ✅ | ✅ | 待补版本 | 无 |
| XYChart | 竖向柱 + 折线、坐标轴标题、图例 | `xychart-vertical` | ✅ | ✅ | 待补版本 | 原生渲染器：无坐标轴线与刻度线、点阵网格、同色系多系列色板 |
| XYChart | 横向柱状图与中文分类标签 | `xychart-horizontal` | ✅ | ✅ | 待补版本 | 原生渲染器：右侧圆角横向柱、分类标签按中文字宽右对齐 |
| QuadrantChart | 象限图（终端不支持，SVG 支持） | `quadrant-chart` | ✅ | ❌ | 待补版本 | 终端渲染器不支持该类型，SVG 正常 |
| Er | 关系基数与实体属性 | `er-basic` | ✅ | ✅ | 待补版本 | 无 |

## 人工对照记录

这张表是人工部分的事实来源，和矩阵分开保存：对照一次记录一行，写清官方 Mermaid 版本、双方使用的主题与字体、以及肉眼可见的差异。没验证的格子留"未记录"，不要按印象填。

| 样例 | 官方 Mermaid 版本 | 主题 / 字体 | 差异 |
| --- | --- | --- | --- |
| `flowchart-basic` | 未记录 | 未记录 | 无 |
| `flowchart-subgraph` | 未记录 | 未记录 | 无 |
| `flowchart-classdef` | 未记录 | 未记录 | 终端不体现手写样式 |
| `flowchart-chinese` | 未记录 | 未记录 | 终端按字符宽度重新排版 |
| `flowchart-linebreak` | 未记录 | 未记录 | 换行保留为多行文本，不保证逐行基线一致 |
| `sequence-basic` | 未记录 | 未记录 | 无 |
| `sequence-note` | 未记录 | 未记录 | 无 |
| `class-basic` | 未记录 | 未记录 | 无 |
| `state-basic` | 未记录 | 未记录 | 无 |
| `state-choice` | 未记录 | 未记录 | 无 |
| `er-basic` | 未记录 | 未记录 | 无 |
| `xychart-vertical` | 未记录 | 未记录 | 原生渲染器：无坐标轴线与刻度线、点阵网格、同色系多系列色板 |
| `xychart-horizontal` | 未记录 | 未记录 | 原生渲染器：右侧圆角横向柱、分类标签按中文字宽右对齐 |
| `quadrant-chart` | 未记录 | 未记录 | 终端渲染器不支持该类型，SVG 正常 |

做对照时固定官方版本、主题和字体，否则排版差异说明不了任何问题；版本或字体没记下来的行，矩阵里只算"待补版本"，不算"是"。

## PNG 与字体

`png` feature 用 resvg 栅格化最终 SVG，所以预览是什么样，PNG 就是什么样。中文标签依赖系统字体：macOS 上实测 `开始 / 结束 / 完成` 正常出字形（无方框、无裁切），Linux 和 Windows 没有在干净环境里验证过，跨平台逐像素一致不做承诺。

## 依赖写法

NSH 应用（需要原生组件和 `theme="auto"` 跟随深浅色）：

```toml
[dependencies]
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.9.0" }
```

纯 Rust 无头调用（不需要 NSH 运行时；要 PNG 再加 `png`）：

```toml
[dependencies]
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.9.0", default-features = false, features = ["fast", "png"] }
```

两段分开写是有意的：同一份 `[dependencies]` 里放两行 `nsh-mermaid` 会重复键，复制过来直接编译失败。

`nsh-mermaid` 目前只以 Git tag 发布，尚未上传 crates.io；因此依赖一律用 `git` + `tag` 写法。

0.4.0 把 `MermaidViewProps` 从 23 个字段扩到 31 个，新增 `fit` / `max_width` / `max_height` / `streaming` / `stream_id` / `stream_version` / `debounce_ms` / `show_stream_stats`。用 `mermaid_view()` builder 的调用方不用改；逐字段写结构体字面量的调用方需要补上 `..Default::default()`。

0.5.0 把 `MermaidViewProps` 扩到 33 个字段：`on_render` / `on_error`（TSX `onRender` / `onError`）。同一版里 `ViewContent::Diagram` 与 `ViewState` 改为持有 `Arc<RenderedDiagram>`，`ViewState::content()` 接收 `Result<Arc<RenderedDiagram>, RenderError>`。

0.6.0 把 `MermaidViewProps` 扩到 34 个字段，新增 `bypass_limits`（TSX `bypassLimits`）；同时把 `RenderError` 细分为 `SourceTooLarge { bytes, limit }`、`OutputTooLarge { bytes, limit }`、`Timeout` 与 `Cancelled`，并在 `onError` 事件里新增 `kind` 字段。完整升级说明见 [CHANGELOG.md](../CHANGELOG.md)。

### 0.7.0

`MermaidViewProps` 没有变，TSX 组件属性也没有变；变化集中在预算、错误和调度器：

- `RenderError` 新增 `QueueFull { queued, limit }` 与 `QueueTimeout { waited_ms }`，并标记 `#[non_exhaustive]`。升级到 0.7.0 时，穷尽匹配 `RenderError` 的代码需要补一个 `_` 分支；`onError.kind` 新增对应取值 `queue_full` / `queue_timeout`。
- `RenderLimits` 新增 `max_nodes` 与 `max_canvas_pixels` 两个公开字段，并标记 `#[non_exhaustive]`：用字段字面量构造 `RenderLimits` 的代码改为 `RenderOptions::limits()` / `.max_nodes()` / `.max_canvas_pixels()` / `RenderBudget::limits()`。同样，这是最后一次因为“新增预算字段”而需要改下游构造。
- `RenderLimits::unlimited()` 标记 `#[deprecated]`，改用 `RenderLimits::offline()`：无上限只属于离线批处理。`bypassLimits` / `bypass_limits` 从“取消限制”改为“升到确认档”（`RenderLimits::confirmed()`）。
- 默认预算新增节点数与画布上限（500 节点 / 24 MP）。超过的图在 0.7.0 会返回 `too_large`，需要用户点 “Render anyway” 或宿主放宽预算：这是行为变更，不只是修复。
- `RenderScheduler::schedule()` 保持原签名（等价于 `RenderPriority::Normal`），新增 `schedule_with_priority()`；导出桥改走同一个调度器，`MermaidBridge::get_svg()` / `export_png_base64()` 的签名不变。
- 适配器新增 `resolveMermaidStreamId()` / `mermaidBlockAnchor()` / `isBlockStreaming()` 三个导出函数；`TextViewCodeBlock` 新增可选字段 `id` / `blockId` / `index` / `revision` / `closed`。默认渲染出的 `streamId` 从一条消息共用一个变成每块一个，宿主无需改动就能拿到新行为。

### 0.8.0

`MermaidViewProps` 与 TSX 组件属性保持不变；变化集中在 `RenderedDiagram`、流程图边数预算与终端渲染：

- `RenderedDiagram` 改为共享 SVG（`Arc<String>`）并移除常驻 `data_uri` 字段：`diagram.svg` / `diagram.width` / `diagram.height` 改为 `diagram.svg()` / `diagram.width()` / `diagram.height()`（另提供 `svg_shared()`）；Data URI 按需调用 `diagram.to_data_uri()`；手动构造改用 `RenderedDiagram::new(svg, width, height)?`。
- `RenderLimits` 新增 `max_edges` 字段（默认 1,000 条、确认档 4,000 条、离线档不限；分组连线按展开后计数），新增 `RenderOptions::max_edges()`。因 `RenderLimits` 在 0.7.0 已标 `#[non_exhaustive]`，通过 builder / `RenderBudget` / `Default` 构造的代码无需改动，但默认超过 1,000 条展开边的流程图在 0.8.0 会返回 `too_large`（行为变更）。
- `AsciiRenderOptions` 新增公开字段 `limits`（完整结构体字面量需补 `limits: Default::default()`，或改用 `.limits(...)` builder）；终端渲染默认启用 128 KiB 源码 / 1,000 条展开边 / 2 秒预算，新增 `render_mermaid_ascii_controlled()`。
- CLI 与 JSON 请求新增 `--budget` / `"budget"` 选项（`default` / `confirmed` / `offline`）。

### 0.9.0

- `RenderOptions` 与 `RenderOptionOverrides` 新增 `layout`（`FlowchartLayout`）与 `curve`（`EdgeCurve`）字段，并标记 `#[non_exhaustive]`：外部结构体字面量构造需改用 `Default::default()` 配合 builder 或字段赋值。
- `MermaidViewProps` 从 34 个字段扩到 36 个，新增 `layout` 与 `curve`（对应 TSX `layout` / `curve`）；使用 `mermaid_view()` builder 的代码无需改动，逐字段字面量需补 `..Default::default()`。
- 带调色板渲染默认启用 SVG 视觉润色（不透明圆角边标签药丸、流程图/状态图节点默认 `6px` 圆角、`1.5px`/`1.25px` 描边、`gantt` 柔和网格、`pie` 标题全图居中）并优化默认调色板混色权重。透明模式下边标签药丸只有填充、没有描边，避免相邻标签的药丸边框叠在一起。
- `--layout shoal` 与 `--curve` / `--node-spacing` / `--layer-spacing` 互斥：Shoal 布局固定间距且不支持曲线，同时传入会以用法错误（退出码 `2`）报错，JSON 与 Worker 请求（无论是否 `strict`）返回 `errorCode: "layout_conflict"`。
- `MermaidBridge` 的导出入口（`get_svg` / `export_png_base64`）对未知的 `layout` / `curve` 名字直接返回错误，不再静默回落；`<MermaidDiagram>` / `<MermaidViewer>` 的 `layout` / `curve` 属性仍与 `theme` 一致，宽松处理（未知名字回落到 `auto` / 无曲线）。

### 关于 1.0 前的 API 稳定性

`nsh-mermaid` 目前只以 Git tag 发布，尚未上传 crates.io，所以不存在 Cargo 版本约束的自动升级问题：升级就是把 `tag` 从 `0.8.0` 改成 `0.9.0`，再按上面的说明调整 `RenderOptions` / `RenderOptionOverrides` / `MermaidViewProps` 的构造方式。

## 发现差异怎么办

留最小复现：一段能跑的最短源码 + 期望画面 + 实际画面，在 [`tests/compatibility_test.rs`](../tests/compatibility_test.rs) 里加一行样例、一条 `ManualCheck` 和对应的断言。修不了就先在"已知差异"里写清楚，别让它只存在于某个 issue 的评论里。
