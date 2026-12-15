<div align="center">

# nsh-mermaid

**用纯 Rust 把 Mermaid 渲染成 SVG、PNG 或终端文本——零 WebView、零无头浏览器、零 Node.js**

专为 [Native Shell (NSH)](https://nsh.dev/) 构建，同时可作为纯 Rust 无头库、终端 Unicode / ASCII 渲染器或独立 JSON / NDJSON CLI Worker 使用。<br/>
底层基于 [Merman](https://github.com/Latias94/merman)（`0.12.4`），内置受 [`beautiful-mermaid`](https://github.com/lukilabs/beautiful-mermaid) 启发的双色主题派生引擎。

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/2fa0/nsh-mermaid?label=release)](https://github.com/2fa0/nsh-mermaid/releases)
[![Release Workflow](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml/badge.svg)](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml)

**简体中文** · [English](README.en.md)

[30 秒上手](#30-秒上手) · [核心特性](#核心特性) · [渲染画廊](#渲染画廊) · [与-Merman-的关系](#与-merman-的关系) · [内置主题](#内置主题) · [安装](#安装) · [使用方式](#使用方式) · [下载命令行工具](#下载命令行工具) · [开发与测试](#开发与测试)

<br/>

![nsh-mermaid 浅色主题、深色主题与终端 ASCII 渲染预览](assets/preview.png)

</div>

---

## 30 秒上手

需要 **Rust 1.97+**（只用无头引擎可以降到 1.95，`nsh` feature 需要 1.97；都无需 NSH 运行时、Node.js 或浏览器），调用后返回 `RenderedDiagram { svg, data_uri, width, height }`；如需导出 PNG，启用 `png` feature。

```toml
# Cargo.toml —— 纯 Rust 无头引擎，不依赖 NSH
[dependencies]
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.5.0", default-features = false, features = ["fast"] }
```

```rust
// src/main.rs —— 完整可运行：渲染、写文件、错误往上抛
use nsh_mermaid::{RenderOptions, render_mermaid};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let diagram = render_mermaid(
        "flowchart LR\n  A[输入] --> B[渲染] --> C[完成]",
        &RenderOptions::default(),
    )?;
    std::fs::write("diagram.svg", &diagram.svg)?;
    println!("wrote diagram.svg ({} x {} points)", diagram.width, diagram.height);
    Ok(())
}
```

```sh
cargo run
open diagram.svg          # Windows: start diagram.svg
```

更完整的走查（PNG、终端输出、常见问题）见 [Rust 快速开始](docs/quickstart-rust.md)。

### 按场景选择

| 我想做什么 | 入口 / 命令 | 所需配置 |
| --- | --- | --- |
| 在 Rust 服务里画图 | 上面那段程序 | `default-features = false, features = ["fast"]` |
| 在 NSH 原生界面显示图表 | [TSX 组件](#1-nsh-tsx-组件) / [`mermaid_view()`](#2-nsh-rust-组件) | 默认 `nsh, fast`（支持 `streaming`、`fit`） |
| 在终端里预览图表 | `nsh-mermaid-cli render diagram.mmd --format unicode` | 预编译 CLI 或 `features = ["fast", "cli"]` |
| 在 Python / Go 等语言调用 | [JSON 单次或 NDJSON Worker](#5-独立-json--ndjson-命令行工具nsh-mermaid-cli) | 预编译 CLI 或 `features = ["fast", "cli"]` |
| 把图表导出为 PNG | `nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2` | 启用 `png` feature（或使用官方 Release 包） |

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
| **原生 XY Chart 渲染** | `xychart-beta` 走专用管线：点阵网格、顶部圆角柱、平滑曲线、图例与同色系多系列色板；终端侧用 `█` 与 `╭╮╰╯` 画柱线，横向图表按中文字宽对齐分类标签。解析不了的语法自动回退 Merman，`xychart_native(false)` 可切回原管线。 |
| **Web 换肤与交互** | `SvgColorMode::CssVars` 把颜色写成 `var(--bg)` / `color-mix()`，浏览器改根节点变量即可换主题；`interactive(true)` 给原生 XY Chart 加纯 CSS `:hover` 气泡。PNG 会明确拒绝 CSS 变量模式，不会静默丢色。 |
| **可导出 PNG** | 可选 `png` feature：`RenderedDiagram::to_png(scale)` 用 resvg 栅格化最终 SVG，主题、透明背景与留白和预览一致；CLI 可用 `render -o *.png` 直接出图。 |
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

## 同一张图，三种输出

源文件 `diagram.mmd` 只写一次，三种输出用同一套解析、主题和留白：

```mermaid
flowchart LR
  输入 --> 渲染 --> 完成
```

```sh
# SVG：默认不覆盖已存在的文件
nsh-mermaid-cli render diagram.mmd -o diagram.svg
# PNG：需要 png feature，2 倍分辨率，缺失字体时会提示
nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2
# 终端：重定向时默认无 ANSI；要颜色加 --color truecolor
nsh-mermaid-cli render diagram.mmd --format unicode
```

```text
┌──────┐     ┌──────┐     ┌──────┐
│ 输入 ├────►│ 渲染 ├────►│ 完成 │
└──────┘     └──────┘     └──────┘
```

同一份源码在 Rust 里是 `render_mermaid`（SVG / PNG）或 `render_mermaid_ascii`（终端），输出与命令行逐像素一致，因为两边走的是同一条管线。

## 与 Merman 的关系

`nsh-mermaid` 不是另一个 Mermaid 解析器，而是围绕 [Merman](https://github.com/Latias94/merman) 的一层接入：

| 谁 | 负责什么 |
| --- | --- |
| Merman | Mermaid 语法解析、布局、SVG 结构、终端 ASCII 渲染内核 |
| `nsh-mermaid` | 源码预处理（引号规范化、实体解码、图表类型识别）、主题与双色派生、SVG 后处理（resvg 安全化、样式覆盖、留白）、渲染缓存与流式显示状态、NSH 组件、PNG 导出、CLI |
| 你的宿主 | 决定在哪儿显示、什么时候重新渲染、输出写到哪 |

需要这层的原因：官方 Mermaid 的默认输出依赖浏览器（`foreignObject`、CSS 变量、`color-mix()`），而 `nsh-mermaid` 产出的是 resvg / 原生 `<Image>` 能直接光栅化的 SVG，并把主题、导出和流式体验收敛到一套 API。只需要"给字符串、拿 SVG"的话，直接用 Merman 也可以。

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

### 无头 Rust（推荐先试）

通过 Git 标签引入（不拉取 NSH 运行时）：

```toml
[dependencies]
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.5.0", default-features = false, features = ["fast"] }
```

或从 crates.io 引入（发布后可用）：

```toml
[dependencies]
nsh-mermaid = { version = "0.5", default-features = false, features = ["fast"] }
```

### NSH 应用（`nsh.json`）

```bash
nsh add github:2fa0/nsh-mermaid@0.5.0
```

需要原生组件时用默认 feature，`MermaidView` / `mermaid_view()` 与 `theme="auto"` 都在里面：

```toml
[dependencies]
nsh-mermaid = { version = "0.5" }            # 默认 ["nsh", "fast"]
```

或在 `nsh.json` 中引用本地路径：

```json
{
  "dependencies": {
    "nsh-mermaid": { "path": "../nsh-mermaid" }
  }
}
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

### 各入口的默认值

同一份显式配置在任何入口都会得到同样的颜色和尺寸（`tests/config_contract.rs` 守着这条）。默认值不同是有意的：

| 入口 | 主题默认 | 透明默认 |
| --- | --- | --- |
| `render_mermaid`（Rust 无头） | `MermaidTheme::Auto`，没有宿主外观信号时按浅色解析 | `false`，带底色 |
| `<MermaidDiagram>`（TSX） | `theme="auto"`，跟随 `colorScheme()` | `true`，透明 |
| `mermaid_view()`（NSH Rust） | `auto` | `true` |
| CLI JSON 与 `render` | `default` | `false`，请求里 `transparent:true` 或参数 `--transparent` 打开 |

注意 `with_overrides` 与 `mono()` 的区别：前者替换当前主题的指定色槽，其余槽位仍来自主题；后者用 bg / fg 派生整套配色并把主题切到 `base`。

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

// 生成中：还没写完的源码保留上一张有效的图
// 每次改动的静默期默认 150 ms；持续输入时最多每 600 ms 提交一次预览。
// 提交上限取 600 ms 与 debounceMs 中较大者，所以 debounceMs={1000} 会变成约每秒提交一次。
// streamVersion 在每次写入 code 时递增：两条消息正文相同时，组件靠它区分"同一张图"和"正文还没到"。
export function StreamingCard({
  code,
  isGenerating,
  blockId,
  revision,
}: {
  code: string;
  isGenerating: boolean;
  blockId: string;
  revision: number;
}) {
  return (
    <MermaidDiagram
      code={code}
      streaming={isGenerating}
      streamId={blockId}
      streamVersion={revision}
      debounceMs={150}
    />
  );
}

// 窄窗口：等比缩小到 320 点宽，不放大
export function NarrowCard() {
  return <MermaidDiagram code={chart} fit="contain" maxWidth={320} />;
}

// 取回渲染结果与失败原因：默认错误卡片已经带行列号和修复提示，
// 这里让宿主自己决定怎么展示，或做复制源码、点击重试这类交互。
export function DiagnosticCard({ code }: { code: string }) {
  return (
    <MermaidDiagram
      code={code}
      onRender={({ width, height }) => console.log("diagram", width, height)}
      onError={({ message, line, column, help, code: parserCode }) =>
        console.log("failed", parserCode, message, line, column, help)
      }
    />
  );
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

- 启用 `png` feature 后可把最终 SVG 栅格化（主题、透明背景、样式覆写与留白均与预览一致）：`rendered.to_png(2.0)?`，如需自定义字体可用 `PngOptions::with_font_files`。
- 解析失败时可用 `diagnose(source)` 获取结构化诊断（错误码与可映射时的行列位置），不必解析错误字符串。
- 使用 `with_overrides` 可按字段覆盖解析后的预设配色；使用 `colors` 或 `mono` 可设置独立配色。
- 在 Rust 中可通过 `from_shiki_theme(&shiki_theme)`、在 TSX 中可通过 `fromShikiTheme(theme)` 直接从 Shiki / VS Code TextMate 主题提取配色。
- 有主题 JSON 文件时直接用 `from_shiki_theme_json(&json)`：允许 JSONC 注释与尾逗号，`scope` 支持逗号串或数组，8 位带 Alpha 的选区色会按 `bg` 混合成实色。
- XY Chart 相关开关：`interactive(true)` 输出悬停气泡，`color_mode(SvgColorMode::CssVars)` 输出 CSS 变量，`xychart_native(false)` 回到 Merman 的 XY Chart 渲染器。
- 资源预算：每次渲染默认限制源码 128 KiB、产物 SVG 4 MiB、整次渲染 2 秒。`RenderOptions::limits(RenderLimits::unlimited())` 全关，`.max_source_bytes(..)` / `.max_svg_bytes(..)` / `.timeout(..)` 单独调整；超限返回 `RenderError::TooLarge`，超时或取消返回以 `render cancelled` 开头的 `RenderError::Engine`。缓存命中同样受产物上限约束。
- 缓存双上限：LRU 最多 64 条、约 16 MiB 载荷；`render_mermaid_shared()` / `cached_mermaid()` 返回 `Arc<RenderedDiagram>`，命中时不再复制 SVG 与 Base64 字符串。`render_cache_bytes()` 可读出当前占用。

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
# 只要 JSON / SVG
cargo build --release --no-default-features --features "fast,cli" --bin nsh-mermaid-cli
# 需要 PNG 输出（render -o *.png）
cargo build --release --no-default-features --features "fast,cli,png" --bin nsh-mermaid-cli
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

文件模式（PNG 需要带 `png` feature 构建）：

```bash
nsh-mermaid-cli --help                                  # 用法、当前构建支持的格式、示例
nsh-mermaid-cli render --help
nsh-mermaid-cli render diagram.mmd -o diagram.svg       # 格式取自扩展名
nsh-mermaid-cli render - --format svg < diagram.mmd > out.svg   # 管道：源码进、SVG 出
nsh-mermaid-cli render diagram.mmd --format unicode      # 终端预览，默认无 ANSI
nsh-mermaid-cli render diagram.mmd -o dark.png --theme tokyo-night --transparent --scale 2
nsh-mermaid-cli render diagram.mmd -o cjk.png --font-file /path/NotoSansCJKsc-Regular.otf
nsh-mermaid-cli render diagram.mmd --format unicode --color auto   # 按终端能力选颜色，重定向时保持纯文本
nsh-mermaid-cli render chart.mmd --format svg --bg '#0a1628' --fg '#60a5fa'        # Mono 模式
nsh-mermaid-cli render chart.mmd --format svg --shiki-theme ./tokyo-night.json     # 直接读 VS Code 主题
nsh-mermaid-cli render chart.mmd --format svg --theme tokyo-night --css-vars       # 浏览器端换肤
nsh-mermaid-cli render chart.mmd --format svg --interactive                        # XY Chart 悬停气泡
```

**参数与行为约束**：
- `--format` 与 `-o` 的扩展名冲突会报错；已有输出文件一律不覆盖。
- `--scale` 与 `--font-file` 仅对 PNG 生效（对 SVG 传 `--scale` 也会报错）；`--color` 仅对终端输出生效；PNG 字体栈全部未命中时会在 `stderr` 提示。
- `--interactive` 与 `--css-vars` 仅对 SVG 生效；`--css-vars` 需要带色板的主题（`--theme` 预设、`--bg` / `--fg` 或 `--shiki-theme`）；`--shiki-theme` 与 `--theme` 互斥。
- 未知主题与未知参数在读取 stdin 前即返回退出码 `2`（`0` 成功，`1` 渲染或 IO 失败，`2` 用法错误）。

**JSON `strict` 模式**：请求中传入 `"strict": true` 可让配置错误显式失败——拼错主题返回 `ok:false` 与 `errorCode:"unknown_theme"`，解析失败附带稳定错误码及可映射回原文的 `line` / `column`（先按原文解析，失败才重试实体解码，前置空行、CRLF 与中文均按原文行列计算）。默认模式下宽松解析，无法反序列化（如缺少 `code` 或 JSON 损坏）时返回 `ok:false` 与 `errorCode:"invalid_json"`。


---

## 下载命令行工具

每个发布压缩包里都有可执行文件、`sample.mmd`、`README.md`、`compatibility.md` 和 `USAGE.txt`（`--help` 的输出）。按系统选包：

| 系统 | 架构 | 压缩包 |
| --- | --- | --- |
| macOS | Apple Silicon | `nsh-mermaid-cli-aarch64-apple-darwin.tar.gz` |
| macOS | Intel | `nsh-mermaid-cli-x86_64-apple-darwin.tar.gz` |
| Linux | x86_64 | `nsh-mermaid-cli-x86_64-unknown-linux-gnu.tar.gz` |
| Linux | arm64 | `nsh-mermaid-cli-aarch64-unknown-linux-gnu.tar.gz` |
| Windows | x86_64 | `nsh-mermaid-cli-x86_64-pc-windows-msvc.zip` |

```bash
# macOS / Linux
tar -xzf nsh-mermaid-cli-aarch64-apple-darwin.tar.gz
cd nsh-mermaid-cli-aarch64-apple-darwin
./nsh-mermaid-cli --help
./nsh-mermaid-cli render sample.mmd -o sample.svg
./nsh-mermaid-cli render sample.mmd -o sample.png --scale 2
```

```powershell
# Windows (PowerShell)
Expand-Archive nsh-mermaid-cli-x86_64-pc-windows-msvc.zip
cd nsh-mermaid-cli-x86_64-pc-windows-msvc
.\nsh-mermaid-cli.exe --help
.\nsh-mermaid-cli.exe render sample.mmd -o sample.svg
```

`sample.svg` 已存在时命令会失败而不是覆盖：删掉它或换个输出路径再跑。

---



## 从 0.4 升级到 0.5

0.5.0 的破坏性变更都在 `nsh` feature 的视图层：

- `MermaidViewProps` 从 31 个字段扩到 33 个，新增 `on_render` / `on_error`（TSX `onRender` / `onError`）。用 `mermaid_view()` builder 的代码不用改；逐字段写结构体字面量的调用方补 `..Default::default()`。
- `ViewContent::Diagram` 与 `ViewState` 改为持有 `Arc<RenderedDiagram>`。直接构造 `ViewContent::Diagram(diagram)` 的地方要写 `Arc::new(diagram)`；`ViewState::content()` 现在接收 `Result<Arc<RenderedDiagram>, RenderError>`，`render_mermaid()` 的返回值没变。

同一版还改了四处行为，都不涉及签名：`RenderOptions` 新增 `limits`（源码 128 KiB / SVG 4 MiB / 2 秒，`RenderLimits::unlimited()` 放开全部预算）；`MermaidView` 的未命中渲染移到后台线程，过期回包按请求序号丢弃；LRU 在 64 条之外再受 16 MiB 载荷预算约束；CLI 的帮助文本按实际编译的 feature 生成。

只用无头引擎（不启用 `nsh` feature）的项目不受破坏性变更影响：`render_mermaid()`、`render_mermaid_ascii()` 与 CLI 参数保持兼容，`RenderOptions` 只是多了字段，用 `..Default::default()` 构造的字面量不用改。

---



## 开发与测试

```bash
# 文档测试：首页示例会真的渲染并断言 SVG / 主题 / 终端输出
cargo test --doc

# 三个可运行示例
cargo run --example svg -- diagram.svg
cargo run --example terminal
cargo run --features png --example png -- diagram.png

# 运行纯 Rust 引擎、主题、SVG 样式、resvg 兼容性与 ASCII 测试（无需 NSH 宿主）
cargo test --no-default-features

# 运行包含 PNG 导出与文件模式 CLI 的测试
cargo test --no-default-features --features fast,cli,png

# 运行包含 NSH 绑定的完整测试套件
cargo test

# 构建独立命令行工具（要 PNG 输出就加上 png，见下面 CLI 一节）
cargo build --no-default-features --features "fast,cli,png" --bin nsh-mermaid-cli

# 运行 macOS 交互式 NSH 示例应用
cd examples/demo
nsh run --target macos
```

---

## 开源协议

本项目基于 [Apache License, Version 2.0](LICENSE) 协议开源。
