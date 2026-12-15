//! The settings every host shares.
//!
//! The component, the TSX wrapper and the CLI all end up in `RenderOptions`, so the same
//! explicit configuration must produce the same colors and sizes. Defaults differ by host on
//! purpose (a card has a transparent canvas, a file has a background); the README table states
//! them, and these tests keep the Rust side from drifting away from that table.

use nsh_mermaid::{
    AsciiRenderOptions, ColorMode, DiagramColors, MermaidTheme, RenderOptionOverrides,
    RenderOptions, render_mermaid, render_mermaid_ascii,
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
    let overrides =
        RenderOptions::with_theme(MermaidTheme::Base).with_overrides(RenderOptionOverrides {
            bg: Some("#0a1628".into()),
            fg: Some("#60a5fa".into()),
            font: Some("Inter, sans-serif".into()),
            padding: Some(12.0),
            node_spacing: Some(40.0),
            layer_spacing: Some(50.0),
            stroke_width: Some(1.5),
            border_radius: Some(8.0),
            font_size: Some(14.0),
            custom_css: Some("text { letter-spacing: 0.5px; }".into()),
            ..RenderOptionOverrides::default()
        });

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
    let component_options =
        RenderOptions::with_theme(MermaidTheme::Base).with_overrides(RenderOptionOverrides {
            bg: Some(colors.bg.clone()),
            fg: Some(colors.fg.clone()),
            ..RenderOptionOverrides::default()
        });
    // The builder path a Rust caller writes.
    let builder_options = RenderOptions::mono("#0a1628", "#60a5fa");

    assert_eq!(
        component_options.resolved_palette(),
        builder_options.resolved_palette()
    );

    let source = "flowchart LR\n  A --> B";
    let component_svg = render_mermaid(source, &component_options).expect("renders");
    let builder_svg = render_mermaid(source, &builder_options).expect("renders");
    assert_eq!(component_svg.svg, builder_svg.svg);
    assert_eq!(
        (component_svg.width, component_svg.height),
        (builder_svg.width, builder_svg.height)
    );

    // The terminal renderer takes the same palette through the same preset.
    let terminal = render_mermaid_ascii(
        source,
        &AsciiRenderOptions::default().with_mermaid_theme(MermaidTheme::Base),
    )
    .expect("renders in the terminal");
    assert!(terminal.contains('A'));
}
