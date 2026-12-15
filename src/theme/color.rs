//! Pure-Rust sRGB hex color parsing, normalization, luminance checks, and mixing.
//!
//! Replaces browser CSS `color-mix(in srgb, ...)` so derived themes render identically
//! under NSH's native `resvg` backend.

/// Parses a `#RGB` or `#RRGGBB` hex color into `(r, g, b)`.
pub fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
            Some((r * 17, g * 17, b * 17))
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some((r, g, b))
        }
        _ => None,
    }
}

/// Normalizes `#RGB` or `#RRGGBB` into lowercase `#rrggbb`.
pub fn normalize_hex(raw: &str) -> Option<String> {
    let (r, g, b) = parse_hex_rgb(raw)?;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// Parses `#RGB`, `#RGBA`, `#RRGGBB` or `#RRGGBBAA` into `(r, g, b, a)`.
///
/// The alpha channel is what VS Code / Shiki themes use for selection colors such as
/// `#264f7880`; [`parse_hex_rgb`] rejects those, so they need their own parser.
pub fn parse_hex_rgba(raw: &str) -> Option<(u8, u8, u8, u8)> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let byte_at = |range: std::ops::Range<usize>| -> Option<u8> {
        u8::from_str_radix(hex.get(range)?, 16).ok()
    };
    match hex.len() {
        3 => parse_hex_rgb(hex).map(|(r, g, b)| (r, g, b, 255)),
        4 => {
            let (r, g, b) = parse_hex_rgb(&hex[..3])?;
            let a = byte_at(3..4)?;
            Some((r, g, b, a * 17))
        }
        6 => parse_hex_rgb(hex).map(|(r, g, b)| (r, g, b, 255)),
        8 => {
            let (r, g, b) = parse_hex_rgb(&hex[..6])?;
            Some((r, g, b, byte_at(6..8)?))
        }
        _ => None,
    }
}

/// Normalizes any supported hex color into opaque lowercase `#rrggbb`.
///
/// A color with an alpha channel is composited over `bg` in sRGB space, which is what an
/// editor shows for a translucent selection color and what `resvg` would otherwise drop.
pub fn normalize_hex_or_strip_alpha(raw: &str, bg: &str) -> Option<String> {
    let (r, g, b, a) = parse_hex_rgba(raw)?;
    if a == 255 {
        return Some(format!("#{r:02x}{g:02x}{b:02x}"));
    }
    let (br, bg_c, bb) = parse_hex_rgb(bg).unwrap_or((255, 255, 255));
    let alpha = u32::from(a);
    let blend = |fg: u8, base: u8| -> u8 {
        ((u32::from(fg) * alpha + u32::from(base) * (255 - alpha) + 127) / 255) as u8
    };
    Some(format!(
        "#{:02x}{:02x}{:02x}",
        blend(r, br),
        blend(g, bg_c),
        blend(b, bb)
    ))
}

/// Pure-Rust equivalent of CSS `color-mix(in srgb, fg (weight*100)%, bg)`.
pub fn mix_hex(fg: &str, bg: &str, fg_weight: f32) -> String {
    let w = fg_weight.clamp(0.0, 1.0);
    let (fr, fg_c, fb) = parse_hex_rgb(fg).unwrap_or((39, 39, 42));
    let (br, bg_c, bb) = parse_hex_rgb(bg).unwrap_or((255, 255, 255));

    let blend = |a: u8, b: u8| -> u8 {
        ((a as f32) * w + (b as f32) * (1.0 - w))
            .round()
            .clamp(0.0, 255.0) as u8
    };

    format!(
        "#{:02x}{:02x}{:02x}",
        blend(fr, br),
        blend(fg_c, bg_c),
        blend(fb, bb)
    )
}

/// Converts an sRGB hex color into HSL: `(hue 0..360, saturation 0..1, lightness 0..1)`.
pub fn rgb_to_hsl(hex: &str) -> Option<(f32, f32, f32)> {
    let (r, g, b) = parse_hex_rgb(hex)?;
    let r = r as f32 / 255.0;
    let g = g as f32 / 255.0;
    let b = b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let lightness = (max + min) / 2.0;
    if (max - min).abs() < f32::EPSILON {
        return Some((0.0, 0.0, lightness));
    }

    let delta = max - min;
    let saturation = if lightness > 0.5 {
        delta / (2.0 - max - min)
    } else {
        delta / (max + min)
    };
    let hue = if max == r {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    Some((hue.rem_euclid(360.0), saturation, lightness))
}

/// Converts HSL (`hue 0..360, saturation 0..1, lightness 0..1`) into lowercase `#rrggbb`.
pub fn hsl_to_hex(hue: f32, saturation: f32, lightness: f32) -> String {
    let hue = hue.rem_euclid(360.0) / 360.0;
    let saturation = saturation.clamp(0.0, 1.0);
    let lightness = lightness.clamp(0.0, 1.0);

    let q = if lightness < 0.5 {
        lightness * (1.0 + saturation)
    } else {
        lightness + saturation - lightness * saturation
    };
    let p = 2.0 * lightness - q;
    let channel = |t: f32| -> f32 {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };

    let to_byte = |value: f32| (value * 255.0).round().clamp(0.0, 255.0) as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        to_byte(channel(hue + 1.0 / 3.0)),
        to_byte(channel(hue)),
        to_byte(channel(hue - 1.0 / 3.0))
    )
}

/// Derives a perceptually spread categorical palette from the theme accent.
///
/// Mermaid classes, pie charts, Git graphs, journeys, and chart series need
/// distinguishable hues; mixing the accent into the background alone (the
/// `beautiful-mermaid` mono derivation) collapses them into near-identical
/// grays. Gray accents fall back to a blue seed so every theme still gets a
/// usable categorical scale.
pub fn categorical_hexes(accent: &str, bg: &str, count: usize) -> Vec<String> {
    let (raw_hue, raw_saturation, _) = rgb_to_hsl(accent).unwrap_or((210.0, 0.6, 0.5));
    let (hue, saturation) = if raw_saturation < 0.25 {
        (210.0, 0.62)
    } else {
        (raw_hue, raw_saturation.clamp(0.5, 0.72))
    };

    let dark = is_dark_hex(bg);
    let base_lightness = if dark { 0.62 } else { 0.44 };
    let step = 360.0 / count.max(1) as f32;

    (0..count)
        .map(|index| {
            let hue = hue + step * index as f32;
            let lightness = base_lightness + if index % 2 == 0 { 0.03 } else { -0.03 };
            let saturation = (saturation + if index % 3 == 0 { 0.04 } else { 0.0 }).min(0.78);
            hsl_to_hex(hue, saturation, lightness)
        })
        .collect()
}

/// Blue used for chart series when the theme accent is too neutral to build a scale from.
pub const CHART_ACCENT_FALLBACK: &str = "#3b82f6";

/// Builds a same-hue scale of `count` series colors around `accent`.
///
/// Series 0 is the accent itself (or [`CHART_ACCENT_FALLBACK`] for a grey mono theme). Later
/// series alternate darker and lighter, each tier a little more shifted in hue, so a multi-series
/// chart reads as one color family instead of a rainbow. The direction flips on a dark canvas so
/// every shade stays visible.
pub fn monochromatic_series_hexes(accent: &str, bg: &str, count: usize) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    let (_, raw_saturation, _) = rgb_to_hsl(accent).unwrap_or((210.0, 0.6, 0.5));
    let colorful = raw_saturation >= 0.25 && normalize_hex(accent).is_some();
    let accent = if colorful {
        accent.to_string()
    } else {
        CHART_ACCENT_FALLBACK.to_string()
    };
    let (hue, saturation, _) = rgb_to_hsl(&accent).unwrap_or((210.0, 0.6, 0.5));
    let chart_saturation = saturation.clamp(0.55, 0.85);
    let dark_canvas = rgb_to_hsl(bg).is_some_and(|(_, _, lightness)| lightness < 0.5);

    let mut colors = Vec::with_capacity(count);
    colors.push(accent);
    for index in 1..count {
        let tier = index.div_ceil(2) as f32;
        let odd = index % 2 == 1;
        // On a dark canvas the first alternate has to be lighter, not darker.
        let darker = if dark_canvas { !odd } else { odd };
        let lightness = if darker {
            (48.0 - tier * 13.0).max(25.0) / 100.0
        } else {
            (55.0 + tier * 11.0).min(78.0) / 100.0
        };
        let hue_shift = if darker { -8.0 } else { 12.0 } * tier;
        colors.push(hsl_to_hex(hue + hue_shift, chart_saturation, lightness));
    }
    colors
}

/// Returns `true` if the hex color's perceived luminance is dark.
pub fn is_dark_hex(hex: &str) -> bool {
    let Some((r, g, b)) = parse_hex_rgb(hex) else {
        return false;
    };
    let luminance = 0.299 * (r as f32) + 0.587 * (g as f32) + 0.114 * (b as f32);
    luminance < 128.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_srgb_colors_accurately() {
        assert_eq!(mix_hex("#000000", "#ffffff", 0.5), "#808080");
        assert_eq!(mix_hex("#000000", "#ffffff", 0.0), "#ffffff");
        assert_eq!(mix_hex("#000000", "#ffffff", 1.0), "#000000");
        assert_eq!(mix_hex("#fff", "#000", 0.2), "#333333");
    }

    #[test]
    fn strips_alpha_by_compositing_over_the_background() {
        assert_eq!(
            normalize_hex_or_strip_alpha("#264f7880", "#000000"),
            Some("#13283c".to_string())
        );
        assert_eq!(
            normalize_hex_or_strip_alpha("#264f78", "#000000"),
            Some("#264f78".to_string())
        );
        assert_eq!(
            normalize_hex_or_strip_alpha("#0000", "#ffffff"),
            Some("#ffffff".to_string())
        );
        assert_eq!(parse_hex_rgba("#fff8"), Some((255, 255, 255, 136)));
        assert_eq!(normalize_hex_or_strip_alpha("nope", "#ffffff"), None);
    }

    #[test]
    fn detects_dark_and_light_backgrounds() {
        assert!(is_dark_hex("#18181B"));
        assert!(is_dark_hex("#1a1b26"));
        assert!(!is_dark_hex("#FFFFFF"));
        assert!(!is_dark_hex("#fdf6e3"));
    }

    #[test]
    fn converts_between_rgb_and_hsl() {
        let (hue, saturation, lightness) = rgb_to_hsl("#7aa2f7").expect("valid hex");
        assert!((hue - 220.0).abs() < 2.0, "unexpected hue {hue}");
        assert!(saturation > 0.8);
        assert!((lightness - 0.72).abs() < 0.05);

        assert_eq!(hsl_to_hex(0.0, 1.0, 0.5), "#ff0000");
        assert_eq!(hsl_to_hex(120.0, 1.0, 0.5), "#00ff00");
        assert_eq!(hsl_to_hex(240.0, 1.0, 0.5), "#0000ff");
        assert_eq!(hsl_to_hex(0.0, 0.0, 0.0), "#000000");
        assert_eq!(hsl_to_hex(0.0, 0.0, 1.0), "#ffffff");
    }

    #[test]
    fn chart_series_stay_in_one_hue_family_and_stay_visible() {
        let dark = monochromatic_series_hexes("#3b82f6", "#1a1b26", 6);
        assert_eq!(dark[0], "#3b82f6");
        assert_eq!(dark.len(), 6);
        // Dark canvas: the first alternate is lighter, so it stays visible on the dark ground.
        let (_, _, accent_lightness) = rgb_to_hsl(&dark[0]).unwrap();
        assert!(rgb_to_hsl(&dark[1]).unwrap().2 > accent_lightness);
        // Light canvas: the first alternate goes darker instead.
        let light = monochromatic_series_hexes("#3b82f6", "#ffffff", 4);
        assert!(rgb_to_hsl(&light[1]).unwrap().2 < rgb_to_hsl(&light[0]).unwrap().2);
        for color in &dark[1..] {
            let hue = rgb_to_hsl(color).unwrap().0;
            assert!(
                (hue - 220.0f32).abs() < 45.0 || (hue - 220.0 + 360.0).abs() < 45.0,
                "{color} drifted out of the blue family (hue {hue})"
            );
        }

        // A grey mono theme still gets a usable scale.
        let mono = monochromatic_series_hexes("#27272a", "#18181b", 3);
        assert_eq!(mono[0], CHART_ACCENT_FALLBACK);
        assert!(mono.iter().all(|color| normalize_hex(color).is_some()));
        assert_eq!(monochromatic_series_hexes("#7aa2f7", "#ffffff", 0).len(), 0);
    }

    #[test]
    fn categorical_palettes_are_distinct_and_contrast_with_the_canvas() {
        for bg in ["#1a1b26", "#d5d6db", "#18181b", "#ffffff"] {
            let palette = categorical_hexes("#7aa2f7", bg, 12);
            assert_eq!(palette.len(), 12);

            let mut unique = palette.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), 12, "categorical colors must be distinct");

            let dark_bg = is_dark_hex(bg);
            for color in palette {
                let (_, _, lightness) = rgb_to_hsl(&color).expect("valid generated hex");
                if dark_bg {
                    assert!(lightness > 0.45, "{color} is too dark on {bg}");
                } else {
                    assert!(lightness < 0.6, "{color} is too light on {bg}");
                }
            }
        }

        // Gray accents (zinc) still fall back to a usable color scale.
        let gray = categorical_hexes("#27272a", "#18181b", 8);
        assert_eq!(gray.len(), 8);
        assert!(gray.iter().all(|color| {
            let (_, saturation, _) = rgb_to_hsl(color).unwrap();
            saturation > 0.4
        }));
    }
}
