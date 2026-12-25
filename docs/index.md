---
title: nsh-mermaid — Browserless Pure-Rust Mermaid Renderer
description: Render Mermaid diagrams to resvg-safe SVG, PNG, or terminal ASCII in pure Rust with zero WebView and zero Node.js. Includes a JSON worker CLI and Native Shell (NSH) components.
---

# nsh-mermaid

**Browserless, pure-Rust Mermaid rendering to `resvg`-safe SVG, PNG, or terminal ASCII — zero WebView, zero Node.js.**

Built for [Native Shell (NSH)](https://nsh.dev/) and AI agent chat UIs, and usable standalone as a headless Rust crate or persistent JSON worker / CLI. Powered by [Merman](https://github.com/Latias94/merman) (`0.13.1`).

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](https://github.com/2fa0/nsh-mermaid/blob/main/LICENSE)
[![Release](https://img.shields.io/github/v/release/2fa0/nsh-mermaid?label=release)](https://github.com/2fa0/nsh-mermaid/releases)

![nsh-mermaid light, dark, and terminal ASCII preview](https://raw.githubusercontent.com/2fa0/nsh-mermaid/main/assets/preview.png)

## Documentation

| Guide | Description |
| --- | --- |
| [NSH Integration Guide](nsh.md) | `<MermaidViewer>`, `<TextView>` Markdown adapter, streaming debounce, `MermaidBridge`, and Rust `mermaid_view()` |
| [Rust Quick Start](quickstart-rust.md) | Headless SVG, PNG (`resvg`), and terminal ASCII/Unicode rendering, Shiki themes, XY charts, and render budgets |
| [CLI & JSON Worker Guide](cli.md) | Prebuilt binaries for 5 targets, file/pipe options, persistent NDJSON `--worker`, and `strict` diagnostics |
| [Compatibility Matrix](compatibility.md) | Diagram coverage, runnable samples, manual visual checks, and font notes |

## Quick Links

- [GitHub Repository (`2fa0/nsh-mermaid`)](https://github.com/2fa0/nsh-mermaid)
- [Releases & Prebuilt CLI Archives](https://github.com/2fa0/nsh-mermaid/releases)
- [Changelog & Upgrade Notes](https://github.com/2fa0/nsh-mermaid/blob/main/CHANGELOG.md)
- [AI Agent Integration Skill (`SKILL.md`)](https://github.com/2fa0/nsh-mermaid/blob/main/SKILL.md)
- [中文 README](https://github.com/2fa0/nsh-mermaid/blob/main/README.zh-CN.md)

## Install (0.9.0)

Requires **Rust 1.97+**. No browser or Node.js runtime.

- **NSH app (TSX / Rust):** `nsh add github:2fa0/nsh-mermaid@0.9.0`
- **Headless Rust crate:**
  ```toml
  nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.9.0", default-features = false, features = ["fast"] }
  ```
- **Standalone CLI / worker:** download from [GitHub Releases](https://github.com/2fa0/nsh-mermaid/releases) or build with `--features "fast,cli,png"`.
