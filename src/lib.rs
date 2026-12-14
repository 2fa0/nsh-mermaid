//! Native Mermaid diagram rendering for Native Shell (NSH) powered by Merman.

pub mod engine;

#[cfg(feature = "nsh")]
pub mod component;

pub use engine::{
    MermaidTheme, RenderError, RenderedDiagram, clear_render_cache, render_mermaid_svg,
    render_mermaid_svg_uncached,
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
