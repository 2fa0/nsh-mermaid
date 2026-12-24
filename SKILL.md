---
name: nsh-mermaid
description: 帮助开发者接入和使用 nsh-mermaid（纯 Rust Mermaid 渲染引擎，零 WebView/浏览器/Node.js）。当用户需要在 NSH 原生应用（TSX/Rust）、纯 Rust 项目、CLI 工具或跨语言（Go/Python/Node.js 等）项目中渲染 Mermaid 图表（SVG、PNG、终端 Unicode/ASCII）、接入 AI 流式 Markdown 图表、配置主题/预算/导出，或从 0.8 升级到 0.9 时使用。Integrate and use nsh-mermaid for native SVG, PNG, terminal ASCII/Unicode Mermaid rendering in NSH apps, headless Rust, CLI, or NDJSON workers.
---

# nsh-mermaid 接入指南

`nsh-mermaid`（当前版本 `0.9.0`）是纯 Rust 的 Mermaid 图表引擎，输出 `resvg` 兼容 SVG、PNG 与终端 Unicode/ASCII 字符画，不依赖浏览器或 Node.js。构建需要 **Rust 1.97+**（`rust-version` 为整包级声明，不随 feature 降级）。

## 1. 按场景选择接入路径

先确认开发者的宿主环境，再选对应路径，不要混用 NSH 与纯无头依赖配置：

| 场景 | 安装方式 | 核心入口 | 深入文档 |
| --- | --- | --- | --- |
| **NSH 应用（TSX / AI 对话界面）** | `nsh add github:2fa0/nsh-mermaid@0.9.0` | `<MermaidViewer>`、`createMermaidCodeBlockRenderer`、`<MermaidDiagram>`、`MermaidBridge` | [docs/nsh.md](docs/nsh.md) |
| **NSH 应用（Rust UI 树）** | `nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.9.0" }`（默认开 `nsh,fast`） | `mermaid_view()` | [docs/nsh.md](docs/nsh.md) |
| **纯 Rust 无头库** | `nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.9.0", default-features = false, features = ["fast"] }`（需 PNG 再加 `"png"`） | `render_mermaid`、`RenderedDiagram::to_png`、`render_mermaid_ascii` | [docs/quickstart-rust.md](docs/quickstart-rust.md) |
| **独立 CLI / 跨语言 Worker** | 下载 [GitHub Releases](https://github.com/2fa0/nsh-mermaid/releases) 或 `--no-default-features --features "fast,cli,png"` | `nsh-mermaid-cli render`、`nsh-mermaid-cli --worker` | [docs/cli.md](docs/cli.md) |

> 不要在同一个 `[dependencies]` 下写两行 `nsh-mermaid`，否则 Cargo 会报 `duplicate key`。

---

## 2. NSH 应用接入（TSX & Rust）

### 2.1 Markdown 消息流接入 `<TextView>`

适合 AI 对话消息：自动识别 ` ```mermaid ` / ` ```mmd ` 围栏并处理流式防抖。

```tsx
import { TextView } from "nsh/base";
import { createMermaidCodeBlockRenderer } from "nsh-mermaid/tsx";

export function AssistantMessage({
  markdown,
  messageId,
  isStreaming,
}: {
  markdown: string;
  messageId: string;
  isStreaming: () => boolean;
}) {
  const renderCodeBlock = createMermaidCodeBlockRenderer({
    streaming: isStreaming,
    streamIdPrefix: messageId,
    // viewer: false 可改为无工具栏的 <MermaidDiagram>
    // renderFallback: (block) => <MyCodeHighlighter block={block} />,
    diagramProps: {
      borderRadius: 8,
      strokeWidth: 1.5,
    },
  });

  return <TextView markdown={markdown} renderCodeBlock={renderCodeBlock} />;
}
```

接入 `<TextView>` 时注意三点：

1. **多图身份隔离**：单条消息包含多张图且首行相同（例如都以 `flowchart LR` 开头）时，默认首行锚点会冲突。让 Markdown 层传入 `blockId` / `index`，或显式传入 `streamId: (block) => ...`。
2. **非 Mermaid 代码块回退**：`renderCodeBlock` 会接管所有语言的代码块，默认仅提供等宽横向滚动卡片（无语法高亮）。需要语法高亮时必须传入 `renderFallback`。
3. **剪贴板权限**：使用 `<MermaidViewer>` 默认的复制源码 / 默认 SVG 与 PNG 导出行为时，宿主 `nsh.json` 必须配置 `"capabilities": { "clipboard": true }`；自定义 `onCopySource` / `onExportSvg` / `onExportPng` 则不需要。

### 2.2 独立卡片、流式控制与按需导出

- **带工具栏**（缩放、全屏、源码切换、导出、错误恢复栏）：用 `<MermaidViewer code={code} />`。
- **无工具栏轻量视图**：用 `<MermaidDiagram code={code} streaming={isGenerating} streamId={blockId} streamVersion={revision} debounceMs={150} fit="contain" maxWidth={480} />`。
- **按需导出**（避免每次渲染跨 QuickJS 桥传整段 SVG）：

```tsx
import {
  exportMermaidPngBase64,
  exportMermaidSvg,
  getMermaidCapabilities,
} from "nsh-mermaid/tsx";

const caps = getMermaidCapabilities(); // { png: boolean }
const svg = await exportMermaidSvg(code, { theme: "tokyo-night", transparent: true });
if (caps.png) {
  const pngDataUri = await exportMermaidPngBase64(code, 2, {
    theme: "tokyo-night",
    transparent: false,
  });
}
```

- **Rust 原生组件**：`nsh_mermaid::mermaid_view().code(...).light_theme("github-light").dark_theme("tokyo-night").transparent(false)`。

---

## 3. 纯 Rust 无头引擎接入

### 3.1 SVG 与 Data URI

```rust
use nsh_mermaid::{MermaidTheme, RenderOptions, render_mermaid};

let options = RenderOptions::with_theme(MermaidTheme::TokyoNight).transparent(true);
let diagram = render_mermaid("flowchart LR\n  A[输入] --> B[渲染] --> C[完成]", &options)?;

let svg: &str = diagram.svg();
let (w, h) = (diagram.width(), diagram.height());
let data_uri: String = diagram.to_data_uri(); // 按需生成
```

### 3.2 PNG 导出（需开启 `png` feature）

```rust
use nsh_mermaid::PngOptions;

// 默认 2 倍分辨率（上限 16 MP）
let png_bytes = diagram.to_png(2.0)?;

// 容器缺少中文字体时显式加载字体并检查缺失字体栈
let png_opts = PngOptions::default().with_font_files(["/path/NotoSansCJKsc-Regular.otf"]);
let missing: Vec<String> = diagram.missing_font_families(&png_opts);
let png_bytes = diagram.to_png_with(2.0, &png_opts)?;
```

### 3.3 终端 Unicode / ASCII 渲染

无需额外 feature，默认输出 Unicode 线框并遵守 128 KiB 源码 / 1,000 展开边 / 2 秒预算：

```rust
use nsh_mermaid::{AsciiRenderOptions, ColorMode, RenderBudget, render_mermaid_ascii};

let opts = AsciiRenderOptions::default()
    .use_ascii(false)
    .color_mode(ColorMode::Auto)
    .limits(RenderBudget::Confirmed.limits());
let text = render_mermaid_ascii(source, &opts)?;
```

需要取消或自定义截止时间时，调用 `render_mermaid_ascii_controlled(source, &opts, &control)`（传入的 `OperationControl` 会接管超时）。

### 3.4 主题、XY Chart 与诊断

- **内置主题**：`auto`（浅色 `tokyo-night-light` / 深色 `tokyo-night`）、15 套现代主题（`zinc-light`、`github-light`、`tokyo-night-light`、`catppuccin-latte`、`nord-light`、`solarized-light`、`zinc-dark`、`github-dark`、`tokyo-night`、`tokyo-night-storm`、`catppuccin-mocha`、`nord`、`solarized-dark`、`dracula`、`one-dark`）与 5 套经典预设（`default`、`dark`、`forest`、`neutral`、`base`）。
- **Mono 双色模式**：Rust 用 `RenderOptions::mono("#0a1628", "#60a5fa")`；TSX 用 `theme="base"` 配 `colors={{ bg: "#0a1628", fg: "#60a5fa" }}`。
- **VS Code / Shiki 主题直读**：Rust 用 `from_shiki_theme_json(&json)`（支持 JSONC 注释、尾逗号、8 位 Alpha）；TSX 用 `fromShikiTheme(theme)`。
- **浏览器端 CSS 变量换肤**：`RenderOptions::color_mode(SvgColorMode::CssVars)`。注意该模式**不能**用于 PNG 光栅化（会返回 `PngError::CssVariables`）。
- **XY Chart**：默认走原生管线（`.interactive(true)` 开启纯 CSS 悬停气泡）；需与 Mermaid v12 逐像素比对时设 `.xychart_native(false)`。
- **结构化语法诊断**：调用 `nsh_mermaid::diagnose(source)` 获取 `line` / `column` / `help`。

---

## 4. 独立 CLI 与跨语言 NDJSON Worker

### 4.1 命令行文件 / 管道模式

```bash
# 按扩展名自动推断 SVG / PNG
nsh-mermaid-cli render diagram.mmd -o diagram.svg
nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2 --theme tokyo-night --transparent
nsh-mermaid-cli render diagram.mmd -o cjk.png --font-file /path/NotoSansCJKsc-Regular.otf

# stdin -> stdout 与终端字符画
nsh-mermaid-cli render - --format svg < diagram.mmd > out.svg
nsh-mermaid-cli render diagram.mmd --format unicode --color auto

# 放宽大图预算（default | confirmed | offline）
nsh-mermaid-cli render large.mmd -o large.svg --budget confirmed
```

CLI 参数与行为约束：

- **不覆盖已有文件**：输出路径已存在时会直接报错退出。
- **参数互斥与范围**：`--scale` / `--font-file` 仅限 PNG；`--color` 仅限终端输出；`--interactive` / `--css-vars` 仅限 SVG；`--shiki-theme` 与 `--theme` 互斥；`--css-vars` 必须搭配带色板的主题。
- **退出码**：`0` 成功、`1` 渲染或 I/O 失败、`2` 用法错误。

### 4.2 常驻 NDJSON Worker（推荐跨语言接入）

Go / Python / Node.js / Swift 等宿主通过子进程 stdin / stdout 逐行收发 JSON，内置 panic 隔离与进程内 LRU 缓存：

```bash
nsh-mermaid-cli --worker
```

请求示例（推荐传 `"strict": true` 获取机器可读错误码与行列号）：

```json
{"id":"req-1","code":"flowchart LR\nA-->B","theme":"tokyo-night","transparent":true,"strict":true,"budget":"default"}
```

成功响应：

```json
{"id":"req-1","ok":true,"dataUri":"data:image/svg+xml;base64,...","width":182.0,"height":74.0}
```

失败响应包含 `ok: false`、`error`、`errorCode`（如 `invalid_json`、`request_too_large`、`unknown_theme`、`render_cancelled` 等）及可映射回原文的 `line` / `column`。单行协议上限为 8 MiB。

---

## 5. 必须遵守的约束与常见踩坑

编写或修改接入代码时，逐项核对以下规则：

1. **0.9.0 API 变更（勿用旧写法）**：
   - `RenderOptions` 与 `RenderOptionOverrides` 新增 `layout`（`FlowchartLayout`）与 `curve`（`EdgeCurve`）字段，并标记 `#[non_exhaustive]`：外部**不能**用结构体字面量构造，改用 `RenderOptions::default()` / `with_theme(...)` 配合 builder，或 `let mut o = RenderOptionOverrides::default(); o.layout = ...;`。
   - `MermaidViewProps` 从 34 个字段扩到 36 个，新增 `layout` 与 `curve`（对应 TSX `layout` / `curve`）；用 `mermaid_view()` builder 无需改动，逐字段字面量需补 `..Default::default()`。
   - NSH 依赖升到 `0.11`，`nsh.json` 要求 `nsh >= 0.11`；NSH 0.10 及更早的应用继续用 `0.8.0`。
   - `--layout shoal` 与 `--curve` / `--node-spacing` / `--layer-spacing` 互斥（Shoal 固定间距、不支持曲线），同时传入会报错；需要曲线或自定义间距就用 `--layout dagre`。
2. **0.8.0 API 变更（勿用旧写法）**：
   - `RenderedDiagram` 的 `svg` / `width` / `height` 是方法 `diagram.svg()` / `diagram.width()` / `diagram.height()`（另有 `svg_shared()`），不再是公开字段；Data URI 改为 `diagram.to_data_uri()`。
   - `RenderError` 与 `RenderLimits` 均标记 `#[non_exhaustive]`：匹配 `RenderError` 必须以 `_ => ...` 兜底；不要用结构体字面量构造 `RenderLimits`，改用 `RenderBudget::Default/Confirmed/Offline.limits()` 或 `RenderOptions` builder。
   - `RenderLimits::unlimited()` 已废弃，离线批处理改用 `RenderLimits::offline()`。
   - `AsciiRenderOptions` 新增 `limits` 字段，优先用 builder 方法或补齐 `..Default::default()`。
3. **分档预算与安全边界**：
   - `default`：128 KiB 源码 / 4 MiB SVG / 500 节点 / 24 MP 画布 / 1,000 流程图展开边 / 2s（CLI 为 30s）。
   - `confirmed`：512 KiB 源码 / 16 MiB SVG / 2,000 节点 / 96 MP 画布 / 4,000 流程图展开边 / 10s（CLI 为 30s）。
   - `offline`：无上限，**仅用于可信离线输入**；面向不可信/外部 JSON 时宿主必须限制可选档位。
   - TSX 的 `bypassLimits={true}`（以及 `<MermaidViewer>` 的「Render anyway」）是切到 `confirmed` 档，而非取消上限。
4. **输入清洗**：只传纯 Mermaid 源码，去掉 Markdown 起止围栏（```` ```mermaid ```` / ```` ``` ````）。
5. **图表类型支持边界**：SVG 支持流程图、时序图、类图、状态图、ER 图、饼图、甘特图、思维导图、XY 图与象限图；终端渲染不支持 `quadrantChart`（会明确报错）。完整支持矩阵见 [docs/compatibility.md](docs/compatibility.md)。
6. **版本升级**：从 `0.8` 升 `0.9` 或排查历史破坏性变更，先查 [CHANGELOG.md](CHANGELOG.md)。
