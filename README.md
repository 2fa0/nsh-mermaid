<div align="center">

# nsh-mermaid

**纯 Rust 原生 Mermaid 图表渲染引擎——零 WebView、零无头浏览器、零 Node.js**

专为 [Native Shell (NSH)](https://nsh.dev/) 构建，同时可作为纯 Rust 无头库、终端 Unicode / ASCII 渲染器或独立 JSON / NDJSON CLI Worker 使用。<br/>
底层基于 [Merman](https://github.com/Latias94/merman)（`0.12.4`），内置受 [`beautiful-mermaid`](https://github.com/lukilabs/beautiful-mermaid) 启发的双色主题派生引擎。

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/2fa0/nsh-mermaid?label=release)](https://github.com/2fa0/nsh-mermaid/releases)
[![Release Workflow](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml/badge.svg)](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml)

**简体中文** · [English](README.en.md)

[核心特性](#核心特性) · [渲染画廊](#渲染画廊) · [内置主题](#内置主题) · [安装](#安装) · [使用方式](#使用方式) · [开发与测试](#开发与测试)

<br/>

![nsh-mermaid 浅色主题、深色主题与终端 ASCII 渲染预览](assets/preview.png)

</div>

---

## 核心特性

> 在使用 NSH 构建自己的 harness 客户端时，发现 NSH 原生暂时不支持 Mermaid 渲染，于是决定直接用纯 Rust 实现一个。

绝大多数 Mermaid 集成方案为了画一张流程图，都需要拉起 WebView、Chromium 或 Node.js。`nsh-mermaid` 将整条渲染管线留在纯 Rust 进程内：

| 特性 | 说明 |
| --- | --- |
| **零浏览器开销** | 无 `WKWebView`、`WebView2`、Electron 或 Node.js 的冷启动延迟与内存暴涨，适合原生桌面应用、AI Agent 对话界面与本地开发工具。 |
| **默认兼容 `resvg`** | 启用 Merman 的 `SvgPipeline::resvg_safe()`，将 `<foreignObject>` 转为原生 `<text>`；采用纯 Rust sRGB 混色（无 CSS `color-mix()`）；自动扩展 `viewBox` 留白防裁切；支持 `transparent` 透明画布。 |
| **双色主题派生 + 15 套主题** | 仅传入 `bg` 与 `fg`（**Mono 模式**）即可派生整套和谐配色；也可在 **Enriched 模式**微调各色槽，或通过 `from_shiki_theme()` 直接复用 VS Code / Shiki 主题。 |
| **全图表分类色板重着色** | 由 `accent` 自动派生分类色板用于 pie、Git、journey、Gantt、quadrant、XY chart、timeline 与 C4，并借助 `quick-xml` 替换 Journey / C4 等内置硬编码配色（保留源码手写色值）。 |
| **多种接入方式** | 同时提供 NSH TSX `<MermaidDiagram />`、NSH Rust `mermaid_view()`、零 NSH 依赖纯 Rust 无头库、终端 Unicode / ASCII 渲染器及独立 CLI `nsh-mermaid-cli`。 |
| **流式接入** | `streaming` + `streamId` 让还没写完的半截源码保留上一张有效的图（不再闪错误），`debounceMs` 合并每秒几十次的更新；`fit="contain"` 在窄窗口等比缩小。 |
| **可退出位图** | 可选 `png` feature：`RenderedDiagram::to_png(scale)` 用 resvg 栅格化最终 SVG，主题、透明背景与留白和预览一致；CLI 可用 `render -o *.png` 直接出图。 |
| **覆盖生产细节** | NSH 内 `theme="auto"` 自动响应浅色 / 深色切换；覆盖 Mermaid v12 的 34 类图表；支持流程图引号规范化、失败重试式 XML / HTML 实体解码、类型化 SVG 样式覆写及 64 项配置感知 LRU 缓存。 |

---

## 渲染画廊

以下图片均由 `nsh-mermaid` 纯 Rust 引擎直接渲染输出，未经浏览器或外部渲染器二次处理。

支持范围、样例与已知差异见 [兼容性清单](docs/compatibility.md)。

### 多图表类型实渲染

| | |
| :---: | :---: |
| ![时序图（catppuccin-mocha）](assets/gallery/sequence.png)<br/>**时序图（Sequence）** · `catppuccin-mocha` | ![状态图（dracula）](assets/gallery/state.png)<br/>**状态图（State）** · `dracula` |
| ![实体关系图（nord）](assets/gallery/er.png)<br/>**实体关系图（ER）** · `nord` | ![类图（github-light）](assets/gallery/class.png)<br/>**类图（Class）** · `github-light` |
| ![饼图（tokyo-night-storm）](assets/gallery/pie.png)<br/>**饼图（Pie · 分类色板派生）** · `tokyo-night-storm` | ![甘特图（catppuccin-latte）](assets/gallery/gantt.png)<br/>**甘特图（Gantt · 分类色板派生）** · `catppuccin-latte` |

### 多主题与双色 Mono 模式

同一段 Mermaid 源码在不同内置主题及仅传入两个颜色（`bg: "#0a1628"`、`fg: "#60a5fa"`）的 Mono 模式下的渲染效果：

![多主题与双色 Mono 模式对比](assets/gallery/themes.png)

---

## 内置主题

内置 15 套精选主题，另有自动跟随系统外观的 `auto`，以及兼容旧用法的 5 套经典 Mermaid 预设（`default`、`dark`、`forest`、`neutral`、`base`）：

| 浅色主题 | 深色主题 |
| --- | --- |
| `zinc-light` | `zinc-dark` |
| `github-light` | `github-dark` |
| `tokyo-night-light` | `tokyo-night`、`tokyo-night-storm` |
| `catppuccin-latte` | `catppuccin-mocha` |
| `nord-light` | `nord` |
| `solarized-light` | `solarized-dark` |
| | `dracula`、`one-dark` |

> `auto` 默认在浅色模式使用 `tokyo-night-light`、深色模式使用 `tokyo-night`，并开启透明画布，让图表直接融入宿主卡片。

---

## 安装

### NSH 应用（`nsh.json`）

```bash
nsh add github:2fa0/nsh-mermaid@0.3.0
```

或在 `nsh.json` 中引用本地路径：

```json
{
  "dependencies": {
    "nsh-mermaid": { "path": "../nsh-mermaid" }
  }
}
```

### Rust Crate（`Cargo.toml`）

```toml
# 包含 NSH 原生组件绑定（默认启用 ["nsh", "fast"]）
nsh-mermaid = "0.3"

# 纯 Rust 无头引擎 + 终端 ASCII 渲染器（零 NSH 运行时依赖）
nsh-mermaid = { version = "0.3", default-features = false, features = ["fast"] }
```

也可直接通过 Git 依赖拉取最新 `main` 分支：

```toml
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", default-features = false, features = ["fast"] }
```

### Feature 说明

| Feature | 默认启用 | 说明 |
| --- | :---: | --- |
| `nsh` | 是 | 启用 NSH 原生模块注册与 `MermaidView` / `mermaid_view()` 组件 |
| `fast` | 是 | 启用 Merman 的 `Renderer::fast()` 精简 SVG 快速路径，必要时自动回退至 Mermaid v12 完整兼容路径 |
| `cli` | 否 | 构建独立的 `nsh-mermaid-cli` JSON / NDJSON 可执行文件（不依赖 NSH） |
| `png` | 否 | 通过 resvg 导出 PNG（`RenderedDiagram::to_png`），并让 CLI 支持 `render -o *.png` |

---

## 使用方式

### 1. NSH TSX 组件

```tsx
import { MermaidDiagram } from "nsh-mermaid/tsx";

const chart = `
flowchart TD
  A[User Prompt] --> B{Agent Loop}
  B -->|Tool Call| C[Native Rust Ext]
  B -->|Answer| D[Markdown + Mermaid]
`;

// 默认即开启 theme="auto"（tokyo-night-light <-> tokyo-night）与透明画布
export function DiagramCard() {
  return (
    <MermaidDiagram
      code={chart}
      borderRadius={8}
      strokeWidth={1.5}
    />
  );
}

// Mono 模式：仅提供双色即可派生整套配色
export function MonoDiagram() {
  return (
    <MermaidDiagram
      code={chart}
      theme="base"
      colors={{ bg: "#0a1628", fg: "#60a5fa" }}
      padding={20}
    />
  );
}

// 生成中：还没写完的源码保留上一张有效的图，150 ms 静默后才提交
export function StreamingCard({ code, isGenerating, blockId }) {
  return (
    <MermaidDiagram
      code={code}
      streaming={isGenerating}
      streamId={blockId}
      debounceMs={150}
    />
  );
}

// 窄窗口：等比缩小到 320 点宽，不放大
export function NarrowCard() {
  return <MermaidDiagram code={chart} fit="contain" maxWidth={320} />;
}
```

### 2. NSH Rust 组件

`mermaid_view()` 默认使用 `theme = "auto"`，自动跟踪 NSH 的响应式 `dark()` 信号（浅色模式为 `tokyo-night-light`，深色模式为 `tokyo-night`），并使用透明画布。

```rust
use nsh_core::prelude::*;
use nsh_mermaid::mermaid_view;

fn diagram_card() -> impl IntoElement {
    view().p_4().child(
        mermaid_view()
            .code("flowchart LR\n  A[Start] --> B[Native SVG]")
            .light_theme("github-light")
            .dark_theme("tokyo-night")
            .transparent(false),
    )
}
```

### 3. 纯 Rust 无头引擎（SVG 与 Data URI）

无头渲染不存在宿主外观信号：`MermaidTheme::Auto` 默认按浅色（`TokyoNightLight`）解析，除非通过 `.resolve_theme(is_dark)` 或 `.resolve_theme_with(is_dark, light, dark)` 显式指定。

```rust
use nsh_mermaid::{DiagramColors, MermaidTheme, RenderOptions, render_mermaid};

// 使用内置主题预设
let rendered = render_mermaid(
    "sequenceDiagram\n  Alice->>Bob: Hello",
    &RenderOptions::with_theme(MermaidTheme::TokyoNight),
)?;
// 可直接读取 rendered.svg、rendered.data_uri、rendered.width、rendered.height

// Mono 模式（仅指定 bg 与 fg）
let mono = render_mermaid(
    "flowchart LR\n  A --> B",
    &RenderOptions::mono("#1a1b26", "#a9b1d6").transparent(true),
)?;

// Enriched 模式 + SVG 样式覆写
let custom = render_mermaid(
    "flowchart TD\n  A --> B",
    &RenderOptions::default()
        .colors(DiagramColors::mono("#1e1e2e", "#cdd6f4").with_accent("#cba6f7"))
        .font("Inter, sans-serif")
        .padding(24.0)
        .border_radius(8.0)
        .stroke_width(1.5),
)?;
```

- 启用 `png` feature 后可把最终 SVG 栅格化（主题、透明背景、样式覆写与留白都和预览一致）：`rendered.to_png(2.0)?`，写文件的路径由调用方决定。
- 解析失败时 `diagnose(source)` 返回引擎的结构化诊断（错误码、可映射时的行列），不必解析错误字符串；`RenderError` 枚举本身没有变化。
- 使用 `with_overrides` 可按字段覆盖解析后的预设配色；使用 `colors` 或 `mono` 可设置独立配色。
- 在 Rust 中可通过 `from_shiki_theme(&shiki_theme)`、在 TSX 中可通过 `fromShikiTheme(theme)` 直接从 Shiki / VS Code TextMate 主题提取配色。
- 原有的 `nsh_mermaid::engine` 导入路径仍可使用；若对原有五个 `MermaidTheme` 变体做了穷尽匹配，升级时请处理新增主题或增加兜底分支。

### 4. 终端 ASCII / Unicode 渲染

支持将 Flowchart、State、Sequence、Class 和 ER 图直接渲染为 Unicode 框线图或纯 ASCII 字符画，并可基于任意内置主题输出 16 色、256 色、24 位 TrueColor ANSI 或 HTML `<span>` 着色结果：

```rust
use nsh_mermaid::{AsciiRenderOptions, ColorMode, MermaidTheme, render_mermaid_ascii};

let ascii = render_mermaid_ascii(
    "flowchart LR\n  A[Input] --> B[Rust Engine] --> C[Terminal]",
    &AsciiRenderOptions::default()
        .color_mode(ColorMode::TrueColor)
        .with_mermaid_theme(MermaidTheme::TokyoNight),
)?;
println!("{ascii}");
```

> 终端渲染底层使用 Merman 的 Mermaid 解析和布局，遇到不支持的图表类型或语法会返回错误。

### 5. 独立 JSON / NDJSON 命令行工具（`nsh-mermaid-cli`）

可直接从 [GitHub Releases](https://github.com/2fa0/nsh-mermaid/releases) 下载 macOS（Apple Silicon / Intel）、Linux（x86_64 / arm64）和 Windows（x86_64）预编译二进制文件，或自行从源码编译（零 NSH 依赖），方便 Go、Python、Node.js、Swift 等语言通过标准输入输出调用：

```bash
cargo build --release --no-default-features --features "fast,cli" --bin nsh-mermaid-cli
```

单次模式（从标准输入读取单个 JSON 对象）：

```bash
echo '{"code":"flowchart LR\nA-->B","theme":"tokyo-night","transparent":true}' \
  | ./target/release/nsh-mermaid-cli
```

常驻 Worker 模式（通过标准输入输出收发 NDJSON，内置 panic 隔离与进程内 LRU 缓存）：

```bash
./target/release/nsh-mermaid-cli --worker
```

每行响应格式如下：

```json
{"ok":true,"dataUri":"data:image/svg+xml;base64,...","width":182.0,"height":74.0}
```

也可以直接把 Mermaid 文件转成图片（PNG 需要带 `png` feature 构建；默认不覆盖已有文件，未知参数会报错退出而不是退回 stdin 等待）：

```bash
nsh-mermaid-cli render diagram.mmd -o diagram.svg
nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2
```

请求里加 `"strict": true` 可让配置错误显式失败：拼错主题返回 `ok:false` 与 `errorCode:"unknown_theme"`，解析失败带稳定错误码，位置只在能映射回你写的原文时才给 `line` / `column`。不加 `strict` 时响应与 0.3.0 完全一致。

---

## 开发与测试

```bash
# 运行纯 Rust 引擎、主题、SVG 样式、resvg 兼容性与 ASCII 测试（无需 NSH 宿主）
cargo test --no-default-features

# 运行包含 PNG 导出与文件模式 CLI 的测试
cargo test --no-default-features --features fast,cli,png

# 运行包含 NSH 绑定的完整测试套件
cargo test

# 构建独立命令行工具
cargo build --no-default-features --features "fast,cli" --bin nsh-mermaid-cli

# 运行 macOS 交互式 NSH 示例应用
cd examples/demo
nsh run --target macos
```

---

## 开源协议

本项目基于 [Apache License, Version 2.0](LICENSE) 协议开源。
