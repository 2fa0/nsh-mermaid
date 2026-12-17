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
    assert!(rendered.svg().starts_with("<svg"));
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

    let strict = RenderOptions::default().max_svg_bytes(Some(rendered.svg().len() - 1));
    let err = render_mermaid(FLOWCHART, &strict).expect_err("the cached SVG is too large");
    assert!(matches!(err, RenderError::OutputTooLarge { .. }));
    assert!(too_large_message(&err).contains("rendered SVG"));

    // Exactly at the ceiling passes: the limit is a maximum, not a strict inequality.
    let exact = RenderOptions::default().max_svg_bytes(Some(rendered.svg().len()));
    assert_eq!(
        render_mermaid(FLOWCHART, &exact).expect("renders").svg(),
        rendered.svg()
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
    assert!(rendered.svg().starts_with("<svg"));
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
    assert!(rendered.svg().contains("class=\"node"));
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
        assert_eq!(
            render_mermaid(source, &options).unwrap().svg(),
            rendered.svg()
        );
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
    let pixels = (rendered.width().ceil() as u64) * (rendered.height().ceil() as u64);
    assert!(pixels > 1_000, "the fixture is a real canvas, got {pixels}");

    // A cache hit is subject to the same canvas ceiling as a fresh render.
    let strict = RenderOptions::default().max_canvas_pixels(Some(pixels - 1));
    let err = render_mermaid(FLOWCHART, &strict).expect_err("the cached canvas is too large");
    assert!(matches!(err, RenderError::TooLarge(_)), "{err:?}");
    assert!(err.to_string().contains("canvas"), "{err}");

    // Exactly at the ceiling passes: it is a maximum, not a strict inequality.
    let exact = RenderOptions::default().max_canvas_pixels(Some(pixels));
    assert_eq!(
        render_mermaid(FLOWCHART, &exact).expect("renders").svg(),
        rendered.svg()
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

#[test]
fn edge_group_expansion_counts_against_max_edges_independently_of_nodes() {
    let source = "flowchart LR\n  A & B --> C & D";
    let reject = RenderOptions::default()
        .max_nodes(Some(100))
        .max_edges(Some(3));
    assert!(matches!(
        render_mermaid_uncached(source, &reject),
        Err(RenderError::TooLarge(_))
    ));

    let admit = RenderOptions::default()
        .max_nodes(Some(100))
        .max_edges(Some(4));
    let rendered = render_mermaid_uncached(source, &admit).expect("4 expanded edges fit");
    assert!(rendered.svg().starts_with("<svg"));
}

#[test]
fn zero_edge_budget_allows_edgeless_node_and_rejects_one_edge() {
    let opts = RenderOptions::default().max_edges(Some(0));
    let single = render_mermaid_uncached("flowchart LR\n  A[Only]", &opts)
        .expect("single node without edges passes with max_edges=0");
    assert!(single.svg().starts_with("<svg"));

    let err = render_mermaid_uncached("flowchart LR\n  A --> B", &opts)
        .expect_err("one edge exceeds max_edges=0");
    assert!(matches!(err, RenderError::TooLarge(_)), "got {err:?}");
}

#[test]
fn edge_budget_boundary_exact_minus_one_equal_and_plus_one() {
    fn multi_edge_flowchart(edges: usize) -> String {
        let mut s = String::from("flowchart LR\n");
        for _ in 0..edges {
            s.push_str("  A --> B\n");
        }
        s
    }

    for (edges, should_pass) in [(9, true), (10, true), (11, false)] {
        let opts = RenderOptions::default().max_edges(Some(10));
        let res = render_mermaid_uncached(&multi_edge_flowchart(edges), &opts);
        if should_pass {
            assert!(res.is_ok(), "edges={edges} should pass max_edges=10");
        } else {
            assert!(
                matches!(res, Err(RenderError::TooLarge(_))),
                "edges={edges} should fail max_edges=10, got {res:?}"
            );
        }
    }

    // Default tier (1,000) vs Confirmed tier (4,000) via edge-group expansion
    let left_10 = (0..10)
        .map(|i| format!("L{i}"))
        .collect::<Vec<_>>()
        .join(" & ");
    let right_100 = (0..100)
        .map(|i| format!("R{i}"))
        .collect::<Vec<_>>()
        .join(" & ");
    let over_default = format!("flowchart LR\n  {left_10} --> {right_100}\n  L0 --> R0\n");

    let err = render_mermaid_uncached(&over_default, &RenderOptions::default())
        .expect_err("1001 edges exceed Default 1000");
    assert!(matches!(err, RenderError::TooLarge(_)), "got {err:?}");

    let left_40 = (0..40)
        .map(|i| format!("L{i}"))
        .collect::<Vec<_>>()
        .join(" & ");
    let over_confirmed = format!("flowchart LR\n  {left_40} --> {right_100}\n  L0 --> R0\n");
    let err = render_mermaid_uncached(
        &over_confirmed,
        &RenderOptions::default().limits(RenderLimits::confirmed()),
    )
    .expect_err("4001 edges exceed Confirmed 4000");
    assert!(matches!(err, RenderError::TooLarge(_)), "got {err:?}");
}

#[test]
fn six_hundred_node_chain_is_not_blocked_by_merman_old_500_edge_default() {
    let mut source = String::from("flowchart LR\n");
    for i in 0..599 {
        use std::fmt::Write;
        let _ = writeln!(source, "  N{i} --> N{}", i + 1);
    }

    for limits in [RenderLimits::confirmed(), RenderLimits::offline()] {
        let opts = RenderOptions::default().limits(limits);
        match render_mermaid_uncached(&source, &opts) {
            Ok(d) => assert!(d.svg().starts_with("<svg")),
            Err(RenderError::TooLarge(msg)) => {
                assert!(
                    !msg.contains("edge limit") && !msg.contains("maxEdges"),
                    "599 edges must not hit Merman's old 500-edge default: {msg}"
                );
            }
            Err(RenderError::Timeout | RenderError::OutputTooLarge { .. }) => {}
            Err(other) => panic!("unexpected error for 600-node chain: {other:?}"),
        }
    }
}

#[test]
fn cache_and_scheduler_do_not_bypass_strict_edge_budget() {
    let _guard = cache_lock();
    clear_render_cache();

    let source = "flowchart LR\n  A & B --> C & D";
    let loose = RenderOptions::default().max_edges(Some(10));
    let strict = RenderOptions::default().max_edges(Some(3));

    let rendered = render_mermaid(source, &loose).expect("loose budget renders");
    assert!(rendered.svg().starts_with("<svg"));

    assert!(
        nsh_mermaid::cached_mermaid(source, &strict)
            .expect("cache lookup ok")
            .is_none(),
        "strict max_edges must not reuse loose max_edges cache entry"
    );
    assert!(matches!(
        render_mermaid(source, &strict),
        Err(RenderError::TooLarge(_))
    ));

    let sched = nsh_mermaid::scheduler();
    let mut sub_strict = sched.schedule(source.to_string(), strict.clone(), false);
    let mut sub_loose = sched.schedule(source.to_string(), loose.clone(), false);

    let poll_sub = |sub: &mut nsh_mermaid::RenderSubscription| -> nsh_mermaid::ScheduledOutcome {
        use std::future::Future;
        use std::pin::Pin;
        use std::task::{Context, Poll, Waker};
        let mut cx = Context::from_waker(Waker::noop());
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            if let Poll::Ready(outcome) = Pin::new(&mut *sub).poll(&mut cx) {
                return outcome;
            }
            assert!(std::time::Instant::now() < deadline, "scheduler timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
    };

    let strict_out = poll_sub(&mut sub_strict);
    assert!(
        matches!(strict_out.result, Err(RenderError::TooLarge(_))),
        "strict scheduled request must fail TooLarge, got {:?}",
        strict_out.result
    );
    let loose_out = poll_sub(&mut sub_loose);
    let diagram = loose_out.result.expect("loose scheduled request succeeds");
    assert!(diagram.svg().starts_with("<svg"));

    clear_render_cache();
    assert!(matches!(
        render_mermaid(source, &strict),
        Err(RenderError::TooLarge(_))
    ));
    assert!(render_mermaid(source, &loose).is_ok());
    clear_render_cache();
}

#[test]
fn source_directive_cannot_raise_max_edges_and_syntax_error_mentioning_max_edges_is_not_too_large()
{
    let spoofed = "%%{init: {\"maxEdges\": 999999}}%%\nflowchart LR\n  A & B --> C & D";
    let strict = RenderOptions::default().max_edges(Some(3));
    let err = render_mermaid_uncached(spoofed, &strict)
        .expect_err("source directive must not override host maxEdges");
    assert!(matches!(err, RenderError::TooLarge(_)), "got {err:?}");

    let broken = "flowchart LR\n  A[maxEdges broken\n  B -->";
    let err = render_mermaid_uncached(broken, &RenderOptions::default())
        .expect_err("broken syntax must fail");
    assert!(
        matches!(err, RenderError::Engine(_)),
        "normal syntax error mentioning maxEdges must not be misclassified as TooLarge, got {err:?}"
    );
}

#[test]
fn decoded_edge_limit_takes_priority_over_initial_syntax_error() {
    let options = RenderOptions::default().max_edges(Some(1));
    let source = "flowchart LR\n A --&gt; B\n B --&gt; C";
    assert!(matches!(
        render_mermaid_uncached(source, &options),
        Err(RenderError::TooLarge(_))
    ));
}
