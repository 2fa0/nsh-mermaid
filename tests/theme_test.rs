//! Comprehensive theme, sRGB color mixing, Shiki extraction, and directive injection tests
//! aligned with `lukilabs/beautiful-mermaid/src/theme.ts`.

use std::collections::HashMap;

use nsh_mermaid::theme::color::{normalize_hex, parse_hex_rgb};
use nsh_mermaid::theme::directive::inject_theme_directive;
use nsh_mermaid::{
    DiagramColors, MermaidTheme, RenderOptions, ShikiTheme, ShikiTokenColor, SvgColorMode,
    from_shiki_theme, is_dark_hex, mix_hex, render_mermaid_uncached,
};

fn reskinned(source: &str) -> String {
    let options =
        RenderOptions::with_theme(MermaidTheme::ZincDark).color_mode(SvgColorMode::CssVars);
    render_mermaid_uncached(source, &options)
        .expect("diagram renders")
        .svg()
        .to_owned()
}

/// Expected upstream values: (name, bg, fg, line, accent, muted).
type ThemeExpectation = (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
);

#[test]
fn all_15_beautiful_themes_match_upstream_hex_values() {
    let expected: &[ThemeExpectation] = &[
        ("zinc-light", "#FFFFFF", "#27272A", None, None, None),
        ("zinc-dark", "#18181B", "#FAFAFA", None, None, None),
        (
            "tokyo-night",
            "#1a1b26",
            "#a9b1d6",
            Some("#3d59a1"),
            Some("#7aa2f7"),
            Some("#565f89"),
        ),
        (
            "tokyo-night-storm",
            "#24283b",
            "#a9b1d6",
            Some("#3d59a1"),
            Some("#7aa2f7"),
            Some("#565f89"),
        ),
        (
            "tokyo-night-light",
            "#d5d6db",
            "#343b58",
            Some("#34548a"),
            Some("#34548a"),
            Some("#9699a3"),
        ),
        (
            "catppuccin-mocha",
            "#1e1e2e",
            "#cdd6f4",
            Some("#585b70"),
            Some("#cba6f7"),
            Some("#6c7086"),
        ),
        (
            "catppuccin-latte",
            "#eff1f5",
            "#4c4f69",
            Some("#9ca0b0"),
            Some("#8839ef"),
            Some("#9ca0b0"),
        ),
        (
            "nord",
            "#2e3440",
            "#d8dee9",
            Some("#4c566a"),
            Some("#88c0d0"),
            Some("#616e88"),
        ),
        (
            "nord-light",
            "#eceff4",
            "#2e3440",
            Some("#aab1c0"),
            Some("#5e81ac"),
            Some("#7b88a1"),
        ),
        (
            "dracula",
            "#282a36",
            "#f8f8f2",
            Some("#6272a4"),
            Some("#bd93f9"),
            Some("#6272a4"),
        ),
        (
            "github-light",
            "#ffffff",
            "#1f2328",
            Some("#d1d9e0"),
            Some("#0969da"),
            Some("#59636e"),
        ),
        (
            "github-dark",
            "#0d1117",
            "#e6edf3",
            Some("#3d444d"),
            Some("#4493f8"),
            Some("#9198a1"),
        ),
        (
            "solarized-light",
            "#fdf6e3",
            "#657b83",
            Some("#93a1a1"),
            Some("#268bd2"),
            Some("#93a1a1"),
        ),
        (
            "solarized-dark",
            "#002b36",
            "#839496",
            Some("#586e75"),
            Some("#268bd2"),
            Some("#586e75"),
        ),
        (
            "one-dark",
            "#282c34",
            "#abb2bf",
            Some("#4b5263"),
            Some("#c678dd"),
            Some("#5c6370"),
        ),
    ];

    assert_eq!(MermaidTheme::BEAUTIFUL_THEMES.len(), expected.len());

    for (name, bg, fg, line, accent, muted) in expected {
        let theme = MermaidTheme::from_name(name).unwrap_or_else(|| panic!("missing theme {name}"));
        assert_eq!(theme.as_str(), *name);
        assert!(theme.is_beautiful_theme());
        let colors = theme.colors().expect("beautiful theme must have colors");
        assert_eq!(colors.bg, *bg, "{name} bg mismatch");
        assert_eq!(colors.fg, *fg, "{name} fg mismatch");
        assert_eq!(colors.line.as_deref(), *line, "{name} line mismatch");
        assert_eq!(colors.accent.as_deref(), *accent, "{name} accent mismatch");
        assert_eq!(colors.muted.as_deref(), *muted, "{name} muted mismatch");
    }
}

#[test]
fn classic_mermaid_themes_preserve_backward_compatibility() {
    let classics = [
        ("default", MermaidTheme::Default, false),
        ("dark", MermaidTheme::Dark, true),
        ("forest", MermaidTheme::Forest, false),
        ("neutral", MermaidTheme::Neutral, false),
        ("base", MermaidTheme::Base, false),
    ];

    for (name, variant, is_dark) in classics {
        assert_eq!(MermaidTheme::from_name(name), Some(variant));
        assert_eq!(variant.as_str(), name);
        assert!(!variant.is_beautiful_theme());
        assert!(variant.colors().is_none());
        assert_eq!(variant.is_dark(), is_dark);
    }
}

#[test]
fn parses_theme_names_case_insensitively_with_snake_and_kebab_case() {
    assert_eq!(
        MermaidTheme::from_name("TOKYO-NIGHT"),
        Some(MermaidTheme::TokyoNight)
    );
    assert_eq!(
        MermaidTheme::from_name("  tokyo_night_storm  "),
        Some(MermaidTheme::TokyoNightStorm)
    );
    assert_eq!(
        MermaidTheme::from_name("Catppuccin_Mocha"),
        Some(MermaidTheme::CatppuccinMocha)
    );
    assert_eq!(MermaidTheme::from_name("nonexistent-theme"), None);
    assert_eq!(
        MermaidTheme::from_str_lossy("nonexistent-theme"),
        MermaidTheme::Default
    );
}

#[test]
fn classifies_light_and_dark_themes_accurately() {
    let dark_count = MermaidTheme::BEAUTIFUL_THEMES
        .iter()
        .filter(|name| MermaidTheme::from_name(name).unwrap().is_dark())
        .count();
    let light_count = MermaidTheme::BEAUTIFUL_THEMES.len() - dark_count;
    assert_eq!(dark_count, 9, "expected 9 dark beautiful-mermaid themes");
    assert_eq!(light_count, 6, "expected 6 light beautiful-mermaid themes");
}

#[test]
fn hex_parsing_normalization_and_srgb_mixing_edge_cases() {
    assert_eq!(parse_hex_rgb("#fff"), Some((255, 255, 255)));
    assert_eq!(parse_hex_rgb("000"), Some((0, 0, 0)));
    assert_eq!(parse_hex_rgb("#1a1b26"), Some((0x1a, 0x1b, 0x26)));
    assert_eq!(parse_hex_rgb("#12345"), None);
    assert_eq!(parse_hex_rgb("not-a-color"), None);
    assert_eq!(parse_hex_rgb("蓝"), None);
    assert_eq!(parse_hex_rgb("#蓝色"), None);

    assert_eq!(normalize_hex("#ABC"), Some("#aabbcc".to_string()));
    assert_eq!(normalize_hex("  #FF00AA  "), Some("#ff00aa".to_string()));
    assert_eq!(normalize_hex("invalid"), None);

    // Boundary clamping for weights outside [0, 1]
    assert_eq!(mix_hex("#000000", "#ffffff", -0.5), "#ffffff");
    assert_eq!(mix_hex("#000000", "#ffffff", 1.5), "#000000");
    assert_eq!(mix_hex("#000000", "#ffffff", 0.5), "#808080");

    assert!(is_dark_hex("#0d1117"));
    assert!(!is_dark_hex("#ffffff"));
    assert!(!is_dark_hex("invalid"));
}

#[test]
fn mono_mode_derives_all_palette_slots_from_two_colors() {
    let palette = DiagramColors::mono("#FFFFFF", "#27272A").resolve();
    assert_eq!(palette.bg, "#ffffff");
    assert_eq!(palette.fg, "#27272a");
    assert!(!palette.dark_mode);

    // Every derived slot must be a valid 7-char lowercase hex string
    for color in [
        &palette.text_sec,
        &palette.text_muted,
        &palette.text_faint,
        &palette.line,
        &palette.accent,
        &palette.surface,
        &palette.group_header,
        &palette.inner_stroke,
        &palette.border,
        &palette.key_badge,
    ] {
        assert_eq!(color.len(), 7, "expected #rrggbb, got {color}");
        assert!(color.starts_with('#'));
        assert!(parse_hex_rgb(color).is_some());
    }

    // Verify monotonic contrast hierarchy on white background (smaller luminance = darker):
    // surface (3%) > group_header (5%) > key_badge (10%) > inner_stroke (12%) > border (20%) > line (50%) > accent (85%)
    let luma = |hex: &str| {
        let (r, g, b) = parse_hex_rgb(hex).unwrap();
        0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32
    };
    assert!(luma(&palette.bg) > luma(&palette.surface));
    assert!(luma(&palette.surface) > luma(&palette.group_header));
    assert!(luma(&palette.group_header) > luma(&palette.key_badge));
    assert!(luma(&palette.key_badge) > luma(&palette.inner_stroke));
    assert!(luma(&palette.inner_stroke) > luma(&palette.border));
    assert!(luma(&palette.border) > luma(&palette.line));
    assert!(luma(&palette.line) > luma(&palette.accent));
    assert!(luma(&palette.accent) > luma(&palette.fg));
}

#[test]
fn enriched_mode_overrides_only_specified_slots() {
    let mono = DiagramColors::mono("#1a1b26", "#a9b1d6").resolve();
    let enriched = DiagramColors::mono("#1a1b26", "#a9b1d6")
        .with_accent("#ff6b6b")
        .with_surface("#292e42")
        .with_border("#3d59a1")
        .resolve();

    assert_eq!(enriched.accent, "#ff6b6b");
    assert_eq!(enriched.surface, "#292e42");
    assert_eq!(enriched.border, "#3d59a1");
    // Unset slots retain mono derivation
    assert_eq!(enriched.line, mono.line);
    assert_eq!(enriched.text_sec, mono.text_sec);
    assert_eq!(enriched.group_header, mono.group_header);
}

#[test]
fn extracts_diagram_colors_from_shiki_theme() {
    let mut colors = HashMap::new();
    colors.insert("editor.background".to_string(), "#1e1e2e".to_string());
    colors.insert("editor.foreground".to_string(), "#cdd6f4".to_string());
    colors.insert(
        "editorLineNumber.foreground".to_string(),
        "#585b70".to_string(),
    );
    colors.insert(
        "editor.selectionBackground".to_string(),
        "#313244".to_string(),
    );
    colors.insert("editorWidget.border".to_string(), "#45475a".to_string());

    let shiki = ShikiTheme {
        is_dark: true,
        colors,
        token_colors: vec![
            ShikiTokenColor {
                scopes: vec!["keyword".to_string(), "storage.type".to_string()],
                foreground: Some("#cba6f7".to_string()),
            },
            ShikiTokenColor {
                scopes: vec!["comment".to_string()],
                foreground: Some("#6c7086".to_string()),
            },
        ],
    };

    let extracted = from_shiki_theme(&shiki);
    assert_eq!(extracted.bg, "#1e1e2e");
    assert_eq!(extracted.fg, "#cdd6f4");
    assert_eq!(extracted.line.as_deref(), Some("#585b70"));
    assert_eq!(extracted.accent.as_deref(), Some("#cba6f7"));
    assert_eq!(extracted.muted.as_deref(), Some("#6c7086"));
    assert_eq!(extracted.surface.as_deref(), Some("#313244"));
    assert_eq!(extracted.border.as_deref(), Some("#45475a"));

    // Empty light Shiki theme falls back to sensible light defaults
    let empty_light = from_shiki_theme(&ShikiTheme::default());
    assert_eq!(empty_light.bg, "#ffffff");
    assert_eq!(empty_light.fg, "#333333");
    assert!(empty_light.accent.is_none());
}

#[test]
fn directive_injection_handles_frontmatter_existing_init_and_spacing() {
    // 1. Existing %%{init:...}%% is untouched
    let with_init = "%%{ init: {'theme': 'forest'} }%%\nflowchart TD\n  A --> B";
    let opts = RenderOptions::with_theme(MermaidTheme::TokyoNight);
    assert_eq!(
        inject_theme_directive(with_init, &opts, opts.resolved_palette().as_ref()),
        with_init
    );

    // 2. YAML frontmatter stays at the top
    let with_fm = "---\ntitle: Auth Flow\n---\nflowchart LR\n  A --> B";
    let prepared = inject_theme_directive(with_fm, &opts, opts.resolved_palette().as_ref());
    assert!(prepared.starts_with("---\ntitle: Auth Flow\n---\n%%{init:"));
    assert!(prepared.ends_with("flowchart LR\n  A --> B"));

    // 3. Spacing + font without beautiful theme produces valid JSON (no double comma)
    let classic_font = RenderOptions::with_theme(MermaidTheme::Dark).font("JetBrains Mono");
    let d_font = inject_theme_directive("flowchart TD\n  A --> B", &classic_font, None);
    assert!(
        d_font.contains(
            "\"theme\": \"dark\", \"themeVariables\": {\"fontFamily\": \"JetBrains Mono\"}"
        )
    );
    assert!(!d_font.contains(", ,"));

    let spaced = RenderOptions::with_theme(MermaidTheme::ZincDark)
        .node_spacing(40.0)
        .layer_spacing(60.0);
    let d_spaced = inject_theme_directive(
        "flowchart TD\n  A --> B",
        &spaced,
        spaced.resolved_palette().as_ref(),
    );
    assert!(d_spaced.contains("\"flowchart\": {\"nodeSpacing\": 40, \"rankSpacing\": 60}"));
}

#[test]
fn init_directive_with_tab_whitespace_is_detected() {
    let src = "%%{init\t: {'theme':'dark'}}%%\ngraph TD\n  A --> B";
    let opts = RenderOptions::with_theme(MermaidTheme::TokyoNight);
    assert_eq!(
        inject_theme_directive(src, &opts, opts.resolved_palette().as_ref()),
        src,
        "existing init directive must not be double-injected"
    );
}

#[test]
fn color_overrides_on_auto_theme_follow_later_dark_resolution() {
    let opts = RenderOptions::with_theme(MermaidTheme::Auto)
        .with_color_overrides(None, None, None, Some("#ff00ff".into()), None, None, None)
        .resolve_theme(true);
    let p = opts.resolved_palette().expect("palette resolves");
    assert_eq!(
        p.bg, "#1a1b26",
        "dark resolution must supply the background"
    );
    assert_eq!(p.accent, "#ff00ff");
    assert!(p.dark_mode);
    let resolved_first = RenderOptions::with_theme(MermaidTheme::Auto)
        .resolve_theme(true)
        .with_color_overrides(None, None, None, Some("#ff00ff".into()), None, None, None);
    assert_eq!(p, resolved_first.resolved_palette().unwrap());
    assert_eq!(p.line, "#3d59a1");

    // Explicit bg override still wins; unresolved headless Auto stays light.
    let explicit = RenderOptions::with_theme(MermaidTheme::Auto).with_color_overrides(
        Some("#000000".into()),
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert_eq!(explicit.resolved_palette().unwrap().bg, "#000000");
    let headless = RenderOptions::with_theme(MermaidTheme::Auto).with_color_overrides(
        None,
        None,
        None,
        Some("#ff00ff".into()),
        None,
        None,
        None,
    );
    assert_eq!(headless.resolved_palette().unwrap().bg, "#d5d6db");
}

#[test]
fn auto_theme_parsing_and_pure_resolution() {
    // First-class "auto" parsing
    assert_eq!(MermaidTheme::from_name("auto"), Some(MermaidTheme::Auto));
    assert_eq!(
        MermaidTheme::from_name("  AUTO  "),
        Some(MermaidTheme::Auto)
    );
    assert_eq!(MermaidTheme::from_str_lossy("auto"), MermaidTheme::Auto);
    assert_eq!(MermaidTheme::Auto.as_str(), "auto");
    assert!(MermaidTheme::Auto.colors().is_none());
    assert!(!MermaidTheme::Auto.is_beautiful_theme());
    assert!(!MermaidTheme::Auto.is_dark());

    // Default resolve() mapping: Auto + true -> TokyoNight, Auto + false -> TokyoNightLight
    assert_eq!(MermaidTheme::Auto.resolve(true), MermaidTheme::TokyoNight);
    assert_eq!(
        MermaidTheme::Auto.resolve(false),
        MermaidTheme::TokyoNightLight
    );

    // Explicit themes are never rewritten by resolve()
    for explicit in [
        MermaidTheme::Default,
        MermaidTheme::Dark,
        MermaidTheme::ZincLight,
        MermaidTheme::ZincDark,
        MermaidTheme::TokyoNight,
        MermaidTheme::GithubLight,
    ] {
        assert_eq!(explicit.resolve(true), explicit);
        assert_eq!(explicit.resolve(false), explicit);
    }

    // resolve_with() custom pairs and recursive Auto guard
    assert_eq!(
        MermaidTheme::Auto.resolve_with(false, MermaidTheme::GithubLight, MermaidTheme::TokyoNight),
        MermaidTheme::GithubLight
    );
    assert_eq!(
        MermaidTheme::Auto.resolve_with(true, MermaidTheme::GithubLight, MermaidTheme::TokyoNight),
        MermaidTheme::TokyoNight
    );
    assert_eq!(
        MermaidTheme::Auto.resolve_with(true, MermaidTheme::Auto, MermaidTheme::Auto),
        MermaidTheme::TokyoNight
    );
    assert_eq!(
        MermaidTheme::Auto.resolve_with(false, MermaidTheme::Auto, MermaidTheme::Auto),
        MermaidTheme::TokyoNightLight
    );
    assert_eq!(
        MermaidTheme::Dracula.resolve_with(
            false,
            MermaidTheme::GithubLight,
            MermaidTheme::TokyoNight
        ),
        MermaidTheme::Dracula
    );
}

#[test]
fn render_options_resolve_theme_and_headless_auto_defaults_to_tokyo_night_light() {
    // Explicit headless resolution via resolve_theme(dark)
    let dark_opts = RenderOptions::with_theme(MermaidTheme::Auto).resolve_theme(true);
    assert_eq!(dark_opts.theme, MermaidTheme::TokyoNight);

    let light_opts = RenderOptions::with_theme(MermaidTheme::Auto).resolve_theme(false);
    assert_eq!(light_opts.theme, MermaidTheme::TokyoNightLight);

    let pinned_opts = RenderOptions::with_theme(MermaidTheme::ZincLight).resolve_theme(true);
    assert_eq!(pinned_opts.theme, MermaidTheme::ZincLight);

    // Unresolved Auto in headless mode defaults to TokyoNightLight (never emits `'theme': 'auto'`)
    let raw_auto = RenderOptions::with_theme(MermaidTheme::Auto);
    let auto_palette = raw_auto
        .resolved_palette()
        .expect("headless Auto resolves to TokyoNightLight");
    let light_palette = RenderOptions::with_theme(MermaidTheme::TokyoNightLight)
        .resolved_palette()
        .unwrap();
    assert_eq!(auto_palette, light_palette);

    let directive =
        inject_theme_directive("flowchart TD\n  A --> B", &raw_auto, Some(&auto_palette));
    assert!(!directive.contains("\"auto\""));
    assert!(!directive.contains("'auto'"));
    assert!(directive.contains("#d5d6db"));
}

#[test]
fn base_color_overrides_preserve_other_preset_colors() {
    let theme = RenderOptions::with_theme(MermaidTheme::TokyoNight);
    let expected = theme.resolved_palette().unwrap();
    let overrides = nsh_mermaid::RenderOptionOverrides {
        bg: Some(expected.bg.clone()),
        fg: Some(expected.fg.clone()),
        ..Default::default()
    };
    assert_eq!(
        theme.with_overrides(overrides).resolved_palette().unwrap(),
        expected
    );

    let mono = RenderOptions::mono(&expected.bg, &expected.fg)
        .resolved_palette()
        .unwrap();
    assert_ne!(mono.line, expected.line);
    assert_ne!(mono.accent, expected.accent);
}

#[test]
fn auto_overrides_inherit_the_palette_after_resolving_appearance() {
    use nsh_mermaid::RenderOptionOverrides;

    let light = MermaidTheme::TokyoNightLight.colors().unwrap();
    let overrides = RenderOptionOverrides {
        bg: Some(light.bg.clone()),
        fg: Some(light.fg.clone()),
        ..Default::default()
    };
    let auto = RenderOptions::with_theme(MermaidTheme::Auto).with_overrides(overrides.clone());
    assert_eq!(auto.resolved_palette().unwrap(), light.resolve());

    let dark_first = RenderOptions::with_theme(MermaidTheme::Auto)
        .resolve_theme(true)
        .with_overrides(overrides);
    assert_eq!(
        auto.resolve_theme(true).resolved_palette(),
        dark_first.resolved_palette()
    );

    let mono = RenderOptions::mono(&light.bg, &light.fg).resolved_palette();
    let custom = RenderOptions::with_theme(MermaidTheme::Auto)
        .colors(DiagramColors::mono(&light.bg, &light.fg))
        .resolve_theme(true)
        .resolved_palette();
    assert_eq!(custom, mono);
    assert_ne!(custom.unwrap().line, light.resolve().line);
}

/// A reskin rewrites the renderer's own colors; it must not touch a declaration the Mermaid
/// source pins. Excluding the color globally (the previous attempt) also froze unrelated text
/// that happened to share the hex.
#[test]
fn source_pinned_colors_survive_css_variable_output() {
    // `style`: the node keeps its fixed fill — here the fill equals the theme foreground, so a
    // global exclusion would also stop the default text from following `--fg`.
    let styled = reskinned("flowchart LR\n  A --> B\n  style A fill:#fafafa");
    let node_style = styled
        .split_once(r#"<rect class="basic label-container" style=""#)
        .map(|(_, rest)| rest.split('"').next().unwrap_or_default())
        .expect("a styled node rect");
    assert!(
        node_style.contains("fill:#fafafa"),
        "the pinned node fill stays literal: {node_style}"
    );
    assert!(
        !node_style.contains("var(--"),
        "the pinned node must not follow the theme: {node_style}"
    );
    // Everything else still reskins: the default label color is a variable.
    assert!(
        styled.contains(".label text,#merman span{fill:var(--_text)"),
        "unrelated nodes keep the reskin"
    );
    // The same declaration on one line with an edge (`;` separator) is pinned too.
    let inline = reskinned("flowchart LR\n  A --> B; style A fill:#18181b");
    let inline_style = inline
        .split_once(r#"<rect class="basic label-container" style=""#)
        .map(|(_, rest)| rest.split('"').next().unwrap_or_default())
        .expect("a styled node rect");
    assert!(
        inline_style.contains("fill:#18181b"),
        "a `;`-separated style statement keeps its color: {inline_style}"
    );

    // `linkStyle`: the edge (and the marker Mermaid created for it) keeps its stroke.
    let linked = reskinned("flowchart LR\n  A --> B\n  linkStyle 0 stroke:#18181b");
    assert!(
        linked.contains(r##"stroke="#18181b""##),
        "the pinned edge marker stays literal"
    );
    assert!(
        linked.contains("stroke:#18181b"),
        "the pinned edge path stays literal"
    );

    // `classDef`: Mermaid emits this one as rgb(), which the hex pass cannot touch either way.
    let classed =
        reskinned("flowchart LR\n  A --> B\n  classDef pinned fill:#18181b\n  class A pinned");
    assert!(
        classed.contains("rgb(24, 24, 27)"),
        "the pinned class fill stays as written"
    );

    // The canvas itself still follows `--bg`, so a theme switch keeps working.
    for svg in [&styled, &inline, &linked, &classed] {
        let backdrop = svg
            .split_once("data-nsh-backdrop")
            .and_then(|(_, rest)| rest.split_once('>'))
            .map(|(tag, _)| tag)
            .expect("a backdrop");
        assert!(
            backdrop.contains(r#"fill="var(--bg)""#),
            "the backdrop stays a variable: {backdrop}"
        );
    }
}

#[test]
fn shared_link_styles_keep_edge_and_marker_colors() {
    for targets in ["0,1", "default"] {
        let svg = reskinned(&format!(
            "flowchart LR\n A --> B --> C\n linkStyle {targets} stroke:#18181b"
        ));
        let paths: Vec<_> = svg
            .split("<path ")
            .skip(1)
            .map(|s| s.split('>').next().unwrap())
            .filter(|s| s.contains("flowchart-link"))
            .collect();
        assert_eq!(paths.len(), 2);
        for path in paths {
            assert!(path.contains("stroke:#18181b"), "{path}");
        }
        assert!(svg.contains(r##"stroke="#18181b""##));
    }
}
