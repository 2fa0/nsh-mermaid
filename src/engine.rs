//! Thin, readable Mermaid rendering pipeline backed by Merman:
//! `cache lookup -> source parsing with theme defaults -> merman SVG -> canvas polish -> style overrides -> base64 data URI`.

use std::sync::OnceLock;

use svgtypes::Color;

use merman::model::MermaidConfig;
use merman::svg::SvgPipeline;
use merman::{
    LayoutBackend, OperationControl, PrepareSourceRequest, PreparedSource, Renderer, SvgRequest,
};

use crate::cache;
pub use crate::cache::clear_render_cache;
pub use crate::error::RenderError;
use crate::options::RenderOptions;
use crate::preprocess::{DiagramType, detect_diagram_type, parse_input};
use crate::svg::canvas::try_apply_svg_canvas;
use crate::svg::{
    apply_svg_styles, encode_svg_data_uri, recolor_family_defaults, remove_chart_background,
};
pub use crate::theme::MermaidTheme;
use crate::theme::ResolvedPalette;
use crate::theme::directive::render_config_json;

/// Output of a headless Mermaid-to-SVG render.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderedDiagram {
    /// Raw SVG markup produced by Merman (with optional canvas padding, backdrop, and style overrides).
    pub svg: String,
    /// Base64-encoded `data:image/svg+xml;base64,...` URI suitable for NSH `<Image>`.
    pub data_uri: String,
    /// Natural width in logical points extracted from the SVG `viewBox` or `width` attribute.
    pub width: f32,
    /// Natural height in logical points extracted from the SVG `viewBox` or `height` attribute.
    pub height: f32,
}

pub(crate) fn renderer() -> &'static Renderer {
    static RENDERER: OnceLock<Renderer> = OnceLock::new();
    RENDERER.get_or_init(|| {
        #[cfg(feature = "fast")]
        {
            Renderer::fast()
        }
        #[cfg(not(feature = "fast"))]
        {
            Renderer::new()
        }
    })
}

/// Renders Mermaid source to SVG and a base64 `data:` URI using full [`RenderOptions`]
/// and the in-memory LRU cache.
pub fn render_mermaid(
    source: &str,
    options: &RenderOptions,
) -> Result<RenderedDiagram, RenderError> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err(RenderError::EmptySource);
    }

    if let Some(hit) = cache::get(trimmed, options) {
        return Ok(hit);
    }

    let rendered = render_mermaid_uncached(trimmed, options)?;
    cache::insert(trimmed, options, rendered.clone());
    Ok(rendered)
}

/// Renders Mermaid source to SVG using full [`RenderOptions`] without consulting or populating the cache.
pub fn render_mermaid_uncached(
    source: &str,
    options: &RenderOptions,
) -> Result<RenderedDiagram, RenderError> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err(RenderError::EmptySource);
    }

    let palette = options.resolved_palette();
    // One place decides what gets parsed and in which order (see `preprocess::parse_input`).
    let input = parse_input(trimmed).ok_or(RenderError::EmptySource)?;
    let family = detect_diagram_type(trimmed);
    let use_dagre = family == DiagramType::Flowchart
        && [options.node_spacing, options.layer_spacing]
            .into_iter()
            .flatten()
            .any(|spacing| spacing.is_finite() && spacing > 0.0);
    let configured = renderer_with_defaults(options, palette.as_ref(), family, use_dagre)?;
    let mut engine = configured.as_ref().unwrap_or_else(|| renderer());
    let prepare = |source: &str| prepare_svg(engine, source);
    let mut rendered_source = input.first();
    let mut prepared = match prepare(rendered_source) {
        Ok(prepared) => prepared,
        Err(original) => match input.second() {
            Some(decoded) => {
                rendered_source = decoded;
                prepare(rendered_source).map_err(|_| original)?
            }
            None => return Err(original),
        },
    };

    // A source-owned theme selects its own colors. Keep host font/layout defaults.
    let source_theme;
    if palette.is_some()
        && prepared.metadata().config.get_str("theme").is_some()
        && prepared.metadata().effective_config.get_str("theme") != Some("base")
    {
        let mut source_options = options.clone();
        source_options.theme = MermaidTheme::Default;
        source_theme = renderer_with_defaults(&source_options, None, family, use_dagre)?;
        engine = source_theme.as_ref().unwrap_or_else(|| renderer());
        prepared = prepare_svg(engine, rendered_source)?;
    }

    // NSH rasterizes with resvg, which drops HTML labels in foreignObject.
    let request = SvgRequest::default().with_pipeline(SvgPipeline::resvg_safe());
    #[cfg(feature = "fast")]
    let request = if !use_dagre && prepared.metadata().config.get("flowchart").is_none() {
        request
            .with_auto_output_profile()
            .with_preferred_shoal_layout()
    } else {
        request
    };
    let svg = engine
        .render_prepared_svg_data(&prepared, request, OperationControl::new())
        .map_err(|err| RenderError::Engine(err.to_string()))?;

    let config = &prepared.metadata().effective_config;
    let uses_palette = palette.is_some() && config.get_str("theme") == Some("base");
    let background = (!options.transparent).then(|| {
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
    let svg = if let Some(palette) = palette.as_ref().filter(|_| uses_palette) {
        recolor_family_defaults(
            &svg,
            detect_diagram_type(rendered_source),
            palette,
            rendered_source,
        )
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
    let mut style = options.svg_style.clone();
    // XY chart font sizes are already resolved per role during layout.
    if family == DiagramType::XYChart {
        style.font_size = None;
    }
    let svg = apply_svg_styles(&svg, &style);
    let data_uri = encode_svg_data_uri(&svg);

    Ok(RenderedDiagram {
        svg,
        data_uri,
        width,
        height,
    })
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

fn prepare_svg(renderer: &Renderer, source: &str) -> Result<PreparedSource, RenderError> {
    renderer
        .prepare_source(PrepareSourceRequest::new(source, OperationControl::new()))
        .map_err(|err| match err {
            merman::RenderError::NoDiagram => RenderError::NoDiagramDetected,
            err => RenderError::Engine(err.to_string()),
        })?
        .ok_or(RenderError::NoDiagramDetected)
}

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
    if theme_defaults.is_none() && font_size.is_none() && !use_dagre {
        return Ok(None);
    }

    let mut defaults = match theme_defaults {
        Some(json) => MermaidConfig::from_value(
            serde_json::from_str(&json).map_err(|err| RenderError::Engine(err.to_string()))?,
        ),
        None => MermaidConfig::empty_object(),
    };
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

    let builder = Renderer::builder().with_site_config(defaults);
    // The default flowchart layout uses fixed spacing in Merman 0.12.4.
    // A source-owned backend still takes precedence over this site default.
    let builder = if use_dagre {
        builder.with_default_layout(LayoutBackend::Dagre)
    } else {
        builder
    };
    builder
        .build()
        .map(Some)
        .map_err(|err| RenderError::Engine(err.to_string()))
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
