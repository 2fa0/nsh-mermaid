//! 2D character + semantic-role canvas for Unicode / pure-ASCII box-drawing diagrams.

use std::collections::HashMap;

use super::ansi::{AsciiTheme, CharRole, ColorMode, NormalizedThemeColors, colorize_line_into};

/// Sentinel stored in the trailing cell of a double-width (CJK / fullwidth) character.
pub(crate) const WIDE_CONT: char = '\0';

/// Returns the monospace terminal display width (`0`, `1`, or `2`) of a Unicode scalar.
pub(crate) fn char_display_width(ch: char) -> usize {
    let cp = ch as u32;
    if cp == 0
        || ch.is_control()
        || matches!(cp, 0x0300..=0x036F | 0x200B..=0x200D | 0xFE00..=0xFE0F)
    {
        return 0;
    }
    if matches!(
        cp,
        0x1100..=0x115F
            | 0x2329..=0x232A
            | 0x2E80..=0x303E
            | 0x3040..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1FAFF
            | 0x20000..=0x3FFFD
    ) {
        2
    } else {
        1
    }
}

/// Zero-width characters that belong to the glyph before them: combining marks, variation
/// selectors and joiners. Other zero-width code points (control characters) carry no text.
fn is_zero_width_mark(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x200B..=0x200D
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0xE0100..=0xE01EF
    )
}

/// Returns the total monospace terminal display width of `s`.
pub(crate) fn str_display_width(s: &str) -> usize {
    s.chars().map(char_display_width).sum()
}

/// Box-drawing glyph set for either Unicode (`┌─┐│└─┘`) or pure ASCII (`+-+|+-+`).
#[derive(Debug, Clone, Copy)]
pub struct Glyphs {
    pub tl: char,
    pub tr: char,
    pub bl: char,
    pub br: char,
    pub h: char,
    pub v: char,
    pub h_dash: char,
    pub div_l: char,
    pub div_r: char,
    pub arrow_r: char,
    pub arrow_l: char,
    pub arrow_d: char,
    pub arrow_u: char,
    pub tee_d: char,
}

impl Glyphs {
    pub const UNICODE: Self = Self {
        tl: '┌',
        tr: '┐',
        bl: '└',
        br: '┘',
        h: '─',
        v: '│',
        h_dash: '┄',
        div_l: '├',
        div_r: '┤',
        arrow_r: '►',
        arrow_l: '◄',
        arrow_d: '▼',
        arrow_u: '▲',
        tee_d: '┬',
    };

    pub const ASCII: Self = Self {
        tl: '+',
        tr: '+',
        bl: '+',
        br: '+',
        h: '-',
        v: '|',
        h_dash: '.',
        div_l: '+',
        div_r: '+',
        arrow_r: '>',
        arrow_l: '<',
        arrow_d: 'v',
        arrow_u: '^',
        tee_d: '+',
    };

    pub fn for_mode(use_ascii: bool) -> Self {
        if use_ascii {
            Self::ASCII
        } else {
            Self::UNICODE
        }
    }
}

/// Auto-growing 2D character canvas paired with per-cell [`CharRole`] tags.
///
/// Growth is bounded by [`AsciiCanvas::MAX_CELLS`] and [`AsciiCanvas::MAX_DIMENSION`]. A write
/// that would cross either limit is dropped rather than allocating past the budget; charts check
/// their text width up front so a dropped write means a refused render, not a clipped one.
#[derive(Debug, Clone)]
pub struct AsciiCanvas {
    rows: Vec<Vec<char>>,
    roles: Vec<Vec<Option<CharRole>>>,
    /// Combining marks, variation selectors and joiners sparsely keyed by `(x, y)`.
    marks: HashMap<(usize, usize), String>,
    /// Deduplicated per-cell hex color palette; stored indices are 1-based (`0` = none).
    hex_palette: Vec<String>,
    /// Reverse lookup into `hex_palette` for O(1) color interning.
    hex_lookup: HashMap<String, u32>,
    /// Lazily allocated per-cell palette indices (`0` = no override, `i` = `hex_palette[i - 1]`).
    hexes: Vec<Vec<u32>>,
    /// Cells currently allocated in one layer, summed over the rows.
    cells: usize,
}

impl AsciiCanvas {
    /// Cell budget (2,000,000 cells): at 5 bytes per uncolored cell (`char` + `Option<CharRole>`)
    /// or 9 bytes per densely colored cell (+ `u32` palette index), keeping base canvas storage
    /// within ~10–18 MB while preserving the existing dimension and cell contract.
    pub const MAX_CELLS: usize = 2_000_000;
    /// Largest width or height, so one absurd dimension cannot hide behind a small other one.
    pub const MAX_DIMENSION: usize = 16_384;

    /// A canvas within [`AsciiCanvas::MAX_CELLS`], or `None` when the request is too large.
    ///
    /// Callers that size a canvas from untrusted input should use this instead of [`Self::new`].
    pub fn try_new(width: usize, height: usize) -> Option<Self> {
        if width > Self::MAX_DIMENSION || height > Self::MAX_DIMENSION {
            return None;
        }
        if width.checked_mul(height)? > Self::MAX_CELLS {
            return None;
        }
        Some(Self::new(width, height))
    }

    pub fn new(width: usize, height: usize) -> Self {
        Self {
            rows: vec![vec![' '; width]; height],
            roles: vec![vec![None; width]; height],
            marks: HashMap::new(),
            hex_palette: Vec::new(),
            hex_lookup: HashMap::new(),
            hexes: Vec::new(),
            cells: width.saturating_mul(height),
        }
    }

    /// Grows the canvas so `(x, y)` exists, within the dimension and cell budgets.
    ///
    /// Returns `false` when the cell cannot be represented without crossing a limit; callers then
    /// drop the write. A long label used to grow a row past 16,384 columns regardless of the
    /// budget enforced by [`Self::try_new`].
    fn ensure_size(&mut self, x: usize, y: usize) -> bool {
        if x >= Self::MAX_DIMENSION || y >= Self::MAX_DIMENSION {
            return false;
        }
        if y >= self.rows.len() {
            self.rows.resize_with(y + 1, Vec::new);
            self.roles.resize_with(y + 1, Vec::new);
        }
        if x >= self.rows[y].len() {
            let added = x + 1 - self.rows[y].len();
            if self.cells.saturating_add(added) > Self::MAX_CELLS {
                return false;
            }
            self.cells += added;
            self.rows[y].resize(x + 1, ' ');
            self.roles[y].resize(x + 1, None);
        }
        true
    }

    #[inline]
    fn clear_mark(&mut self, x: usize, y: usize) {
        if !self.marks.is_empty() {
            self.marks.remove(&(x, y));
        }
    }

    #[inline]
    fn clear_hex(&mut self, x: usize, y: usize) {
        if let Some(row) = self.hexes.get_mut(y)
            && let Some(cell) = row.get_mut(x)
        {
            *cell = 0;
        }
    }

    fn intern_hex(&mut self, hex: &str) -> u32 {
        if let Some(&idx) = self.hex_lookup.get(hex) {
            return idx;
        }
        let idx = u32::try_from(self.hex_palette.len() + 1).expect("hex palette overflow");
        let owned = hex.to_string();
        self.hex_palette.push(owned.clone());
        self.hex_lookup.insert(owned, idx);
        idx
    }

    #[inline]
    fn hex_at(&self, x: usize, y: usize) -> Option<&str> {
        let idx = *self.hexes.get(y)?.get(x)?;
        if idx == 0 {
            None
        } else {
            self.hex_palette.get((idx - 1) as usize).map(String::as_str)
        }
    }

    /// Empties one cell, taking along any wide glyph it is part of.
    ///
    /// A leftover continuation cell is skipped when rendering, so the text to its right would
    /// slide one column left: the pair has to go together.
    fn erase(&mut self, x: usize, y: usize) {
        if y >= self.rows.len() || x >= self.rows[y].len() {
            return;
        }
        if self.rows[y][x] == WIDE_CONT && x > 0 {
            self.rows[y][x - 1] = ' ';
            self.roles[y][x - 1] = None;
            self.clear_mark(x - 1, y);
            self.clear_hex(x - 1, y);
        }
        if self.rows[y][x] != ' '
            && self.rows[y][x] != WIDE_CONT
            && x + 1 < self.rows[y].len()
            && self.rows[y][x + 1] == WIDE_CONT
        {
            self.rows[y][x + 1] = ' ';
            self.roles[y][x + 1] = None;
            self.clear_mark(x + 1, y);
            self.clear_hex(x + 1, y);
        }
        self.rows[y][x] = ' ';
        self.roles[y][x] = None;
        self.clear_mark(x, y);
        self.clear_hex(x, y);
    }

    /// Writes one cell without touching its neighbours (the caller erased them already).
    fn put(&mut self, x: usize, y: usize, ch: char, role: CharRole) {
        if !self.ensure_size(x, y) {
            return;
        }
        self.rows[y][x] = ch;
        self.roles[y][x] = Some(role);
        self.clear_mark(x, y);
        self.clear_hex(x, y);
    }

    /// Writes one character, detaching any wide glyph it lands on.
    pub fn set(&mut self, x: usize, y: usize, ch: char, role: CharRole) {
        if !self.ensure_size(x, y) {
            return;
        }
        self.erase(x, y);
        self.put(x, y, ch, role);
    }

    /// Writes one character and gives that cell its own color, ignoring the role palette.
    /// Multi-series terminal charts use this: the axis keeps the theme colors while each bar or
    /// line keeps its own shade, and a wide glyph still occupies both of its cells.
    pub fn set_colored(&mut self, x: usize, y: usize, ch: char, role: CharRole, hex: Option<&str>) {
        self.set(x, y, ch, role);
        if let Some(hex) = hex
            && y < self.rows.len()
            && x < self.rows[y].len()
        {
            let idx = self.intern_hex(hex);
            if y >= self.hexes.len() {
                self.hexes.resize_with(y + 1, Vec::new);
            }
            if x >= self.hexes[y].len() {
                self.hexes[y].resize(x + 1, 0);
            }
            self.hexes[y][x] = idx;
        }
    }

    /// Writes `text` at `(x, y)`, keeping combining marks with the glyph they modify.
    ///
    /// A wide glyph claims two cells: both are cleared first, so overwriting one half never
    /// leaves the other half behind. Zero-width marks (accents, variation selectors, joiners)
    /// are appended to the glyph before them instead of being dropped.
    pub fn write_text(&mut self, x: usize, y: usize, text: &str, role: CharRole) {
        if x >= Self::MAX_DIMENSION || y >= Self::MAX_DIMENSION {
            return;
        }
        let mut col = x;
        let mut base: Option<usize> = None;
        for ch in text.chars() {
            if is_zero_width_mark(ch) {
                if let Some(base) = base {
                    self.marks.entry((base, y)).or_default().push(ch);
                }
                continue;
            }
            let w = char_display_width(ch);
            if w == 0 {
                base = None;
                continue;
            }
            if !self.ensure_size(col + w - 1, y) {
                break;
            }
            for cell in col..col + w {
                self.erase(cell, y);
            }
            self.put(col, y, ch, role);
            base = Some(col);
            if w == 2 {
                self.put(col + 1, y, WIDE_CONT, role);
            }
            col += w;
        }
    }

    /// Draws a rectangular box with centered multi-line sections separated by horizontal dividers.
    pub fn draw_box(
        &mut self,
        x: usize,
        y: usize,
        width: usize,
        sections: &[Vec<String>],
        pad_x: usize,
        g: Glyphs,
    ) -> usize {
        let w = width.max(4);
        if x.saturating_add(w) > Self::MAX_DIMENSION
            || y >= Self::MAX_DIMENSION
            || pad_x >= Self::MAX_DIMENSION
        {
            return 0;
        }
        let height = sections
            .iter()
            .fold(2 + sections.len().saturating_sub(1), |h, lines| {
                h.saturating_add(lines.len())
            });
        if y.saturating_add(height) > Self::MAX_DIMENSION {
            return 0;
        }
        let mut cy = y;

        // Top border
        self.set(x, cy, g.tl, CharRole::Corner);
        for dx in 1..w - 1 {
            self.set(x + dx, cy, g.h, CharRole::Border);
        }
        self.set(x + w - 1, cy, g.tr, CharRole::Corner);
        cy += 1;

        for (sec_idx, lines) in sections.iter().enumerate() {
            if sec_idx > 0 {
                self.set(x, cy, g.div_l, CharRole::Junction);
                for dx in 1..w - 1 {
                    self.set(x + dx, cy, g.h, CharRole::Border);
                }
                self.set(x + w - 1, cy, g.div_r, CharRole::Junction);
                cy += 1;
            }
            for line in lines {
                self.set(x, cy, g.v, CharRole::Border);
                self.set(x + w - 1, cy, g.v, CharRole::Border);
                let inner_w = w.saturating_sub(2);
                let text_w = str_display_width(line);
                let start = if sec_idx == 0 && sections.len() == 1 {
                    // Center single-section node labels by display columns
                    x + 1 + inner_w.saturating_sub(text_w) / 2
                } else {
                    x + 1 + pad_x
                };
                self.write_text(start, cy, line, CharRole::Text);
                cy += 1;
            }
        }

        // Bottom border
        self.set(x, cy, g.bl, CharRole::Corner);
        for dx in 1..w - 1 {
            self.set(x + dx, cy, g.h, CharRole::Border);
        }
        self.set(x + w - 1, cy, g.br, CharRole::Corner);

        cy - y + 1
    }

    /// Draws a horizontal connector from `x1` to `x2` at row `y` with optional arrowheads.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_h_arrow(
        &mut self,
        x1: usize,
        x2: usize,
        y: usize,
        dotted: bool,
        arrow_start: bool,
        arrow_end: bool,
        g: Glyphs,
    ) {
        if x1 == x2 || x1.max(x2).max(y) >= Self::MAX_DIMENSION {
            return;
        }
        let (lo, hi, forward) = if x1 < x2 {
            (x1, x2, true)
        } else {
            (x2, x1, false)
        };
        let line_ch = if dotted { g.h_dash } else { g.h };
        for x in lo..=hi {
            self.set(x, y, line_ch, CharRole::Line);
        }
        if arrow_end {
            if forward {
                self.set(hi, y, g.arrow_r, CharRole::Arrow);
            } else {
                self.set(lo, y, g.arrow_l, CharRole::Arrow);
            }
        }
        if arrow_start {
            if forward {
                self.set(lo, y, g.arrow_l, CharRole::Arrow);
            } else {
                self.set(hi, y, g.arrow_r, CharRole::Arrow);
            }
        }
    }

    /// Draws a vertical connector from `y1` to `y2` at column `x` with optional arrowheads.
    pub fn draw_v_arrow(
        &mut self,
        x: usize,
        y1: usize,
        y2: usize,
        arrow_start: bool,
        arrow_end: bool,
        g: Glyphs,
    ) {
        if y1 == y2 || y1.max(y2).max(x) >= Self::MAX_DIMENSION {
            return;
        }
        let (lo, hi, down) = if y1 < y2 {
            (y1, y2, true)
        } else {
            (y2, y1, false)
        };
        for y in lo..=hi {
            self.set(x, y, g.v, CharRole::Line);
        }
        if arrow_end {
            if down {
                self.set(x, hi, g.arrow_d, CharRole::Arrow);
            } else {
                self.set(x, lo, g.arrow_u, CharRole::Arrow);
            }
        }
        if arrow_start {
            if down {
                self.set(x, lo, g.arrow_u, CharRole::Arrow);
            } else {
                self.set(x, hi, g.arrow_d, CharRole::Arrow);
            }
        }
    }

    /// Reads one cell for collision checks (`' '` outside the canvas).
    pub fn get(&self, x: usize, y: usize) -> char {
        self.rows
            .get(y)
            .and_then(|row| row.get(x))
            .copied()
            .unwrap_or(' ')
    }

    /// Renders the canvas to a trimmed multi-line string with optional ANSI / HTML coloring.
    pub fn render_to_string(&self, theme: &AsciiTheme, mode: ColorMode) -> String {
        let last_non_empty = self
            .rows
            .iter()
            .rposition(|row| row.iter().any(|&c| c != ' ' && c != WIDE_CONT));
        let Some(last_row) = last_non_empty else {
            return String::new();
        };

        let theme_colors = NormalizedThemeColors::from_theme(theme);
        let has_marks = !self.marks.is_empty();
        let mut out = String::new();
        let mut run_buf = String::new();
        let mut chars_buf: Vec<char> = Vec::new();
        let mut roles_buf: Vec<Option<CharRole>> = Vec::new();
        let mut hexes_buf: Vec<Option<&str>> = Vec::new();

        for y in 0..=last_row {
            if y > 0 {
                out.push('\n');
            }
            let row = &self.rows[y];
            let role_row = &self.roles[y];
            let trimmed_len = row
                .iter()
                .rposition(|&c| c != ' ')
                .map(|idx| idx + 1)
                .unwrap_or(0);
            if trimmed_len == 0 {
                continue;
            }

            let row_has_hex = self
                .hexes
                .get(y)
                .is_some_and(|h| h.iter().take(trimmed_len).any(|&idx| idx != 0));
            let row_has_wide = row[..trimmed_len].contains(&WIDE_CONT);

            if !has_marks && !row_has_hex && !row_has_wide {
                colorize_line_into(
                    &mut out,
                    &mut run_buf,
                    &row[..trimmed_len],
                    &role_row[..trimmed_len],
                    &[],
                    &theme_colors,
                    mode,
                );
                continue;
            }

            chars_buf.clear();
            roles_buf.clear();
            hexes_buf.clear();
            for x in 0..trimmed_len {
                let ch = row[x];
                if ch == WIDE_CONT {
                    continue;
                }
                let role = role_row[x];
                let hex = if row_has_hex { self.hex_at(x, y) } else { None };
                chars_buf.push(ch);
                roles_buf.push(role);
                if row_has_hex {
                    hexes_buf.push(hex);
                }
                if has_marks && let Some(mark_str) = self.marks.get(&(x, y)) {
                    for mark in mark_str.chars() {
                        chars_buf.push(mark);
                        roles_buf.push(role);
                        if row_has_hex {
                            hexes_buf.push(hex);
                        }
                    }
                }
            }
            let hex_slice = if row_has_hex {
                hexes_buf.as_slice()
            } else {
                &[]
            };
            colorize_line_into(
                &mut out,
                &mut run_buf,
                &chars_buf,
                &roles_buf,
                hex_slice,
                &theme_colors,
                mode,
            );
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The budget gate: oversized requests are refused before anything is allocated, so this test
    /// stays cheap.
    #[test]
    fn try_new_refuses_requests_above_the_budget() {
        assert!(AsciiCanvas::try_new(0, 0).is_some());
        assert!(AsciiCanvas::try_new(1, 1).is_some());
        // One row over the cell budget, inside both dimension limits.
        let width = 1_024;
        let height = AsciiCanvas::MAX_CELLS / width + 1;
        assert!(height <= AsciiCanvas::MAX_DIMENSION);
        assert!(AsciiCanvas::try_new(width, height).is_none());
        // One dimension over the limit, with a tiny product.
        assert!(AsciiCanvas::try_new(AsciiCanvas::MAX_DIMENSION + 1, 1).is_none());
        assert!(AsciiCanvas::try_new(1, AsciiCanvas::MAX_DIMENSION + 1).is_none());
        // A product that would overflow `usize`.
        assert!(AsciiCanvas::try_new(usize::MAX, usize::MAX).is_none());
    }

    #[test]
    fn extreme_coordinates_are_ignored() {
        let mut c = AsciiCanvas::new(1, 1);
        c.write_text(usize::MAX, 0, "界", CharRole::Text);
        assert_eq!(c.draw_box(usize::MAX, 0, 4, &[], 0, Glyphs::ASCII), 0);
        assert_eq!(c.draw_box(0, 0, usize::MAX, &[], 0, Glyphs::ASCII), 0);
        assert_eq!(c.get(0, 0), ' ');
    }

    /// Growth after construction is bounded too: a long label used to widen its row without any
    /// limit, whatever `try_new` had checked.
    #[test]
    fn growth_respects_the_column_budget() {
        let mut canvas = AsciiCanvas::new(1, 1);
        for column in 0..AsciiCanvas::MAX_DIMENSION + 10 {
            canvas.set(column, 0, 'x', CharRole::Text);
        }
        assert_eq!(canvas.get(AsciiCanvas::MAX_DIMENSION - 1, 0), 'x');
        assert_eq!(canvas.get(AsciiCanvas::MAX_DIMENSION, 0), ' ');

        // A row that cannot grow keeps its existing content instead of panicking.
        canvas.write_text(
            0,
            1,
            &"y".repeat(AsciiCanvas::MAX_DIMENSION + 5),
            CharRole::Text,
        );
        assert_eq!(canvas.get(0, 1), 'y');
        assert_eq!(canvas.get(AsciiCanvas::MAX_DIMENSION, 1), ' ');
    }

    #[test]
    fn draws_multi_section_box_and_trims_trailing_whitespace() {
        let mut c = AsciiCanvas::new(1, 1);
        let h = c.draw_box(
            0,
            0,
            10,
            &[vec!["User".into()], vec!["+id".into()]],
            1,
            Glyphs::UNICODE,
        );
        assert_eq!(h, 5);
        let out = c.render_to_string(&AsciiTheme::default(), ColorMode::None);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 5);
        assert!(lines[0].starts_with('┌') && lines[0].ends_with('┐'));
        assert!(lines[2].starts_with('├') && lines[2].ends_with('┤'));
        assert!(lines[4].starts_with('└') && lines[4].ends_with('┘'));
        assert!(lines.iter().all(|l| !l.ends_with(' ')));
    }

    #[test]
    fn draws_forward_reverse_and_bidirectional_arrows() {
        let mut c = AsciiCanvas::new(1, 1);
        c.draw_h_arrow(0, 4, 0, true, true, true, Glyphs::UNICODE);
        c.draw_v_arrow(2, 1, 3, false, true, Glyphs::ASCII);
        let out = c.render_to_string(&AsciiTheme::default(), ColorMode::None);
        assert!(out.contains("◄┄┄┄►"));
        assert!(out.contains('|') && out.contains('v'));
    }

    /// §14 of the audit: overwriting half of a wide glyph left its continuation cell behind,
    /// and rendering skips those, so everything to the right slid one column left.
    #[test]
    fn overwriting_a_wide_glyph_leaves_no_continuation_behind() {
        let mut c = AsciiCanvas::new(8, 1);
        c.write_text(3, 0, "X", CharRole::Text);
        c.write_text(1, 0, "中", CharRole::Text);
        c.write_text(0, 0, "文", CharRole::Text);

        let out = c.render_to_string(&AsciiTheme::default(), ColorMode::None);
        assert_eq!(out, "文 X");
        // The columns a terminal would use, not just the characters kept.
        assert_eq!(str_display_width(&out), 4);
    }

    #[test]
    fn a_narrow_glyph_over_a_wide_one_clears_both_cells() {
        let mut c = AsciiCanvas::new(8, 1);
        c.write_text(1, 0, "中", CharRole::Text);
        c.write_text(5, 0, "X", CharRole::Text);
        c.write_text(2, 0, "y", CharRole::Text);

        let out = c.render_to_string(&AsciiTheme::default(), ColorMode::None);
        assert_eq!(out, "  y  X");
        assert_eq!(str_display_width(&out), 6);
    }

    /// §15 of the audit: combining marks, variation selectors and joiners are part of the glyph.
    #[test]
    fn zero_width_marks_stay_with_their_glyph() {
        for (text, expected) in [
            ("e\u{0301}", "e\u{0301}"),
            ("\u{2615}\u{FE0F}", "\u{2615}\u{FE0F}"),
            ("\u{1F469}\u{200D}\u{1F469}", "\u{1F469}\u{200D}\u{1F469}"),
        ] {
            let mut c = AsciiCanvas::new(20, 1);
            c.write_text(0, 0, text, CharRole::Text);
            c.write_text(8, 0, "|", CharRole::Border);
            let out = c.render_to_string(&AsciiTheme::default(), ColorMode::None);
            assert!(out.contains(expected), "{text:?} became {out:?}");
            // The mark adds no display column: the border stays where the layout put it.
            let border_col = str_display_width(out.split('|').next().unwrap_or_default());
            assert_eq!(border_col, 8, "{text:?}: {out:?}");
        }
    }

    #[test]
    fn colored_output_keeps_the_same_columns_as_plain() {
        let mut c = AsciiCanvas::new(8, 1);
        c.write_text(0, 0, "中e\u{0301}", CharRole::Text);
        c.write_text(6, 0, "X", CharRole::Text);
        let plain = c.render_to_string(&AsciiTheme::default(), ColorMode::None);
        let colored = c.render_to_string(&AsciiTheme::default(), ColorMode::TrueColor);
        let stripped: String = {
            let mut out = String::new();
            let mut chars = colored.chars();
            while let Some(ch) = chars.next() {
                if ch == '\u{1b}' {
                    for next in chars.by_ref() {
                        if next == 'm' {
                            break;
                        }
                    }
                    continue;
                }
                out.push(ch);
            }
            out
        };
        assert_eq!(stripped, plain);
    }

    #[test]
    fn aligns_cjk_wide_characters_inside_boxes() {
        let mut c = AsciiCanvas::new(1, 1);
        let label = "中文测试".to_string();
        let box_w = str_display_width(&label) + 4;
        c.draw_box(0, 0, box_w, &[vec![label]], 1, Glyphs::UNICODE);
        let out = c.render_to_string(&AsciiTheme::default(), ColorMode::None);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(str_display_width(lines[0]), box_w);
        assert_eq!(str_display_width(lines[1]), box_w);
        assert_eq!(str_display_width(lines[2]), box_w);
        assert_eq!(lines[1], "│ 中文测试 │");
    }

    #[test]
    fn overwriting_marked_or_colored_cells_clears_stale_marks_and_hexes() {
        let mut c = AsciiCanvas::new(10, 2);
        // Combining mark on a wide glyph, then overwritten via its continuation cell.
        c.write_text(1, 0, "中\u{0301}", CharRole::Text);
        assert!(!c.marks.is_empty());
        c.set(2, 0, 'X', CharRole::Border);
        assert!(
            c.marks.is_empty(),
            "erasing a wide glyph via its continuation cell must drop its sparse marks"
        );
        assert_eq!(
            c.render_to_string(&AsciiTheme::default(), ColorMode::None),
            "  X"
        );

        // Colored cell overwritten by an uncolored cell drops the hex override.
        c.set_colored(0, 1, 'A', CharRole::Text, Some("#ff0000"));
        c.set_colored(1, 1, 'B', CharRole::Text, Some("#ff0000"));
        assert_eq!(c.hex_palette.len(), 1, "identical hexes are deduplicated");
        c.set(0, 1, 'A', CharRole::Text);
        let html = c.render_to_string(&AsciiTheme::default(), ColorMode::Html);
        let theme = AsciiTheme::default();
        assert!(
            html.contains(&format!("<span style=\"color:{}\">A</span>", theme.fg)),
            "overwritten cell must revert to role color: {html}"
        );
        assert!(
            html.contains("<span style=\"color:#ff0000\">B</span>"),
            "adjacent colored cell keeps its palette color: {html}"
        );
    }

    #[test]
    fn colored_and_marked_canvas_matches_across_all_color_modes() {
        let mut c = AsciiCanvas::new(1, 1);
        c.write_text(0, 0, "中e\u{0301}", CharRole::Text);
        c.set_colored(4, 0, '█', CharRole::Text, Some("#22c55e"));
        c.set_colored(5, 0, '█', CharRole::Text, Some("#22c55e"));
        c.set_colored(6, 0, '▓', CharRole::Text, Some("#3b82f6"));
        c.write_text(0, 2, "a<b&c>", CharRole::Border);

        let theme = AsciiTheme::default();
        let plain = c.render_to_string(&theme, ColorMode::None);
        assert_eq!(plain, "中e\u{0301} █\u{2588}▓\n\na<b&c>");

        for mode in [ColorMode::Ansi16, ColorMode::Ansi256, ColorMode::TrueColor] {
            let colored = c.render_to_string(&theme, mode);
            assert!(colored.contains("\x1b["), "mode {mode:?} emits ANSI codes");
            assert!(colored.contains("\x1b[0m"), "mode {mode:?} emits reset");
        }
        let html = c.render_to_string(&theme, ColorMode::Html);
        assert!(html.contains("#22c55e"));
        assert!(html.contains("#3b82f6"));
        assert!(html.contains("a&lt;b&amp;c&gt;"));
    }
}
