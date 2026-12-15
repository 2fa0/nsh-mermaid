//! 2D character + semantic-role canvas for Unicode / pure-ASCII box-drawing diagrams.

use super::ansi::{AsciiTheme, CharRole, ColorMode, colorize_line_with_hex};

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
    /// Combining marks, variation selectors and joiners attached to the glyph in the same cell.
    marks: Vec<Vec<String>>,
    /// Optional per-cell color override, used by multi-series charts.
    hexes: Vec<Vec<Option<String>>>,
    /// Cells currently allocated in one layer, summed over the rows.
    cells: usize,
}

impl AsciiCanvas {
    /// Largest number of cells one canvas may allocate (two megabytes of `char` per layer, four
    /// layers in total). A chart that needs more is refused instead of exhausting memory.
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
            marks: vec![vec![String::new(); width]; height],
            hexes: vec![vec![None; width]; height],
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
            self.marks.resize_with(y + 1, Vec::new);
            self.hexes.resize_with(y + 1, Vec::new);
        }
        if x >= self.rows[y].len() {
            let added = x + 1 - self.rows[y].len();
            if self.cells.saturating_add(added) > Self::MAX_CELLS {
                return false;
            }
            self.cells += added;
            self.rows[y].resize(x + 1, ' ');
            self.roles[y].resize(x + 1, None);
            self.marks[y].resize(x + 1, String::new());
            self.hexes[y].resize(x + 1, None);
        }
        true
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
            self.marks[y][x - 1].clear();
            self.hexes[y][x - 1] = None;
        }
        if self.rows[y][x] != ' '
            && self.rows[y][x] != WIDE_CONT
            && x + 1 < self.rows[y].len()
            && self.rows[y][x + 1] == WIDE_CONT
        {
            self.rows[y][x + 1] = ' ';
            self.roles[y][x + 1] = None;
            self.marks[y][x + 1].clear();
            self.hexes[y][x + 1] = None;
        }
        self.rows[y][x] = ' ';
        self.roles[y][x] = None;
        self.marks[y][x].clear();
        self.hexes[y][x] = None;
    }

    /// Writes one cell without touching its neighbours (the caller erased them already).
    fn put(&mut self, x: usize, y: usize, ch: char, role: CharRole) {
        if !self.ensure_size(x, y) {
            return;
        }
        self.rows[y][x] = ch;
        self.roles[y][x] = Some(role);
        self.marks[y][x].clear();
        self.hexes[y][x] = None;
    }

    /// Writes one character, detaching any wide glyph it lands on.
    pub fn set(&mut self, x: usize, y: usize, ch: char, role: CharRole) {
        if !self.ensure_size(x, y) {
            return;
        }
        self.erase(x, y);
        self.put(x, y, ch, role);
    }

    /// Writes one character and gives that cell its own color, ignoring the role palette.    ///
    /// Multi-series terminal charts use this: the axis keeps the theme colors while each bar or
    /// line keeps its own shade, and a wide glyph still occupies both of its cells.
    pub fn set_colored(&mut self, x: usize, y: usize, ch: char, role: CharRole, hex: Option<&str>) {
        self.set(x, y, ch, role);
        if let Some(hex) = hex
            && let Some(cell) = self.hexes.get_mut(y).and_then(|row| row.get_mut(x))
        {
            *cell = Some(hex.to_string());
        }
    }

    /// Writes `text` at `(x, y)`, keeping combining marks with the glyph they modify.
    ///
    /// A wide glyph claims two cells: both are cleared first, so overwriting one half never
    /// leaves the other half behind. Zero-width marks (accents, variation selectors, joiners)
    /// are appended to the glyph before them instead of being dropped.
    pub fn write_text(&mut self, x: usize, y: usize, text: &str, role: CharRole) {
        let mut col = x;
        let mut base: Option<usize> = None;
        for ch in text.chars() {
            if is_zero_width_mark(ch) {
                if let Some(base) = base {
                    self.marks[y][base].push(ch);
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
        if x1 == x2 {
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
        if y1 == y2 {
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
        let mut lines: Vec<String> = self
            .rows
            .iter()
            .zip(self.roles.iter())
            .zip(self.marks.iter())
            .zip(self.hexes.iter())
            .map(|(((row, role_row), mark_row), hex_row)| {
                let trimmed_len = row
                    .iter()
                    .rposition(|&c| c != ' ')
                    .map(|idx| idx + 1)
                    .unwrap_or(0);
                // Flatten to display characters: skip wide continuations (the wide glyph
                // already prints both columns) and append each cell's combining marks.
                let mut chars = Vec::with_capacity(trimmed_len);
                let mut roles = Vec::with_capacity(trimmed_len);
                let mut hexes = Vec::with_capacity(trimmed_len);
                for x in 0..trimmed_len {
                    if row[x] == WIDE_CONT {
                        continue;
                    }
                    chars.push(row[x]);
                    roles.push(role_row[x]);
                    hexes.push(hex_row[x].as_deref());
                    for mark in mark_row[x].chars() {
                        chars.push(mark);
                        roles.push(role_row[x]);
                        hexes.push(hex_row[x].as_deref());
                    }
                }
                colorize_line_with_hex(&chars, &roles, &hexes, theme, mode)
            })
            .collect();

        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }

        lines.join("\n")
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
}
