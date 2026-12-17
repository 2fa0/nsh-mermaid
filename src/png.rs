//! PNG export behind the `png` feature: the same SVG the preview shows, rasterized without NSH.
//!
//! The preview is an NSH `<Image>` fed a `data:` URI, which NSH rasterizes with its own resvg.
//! Hosts without NSH — CLIs, build scripts, other languages — get the same picture here by
//! rasterizing the final SVG with resvg, so themes, transparent canvases, style overrides and
//! padding all match what the component draws.
//!
//! ```
//! use nsh_mermaid::{MermaidTheme, RenderOptions, render_mermaid};
//!
//! let diagram = render_mermaid(
//!     "flowchart LR\n  A[Input] --> B[Done]",
//!     &RenderOptions::with_theme(MermaidTheme::ZincLight),
//! )?;
//! let png = diagram.to_png(2.0)?;
//! assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! The scale multiplies both sides (rounded up) and a raster over [`MAX_PIXELS`] is refused
//! before allocating. Fonts come from the system; containers without a CJK face can add font
//! files through [`PngOptions`], and [`RenderedDiagram::missing_font_families`] reports the
//! families no face can serve.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use resvg::{tiny_skia, usvg};
use usvg::FontdbResolver;

use crate::engine::RenderedDiagram;

/// Largest raster this crate allocates, in pixels.
///
/// 16 MP is a 64 MB RGBA buffer; parsing and encoding add to the peak.
pub const MAX_PIXELS: u64 = 16_000_000;

/// Why a diagram could not be turned into a PNG.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PngError {
    /// The diagram has no usable size (zero, negative or not a number).
    InvalidSize,
    /// The scale is zero, negative, not a number, or not finite.
    InvalidScale,
    /// The scaled raster would exceed [`MAX_PIXELS`].
    TooLarge {
        width: u32,
        height: u32,
        pixels: u64,
    },
    /// resvg could not parse the SVG this crate produced.
    InvalidSvg(String),
    /// The rasterizer rejected the allocation.
    Allocation,
    /// Encoding the pixels as PNG failed.
    Encode(String),
    /// A `--font-file` style extra font could not be read.
    FontFile { path: PathBuf, message: String },
    /// The SVG uses CSS variables or `color-mix()`, which `resvg` does not resolve.
    CssVariables,
}

impl fmt::Display for PngError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSize => f.write_str("diagram has no usable size for PNG export"),
            Self::InvalidScale => f.write_str("PNG scale must be a finite positive number"),
            Self::TooLarge {
                width,
                height,
                pixels,
            } => write!(
                f,
                "PNG would be {width}x{height} ({pixels} pixels), over the {MAX_PIXELS}-pixel limit"
            ),
            Self::InvalidSvg(err) => write!(f, "PNG rasterizer rejected the SVG: {err}"),
            Self::Allocation => f.write_str("PNG raster could not be allocated"),
            Self::Encode(err) => write!(f, "PNG encoding failed: {err}"),
            Self::FontFile { path, message } => {
                write!(f, "cannot load font `{}`: {message}", path.display())
            }
            Self::CssVariables => f.write_str(
                "PNG export needs SvgColorMode::Resolved: resvg cannot resolve CSS variables or color-mix()",
            ),
        }
    }
}

impl std::error::Error for PngError {}

/// How a PNG is rasterized.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PngOptions {
    /// Extra font files, tried on top of the system fonts. For containers that ship no CJK
    /// font, where the fallback face would draw boxes.
    pub font_files: Vec<PathBuf>,
}

impl PngOptions {
    /// Adds font files, in the order they should be tried after the system fonts.
    pub fn with_font_files<I, P>(mut self, files: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        self.font_files = files.into_iter().map(Into::into).collect();
        self
    }
}

/// System fonts are loaded once per process: loading them per diagram would dominate the cost.
fn system_fonts() -> &'static Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
}

fn font_resolver() -> &'static FontdbResolver {
    static FONTS: OnceLock<FontdbResolver> = OnceLock::new();
    FONTS.get_or_init(|| FontdbResolver::new(|| Arc::clone(system_fonts())))
}

/// The system fonts plus `options.font_files`, or `None` when no extra file was asked for (the
/// cached system resolver is enough then).
fn database(options: &PngOptions) -> Result<Option<usvg::fontdb::Database>, PngError> {
    if options.font_files.is_empty() {
        return Ok(None);
    }
    let mut db = system_fonts().as_ref().clone();
    for path in &options.font_files {
        let bytes = std::fs::read(path).map_err(|err| PngError::FontFile {
            path: path.clone(),
            message: err.to_string(),
        })?;
        db.load_font_data(bytes);
    }
    Ok(Some(db))
}

/// One `font-family` declaration up to its CSS terminator, with `&quot;` / `&apos;` decoded.
fn declaration_value(after: &str) -> String {
    let mut value = String::new();
    let mut rest = after;
    while let Some(ch) = rest.chars().next() {
        if rest.starts_with("&quot;") || rest.starts_with("&apos;") {
            value.push(if rest.starts_with("&quot;") {
                '"'
            } else {
                '\''
            });
            rest = &rest[6..];
            continue;
        }
        if matches!(ch, ';' | '}' | '>' | '"') {
            break;
        }
        value.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    value
}

/// The font stacks the SVG asks for, in first-seen order: named families only, since a generic
/// family always resolves and would hide a missing face.
fn requested_font_stacks(svg: &str) -> Vec<Vec<String>> {
    const GENERIC: &[&str] = &[
        "sans-serif",
        "serif",
        "monospace",
        "cursive",
        "fantasy",
        "system-ui",
        "inherit",
        "initial",
        "unset",
    ];

    let mut stacks: Vec<Vec<String>> = Vec::new();
    let mut rest = svg;
    while let Some(at) = rest.find("font-family") {
        rest = &rest[at + "font-family".len()..];
        let Some(glue) = rest.find(['=', ':']) else {
            continue;
        };
        let after = &rest[glue + 1..];

        // `font-family="a, b"` ends at its quote; `font-family: a, b` (inside `style="…"`) ends
        // at `;`, `}` or the attribute's own quote, with inner quotes written as entities.
        let value = match after.trim_start().strip_prefix('"') {
            Some(quoted) => quoted
                .find('"')
                .map_or(quoted, |end| &quoted[..end])
                .to_string(),
            None => declaration_value(after),
        };

        let mut stack: Vec<String> = Vec::new();
        for name in value.split(',') {
            let name = name.trim().trim_matches(['"', '\'']).trim();
            if name.is_empty()
                || name.starts_with("var(")
                || GENERIC.contains(&name.to_ascii_lowercase().as_str())
            {
                continue;
            }
            stack.push(name.to_string());
        }
        if !stack.is_empty() && !stacks.contains(&stack) {
            stacks.push(stack);
        }
        rest = &rest[1..];
    }
    stacks
}

fn svg_uses_css_variables(svg: &str) -> bool {
    use quick_xml::Reader;
    use quick_xml::events::Event;

    let has_css_expr = |value: &str| value.contains("var(--") || value.contains("color-mix(");
    let attr_has_css_vars = |tag: &quick_xml::events::BytesStart<'_>| {
        tag.attributes().flatten().any(|attr| {
            matches!(
                attr.key.as_ref(),
                "style" | "fill" | "stroke" | "stop-color" | "color"
            ) && has_css_expr(attr.value.as_ref())
        })
    };

    let mut reader = Reader::from_str(svg);
    let mut style_depth: usize = 0;

    loop {
        match reader.read_event() {
            Ok(Event::Eof) | Err(_) => return false,
            Ok(Event::Start(tag)) => {
                if tag.local_name().as_ref().eq_ignore_ascii_case("style") {
                    style_depth += 1;
                }
                if attr_has_css_vars(&tag) {
                    return true;
                }
            }
            Ok(Event::Empty(tag)) => {
                if attr_has_css_vars(&tag) {
                    return true;
                }
            }
            Ok(Event::End(tag)) => {
                if tag.local_name().as_ref().eq_ignore_ascii_case("style") {
                    style_depth = style_depth.saturating_sub(1);
                }
            }
            Ok(Event::Text(text)) if style_depth > 0 && has_css_expr(text.as_ref()) => {
                return true;
            }
            _ => {}
        }
    }
}

fn target_size(width: f32, height: f32, scale: f32) -> Result<(u32, u32), PngError> {
    if !(width.is_finite() && height.is_finite()) || width <= 0.0 || height <= 0.0 {
        return Err(PngError::InvalidSize);
    }
    if !scale.is_finite() || scale <= 0.0 {
        return Err(PngError::InvalidScale);
    }

    let scaled_width = (width * scale).ceil();
    let scaled_height = (height * scale).ceil();
    if !(scaled_width.is_finite() && scaled_height.is_finite())
        || scaled_width < 1.0
        || scaled_height < 1.0
    {
        return Err(PngError::InvalidScale);
    }
    // Float-to-integer casts saturate each dimension independently.
    let width = scaled_width as u32;
    let height = scaled_height as u32;
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        return Err(PngError::TooLarge {
            width,
            height,
            pixels,
        });
    }
    Ok((width, height))
}

impl RenderedDiagram {
    /// Rasterizes the final SVG at `scale` and returns PNG bytes.
    ///
    /// The caller writes the file: the library never picks a path or overwrites one. A
    /// transparent diagram keeps its transparent background; an opaque one fills its canvas.
    pub fn to_png(&self, scale: f32) -> Result<Vec<u8>, PngError> {
        self.to_png_with(scale, &PngOptions::default())
    }

    /// [`Self::to_png`] with extra font files, for hosts whose system has no font for the
    /// diagram's labels.
    pub fn to_png_with(&self, scale: f32, options: &PngOptions) -> Result<Vec<u8>, PngError> {
        let (width, height) = target_size(self.width(), self.height(), scale)?;
        // Fail loudly: resvg would ignore `var()` / `color-mix()` and silently emit a chart
        // with missing fills instead of an error. Inspect only style blocks and attributes so
        // literal label text like `var(--bg)` inside `<text>` never triggers a false positive.
        if svg_uses_css_variables(self.svg()) {
            return Err(PngError::CssVariables);
        }

        // A resolver built from extra fonts lives for this call; without extras the cached
        // system resolver is reused.
        let custom;
        let fonts = match database(options)? {
            Some(db) => {
                custom = FontdbResolver::new(move || db);
                &custom
            }
            None => font_resolver(),
        };
        let resolvers = usvg::Resolvers {
            font: fonts,
            ..Default::default()
        };
        let tree = usvg::Tree::from_str(self.svg(), &usvg::Options::default(), &resolvers)
            .map_err(|err| PngError::InvalidSvg(err.to_string()))?;

        let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(PngError::Allocation)?;
        let transform = tiny_skia::Transform::from_scale(scale, scale);
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        pixmap
            .encode_png()
            .map_err(|err| PngError::Encode(err.to_string()))
    }

    /// The named font families the diagram asks for that no installed face serves, from the
    /// stacks that resolve to nothing.
    ///
    /// A stack counts only when *none* of its named families exists in the resolver (the system
    /// fonts plus `options.font_files`); the families of such a stack are returned once, in
    /// first-seen order, so one warning line can list them. Generic families such as
    /// `sans-serif` are ignored, since they always resolve and would hide the problem. This is
    /// the case in containers with no CJK font, where labels come out as boxes. Glyph coverage
    /// inside a face that does exist is not checked.
    pub fn missing_font_families(&self, options: &PngOptions) -> Vec<String> {
        let stacks = requested_font_stacks(self.svg());
        if stacks.is_empty() {
            return Vec::new();
        }

        let query = |db: &usvg::fontdb::Database, stack: &[String]| {
            stack.iter().any(|family| {
                db.query(&usvg::fontdb::Query {
                    families: &[usvg::fontdb::Family::Name(family)],
                    ..usvg::fontdb::Query::default()
                })
                .is_some()
            })
        };

        let custom = database(options).ok().flatten();
        let db = custom.as_ref().unwrap_or_else(|| system_fonts().as_ref());
        let mut missing: Vec<String> = Vec::new();
        for stack in stacks.into_iter().filter(|stack| !query(db, stack)) {
            for family in stack {
                if !missing.contains(&family) {
                    missing.push(family);
                }
            }
        }
        missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diagram(width: f32, height: f32, svg: &str) -> RenderedDiagram {
        RenderedDiagram::new(svg, width, height).expect("valid test diagram")
    }

    #[test]
    fn the_raster_follows_the_scale() {
        assert_eq!(
            target_size(5e9, 2., 1.),
            Err(PngError::TooLarge {
                width: u32::MAX,
                height: 2,
                pixels: 2 * u64::from(u32::MAX)
            })
        );
        assert_eq!(target_size(100.0, 50.0, 1.0).unwrap(), (100, 50));
        assert_eq!(target_size(100.0, 50.0, 1.5).unwrap(), (150, 75));
        assert_eq!(target_size(100.0, 50.0, 2.0).unwrap(), (200, 100));
        // Fractional sizes round up, so nothing is cropped.
        assert_eq!(target_size(100.4, 50.2, 1.0).unwrap(), (101, 51));
        assert_eq!(target_size(101.0, 51.0, 0.5).unwrap(), (51, 26));
    }

    #[test]
    fn bad_scales_and_sizes_are_rejected() {
        assert_eq!(target_size(100.0, 50.0, 0.0), Err(PngError::InvalidScale));
        assert_eq!(target_size(100.0, 50.0, -2.0), Err(PngError::InvalidScale));
        assert_eq!(
            target_size(100.0, 50.0, f32::NAN),
            Err(PngError::InvalidScale)
        );
        assert_eq!(
            target_size(100.0, 50.0, f32::INFINITY),
            Err(PngError::InvalidScale)
        );
        assert_eq!(target_size(0.0, 50.0, 1.0), Err(PngError::InvalidSize));
        assert_eq!(
            target_size(100.0, f32::NAN, 1.0),
            Err(PngError::InvalidSize)
        );
    }

    #[test]
    fn font_stacks_are_read_from_both_style_forms() {
        let svg = r#"<svg><text font-family="Inter, sans-serif" style="font-family: &quot;Noto Sans CJK SC&quot;, monospace">hi</text></svg>"#;
        let stacks = requested_font_stacks(svg);
        assert_eq!(stacks, [vec!["Inter"], vec!["Noto Sans CJK SC"]]);
    }

    #[test]
    fn a_stack_no_face_serves_is_reported() {
        let diagram = diagram(
            100.0,
            50.0,
            r#"<svg xmlns="http://www.w3.org/2000/svg"><text font-family="NoSuchFamilyXYZ, AlsoMissing, sans-serif">hi</text></svg>"#,
        );
        assert_eq!(
            diagram.missing_font_families(&PngOptions::default()),
            ["NoSuchFamilyXYZ", "AlsoMissing"]
        );
    }

    /// One family of the stack resolving is enough: the rest of the chain is a preference, not
    /// a set of fonts that must all exist.
    #[test]
    fn a_stack_with_one_served_family_is_quiet() {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        let Some(face) = db.faces().find(|face| !face.families.is_empty()) else {
            eprintln!("no system font on this host; skipping");
            return;
        };
        let family = face.families[0].0.clone();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><text font-family="AlsoMissing, {family}, sans-serif">hi</text></svg>"#
        );
        let diagram = diagram(100.0, 50.0, &svg);
        assert_eq!(
            diagram.missing_font_families(&PngOptions::default()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn an_unreadable_font_file_is_an_error_before_any_raster() {
        let diagram = diagram(100.0, 50.0, "<svg/>");
        let options = PngOptions::default().with_font_files(["/nonexistent/font.ttf"]);
        match diagram.to_png_with(1.0, &options) {
            Err(PngError::FontFile { path, .. }) => {
                assert_eq!(path.to_string_lossy(), "/nonexistent/font.ttf");
            }
            other => panic!("expected FontFile, got {other:?}"),
        }
    }

    /// A real font file from this machine, when it has one: proves the extra-font path is
    /// wired through, not just validated.
    #[test]
    fn an_extra_font_file_is_loaded_into_the_resolver() {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        let Some(path) = db.faces().find_map(|face| match &face.source {
            usvg::fontdb::Source::File(path) => Some(path.clone()),
            _ => None,
        }) else {
            eprintln!("no system font file on this host; skipping");
            return;
        };

        let diagram = diagram(
            100.0,
            50.0,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><text x="5" y="30" font-family="sans-serif">hi</text></svg>"#,
        );
        let options = PngOptions::default().with_font_files([path]);
        let png = diagram.to_png_with(1.0, &options).expect("png bytes");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn an_oversized_raster_is_refused_before_allocating() {
        let error = target_size(5000.0, 4000.0, 1.0).unwrap_err();
        match error {
            PngError::TooLarge {
                width,
                height,
                pixels,
            } => {
                assert_eq!((width, height), (5000, 4000));
                assert_eq!(pixels, 20_000_000);
            }
            other => panic!("expected TooLarge, got {other:?}"),
        }
        // And it is refused through the public entry point too, without touching the SVG.
        assert!(matches!(
            diagram(5000.0, 4000.0, r#"<svg fill="var(--bg)"/>"#).to_png(1.0),
            Err(PngError::TooLarge { .. })
        ));
    }
}
