<div align="center">

# nsh-mermaid

**Render Mermaid diagrams to SVG, PNG or terminal text in pure Rust — zero WebView, zero headless browser, zero Node.js**

Built for [Native Shell (NSH)](https://nsh.dev/) and usable standalone as a headless Rust crate, a terminal Unicode/ASCII renderer, or a JSON/NDJSON CLI worker.<br/>
Powered by [Merman](https://github.com/Latias94/merman) (`0.12.4`) with a [`beautiful-mermaid`](https://github.com/lukilabs/beautiful-mermaid)–inspired two-color theming engine.

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/2fa0/nsh-mermaid?label=release)](https://github.com/2fa0/nsh-mermaid/releases)
[![Release Workflow](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml/badge.svg)](https://github.com/2fa0/nsh-mermaid/actions/workflows/release.yml)

[简体中文](README.md) · **English**

[Quick start](#quick-start) · [Features](#why-nsh-mermaid) · [Gallery](#gallery) · [One diagram, three outputs](#one-diagram-three-outputs) · [Relation to Merman](#relation-to-merman) · [Themes](#built-in-themes) · [Installation](#installation) · [Usage](#usage) · [CLI downloads](#cli-downloads) · [Development](#development--testing)

<br/>

![nsh-mermaid light, dark, and terminal ASCII preview](assets/preview.png)

</div>

---

## Quick start

Requires **Rust 1.97+** (1.95 without the `nsh` feature; no NSH runtime, Node.js, or browser either way). Returns `RenderedDiagram { svg, data_uri, width, height }`; enable the `png` feature for PNG export.

```toml
# Cargo.toml — pure Rust headless engine, no NSH runtime
[dependencies]
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.5.0", default-features = false, features = ["fast"] }
```

```rust
// src/main.rs — complete: render, write a file, return errors upward
use nsh_mermaid::{RenderOptions, render_mermaid};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let diagram = render_mermaid(
        "flowchart LR\n  A[Input] --> B[Render] --> C[Done]",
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

The longer walkthrough (PNG, terminal output, troubleshooting): [Rust quick start](docs/quickstart-rust.md).

### Choose your entry point

| I want to | Entry point / Command | Requirements |
| --- | --- | --- |
| Draw in a Rust service | the program above | `default-features = false, features = ["fast"]` |
| Show diagrams in an NSH UI | [TSX component](#1-nsh-tsx-component) / [`mermaid_view()`](#2-nsh-rust-component) | default `nsh, fast` (includes `streaming`, `fit`) |
| Preview in a terminal | `nsh-mermaid-cli render diagram.mmd --format unicode` | prebuilt CLI or `features = ["fast", "cli"]` |
| Call from Python or Go | [one-shot JSON or NDJSON worker](#5-standalone-json--ndjson-cli-nsh-mermaid-cli) | prebuilt CLI or `features = ["fast", "cli"]` |
| Export a diagram to PNG | `nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2` | `png` feature (included in official Releases) |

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
| **Native XY charts** | `xychart-beta` gets its own pipeline: a dot grid, rounded bars, smooth curves, a legend and a monochromatic series scale; the terminal renderer draws bars with `█` and lines with `╭╮╰╯`, aligning CJK category labels by width. Unparsed syntax falls back to Merman, and `xychart_native(false)` restores that path. |
| **Web theming and hover** | `SvgColorMode::CssVars` writes `var(--bg)` / `color-mix()`, so a browser can switch themes by editing root variables; `interactive(true)` adds pure-CSS `:hover` tooltips to native XY charts. PNG export refuses the CSS-variable mode instead of silently losing fills. |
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

## One diagram, three outputs

One `diagram.mmd`, one pipeline: same parsing, same theme, same padding.

```mermaid
flowchart LR
  Input --> Render --> Done
```

```sh
# SVG: existing files are never overwritten
nsh-mermaid-cli render diagram.mmd -o diagram.svg
# PNG: needs the png feature, 2x resolution, reports missing fonts
nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2
# Terminal: plain when redirected; add --color truecolor for ANSI
nsh-mermaid-cli render diagram.mmd --format unicode
```

```text
┌───────┐     ┌────────┐     ┌──────┐
│ Input ├────►│ Render ├────►│ Done │
└───────┘     └────────┘     └──────┘
```

In Rust the same source goes through `render_mermaid` (SVG / PNG) or `render_mermaid_ascii` (terminal), and the output matches the CLI because both call the same pipeline.

## Relation to Merman

`nsh-mermaid` is not another Mermaid parser; it is an integration layer around [Merman](https://github.com/Latias94/merman):

| Who | Owns |
| --- | --- |
| Merman | Mermaid grammar, layout, SVG structure, the terminal ASCII renderer core |
| `nsh-mermaid` | source preparation (quote normalization, entity decoding, diagram detection), themes and two-color derivation, SVG post-processing (resvg safety, style overrides, padding), render cache and streaming display state, the NSH component, PNG export, the CLI |
| Your host | where a diagram appears, when it re-renders, where output is written |

That layer exists because stock Mermaid output assumes a browser (`foreignObject`, CSS variables, `color-mix()`), while `nsh-mermaid` emits SVG that resvg and native `<Image>` can rasterize directly, and folds theming, export and streaming into one API. If all you need is "string in, SVG out", Merman alone is fine.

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

### Headless Rust (start here)

Via Git tag (no NSH runtime):

```toml
[dependencies]
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.5.0", default-features = false, features = ["fast"] }
```

Or from crates.io (once published):

```toml
[dependencies]
nsh-mermaid = { version = "0.5", default-features = false, features = ["fast"] }
```

### NSH App (`nsh.json`)

```bash
nsh add github:2fa0/nsh-mermaid@0.5.0
```

For the native component, keep the default features — `MermaidView` / `mermaid_view()` and `theme="auto"` live there:

```toml
[dependencies]
nsh-mermaid = { version = "0.5" }            # default ["nsh", "fast"]
```

Or reference a local checkout in `nsh.json`:

```json
{
  "dependencies": {
    "nsh-mermaid": { "path": "../nsh-mermaid" }
  }
}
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

### Defaults per entry point

The same explicit configuration produces the same colors and sizes at every entry point (`tests/config_contract.rs` keeps it that way). The defaults differ on purpose:

| Entry point | Default theme | Default canvas |
| --- | --- | --- |
| `render_mermaid` (headless Rust) | `MermaidTheme::Auto`, resolved light with no host appearance | `false`, opaque backdrop |
| `<MermaidDiagram>` (TSX) | `theme="auto"`, tracking `colorScheme()` | `true`, transparent |
| `mermaid_view()` (NSH Rust) | `auto` | `true` |
| CLI JSON and `render` | `default` | `false`; `transparent:true` or `--transparent` turns it on |

`with_overrides` replaces the named slots of the current theme and keeps its other slots; `mono()` derives the whole palette from bg / fg and switches the theme to `base`.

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

// Streaming: a half-written fence keeps the last valid diagram
// Quiet period defaults to 150 ms; continuous input still previews at most every 600 ms.
// The cap is the larger of 600 ms and debounceMs, so debounceMs={1000} commits about once a second.
// streamVersion increments on every write to code: two messages with identical text are
// told apart by it, instead of waiting for a text change that may never come.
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

// Narrow window: scale down to 320 points wide, never up
export function NarrowCard() {
  return <MermaidDiagram code={chart} fit="contain" maxWidth={320} />;
}

// Read back what a render did. The default error card already carries the parser's line,
// column and hint; these callbacks let the host draw its own card, offer a retry or copy the
// source.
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

- With the `png` feature, rasterize the final SVG (`rendered.to_png(2.0)?`), matching themes, transparency, and padding; use `PngOptions::with_font_files` to load custom font files.
- On failure, `diagnose(source)` returns the engine's structured diagnostic (code, plus a position when it maps back to your own text) without parsing the error string.
- Use `with_overrides` to keep the resolved preset and replace individual colors; use `colors` or `mono` for a standalone palette.
- Extract a palette directly from a Shiki / VS Code TextMate theme with `from_shiki_theme(&shiki_theme)` in Rust or `fromShikiTheme(theme)` in TSX.
- With a theme file, call `from_shiki_theme_json(&json)`: JSONC comments and trailing commas are accepted, `scope` may be a comma string or an array, and 8-digit alpha colors are composited over `bg`.
- XY chart switches: `interactive(true)` for hover tooltips, `color_mode(SvgColorMode::CssVars)` for CSS variables, `xychart_native(false)` for Merman's chart renderer.
- Resource budget: every render caps the source at 128 KiB, the SVG at 4 MiB and the whole operation at 2 seconds. `RenderOptions::limits(RenderLimits::unlimited())` removes them all; `.max_source_bytes(..)` / `.max_svg_bytes(..)` / `.timeout(..)` adjust one. An over-limit render returns `RenderError::TooLarge`; a timed-out or cancelled one returns `RenderError::Engine` starting with `render cancelled`. A cache hit obeys the same output ceiling.
- A two-sided cache: at most 64 entries and about 16 MiB of payload. `render_mermaid_shared()` / `cached_mermaid()` return `Arc<RenderedDiagram>`, so a hit copies neither the SVG nor its base64 twin; `render_cache_bytes()` reports the current estimate.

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
# JSON / SVG only
cargo build --release --no-default-features --features "fast,cli" --bin nsh-mermaid-cli
# PNG output (render -o *.png)
cargo build --release --no-default-features --features "fast,cli,png" --bin nsh-mermaid-cli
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

File mode (PNG needs a build with the `png` feature):

```bash
nsh-mermaid-cli --help                                  # modes, formats in this build, examples
nsh-mermaid-cli render --help
nsh-mermaid-cli render diagram.mmd -o diagram.svg       # format from the extension
nsh-mermaid-cli render - --format svg < diagram.mmd > out.svg   # pipe: source in, SVG out
nsh-mermaid-cli render diagram.mmd --format unicode      # terminal preview, no ANSI by default
nsh-mermaid-cli render diagram.mmd -o dark.png --theme tokyo-night --transparent --scale 2
nsh-mermaid-cli render diagram.mmd -o cjk.png --font-file /path/NotoSansCJKsc-Regular.otf
nsh-mermaid-cli render diagram.mmd --format unicode --color auto   # follow the terminal; plain when redirected
nsh-mermaid-cli render chart.mmd --format svg --bg '#0a1628' --fg '#60a5fa'        # Mono Mode
nsh-mermaid-cli render chart.mmd --format svg --shiki-theme ./tokyo-night.json     # read a VS Code theme
nsh-mermaid-cli render chart.mmd --format svg --theme tokyo-night --css-vars       # browser-side theming
nsh-mermaid-cli render chart.mmd --format svg --interactive                        # XY chart hover tooltips
```

**CLI rules & constraints**:
- `--format` contradicting the `-o` extension is an error; existing output files are never overwritten.
- `--scale` and `--font-file` are PNG-only (even `--scale 1` on SVG is refused); `--color` is terminal-only; a PNG whose font stack has no installed face reports it on `stderr`.
- `--interactive` and `--css-vars` are SVG-only; `--css-vars` needs a themed palette (`--theme` preset, `--bg` / `--fg`, or `--shiki-theme`); `--shiki-theme` and `--theme` are mutually exclusive.
- Unknown themes and unknown arguments fail with exit code `2` before reading stdin (`0` success, `1` render or I/O failure, `2` usage error).

**JSON `strict` mode**: Add `"strict": true` to fail explicitly on configuration mistakes—unknown themes return `ok:false` with `errorCode:"unknown_theme"`, and parse failures include a stable error code plus `line` / `column` when the span maps back to your source text (raw text is parsed first before entity-decoding fallback, so leading blank lines, CRLF, and CJK text match editor coordinates). By default, decoding is lenient and malformed requests (missing `code` or invalid JSON) return `ok:false` with `errorCode:"invalid_json"`.


---

## CLI downloads

Every release archive contains the binary, `sample.mmd`, `README.md`, `compatibility.md` and `USAGE.txt` (the output of `--help`). Pick your platform:

| OS | Architecture | Archive |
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

An existing `sample.svg` makes the command fail rather than overwrite: remove it or pick another path.

---



## Upgrading from 0.4 to 0.5

Every breaking change in 0.5.0 is in the view layer behind the `nsh` feature:

- `MermaidViewProps` grows from 31 to 33 fields with `on_render` / `on_error` (TSX `onRender` / `onError`). Code using the `mermaid_view()` builder needs no change; struct literals written field by field need `..Default::default()`.
- `ViewContent::Diagram` and `ViewState` now hold `Arc<RenderedDiagram>`. Constructing `ViewContent::Diagram(diagram)` directly needs `Arc::new(diagram)`; `ViewState::content()` now takes `Result<Arc<RenderedDiagram>, RenderError>`. `render_mermaid()` returns the same value as before.

Four behaviour changes come with it, none of them a signature change: `RenderOptions` gains `limits` (128 KiB source, 4 MiB SVG, 2 seconds; `RenderLimits::unlimited()` lifts every budget); `MermaidView` renders cache misses on a worker thread and drops stale replies by request sequence; the LRU is bound by a 16 MiB payload budget in addition to 64 entries; the CLI builds its help text from the features actually compiled in.

Projects that only use the headless engine (no `nsh` feature) are unaffected by the breaking changes: `render_mermaid()`, `render_mermaid_ascii()` and the CLI arguments stay compatible, and `RenderOptions` only gained a field.

---



## Development & Testing

```bash
# Doc tests: the front-page examples really render and assert SVG, themes and terminal output
cargo test --doc

# The three runnable examples
cargo run --example svg -- diagram.svg
cargo run --example terminal
cargo run --features png --example png -- diagram.png

# Pure Rust engine, theme, SVG style, resvg-compat, and ASCII tests (no NSH host needed)
cargo test --no-default-features

# PNG export and the CLI file mode
cargo test --no-default-features --features fast,cli,png

# Full test suite including NSH component bindings
cargo test

# Build the standalone CLI binary (add png for PNG output, see the CLI section)
cargo build --no-default-features --features "fast,cli,png" --bin nsh-mermaid-cli

# Run the interactive macOS NSH demo app
cd examples/demo
nsh run --target macos
```

---

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
