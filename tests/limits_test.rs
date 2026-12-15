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

    // Unlimited renders the same source: the ceiling is the only reason it failed.
    let rendered = render_mermaid(
        FLOWCHART,
        &RenderOptions::default().limits(RenderLimits::unlimited()),
    )
    .expect("unlimited renders");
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
