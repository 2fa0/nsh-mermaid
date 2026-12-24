//! Thin, readable Mermaid rendering pipeline backed by Merman:
//! `cache lookup -> source parsing with theme defaults -> merman SVG -> canvas polish -> style overrides`.

use std::sync::{Arc, OnceLock};

use svgtypes::Color;

pub use merman::OperationControl;
use merman::model::MermaidConfig;
use merman::svg::SvgPipeline;
use merman::{
    LayoutBackend, PrepareSourceRequest, PreparedSource, Renderer, SvgEnvironment, SvgRequest,
};

use crate::cache;
pub use crate::cache::clear_render_cache;
use crate::diagnostic::Diagnostic;
pub use crate::error::RenderError;
use crate::options::{
    DEFAULT_MAX_EDGES, FlowchartLayout, RenderLimits, RenderOptions, SvgColorMode,
};
use crate::preprocess::{DiagramType, detect_diagram_type, parse_input};
use crate::svg::canvas::try_apply_svg_canvas;
use crate::svg::{
    apply_svg_styles, css_vars::apply_css_vars_with_declarations, encode_svg_data_uri, polish_svg,
    recolor_family_defaults, remove_chart_background,
};
pub use crate::theme::MermaidTheme;
use crate::theme::directive::render_config_json;
use crate::theme::{DiagramColors, ResolvedPalette};
use crate::xychart::{XychartOutcome, render_xychart_svg_controlled};

/// Output of a headless Mermaid-to-SVG render.
///
/// The SVG payload is shared behind an [`Arc`], so cloning a `RenderedDiagram` (or hitting the
/// cache through [`render_mermaid`]) bumps a reference count without copying the SVG bytes.
/// Base64 `data:` URIs are encoded on demand via [`Self::to_data_uri`] instead of being retained
/// in the render cache.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderedDiagram {
    svg: Arc<String>,
    width: f32,
    height: f32,
}

impl RenderedDiagram {
    /// Creates a validated [`RenderedDiagram`] from raw SVG markup and natural dimensions.
    ///
    /// Rejects non-finite (`NaN`, `±inf`) or non-positive (`<= 0.0`) dimensions.
    pub fn new(svg: impl Into<String>, width: f32, height: f32) -> Result<Self, RenderError> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(RenderError::Engine(format!(
                "RenderedDiagram requires finite positive dimensions, got {width}×{height}"
            )));
        }
        Ok(Self {
            svg: Arc::new(svg.into()),
            width,
            height,
        })
    }

    /// Raw SVG markup produced by Merman (with optional canvas padding, backdrop, and style overrides).
    pub fn svg(&self) -> &str {
        self.svg.as_str()
    }

    /// Shared handle to the raw SVG markup; cloning shares the underlying buffer without copying.
    pub fn svg_shared(&self) -> Arc<String> {
        Arc::clone(&self.svg)
    }

    /// Natural width in logical points extracted from the SVG `viewBox` or `width` attribute.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Natural height in logical points extracted from the SVG `viewBox` or `height` attribute.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// Encodes the SVG markup as a base64 `data:image/svg+xml;base64,...` URI on demand.
    pub fn to_data_uri(&self) -> String {
        encode_svg_data_uri(&self.svg)
    }
}

pub(crate) fn effective_max_edges(max_edges: Option<usize>) -> u64 {
    match max_edges {
        Some(limit) => limit as u64,
        None => usize::MAX as u64,
    }
}

pub(crate) fn renderer() -> &'static Renderer {
    static RENDERER: OnceLock<Renderer> = OnceLock::new();
    RENDERER.get_or_init(|| {
        build_renderer(
            MermaidConfig::empty_object(),
            Some(DEFAULT_MAX_EDGES),
            false,
        )
        .expect("default renderer config is valid")
    })
}

pub(crate) fn terminal_renderer(limits: &RenderLimits) -> Result<Option<Renderer>, RenderError> {
    if limits.max_edges == Some(DEFAULT_MAX_EDGES) {
        return Ok(None);
    }
    build_renderer(MermaidConfig::empty_object(), limits.max_edges, false).map(Some)
}

/// Internal render failure carrying both the [`RenderError`] and any structured [`Diagnostic`]
/// captured on the first failed parse, so callers do not need to re-parse the source.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct RenderFailure {
    pub error: RenderError,
    pub diagnostic: Option<Diagnostic>,
}

impl RenderFailure {
    fn from_error(error: RenderError) -> Self {
        Self {
            error,
            diagnostic: None,
        }
    }
}

impl From<RenderError> for RenderFailure {
    fn from(error: RenderError) -> Self {
        Self::from_error(error)
    }
}

/// Renders Mermaid source to SVG using full [`RenderOptions`] and the in-memory LRU cache.
///
/// The source is admitted against [`RenderOptions::limits`] first, then the cache is consulted;
/// a cache hit is subject to the same SVG size ceiling as a fresh render. The returned
/// [`RenderedDiagram`] shares its SVG buffer with the cache entry without copying it.
pub fn render_mermaid(
    source: &str,
    options: &RenderOptions,
) -> Result<RenderedDiagram, RenderError> {
    Ok((*render_mermaid_shared(source, options)?).clone())
}

/// [`render_mermaid`], handing back the cache's own handle.
///
/// A hit copies no SVG and no source: the returned [`Arc`] points at the cached entry.
/// Callers that keep a diagram around (a view, a worker) can hold this handle directly.
pub fn render_mermaid_shared(
    source: &str,
    options: &RenderOptions,
) -> Result<Arc<RenderedDiagram>, RenderError> {
    render_mermaid_internal(source, options, None).map_err(|failure| failure.error)
}

/// [`render_mermaid_shared`], rendering under `control` so a caller can cancel or time it out.
///
/// Admission order is fixed: empty input -> explicit cancellation -> source size limit ->
/// cache hit -> cached output check -> render/timeout. Explicit cancellation is never bypassed
/// by a warm cache.
pub fn render_mermaid_shared_controlled(
    source: &str,
    options: &RenderOptions,
    control: &OperationControl,
) -> Result<Arc<RenderedDiagram>, RenderError> {
    render_mermaid_shared_controlled_diagnosed(source, options, control)
        .map_err(|failure| failure.error)
}

/// Internal entry point shared by the scheduler, component, and CLI protocol so a failed parse
/// delivers its structured [`Diagnostic`] directly without re-parsing.
#[doc(hidden)]
pub fn render_mermaid_shared_controlled_diagnosed(
    source: &str,
    options: &RenderOptions,
    control: &OperationControl,
) -> Result<Arc<RenderedDiagram>, RenderFailure> {
    render_mermaid_internal(source, options, Some(control))
}

/// The cached diagram for this request after the same admission a fresh render gets, or `None`.
///
/// This is the synchronous fast path a view uses before it schedules any background work: a
/// diagram already rendered for this source and style must appear in the same frame, not one
/// task later.
pub fn cached_mermaid(
    source: &str,
    options: &RenderOptions,
) -> Result<Option<Arc<RenderedDiagram>>, RenderError> {
    let trimmed = admit(source, options, None)?;
    match cache::get(trimmed, options) {
        Some(hit) => {
            check_cached_output(&hit, &options.limits)?;
            Ok(Some(hit))
        }
        None => Ok(None),
    }
}

/// Renders Mermaid source to SVG using full [`RenderOptions`] without consulting or populating the cache.
pub fn render_mermaid_uncached(
    source: &str,
    options: &RenderOptions,
) -> Result<RenderedDiagram, RenderError> {
    render_fresh(source, admit(source, options, None)?, options, None)
        .map_err(|failure| failure.error)
}

/// Renders Mermaid source without consulting the cache under a caller-supplied
/// [`OperationControl`].
pub fn render_mermaid_uncached_controlled(
    source: &str,
    options: &RenderOptions,
    control: &OperationControl,
) -> Result<RenderedDiagram, RenderError> {
    render_fresh(
        source,
        admit(source, options, Some(control))?,
        options,
        Some(control),
    )
    .map_err(|failure| failure.error)
}

fn admit<'a>(
    source: &'a str,
    options: &RenderOptions,
    caller_control: Option<&OperationControl>,
) -> Result<&'a str, RenderError> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err(RenderError::EmptySource);
    }
    if let Some(ctrl) = caller_control {
        control_cancelled(ctrl)?;
    }
    check_source_size(trimmed, &options.limits)?;

    Ok(trimmed)
}

fn render_mermaid_internal(
    source: &str,
    options: &RenderOptions,
    caller_control: Option<&OperationControl>,
) -> Result<Arc<RenderedDiagram>, RenderFailure> {
    let trimmed = admit(source, options, caller_control)?;
    if let Some(hit) = cache::get(trimmed, options) {
        check_cached_output(&hit, &options.limits)?;
        return Ok(hit);
    }
    let diagram = render_fresh(source, trimmed, options, caller_control)?;
    Ok(cache::insert(trimmed, options, Arc::new(diagram)))
}

fn render_fresh(
    source: &str,
    trimmed: &str,
    options: &RenderOptions,
    caller_control: Option<&OperationControl>,
) -> Result<RenderedDiagram, RenderFailure> {
    let owned_control;
    let run_control = match caller_control {
        Some(ctrl) => ctrl,
        None => {
            owned_control = control(options);
            &owned_control
        }
    };
    control_cancelled(run_control)?;

    render_mermaid_uncached_internal(source, trimmed, options, run_control)
}

fn render_mermaid_uncached_internal(
    source: &str,
    trimmed: &str,
    options: &RenderOptions,
    control: &OperationControl,
) -> Result<RenderedDiagram, RenderFailure> {
    let explicit_colors = options.resolved_colors();
    let palette = explicit_colors.as_ref().map(DiagramColors::resolve);
    // One place decides what gets parsed and in which order (see `preprocess::parse_input`).
    let input = parse_input(trimmed).ok_or(RenderError::EmptySource)?;
    let family = detect_diagram_type(trimmed);

    // XY charts have their own pipeline: Merman's chart renderer cannot express the dot grid,
    // rounded bars or smooth lines. Try the raw source first, then the entity-decoded retry,
    // and fall through to Merman for anything it does not recognise.
    if family == DiagramType::XYChart && options.xychart_native {
        let chart_palette = chart_palette(options, palette.as_ref());
        let mut rendered = None;
        for candidate in [Some(input.first()), input.second()].into_iter().flatten() {
            match render_xychart_svg_controlled(
                candidate,
                &chart_palette,
                explicit_colors.as_ref(),
                options,
                control,
            ) {
                Ok(XychartOutcome::Rendered(svg)) => {
                    rendered = Some(svg);
                    break;
                }
                Ok(XychartOutcome::FallbackToMerman) => {}
                Err(cancelled) => return Err(cancelled_error(cancelled).into()),
            }
        }
        if let Some(svg) = rendered {
            // The chart finished after a newer request superseded it: do not spend the canvas
            // pass or the cache write on a result that will be dropped.
            control_cancelled(control)?;
            return finish_native_chart_svg(svg, options, &chart_palette).map_err(Into::into);
        }
    }

    let has_dagre_opts = options.curve.is_some()
        || [options.node_spacing, options.layer_spacing]
            .into_iter()
            .flatten()
            .any(|spacing| spacing.is_finite() && spacing > 0.0);
    let mut use_dagre = family == DiagramType::Flowchart
        && match options.layout {
            FlowchartLayout::Dagre => true,
            FlowchartLayout::Shoal => false,
            FlowchartLayout::Auto => has_dagre_opts,
        };
    let configured = renderer_with_defaults(options, palette.as_ref(), family, use_dagre)?;
    let mut engine = configured.as_ref().unwrap_or_else(|| renderer());
    let mut rendered_source = input.first();
    let mut prepared = match prepare_svg(
        engine,
        rendered_source,
        source,
        trimmed,
        input.faithful(),
        control,
    ) {
        Ok(prepared) => prepared,
        Err(original) => {
            if stops_retry(&original.error) {
                return Err(original);
            }
            match input.second() {
                Some(decoded) => {
                    rendered_source = decoded;
                    prepare_svg(
                        engine,
                        rendered_source,
                        source,
                        trimmed,
                        input.faithful(),
                        control,
                    )
                    .map_err(|retry| {
                        if stops_retry(&retry.error) {
                            retry
                        } else {
                            original
                        }
                    })?
                }
                None => return Err(original),
            }
        }
    };

    // A source-owned theme selects its own colors (keeping host font/layout defaults), and
    // source-owned flowchart spacing requires Dagre when layout is Auto.
    let source_sets_theme = palette.is_some()
        && prepared.metadata().config.get_str("theme").is_some()
        && prepared.metadata().effective_config.get_str("theme") != Some("base");
    let source_sets_fc_spacing = family == DiagramType::Flowchart
        && options.layout == FlowchartLayout::Auto
        && !use_dagre
        && (prepared
            .metadata()
            .config
            .get("flowchart.nodeSpacing")
            .is_some()
            || prepared
                .metadata()
                .config
                .get("flowchart.rankSpacing")
                .is_some());
    let source_override_engine;
    if source_sets_theme || source_sets_fc_spacing {
        if source_sets_fc_spacing {
            use_dagre = true;
        }
        let (override_opts, override_palette) = if source_sets_theme {
            let mut source_options = options.clone();
            source_options.theme = MermaidTheme::Default;
            (source_options, None)
        } else {
            (options.clone(), palette.as_ref())
        };
        source_override_engine =
            renderer_with_defaults(&override_opts, override_palette, family, use_dagre)?;
        engine = source_override_engine
            .as_ref()
            .unwrap_or_else(|| renderer());
        prepared = prepare_svg(
            engine,
            rendered_source,
            source,
            trimmed,
            input.faithful(),
            control,
        )?;
    }

    let rendered_family = detect_diagram_type(rendered_source);
    // Attach the calibrated sans-serif text measurer directly on the request environment BEFORE
    // `with_pipeline`: `render_prepared_svg_data` uses `request`'s environment rather than
    // `RendererBuilder`'s ergonomic default, and `with_environment` replaces the whole struct.
    // Merman's Compatibility heuristic underestimates sans-serif ASCII advances (e.g. a-z at
    // 0.43em vs ~0.55em), causing long class members to overflow right under resvg.
    let request = if rendered_family == DiagramType::Class {
        SvgRequest::default().with_environment(class_svg_environment())
    } else {
        SvgRequest::default()
    };
    // NSH rasterizes with resvg, which drops HTML labels in foreignObject.
    let request = request.with_pipeline(SvgPipeline::resvg_safe());
    #[cfg(feature = "fast")]
    let request = {
        let prefer_shoal = match options.layout {
            FlowchartLayout::Shoal => true,
            FlowchartLayout::Dagre => false,
            FlowchartLayout::Auto => {
                !use_dagre && prepared.metadata().config.get("flowchart").is_none()
            }
        };
        if prefer_shoal {
            request
                .with_auto_output_profile()
                .with_preferred_shoal_layout()
        } else {
            request
        }
    };
    let svg = engine
        .render_prepared_svg_data(&prepared, request, control.clone())
        .map_err(engine_error)?;

    let config = &prepared.metadata().effective_config;
    let uses_palette = palette.is_some() && config.get_str("theme") == Some("base");
    let background = (!options.transparent).then(|| {
        if uses_palette && options.color_mode == SvgColorMode::CssVars {
            // The root carries `--bg`, so a retheme reaches the backdrop too. Keeping it a
            // variable also means a source that pins `#bg` for a node cannot freeze the canvas.
            return "var(--bg)".to_string();
        }
        let fallback = match palette.as_ref().filter(|_| uses_palette) {
            Some(palette) => palette.bg.as_str(),
            None if config.get_str("theme") == Some("dark")
                || config.get_bool("themeVariables.darkMode") == Some(true) =>
            {
                "#333333"
            }
            None => "#ffffff",
        };
        opaque_background(config.get_str("themeVariables.background"), fallback)
    });
    let active_palette = palette.as_ref().filter(|_| uses_palette);
    let declarations = if active_palette.is_some()
        && (options.color_mode == SvgColorMode::CssVars
            || matches!(rendered_family, DiagramType::C4 | DiagramType::Journey))
    {
        crate::svg::recolor::color_declarations(rendered_source)
    } else {
        String::new()
    };
    let svg = if let Some(palette) = active_palette {
        recolor_family_defaults(&svg, rendered_family, palette, &declarations)
    } else {
        svg
    };

    // Some families (XY charts) paint their own canvas inside the SVG. A transparent render
    // has to drop it too, or the diagram keeps a white sheet under it.
    let svg = if options.transparent {
        remove_chart_background(&svg)
    } else {
        svg
    };

    let padding = options.effective_padding(palette.is_some());
    let (svg, width, height) = try_apply_svg_canvas(&svg, background.as_deref(), padding)
        .ok_or_else(|| {
            RenderError::Engine("Canvas padding produces non-finite SVG dimensions".into())
        })?;
    // Cost ceilings on the finished canvas, before the (potentially large) SVG is styled again,
    // base64-encoded and cached.
    check_canvas(width, height, &options.limits)?;
    check_nodes(&svg, &options.limits)?;
    let svg = polish_svg(
        &svg,
        rendered_family,
        active_palette,
        options.transparent,
        &options.svg_style,
    );
    // Browser-only mode: resolve the renderer's own colors into variables *before* any custom
    // CSS is injected. Scanning afterwards also rewrote hexes a user wrote on purpose and turned
    // hex-like selectors into `var(…)`.
    let svg = match active_palette {
        Some(palette) if options.color_mode == SvgColorMode::CssVars => {
            apply_css_vars_with_declarations(&svg, palette, explicit_colors.as_ref(), &declarations)
        }
        _ => svg,
    };
    let mut style = options.svg_style.clone();
    // XY chart font sizes are already resolved per role during layout.
    if family == DiagramType::XYChart {
        style.font_size = None;
    }
    let svg = apply_svg_styles(&svg, &style);
    check_svg_size(&svg, &options.limits)?;

    RenderedDiagram::new(svg, width, height).map_err(Into::into)
}

/// The palette a native XY chart paints with: the active theme's, or a neutral fallback for
/// the classic Mermaid presets, which carry no `beautiful-mermaid` colors.
fn chart_palette(options: &RenderOptions, palette: Option<&ResolvedPalette>) -> ResolvedPalette {
    palette.cloned().unwrap_or_else(|| {
        if options.theme.resolve(false).is_dark() {
            DiagramColors::mono("#18181B", "#FAFAFA").resolve()
        } else {
            DiagramColors::mono("#FFFFFF", "#27272A").resolve()
        }
    })
}

/// Finishes a natively drawn chart the same way Merman output is finished: padding, backdrop,
/// style overrides and the `data:` URI, so sizes and caching behave identically.
fn finish_native_chart_svg(
    svg: String,
    options: &RenderOptions,
    palette: &ResolvedPalette,
) -> Result<RenderedDiagram, RenderError> {
    let background = (!options.transparent).then(|| {
        if options.color_mode == SvgColorMode::CssVars {
            // The root tag carries `--bg`, so a browser can retheme even the backdrop.
            "var(--bg)".to_string()
        } else {
            palette.bg.clone()
        }
    });
    let padding = options.effective_padding(true);
    let (svg, width, height) = try_apply_svg_canvas(&svg, background.as_deref(), padding)
        .ok_or_else(|| {
            RenderError::Engine("Canvas padding produces non-finite SVG dimensions".into())
        })?;
    check_canvas(width, height, &options.limits)?;
    check_nodes(&svg, &options.limits)?;
    let mut style = options.svg_style.clone();
    // The chart resolves its own font sizes per role during layout.
    style.font_size = None;
    let svg = apply_svg_styles(&svg, &style);
    check_svg_size(&svg, &options.limits)?;
    RenderedDiagram::new(svg, width, height)
}

fn opaque_background(color: Option<&str>, fallback: &str) -> String {
    let Some(color) = color.and_then(|value| value.trim().parse::<Color>().ok()) else {
        return fallback.to_owned();
    };
    let base = fallback
        .parse::<Color>()
        .unwrap_or_else(|_| Color::new_rgb(255, 255, 255));
    let alpha = u32::from(color.alpha);
    let blend =
        |fg: u8, bg: u8| (u32::from(fg) * alpha + u32::from(bg) * (255 - alpha) + 127) / 255;
    format!(
        "#{:02x}{:02x}{:02x}",
        blend(color.red, base.red),
        blend(color.green, base.green),
        blend(color.blue, base.blue),
    )
}

fn prepare_svg(
    renderer: &Renderer,
    candidate: &str,
    source: &str,
    trimmed: &str,
    faithful: bool,
    control: &OperationControl,
) -> Result<PreparedSource, RenderFailure> {
    renderer
        .prepare_source(PrepareSourceRequest::new(candidate, control.clone()))
        .map_err(|err| match err {
            merman::RenderError::NoDiagram => {
                RenderFailure::from_error(RenderError::NoDiagramDetected)
            }
            merman::RenderError::Cancelled(cancelled) => {
                RenderFailure::from_error(cancelled_error(cancelled))
            }
            merman::RenderError::Parse(ref diagnostic) => {
                let message = diagnostic.terminal_safe_message();
                if is_flowchart_edge_limit_error(&message) {
                    RenderFailure::from_error(RenderError::TooLarge(message))
                } else {
                    let structured =
                        crate::diagnostic::from_merman_parse_error(source, trimmed, faithful, &err);
                    RenderFailure {
                        error: RenderError::Engine(err.to_string()),
                        diagnostic: structured,
                    }
                }
            }
            err => RenderFailure::from_error(engine_error(err)),
        })?
        .ok_or_else(|| RenderFailure::from_error(RenderError::NoDiagramDetected))
}

/// One control per render, carrying the caller's deadline when it set one.
pub(crate) fn control(options: &RenderOptions) -> OperationControl {
    limits_control(&options.limits)
}

pub(crate) fn limits_control(limits: &RenderLimits) -> OperationControl {
    let control = OperationControl::new();
    match limits.timeout {
        Some(timeout) => control.with_deadline(timeout),
        None => control,
    }
}

/// Refuses a source larger than the caller's ceiling before anything parses it.
pub(crate) fn check_source_size(source: &str, limits: &RenderLimits) -> Result<(), RenderError> {
    match limits.max_source_bytes {
        Some(limit) if source.len() > limit => Err(RenderError::SourceTooLarge {
            bytes: source.len(),
            limit,
        }),
        _ => Ok(()),
    }
}

fn check_cached_output(hit: &RenderedDiagram, limits: &RenderLimits) -> Result<(), RenderError> {
    check_svg_size(hit.svg(), limits)?;
    check_canvas(hit.width(), hit.height(), limits)?;
    check_nodes(hit.svg(), limits)
}

/// Refuses an SVG larger than the caller's ceiling before it is base64-encoded.
fn check_svg_size(svg: &str, limits: &RenderLimits) -> Result<(), RenderError> {
    match limits.max_svg_bytes {
        Some(limit) if svg.len() > limit => Err(RenderError::OutputTooLarge {
            bytes: svg.len(),
            limit,
        }),
        _ => Ok(()),
    }
}

/// Refuses a canvas whose `width * height` exceeds the caller's ceiling.
///
/// Checked on cache hits as well as fresh renders: it is `O(1)` from the stored size, and it
/// is what a host actually has to draw.
fn check_canvas(width: f32, height: f32, limits: &RenderLimits) -> Result<(), RenderError> {
    let Some(limit) = limits.max_canvas_pixels else {
        return Ok(());
    };
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Ok(());
    }
    let pixels = (width.ceil() as u64).saturating_mul(height.ceil() as u64);
    if pixels > limit {
        return Err(RenderError::TooLarge(format!(
            "canvas is {width:.0}×{height:.0} ({pixels} points²), over the {limit}-point² budget"
        )));
    }
    Ok(())
}

/// Refuses a diagram whose rendered markup holds more than the caller's node ceiling.
fn check_nodes(svg: &str, limits: &RenderLimits) -> Result<(), RenderError> {
    let Some(limit) = limits.max_nodes else {
        return Ok(());
    };
    let nodes = count_nodes(svg);
    if nodes > limit {
        return Err(RenderError::TooLarge(format!(
            "{nodes} nodes, over the {limit}-node budget"
        )));
    }
    Ok(())
}

/// Counts node groups Merman marked with `class="node…"` (flowchart, class, state, ER, …).
///
/// The scan avoids a regex dependency and is `O(svg bytes)`; it runs once per fresh render,
/// not per cache hit.
fn count_nodes(svg: &str) -> usize {
    const NEEDLE: &str = "<g class=\"node";
    let bytes = svg.as_bytes();
    let mut count = 0;
    let mut from = 0;
    while let Some(found) = svg[from..].find(NEEDLE) {
        let at = from + found + NEEDLE.len();
        // `class="nodes"` (a container group) must not count as a node.
        match bytes.get(at) {
            Some(b'"') | Some(b' ') | Some(b'\t') | Some(b'\n') => count += 1,
            _ => {}
        }
        from = at;
    }
    count
}

/// Reports `control`'s own terminal state, if it already has one.
pub(crate) fn control_cancelled(control: &OperationControl) -> Result<(), RenderError> {
    match control.checkpoint() {
        Ok(()) => Ok(()),
        Err(cancelled) => Err(cancelled_error(cancelled)),
    }
}

/// Identifies Merman's flowchart edge-limit parse error in one place so normal syntax errors
/// mentioning `maxEdges` are never misclassified as `TooLarge`.
fn is_flowchart_edge_limit_error(message: &str) -> bool {
    let body = message
        .strip_prefix("Diagram parse error (")
        .and_then(|rest| rest.split_once("): "))
        .filter(|(family, _)| family.starts_with("flowchart"))
        .map_or(message, |(_, rest)| rest);
    body.starts_with("Flowchart edge limit exceeded:")
}

pub(crate) fn stops_retry(error: &RenderError) -> bool {
    matches!(
        error,
        RenderError::Cancelled | RenderError::Timeout | RenderError::TooLarge(_)
    )
}

/// Merman's errors keep their message; a cooperative stop maps directly to `Timeout` or
/// `Cancelled` and a flowchart `maxEdges` rejection maps to `TooLarge`.
pub(crate) fn engine_error(err: merman::RenderError) -> RenderError {
    match err {
        merman::RenderError::Cancelled(cancelled) => cancelled_error(cancelled),
        merman::RenderError::Parse(ref diagnostic) => {
            let message = diagnostic.terminal_safe_message();
            if is_flowchart_edge_limit_error(&message) {
                RenderError::TooLarge(message)
            } else {
                RenderError::Engine(err.to_string())
            }
        }
        err => RenderError::Engine(err.to_string()),
    }
}

fn cancelled_error(cancelled: merman::OperationCancelled) -> RenderError {
    match cancelled.reason {
        merman::CancelReason::DeadlineExceeded => RenderError::Timeout,
        merman::CancelReason::Requested => RenderError::Cancelled,
    }
}

/// Default internal padding (px) for `classDiagram` boxes. Merman defaults to `12`, which is
/// tight when `resvg` renders system sans-serif slightly wider than Merman's built-in metrics.
const DEFAULT_CLASS_PADDING: f64 = 16.0;

fn renderer_with_defaults(
    options: &RenderOptions,
    palette: Option<&ResolvedPalette>,
    family: DiagramType,
    use_dagre: bool,
) -> Result<Option<Renderer>, RenderError> {
    let font_size = options
        .svg_style
        .font_size
        .filter(|size| size.is_finite() && *size > 0.0);
    let theme_defaults = render_config_json(options, palette);
    let uses_default_edges = options.limits.max_edges == Some(DEFAULT_MAX_EDGES);
    let has_class_padding = family == DiagramType::Class;
    if theme_defaults.is_none()
        && font_size.is_none()
        && !use_dagre
        && uses_default_edges
        && !has_class_padding
    {
        return Ok(None);
    }

    let mut defaults = match theme_defaults {
        Some(json) => MermaidConfig::from_value(
            serde_json::from_str(&json).map_err(|err| RenderError::Engine(err.to_string()))?,
        ),
        None => MermaidConfig::empty_object(),
    };
    if has_class_padding {
        defaults.set_value("class.padding", serde_json::json!(DEFAULT_CLASS_PADDING));
    }
    if let Some(size) = font_size {
        defaults.set_value("fontSize", serde_json::json!(size));
        defaults.set_value(
            "themeVariables.fontSize",
            serde_json::json!(format!("{size}px")),
        );
        let font_paths: &[&str] = match family {
            DiagramType::XYChart => &[
                "xyChart.titleFontSize",
                "xyChart.legendFontSize",
                "xyChart.xAxis.titleFontSize",
                "xyChart.xAxis.labelFontSize",
                "xyChart.yAxis.titleFontSize",
                "xyChart.yAxis.labelFontSize",
            ],
            DiagramType::Gantt => &["gantt.fontSize", "gantt.sectionFontSize"],
            _ => &[],
        };
        for path in font_paths {
            defaults.set_value(path, serde_json::json!(size));
        }
        if family == DiagramType::Gantt && size > 20.0 {
            defaults.set_value("gantt.barHeight", serde_json::json!(size));
        }
    }

    build_renderer(defaults, options.limits.max_edges, use_dagre).map(Some)
}

fn class_svg_environment() -> SvgEnvironment {
    SvgEnvironment::default().with_line_width_measurer(|text, style| {
        measure_calibrated_line_width(
            text,
            style.font_size,
            style.font_family.as_deref(),
            style.font_weight.as_deref(),
        )
    })
}

fn build_renderer(
    mut defaults: MermaidConfig,
    max_edges: Option<usize>,
    use_dagre: bool,
) -> Result<Renderer, RenderError> {
    defaults.set_value(
        "maxEdges",
        serde_json::json!(effective_max_edges(max_edges)),
    );
    let builder = Renderer::builder().with_site_config(defaults);
    #[cfg(feature = "fast")]
    let builder = builder.fast_defaults();
    // The default flowchart layout uses fixed spacing in Merman 0.12.4.
    // A source-owned backend still takes precedence over this site default.
    let builder = if use_dagre {
        builder.with_default_layout(LayoutBackend::Dagre)
    } else {
        builder
    };
    builder
        .build()
        .map_err(|err| RenderError::Engine(err.to_string()))
}

/// Estimates single-line CSS pixel width using sans-serif calibrated advances (aligned with
/// Merman's internal `calibrated_ascii_width` model), keeping zero extra dependencies.
fn measure_calibrated_line_width(
    text: &str,
    font_size: f64,
    font_family: Option<&str>,
    font_weight: Option<&str>,
) -> Option<f64> {
    if !font_size.is_finite() || font_size < 0.0 {
        return None;
    }
    if text.is_empty() || font_size == 0.0 {
        return Some(0.0);
    }

    let monospace = is_monospace_family(font_family);
    let bold_scale = if !monospace && is_bold_weight(font_weight) {
        1.06
    } else {
        1.0
    };

    let total_em: f64 = text
        .chars()
        .map(|ch| {
            if ch == '\u{00ad}' || is_zero_width_char(ch) || (ch.is_ascii_control() && ch != '\t') {
                0.0
            } else if ch == '\u{00a0}' {
                if monospace { 0.60 } else { 0.33 }
            } else if ch.is_ascii() {
                if monospace {
                    if ch == '\t' { 1.20 } else { 0.60 }
                } else {
                    calibrated_ascii_advance_em(ch as u8)
                }
            } else if is_wide_cjk_char(ch) {
                1.0
            } else {
                0.60
            }
        })
        .sum();

    let width = total_em * font_size * bold_scale;
    (width.is_finite() && width >= 0.0).then_some(width)
}

const fn calibrated_ascii_advance_em(ch: u8) -> f64 {
    match ch {
        b'i' | b'l' => 0.29,
        b'f' | b'j' | b'r' | b't' => 0.39,
        b's' => 0.50,
        b'm' | b'M' => 0.84,
        b'w' => 0.76,
        b'a'..=b'z' => 0.55,
        b'_' | b'J' | b'L' => 0.56,
        b'I' => 0.29,
        b'W' => 0.94,
        b'G' | b'O' | b'Q' => 0.77,
        b'A'..=b'Z' => 0.69,
        b' ' | b'-' | b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'/' => 0.33,
        b'\t' => 0.66,
        b'.' | b',' | b':' | b';' => 0.28,
        b'+' | b'*' | b'=' | b'\\' | b'^' | b'|' | b'~' => 0.45,
        b'0'..=b'9' => 0.56,
        _ => 0.60,
    }
}

fn is_monospace_family(font_family: Option<&str>) -> bool {
    let Some(raw) = font_family else {
        return false;
    };
    for entry in raw.trim().trim_end_matches(';').split(',') {
        let candidate = entry.trim();
        if candidate.is_empty()
            || (candidate.starts_with('"') && candidate.ends_with('"'))
            || (candidate.starts_with('\'') && candidate.ends_with('\''))
        {
            continue;
        }
        if candidate.eq_ignore_ascii_case("monospace")
            || candidate.eq_ignore_ascii_case("ui-monospace")
        {
            return true;
        }
        if candidate.eq_ignore_ascii_case("sans-serif")
            || candidate.eq_ignore_ascii_case("serif")
            || candidate.eq_ignore_ascii_case("cursive")
            || candidate.eq_ignore_ascii_case("fantasy")
            || candidate.eq_ignore_ascii_case("system-ui")
        {
            return false;
        }
    }
    false
}

fn is_bold_weight(font_weight: Option<&str>) -> bool {
    let Some(raw) = font_weight.map(|v| v.trim().trim_end_matches(';')) else {
        return false;
    };
    if raw.eq_ignore_ascii_case("bold") || raw.eq_ignore_ascii_case("bolder") {
        return true;
    }
    raw.parse::<f64>()
        .ok()
        .is_some_and(|w| w.is_finite() && w >= 600.0)
}

fn is_zero_width_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x200B..=0x200F
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0xFEFF
    )
}

fn is_wide_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x2FFFD
            | 0x30000..=0x3FFFD
    )
}

/// Convenience wrapper rendering with a [`MermaidTheme`] preset and default options (cached).
pub fn render_mermaid_svg(
    source: &str,
    theme: MermaidTheme,
) -> Result<RenderedDiagram, RenderError> {
    render_mermaid(source, &preset_options(theme))
}

/// Convenience wrapper rendering with a [`MermaidTheme`] preset without consulting the cache.
pub fn render_mermaid_svg_uncached(
    source: &str,
    theme: MermaidTheme,
) -> Result<RenderedDiagram, RenderError> {
    render_mermaid_uncached(source, &preset_options(theme))
}

fn preset_options(theme: MermaidTheme) -> RenderOptions {
    // Keep the legacy presets' canvas behavior for the convenience API.
    RenderOptions::with_theme(theme).transparent(!theme.resolve(false).is_beautiful_theme())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn admission_priority_order_is_unified_and_cancellation_cannot_be_bypassed_by_cache() {
        let source = "flowchart LR\n  AdmissionA --> AdmissionB";
        let default_opts = RenderOptions::default();

        // Warm the cache first.
        let cached = render_mermaid_shared(source, &default_opts).expect("warms cache");
        assert!(cached.svg().starts_with("<svg"));

        // 1. Empty beats explicit cancellation.
        let cancelled = OperationControl::new();
        cancelled.cancel();
        assert_eq!(
            render_mermaid_shared_controlled("   \n", &default_opts, &cancelled).unwrap_err(),
            RenderError::EmptySource
        );

        // 2. Explicit cancellation beats source-size limit and warm cache.
        let tiny_source = RenderOptions::default().max_source_bytes(Some(4));
        assert_eq!(
            render_mermaid_shared_controlled(source, &tiny_source, &cancelled).unwrap_err(),
            RenderError::Cancelled
        );
        assert_eq!(
            render_mermaid_shared_controlled(source, &default_opts, &cancelled).unwrap_err(),
            RenderError::Cancelled,
            "explicit cancellation must not be bypassed by a warm cache hit"
        );
        assert_eq!(
            render_mermaid_uncached_controlled(source, &tiny_source, &cancelled).unwrap_err(),
            RenderError::Cancelled
        );

        // 3. Source-size limit beats warm cache.
        assert!(matches!(
            render_mermaid_shared(source, &tiny_source),
            Err(RenderError::SourceTooLarge { limit: 4, .. })
        ));

        // 4. Warm cache hit is checked against output limits (SVG size / canvas / nodes).
        let tiny_svg = RenderOptions::default().max_svg_bytes(Some(16));
        assert!(matches!(
            render_mermaid_shared(source, &tiny_svg),
            Err(RenderError::OutputTooLarge { limit: 16, .. })
        ));

        // 5. Warm cache hit succeeds even when timeout is zero (no fresh render needed).
        let zero_timeout = RenderOptions::default().timeout(Some(Duration::ZERO));
        assert!(
            render_mermaid_shared(source, &zero_timeout).is_ok(),
            "warm cache hit should not time out before returning cached result"
        );

        // 6. Cache miss (or uncached) with zero timeout returns Timeout.
        assert_eq!(
            render_mermaid_shared("flowchart LR\n ColdAdmission --> ColdMiss", &zero_timeout)
                .unwrap_err(),
            RenderError::Timeout
        );
        assert_eq!(
            render_mermaid_uncached(source, &zero_timeout).unwrap_err(),
            RenderError::Timeout
        );
    }

    #[test]
    fn first_parse_failure_carries_diagnostic_without_fallback_reparse() {
        let source = "\n\nflowchart LR\n  A[中文] --> B[broken\n";
        let opts = RenderOptions::default();
        let control = OperationControl::new();

        let before = crate::diagnostic::diagnose_parse_count();
        let failure = render_mermaid_shared_controlled_diagnosed(source, &opts, &control)
            .expect_err("broken syntax fails");
        assert!(matches!(failure.error, RenderError::Engine(_)));
        let first_diag = failure
            .diagnostic
            .clone()
            .expect("first parse failure must carry structured diagnostic");
        let resolved = crate::diagnostic::resolve_failure_diagnostic(
            source,
            &failure.error,
            failure.diagnostic,
            &control,
        )
        .expect("resolved diagnostic");
        let after = crate::diagnostic::diagnose_parse_count();

        assert_eq!(
            after - before,
            0,
            "must reuse first-failure diagnostic without running fallback diagnose_with_control"
        );
        assert_eq!(resolved, first_diag);
        assert_eq!(resolved.line, Some(4));
        assert_eq!(resolved.column, Some(14));

        let standalone = crate::diagnostic::diagnose(source).expect("standalone diagnostic");
        assert_eq!(resolved, standalone);
    }

    #[test]
    fn success_cancel_timeout_and_limits_never_trigger_diagnostic_or_reparse() {
        let before = crate::diagnostic::diagnose_parse_count();

        // Success
        let ok_ctrl = OperationControl::new();
        assert!(
            render_mermaid_shared_controlled_diagnosed(
                "flowchart LR\n  A --> B",
                &RenderOptions::default(),
                &ok_ctrl,
            )
            .is_ok()
        );

        // Cancelled
        let cancelled = OperationControl::new();
        cancelled.cancel();
        let fail = render_mermaid_shared_controlled_diagnosed(
            "flowchart LR\n  A[broken",
            &RenderOptions::default(),
            &cancelled,
        )
        .unwrap_err();
        assert_eq!(fail.error, RenderError::Cancelled);
        assert!(fail.diagnostic.is_none());
        assert!(
            crate::diagnostic::resolve_failure_diagnostic(
                "flowchart LR\n  A[broken",
                &fail.error,
                fail.diagnostic,
                &cancelled,
            )
            .is_none()
        );

        // Timeout
        let timed_out = OperationControl::new().with_deadline(Duration::ZERO);
        let fail = render_mermaid_shared_controlled_diagnosed(
            "flowchart LR\n  A[broken",
            &RenderOptions::default(),
            &timed_out,
        )
        .unwrap_err();
        assert_eq!(fail.error, RenderError::Timeout);
        assert!(fail.diagnostic.is_none());
        assert!(
            crate::diagnostic::resolve_failure_diagnostic(
                "flowchart LR\n  A[broken",
                &fail.error,
                fail.diagnostic,
                &timed_out,
            )
            .is_none()
        );

        // Oversized source
        let tiny = RenderOptions::default().max_source_bytes(Some(4));
        let fail = render_mermaid_shared_controlled_diagnosed(
            "flowchart LR\n  A[broken",
            &tiny,
            &OperationControl::new(),
        )
        .unwrap_err();
        assert!(matches!(fail.error, RenderError::SourceTooLarge { .. }));
        assert!(fail.diagnostic.is_none());
        assert!(
            crate::diagnostic::resolve_failure_diagnostic(
                "flowchart LR\n  A[broken",
                &fail.error,
                fail.diagnostic,
                &OperationControl::new(),
            )
            .is_none()
        );

        // Edge limit TooLarge
        let edge_limited = RenderOptions::default().max_edges(Some(1));
        let fail = render_mermaid_shared_controlled_diagnosed(
            "flowchart LR\n  A --> B --> C",
            &edge_limited,
            &OperationControl::new(),
        )
        .unwrap_err();
        assert!(matches!(fail.error, RenderError::TooLarge(_)));
        assert!(fail.diagnostic.is_none());
        assert!(
            crate::diagnostic::resolve_failure_diagnostic(
                "flowchart LR\n  A --> B --> C",
                &fail.error,
                fail.diagnostic,
                &OperationControl::new(),
            )
            .is_none()
        );

        let after = crate::diagnostic::diagnose_parse_count();
        assert_eq!(
            after - before,
            0,
            "success, cancel, timeout, and limit errors must never invoke fallback diagnose parse"
        );
    }

    #[test]
    fn calibrated_line_width_handles_proportional_bold_mono_cjk_and_invalid_sizes() {
        assert_eq!(
            measure_calibrated_line_width("", 16.0, None, None),
            Some(0.0)
        );
        assert_eq!(
            measure_calibrated_line_width("abc", 0.0, None, None),
            Some(0.0)
        );
        assert_eq!(measure_calibrated_line_width("abc", -1.0, None, None), None);
        assert_eq!(
            measure_calibrated_line_width("abc", f64::NAN, None, None),
            None
        );

        let long = measure_calibrated_line_width(
            "+veryLongMemberName: HashMap<String, Vec<usize>>",
            16.0,
            Some("Inter, sans-serif"),
            None,
        )
        .unwrap();
        assert!(
            long > 410.0 && long < 425.0,
            "unexpected calibrated width: {long}"
        );

        let regular = measure_calibrated_line_width("Abc", 16.0, Some("sans-serif"), None).unwrap();
        let bold =
            measure_calibrated_line_width("Abc", 16.0, Some("sans-serif"), Some("700")).unwrap();
        assert!((bold - regular * 1.06).abs() < 1e-9);

        let mono =
            measure_calibrated_line_width("iiii", 16.0, Some("JetBrains Mono, monospace"), None)
                .unwrap();
        assert!((mono - 4.0 * 0.60 * 16.0).abs() < 1e-9);

        let cjk = measure_calibrated_line_width("中文", 16.0, None, None).unwrap();
        assert!((cjk - 32.0).abs() < 1e-9);

        let combining = measure_calibrated_line_width("a\u{0301}", 16.0, None, None).unwrap();
        let base = measure_calibrated_line_width("a", 16.0, None, None).unwrap();
        assert!((combining - base).abs() < 1e-9);

        let with_cr = measure_calibrated_line_width("a\r", 16.0, None, None).unwrap();
        assert!((with_cr - base).abs() < 1e-9);
    }
}
