<div align="center">

# nsh-mermaid

**Browserless, pure-Rust Mermaid rendering to `resvg`-safe SVG, PNG, or terminal ASCII — zero WebView, zero Node.js**

Built for [Native Shell (NSH)](https://nsh.dev/) and AI agent chat UIs, and usable standalone as a headless Rust crate or persistent JSON worker / CLI.<br/>
Powered by [Merman](https://github.com/Latias94/merman) (`0.12.4`) with a [`beautiful-mermaid`](https://github.com/lukilabs/beautiful-mermaid)–inspired two-color theming engine.

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/2fa0/nsh-mermaid?label=release)](https://github.com/2fa0/nsh-mermaid/releases)
[![Release Workflow](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml/badge.svg)](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml)

[简体中文](README.zh-CN.md) · **English**

[Pick Your Entry Point](#pick-your-entry-point) · [Gallery](#gallery) · [Quick Start](#quick-start) · [Built-in Themes](#built-in-themes) · [Relation to Merman](#relation-to-merman) · [Documentation](#documentation)

<br/>

![nsh-mermaid light, dark, and terminal ASCII preview](assets/preview.png)

</div>

---

## Pick Your Entry Point

Requires **Rust 1.97+**. `rust-version` is a package-level declaration that Cargo cannot lower per feature: the headless-only dependency floor is 1.95, but the package is checked against 1.97. No browser or Node.js runtime:

| Use case | Install | Guide |
| --- | --- | --- |
| **NSH app / AI chat UI** (`<MermaidViewer>`, `<TextView>`, streaming, SVG/PNG export) | `nsh add github:2fa0/nsh-mermaid@0.9.0` | [NSH Integration Guide](docs/nsh.md) |
| **Headless Rust crate** (SVG, Data URI, PNG, terminal Unicode/ASCII) | `nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.9.0", default-features = false, features = ["fast"] }` | [Rust Quick Start](docs/quickstart-rust.md) |
| **Standalone CLI / worker** (terminal preview, CI export, Go / Python / Node.js) | Download [GitHub Releases](https://github.com/2fa0/nsh-mermaid/releases) or `--features "fast,cli,png"` | [CLI & Worker Guide](docs/cli.md) |

- **`resvg`-safe by default**: Uses `SvgPipeline::resvg_safe()` (no `<foreignObject>`), pure-Rust sRGB color mixing, automatic `viewBox` padding, and transparent canvas support.
- **Shared SVG & low memory overhead**: `RenderedDiagram` shares SVG markup behind an `Arc<String>`, encodes Data URIs on demand via `to_data_uri()`, and reuses the submitted image source when only layout bounds change.
- **Built for AI streaming & concurrency**: Streaming debounce retains the last valid diagram; bounded `RenderScheduler` orders its queue by `RenderPriority`, deduplicates in-flight renders, cancels on last subscriber drop, and reports queue pressure as structured `QueueFull` / `QueueTimeout` errors; 64-entry / 16 MiB zero-copy `Arc` LRU cache with tiered budgets (128 KiB source / 4 MiB SVG / 24 MP canvas / 500 nodes / 1,000 flowchart edges / 2 s by default — "render anyway" raises them, it does not remove them), enforced on terminal rendering too with cancellation support.
- **CLI budget tiers & stability**: CLI and JSON Worker accept `--budget default|confirmed|offline`; fixes wide multi-series XY chart legend clipping, ANSI16 color loss, non-finite style values, and single-line streaming fence close identity churn.
- **Native XY Chart pipeline**: Dedicated `xychart-beta` renderer with rounded bars, smooth curves, dot grid, monochromatic series palettes, plus optional CSS-variable web theming and pure-CSS `:hover` tooltips.

---

## Gallery

Every image below is rendered directly by `nsh-mermaid` in pure Rust. Coverage, samples, and visual check records live in the [compatibility matrix](docs/compatibility.md).

| | |
| :---: | :---: |
| ![Sequence Diagram (catppuccin-mocha)](assets/gallery/sequence.png)<br/>**Sequence** · `catppuccin-mocha` | ![State Diagram (dracula)](assets/gallery/state.png)<br/>**State** · `dracula` |
| ![Entity Relationship Diagram (nord)](assets/gallery/er.png)<br/>**ER** · `nord` | ![Class Diagram (github-light)](assets/gallery/class.png)<br/>**Class** · `github-light` |
| ![Pie Chart (tokyo-night-storm)](assets/gallery/pie.png)<br/>**Pie (Categorical Palette)** · `tokyo-night-storm` | ![Gantt Chart (catppuccin-latte)](assets/gallery/gantt.png)<br/>**Gantt (Categorical Palette)** · `catppuccin-latte` |

Built-in themes and 2-color Mono Mode (`bg: "#0a1628"`, `fg: "#60a5fa"`):

![Themes and Mono Mode Showcase](assets/gallery/themes.png)

---

## Quick Start

### 1. NSH App (TSX)

Drop interactive diagrams (zoom, fullscreen, source view, copy, and on-demand SVG / PNG export) straight into Markdown chat messages or standalone cards:

```tsx
import { TextView } from "nsh/base";
import { MermaidViewer, createMermaidCodeBlockRenderer } from "nsh-mermaid/tsx";

// Option A: render ```mermaid blocks inside nsh/base <TextView />
export function MarkdownMessage({ markdown, id }: { markdown: string; id: string }) {
  const renderCodeBlock = createMermaidCodeBlockRenderer({ streamIdPrefix: id });
  return <TextView markdown={markdown} renderCodeBlock={renderCodeBlock} />;
}

// Option B: standalone interactive viewer (theme="auto" + transparent by default)
export function DiagramCard({ code }: { code: string }) {
  return <MermaidViewer code={code} borderRadius={8} strokeWidth={1.5} />;
}
```

> Full TSX props, streaming options, `MermaidBridge` export helpers, and the Rust `mermaid_view()` builder are documented in [docs/nsh.md](docs/nsh.md).

### 2. Headless Rust Crate

```toml
[dependencies]
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.9.0", default-features = false, features = ["fast"] }
```

```rust
use nsh_mermaid::{RenderOptions, render_mermaid};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let diagram = render_mermaid(
        "flowchart LR\n  A[Input] --> B[Render] --> C[Done]",
        &RenderOptions::default(),
    )?;
    std::fs::write("diagram.svg", diagram.svg())?;
    Ok(())
}
```

> **Upgrading from 0.8 to 0.9**: `RenderOptions` and `RenderOptionOverrides` are now `#[non_exhaustive]` and add `layout` / `curve` fields; `MermaidViewProps` grows to 36 fields; NSH dependency bumps to `0.11`. `--layout shoal` conflicts with curve/spacing options, and `MermaidBridge` export methods strictly validate `layout` / `curve`. See [CHANGELOG.md](CHANGELOG.md) for details.

> PNG export (`png` feature), terminal ASCII/Unicode, Shiki theme JSON, XY charts, and render budgets: [docs/quickstart-rust.md](docs/quickstart-rust.md).

### 3. Standalone CLI & NDJSON Worker

```bash
# Export SVG, PNG, or terminal preview
nsh-mermaid-cli render diagram.mmd -o diagram.svg
nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2 --theme tokyo-night
nsh-mermaid-cli render diagram.mmd --format unicode

# Persistent NDJSON worker (panic-isolated with in-process LRU cache)
nsh-mermaid-cli --worker
```

> Platform archives, CLI flags, exit codes, and the `strict` JSON protocol: [docs/cli.md](docs/cli.md).

---

## Built-in Themes

15 curated themes, `auto` (tracks system light/dark with `tokyo-night-light` / `tokyo-night`), and Mermaid's 5 classic presets (`default`, `dark`, `forest`, `neutral`, `base`):

| Light | Dark |
| --- | --- |
| `zinc-light`, `github-light`, `tokyo-night-light` | `zinc-dark`, `github-dark`, `tokyo-night`, `tokyo-night-storm` |
| `catppuccin-latte`, `nord-light`, `solarized-light` | `catppuccin-mocha`, `nord`, `solarized-dark`, `dracula`, `one-dark` |

Also supports **Mono Mode** (derive a full palette from just `bg` + `fg`) and direct **VS Code / Shiki theme** loading (`from_shiki_theme_json` / `fromShikiTheme`).

---

## Relation to Merman

| Layer | Responsibility |
| --- | --- |
| **Merman** | Mermaid grammar, layout, base SVG, and terminal ASCII core |
| **`nsh-mermaid`** | Source preprocessing & entity decoding, theming & categorical recoloring, `resvg`-safe post-processing, native XY charts, cache & `RenderScheduler`, NSH components & bridge, PNG export, CLI |
| **Your host** | When to render, where to display, and where exports go |

---

## Documentation

- [NSH Integration Guide](docs/nsh.md): `<MermaidViewer>`, `<TextView>` adapter, streaming, `MermaidBridge`, `mermaid_view()`
- [Rust Quick Start](docs/quickstart-rust.md): headless SVG / PNG / terminal output, Shiki themes, XY charts, troubleshooting
- [CLI & Worker Guide](docs/cli.md): prebuilt downloads, file/pipe options, NDJSON worker, `strict` diagnostic mode
- [Compatibility Matrix](docs/compatibility.md): diagram coverage, runnable samples, visual checks, font notes
- [AI Agent Skill (SKILL.md)](SKILL.md): integration routing, copy-paste snippets, and constraints for AI coding agents
- [Changelog & Upgrade Notes](CHANGELOG.md): release history and breaking upgrade guides (including `0.8 -> 0.9`, `0.7 -> 0.8`)

### Feature Flags

| Feature | Default | Description |
| --- | :---: | --- |
| `nsh` | Yes | NSH native components (`MermaidView` / `mermaid_view()`) and `MermaidBridge` |
| `fast` | Yes | Merman compact SVG fast path with automatic Mermaid v12 fallback |
| `cli` | No | Standalone zero-NSH `nsh-mermaid-cli` binary |
| `png` | No | PNG rasterization via `resvg` (`to_png`, CLI `-o *.png`, `MermaidBridge`) |

### Development & Testing

```bash
cargo test --no-default-features                     # Headless engine, themes, and ASCII tests
cargo test --no-default-features --features fast,cli,png  # PNG export and CLI file mode tests
cargo test --all-features                            # Full suite including headless NSH engine tests
cd examples/demo && nsh run --target macos           # Run the interactive macOS NSH demo app
```

---

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
