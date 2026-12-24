//! Mermaid diagrams rendered in pure Rust: SVG, PNG and terminal text, with no WebView,
//! no Node.js and no browser. NSH components are included but optional.
//!
//! # Render SVG
//!
//! ```
//! use nsh_mermaid::{RenderOptions, render_mermaid};
//!
//! let diagram = render_mermaid(
//!     "flowchart LR\n  A[输入] --> B[渲染] --> C[完成]",
//!     &RenderOptions::default(),
//! )?;
//! assert!(diagram.svg().starts_with("<svg"));
//! assert!(diagram.to_data_uri().starts_with("data:image/svg+xml;base64,"));
//! assert!(diagram.width() > 0.0 && diagram.height() > 0.0);
//! # Ok::<(), nsh_mermaid::RenderError>(())
//! ```
//!
//! # Pick colors
//!
//! A preset, or Mono Mode derived from two colors:
//!
//! ```
//! use nsh_mermaid::{MermaidTheme, RenderOptions, render_mermaid};
//!
//! let night = render_mermaid(
//!     "flowchart LR\n  A --> B",
//!     &RenderOptions::with_theme(MermaidTheme::TokyoNight),
//! )?;
//! let mono = render_mermaid("flowchart LR\n  A --> B", &RenderOptions::mono("#0a1628", "#60a5fa"))?;
//! assert_ne!(night.svg(), mono.svg());
//! # Ok::<(), nsh_mermaid::RenderError>(())
//! ```
//!
//! # Terminal text
//!
//! ```
//! use nsh_mermaid::{AsciiRenderOptions, render_mermaid_ascii};
//!
//! let text = render_mermaid_ascii("flowchart LR\n  A --> B", &AsciiRenderOptions::default())?;
//! assert!(text.contains('A'));
//! # Ok::<(), nsh_mermaid::RenderError>(())
//! ```
//!
//! # PNG
//!
//! With the `png` feature, `RenderedDiagram::to_png` rasterizes the same SVG the preview
//! shows; the `png` module documents the limits and the font options.
//!
//! # Advanced
//!
//! The front page covers the three entry points most callers need. The rest lives in modules:
//! [`cache`] (LRU render cache), [`stream`] and [`debounce`] (display state while a fence is
//! still being written), [`diagnostic`] (structured parse failures with positions),
//! [`layout`] (fit-to-width sizing), [`preprocess`] (source detection and entity decoding),
//! [`theme`] and [`mod@svg`] (palettes and SVG post-processing), [`ascii`] (terminal
//! rendering, including its diagonal-routing checks), [`xychart`] (the native XY chart
//! pipeline), [`options`] (every render setting), [`render_task`] (request sequencing and the
//! gate background renders pass through) and the `component` module with the `nsh` feature
//! (the NSH view).
//!
//! Every entry point shows up as a re-export below; the modules explain them in depth.

pub mod ascii;
pub mod cache;
pub mod debounce;
pub mod diagnostic;
pub mod engine;
pub mod error;
pub mod layout;
pub mod options;
#[cfg(feature = "png")]
pub mod png;
pub mod preprocess;
pub mod render_task;
pub mod stream;
pub mod svg;
pub mod theme;
pub mod xychart;

#[cfg(feature = "nsh")]
pub mod component;

pub use ascii::{
    AsciiRenderOptions, AsciiTheme, ColorMode, detect_color_mode, diagram_colors_to_ascii_theme,
    render_mermaid_ascii, render_mermaid_ascii_controlled,
};
pub use cache::{
    CACHE_CAPACITY, CACHE_MAX_BYTES, clear_render_cache, render_cache_bytes, render_cache_len,
};
pub use debounce::{Coalescer, DEFAULT_MAX_WAIT_MS, DEFAULT_QUIET_MS, DebouncePolicy, Due};
pub use diagnostic::{Diagnostic, diagnose, diagnose_with_control};
pub use engine::{
    OperationControl, RenderedDiagram, cached_mermaid, render_mermaid, render_mermaid_shared,
    render_mermaid_shared_controlled, render_mermaid_svg, render_mermaid_svg_uncached,
    render_mermaid_uncached, render_mermaid_uncached_controlled,
};
pub use error::RenderError;
pub use layout::{DisplayBounds, SizeError, display_size};
pub use options::{
    CONFIRMED_MAX_CANVAS_PIXELS, CONFIRMED_MAX_EDGES, CONFIRMED_MAX_NODES,
    CONFIRMED_MAX_SOURCE_BYTES, CONFIRMED_MAX_SVG_BYTES, CONFIRMED_TIMEOUT,
    DEFAULT_MAX_CANVAS_PIXELS, DEFAULT_MAX_EDGES, DEFAULT_MAX_NODES, DEFAULT_MAX_SOURCE_BYTES,
    DEFAULT_MAX_SVG_BYTES, DEFAULT_PADDING, DEFAULT_TIMEOUT, EdgeCurve, FlowchartLayout,
    RenderBudget, RenderLimits, RenderOptionOverrides, RenderOptions, SvgColorMode,
};
#[cfg(feature = "png")]
pub use png::{MAX_PIXELS, PngError, PngOptions};
pub use preprocess::{DiagramType, decode_xml_entities, detect_diagram_type};
pub use render_task::{
    MAX_CONCURRENT_RENDERS, MAX_QUEUE_WAIT, MAX_QUEUED_RENDERS, PRIORITY_AGING, RenderGate,
    RenderPermit, RenderPriority, RenderScheduler, RenderSubscription, ScheduledOutcome, Seq, gate,
    raster_gate, scheduler,
};
pub use stream::{Commit, ViewContent, ViewState};
pub use svg::SvgStyleOptions;
pub use theme::{
    DiagramColors, MermaidTheme, ResolvedPalette, ShikiTheme, ShikiTokenColor, from_shiki_theme,
    from_shiki_theme_json, is_dark_hex, mix_hex,
};

#[cfg(feature = "nsh")]
pub use component::{MermaidBridge, MermaidView, MermaidViewProps, mermaid_view};

#[cfg(feature = "nsh")]
use nsh_core::prelude::*;

#[cfg(feature = "nsh")]
#[native_module("nsh-mermaid")]
fn native(registry: &mut Registry) {
    registry.register::<MermaidView>();
    registry.module::<MermaidBridge>();
}
