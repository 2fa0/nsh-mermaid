//! PNG export behind the `png` feature: the same SVG the preview shows, rasterized without NSH.
//!
//! The preview is an NSH `<Image>` fed a `data:` URI, which NSH rasterizes with its own resvg.
//! Hosts without NSH — CLIs, build scripts, other languages — get the same picture here by
//! rasterizing the final SVG with resvg, so themes, transparent canvases, style overrides and
//! padding all match what the component draws.

use std::fmt;
use std::sync::OnceLock;

use resvg::{tiny_skia, usvg};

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
        }
    }
}

impl std::error::Error for PngError {}

/// System fonts are loaded once per process: loading them per diagram would dominate the cost.
fn font_resolver() -> &'static usvg::FontdbResolver {
    static FONTS: OnceLock<usvg::FontdbResolver> = OnceLock::new();
    FONTS.get_or_init(usvg::FontdbResolver::system)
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
    if scaled_width >= u32::MAX as f32 || scaled_height >= u32::MAX as f32 {
        return Err(PngError::TooLarge {
            width: u32::MAX,
            height: u32::MAX,
            pixels: u64::MAX,
        });
    }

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
        let (width, height) = target_size(self.width, self.height, scale)?;

        let resolvers = usvg::Resolvers {
            font: font_resolver(),
            ..Default::default()
        };
        let tree = usvg::Tree::from_str(&self.svg, &usvg::Options::default(), &resolvers)
            .map_err(|err| PngError::InvalidSvg(err.to_string()))?;

        let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or(PngError::Allocation)?;
        let transform = tiny_skia::Transform::from_scale(scale, scale);
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        pixmap
            .encode_png()
            .map_err(|err| PngError::Encode(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diagram(width: f32, height: f32, svg: &str) -> RenderedDiagram {
        RenderedDiagram {
            svg: svg.to_owned(),
            data_uri: String::new(),
            width,
            height,
        }
    }

    #[test]
    fn the_raster_follows_the_scale() {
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
            diagram(5000.0, 4000.0, "<svg/>").to_png(1.0),
            Err(PngError::TooLarge { .. })
        ));
    }
}
