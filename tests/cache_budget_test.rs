//! The render cache is bounded by payload bytes as well as entries, retains only the shared
//! SVG (not an eagerly encoded base64 URI), and shares the SVG buffer across clones and hits.

use std::sync::Arc;

use nsh_mermaid::{
    CACHE_MAX_BYTES, RenderOptions, RenderedDiagram, clear_render_cache, render_cache_bytes,
    render_cache_len, render_mermaid, render_mermaid_shared,
};

const FLOWCHART: &str = "flowchart LR\n  A[输入] --> B[渲染] --> C[完成]";

/// The cache is process-global: these tests take turns instead of clearing each other.
fn lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[test]
fn a_render_is_counted_without_data_uri_and_released_on_clear() {
    let _guard = lock();
    clear_render_cache();
    assert_eq!(render_cache_bytes(), 0);

    let rendered = render_mermaid(FLOWCHART, &RenderOptions::default()).expect("renders");
    assert_eq!(render_cache_len(), 1);
    let payload = FLOWCHART.len() + rendered.svg().len();
    let bytes = render_cache_bytes();
    assert!(
        bytes >= payload,
        "the estimate covers the source and stored SVG: {bytes} vs {payload}"
    );
    assert!(
        bytes <= payload + 1024,
        "the cache must not retain or bill an eager base64 data URI: {bytes} vs {payload}"
    );
    assert!(bytes <= CACHE_MAX_BYTES);

    // On-demand URI encoding must not mutate or inflate the cached entry's footprint.
    let uri = rendered.to_data_uri();
    assert!(uri.starts_with("data:image/svg+xml;base64,"));
    assert_eq!(render_cache_bytes(), bytes);

    clear_render_cache();
    assert_eq!(render_cache_bytes(), 0);
}

/// Options are cloned into every entry, so a large custom stylesheet must count toward the
/// budget instead of being invisible to it.
#[test]
fn a_large_custom_stylesheet_counts_toward_the_budget() {
    let _guard = lock();
    clear_render_cache();
    let css = ".node { stroke-width: 3px; }\n".repeat(2048);
    let options = RenderOptions::default().custom_css(css.clone());
    let rendered = render_mermaid(FLOWCHART, &options).expect("renders");
    let payload = FLOWCHART.len() + rendered.svg().len();
    assert!(
        render_cache_bytes() >= payload + css.len(),
        "the cached options are part of the estimate"
    );
    clear_render_cache();
}

#[test]
fn two_identical_requests_share_one_allocation_across_shared_and_owned_hits() {
    let _guard = lock();
    clear_render_cache();
    let options = RenderOptions::default();
    let first = render_mermaid_shared(FLOWCHART, &options).expect("renders");
    let second = render_mermaid_shared(FLOWCHART, &options).expect("shared hit");
    assert!(
        Arc::ptr_eq(&first, &second),
        "the second shared request reuses the cached diagram instead of copying it"
    );

    // Even the owned `render_mermaid` and `RenderedDiagram::clone` share the exact same SVG
    // buffer pointer without cloning the SVG bytes.
    let owned = render_mermaid(FLOWCHART, &options).expect("owned hit");
    let cloned = owned.clone();
    assert!(Arc::ptr_eq(&first.svg_shared(), &owned.svg_shared()));
    assert!(Arc::ptr_eq(&owned.svg_shared(), &cloned.svg_shared()));
    assert_eq!(first.svg().as_ptr(), owned.svg().as_ptr());
    assert_eq!(render_cache_len(), 1);

    // Clearing the cache must leave external handles intact and readable.
    clear_render_cache();
    assert_eq!(render_cache_len(), 0);
    assert_eq!(render_cache_bytes(), 0);
    assert_eq!(first.svg(), owned.svg());
    assert!(cloned.svg().starts_with("<svg"));
}

#[test]
fn rendered_diagram_constructor_validates_dimensions() {
    for (w, h) in [
        (0.0, 10.0),
        (10.0, 0.0),
        (-1.0, 10.0),
        (10.0, -5.0),
        (f32::NAN, 10.0),
        (10.0, f32::NAN),
        (f32::INFINITY, 10.0),
        (10.0, f32::NEG_INFINITY),
    ] {
        assert!(
            RenderedDiagram::new("<svg/>", w, h).is_err(),
            "dimensions ({w}, {h}) must be rejected"
        );
    }

    // Large finite positive dimensions are valid to construct; downstream stages (canvas budget,
    // PNG MAX_PIXELS) still enforce their own ceilings.
    let huge = RenderedDiagram::new("<svg/>", f32::MAX, f32::MAX)
        .expect("huge finite positive dimensions are accepted");
    assert_eq!(huge.width(), f32::MAX);
    assert_eq!(huge.height(), f32::MAX);
    assert_eq!(huge.svg(), "<svg/>");
}
