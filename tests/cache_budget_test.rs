//! The render cache is bounded by payload bytes as well as entries, and hands out shared
//! handles so a hit copies neither the SVG nor its base64 twin.

use std::sync::Arc;

use nsh_mermaid::{
    CACHE_MAX_BYTES, RenderOptions, clear_render_cache, render_cache_bytes, render_cache_len,
    render_mermaid, render_mermaid_shared,
};

const FLOWCHART: &str = "flowchart LR\n  A[输入] --> B[渲染] --> C[完成]";

/// The cache is process-global: these tests take turns instead of clearing each other.
fn lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[test]
fn a_render_is_counted_then_released_on_clear() {
    let _guard = lock();
    clear_render_cache();
    assert_eq!(render_cache_bytes(), 0);

    let rendered = render_mermaid(FLOWCHART, &RenderOptions::default()).expect("renders");
    assert_eq!(render_cache_len(), 1);
    assert_eq!(
        render_cache_bytes(),
        FLOWCHART.len() + rendered.svg.len() + rendered.data_uri.len(),
        "the estimate is the source plus both stored representations"
    );
    assert!(render_cache_bytes() <= CACHE_MAX_BYTES);

    clear_render_cache();
    assert_eq!(render_cache_bytes(), 0);
}

#[test]
fn two_identical_requests_share_one_allocation() {
    let _guard = lock();
    clear_render_cache();
    let options = RenderOptions::default();
    let first = render_mermaid_shared(FLOWCHART, &options).expect("renders");
    let second = render_mermaid_shared(FLOWCHART, &options).expect("hit");
    assert!(
        Arc::ptr_eq(&first, &second),
        "the second request reuses the cached diagram instead of copying it"
    );
    assert_eq!(render_cache_len(), 1);
    clear_render_cache();
}
