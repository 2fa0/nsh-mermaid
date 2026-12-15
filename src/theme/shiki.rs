//! Shiki / VS Code TextMate theme extraction, mirroring `beautiful-mermaid`'s `fromShikiTheme()`.

use std::collections::HashMap;

use crate::error::RenderError;

use super::{DiagramColors, is_dark_hex};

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

impl ShikiTheme {
    /// Reads a VS Code / Shiki theme JSON document (JSONC: comments and trailing commas allowed).
    ///
    /// Hand-written `serde_json` walking keeps this available without the optional `serde`
    /// feature, which only the CLI needs. The parsed shape follows the theme format:
    ///
    /// ```text
    /// { "type": "dark",
    ///   "colors": { "editor.background": "#1e1e2e", ... },
    ///   "tokenColors": [ { "scope": ["comment"], "settings": { "foreground": "#6c7086" } } ] }
    /// ```
    pub fn from_json(json: &str) -> Result<Self, RenderError> {
        let sanitized = sanitize_jsonc(json);
        let value: serde_json::Value = serde_json::from_str(&sanitized)
            .map_err(|err| RenderError::Engine(format!("invalid Shiki theme JSON: {err}")))?;
        let object = value.as_object().ok_or_else(|| {
            RenderError::Engine("invalid Shiki theme JSON: the root must be an object".to_string())
        })?;

        let mut colors = HashMap::new();
        if let Some(entries) = object.get("colors").and_then(|value| value.as_object()) {
            for (key, value) in entries {
                if let Some(text) = value.as_str() {
                    colors.insert(key.clone(), text.to_string());
                }
            }
        }

        let mut token_colors = Vec::new();
        if let Some(entries) = object.get("tokenColors").and_then(|value| value.as_array()) {
            for entry in entries {
                let Some(entry) = entry.as_object() else {
                    continue;
                };
                let scopes = match entry.get("scope") {
                    Some(serde_json::Value::String(raw)) => raw
                        .split(',')
                        .map(str::trim)
                        .filter(|scope| !scope.is_empty())
                        .map(str::to_string)
                        .collect(),
                    Some(serde_json::Value::Array(items)) => items
                        .iter()
                        .filter_map(|item| item.as_str())
                        .flat_map(|raw| raw.split(','))
                        .map(str::trim)
                        .filter(|scope| !scope.is_empty())
                        .map(str::to_string)
                        .collect(),
                    _ => Vec::new(),
                };
                let foreground = entry
                    .get("settings")
                    .and_then(|settings| settings.get("foreground"))
                    .and_then(|value| value.as_str())
                    .map(str::to_string);
                if scopes.is_empty() && foreground.is_none() {
                    continue;
                }
                token_colors.push(ShikiTokenColor { scopes, foreground });
            }
        }

        let background = colors.get("editor.background");
        let is_dark = match object.get("type").and_then(|value| value.as_str()) {
            Some(kind) => kind.eq_ignore_ascii_case("dark"),
            // No declared polarity: judge by the canvas, which is what the reader sees.
            None => background.map(|hex| is_dark_hex(hex)).unwrap_or(false),
        };

        Ok(Self {
            is_dark,
            colors,
            token_colors,
        })
    }

    /// Foreground of the first rule matching `scope`.
    ///
    /// An exact scope wins (a rule for `keyword` beats one for `keyword.control`); without an
    /// exact match the first rule whose scope is a dotted parent of `target` is used, which is
    /// how real VS Code themes annotate most of their rules.
    pub fn token_color(&self, target: &str) -> Option<String> {
        // A rule without a foreground only sets a font style (`fontStyle: italic`). Taking it as
        // the answer left the accent unset even though a later rule supplies a usable color.
        let colored = || {
            self.token_colors
                .iter()
                .filter(|rule| rule.foreground.is_some())
        };
        if let Some(rule) = colored().find(|rule| rule.scopes.iter().any(|scope| scope == target)) {
            return rule.foreground.clone();
        }
        // TextMate selectors match in both directions: a rule for `comment` covers
        // `comment.line`, and a rule for `comment.line.double-slash` is asked about here as
        // `comment`. Either side being the dotted parent of the other is a match.
        colored()
            .find(|rule| {
                rule.scopes
                    .iter()
                    .any(|scope| is_dotted_child(scope, target) || is_dotted_child(target, scope))
            })
            .and_then(|rule| rule.foreground.clone())
    }
}

/// Whether `child` is `parent` or sits below it (`parent.foo`).
fn is_dotted_child(child: &str, parent: &str) -> bool {
    child
        .strip_prefix(parent)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Removes `//` / `/* */` comments and trailing commas from a JSONC document.
///
/// VS Code themes are JSONC in the wild, and `serde_json` refuses both. The scan is
/// string-aware so a `//` inside a color or a URL is never mistaken for a comment.
fn sanitize_jsonc(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string = false;
    while let Some(ch) = chars.next() {
        if in_string {
            out.push(ch);
            match ch {
                '\\' => {
                    if let Some(next) = chars.next() {
                        out.push(next);
                    }
                }
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match ch {
            '"' => {
                in_string = true;
                out.push(ch);
            }
            '/' if chars.peek() == Some(&'/') => {
                for next in chars.by_ref() {
                    if next == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut previous = '\0';
                for next in chars.by_ref() {
                    if previous == '*' && next == '/' {
                        break;
                    }
                    previous = next;
                }
            }
            _ => out.push(ch),
        }
    }
    drop_trailing_commas(&out)
}

/// Drops a comma that is followed only by whitespace and a closing bracket.
fn drop_trailing_commas(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut in_string = false;
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if in_string {
            out.push(ch);
            if ch == '\\' {
                if let Some(next) = chars.get(index + 1) {
                    out.push(*next);
                    index += 2;
                    continue;
                }
            } else if ch == '"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
        }
        if ch == ',' {
            let mut look = index + 1;
            while chars.get(look).is_some_and(|c| c.is_whitespace()) {
                look += 1;
            }
            if matches!(chars.get(look), Some('}') | Some(']')) {
                index += 1;
                continue;
            }
        }
        out.push(ch);
        index += 1;
    }
    out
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
    let token_color = |scope: &str| -> Option<String> { theme.token_color(scope) };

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

/// Parses a VS Code / Shiki theme JSON document straight into [`DiagramColors`].
///
/// ```no_run
/// # fn main() {
/// let json = std::fs::read_to_string("theme.json").expect("theme file");
/// let colors = nsh_mermaid::from_shiki_theme_json(&json).expect("valid theme");
/// # let _ = colors;
/// # }
/// ```
pub fn from_shiki_theme_json(json: &str) -> Result<DiagramColors, RenderError> {
    Ok(from_shiki_theme(&ShikiTheme::from_json(json)?))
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

    /// A style-only rule for a scope must not hide the color a later rule provides.
    #[test]
    fn a_font_style_rule_does_not_mask_a_later_foreground() {
        let theme = ShikiTheme {
            is_dark: true,
            colors: HashMap::new(),
            token_colors: vec![
                ShikiTokenColor {
                    scopes: vec!["keyword".into()],
                    foreground: None,
                },
                ShikiTokenColor {
                    scopes: vec!["keyword".into()],
                    foreground: Some("#ff79c6".into()),
                },
            ],
        };
        assert_eq!(theme.token_color("keyword").as_deref(), Some("#ff79c6"));

        // The same rule in the prefix pass: `keyword` has no color, `keyword.control` does.
        let prefixed = ShikiTheme {
            is_dark: true,
            colors: HashMap::new(),
            token_colors: vec![
                ShikiTokenColor {
                    scopes: vec!["keyword".into()],
                    foreground: None,
                },
                ShikiTokenColor {
                    scopes: vec!["keyword.control".into()],
                    foreground: Some("#f38ba8".into()),
                },
            ],
        };
        assert_eq!(prefixed.token_color("keyword").as_deref(), Some("#f38ba8"));
    }

    #[test]
    fn parses_comma_separated_and_array_scopes_with_prefix_fallback() {
        let json = r##"
        {
          // VS Code themes are JSONC.
          "name": "demo",
          "type": "Dark",
          "colors": {
            "editor.background": "#1e1e2e",
            "editor.foreground": "#cdd6f4",
            "editor.selectionBackground": "#313244",
            "not.a.string": 12,
          },
          "tokenColors": [
            { "scope": "comment, punctuation.definition.comment", "settings": { "foreground": "#6c7086" } },
            { "scope": ["keyword", "storage.type"], "settings": { "foreground": "#cba6f7" } },
            { "scope": "keyword.control", "settings": { "foreground": "#f38ba8" } },
            { "scope": "string.quoted", "settings": { "foreground": "#a6e3a1" } },
          ],
        }
        "##;
        let theme = ShikiTheme::from_json(json).expect("JSONC theme parses");
        assert!(theme.is_dark);
        assert!(!theme.colors.contains_key("not.a.string"));
        // Exact scope wins over the narrower one.
        assert_eq!(theme.token_color("keyword").as_deref(), Some("#cba6f7"));
        // No exact rule: the first dotted parent still matches.
        assert_eq!(
            theme.token_color("string.quoted.double").as_deref(),
            Some("#a6e3a1")
        );
        assert_eq!(theme.token_color("unknown"), None);

        let colors = from_shiki_theme(&theme);
        assert_eq!(colors.bg, "#1e1e2e");
        assert_eq!(colors.fg, "#cdd6f4");
        assert_eq!(colors.accent.as_deref(), Some("#cba6f7"));
        assert_eq!(colors.muted.as_deref(), Some("#6c7086"));
        assert_eq!(colors.surface.as_deref(), Some("#313244"));
    }

    #[test]
    fn judges_polarity_from_the_canvas_when_type_is_missing() {
        let dark = from_shiki_theme_json(r##"{"colors":{"editor.background":"#101010"}}"##)
            .expect("theme parses");
        assert_eq!(dark.bg, "#101010");
        assert_eq!(dark.fg, "#d4d4d4");

        let light = from_shiki_theme_json(r##"{"colors":{"editor.background":"#fafafa"}}"##)
            .expect("theme parses");
        assert_eq!(light.fg, "#333333");
    }

    #[test]
    fn rejects_json_that_is_not_an_object() {
        assert!(ShikiTheme::from_json("[1, 2]").is_err());
        assert!(ShikiTheme::from_json("{ nope }").is_err());
    }

    #[test]
    fn keeps_slashes_inside_strings() {
        // A `//` inside a string is data, not a comment.
        let url_like = r##"{"colors":{"editor.background":"#123456","editor.foreground":"http://example.com"}}"##;
        let theme = ShikiTheme::from_json(url_like).expect("URL-like string parses");
        assert_eq!(
            theme.colors.get("editor.foreground").map(String::as_str),
            Some("http://example.com")
        );

        let with_comment = "{\n \"type\": \"light\", // comment\n \"colors\": {\"editor.background\": \"#ffffff\"}, /* block */\n}";
        assert!(ShikiTheme::from_json(with_comment).is_ok());
    }
}
