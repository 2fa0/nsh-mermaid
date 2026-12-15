<div align="center">

# nsh-mermaid

**Native Mermaid diagram rendering in pure Rust — zero WebView, zero headless browser, zero Node.js**

Built for [Native Shell (NSH)](https://nsh.dev/) and usable standalone as a headless Rust crate, a terminal Unicode/ASCII renderer, or a JSON/NDJSON CLI worker.<br/>
Powered by [Merman](https://github.com/Latias94/merman) (`0.12.4`) with a [`beautiful-mermaid`](https://github.com/lukilabs/beautiful-mermaid)–inspired two-color theming engine.

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/2fa0/nsh-mermaid?label=release)](https://github.com/2fa0/nsh-mermaid/releases)
[![Release Workflow](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml/badge.svg)](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml)

[简体中文](README.md) · **English**

[Features](#why-nsh-mermaid) · [Gallery](#gallery) · [Themes](#built-in-themes) · [Installation](#installation) · [Usage](#usage) · [Development](#development--testing)

<br/>

![nsh-mermaid light, dark, and terminal ASCII preview](assets/preview.png)

</div>

---

## Why `nsh-mermaid`?

> While building my own harness client with NSH, I found that NSH didn't natively support Mermaid rendering yet — so I decided to build one in pure Rust.

Most Mermaid integrations spin up a WebView, Chromium, or Node.js just to draw a flowchart. `nsh-mermaid` runs the entire pipeline in pure Rust:

| Capability | Details |
| --- | --- |
| **Zero browser overhead** | No `WKWebView`, `WebView2`, Electron, or Node.js cold-start latency or memory spikes. Ideal for native desktop apps, AI agent chat UIs, and local developer tools. |
| **`resvg`-safe by default** | Uses Merman's `SvgPipeline::resvg_safe()` to emit native `<text>` instead of `<foreignObject>` HTML labels; computes palettes via pure-Rust sRGB color mixing (no CSS `color-mix()`); adds `viewBox` padding against clipping; supports `transparent` backgrounds. |
| **Two-color theming + 15 themes** | Pass just `bg` and `fg` (**Mono Mode**) to derive a cohesive palette automatically, fine-tune individual slots in **Enriched Mode**, or extract colors directly from VS Code / Shiki themes via `from_shiki_theme()`. |
| **Family-aware categorical recoloring** | Seeds categorical scales from `accent` for pie, Git, journey, Gantt, quadrant, XY charts, timeline, and C4, using `quick-xml` post-processing to replace hardcoded stock palettes (such as Journey and C4) while preserving explicit user colors. |
| **Multiple ways to run it** | NSH TSX `<MermaidDiagram />` and Rust `mermaid_view()`, standalone headless Rust crate (`--no-default-features`), terminal Unicode/ASCII renderer (`render_mermaid_ascii`), and a standalone `nsh-mermaid-cli` binary. |
| **Streaming-safe** | `streaming` + `streamId` keep the last valid diagram while a fence is still being written (no error flashing), `debounceMs` collapses dozens of updates per second, and `fit="contain"` scales a diagram down to a narrow window. |
| **Rasters when you need them** | Optional `png` feature: `RenderedDiagram::to_png(scale)` rasterizes the final SVG with resvg, so themes, transparency and padding match the preview; the CLI writes files with `render -o *.png`. |
| **Production details handled** | Automatic light/dark `theme="auto"` tracking in NSH, Mermaid v12 coverage across 34 diagram families, flowchart quote normalization with fallback Markdown XML/HTML entity decoding, typed SVG style overrides, and a 64-entry option-aware LRU cache. |

---

## Gallery

Support ranges, samples and known differences: [compatibility matrix](docs/compatibility.md) (Chinese, with English row labels).

Every image below is rendered directly by `nsh-mermaid` in pure Rust — no browser or external Mermaid runtime involved.

### Diagram Types

| | |
| :---: | :---: |
| ![Sequence Diagram (catppuccin-mocha)](assets/gallery/sequence.png)<br/>**Sequence Diagram** · `catppuccin-mocha` | ![State Diagram (dracula)](assets/gallery/state.png)<br/>**State Diagram** · `dracula` |
| ![Entity Relationship Diagram (nord)](assets/gallery/er.png)<br/>**Entity Relationship (ER)** · `nord` | ![Class Diagram (github-light)](assets/gallery/class.png)<br/>**Class Diagram** · `github-light` |
| ![Pie Chart (tokyo-night-storm)](assets/gallery/pie.png)<br/>**Pie Chart (Categorical Palette)** · `tokyo-night-storm` | ![Gantt Chart (catppuccin-latte)](assets/gallery/gantt.png)<br/>**Gantt Chart (Categorical Palette)** · `catppuccin-latte` |

### Themes & Two-Color Mono Mode

The same Mermaid source rendered across built-in themes and a 2-color Mono Mode palette (`bg: "#0a1628"`, `fg: "#60a5fa"`):

![Themes and Mono Mode Showcase](assets/gallery/themes.png)

---

## Built-in Themes

15 curated themes (plus `auto` for reactive system light/dark tracking, and Mermaid's 5 classic presets `default`, `dark`, `forest`, `neutral`, `base`):

| Light | Dark |
| --- | --- |
| `zinc-light` | `zinc-dark` |
| `github-light` | `github-dark` |
| `tokyo-night-light` | `tokyo-night`, `tokyo-night-storm` |
| `catppuccin-latte` | `catppuccin-mocha` |
| `nord-light` | `nord` |
| `solarized-light` | `solarized-dark` |
| | `dracula`, `one-dark` |

> `auto` defaults to `tokyo-night-light` in light mode and `tokyo-night` in dark mode, with a transparent canvas so diagrams blend into the host card.

---

## Installation

### NSH App (`nsh.json`)

```bash
nsh add github:2fa0/nsh-mermaid@0.3.0
```

Or reference a local checkout in `nsh.json`:

```json
{
  "dependencies": {
    "nsh-mermaid": { "path": "../nsh-mermaid" }
  }
}
```

### Rust Crate (`Cargo.toml`)

```toml
# With NSH component bindings (default: ["nsh", "fast"])
nsh-mermaid = "0.3"

# Pure headless Rust engine + ASCII renderer (zero NSH runtime dependency)
nsh-mermaid = { version = "0.3", default-features = false, features = ["fast"] }
```

Or depend on the Git repository directly:

```toml
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", default-features = false, features = ["fast"] }
```

### Feature Flags

| Feature | Default | Description |
| --- | :---: | --- |
| `nsh` | Yes | Enables NSH native module registration and `MermaidView` / `mermaid_view()` |
| `fast` | Yes | Uses Merman's `Renderer::fast()` compact SVG path with Mermaid v12 fallback |
| `cli` | No | Builds the standalone `nsh-mermaid-cli` JSON/NDJSON binary (zero NSH dependency) |
| `png` | No | Exports PNG through resvg (`RenderedDiagram::to_png`) and lets the CLI write `render -o *.png` |

---

## Usage

### 1. NSH TSX Component

```tsx
import { MermaidDiagram } from "nsh-mermaid/tsx";

const chart = `
flowchart TD
  A[User Prompt] --> B{Agent Loop}
  B -->|Tool Call| C[Native Rust Ext]
  B -->|Answer| D[Markdown + Mermaid]
`;

// Uses theme="auto" (tokyo-night-light <-> tokyo-night) and transparent canvas by default
export function DiagramCard() {
  return (
    <MermaidDiagram
      code={chart}
      borderRadius={8}
      strokeWidth={1.5}
    />
  );
}

// Mono Mode: cohesive palette derived from just two colors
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

// Streaming: a half-written fence keeps the last valid diagram; commits after 150 ms quiet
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

// Narrow window: scale down to 320 points wide, never up
export function NarrowCard() {
  return <MermaidDiagram code={chart} fit="contain" maxWidth={320} />;
}
```

### 2. NSH Rust Component

`mermaid_view()` defaults to `theme = "auto"`, tracking NSH's reactive `dark()` signal (`tokyo-night-light` in light mode, `tokyo-night` in dark mode) with a transparent canvas.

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

### 3. Headless Rust Engine (SVG & Data URI)

Headless rendering has no host appearance signal: `MermaidTheme::Auto` defaults to `TokyoNightLight` unless resolved explicitly with `.resolve_theme(is_dark)` or `.resolve_theme_with(is_dark, light, dark)`.

```rust
use nsh_mermaid::{DiagramColors, MermaidTheme, RenderOptions, render_mermaid};

// Built-in theme preset
let rendered = render_mermaid(
    "sequenceDiagram\n  Alice->>Bob: Hello",
    &RenderOptions::with_theme(MermaidTheme::TokyoNight),
)?;
// Access rendered.svg, rendered.data_uri, rendered.width, rendered.height

// Mono Mode (just bg + fg)
let mono = render_mermaid(
    "flowchart LR\n  A --> B",
    &RenderOptions::mono("#1a1b26", "#a9b1d6").transparent(true),
)?;

// Enriched Mode + SVG style overrides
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

- With the `png` feature, rasterize the final SVG (`rendered.to_png(2.0)?`); the caller decides where the file goes, and themes, transparency and padding match the preview.
- On failure, `diagnose(source)` returns the engine's structured diagnostic (code, plus a position when it maps back to your own text) without parsing the error string; the `RenderError` enum is unchanged.
- Use `with_overrides` to keep the resolved preset and replace individual colors; use `colors` or `mono` for a standalone palette.
- Extract a palette directly from a Shiki / VS Code TextMate theme with `from_shiki_theme(&shiki_theme)` in Rust or `fromShikiTheme(theme)` in TSX.
- Existing Rust imports under `nsh_mermaid::engine` still work. If you exhaustively match the five original `MermaidTheme` variants, handle the new presets or add a fallback arm when upgrading.

### 4. Terminal ASCII / Unicode Rendering

Render Flowchart, State, Sequence, Class, and ER diagrams directly to Unicode box-drawing or pure ASCII art — with optional 16-color, 256-color, 24-bit TrueColor ANSI, or HTML `<span>` colorization derived from any built-in theme:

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

> Terminal rendering uses Merman's Mermaid parser and layout engine. Unsupported diagram types or syntax return an error.

### 5. Standalone JSON / NDJSON CLI (`nsh-mermaid-cli`)

Download prebuilt binaries for macOS (Apple Silicon / Intel), Linux (x86_64 / arm64), and Windows (x86_64) from [GitHub Releases](https://github.com/2fa0/nsh-mermaid/releases), or build from source without NSH dependencies to call `nsh-mermaid` from any language (Go, Python, Node.js, Swift, etc.):

```bash
cargo build --release --no-default-features --features "fast,cli" --bin nsh-mermaid-cli
```

One-shot mode (single JSON object on stdin):

```bash
echo '{"code":"flowchart LR\nA-->B","theme":"tokyo-night","transparent":true}' \
  | ./target/release/nsh-mermaid-cli
```

Persistent worker mode (NDJSON over stdin/stdout, with panic isolation and shared LRU cache):

```bash
./target/release/nsh-mermaid-cli --worker
```

Each response line has the shape:

```json
{"ok":true,"dataUri":"data:image/svg+xml;base64,...","width":182.0,"height":74.0}
```

It also converts Mermaid files directly (PNG needs a build with the `png` feature; existing files are never overwritten, and unknown arguments fail instead of falling back to stdin and waiting):

```bash
nsh-mermaid-cli render diagram.mmd -o diagram.svg
nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2
```

Add `"strict": true` to a request to make configuration mistakes explicit: an unknown theme fails with `ok:false` and `errorCode:"unknown_theme"`, parse failures carry a stable code, and `line` / `column` are included only when the span maps back to the text you wrote. Without `strict`, responses are identical to 0.3.0.

---

## Development & Testing

```bash
# Pure Rust engine, theme, SVG style, resvg-compat, and ASCII tests (no NSH host needed)
cargo test --no-default-features

# PNG export and the CLI file mode
cargo test --no-default-features --features fast,cli,png

# Full test suite including NSH component bindings
cargo test

# Build the standalone CLI binary
cargo build --no-default-features --features "fast,cli" --bin nsh-mermaid-cli

# Run the interactive macOS NSH demo app
cd examples/demo
nsh run --target macos
```

---

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
