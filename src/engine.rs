use std::collections::VecDeque;
use std::fmt;
use std::sync::{Mutex, OnceLock};

use merman::{OperationControl, RenderOutput, RenderRequest, Renderer, SvgRequest};

const CACHE_CAPACITY: usize = 64;

/// Built-in Mermaid theme presets supported by Merman.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MermaidTheme {
    #[default]
    Default,
    Dark,
    Forest,
    Neutral,
    Base,
}

impl MermaidTheme {
    /// Parses a theme string (case-insensitive), falling back to `Default`.
    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "dark" => Self::Dark,
            "forest" => Self::Forest,
            "neutral" => Self::Neutral,
            "base" => Self::Base,
            _ => Self::Default,
        }
    }

    /// Returns the Mermaid init directive theme identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Dark => "dark",
            Self::Forest => "forest",
            Self::Neutral => "neutral",
            Self::Base => "base",
        }
    }
}

/// Output of a headless Mermaid-to-SVG render.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderedDiagram {
    /// Raw SVG markup produced by Merman.
    pub svg: String,
    /// Base64-encoded `data:image/svg+xml;base64,...` URI suitable for NSH `<Image>`.
    pub data_uri: String,
    /// Natural width in logical points extracted from the SVG `viewBox` or `width` attribute.
    pub width: f32,
    /// Natural height in logical points extracted from the SVG `viewBox` or `height` attribute.
    pub height: f32,
}

/// Errors that can occur while rendering a Mermaid diagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    EmptySource,
    NoDiagramDetected,
    Engine(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySource => write!(f, "Mermaid source is empty"),
            Self::NoDiagramDetected => write!(f, "Source did not contain a recognizable Mermaid diagram"),
            Self::Engine(msg) => write!(f, "Merman render error: {msg}"),
        }
    }
}

impl std::error::Error for RenderError {}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    source: String,
    theme: MermaidTheme,
}

fn cache() -> &'static Mutex<VecDeque<(CacheKey, RenderedDiagram)>> {
    static CACHE: OnceLock<Mutex<VecDeque<(CacheKey, RenderedDiagram)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(CACHE_CAPACITY)))
}

fn renderer() -> &'static Renderer {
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

/// Renders Mermaid source to SVG and a base64 `data:` URI, using an in-memory LRU cache.
pub fn render_mermaid_svg(
    source: &str,
    theme: MermaidTheme,
) -> Result<RenderedDiagram, RenderError> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err(RenderError::EmptySource);
    }

    let key = CacheKey {
        source: trimmed.to_owned(),
        theme,
    };

    if let Ok(mut guard) = cache().lock() {
        if let Some(pos) = guard.iter().position(|(k, _)| *k == key) {
            if let Some(entry) = guard.remove(pos) {
                let result = entry.1.clone();
                guard.push_back(entry);
                return Ok(result);
            }
        }
    }

    let rendered = render_mermaid_svg_uncached(trimmed, theme)?;

    if let Ok(mut guard) = cache().lock() {
        if guard.len() >= CACHE_CAPACITY {
            guard.pop_front();
        }
        guard.push_back((key, rendered.clone()));
    }

    Ok(rendered)
}

/// Renders Mermaid source to SVG without consulting or populating the LRU cache.
pub fn render_mermaid_svg_uncached(
    source: &str,
    theme: MermaidTheme,
) -> Result<RenderedDiagram, RenderError> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err(RenderError::EmptySource);
    }

    let prepared = prepare_source(trimmed, theme);
    let output = renderer()
        .render(RenderRequest::svg(
            &prepared,
            OperationControl::new(),
            SvgRequest::default(),
        ))
        .map_err(|err| RenderError::Engine(err.to_string()))?;

    let RenderOutput::Svg(Some(svg_output)) = output else {
        return Err(RenderError::NoDiagramDetected);
    };

    let svg = svg_output.svg().to_owned();
    let (width, height) = extract_svg_dimensions(&svg).unwrap_or((640.0, 360.0));
    let data_uri = format!("data:image/svg+xml;base64,{}", encode_base64(svg.as_bytes()));

    Ok(RenderedDiagram {
        svg,
        data_uri,
        width,
        height,
    })
}

/// Clears all entries from the in-memory diagram render cache.
pub fn clear_render_cache() {
    if let Ok(mut guard) = cache().lock() {
        guard.clear();
    }
}

/// Prepends a Mermaid `%%{init: {'theme': '...'}}%%` directive when a non-default
/// theme is requested and the source does not already define an init block.
pub(crate) fn prepare_source(source: &str, theme: MermaidTheme) -> String {
    if theme == MermaidTheme::Default || source.contains("%%{init:") {
        return source.to_owned();
    }
    format!("%%{{init: {{'theme': '{}'}}}}%%\n{}", theme.as_str(), source)
}

/// Extracts `(width, height)` from the opening `<svg ...>` tag's `viewBox` or
/// explicit `width` / `height` attributes.
pub(crate) fn extract_svg_dimensions(svg: &str) -> Option<(f32, f32)> {
    let start = svg.find("<svg")?;
    let end = svg[start..].find('>')? + start;
    let tag = &svg[start..=end];

    if let Some(vb) = extract_attr(tag, "viewBox") {
        let nums: Vec<f32> = vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            return Some((nums[2], nums[3]));
        }
    }

    let w = extract_attr(tag, "width").and_then(parse_svg_length);
    let h = extract_attr(tag, "height").and_then(parse_svg_length);
    match (w, h) {
        (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some((w, h)),
        _ => None,
    }
}

fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=");
    let idx = tag.find(&needle)? + needle.len();
    let rest = tag[idx..].trim_start();
    let quote = rest.as_bytes().first().copied()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let inner = &rest[1..];
    let end = inner.find(quote as char)?;
    Some(&inner[..end])
}

fn parse_svg_length(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    if trimmed.ends_with('%') {
        return None;
    }
    let numeric = trimmed
        .trim_end_matches("px")
        .trim_end_matches("pt")
        .trim();
    numeric.parse::<f32>().ok()
}

/// Minimal zero-dependency RFC 4648 base64 encoder for SVG `data:` URIs.
pub(crate) fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);

    let mut i = 0;
    while i + 3 <= input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
        i += 3;
    }

    let rem = input.len() - i;
    if rem == 1 {
        let n = (input[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push('=');
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_viewbox_dimensions() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 420.5 180"><g/></svg>"#;
        assert_eq!(extract_svg_dimensions(svg), Some((420.5, 180.0)));
    }

    #[test]
    fn falls_back_to_width_height_attributes() {
        let svg = r#"<svg width="320px" height="240px"></svg>"#;
        assert_eq!(extract_svg_dimensions(svg), Some((320.0, 240.0)));
    }

    #[test]
    fn ignores_percentage_dimensions() {
        let svg = r#"<svg width="100%" height="100%"></svg>"#;
        assert_eq!(extract_svg_dimensions(svg), None);
    }

    #[test]
    fn injects_theme_directive_once() {
        let src = "flowchart LR\n  A --> B";
        assert_eq!(
            prepare_source(src, MermaidTheme::Dark),
            "%%{init: {'theme': 'dark'}}%%\nflowchart LR\n  A --> B"
        );
        let custom = "%%{init: {'theme': 'forest'}}%%\nflowchart LR\n  A --> B";
        assert_eq!(prepare_source(custom, MermaidTheme::Dark), custom);
    }

    #[test]
    fn encodes_base64_correctly() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"<svg/>"), "PHN2Zy8+");
    }
}
