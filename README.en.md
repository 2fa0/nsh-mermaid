# nsh-mermaid

Native Mermaid diagram rendering in pure Rust — **zero WebView, zero headless browser, zero Node.js**.

Built for [Native Shell (NSH)](https://nsh.dev/) and usable standalone as a headless Rust crate, a terminal ASCII/Unicode renderer, or a JSON/NDJSON CLI worker. Powered by [Merman](https://github.com/Latias94/merman) (`0.12.4`) with a [`beautiful-mermaid`](https://github.com/lukilabs/beautiful-mermaid)–inspired two-color theming engine.

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

[简体中文](README.md) | English

![nsh-mermaid light, dark, and terminal ASCII preview](assets/preview.png)

---

## Why `nsh-mermaid`?

Most Mermaid integrations spin up a WebView, Chromium, or Node.js just to draw a flowchart. `nsh-mermaid` runs the entire pipeline in pure Rust:

- **Zero browser overhead** — No `WKWebView`, `WebView2`, Electron, or Node.js cold-start latency or memory spikes. Ideal for native desktop apps, AI agent chat UIs, and local developer tools.
- **`resvg`-safe by default** — Uses Merman's `SvgPipeline::resvg_safe()` to emit native `<text>` instead of `<foreignObject>` HTML labels (which `resvg` silently drops), computes palettes via pure-Rust sRGB color mixing (no CSS `color-mix()`), adds `viewBox` padding so strokes and arrowheads never clip, and supports `transparent` backgrounds that blend directly into host cards.
- **Two-color theming + 15 curated themes** — Pass just `bg` and `fg` (**Mono Mode**) to derive a cohesive full palette automatically, fine-tune individual slots (`line`, `accent`, `muted`, `surface`, `border`) in **Enriched Mode**, pick from 15 built-in themes, or extract colors directly from any VS Code / Shiki theme via `from_shiki_theme()`. The accent also seeds a family-aware categorical scale for pie, Git, journey, Gantt, quadrant, XY charts, timeline, and C4, and uses `quick-xml` post-processing to recolor hardcoded stock palettes (such as Journey and C4) while preserving explicit colors in user source.
- **Multiple ways to run it** — NSH TSX `<MermaidDiagram />` and Rust `mermaid_view()`, standalone headless Rust crate (`--no-default-features`), terminal Unicode/ASCII renderer (`render_mermaid_ascii`), and a standalone `nsh-mermaid-cli` binary supporting both one-shot JSON and long-lived NDJSON `--worker` mode.
- **Production details handled** — Automatic light/dark `theme="auto"` tracking in NSH, Mermaid v12 coverage across 34 diagram families, flowchart quote normalization with fallback Markdown XML/HTML entity decoding (`&lt;`, `&gt;`, `&amp;`), typed SVG style overrides (`stroke_width`, `border_radius`, `font_size`, `custom_css`), and a 64-entry option-aware LRU cache.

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

`auto` defaults to `tokyo-night-light` in light mode and `tokyo-night` in dark mode, with a transparent canvas so diagrams blend into the host card.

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
| --- | --- | --- |
| `nsh` | Yes | Enables NSH native module registration and `MermaidView` / `mermaid_view()` |
| `fast` | Yes | Uses Merman's `Renderer::fast()` compact SVG path with Mermaid v12 fallback |
| `cli` | No | Builds the standalone `nsh-mermaid-cli` JSON/NDJSON binary (zero NSH dependency) |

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

Use `with_overrides` to keep the resolved preset and replace individual colors. Use `colors` or `mono` for a standalone palette.

Existing Rust imports under `nsh_mermaid::engine` still work. If you exhaustively match the five original `MermaidTheme` variants, handle the new presets or add a fallback arm when upgrading.

You can also extract a palette directly from a Shiki / VS Code TextMate theme with `from_shiki_theme(&shiki_theme)` in Rust or `fromShikiTheme(theme)` in TSX.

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

The terminal renderer uses Merman's Mermaid parser and layout. Box placement and connector glyphs can differ from earlier output, and unsupported diagrams or features return an error.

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

---

## Development & Testing

```bash
# Pure Rust engine, theme, SVG style, resvg-compat, and ASCII tests (no NSH host needed)
cargo test --no-default-features

# Full crate tests including NSH bindings
cargo test

# Build the standalone CLI
cargo build --no-default-features --features "fast,cli" --bin nsh-mermaid-cli

# Run the interactive macOS NSH demo app
cd examples/demo
nsh run --target macos
```

---

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
