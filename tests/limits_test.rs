//! Resource budget: `RenderLimits` caps what an untrusted source may cost.
//!
//! The caps are admission control, not a benchmark: they must refuse work before it starts
//! (source), refuse output before it doubles (SVG, before base64), and leave the cache honest
//! (a hit is subject to the same output ceiling as a fresh render).

use std::time::Duration;

use nsh_mermaid::{
    DEFAULT_MAX_SOURCE_BYTES, DEFAULT_MAX_SVG_BYTES, OperationControl, RenderError, RenderLimits,
    RenderOptions, clear_render_cache, render_cache_len, render_mermaid, render_mermaid_uncached,
    render_mermaid_uncached_controlled,
};

const FLOWCHART: &str = "flowchart LR\n  A[输入] --> B[渲染] --> C[完成]";

/// The render cache is process-global and these tests clear it. Run in parallel, one test's
/// `clear_render_cache()` can land between another's render and its `render_cache_len()`.
fn cache_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn too_large_message(err: &RenderError) -> String {
    match err {
        RenderError::SourceTooLarge { .. }
        | RenderError::OutputTooLarge { .. }
        | RenderError::TooLarge(_) => err.to_string(),
        other => panic!("expected a size-limit error, got {other:?}"),
    }
}

#[test]
fn a_default_budget_is_on_for_every_render() {
    let limits = RenderOptions::default().limits;
    assert_eq!(limits.max_source_bytes, Some(DEFAULT_MAX_SOURCE_BYTES));
    assert_eq!(limits.max_svg_bytes, Some(DEFAULT_MAX_SVG_BYTES));
    assert_eq!(limits.timeout, Some(Duration::from_secs(2)));
}

#[test]
fn the_source_ceiling_refuses_the_input_before_anything_parses() {
    let _guard = cache_lock();
    clear_render_cache();
    let options = RenderOptions::default().max_source_bytes(Some(32));
    let err = render_mermaid(FLOWCHART, &options).expect_err("over the source ceiling");
    assert!(matches!(err, RenderError::SourceTooLarge { limit: 32, .. }));
    let msg = too_large_message(&err);
    assert!(msg.contains("source"));
    assert!(msg.contains("over the 32-byte limit"));
    assert_eq!(
        render_cache_len(),
        0,
        "a refused source must not reach the cache"
    );

    // The offline budget renders the same source: the ceiling is the only reason it failed.
    let rendered = render_mermaid(
        FLOWCHART,
        &RenderOptions::default().limits(RenderLimits::offline()),
    )
    .expect("the offline budget renders");
    assert!(rendered.svg.starts_with("<svg"));
    clear_render_cache();
}

#[test]
fn the_svg_ceiling_refuses_the_output_before_it_is_base64_encoded() {
    let _guard = cache_lock();
    clear_render_cache();
    let options = RenderOptions::default().max_svg_bytes(Some(64));
    let err = render_mermaid(FLOWCHART, &options).expect_err("over the SVG ceiling");
    assert!(matches!(err, RenderError::OutputTooLarge { limit: 64, .. }));
    assert!(too_large_message(&err).contains("rendered SVG"));
    assert_eq!(render_cache_len(), 0);

    // The same ceiling applies on the uncached path.
    let err = render_mermaid_uncached(FLOWCHART, &options).expect_err("over the SVG ceiling");
    assert!(matches!(err, RenderError::OutputTooLarge { limit: 64, .. }));
    assert!(too_large_message(&err).contains("rendered SVG"));
    clear_render_cache();
}

#[test]
fn a_cache_hit_obeys_the_callers_output_ceiling() {
    let _guard = cache_lock();
    clear_render_cache();
    let rendered = render_mermaid(FLOWCHART, &RenderOptions::default()).expect("renders");
    assert_eq!(render_cache_len(), 1);

    let strict = RenderOptions::default().max_svg_bytes(Some(rendered.svg.len() - 1));
    let err = render_mermaid(FLOWCHART, &strict).expect_err("the cached SVG is too large");
    assert!(matches!(err, RenderError::OutputTooLarge { .. }));
    assert!(too_large_message(&err).contains("rendered SVG"));

    // Exactly at the ceiling passes: the limit is a maximum, not a strict inequality.
    let exact = RenderOptions::default().max_svg_bytes(Some(rendered.svg.len()));
    assert_eq!(
        render_mermaid(FLOWCHART, &exact).expect("renders").svg,
        rendered.svg
    );
    clear_render_cache();
}

#[test]
fn limits_do_not_split_the_cache() {
    let _guard = cache_lock();
    clear_render_cache();
    let first = RenderOptions::default()
        .timeout(Some(Duration::from_secs(10)))
        .max_svg_bytes(Some(8 * 1024 * 1024));
    render_mermaid(FLOWCHART, &first).expect("renders");
    let second = RenderOptions::default().timeout(Some(Duration::from_secs(1)));
    render_mermaid(FLOWCHART, &second).expect("renders");
    assert_eq!(
        render_cache_len(),
        1,
        "the budget is admission control, not part of the rendered result"
    );
    clear_render_cache();
}

#[test]
fn a_cancelled_operation_stops_with_a_stable_variant() {
    // Two renders started, one abandoned: the abandoned one must stop instead of finishing and
    // its error must be recognizable without matching prose.
    let source = "flowchart LR\n  A --> B\n  B --> C";
    let control = merman_control();
    control.cancel();
    let err = render_mermaid_uncached_controlled(source, &RenderOptions::default(), &control)
        .expect_err("a cancelled operation does not render");
    assert_eq!(err, RenderError::Cancelled);
}

#[test]
fn a_zero_deadline_times_the_render_out() {
    let _guard = cache_lock();
    clear_render_cache();
    let options = RenderOptions::default().timeout(Some(Duration::ZERO));
    let err = render_mermaid_uncached(FLOWCHART, &options).expect_err("zero deadline times out");
    assert_eq!(err, RenderError::Timeout);
    clear_render_cache();
}

#[test]
fn a_render_inside_its_deadline_keeps_working() {
    let _guard = cache_lock();
    clear_render_cache();
    let options = RenderOptions::default().timeout(Some(Duration::from_secs(30)));
    let rendered = render_mermaid(FLOWCHART, &options).expect("renders inside the deadline");
    assert!(rendered.svg.starts_with("<svg"));
    clear_render_cache();
}

/// The same `OperationControl` the crate uses, reached through the public dependency so a
/// caller can cancel a render from another thread.
fn merman_control() -> OperationControl {
    OperationControl::new()
}

/// A model can emit a healthy-looking fence whose result is thousands of boxes. The node
/// ceiling is what stops it before the host lays out and caches the drawing.
#[test]
fn the_node_ceiling_refuses_a_diagram_with_too_many_nodes() {
    let _guard = cache_lock();
    clear_render_cache();
    let source = "flowchart LR\n  A --> B --> C";
    let rendered = render_mermaid(source, &RenderOptions::default()).expect("three nodes fit");
    assert!(rendered.svg.contains("class=\"node"));
    let strict = RenderOptions::default().max_nodes(Some(2));
    assert!(matches!(
        nsh_mermaid::cached_mermaid(source, &strict),
        Err(RenderError::TooLarge(_))
    ));
    assert!(matches!(
        render_mermaid(source, &strict),
        Err(RenderError::TooLarge(_))
    ));
    for limit in [3, 4] {
        let options = RenderOptions::default().max_nodes(Some(limit));
        assert_eq!(render_mermaid(source, &options).unwrap().svg, rendered.svg);
    }
    clear_render_cache();
    let err = render_mermaid_uncached(source, &strict).expect_err("three nodes exceed two");
    match &err {
        RenderError::TooLarge(message) => {
            assert!(message.contains("nodes"), "{message}");
            assert!(message.contains("2-node budget"), "{message}");
        }
        other => panic!("expected a node budget error, got {other:?}"),
    }
    assert_eq!(
        render_cache_len(),
        0,
        "a refused diagram must not reach the cache"
    );
    clear_render_cache();
}

/// The canvas ceiling is `width * height` of the result, and a cached diagram does not get to
/// skip it: the host still has to draw whatever the cache hands back.
#[test]
fn the_canvas_ceiling_applies_to_fresh_renders_and_cache_hits() {
    let _guard = cache_lock();
    clear_render_cache();
    let rendered = render_mermaid(FLOWCHART, &RenderOptions::default()).expect("renders");
    let pixels = (rendered.width.ceil() as u64) * (rendered.height.ceil() as u64);
    assert!(pixels > 1_000, "the fixture is a real canvas, got {pixels}");

    // A cache hit is subject to the same canvas ceiling as a fresh render.
    let strict = RenderOptions::default().max_canvas_pixels(Some(pixels - 1));
    let err = render_mermaid(FLOWCHART, &strict).expect_err("the cached canvas is too large");
    assert!(matches!(err, RenderError::TooLarge(_)), "{err:?}");
    assert!(err.to_string().contains("canvas"), "{err}");

    // Exactly at the ceiling passes: it is a maximum, not a strict inequality.
    let exact = RenderOptions::default().max_canvas_pixels(Some(pixels));
    assert_eq!(
        render_mermaid(FLOWCHART, &exact).expect("renders").svg,
        rendered.svg
    );
    clear_render_cache();
}

/// "Render anyway" raises the budget; it does not remove it. Only the offline tier is
/// unbounded, and it is a separate, explicit choice.
#[test]
fn the_confirmed_budget_is_larger_but_still_bounded() {
    let source = "flowchart LR\n  A --> B --> C --> D";
    let confirmed = RenderOptions::default().limits(RenderLimits::confirmed());
    assert!(render_mermaid_uncached(source, &confirmed).is_ok());
    assert!(RenderLimits::confirmed().max_source_bytes.is_some());
    assert!(RenderLimits::confirmed().max_svg_bytes.is_some());
    assert!(RenderLimits::confirmed().max_nodes.is_some());
    assert!(RenderLimits::confirmed().max_canvas_pixels.is_some());
    assert!(RenderLimits::confirmed().timeout.is_some());

    // A user-confirmed budget still refuses what it always refused.
    let tiny = RenderOptions::default()
        .limits(RenderLimits::confirmed())
        .max_nodes(Some(1));
    assert!(matches!(
        render_mermaid_uncached(source, &tiny),
        Err(RenderError::TooLarge(_))
    ));
}
