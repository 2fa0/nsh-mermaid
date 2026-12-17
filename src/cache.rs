//! Bounded in-memory LRU cache for rendered Mermaid diagrams with fast pre-hash lookup.
//!
//! Two ceilings bound it: [`CACHE_CAPACITY`] entries and [`CACHE_MAX_BYTES`] of estimated
//! payload. A diagram is stored as [`Arc<RenderedDiagram>`], so a hit hands the caller a
//! handle to the cached strings instead of copying the SVG and its base64 twin.

use std::collections::VecDeque;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

use crate::engine::RenderedDiagram;
use crate::options::{RenderOptions, SvgColorMode};
use crate::theme::{DiagramColors, MermaidTheme};

/// Maximum number of rendered diagrams retained in the in-memory LRU cache.
pub const CACHE_CAPACITY: usize = 64;

/// Maximum estimated payload retained in the in-memory LRU cache (16 MiB).
///
/// The estimate counts the source, the SVG and the base64 `data:` URI, which is what a hit
/// holds on to. Decoded images and host-side copies are not counted.
pub const CACHE_MAX_BYTES: usize = 16 * 1024 * 1024;

/// One entry may not take more than this share of [`CACHE_MAX_BYTES`], so a single wall-sized
/// diagram cannot evict every message above it in the transcript.
const MAX_ENTRY_SHARE: usize = CACHE_MAX_BYTES / 4;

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
///
/// Most `limits` remain excluded because they are re-checked against the cached output on hit.
/// `max_edges` is enforced by Merman during flowchart parsing and Merman 0.12.4 does not expose
/// an exact expanded edge count on `PreparedSource`, so `max_edges` is part of the cache key to
/// guarantee a strict edge budget can never receive a diagram admitted only by a looser budget.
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
    max_edges: Option<usize>,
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
        max_edges: options.limits.max_edges,
    }
}

fn key_hash(key: &ComparableKey<'_>) -> u64 {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

/// Computes a fast hash for `(source, options, limits)` so the render scheduler can bucket
/// identical in-flight requests without duplicating work.
pub(crate) fn in_flight_hash(source: &str, options: &RenderOptions) -> u64 {
    let key = comparable_key(source, options);
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    options.limits.hash(&mut hasher);
    hasher.finish()
}

/// Exact equality check for two in-flight requests (guards against hash collisions and
/// differing resource budgets).
pub(crate) fn same_in_flight_request(
    a_source: &str,
    a_options: &RenderOptions,
    b_source: &str,
    b_options: &RenderOptions,
) -> bool {
    a_options.limits == b_options.limits
        && comparable_key(a_source, a_options) == comparable_key(b_source, b_options)
}

struct CacheEntry {
    hash: u64,
    source: String,
    options: RenderOptions,
    diagram: Arc<RenderedDiagram>,
    /// Estimated payload, counted once when the entry is built.
    bytes: usize,
}

/// Inline size plus the strings retained by the cloned options.
///
/// The source, SVG and data URI are the bulk of an entry, but every entry also clones
/// `RenderOptions`, whose `font`, `custom_css` and palette strings can be large. Counting only
/// the payload let a 16 MiB budget hold noticeably more than 16 MiB.
fn options_bytes(options: &RenderOptions) -> usize {
    let string_bytes = |slot: &Option<String>| slot.as_ref().map_or(0, String::len);
    let mut bytes = std::mem::size_of::<RenderOptions>()
        + string_bytes(&options.font)
        + string_bytes(&options.svg_style.custom_css);
    if let Some(colors) = &options.colors {
        bytes += colors.bg.len() + colors.fg.len();
        for slot in [
            &colors.line,
            &colors.accent,
            &colors.muted,
            &colors.surface,
            &colors.border,
        ] {
            bytes += string_bytes(slot);
        }
    }
    bytes
}

fn payload_bytes(source: &str, options: &RenderOptions, diagram: &RenderedDiagram) -> usize {
    source.len() + options_bytes(options) + diagram.svg.len() + diagram.data_uri.len()
}

impl CacheEntry {
    fn matches(&self, hash: u64, key: &ComparableKey<'_>) -> bool {
        self.hash == hash && comparable_key(&self.source, &self.options) == *key
    }
}

/// The entries plus the payload total they add up to, so eviction never re-walks the queue.
#[derive(Default)]
struct Store {
    entries: VecDeque<CacheEntry>,
    total_bytes: usize,
}

impl Store {
    fn remove(&mut self, index: usize) -> Option<CacheEntry> {
        let entry = self.entries.remove(index)?;
        self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
        Some(entry)
    }

    fn pop_front(&mut self) -> bool {
        match self.entries.pop_front() {
            Some(entry) => {
                self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
                true
            }
            None => false,
        }
    }

    fn push(&mut self, entry: CacheEntry) {
        self.total_bytes += entry.bytes;
        self.entries.push_back(entry);
    }
}

fn store() -> &'static Mutex<Store> {
    static CACHE: OnceLock<Mutex<Store>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(Store {
            entries: VecDeque::with_capacity(CACHE_CAPACITY),
            total_bytes: 0,
        })
    })
}

/// Returns the cached diagram for this request, or `None`.
///
/// A hit moves the entry to the back of the queue, so it is the last to be evicted.
pub(crate) fn get(source: &str, options: &RenderOptions) -> Option<Arc<RenderedDiagram>> {
    let key = comparable_key(source, options);
    let hash = key_hash(&key);
    let mut guard = store().lock().ok()?;
    let pos = guard
        .entries
        .iter()
        .position(|entry| entry.matches(hash, &key))?;
    let entry = guard.remove(pos)?;
    let diagram = Arc::clone(&entry.diagram);
    guard.push(entry);
    Some(diagram)
}

/// Stores `diagram` for this request, evicting until both ceilings hold.
///
/// A diagram larger than [`MAX_ENTRY_SHARE`] is not stored at all: caching it would clear the
/// history around it for a single render. The returned handle is the entry's own.
pub(crate) fn insert(
    source: &str,
    options: &RenderOptions,
    diagram: Arc<RenderedDiagram>,
) -> Arc<RenderedDiagram> {
    let key = comparable_key(source, options);
    let bytes = payload_bytes(source, options, &diagram);
    if bytes > MAX_ENTRY_SHARE {
        return diagram;
    }
    let hash = key_hash(&key);
    let entry = CacheEntry {
        hash,
        source: source.to_owned(),
        options: options.clone(),
        diagram,
        bytes,
    };
    let Ok(mut guard) = store().lock() else {
        return entry.diagram;
    };
    if let Some(pos) = guard
        .entries
        .iter()
        .position(|existing| existing.matches(hash, &key))
    {
        guard.remove(pos);
    }
    while guard.entries.len() >= CACHE_CAPACITY || guard.total_bytes + entry.bytes > CACHE_MAX_BYTES
    {
        if !guard.pop_front() {
            break;
        }
    }
    let diagram = Arc::clone(&entry.diagram);
    guard.push(entry);
    diagram
}

/// Returns the current number of cached diagram entries.
pub fn render_cache_len() -> usize {
    store().lock().map(|g| g.entries.len()).unwrap_or(0)
}

/// Returns the estimated payload held by the cache, in bytes.
pub fn render_cache_bytes() -> usize {
    store().lock().map(|g| g.total_bytes).unwrap_or(0)
}

/// Clears all entries from the in-memory diagram render cache.
pub fn clear_render_cache() {
    if let Ok(mut guard) = store().lock() {
        guard.entries.clear();
        guard.total_bytes = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cache is process-global, so these tests take turns.
    fn lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn make_diagram(svg: &str) -> Arc<RenderedDiagram> {
        Arc::new(RenderedDiagram {
            svg: svg.to_owned(),
            data_uri: String::new(),
            width: 100.0,
            height: 50.0,
        })
    }

    #[test]
    fn evicts_least_recently_used_entry_after_hit_touch() {
        let _guard = lock();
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

    /// A diagram whose payload is close to `bytes`, so budget tests need no real renders.
    fn sized_diagram(bytes: usize) -> Arc<RenderedDiagram> {
        Arc::new(RenderedDiagram {
            svg: "s".repeat(bytes),
            data_uri: String::new(),
            width: 1.0,
            height: 1.0,
        })
    }

    fn megabyte() -> usize {
        1024 * 1024
    }

    #[test]
    fn the_byte_ceiling_evicts_before_the_entry_ceiling_does() {
        let _guard = lock();
        clear_render_cache();
        let options = RenderOptions::with_theme(MermaidTheme::ZincLight);
        // 1 MiB apiece: 17 of them are past CACHE_MAX_BYTES while well under CACHE_CAPACITY.
        for i in 0..17 {
            insert(&format!("byte-{i}"), &options, sized_diagram(megabyte()));
        }
        assert!(render_cache_bytes() <= CACHE_MAX_BYTES);
        assert!(
            render_cache_len() < CACHE_CAPACITY,
            "bytes, not entries, decide here"
        );
        assert_eq!(render_cache_len(), CACHE_MAX_BYTES / megabyte() - 1);
        assert!(
            get("byte-0", &options).is_none(),
            "the oldest entry pays for the newest one"
        );
        assert!(get("byte-16", &options).is_some());
        clear_render_cache();
        assert_eq!(render_cache_bytes(), 0);
    }

    #[test]
    fn one_wall_sized_diagram_does_not_clear_the_history() {
        let _guard = lock();
        clear_render_cache();
        let options = RenderOptions::with_theme(MermaidTheme::ZincLight);
        insert("small-a", &options, sized_diagram(1024));
        insert("small-b", &options, sized_diagram(1024));

        // Over a quarter of the budget: the render still hands the caller its handle, but the
        // entry is not stored and nothing else is evicted for it.
        let huge = insert("huge", &options, sized_diagram(MAX_ENTRY_SHARE + 1));
        assert_eq!(huge.svg.len(), MAX_ENTRY_SHARE + 1);
        assert_eq!(render_cache_len(), 2);
        assert!(get("small-a", &options).is_some());
        assert!(get("small-b", &options).is_some());
        assert!(get("huge", &options).is_none());
        clear_render_cache();
    }

    #[test]
    fn a_hit_shares_the_stored_diagram_instead_of_copying_it() {
        let _guard = lock();
        clear_render_cache();
        let options = RenderOptions::with_theme(MermaidTheme::ZincLight);
        let stored = insert("shared", &options, sized_diagram(64));
        let hit = get("shared", &options).expect("cached");
        assert!(
            Arc::ptr_eq(&stored, &hit),
            "a hit is the entry's own handle"
        );
        clear_render_cache();
    }

    #[test]
    fn replacing_a_key_keeps_the_byte_total_exact() {
        let _guard = lock();
        clear_render_cache();
        let options = RenderOptions::with_theme(MermaidTheme::ZincLight);
        insert("replace", &options, sized_diagram(1000));
        let first = render_cache_bytes();
        insert("replace", &options, sized_diagram(10));
        assert_eq!(render_cache_len(), 1);
        assert!(
            render_cache_bytes() + 990 == first,
            "the replaced entry's payload is subtracted, not just forgotten"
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
