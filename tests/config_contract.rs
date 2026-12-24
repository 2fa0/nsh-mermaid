//! The settings every host shares.
//!
//! The component, the TSX wrapper and the CLI all end up in `RenderOptions`, so the same
//! explicit configuration must produce the same colors and sizes. Defaults differ by host on
//! purpose (a card has a transparent canvas, a file has a background); the README table states
//! them, and these tests keep the Rust side from drifting away from that table.

use nsh_mermaid::{
    AsciiRenderOptions, ColorMode, DiagramColors, MermaidTheme, RenderOptionOverrides,
    RenderOptions, SvgColorMode, render_mermaid, render_mermaid_ascii,
};

#[test]
fn the_library_defaults_are_the_documented_ones() {
    let options = RenderOptions::default();
    assert_eq!(options.theme, MermaidTheme::Auto);
    assert!(!options.transparent, "a headless render has a backdrop");
    // Headless has no appearance signal, so `auto` resolves light.
    assert_eq!(options.theme.resolve(false), MermaidTheme::TokyoNightLight);

    let ascii = AsciiRenderOptions::default();
    assert!(!ascii.use_ascii, "Unicode box drawing by default");
    assert_eq!(ascii.color_mode, ColorMode::None, "no ANSI unless asked");
}

#[test]
fn overrides_and_the_builder_agree_on_every_setting() {
    // Same theme on both sides: `mono()` switches to `base`, and an override on top of another
    // theme keeps that theme's other slots instead of deriving them from bg/fg. That difference
    // is the point of the two APIs, not a mapping bug.
    let mut raw_overrides = RenderOptionOverrides::default();
    raw_overrides.bg = Some("#0a1628".into());
    raw_overrides.fg = Some("#60a5fa".into());
    raw_overrides.font = Some("Inter, sans-serif".into());
    raw_overrides.padding = Some(12.0);
    raw_overrides.node_spacing = Some(40.0);
    raw_overrides.layer_spacing = Some(50.0);
    raw_overrides.stroke_width = Some(1.5);
    raw_overrides.border_radius = Some(8.0);
    raw_overrides.font_size = Some(14.0);
    raw_overrides.custom_css = Some("text { letter-spacing: 0.5px; }".into());
    let overrides = RenderOptions::with_theme(MermaidTheme::Base).with_overrides(raw_overrides);

    let builder = RenderOptions::mono("#0a1628", "#60a5fa")
        .font("Inter, sans-serif")
        .padding(12.0)
        .node_spacing(40.0)
        .layer_spacing(50.0)
        .stroke_width(1.5)
        .border_radius(8.0)
        .font_size(14.0)
        .custom_css("text { letter-spacing: 0.5px; }");

    assert_eq!(overrides, builder);
}

#[test]
fn the_same_palette_reaches_rendering_and_the_terminal() {
    let colors = DiagramColors::mono("#0a1628", "#60a5fa");

    // The component path: a theme plus a color override.
    let mut color_overrides = RenderOptionOverrides::default();
    color_overrides.bg = Some(colors.bg.clone());
    color_overrides.fg = Some(colors.fg.clone());
    let component_options =
        RenderOptions::with_theme(MermaidTheme::Base).with_overrides(color_overrides);
    // The builder path a Rust caller writes.
    let builder_options = RenderOptions::mono("#0a1628", "#60a5fa");

    assert_eq!(
        component_options.resolved_palette(),
        builder_options.resolved_palette()
    );

    let source = "flowchart LR\n  A --> B";
    let component_svg = render_mermaid(source, &component_options).expect("renders");
    let builder_svg = render_mermaid(source, &builder_options).expect("renders");
    assert_eq!(component_svg.svg(), builder_svg.svg());
    assert_eq!(
        (component_svg.width(), component_svg.height()),
        (builder_svg.width(), builder_svg.height())
    );

    // The terminal renderer takes the same palette through the same preset.
    let terminal = render_mermaid_ascii(
        source,
        &AsciiRenderOptions::default().with_mermaid_theme(MermaidTheme::Base),
    )
    .expect("renders in the terminal");
    assert!(terminal.contains('A'));
}

#[test]
fn the_new_switches_default_to_the_safe_side() {
    let options = RenderOptions::default();
    assert_eq!(options.color_mode, SvgColorMode::Resolved, "resvg-safe hex");
    assert!(!options.interactive, "no hover DOM unless asked");
    assert!(options.xychart_native, "the nicer chart is the default");

    let builder = RenderOptions::default()
        .color_mode(SvgColorMode::CssVars)
        .interactive(true)
        .xychart_native(false);
    assert_eq!(builder.color_mode, SvgColorMode::CssVars);
    assert!(builder.interactive);
    assert!(!builder.xychart_native);
}

#[test]
fn css_vars_mode_replaces_hex_with_variables_for_every_family() {
    let source = "flowchart LR\n  A[Start] --> B[End]";
    let hex = render_mermaid(source, &RenderOptions::with_theme(MermaidTheme::TokyoNight))
        .expect("resolved render");
    let vars = render_mermaid(
        source,
        &RenderOptions::with_theme(MermaidTheme::TokyoNight).color_mode(SvgColorMode::CssVars),
    )
    .expect("css-vars render");

    assert!(!hex.svg().contains("var(--"));
    assert!(vars.svg().contains("--bg:#1a1b26"), "{}", vars.svg());
    assert!(vars.svg().contains("var(--_text)"), "{}", vars.svg());
    assert!(vars.svg().contains("color-mix(in srgb"), "{}", vars.svg());
    // Same geometry: only the paint changes.
    assert_eq!((hex.width(), hex.height()), (vars.width(), vars.height()));
}

/// Interactive mode is an SVG concern only; the terminal renderer never sees it.
#[test]
fn interactive_mode_only_changes_native_xy_charts() {
    let chart = "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]";
    let plain = render_mermaid(chart, &RenderOptions::with_theme(MermaidTheme::ZincLight))
        .expect("chart renders");
    let interactive = render_mermaid(
        chart,
        &RenderOptions::with_theme(MermaidTheme::ZincLight).interactive(true),
    )
    .expect("chart renders");
    assert!(!plain.svg().contains("xychart-bar-group"));
    assert!(interactive.svg().contains("xychart-bar-group"));

    let flowchart = "flowchart LR\n  A --> B";
    let plain = render_mermaid(
        flowchart,
        &RenderOptions::with_theme(MermaidTheme::ZincLight),
    )
    .expect("flowchart renders");
    let interactive = render_mermaid(
        flowchart,
        &RenderOptions::with_theme(MermaidTheme::ZincLight).interactive(true),
    )
    .expect("flowchart renders");
    assert_eq!(plain.svg(), interactive.svg());
}

#[test]
fn css_vars_mode_omits_unset_enrichment_vars_and_preserves_label_hex() {
    let source = "flowchart LR\n  A[\"bg #18181b\"] --> B[End]";
    let vars = render_mermaid(
        source,
        &RenderOptions::with_theme(MermaidTheme::ZincDark).color_mode(SvgColorMode::CssVars),
    )
    .expect("css-vars render");
    assert!(
        vars.svg().contains("--bg:#18181b;--fg:#fafafa"),
        "{}",
        vars.svg()
    );
    assert!(!vars.svg().contains("--surface:"), "{}", vars.svg());
    assert!(!vars.svg().contains("--border:"), "{}", vars.svg());
    assert!(
        vars.svg().contains("#18181b"),
        "label hex must stay intact: {}",
        vars.svg()
    );
}

#[test]
fn entity_escaped_xychart_still_uses_native_pipeline() {
    let source = "xychart-beta\n  x-axis [a, b]\n  y-axis 0 --&gt; 100\n  bar [20, 80]";
    let diagram = render_mermaid(source, &RenderOptions::with_theme(MermaidTheme::TokyoNight))
        .expect("SVG renders");
    assert!(
        diagram.svg().contains("data-xychart-colors"),
        "{}",
        diagram.svg()
    );

    let ascii =
        render_mermaid_ascii(source, &AsciiRenderOptions::default()).expect("ASCII renders");
    assert!(ascii.contains('█'), "{ascii}");
}
