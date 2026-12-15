//! Compile-time check for the 0.4.0 snippet in `docs/quickstart-rust.md`.
//!
//! The function below mirrors that block verbatim. If the example loses an import (it used to
//! miss `MermaidTheme`), this file stops compiling — the snippet is meant to be copied on its own.

use nsh_mermaid::{
    DiagramColors, MermaidTheme, RenderOptions, SvgColorMode, from_shiki_theme_json,
};

// 这一块可以单独复制：所有名字都在上面的 `use` 里，读取主题文件用的是 `Box<dyn Error>`。
#[allow(dead_code)]
fn xy_and_themes() -> Result<(), Box<dyn std::error::Error>> {
    // XY 图默认走原生渲染器：点阵网格、圆角柱、平滑曲线、同色系多系列色板。
    let chart = RenderOptions::with_theme(MermaidTheme::TokyoNight)
        .interactive(true) // 纯 CSS 悬停气泡
        .xychart_native(true); // 需要和 Mermaid v12 逐像素比对时改为 false

    // 直接读 VS Code / Shiki 主题文件（JSONC 注释、尾逗号、8 位 Alpha 色都能处理）。
    let colors: DiagramColors = from_shiki_theme_json(&std::fs::read_to_string("theme.json")?)?;
    let themed = RenderOptions::default().colors(colors);

    // 浏览器端换肤：输出 var(--bg) 与 color-mix()，改根节点变量即可，无需重新渲染。
    let web = RenderOptions::with_theme(MermaidTheme::TokyoNight).color_mode(SvgColorMode::CssVars);

    // PNG 只能栅格化 SvgColorMode::Resolved 的产物；CssVars 会返回 PngError::CssVariables。
    let _ = (chart, themed, web);
    Ok(())
}

/// The snippet only needs to compile, but the options it builds must still be valid.
#[test]
fn the_quickstart_options_are_accepted() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight)
        .interactive(true)
        .xychart_native(true);
    assert!(options.interactive && options.xychart_native);
}
