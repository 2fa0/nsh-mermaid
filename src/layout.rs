//! Display sizing for diagrams that must fit a narrow host container.
//!
//! Natural SVG dimensions scale down to fit the bounds given, never up: a 200 × 100 diagram
//! inside a 600-point window keeps its size instead of being blown up to 1200 wide.

/// Bounds a host offers for one diagram, in logical points.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DisplayBounds {
    /// Scale the diagram down to fit; `false` keeps the explicit or natural size as is.
    pub fit_contain: bool,
    /// Explicit width.
    pub width: Option<f32>,
    /// Explicit height.
    pub height: Option<f32>,
    /// Upper bound on the width, used when [`Self::fit_contain`] is set.
    pub max_width: Option<f32>,
    /// Upper bound on the height, used when [`Self::fit_contain`] is set.
    pub max_height: Option<f32>,
}

/// Why a size could not be computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeError {
    /// The diagram's own size is zero, negative, or not a number.
    InvalidNaturalSize,
}

impl std::fmt::Display for SizeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("diagram has no usable natural size")
    }
}

impl std::error::Error for SizeError {}

/// A bound only counts when it is a finite positive number.
fn usable(bound: Option<f32>) -> Option<f32> {
    bound.filter(|value| value.is_finite() && *value > 0.0)
}

fn smaller(a: Option<f32>, b: Option<f32>) -> Option<f32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (bound, None) | (None, bound) => bound,
    }
}

/// The size to draw at.
///
/// Outside fit mode the explicit size wins over the natural one and bounds are ignored, which
/// is what 0.3.0 did. In fit mode the scale is the smallest of 1, the available width over the
/// natural width, and the available height over the natural height; a direction without any
/// bound does not constrain anything. When a direction has both an explicit size and a cap, the
/// smaller one is available.
pub fn display_size(
    natural_width: f32,
    natural_height: f32,
    bounds: &DisplayBounds,
) -> Result<(f32, f32), SizeError> {
    let natural = natural_width.is_finite()
        && natural_height.is_finite()
        && natural_width > 0.0
        && natural_height > 0.0;
    if !natural {
        return Err(SizeError::InvalidNaturalSize);
    }

    if !bounds.fit_contain {
        return Ok((
            usable(bounds.width).unwrap_or(natural_width),
            usable(bounds.height).unwrap_or(natural_height),
        ));
    }

    let available_width = smaller(usable(bounds.width), usable(bounds.max_width));
    let available_height = smaller(usable(bounds.height), usable(bounds.max_height));

    let mut scale = 1.0f32;
    if let Some(width) = available_width {
        scale = scale.min(width / natural_width);
    }
    if let Some(height) = available_height {
        scale = scale.min(height / natural_height);
    }

    Ok((natural_width * scale, natural_height * scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(max_width: Option<f32>, max_height: Option<f32>) -> DisplayBounds {
        DisplayBounds {
            fit_contain: true,
            width: None,
            height: None,
            max_width,
            max_height,
        }
    }

    #[test]
    fn a_wide_diagram_fits_the_window_width() {
        let size = display_size(2000.0, 1000.0, &bounds(Some(600.0), None)).unwrap();
        assert_eq!(size, (600.0, 300.0));
    }

    #[test]
    fn a_height_cap_wins_when_it_is_the_tighter_one() {
        let size = display_size(2000.0, 1000.0, &bounds(Some(600.0), Some(200.0))).unwrap();
        assert_eq!(size, (400.0, 200.0));
    }

    #[test]
    fn a_small_diagram_is_never_enlarged() {
        let size = display_size(200.0, 100.0, &bounds(Some(600.0), Some(600.0))).unwrap();
        assert_eq!(size, (200.0, 100.0));
    }

    #[test]
    fn invalid_bounds_are_ignored() {
        for bad in [0.0, -10.0, f32::NAN, f32::INFINITY] {
            let size = display_size(2000.0, 1000.0, &bounds(Some(bad), None)).unwrap();
            assert_eq!(size, (2000.0, 1000.0), "bound {bad} must not constrain");
        }
    }

    #[test]
    fn a_direction_without_bounds_does_not_constrain() {
        let size = display_size(2000.0, 1000.0, &bounds(None, None)).unwrap();
        assert_eq!(size, (2000.0, 1000.0));
    }

    #[test]
    fn an_explicit_size_and_a_cap_take_the_smaller_one() {
        let mut bounds = bounds(Some(600.0), None);
        bounds.width = Some(300.0);
        assert_eq!(
            display_size(2000.0, 1000.0, &bounds).unwrap(),
            (300.0, 150.0)
        );
    }

    #[test]
    fn a_diagram_without_a_natural_size_is_an_error() {
        for size in [
            (0.0, 100.0),
            (-1.0, 100.0),
            (f32::NAN, 100.0),
            (100.0, f32::INFINITY),
        ] {
            assert_eq!(
                display_size(size.0, size.1, &bounds(Some(600.0), None)),
                Err(SizeError::InvalidNaturalSize)
            );
        }
    }

    #[test]
    fn without_fit_the_explicit_size_wins_and_bounds_are_ignored() {
        let bounds = DisplayBounds {
            fit_contain: false,
            width: Some(512.0),
            height: None,
            max_width: Some(100.0),
            max_height: Some(100.0),
        };
        assert_eq!(
            display_size(2000.0, 1000.0, &bounds).unwrap(),
            (512.0, 1000.0)
        );
    }

    #[test]
    fn invalid_explicit_dimensions_fall_back_to_natural_size() {
        for value in [f32::NAN, f32::INFINITY, -1., 0.] {
            let bounds = DisplayBounds {
                width: Some(value),
                height: Some(value),
                ..Default::default()
            };
            assert_eq!(display_size(32., 16., &bounds), Ok((32., 16.)));
        }
    }
}
