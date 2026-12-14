//! Shiki / VS Code TextMate theme extraction, mirroring `beautiful-mermaid`'s `fromShikiTheme()`.

use std::collections::HashMap;

use super::DiagramColors;

/// Minimal representation of a Shiki / VS Code theme token color rule.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShikiTokenColor {
    /// TextMate scopes matched by this rule (e.g. `["comment"]`, `["keyword"]`).
    pub scopes: Vec<String>,
    /// Optional foreground hex color.
    pub foreground: Option<String>,
}

/// Minimal representation of a Shiki / VS Code theme object.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShikiTheme {
    /// Theme polarity (`"dark"` or `"light"`).
    pub is_dark: bool,
    /// Editor workbench UI colors (`editor.background`, `editor.foreground`, etc.).
    pub colors: HashMap<String, String>,
    /// Syntax token color rules.
    pub token_colors: Vec<ShikiTokenColor>,
}

/// Extracts [`DiagramColors`] from a [`ShikiTheme`], mapping editor UI & token roles
/// identically to `beautiful-mermaid`'s `fromShikiTheme()`:
///
/// - `editor.background` -> `bg`
/// - `editor.foreground` -> `fg`
/// - `editorLineNumber.foreground` -> `line`
/// - `focusBorder` / `keyword` token -> `accent`
/// - `comment` token / `editorLineNumber.foreground` -> `muted`
/// - `editor.selectionBackground` -> `surface`
/// - `editorWidget.border` -> `border`
pub fn from_shiki_theme(theme: &ShikiTheme) -> DiagramColors {
    let token_color = |scope: &str| -> Option<String> {
        theme
            .token_colors
            .iter()
            .find(|rule| rule.scopes.iter().any(|s| s == scope))
            .and_then(|rule| rule.foreground.clone())
    };

    let bg = theme
        .colors
        .get("editor.background")
        .cloned()
        .unwrap_or_else(|| {
            if theme.is_dark {
                "#1e1e1e".to_string()
            } else {
                "#ffffff".to_string()
            }
        });
    let fg = theme
        .colors
        .get("editor.foreground")
        .cloned()
        .unwrap_or_else(|| {
            if theme.is_dark {
                "#d4d4d4".to_string()
            } else {
                "#333333".to_string()
            }
        });

    DiagramColors {
        bg,
        fg,
        line: theme.colors.get("editorLineNumber.foreground").cloned(),
        accent: theme
            .colors
            .get("focusBorder")
            .cloned()
            .or_else(|| token_color("keyword")),
        muted: token_color("comment")
            .or_else(|| theme.colors.get("editorLineNumber.foreground").cloned()),
        surface: theme.colors.get("editor.selectionBackground").cloned(),
        border: theme.colors.get("editorWidget.border").cloned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_polarity_defaults_and_token_scopes() {
        let dark = ShikiTheme {
            is_dark: true,
            colors: HashMap::new(),
            token_colors: vec![ShikiTokenColor {
                scopes: vec!["keyword".into()],
                foreground: Some("#ff79c6".into()),
            }],
        };
        let c = from_shiki_theme(&dark);
        assert_eq!(c.bg, "#1e1e1e");
        assert_eq!(c.fg, "#d4d4d4");
        assert_eq!(c.accent.as_deref(), Some("#ff79c6"));
    }
}
