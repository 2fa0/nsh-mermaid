//! Built-in theme presets: exact 15 curated `beautiful-mermaid` themes + 5 classic Mermaid themes.

use std::fmt;

use super::DiagramColors;
use super::color::is_dark_hex;

/// Built-in Mermaid theme presets: includes [`MermaidTheme::Auto`] (system appearance),
/// all 15 `beautiful-mermaid` curated themes (matching upstream `lukilabs/beautiful-mermaid`
/// `src/theme.ts` hex-for-hex), and Mermaid's 5 classic themes (`Default`, `Dark`, `Forest`,
/// `Neutral`, `Base`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MermaidTheme {
    /// Follow host light/dark appearance (resolves to `TokyoNightLight` / `TokyoNight` via
    /// [`Self::resolve`]). In headless rendering without a host appearance, defaults to
    /// `TokyoNightLight`.
    Auto,

    // Classic Mermaid presets (backward-compatible)
    #[default]
    Default,
    Dark,
    Forest,
    Neutral,
    Base,

    // Beautiful-Mermaid Light presets
    ZincLight,
    TokyoNightLight,
    CatppuccinLatte,
    NordLight,
    GithubLight,
    SolarizedLight,

    // Beautiful-Mermaid Dark presets
    ZincDark,
    TokyoNight,
    TokyoNightStorm,
    CatppuccinMocha,
    Nord,
    Dracula,
    GithubDark,
    SolarizedDark,
    OneDark,
}

impl MermaidTheme {
    /// All 15 curated `beautiful-mermaid` theme names.
    pub const BEAUTIFUL_THEMES: &'static [&'static str] = &[
        "zinc-light",
        "zinc-dark",
        "tokyo-night",
        "tokyo-night-storm",
        "tokyo-night-light",
        "catppuccin-mocha",
        "catppuccin-latte",
        "nord",
        "nord-light",
        "dracula",
        "github-light",
        "github-dark",
        "solarized-light",
        "solarized-dark",
        "one-dark",
    ];

    /// Parses a theme string (case-insensitive, accepts both `kebab-case` and `snake_case`),
    /// falling back to `Default`.
    pub fn from_str_lossy(value: &str) -> Self {
        Self::from_name(value).unwrap_or(Self::Default)
    }

    /// Strictly parses a theme name (case-insensitive, accepts `kebab-case` or `snake_case`).
    pub fn from_name(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase().replace('_', "-");
        match normalized.as_str() {
            "auto" => Some(Self::Auto),
            "default" => Some(Self::Default),
            "dark" => Some(Self::Dark),
            "forest" => Some(Self::Forest),
            "neutral" => Some(Self::Neutral),
            "base" => Some(Self::Base),
            "zinc-light" => Some(Self::ZincLight),
            "zinc-dark" => Some(Self::ZincDark),
            "tokyo-night" => Some(Self::TokyoNight),
            "tokyo-night-storm" => Some(Self::TokyoNightStorm),
            "tokyo-night-light" => Some(Self::TokyoNightLight),
            "catppuccin-mocha" => Some(Self::CatppuccinMocha),
            "catppuccin-latte" => Some(Self::CatppuccinLatte),
            "nord" => Some(Self::Nord),
            "nord-light" => Some(Self::NordLight),
            "dracula" => Some(Self::Dracula),
            "github-light" => Some(Self::GithubLight),
            "github-dark" => Some(Self::GithubDark),
            "solarized-light" => Some(Self::SolarizedLight),
            "solarized-dark" => Some(Self::SolarizedDark),
            "one-dark" => Some(Self::OneDark),
            _ => None,
        }
    }

    /// Returns the canonical kebab-case identifier of this theme.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Default => "default",
            Self::Dark => "dark",
            Self::Forest => "forest",
            Self::Neutral => "neutral",
            Self::Base => "base",
            Self::ZincLight => "zinc-light",
            Self::ZincDark => "zinc-dark",
            Self::TokyoNight => "tokyo-night",
            Self::TokyoNightStorm => "tokyo-night-storm",
            Self::TokyoNightLight => "tokyo-night-light",
            Self::CatppuccinMocha => "catppuccin-mocha",
            Self::CatppuccinLatte => "catppuccin-latte",
            Self::Nord => "nord",
            Self::NordLight => "nord-light",
            Self::Dracula => "dracula",
            Self::GithubLight => "github-light",
            Self::GithubDark => "github-dark",
            Self::SolarizedLight => "solarized-light",
            Self::SolarizedDark => "solarized-dark",
            Self::OneDark => "one-dark",
        }
    }

    /// Resolves [`Self::Auto`] to [`Self::TokyoNight`] when `dark` is `true` or
    /// [`Self::TokyoNightLight`] when `dark` is `false`. Explicit themes are returned unchanged.
    pub fn resolve(self, dark: bool) -> Self {
        self.resolve_with(dark, Self::TokyoNightLight, Self::TokyoNight)
    }

    /// Resolves [`Self::Auto`] using custom light/dark fallback presets.
    /// If the chosen fallback is itself [`Self::Auto`], falls back to `TokyoNight`/`TokyoNightLight`
    /// so the returned theme is guaranteed to be concrete. Explicit themes are returned unchanged.
    pub fn resolve_with(self, dark: bool, light: Self, dark_theme: Self) -> Self {
        match self {
            Self::Auto => {
                let picked = if dark { dark_theme } else { light };
                if picked == Self::Auto {
                    if dark {
                        Self::TokyoNight
                    } else {
                        Self::TokyoNightLight
                    }
                } else {
                    picked
                }
            }
            other => other,
        }
    }

    /// Returns `true` if this is one of the 15 `beautiful-mermaid` color-derived themes.
    pub fn is_beautiful_theme(self) -> bool {
        !matches!(
            self,
            Self::Auto | Self::Default | Self::Dark | Self::Forest | Self::Neutral | Self::Base
        )
    }

    /// Returns the [`DiagramColors`] palette matching upstream `beautiful-mermaid/src/theme.ts`,
    /// or `None` for [`Self::Auto`] and Mermaid's 5 native built-in themes.
    pub fn colors(self) -> Option<DiagramColors> {
        let colors = match self {
            Self::Auto | Self::Default | Self::Dark | Self::Forest | Self::Neutral | Self::Base => {
                return None;
            }
            Self::ZincLight => DiagramColors::mono("#FFFFFF", "#27272A"),
            Self::ZincDark => DiagramColors::mono("#18181B", "#FAFAFA"),
            Self::TokyoNight => DiagramColors::mono("#1a1b26", "#a9b1d6")
                .with_line("#3d59a1")
                .with_accent("#7aa2f7")
                .with_muted("#565f89"),
            Self::TokyoNightStorm => DiagramColors::mono("#24283b", "#a9b1d6")
                .with_line("#3d59a1")
                .with_accent("#7aa2f7")
                .with_muted("#565f89"),
            Self::TokyoNightLight => DiagramColors::mono("#d5d6db", "#343b58")
                .with_line("#34548a")
                .with_accent("#34548a")
                .with_muted("#9699a3"),
            Self::CatppuccinMocha => DiagramColors::mono("#1e1e2e", "#cdd6f4")
                .with_line("#585b70")
                .with_accent("#cba6f7")
                .with_muted("#6c7086"),
            Self::CatppuccinLatte => DiagramColors::mono("#eff1f5", "#4c4f69")
                .with_line("#9ca0b0")
                .with_accent("#8839ef")
                .with_muted("#9ca0b0"),
            Self::Nord => DiagramColors::mono("#2e3440", "#d8dee9")
                .with_line("#4c566a")
                .with_accent("#88c0d0")
                .with_muted("#616e88"),
            Self::NordLight => DiagramColors::mono("#eceff4", "#2e3440")
                .with_line("#aab1c0")
                .with_accent("#5e81ac")
                .with_muted("#7b88a1"),
            Self::Dracula => DiagramColors::mono("#282a36", "#f8f8f2")
                .with_line("#6272a4")
                .with_accent("#bd93f9")
                .with_muted("#6272a4"),
            Self::GithubLight => DiagramColors::mono("#ffffff", "#1f2328")
                .with_line("#d1d9e0")
                .with_accent("#0969da")
                .with_muted("#59636e"),
            Self::GithubDark => DiagramColors::mono("#0d1117", "#e6edf3")
                .with_line("#3d444d")
                .with_accent("#4493f8")
                .with_muted("#9198a1"),
            Self::SolarizedLight => DiagramColors::mono("#fdf6e3", "#657b83")
                .with_line("#93a1a1")
                .with_accent("#268bd2")
                .with_muted("#93a1a1"),
            Self::SolarizedDark => DiagramColors::mono("#002b36", "#839496")
                .with_line("#586e75")
                .with_accent("#268bd2")
                .with_muted("#586e75"),
            Self::OneDark => DiagramColors::mono("#282c34", "#abb2bf")
                .with_line("#4b5263")
                .with_accent("#c678dd")
                .with_muted("#5c6370"),
        };
        Some(colors)
    }

    /// Returns whether this theme has a dark background.
    pub fn is_dark(self) -> bool {
        match self {
            Self::Dark => true,
            Self::Auto | Self::Default | Self::Forest | Self::Neutral | Self::Base => false,
            _ => self.colors().map(|c| is_dark_hex(&c.bg)).unwrap_or(false),
        }
    }
}

impl fmt::Display for MermaidTheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_all_builtin_theme_names() {
        for name in MermaidTheme::BEAUTIFUL_THEMES {
            let parsed = MermaidTheme::from_name(name).expect("preset must parse");
            assert_eq!(parsed.to_string(), *name);
            assert!(parsed.is_beautiful_theme());
        }
        assert_eq!(
            MermaidTheme::from_name("github_dark"),
            Some(MermaidTheme::GithubDark)
        );
        assert_eq!(
            MermaidTheme::from_str_lossy("unknown"),
            MermaidTheme::Default
        );
    }
}
