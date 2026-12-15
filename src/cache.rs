//! Bounded in-memory LRU cache for rendered Mermaid diagrams with fast pre-hash lookup.

use std::collections::VecDeque;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Mutex, OnceLock};

use crate::engine::RenderedDiagram;
use crate::options::{RenderOptions, SvgColorMode};
use crate::theme::{DiagramColors, MermaidTheme};

/// Maximum number of rendered diagrams retained in the in-memory LRU cache.
pub const CACHE_CAPACITY: usize = 64;

/// Normalizes `-0.0` to `0.0` and collapses distinct NaN bit patterns so
/// semantically identical float options always share a cache key.
#[inline]
fn canonical_f32_bits(value: f32) -> u32 {
    if value == 0.0 {
        0.0f32.to_bits()
    } else if value.is_nan() {
        f32::NAN.to_bits()
    } else {
        value.to_bits()
    }
}

/// Normalized view of a request, used for both hashing and equality.
///
/// `padding` is keyed raw, not resolved: two requests that differ only in "unset" versus an
/// explicit value must never share an entry, because the native chart pipeline resolves the
/// default to 16px while the Merman pipeline resolves it to 0 for a classic theme. Keying the
/// resolved value merged those two renders and the second request got the first one's canvas.
#[derive(Debug, PartialEq, Eq, Hash)]
struct ComparableKey<'a> {
    source: &'a str,
    theme: MermaidTheme,
    colors: Option<&'a DiagramColors>,
    font: Option<&'a str>,
    transparent: bool,
    padding_bits: Option<u32>,
    node_spacing_bits: Option<u32>,
    layer_spacing_bits: Option<u32>,
    custom_css: Option<&'a str>,
    stroke_width_bits: Option<u32>,
    border_radius_bits: Option<u32>,
    font_size_bits: Option<u32>,
    font_weight: Option<u16>,
    opacity_bits: Option<u32>,
    color_mode: SvgColorMode,
    interactive: bool,
    xychart_native: bool,
}

fn comparable_key<'a>(source: &'a str, options: &'a RenderOptions) -> ComparableKey<'a> {
    let theme = options.theme.resolve(false);
    let style = &options.svg_style;
    ComparableKey {
        source,
        theme,
        colors: options.colors.as_ref(),
        font: options.font.as_deref(),
        transparent: options.transparent,
        padding_bits: options.padding.map(canonical_f32_bits),
        node_spacing_bits: options.node_spacing.map(canonical_f32_bits),
        layer_spacing_bits: options.layer_spacing.map(canonical_f32_bits),
        custom_css: style.custom_css.as_deref(),
        stroke_width_bits: style.stroke_width.map(canonical_f32_bits),
        border_radius_bits: style.border_radius.map(canonical_f32_bits),
        font_size_bits: style.font_size.map(canonical_f32_bits),
        font_weight: style.font_weight,
        opacity_bits: style.opacity.map(canonical_f32_bits),
        color_mode: options.color_mode,
        interactive: options.interactive,
        xychart_native: options.xychart_native,
    }
}

fn key_hash(key: &ComparableKey<'_>) -> u64 {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

struct CacheEntry {
    hash: u64,
    source: String,
    options: RenderOptions,
    diagram: RenderedDiagram,
}

impl CacheEntry {
    fn matches(&self, hash: u64, key: &ComparableKey<'_>) -> bool {
        self.hash == hash && comparable_key(&self.source, &self.options) == *key
    }
}

fn store() -> &'static Mutex<VecDeque<CacheEntry>> {
    static CACHE: OnceLock<Mutex<VecDeque<CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(CACHE_CAPACITY)))
}

pub(crate) fn get(source: &str, options: &RenderOptions) -> Option<RenderedDiagram> {
    let key = comparable_key(source, options);
    let hash = key_hash(&key);
    let mut guard = store().lock().ok()?;
    let pos = guard.iter().position(|entry| entry.matches(hash, &key))?;
    let entry = guard.remove(pos)?;
    let result = entry.diagram.clone();
    guard.push_back(entry);
    Some(result)
}

pub(crate) fn insert(source: &str, options: &RenderOptions, diagram: RenderedDiagram) {
    let key = comparable_key(source, options);
    let hash = key_hash(&key);
    if let Ok(mut guard) = store().lock() {
        if let Some(pos) = guard.iter().position(|entry| entry.matches(hash, &key)) {
            guard.remove(pos);
        } else if guard.len() >= CACHE_CAPACITY {
            guard.pop_front();
        }
        guard.push_back(CacheEntry {
            hash,
            source: source.to_owned(),
            options: options.clone(),
            diagram,
        });
    }
}

/// Returns the current number of cached diagram entries.
pub fn render_cache_len() -> usize {
    store().lock().map(|g| g.len()).unwrap_or(0)
}

/// Clears all entries from the in-memory diagram render cache.
pub fn clear_render_cache() {
    if let Ok(mut guard) = store().lock() {
        guard.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_diagram(svg: &str) -> RenderedDiagram {
        RenderedDiagram {
            svg: svg.to_owned(),
            data_uri: String::new(),
            width: 100.0,
            height: 50.0,
        }
    }

    #[test]
    fn evicts_least_recently_used_entry_after_hit_touch() {
        clear_render_cache();
        let options = RenderOptions::with_theme(MermaidTheme::ZincLight);
        insert("lru-0", &options, make_diagram("svg-0"));
        insert("lru-1", &options, make_diagram("svg-1"));

        // Touch k0 so k1 becomes the least recently used entry
        assert_eq!(get("lru-0", &options).unwrap().svg, "svg-0");

        for i in 2..=CACHE_CAPACITY {
            insert(&format!("lru-{i}"), &options, make_diagram("svg"));
        }

        assert_eq!(render_cache_len(), CACHE_CAPACITY);
        assert!(
            get("lru-0", &options).is_some(),
            "recently touched k0 must stay cached"
        );
        assert!(
            get("lru-1", &options).is_none(),
            "untouched k1 must be evicted first"
        );
        clear_render_cache();
    }

    #[test]
    fn canonicalizes_negative_zero_and_nan_bits() {
        assert_eq!(canonical_f32_bits(-0.0), canonical_f32_bits(0.0));
        assert_eq!(
            canonical_f32_bits(f32::NAN),
            canonical_f32_bits(f32::from_bits(0x7fc0_0001))
        );
    }
}
