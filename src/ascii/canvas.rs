//! 2D character + semantic-role canvas for Unicode / pure-ASCII box-drawing diagrams.

use super::ansi::{AsciiTheme, CharRole, ColorMode, colorize_line};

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
#[derive(Debug, Clone)]
pub struct AsciiCanvas {
    rows: Vec<Vec<char>>,
    roles: Vec<Vec<Option<CharRole>>>,
}

impl AsciiCanvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            rows: vec![vec![' '; width]; height],
            roles: vec![vec![None; width]; height],
        }
    }

    fn ensure_size(&mut self, x: usize, y: usize) {
        if y >= self.rows.len() {
            self.rows.resize_with(y + 1, Vec::new);
            self.roles.resize_with(y + 1, Vec::new);
        }
        if x >= self.rows[y].len() {
            let new_w = x + 1;
            self.rows[y].resize(new_w, ' ');
            self.roles[y].resize(new_w, None);
        }
    }

    pub fn set(&mut self, x: usize, y: usize, ch: char, role: CharRole) {
        self.ensure_size(x, y);
        if ch != WIDE_CONT {
            if self.rows[y][x] == WIDE_CONT && x > 0 {
                self.rows[y][x - 1] = ' ';
            }
            if x + 1 < self.rows[y].len() && self.rows[y][x + 1] == WIDE_CONT {
                self.rows[y][x + 1] = ' ';
            }
        }
        self.rows[y][x] = ch;
        self.roles[y][x] = Some(role);
    }

    pub fn write_text(&mut self, x: usize, y: usize, text: &str, role: CharRole) {
        let mut col = x;
        for ch in text.chars() {
            let w = char_display_width(ch);
            if w == 0 {
                continue;
            }
            self.set(col, y, ch, role);
            if w == 2 {
                self.set(col + 1, y, WIDE_CONT, role);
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

    /// Renders the canvas to a trimmed multi-line string with optional ANSI / HTML coloring.
    pub fn render_to_string(&self, theme: &AsciiTheme, mode: ColorMode) -> String {
        let mut lines: Vec<String> = self
            .rows
            .iter()
            .zip(self.roles.iter())
            .map(|(row, role_row)| {
                let trimmed_len = row
                    .iter()
                    .rposition(|&c| c != ' ')
                    .map(|idx| idx + 1)
                    .unwrap_or(0);
                colorize_line(&row[..trimmed_len], &role_row[..trimmed_len], theme, mode)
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
