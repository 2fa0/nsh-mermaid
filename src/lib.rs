//! Native Mermaid diagram rendering for Native Shell (NSH) powered by Merman,
//! featuring a `beautiful-mermaid`–inspired two-color theming engine, 15 curated themes,
//! custom SVG style overrides, and ASCII / Unicode terminal rendering.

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
pub mod stream;
pub mod svg;
pub mod theme;

#[cfg(feature = "nsh")]
pub mod component;

pub use ascii::{
    AsciiRenderOptions, AsciiTheme, ColorMode, diagram_colors_to_ascii_theme, render_mermaid_ascii,
};
pub use cache::{CACHE_CAPACITY, clear_render_cache, render_cache_len};
pub use debounce::{Coalescer, DEFAULT_MAX_WAIT_MS, DEFAULT_QUIET_MS, DebouncePolicy, Due};
pub use diagnostic::{Diagnostic, diagnose};
pub use engine::{
    RenderedDiagram, render_mermaid, render_mermaid_svg, render_mermaid_svg_uncached,
    render_mermaid_uncached,
};
pub use error::RenderError;
pub use layout::{DisplayBounds, SizeError, display_size};
pub use options::{DEFAULT_PADDING, RenderOptionOverrides, RenderOptions};
#[cfg(feature = "png")]
pub use png::{MAX_PIXELS, PngError};
pub use preprocess::{DiagramType, decode_xml_entities, detect_diagram_type};
pub use stream::{ViewContent, ViewState};
pub use svg::SvgStyleOptions;
pub use theme::{
    DiagramColors, MermaidTheme, ResolvedPalette, ShikiTheme, ShikiTokenColor, from_shiki_theme,
    is_dark_hex, mix_hex,
};

#[cfg(feature = "nsh")]
pub use component::{MermaidView, MermaidViewProps, mermaid_view};

#[cfg(feature = "nsh")]
use nsh_core::prelude::*;

#[cfg(feature = "nsh")]
#[native_module("nsh-mermaid")]
fn native(registry: &mut Registry) {
    registry.register::<MermaidView>();
}
