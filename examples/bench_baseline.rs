//! Standalone release performance & allocation baseline runner for `nsh-mermaid`.
//!
//! Links a counting `#[global_allocator]` only into this binary so the library's public API
//! stays untouched. Timing (`--mode time`) and allocation counting (`--mode alloc`) are run
//! separately; peak RSS (`--mode rss --scenario <name>`) should be invoked per scenario in a
//! fresh process via `/usr/bin/time -l` (macOS) or `/usr/bin/time -v` (Linux).
//!
//! # Examples
//!
//! ```sh
//! cargo run --release --example bench_baseline -- --mode time
//! cargo run --release --example bench_baseline -- --mode alloc
//! cargo run --release --features png --example bench_baseline -- --mode time --scenario png_first_init
//! /usr/bin/time -l target/release/examples/bench_baseline --mode rss --scenario flow200_resolved_uncached
//! ```

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use nsh_mermaid::ascii::{AsciiCanvas, AsciiTheme, CharRole, ColorMode};
use nsh_mermaid::svg::{SvgStyleOptions, apply_css_vars, apply_svg_styles, encode_svg_data_uri};
use nsh_mermaid::{
    AsciiRenderOptions, DisplayBounds, MermaidTheme, RenderLimits, RenderOptions, SvgColorMode,
    clear_render_cache, display_size, render_mermaid, render_mermaid_ascii, render_mermaid_shared,
    render_mermaid_uncached,
};

struct CountingAlloc;

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);
static REALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static REALLOC_NEW_BYTES: AtomicUsize = AtomicUsize::new(0);
static REALLOC_GROWN_BYTES: AtomicUsize = AtomicUsize::new(0);
static DEALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            REALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            REALLOC_NEW_BYTES.fetch_add(new_size, Ordering::Relaxed);
            REALLOC_GROWN_BYTES
                .fetch_add(new_size.saturating_sub(layout.size()), Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNTING.load(Ordering::Relaxed) {
            DEALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct AllocSnapshot {
    alloc_count: usize,
    alloc_bytes: usize,
    realloc_count: usize,
    realloc_new_bytes: usize,
    realloc_grown_bytes: usize,
    dealloc_count: usize,
}

impl AllocSnapshot {
    fn gross_bytes(self) -> usize {
        self.alloc_bytes + self.realloc_new_bytes
    }

    fn net_growth_bytes(self) -> usize {
        self.alloc_bytes + self.realloc_grown_bytes
    }
}

fn reset_alloc_counters() {
    ALLOC_COUNT.store(0, Ordering::SeqCst);
    ALLOC_BYTES.store(0, Ordering::SeqCst);
    REALLOC_COUNT.store(0, Ordering::SeqCst);
    REALLOC_NEW_BYTES.store(0, Ordering::SeqCst);
    REALLOC_GROWN_BYTES.store(0, Ordering::SeqCst);
    DEALLOC_COUNT.store(0, Ordering::SeqCst);
}

fn read_alloc_counters() -> AllocSnapshot {
    AllocSnapshot {
        alloc_count: ALLOC_COUNT.load(Ordering::SeqCst),
        alloc_bytes: ALLOC_BYTES.load(Ordering::SeqCst),
        realloc_count: REALLOC_COUNT.load(Ordering::SeqCst),
        realloc_new_bytes: REALLOC_NEW_BYTES.load(Ordering::SeqCst),
        realloc_grown_bytes: REALLOC_GROWN_BYTES.load(Ordering::SeqCst),
        dealloc_count: DEALLOC_COUNT.load(Ordering::SeqCst),
    }
}

fn measure_alloc<F: FnMut() -> usize>(mut f: F) -> (usize, AllocSnapshot) {
    reset_alloc_counters();
    COUNTING.store(true, Ordering::SeqCst);
    let out_bytes = black_box(f());
    COUNTING.store(false, Ordering::SeqCst);
    let snap = read_alloc_counters();
    (out_bytes, snap)
}

fn measure_time<F: FnMut() -> usize>(warmup: usize, iters: usize, mut f: F) -> (usize, Duration) {
    for _ in 0..warmup {
        black_box(f());
    }
    let mut samples = Vec::with_capacity(iters.max(1));
    let mut last_bytes = 0;
    for _ in 0..iters.max(1) {
        let start = Instant::now();
        last_bytes = black_box(f());
        samples.push(start.elapsed());
    }
    samples.sort();
    let median = samples[samples.len() / 2];
    (last_bytes, median)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Time,
    Alloc,
    Rss,
}

fn chain_flowchart(nodes: usize) -> String {
    let mut s = String::with_capacity(nodes * 24);
    s.push_str("flowchart LR\n");
    for i in 0..nodes.saturating_sub(1) {
        use std::fmt::Write;
        let _ = writeln!(s, "  N{i}[Step {i}] --> N{}[Step {}]", i + 1, i + 1);
    }
    s
}

fn native_xychart_source() -> String {
    [
        "xychart-beta",
        "  title \"Monthly Throughput\"",
        "  x-axis [Jan, Feb, Mar, Apr, May, Jun, Jul, Aug, Sep, Oct, Nov, Dec]",
        "  y-axis \"Requests (k)\" 0 --> 120",
        "  bar [22, 34, 48, 61, 55, 79, 92, 88, 74, 96, 108, 114]",
        "  line [18, 29, 44, 52, 60, 71, 84, 82, 77, 91, 102, 110]",
    ]
    .join("\n")
}

fn oversized_source() -> String {
    let mut s = String::from("flowchart LR\n");
    let mut i = 0usize;
    while s.len() <= 132 * 1024 {
        use std::fmt::Write;
        let _ = writeln!(
            s,
            "  A{i}[Node payload {i}] --> A{}[Next payload {}]",
            i + 1,
            i + 1
        );
        i += 1;
    }
    s
}

fn syntax_error_source() -> &'static str {
    "flowchart LR\n  A --> --> B\n  C --->"
}

fn cjk_flowchart_source() -> &'static str {
    "flowchart LR\n  A[输入源码] --> B[布局引擎] --> C[终端画布]"
}

fn base_options(color_mode: SvgColorMode) -> RenderOptions {
    RenderOptions::with_theme(MermaidTheme::TokyoNight)
        .font("Inter, sans-serif")
        .color_mode(color_mode)
        .limits(RenderLimits::default())
}

fn build_cjk_color_canvas() -> AsciiCanvas {
    let mut canvas = AsciiCanvas::new(160, 60);
    let palette = [
        "#7aa2f7", "#bb9af7", "#7dcfff", "#9ece6a", "#e0af68", "#f7768e",
    ];
    for y in 0..60 {
        let hex = palette[y % palette.len()];
        canvas.write_text(
            2,
            y,
            "中文宽字符 e\u{0301} \u{2615}\u{FE0F} 指标",
            CharRole::Text,
        );
        for x in 40..120 {
            canvas.set_colored(x, y, '█', CharRole::Line, Some(hex));
        }
    }
    canvas
}

fn feature_list() -> &'static str {
    match (
        cfg!(feature = "fast"),
        cfg!(feature = "nsh"),
        cfg!(feature = "cli"),
        cfg!(feature = "png"),
    ) {
        (true, true, true, true) => "fast,nsh,cli,png",
        (true, true, false, false) => "fast,nsh",
        (true, false, true, true) => "fast,cli,png",
        (true, false, false, true) => "fast,png",
        (true, true, false, true) => "fast,nsh,png",
        (false, false, false, false) => "none",
        _ => "custom",
    }
}

fn main() {
    let mut mode = Mode::Time;
    let mut scenario_filter = String::from("all");
    let mut warmup: usize = 2;
    let mut iters: usize = 7;
    let mut dump_dir: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mode" => {
                mode = match args.next().as_deref() {
                    Some("time") => Mode::Time,
                    Some("alloc") => Mode::Alloc,
                    Some("rss") => Mode::Rss,
                    other => {
                        eprintln!("unknown --mode: {other:?} (expected time|alloc|rss)");
                        std::process::exit(2);
                    }
                };
            }
            "--scenario" => {
                scenario_filter = args.next().unwrap_or_else(|| "all".to_string());
            }
            "--warmup" => {
                warmup = args.next().and_then(|v| v.parse().ok()).unwrap_or(2);
            }
            "--iters" => {
                iters = args.next().and_then(|v| v.parse().ok()).unwrap_or(7);
            }
            "--dump-dir" => {
                dump_dir = args.next().map(PathBuf::from);
            }
            _ => {
                eprintln!("unknown argument: {arg}");
                std::process::exit(2);
            }
        }
    }

    if let Some(dir) = &dump_dir {
        std::fs::create_dir_all(dir).expect("create dump dir");
    }

    // Pre-generate all inputs before any measurement or allocation counting.
    let flow2 = chain_flowchart(2);
    let flow200 = chain_flowchart(200);
    let xychart = native_xychart_source();
    let oversized = oversized_source();
    let syntax_err = syntax_error_source();
    let cjk_flow = cjk_flowchart_source();

    let opts_resolved = base_options(SvgColorMode::Resolved);
    let opts_css_vars = base_options(SvgColorMode::CssVars);
    let palette = opts_resolved
        .resolved_palette()
        .expect("TokyoNight palette");
    let style_opts = SvgStyleOptions::default()
        .stroke_width(2.0)
        .border_radius(6.0)
        .font_size(14.0)
        .custom_css(".node rect { opacity: 0.95; }");

    let ascii_opts = AsciiRenderOptions::default()
        .with_mermaid_theme(MermaidTheme::TokyoNight)
        .color_mode(ColorMode::TrueColor);
    let ascii_theme = AsciiTheme::default();

    println!("# nsh-mermaid baseline");
    println!(
        "# mode={mode:?} features={} warmup={warmup} iters={iters} realloc_accounting=gross(alloc+realloc_new)|net(alloc+realloc_growth)",
        feature_list()
    );
    match mode {
        Mode::Time => println!("scenario\toutput_bytes\tmedian_us"),
        Mode::Alloc => println!(
            "scenario\toutput_bytes\talloc_ops\trealloc_ops\tdealloc_ops\tgross_bytes\tnet_growth_bytes"
        ),
        Mode::Rss => println!("scenario\toutput_bytes\trss_note"),
    }

    let want = |name: &str| scenario_filter == "all" || scenario_filter == name;

    let run = |name: &str, mut f: Box<dyn FnMut() -> usize>| match mode {
        Mode::Time => {
            let (out_bytes, median) = measure_time(warmup, iters, || f());
            println!("{name}\t{out_bytes}\t{}", median.as_micros());
        }
        Mode::Alloc => {
            // One warmup outside counting so OnceLock / renderer init isn't mixed into steady-state.
            black_box(f());
            let (out_bytes, snap) = measure_alloc(|| f());
            println!(
                "{name}\t{out_bytes}\t{}\t{}\t{}\t{}\t{}",
                snap.alloc_count,
                snap.realloc_count,
                snap.dealloc_count,
                snap.gross_bytes(),
                snap.net_growth_bytes()
            );
        }
        Mode::Rss => {
            let out_bytes = black_box(f());
            println!("{name}\t{out_bytes}\tmeasure_with_/usr/bin/time_-l");
        }
    };

    if want("flow2_resolved_uncached") {
        let src = flow2.clone();
        let opts = opts_resolved.clone();
        if let Some(dir) = &dump_dir {
            let d = render_mermaid_uncached(&src, &opts).expect("flow2 resolved");
            std::fs::write(dir.join("flow2_resolved.svg"), &d.svg()).unwrap();
        }
        run(
            "flow2_resolved_uncached",
            Box::new(move || {
                let d = render_mermaid_uncached(&src, &opts).expect("flow2 resolved");
                d.svg().len()
            }),
        );
    }

    if want("flow2_css_vars_uncached") {
        let src = flow2.clone();
        let opts = opts_css_vars.clone();
        if let Some(dir) = &dump_dir {
            let d = render_mermaid_uncached(&src, &opts).expect("flow2 css_vars");
            std::fs::write(dir.join("flow2_css_vars.svg"), &d.svg()).unwrap();
        }
        run(
            "flow2_css_vars_uncached",
            Box::new(move || {
                let d = render_mermaid_uncached(&src, &opts).expect("flow2 css_vars");
                d.svg().len()
            }),
        );
    }

    if want("flow200_resolved_uncached") {
        let src = flow200.clone();
        let opts = opts_resolved.clone();
        if let Some(dir) = &dump_dir {
            let d = render_mermaid_uncached(&src, &opts).expect("flow200 resolved");
            std::fs::write(dir.join("flow200_resolved.svg"), &d.svg()).unwrap();
        }
        run(
            "flow200_resolved_uncached",
            Box::new(move || {
                let d = render_mermaid_uncached(&src, &opts).expect("flow200 resolved");
                d.svg().len()
            }),
        );
    }

    if want("flow200_css_vars_uncached") {
        let src = flow200.clone();
        let opts = opts_css_vars.clone();
        if let Some(dir) = &dump_dir {
            let d = render_mermaid_uncached(&src, &opts).expect("flow200 css_vars");
            std::fs::write(dir.join("flow200_css_vars.svg"), &d.svg()).unwrap();
        }
        run(
            "flow200_css_vars_uncached",
            Box::new(move || {
                let d = render_mermaid_uncached(&src, &opts).expect("flow200 css_vars");
                d.svg().len()
            }),
        );
    }

    if want("flow200_hit_shared") {
        clear_render_cache();
        let _ = render_mermaid_shared(&flow200, &opts_resolved).expect("warm flow200");
        let src = flow200.clone();
        let opts = opts_resolved.clone();
        run(
            "flow200_hit_shared",
            Box::new(move || {
                let d = render_mermaid_shared(&src, &opts).expect("shared hit");
                d.svg().len()
            }),
        );
    }

    if want("flow200_hit_owned") {
        clear_render_cache();
        let _ = render_mermaid_shared(&flow200, &opts_resolved).expect("warm flow200");
        let src = flow200.clone();
        let opts = opts_resolved.clone();
        run(
            "flow200_hit_owned",
            Box::new(move || {
                let d = render_mermaid(&src, &opts).expect("owned hit");
                d.svg().len()
            }),
        );
    }

    if want("flow200_uri_encode") {
        let pre = render_mermaid_uncached(&flow200, &opts_resolved).expect("pre flow200");
        let svg = pre.svg_shared();
        run(
            "flow200_uri_encode",
            Box::new(move || encode_svg_data_uri(&svg).len()),
        );
    }

    if want("flow200_css_vars_pass") {
        let pre = render_mermaid_uncached(&flow200, &opts_resolved).expect("pre flow200");
        let svg = pre.svg_shared();
        let pal = palette.clone();
        run(
            "flow200_css_vars_pass",
            Box::new(move || apply_css_vars(&svg, &pal).len()),
        );
    }

    if want("flow200_style_pass") {
        let pre = render_mermaid_uncached(&flow200, &opts_resolved).expect("pre flow200");
        let svg = pre.svg_shared();
        let st = style_opts.clone();
        run(
            "flow200_style_pass",
            Box::new(move || apply_svg_styles(&svg, &st).len()),
        );
    }

    if want("flow200_resize_only") {
        let pre = render_mermaid_uncached(&flow200, &opts_resolved).expect("pre flow200");
        let (w, h) = (pre.width(), pre.height());
        run(
            "flow200_resize_only",
            Box::new(move || {
                let mut acc = 0usize;
                for i in 0..100 {
                    let bounds = DisplayBounds {
                        max_width: Some(320.0 + (i as f32) * 8.0),
                        max_height: Some(240.0 + (i as f32) * 4.0),
                        fit_contain: true,
                        ..DisplayBounds::default()
                    };
                    let (dw, dh) = display_size(w, h, &bounds).expect("valid display size");
                    acc = acc.wrapping_add((dw + dh) as usize);
                }
                acc
            }),
        );
    }

    if want("xychart_native_uncached") {
        let src = xychart.clone();
        let opts = opts_resolved.clone();
        if let Some(dir) = &dump_dir {
            let d = render_mermaid_uncached(&src, &opts).expect("xychart");
            std::fs::write(dir.join("xychart_native.svg"), &d.svg()).unwrap();
        }
        run(
            "xychart_native_uncached",
            Box::new(move || {
                let d = render_mermaid_uncached(&src, &opts).expect("xychart");
                d.svg().len()
            }),
        );
    }

    if want("oversized_source") {
        let src = oversized.clone();
        let opts = opts_resolved.clone();
        run(
            "oversized_source",
            Box::new(move || {
                let err = render_mermaid_uncached(&src, &opts).expect_err("must reject");
                err.to_string().len()
            }),
        );
    }

    if want("syntax_error") {
        let opts = opts_resolved.clone();
        run(
            "syntax_error",
            Box::new(move || {
                let err = render_mermaid_uncached(syntax_err, &opts).expect_err("syntax err");
                err.to_string().len()
            }),
        );
    }

    if want("ascii_blank_canvas") {
        let theme = ascii_theme.clone();
        run(
            "ascii_blank_canvas",
            Box::new(move || {
                let canvas = AsciiCanvas::new(1000, 1000);
                canvas.render_to_string(&theme, ColorMode::None).len()
            }),
        );
    }

    if want("ascii_cjk_color") {
        let theme = ascii_theme.clone();
        if let Some(dir) = &dump_dir {
            let out = build_cjk_color_canvas().render_to_string(&theme, ColorMode::TrueColor);
            std::fs::write(dir.join("ascii_cjk_color.txt"), &out).unwrap();
        }
        run(
            "ascii_cjk_color",
            Box::new(move || {
                let canvas = build_cjk_color_canvas();
                canvas.render_to_string(&theme, ColorMode::TrueColor).len()
            }),
        );
    }

    if want("ascii_flowchart") {
        let opts = ascii_opts.clone();
        if let Some(dir) = &dump_dir {
            let out = render_mermaid_ascii(cjk_flow, &opts).expect("ascii flowchart");
            std::fs::write(dir.join("ascii_flowchart.txt"), &out).unwrap();
        }
        run(
            "ascii_flowchart",
            Box::new(move || render_mermaid_ascii(cjk_flow, &opts).expect("ascii").len()),
        );
    }

    #[cfg(feature = "png")]
    {
        if want("png_first_init") {
            let pre = render_mermaid_uncached(&flow2, &opts_resolved).expect("pre flow2");
            let opts = nsh_mermaid::PngOptions::default();
            match mode {
                Mode::Time => {
                    let start = Instant::now();
                    let bytes = black_box(pre.to_png_with(1.0, &opts).expect("png first init"));
                    println!(
                        "png_first_init\t{}\t{}",
                        bytes.len(),
                        start.elapsed().as_micros()
                    );
                }
                Mode::Alloc => {
                    let (out_bytes, snap) =
                        measure_alloc(|| pre.to_png_with(1.0, &opts).expect("png first").len());
                    println!(
                        "png_first_init\t{out_bytes}\t{}\t{}\t{}\t{}\t{}",
                        snap.alloc_count,
                        snap.realloc_count,
                        snap.dealloc_count,
                        snap.gross_bytes(),
                        snap.net_growth_bytes()
                    );
                }
                Mode::Rss => {
                    let bytes = black_box(pre.to_png_with(1.0, &opts).expect("png first"));
                    println!(
                        "png_first_init\t{}\tmeasure_with_/usr/bin/time_-l",
                        bytes.len()
                    );
                }
            }
        }

        if want("png_export_steady") {
            let pre = render_mermaid_uncached(&flow2, &opts_resolved).expect("pre flow2");
            let opts = nsh_mermaid::PngOptions::default();
            // Warm font DB before steady-state measurement.
            let _ = pre.to_png_with(1.0, &opts).expect("warm font db");
            run(
                "png_export_steady",
                Box::new(move || pre.to_png_with(1.0, &opts).expect("png steady").len()),
            );
        }
    }
}
