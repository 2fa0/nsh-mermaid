//! The view on a real engine, without a window.
//!
//! Rendering moved off the reactive thread, so the interesting behaviour is no longer "the
//! diagram is there when the update returns": it is that a miss lands eventually, that the
//! frame in between shows the right thing, and that the newest text wins. These tests drive an
//! actual app through `nsh-testing`'s headless engine instead of asserting on the pieces.

#![cfg(feature = "nsh")]

use std::time::Duration;

use nsh_core::prelude::*;
use nsh_mermaid::{
    MermaidTheme, MermaidView, MermaidViewProps, RenderOptions, clear_render_cache,
    render_mermaid_uncached,
};
use nsh_testing::{Headless, Screen};

/// Nothing is in the cache yet: the first frame of each of these is genuinely a miss.
const FIRST: &str = "flowchart LR\n  A[Input] --> B[Render] --> C[Done]";
const SECOND: &str = "flowchart TD\n  A[One] --> B[Two] --> C[Three] --> D[Four]";

const WAIT: Duration = Duration::from_secs(20);

/// A view whose text a press replaces, with the stream stats on so the test can tell a
/// diagram from a placeholder by reading text instead of pixels.
#[component]
fn Root() -> impl IntoElement {
    let code = signal(FIRST.to_string());
    view()
        .child(MermaidView::element(MermaidViewProps {
            code: code.into(),
            // Naming the preset removes the host's appearance from the comparison below.
            theme: MermaidTheme::TokyoNightLight.as_str().to_string().into(),
            show_stream_stats: true.into(),
            ..Default::default()
        }))
        .child(
            view()
                .child(text("Next"))
                .on_press(move || code.set(SECOND.to_string())),
        )
}

/// The painted size of the diagram, or `None` while there is no image to measure.
fn diagram_size(screen: &Screen) -> Option<(f32, f32)> {
    let layout = screen.layout("label:Mermaid diagram").ok().flatten()?;
    Some((layout.bounds.size.width.0, layout.bounds.size.height.0))
}

/// The size the same source lays out at with the view's own defaults, rendered outside the
/// cache so a hit cannot stand in for the answer.
fn natural_size(source: &str) -> (f32, f32) {
    let options = RenderOptions::with_theme(MermaidTheme::TokyoNightLight).transparent(true);
    let diagram = render_mermaid_uncached(source, &options).expect("the sample renders");
    (diagram.width(), diagram.height())
}

/// Sizes come from the SVG's own `viewBox`, so they compare exactly but for float noise.
fn assert_size(actual: (f32, f32), expected: (f32, f32)) {
    let same = (actual.0 - expected.0).abs() < 0.5 && (actual.1 - expected.1).abs() < 0.5;
    assert!(same, "painted {actual:?}, expected {expected:?}");
}

static CACHE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn a_diagram_that_is_not_cached_arrives_after_the_frame_that_asked_for_it() {
    let _guard = CACHE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    clear_render_cache();
    let config = nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<Root>());
    let mut app = Headless::start(config).expect("the app starts");
    app.first_render().expect("the first frame mounts");

    // The first frame has no diagram to show: the render is running elsewhere. The view must
    // say so rather than pretend.
    app.wait_for_within("text:/stream: 1 commits · (placeholder|diagram)/", WAIT)
        .expect("the caption reports a state");

    // A background render commits on its own, without another prop update.
    app.wait_until("the diagram drawn in the background", WAIT, |screen| {
        diagram_size(screen).is_some()
    })
    .expect("the background render commits its diagram");

    let painted = diagram_size(app.screen()).expect("a diagram is on screen");
    assert_size(painted, natural_size(FIRST));

    // The caption counts commits, so it proves which commit the diagram belongs to.
    app.wait_for_within("text:/stream: 1 commits · diagram/", WAIT)
        .expect("the first commit shows a diagram");
    clear_render_cache();
}

#[test]
fn new_text_replaces_the_diagram_and_the_new_one_wins() {
    let _guard = CACHE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    clear_render_cache();
    let config = nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<Root>());
    let mut app = Headless::start(config).expect("the app starts");
    app.first_render().expect("the first frame mounts");
    app.wait_until("the first diagram", WAIT, |screen| {
        diagram_size(screen).is_some()
    })
    .expect("the first diagram renders");
    let first = diagram_size(app.screen()).expect("a diagram is on screen");

    app.press("Next").expect("the press lands");
    let expected = natural_size(SECOND);
    assert_ne!(first, expected, "the two samples differ in size");
    app.wait_until("the second diagram", WAIT, |screen| {
        diagram_size(screen).is_some_and(|size| {
            (size.0 - expected.0).abs() < 0.5 && (size.1 - expected.1).abs() < 0.5
        })
    })
    .expect("the second source renders into its own diagram");

    // The second commit is the one on screen: 1 commit for the mounted text, 1 for the press.
    app.wait_for_within("text:/stream: 2 commits · diagram/", WAIT)
        .expect("the second commit shows its own diagram");
    clear_render_cache();
}

#[test]
fn a_source_that_does_not_parse_reports_where_it_broke() {
    let _guard = CACHE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    clear_render_cache();
    let config = nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<Broken>());
    let mut app = Headless::start(config).expect("the app starts");
    app.first_render().expect("the first frame mounts");
    app.wait_until("the error card", WAIT, |screen| {
        screen
            .texts()
            .iter()
            .any(|text| text.contains("Mermaid render error"))
    })
    .expect("a failed render says so");

    // The default card is the diagnostic, not just the display string: the parser's position
    // and its hint are what makes an error actionable without opening the source.
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|text| text.contains("(line 2, column 4)")),
        "the card carries the position: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text.contains("missing `]`")),
        "the card carries the parser's hint: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("placeholder")),
        "an error outside streaming is shown, not hidden behind a placeholder"
    );
    clear_render_cache();
}

/// A view whose source cannot parse.
#[component]
fn Broken() -> impl IntoElement {
    view().child(MermaidView::element(MermaidViewProps {
        code: "flowchart LR\n  A[unclosed".to_string().into(),
        ..Default::default()
    }))
}

#[component]
fn StreamingRoot() -> impl IntoElement {
    let code = signal(FIRST.to_owned());
    let block = signal(Some("A".to_owned()));
    let streaming = signal(false);
    view()
        .child(MermaidView::element(MermaidViewProps {
            code: code.into(),
            stream_id: block.into(),
            streaming: streaming.into(),
            debounce_ms: Some(10_000u32).into(),
            show_stream_stats: true.into(),
            theme: MermaidTheme::TokyoNightLight.as_str().to_string().into(),
            ..Default::default()
        }))
        .child(
            view()
                .child(text("Start"))
                .on_press(move || streaming.set(true)),
        )
        .child(
            view()
                .child(text("Edit A"))
                .on_press(move || code.set(SECOND.to_owned())),
        )
        .child(
            view()
                .child(text("Switch"))
                .on_press(move || block.set(Some("B".to_owned()))),
        )
        .child(
            view()
                .child(text("Edit B"))
                .on_press(move || code.set(FIRST.to_owned())),
        )
        .child(
            view()
                .child(text("Finish"))
                .on_press(move || streaming.set(false)),
        )
}

#[test]
fn switching_blocks_discards_pending_text_and_finishing_flushes_the_new_block() {
    let _guard = CACHE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let config = nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<StreamingRoot>());
    let mut app = Headless::start(config).expect("the app starts");
    app.first_render().expect("the first frame mounts");
    app.wait_for_within("text:/stream: 1 commits · diagram/", WAIT)
        .unwrap();
    for action in ["Start", "Edit A", "Switch"] {
        app.press(action).unwrap();
    }
    app.wait_for_within("text:/stream: 1 commits · placeholder/", WAIT)
        .unwrap();
    assert!(diagram_size(app.screen()).is_none());
    app.press("Edit B").unwrap();
    app.press("Finish").unwrap();
    app.wait_for_within("text:/stream: 2 commits · diagram/", WAIT)
        .unwrap();
    assert_size(diagram_size(app.screen()).unwrap(), natural_size(FIRST));
}

#[component]
fn ResizeRoot() -> impl IntoElement {
    let max_width = signal(Some(240.0f32));
    let label = signal(Some("diagram-0".to_string()));
    let step = signal(0u32);
    view()
        .child(MermaidView::element(MermaidViewProps {
            code: FIRST.to_string().into(),
            theme: MermaidTheme::TokyoNightLight.as_str().to_string().into(),
            fit: Some("contain".to_string()).into(),
            max_width: max_width.into(),
            label: label.into(),
            show_stream_stats: true.into(),
            ..Default::default()
        }))
        .child(view().child(text("Resize100")).on_press(move || {
            for i in 1..=100u32 {
                max_width.set(Some(100.0 + i as f32));
                label.set(Some(format!("diagram-{i}")));
            }
            step.set(100);
        }))
        .child(dynamic(move || {
            text(format!("step:{}", step.get())).into_element()
        }))
}

#[test]
fn repeated_size_and_label_updates_keep_single_commit_and_update_layout() {
    let _guard = CACHE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    clear_render_cache();
    let config = nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<ResizeRoot>());
    let mut app = Headless::start(config).expect("the app starts");
    app.first_render().expect("the first frame mounts");
    app.wait_for_within("text:/stream: 1 commits · diagram/", WAIT)
        .expect("initial diagram renders");

    let (nat_w, nat_h) = natural_size(FIRST);
    let expected_initial_w = nat_w.min(240.0);
    app.wait_until("initial contain layout", WAIT, |screen| {
        screen
            .layout("label:diagram-0")
            .ok()
            .flatten()
            .is_some_and(|l| (l.bounds.size.width.0 - expected_initial_w).abs() < 0.5)
    })
    .expect("initial contain width is applied");

    app.press("Resize100").expect("resize trigger lands");
    app.wait_for_within("text:step:100", WAIT)
        .expect("100 updates settle");

    let expected_final_w = nat_w.min(200.0);
    let expected_final_h = nat_h * (expected_final_w / nat_w);
    app.wait_until("final contain layout and label", WAIT, |screen| {
        screen
            .layout("label:diagram-100")
            .ok()
            .flatten()
            .is_some_and(|l| {
                (l.bounds.size.width.0 - expected_final_w).abs() < 0.5
                    && (l.bounds.size.height.0 - expected_final_h).abs() < 0.5
            })
    })
    .expect("final layout and accessible label reflect the 100th update");

    app.wait_for_within("text:/stream: 1 commits · diagram/", WAIT)
        .expect("layout and label updates never trigger extra render commits");
    clear_render_cache();
}

#[component]
fn SingleLineRoot() -> impl IntoElement {
    let block = signal(Some("msg:anchor:".to_owned()));
    let version = signal(None::<u64>);
    let streaming = signal(true);
    view()
        .child(MermaidView::element(MermaidViewProps {
            code: "graph LR; A-->B".to_owned().into(),
            stream_id: block.into(),
            stream_version: version.into(),
            streaming: streaming.into(),
            debounce_ms: Some(0).into(),
            show_stream_stats: true.into(),
            ..Default::default()
        }))
        .child(view().child(text("Close fence")).on_press(move || {
            block.set(Some("msg:anchor:1hrm1jd".to_owned()));
            version.set(Some(42));
            streaming.set(false);
        }))
}

#[test]
fn closing_a_single_line_fence_keeps_its_unchanged_diagram() {
    let _guard = CACHE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    let config = nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<SingleLineRoot>());
    let mut app = Headless::start(config).unwrap();
    app.first_render().unwrap();
    app.wait_until("draft", WAIT, |screen| diagram_size(screen).is_some())
        .unwrap();
    app.press("Close fence").unwrap();
    app.wait_until("closed", WAIT, |screen| diagram_size(screen).is_some())
        .unwrap();
}
