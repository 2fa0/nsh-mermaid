//! Default-palette and family-color regression tests.
//!
//! Mermaid renderers bake a few stock colors into their output (journey
//! sections, C4 relationship text, xychart series). These tests keep the
//! defaults on the Tokyo Night pair and prevent those stock palettes from
//! leaking back into the generated SVG.

use nsh_mermaid::theme::directive::inject_theme_directive;
use nsh_mermaid::{MermaidTheme, RenderOptions, render_mermaid_uncached};

fn render(theme: MermaidTheme, source: &str) -> String {
    render_mermaid_uncached(source, &RenderOptions::with_theme(theme).transparent(true))
        .unwrap_or_else(|error| panic!("render failed: {error}"))
        .svg()
        .to_ascii_lowercase()
}

#[test]
fn auto_defaults_to_tokyo_night_pair() {
    assert_eq!(
        MermaidTheme::Auto.resolve(false),
        MermaidTheme::TokyoNightLight
    );
    assert_eq!(MermaidTheme::Auto.resolve(true), MermaidTheme::TokyoNight);
    assert_eq!(RenderOptions::default().theme, MermaidTheme::Auto);

    let palette = RenderOptions::default()
        .resolved_palette()
        .expect("headless Auto resolves");
    assert_eq!(palette.bg, "#d5d6db");
}

#[test]
fn directive_publishes_categorical_and_family_specific_variables() {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight);
    let palette = options.resolved_palette().expect("palette resolves");
    let directive =
        inject_theme_directive("pie\n  \"A\" : 1\n  \"B\" : 2", &options, Some(&palette));

    for key in [
        "\"cScale0\"",
        "\"pie1\"",
        "\"git0\"",
        "\"fillType0\"",
        "\"xyChart\"",
        "\"quadrant1Fill\"",
        "\"journey\"",
        "\"c4\"",
        "\"personBkg\"",
        "\"requirementBackground\"",
    ] {
        assert!(directive.contains(key), "missing {key} in theme directive");
    }
}

#[test]
fn family_renderers_do_not_fall_back_to_mermaid_stock_palettes() {
    let pie = render(
        MermaidTheme::TokyoNight,
        "pie showData\n  title 渠道\n  \"App\" : 46\n  \"小程序\" : 28\n  \"Web\" : 17",
    );
    assert!(
        pie.contains("#628dea"),
        "pie should use the categorical palette"
    );

    let journey = render(
        MermaidTheme::TokyoNight,
        "journey\n  title 下单\n  section 发现\n    看到推荐位: 2: 用户\n    进入详情页: 3: 用户",
    );
    for stock in ["#8fbc8f", "#7cfc00", "#191970", "#8b008b"] {
        assert!(!journey.contains(stock), "journey still contains {stock}");
    }
    assert!(
        journey.contains("#628dea"),
        "journey should use categorical fills"
    );

    let c4 = render(
        MermaidTheme::TokyoNight,
        "C4Context\n  Person(a, \"用户\", \"x\")\n  System(b, \"订单系统\", \"y\")\n  Rel(a, b, \"下单\")",
    );
    for stock in ["#087ebf", "#9e9e9e", "#444444"] {
        assert!(!c4.contains(stock), "C4 still contains {stock}");
    }
    assert!(
        c4.contains("#6485cc"),
        "C4 should use the accent-derived person fill"
    );

    let xychart = render(
        MermaidTheme::TokyoNight,
        "xychart-beta\n  x-axis [A, B, C]\n  y-axis \"ms\" 0 --> 500\n  bar [310, 290, 240]\n  line [305, 285, 235]",
    );
    for stock in ["#fff4dd", "#ffd8b1"] {
        assert!(!xychart.contains(stock), "xychart still contains {stock}");
    }
    // The native chart derives every series from the theme accent (Tokyo Night blue), so the
    // theme color has to show up in the SVG.
    assert!(
        xychart.contains("#7aa2f7"),
        "xychart should use the accent-derived series palette"
    );

    let git = render(
        MermaidTheme::TokyoNight,
        "gitGraph\n  commit\n  branch develop\n  checkout develop\n  commit\n  checkout main\n  merge develop",
    );
    assert!(
        git.contains("#628dea"),
        "gitGraph should use the categorical branch palette"
    );

    let timeline = render(
        MermaidTheme::TokyoNight,
        "timeline\n  title 发布\n  section 2025\n    第一阶段 : 上线\n  section 2026\n    第二阶段 : 多活",
    );
    assert!(
        timeline.contains("#628dea"),
        "timeline should use the categorical scale"
    );
}
