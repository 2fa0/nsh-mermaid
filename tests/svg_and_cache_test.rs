//! SVG post-processing, Base64 encoding, option-aware LRU cache, and error handling tests.

use nsh_mermaid::engine as legacy_engine;
use nsh_mermaid::svg::{
    SvgViewBox, apply_svg_canvas, encode_base64, encode_svg_data_uri, extract_svg_dimensions,
    extract_svg_viewbox,
};
use nsh_mermaid::{
    CACHE_CAPACITY, DiagramColors, MermaidTheme, RenderError, RenderOptions, render_cache_len,
    render_mermaid, render_mermaid_svg, render_mermaid_uncached,
};

#[test]
fn extracts_viewbox_with_negative_origins_and_commas() {
    let svg =
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-12.5, -8, 300.25, 140.5"><g/></svg>"#;
    assert_eq!(
        extract_svg_viewbox(svg),
        Some(SvgViewBox {
            min_x: -12.5,
            min_y: -8.0,
            width: 300.25,
            height: 140.5,
        })
    );
    assert_eq!(extract_svg_dimensions(svg), Some((300.25, 140.5)));
}

/// §13 of the audit: a self-closing root has no children, so a backdrop must not land after it.
#[test]
fn a_backdrop_lands_inside_a_self_closing_root() {
    let (svg, width, height) =
        apply_svg_canvas(r#"<svg viewBox="0 0 100 60"/>"#, Some("#123456"), 5.0);
    assert_eq!((width, height), (110.0, 70.0));
    assert_eq!(svg.matches("<svg").count(), 1, "one root element: {svg}");
    assert!(svg.ends_with("</svg>"), "{svg}");
    let backdrop = svg.find("data-nsh-backdrop").expect("backdrop injected");
    assert!(
        backdrop < svg.len() - "</svg>".len(),
        "backdrop inside: {svg}"
    );
    assert!(svg.contains(r#"viewBox="-5 -5 110 70""#), "{svg}");
}

/// §06 of the audit: some chart families paint their own canvas inside the SVG, which used to
/// stay white under a transparent render.
#[test]
fn a_transparent_render_drops_the_chart_canvas_too() {
    let source = "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]";

    for theme in [MermaidTheme::Default, MermaidTheme::ZincLight] {
        // The Merman planner paints the chart canvas; the transparent pass has to drop it.
        let opaque = render_mermaid_uncached(
            source,
            &RenderOptions::with_theme(theme).xychart_native(false),
        )
        .expect("opaque render");
        assert!(
            opaque.svg().contains(r#"class="background""#),
            "{theme:?} keeps the chart canvas when opaque"
        );
        assert!(
            opaque.svg().contains("data-nsh-backdrop"),
            "{theme:?} has our own backdrop too"
        );

        let transparent = render_mermaid_uncached(
            source,
            &RenderOptions::with_theme(theme)
                .xychart_native(false)
                .transparent(true),
        )
        .expect("transparent render");
        assert!(
            !transparent.svg().contains(r#"class="background""#),
            "{theme:?}: a transparent render must not keep the chart canvas: {}",
            transparent.svg()
        );
        assert!(!transparent.svg().contains("data-nsh-backdrop"));
        assert!(!transparent.svg().contains(r#"fill="white""#));

        // The native chart never draws a canvas of its own in the first place.
        let native =
            render_mermaid_uncached(source, &RenderOptions::with_theme(theme).transparent(true))
                .expect("native transparent render");
        assert!(!native.svg().contains(r#"class="background""#));
        assert!(!native.svg().contains("data-nsh-backdrop"));
        assert!(
            native.svg().contains("data-xychart-colors"),
            "{}",
            native.svg()
        );
    }
}

#[test]
fn canvas_padding_scales_dimensions_and_handles_transparent_mode() {
    let src = "flowchart LR\n  A[Start] --> B[End]";

    let small = render_mermaid_uncached(
        src,
        &RenderOptions::with_theme(MermaidTheme::ZincLight).padding(8.0),
    )
    .expect("small padding render");
    let large = render_mermaid_uncached(
        src,
        &RenderOptions::with_theme(MermaidTheme::ZincLight).padding(64.0),
    )
    .expect("large padding render");

    assert!(
        (large.width() - small.width() - 112.0).abs() < 0.5,
        "expected +112px width difference (2 * (64 - 8)), got {} vs {}",
        large.width(),
        small.width()
    );
    assert!(
        (large.height() - small.height() - 112.0).abs() < 0.5,
        "expected +112px height difference"
    );

    let transparent = render_mermaid_uncached(
        src,
        &RenderOptions::with_theme(MermaidTheme::TokyoNight).transparent(true),
    )
    .expect("transparent render");
    assert!(
        !transparent.svg().contains(r##"fill="#1a1b26"/>"##),
        "transparent mode must omit solid backdrop rect"
    );

    // Non-finite / negative padding is safely clamped to 0
    let (clean_svg, w, h) =
        apply_svg_canvas(r#"<svg viewBox="0 0 100 50"><g/></svg>"#, None, -10.0);
    assert_eq!((w, h), (100.0, 50.0));
    assert!(!clean_svg.contains("<rect"));
}

#[test]
fn base64_matches_rfc_4648_test_vectors_and_utf8_svg() {
    assert_eq!(encode_base64(b""), "");
    assert_eq!(encode_base64(b"f"), "Zg==");
    assert_eq!(encode_base64(b"fo"), "Zm8=");
    assert_eq!(encode_base64(b"foo"), "Zm9v");
    assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
    assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
    assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");

    let uri = encode_svg_data_uri("<svg><text>你好 🚀</text></svg>");
    assert!(uri.starts_with("data:image/svg+xml;base64,"));
    assert!(uri.len() > "data:image/svg+xml;base64,".len());
}

/// The render cache is process-global: a test that renders into it sees whatever a parallel
/// test cleared or inserted, and the counting tests below assert on its exact length. Every
/// test that uses the cached entry points takes this lock.
static CACHE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn cache_test_lock() -> std::sync::MutexGuard<'static, ()> {
    CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[test]
fn cache_separates_every_render_option_and_evicts_at_capacity() {
    let _guard = cache_test_lock();
    legacy_engine::clear_render_cache();
    assert_eq!(render_cache_len(), 0);

    let src = "flowchart LR\n  A --> B";

    // Identical request hits cache without increasing length
    let r1 = render_mermaid_svg(src, MermaidTheme::TokyoNight).unwrap();
    let r2 = render_mermaid_svg(src, MermaidTheme::TokyoNight).unwrap();
    assert_eq!(r1, r2);
    assert_eq!(render_cache_len(), 1);

    // Distinct options produce distinct cache entries
    let variants = [
        RenderOptions::with_theme(MermaidTheme::TokyoNight).transparent(true),
        RenderOptions::with_theme(MermaidTheme::TokyoNight).padding(40.0),
        RenderOptions::with_theme(MermaidTheme::TokyoNight).font("JetBrains Mono"),
        RenderOptions::with_theme(MermaidTheme::TokyoNight).node_spacing(60.0),
        RenderOptions::with_theme(MermaidTheme::TokyoNight).layer_spacing(80.0),
        RenderOptions::mono("#0f172a", "#e2e8f0"),
        RenderOptions::default()
            .colors(DiagramColors::mono("#0f172a", "#e2e8f0").with_accent("#38bdf8")),
    ];

    for opts in &variants {
        let out = render_mermaid(src, opts).expect("variant should render");
        assert!(out.svg().contains("<svg"));
    }
    assert_eq!(render_cache_len(), 1 + variants.len());

    // Fill past CACHE_CAPACITY (64) to verify bounded LRU eviction
    for i in 0..(CACHE_CAPACITY + 10) {
        let unique = format!("flowchart LR\n  N{i} --> M{i}");
        render_mermaid_svg(&unique, MermaidTheme::Default).unwrap();
    }
    assert_eq!(render_cache_len(), CACHE_CAPACITY);

    legacy_engine::clear_render_cache();
    assert_eq!(render_cache_len(), 0);
}

#[test]
fn cache_separates_an_unset_padding_from_an_explicit_zero_for_native_charts() {
    let _guard = cache_test_lock();
    legacy_engine::clear_render_cache();

    // A classic theme carries no palette, so `effective_padding` resolves `None` to 0 for the
    // Merman pipeline while the native chart pipeline resolves it to 16. Keying the resolved
    // value made the second request below reuse the first one's canvas.
    let source = "xychart-beta\n  bar [2]";
    let unset = RenderOptions::with_theme(MermaidTheme::Default);
    let zero = RenderOptions::with_theme(MermaidTheme::Default).padding(0.0);

    // Both orders: cached first, or cached second.
    for (first, second) in [(&unset, &zero), (&zero, &unset)] {
        legacy_engine::clear_render_cache();
        let cached_first = render_mermaid(source, first).expect("first render");
        let uncached_first = render_mermaid_uncached(source, first).expect("first uncached");
        let cached_second = render_mermaid(source, second).expect("second render");
        let uncached_second = render_mermaid_uncached(source, second).expect("second uncached");

        assert_eq!(
            cached_first, uncached_first,
            "first request must match its uncached render"
        );
        assert_eq!(
            cached_second, uncached_second,
            "a second request with different padding must not hit the first entry"
        );
        assert_ne!(
            cached_first.width(),
            cached_second.width(),
            "an unset padding and an explicit zero produce different canvases"
        );
    }

    legacy_engine::clear_render_cache();
}

#[test]
fn cache_separates_light_and_dark_resolved_themes_and_shares_headless_auto_with_tokyo_night_light()
{
    let _guard = cache_test_lock();
    legacy_engine::clear_render_cache();
    assert_eq!(render_cache_len(), 0);

    let src = "flowchart TD\n  LightOrDark[Theme Check] --> Out[SVG]";

    let light_opts = RenderOptions::with_theme(MermaidTheme::Auto).resolve_theme(false);
    let dark_opts = RenderOptions::with_theme(MermaidTheme::Auto).resolve_theme(true);

    let light = render_mermaid(src, &light_opts).expect("light render");
    let dark = render_mermaid(src, &dark_opts).expect("dark render");

    assert_ne!(
        light.to_data_uri(),
        dark.to_data_uri(),
        "light and dark renders of the same source must produce distinct data URIs"
    );
    assert_eq!(render_cache_len(), 2);

    // Subsequent calls hit their respective cache keys without growing cache size
    assert_eq!(render_mermaid(src, &light_opts).unwrap(), light);
    assert_eq!(render_mermaid(src, &dark_opts).unwrap(), dark);
    assert_eq!(render_cache_len(), 2);

    // Unresolved headless Auto normalizes to TokyoNightLight and hits the existing light cache entry
    let raw_auto = render_mermaid(src, &RenderOptions::with_theme(MermaidTheme::Auto)).unwrap();
    assert_eq!(raw_auto, light);
    assert_eq!(render_cache_len(), 2);

    legacy_engine::clear_render_cache();
}

#[test]
fn returns_typed_errors_for_empty_and_whitespace_inputs() {
    let _guard = cache_test_lock();
    assert_eq!(
        legacy_engine::render_mermaid_svg("", legacy_engine::MermaidTheme::Default).unwrap_err(),
        legacy_engine::RenderError::EmptySource
    );
    assert_eq!(
        render_mermaid_svg("   \n\t\r\n  ", MermaidTheme::ZincDark).unwrap_err(),
        RenderError::EmptySource
    );
}

#[test]
fn rejects_padding_that_overflows_svg_dimensions() {
    let source = "flowchart LR\nA --> B";
    let options = RenderOptions::default();
    let error = render_mermaid_uncached(source, &options.padding(f32::MAX)).unwrap_err();
    assert!(error.to_string().contains("non-finite SVG dimensions"));
}

#[test]
fn opaque_canvas_uses_css_colors_and_falls_back_for_source_presets() {
    let chart = "flowchart LR\nA --> B";
    let rgb =
        format!("%%{{init: {{'themeVariables': {{'background': 'rgb(40, 50, 60)'}}}}}}%%\n{chart}");
    let forest = format!("%%{{init: {{'theme': 'forest'}}}}%%\n{chart}");
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNight).transparent(false);
    for (source, color) in [(&rgb, "#28323c"), (&forest, "#ffffff")] {
        let out = render_mermaid_uncached(source, &options).unwrap();
        let backdrop = out.svg().split_once("<rect data-nsh-backdrop").unwrap().1;
        assert!(
            backdrop
                .split_once('>')
                .unwrap()
                .0
                .contains(&format!(r#"fill="{color}""#))
        );

        let out = render_mermaid_uncached(source, &options.clone().transparent(true)).unwrap();
        assert!(!out.svg().contains("data-nsh-backdrop"));
    }
}

/// The cache key has to carry the mode switches: the same source renders differently with
/// them, and a hit from the wrong mode would hand back the wrong SVG.
#[test]
fn mode_switches_do_not_share_cache_entries() {
    let _guard = cache_test_lock();
    nsh_mermaid::clear_render_cache();
    let source = "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]";
    let base = RenderOptions::with_theme(MermaidTheme::TokyoNight);

    let native = render_mermaid(source, &base).expect("native render");
    let merman =
        render_mermaid(source, &base.clone().xychart_native(false)).expect("merman render");
    assert_ne!(native.svg(), merman.svg());
    // A second lookup of each still returns its own variant.
    assert_eq!(
        render_mermaid(source, &base)
            .expect("native cache hit")
            .svg(),
        native.svg()
    );
    assert_eq!(
        render_mermaid(source, &base.clone().xychart_native(false))
            .expect("merman cache hit")
            .svg(),
        merman.svg()
    );

    let resolved = render_mermaid(source, &base).expect("resolved render");
    let css = render_mermaid(
        source,
        &base.clone().color_mode(nsh_mermaid::SvgColorMode::CssVars),
    )
    .expect("css-vars render");
    assert!(css.svg().contains("var(--"));
    assert!(!resolved.svg().contains("var(--"));
    assert_eq!(
        render_mermaid(source, &base)
            .expect("resolved cache hit")
            .svg(),
        resolved.svg()
    );

    let interactive =
        render_mermaid(source, &base.clone().interactive(true)).expect("interactive render");
    assert_ne!(interactive.svg(), resolved.svg());
    assert_eq!(
        render_mermaid(source, &base.clone().interactive(true))
            .expect("interactive cache hit")
            .svg(),
        interactive.svg()
    );
    nsh_mermaid::clear_render_cache();
}
