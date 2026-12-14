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
