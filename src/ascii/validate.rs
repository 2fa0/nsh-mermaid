//! Terminal-output quality checks, ported from `beautiful-mermaid/src/ascii/validate.ts`.
//!
//! Edges must be routed orthogonally (90° bends only). A diagonal glyph in a rendered diagram
//! means a router fell back to a straight line between two points, which breaks the box-drawing
//! look. Slashes that are part of a node label (`feature/auth`, `v1.0/rc1`) are not edges, so
//! they are skipped: a diagonal between two box borders belongs to the label.

/// Characters that draw a diagonal line in ASCII and Unicode modes.
pub const DIAGONAL_CHARS: [char; 4] = ['/', '\\', '╱', '╲'];

/// A diagonal glyph found outside a node label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiagonalPosition {
    /// 1-indexed line number, for the failure message.
    pub line: usize,
    /// 1-indexed character column.
    pub col: usize,
    pub char: char,
}

fn is_box_border(ch: char) -> bool {
    matches!(ch, '│' | '┤' | '├' | '║' | '┃' | '|')
}

/// Glyphs that end a box section on a frame row: corners, junctions and their double-line forms.
fn is_frame_delimiter(ch: char) -> bool {
    matches!(
        ch,
        '┌' | '┐'
            | '└'
            | '┘'
            | '├'
            | '┤'
            | '┬'
            | '┴'
            | '┼'
            | '╭'
            | '╮'
            | '╰'
            | '╯'
            | '┏'
            | '┓'
            | '┗'
            | '┛'
            | '┣'
            | '┫'
            | '┳'
            | '┻'
            | '╋'
            | '+'
    )
}

fn is_frame_line(ch: char) -> bool {
    matches!(ch, '─' | '━' | '═' | '-')
}

/// Whether the output contains any diagonal glyph at all, label or not.
pub fn has_diagonal_lines(output: &str) -> bool {
    output.chars().any(|ch| DIAGONAL_CHARS.contains(&ch))
}

/// One line as `(display column, char)` pairs.
///
/// Indices are display columns, not character counts: a CJK glyph is two columns wide, so the
/// frame of a box containing `中文/路径` and the label row under it only line up in columns.
fn display_cells(line: &str) -> Vec<(usize, char)> {
    let mut cells = Vec::with_capacity(line.len());
    let mut column = 0;
    for ch in line.chars() {
        cells.push((column, ch));
        column += crate::ascii::canvas::char_display_width(ch);
    }
    cells
}

/// The character drawn at `column`, if any.
fn glyph_at(row: &[(usize, char)], column: usize) -> Option<char> {
    row.get(row.partition_point(|(col, _)| *col < column))
        .filter(|(col, _)| *col == column)
        .map(|(_, ch)| *ch)
}

/// The column spans that are the inside of a box on one row, taken from its frame glyphs.
///
/// A frame row (`┌───┬───┐`, `+---+`) marks real node interiors; the nearest pair of borders on a
/// label row is only a node interior when that exact span is one of them.
fn frame_spans(row: &[(usize, char)]) -> Vec<(usize, usize)> {
    let delimiters: Vec<usize> = row
        .iter()
        .filter(|(_, ch)| is_frame_delimiter(*ch))
        .map(|(col, _)| *col)
        .collect();
    let mut spans = Vec::new();
    for pair in delimiters.windows(2) {
        let (left, right) = (pair[0], pair[1]);
        let between_ok = row
            .iter()
            .all(|(col, ch)| !(*col > left && *col < right) || is_frame_line(*ch));
        if right > left + 1 && between_ok {
            spans.push((left, right));
        }
    }
    spans
}

/// `Some(matches)` when `row` is the frame that closes the block starting at `(left, right)`.
fn frame_row_match(row: &[(usize, char)], left: usize, right: usize) -> Option<bool> {
    let start = glyph_at(row, left)?;
    let end = glyph_at(row, right)?;
    if !is_frame_delimiter(start) || !is_frame_delimiter(end) {
        return None;
    }
    // A frame row spans its own box; spaces between two boxes are not part of either.
    let only_frame_between = row
        .iter()
        .all(|(col, ch)| !(*col > left && *col < right) || is_frame_line(*ch) || *ch == ' ');
    only_frame_between.then(|| frame_spans(row).contains(&(left, right)))
}

/// Whether `(left, right)` is the inside of a box on the row at `row_index`.
///
/// Only the rows of that box's own column block vouch for it: walking up or down stops at the
/// first frame row, so a same-width box elsewhere in the drawing can no longer hide a diagonal
/// drawn between two nodes.
fn is_node_interior(
    rows: &[Vec<(usize, char)>],
    row_index: usize,
    left: usize,
    right: usize,
) -> bool {
    for direction in [-1isize, 1] {
        let mut index = row_index as isize + direction;
        // The row bounds and the border-continuity test already end the walk; a fixed step limit
        // would give up on a node taller than that and report its label as an edge.
        while index >= 0 && (index as usize) < rows.len() {
            let row = &rows[index as usize];
            if let Some(matches) = frame_row_match(row, left, right) {
                if matches {
                    return true;
                }
                // This frame belongs to another box (or closes ours); nothing beyond it does.
                break;
            }
            let continues = matches!(glyph_at(row, left), Some(ch) if is_box_border(ch))
                && matches!(glyph_at(row, right), Some(ch) if is_box_border(ch));
            if !continues {
                break;
            }
            index += direction;
        }
    }
    false
}

/// Every diagonal glyph that is not inside a node label.
pub fn find_diagonal_lines(output: &str) -> Vec<DiagonalPosition> {
    let rows: Vec<Vec<(usize, char)>> = output.lines().map(display_cells).collect();
    let mut positions = Vec::new();
    for (row_index, row) in rows.iter().enumerate() {
        let borders: Vec<usize> = row
            .iter()
            .filter(|(_, ch)| is_box_border(*ch))
            .map(|(col, _)| *col)
            .collect();
        for (column, ch) in row {
            if !DIAGONAL_CHARS.contains(ch) {
                continue;
            }
            let inside_node = borders.windows(2).any(|pair| {
                *column > pair[0]
                    && *column < pair[1]
                    && is_node_interior(&rows, row_index, pair[0], pair[1])
            });
            if !inside_node {
                positions.push(DiagonalPosition {
                    line: row_index + 1,
                    col: column + 1,
                    char: *ch,
                });
            }
        }
    }
    positions
}

/// The failure message for `output`, or `None` when it is free of diagonal edges.
pub fn diagonal_error(output: &str, context: &str) -> Option<String> {
    let positions = find_diagonal_lines(output);
    if positions.is_empty() {
        return None;
    }
    let mut message = format!(
        "diagonal lines detected in \"{context}\": edges must use orthogonal routing (90° bends only), found {} diagonal character(s):",
        positions.len()
    );
    for position in positions {
        message.push_str(&format!(
            "\n  line {}, col {}: '{}'",
            position.line, position.col, position.char
        ));
    }
    message.push_str("\n--- output ---\n");
    message.push_str(output);
    Some(message)
}

/// Panics with every offending position when `output` contains a diagonal edge.
pub fn assert_no_diagonals(output: &str, context: &str) {
    if let Some(message) = diagonal_error(output, context) {
        panic!("{message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_orthogonal_drawings() {
        let clean = "┌───┐\n│ A │\n└─┬─┘\n  ▼\n┌───┐\n│ B │\n└───┘";
        assert!(!has_diagonal_lines(clean));
        assert!(find_diagonal_lines(clean).is_empty());
        assert_no_diagonals(clean, "clean");
    }

    #[test]
    fn ignores_slashes_inside_node_labels() {
        let labelled = "┌──────────────┐\n│ feature/auth │\n└──────┬───────┘";
        assert!(has_diagonal_lines(labelled));
        assert!(
            find_diagonal_lines(labelled).is_empty(),
            "a slash between two borders is label text: {:?}",
            find_diagonal_lines(labelled)
        );
    }

    /// A slash between two boxes is an edge, not a label: the gap between nodes is not a node
    /// interior even though it also sits between two border glyphs.
    #[test]
    fn reports_a_diagonal_between_two_nodes() {
        let between = "┌───┐     ┌───┐\n│ A │  /  │ B │\n└───┘     └───┘";
        assert_eq!(
            find_diagonal_lines(between),
            vec![DiagonalPosition {
                line: 2,
                col: 8,
                char: '/'
            }]
        );
    }

    /// The same rendering with a path name inside each node stays clean.
    #[test]
    fn still_ignores_paths_inside_tall_nodes_and_tables() {
        let tall = "┌───────────────┐\n│ src/main.rs   │\n│ docs/a/b.md   │\n└───────────────┘";
        assert!(
            find_diagonal_lines(tall).is_empty(),
            "{:?}",
            find_diagonal_lines(tall)
        );

        let table = "┌──────┬──────┐\n│ a/b  │ c/d  │\n└──────┴──────┘";
        assert!(
            find_diagonal_lines(table).is_empty(),
            "{:?}",
            find_diagonal_lines(table)
        );
    }

    /// A CJK label is two columns per glyph: matching character indices instead of display
    /// columns reported the path inside an aligned box.
    #[test]
    fn a_cjk_path_inside_a_box_is_label_text() {
        use crate::ascii::canvas::str_display_width;
        let label = "中文/路径";
        let inner = str_display_width(label) + 2;
        let drawing = format!(
            "┌{}┐\n│ {} │\n└{}┘",
            "─".repeat(inner),
            label,
            "─".repeat(inner)
        );
        assert!(
            find_diagonal_lines(&drawing).is_empty(),
            "a slash inside the label is not an edge: {:?}",
            find_diagonal_lines(&drawing)
        );
    }

    /// A box of the same width elsewhere in the drawing must not vouch for the gap between two
    /// nodes: the frame above the gap closes that column block.
    #[test]
    fn a_same_width_box_elsewhere_does_not_hide_a_diagonal() {
        let drawing = concat!(
            "    ┌───┐\n",
            "    │ C │\n",
            "    └───┘\n",
            "┌───┐   ┌───┐\n",
            "│ A │ / │ B │\n",
            "└───┘   └───┘",
        );
        let positions = find_diagonal_lines(drawing);
        assert_eq!(
            positions,
            vec![DiagonalPosition {
                line: 5,
                col: 7,
                char: '/'
            }],
            "the slash between A and B is an edge"
        );
    }

    /// A node taller than the old 64-row walk limit still owns its label row.
    #[test]
    fn a_tall_node_keeps_its_label() {
        let width = 20;
        let rows = 200;
        let mut lines = vec![format!("┌{}┐", "─".repeat(width))];
        for index in 0..rows {
            let content = if index == rows / 2 { "src/main.rs" } else { "" };
            lines.push(format!("│{content:<width$}│"));
        }
        lines.push(format!("└{}┘", "─".repeat(width)));
        let drawing = lines.join("\n");
        assert!(
            find_diagonal_lines(&drawing).is_empty(),
            "a label inside a tall node is not an edge"
        );
    }

    #[test]
    fn reports_diagonals_outside_nodes_with_positions() {
        let broken = "┌───┐\n│ A │\n└───┘\n  \\\n   ▼\n┌───┐\n│ B │\n└───┘";
        let positions = find_diagonal_lines(broken);
        assert_eq!(
            positions,
            vec![DiagonalPosition {
                line: 4,
                col: 3,
                char: '\\'
            }]
        );
        let error = diagonal_error(broken, "d").expect("message");
        assert!(error.contains("line 4, col 3"), "{error}");
    }
}
