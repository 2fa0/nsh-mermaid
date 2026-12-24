<div align="center">

# nsh-mermaid

**纯 Rust 的 Mermaid 原生图表引擎——输出 SVG、PNG 与终端字符画，零 WebView、零浏览器、零 Node.js**

专为 [Native Shell (NSH)](https://nsh.dev/) 与 AI Agent 对话界面设计，同时提供纯 Rust 无头库与独立 CLI / Worker。<br/>
底层基于 [Merman](https://github.com/Latias94/merman)（`0.12.4`），内置受 [`beautiful-mermaid`](https://github.com/lukilabs/beautiful-mermaid) 启发的双色主题派生引擎。

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/2fa0/nsh-mermaid?label=release)](https://github.com/2fa0/nsh-mermaid/releases)
[![Release Workflow](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml/badge.svg)](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml)

**简体中文** · [English](README.en.md)

[按场景接入](#按场景接入) · [渲染画廊](#渲染画廊) · [快速上手](#快速上手) · [内置主题](#内置主题) · [与 Merman 的关系](#与-merman-的关系) · [文档导航](#文档导航)

<br/>

![nsh-mermaid 浅色主题、深色主题与终端 ASCII 渲染预览](assets/preview.png)

</div>

---

## 按场景接入

需要 **Rust 1.97+**。`rust-version` 是整包级声明，Cargo 不能按 feature 降级：只开无头引擎时依赖的最低版本是 1.95，但只要用这份包，构建就会按 1.97 检查。全链路不依赖浏览器或 Node.js：

| 使用场景 | 安装方式 | 详细文档 |
| --- | --- | --- |
| **NSH 原生应用 / AI 对话界面**（`<MermaidViewer>`、`<TextView>`、流式防抖、SVG/PNG 导出） | `nsh add github:2fa0/nsh-mermaid@0.9.0` | [NSH 集成指南](docs/nsh.md) |
| **纯 Rust 无头库**（SVG、Data URI、PNG、终端 Unicode/ASCII） | `nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.9.0", default-features = false, features = ["fast"] }` | [Rust 快速开始](docs/quickstart-rust.md) |
| **独立 CLI / 跨语言 Worker**（命令行导出、Go / Python / Node.js 调用） | 下载 [GitHub Releases](https://github.com/2fa0/nsh-mermaid/releases) 或 `--features "fast,cli,png"` | [CLI 与 Worker 指南](docs/cli.md) |

- **默认兼容 `resvg`**：采用 `SvgPipeline::resvg_safe()` 避免 `<foreignObject>`，纯 Rust sRGB 混色，自动扩展 `viewBox` 防裁切，支持透明画布。
- **共享 SVG 与低内存开销**：`RenderedDiagram` 以 `Arc<String>` 共享 SVG 内容，Data URI 改为按需调用 `to_data_uri()` 生成，减少大图复制与缓存占用；组件重绘在仅变更布局尺寸时复用图片源。
- **面向 AI 流式与高并发**：流式防抖保留上一张有效图；全局有界 `RenderScheduler`（按 `RenderPriority` 出队、合并相同请求、订阅者计数取消、排队超时与结构化 `QueueFull`）；64 条 / 16 MiB 零拷贝 LRU 缓存（`Arc`）与默认 128 KiB / 4 MiB / 24 MP / 500 节点 / 1,000 流程图边 / 2s 的分档资源预算（「Render anyway」升到确认档而不是取消上限），终端渲染同样遵守默认预算与取消控制。
- **CLI 分档预算与稳定性**：CLI 和 JSON Worker 支持 `--budget default|confirmed|offline`；修复多系列 XY Chart 图例裁切、ANSI16 颜色丢失、非有限样式值与流式单行围栏闭合标识抖动。
- **自有原生 XY Chart 管线**：`xychart-beta` 走圆角柱、平滑曲线、点阵网格与同色系色板，支持 Web CSS 变量换肤与纯 CSS `:hover` 气泡。

---

## 渲染画廊

以下全部由 `nsh-mermaid` 纯 Rust 引擎直接产出，支持范围与人工视觉对照记录见 [兼容性清单](docs/compatibility.md)。

| | |
| :---: | :---: |
| ![时序图（catppuccin-mocha）](assets/gallery/sequence.png)<br/>**Sequence** · `catppuccin-mocha` | ![状态图（dracula）](assets/gallery/state.png)<br/>**State** · `dracula` |
| ![实体关系图（nord）](assets/gallery/er.png)<br/>**ER** · `nord` | ![类图（github-light）](assets/gallery/class.png)<br/>**Class** · `github-light` |
| ![饼图（tokyo-night-storm）](assets/gallery/pie.png)<br/>**Pie（分类色板）** · `tokyo-night-storm` | ![甘特图（catppuccin-latte）](assets/gallery/gantt.png)<br/>**Gantt（分类色板）** · `catppuccin-latte` |

多内置主题与仅传双色（`bg: "#0a1628"`、`fg: "#60a5fa"`）的 Mono 模式对比：

![多主题与双色 Mono 模式对比](assets/gallery/themes.png)

---

## 快速上手

### 1. NSH 应用（TSX）

在 Markdown 消息中直接渲染可缩放、全屏、复制与导出 SVG / PNG 的图表卡片：

```tsx
import { TextView } from "nsh/base";
import { MermaidViewer, createMermaidCodeBlockRenderer } from "nsh-mermaid/tsx";

// 方式 A：接入 TextView 自动渲染 Markdown 中的 ```mermaid 代码块
export function MarkdownMessage({ markdown, id }: { markdown: string; id: string }) {
  const renderCodeBlock = createMermaidCodeBlockRenderer({ streamIdPrefix: id });
  return <TextView markdown={markdown} renderCodeBlock={renderCodeBlock} />;
}

// 方式 B：独立渲染单张图表（默认 theme="auto" 跟随深浅色 + 透明画布）
export function DiagramCard({ code }: { code: string }) {
  return <MermaidViewer code={code} borderRadius={8} strokeWidth={1.5} />;
}
```

> 完整 Props、流式参数、`MermaidBridge` 按需导出与 Rust `mermaid_view()` 用法见 [NSH 集成指南](docs/nsh.md)。

### 2. 纯 Rust 无头引擎

```toml
[dependencies]
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.9.0", default-features = false, features = ["fast"] }
```

```rust
use nsh_mermaid::{RenderOptions, render_mermaid};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let diagram = render_mermaid(
        "flowchart LR\n  A[输入] --> B[渲染] --> C[完成]",
        &RenderOptions::default(),
    )?;
    std::fs::write("diagram.svg", diagram.svg())?;
    Ok(())
}
```

> **从 0.8 升级到 0.9**：`RenderOptions` 与 `RenderOptionOverrides` 标记 `#[non_exhaustive]` 并新增 `layout` / `curve` 字段；`MermaidViewProps` 扩到 36 个字段；NSH 依赖升到 `0.11`。`--layout shoal` 与曲线/间距互斥，`MermaidBridge` 导出入口严格校验 `layout` / `curve`。详见[升级指南](CHANGELOG.md)。

> PNG 导出（`png` feature）、终端 ASCII/Unicode、Shiki 主题 JSON、XY Chart 与资源预算配置见 [Rust 快速开始](docs/quickstart-rust.md)。

### 3. 独立 CLI 与 NDJSON Worker

```bash
# 导出 SVG / PNG / 终端预览
nsh-mermaid-cli render diagram.mmd -o diagram.svg
nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2 --theme tokyo-night
nsh-mermaid-cli render diagram.mmd --format unicode

# 常驻 NDJSON Worker（内置 panic 隔离与进程内 LRU 缓存）
nsh-mermaid-cli --worker
```

> 五平台压缩包列表、全部参数约束与 `strict` JSON 协议见 [CLI 与 Worker 指南](docs/cli.md)。

---

## 内置主题

内置 15 套主题、跟随系统深浅色的 `auto`（默认浅色 `tokyo-night-light` / 深色 `tokyo-night`），以及 5 套经典预设（`default`、`dark`、`forest`、`neutral`、`base`）：

| 浅色主题 | 深色主题 |
| --- | --- |
| `zinc-light`、`github-light`、`tokyo-night-light` | `zinc-dark`、`github-dark`、`tokyo-night`、`tokyo-night-storm` |
| `catppuccin-latte`、`nord-light`、`solarized-light` | `catppuccin-mocha`、`nord`、`solarized-dark`、`dracula`、`one-dark` |

同样支持 **Mono 模式**（仅提供 `bg` + `fg` 派生整套配色）与 **Shiki / VS Code 主题直读**（`from_shiki_theme_json` / `fromShikiTheme`）。

---

## 与 Merman 的关系

| 层级 | 职责 |
| --- | --- |
| **Merman** | Mermaid 语法解析、布局计算、基础 SVG 与终端内核 |
| **`nsh-mermaid`** | 源码预处理与实体解码、主题与分类色板派生、resvg 安全化后处理、原生 XY Chart、缓存与 `RenderScheduler`、NSH 组件与桥接、PNG 导出、CLI |
| **你的宿主** | 决定渲染时机、布局承载与导出去向 |

---

## 文档导航

- [NSH 集成指南](docs/nsh.md)：`<MermaidViewer>`、`<TextView>` 适配、流式渲染、`MermaidBridge`、`mermaid_view()`
- [Rust 快速开始](docs/quickstart-rust.md)：无头 SVG / PNG / 终端渲染、Shiki 主题、XY Chart、常见问题
- [CLI 与 Worker 指南](docs/cli.md)：预编译下载、文件/管道参数、NDJSON Worker 与 `strict` 诊断协议
- [兼容性清单](docs/compatibility.md)：图表类型覆盖、样例矩阵、人工视觉对照与字体说明
- [AI Agent 接入技能（SKILL.md）](SKILL.md)：面向 AI 编程助手的快速接入路由、代码模板与约束清单
- [变更记录与升级指南](CHANGELOG.md)：各版本变更与破坏性升级迁移说明（含 `0.8 -> 0.9`、`0.7 -> 0.8`）

### Cargo Features

| Feature | 默认 | 说明 |
| --- | :---: | --- |
| `nsh` | 是 | NSH 原生组件（`MermaidView` / `mermaid_view()`）与 `MermaidBridge` |
| `fast` | 是 | Merman 精简 SVG 快速路径，必要时自动回退 Mermaid v12 完整路径 |
| `cli` | 否 | 构建零 NSH 依赖的 `nsh-mermaid-cli` 二进制 |
| `png` | 否 | 通过 resvg 光栅化 PNG（`to_png`、CLI `-o *.png`、`MermaidBridge`） |

### 开发与测试

```bash
cargo test --no-default-features                     # 纯无头引擎、主题与 ASCII 测试
cargo test --no-default-features --features fast,cli,png  # PNG 与 CLI 文件模式测试
cargo test --all-features                            # 全 feature 套件（含 NSH 无窗口引擎测试）
cd examples/demo && nsh run --target macos           # 运行 macOS 交互式示例应用
```

---

## 开源协议

基于 [Apache License, Version 2.0](LICENSE) 协议开源。
