# nsh-mermaid

Native Mermaid diagram rendering for [Native Shell (NSH)](https://nsh.dev/) powered by [Merman](https://github.com/Latias94/merman) — **zero WebView, zero browser, zero Node.js**.

`nsh-mermaid` is a Rust `nshm` that works in both **TSX** and **Rust** NSH apps. It parses and lays out Mermaid diagrams headlessly in Rust via `merman` (supporting Mermaid 12.4.1 syntax across 34 diagram families), encodes the SVG to a `data:image/svg+xml;base64,...` URI with natural dimensions, caches rendered outputs in memory, and renders them natively through NSH's built-in `resvg`-backed `<Image>` pipeline.

## Features

- **Zero WebView overhead**: No `WKWebView` / `WebView2` / Chromium startup delay or memory spike.
- **Full Mermaid v12 coverage**: Powered by `merman` (`0.12.4`), supporting Flowcharts, Sequence, State, Class, ER, Gantt, Mindmap, Git Graph, C4, Architecture, XY Chart, Quadrant, Kanban, and more.
- **Auto fast mode**: Uses `Renderer::fast()` by default (via the `fast` Cargo feature) for compact SVG generation with automatic parity fallback.
- **Theme-aware**: Supports `"default"`, `"dark"`, `"forest"`, `"neutral"`, and `"base"` Mermaid themes; automatically follows NSH `colorScheme()` in the TSX wrapper when `theme="auto"`.
- **Built-in LRU cache**: Avoids re-laying out unchanged diagrams during list cell recycling or parent re-layouts.
- **Rust + TSX dual API**: Use `<MermaidView>` directly in TSX or `mermaid_view()` in Rust NSH apps.

## Installation

Add from GitHub (or a local path during development):

```bash
# From GitHub (once published / tagged)
nsh add github:<your-username>/nsh-mermaid@0.1.0

# Or local path in nsh.json
# "dependencies": { "nsh-mermaid": { "path": "../nsh-mermaid" } }
```

## Usage

### TSX

```tsx
import { View } from "nsh";
import { MermaidView } from "nsh-mermaid";

const chart = `
flowchart TD
  A[User Prompt] --> B{Agent Loop}
  B -->|Tool Call| C[Native Rust ext]
  B -->|Answer| D[Markdown + Mermaid]
`;

export function DiagramCard() {
  return (
    <View class="p-4 rounded-xl bg-card border border-border">
      <MermaidView code={chart} theme="dark" />
    </View>
  );
}
```

Or use the ergonomic TSX helper with automatic light/dark scheme tracking and copy/error UI:

```tsx
import { MermaidDiagram } from "nsh-mermaid/tsx";

<MermaidDiagram code={chart} theme="auto" />;
```

### Rust

```rust
use nsh_core::prelude::*;
use nsh_mermaid::mermaid_view;

fn diagram_card() -> impl IntoElement {
    view()
        .p_4()
        .child(
            mermaid_view()
                .code("flowchart LR\n  A[Start] --> B[Native SVG]")
                .theme("default"),
        )
}
```

### Headless Engine API (Rust)

```rust
use nsh_mermaid::{MermaidTheme, render_mermaid_svg};

let rendered = render_mermaid_svg(
    "sequenceDiagram\n  Alice->>Bob: Hello",
    MermaidTheme::Dark,
)?;
println!("{}x{} ({} bytes)", rendered.width, rendered.height, rendered.svg.len());
```

## Development & Verification

```bash
# Run pure Rust engine tests (no NSH host needed)
cargo test --no-default-features

# Run full crate tests (with NSH bindings)
cargo test

# Run the interactive macOS demo app
cd examples/demo
nsh run --target macos
```

## Roadmap

- [x] Headless `merman` SVG rendering + `data:image/svg+xml;base64` pipeline
- [x] Bounded in-memory LRU cache + intrinsic SVG dimension extraction
- [x] Rust `#[component] MermaidView` + TSX wrapper (`MermaidDiagram`)
- [ ] Direct `<Canvas>` vector replay via Merman `DrawList v1` for interactive pan/zoom
- [ ] Optional `TextView` fenced code-block adapter for automatic ```` ```mermaid ```` rendering

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
