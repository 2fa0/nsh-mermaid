/** Curated `beautiful-mermaid` theme presets built into `nsh-mermaid`. */
export const BEAUTIFUL_THEMES = [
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
] as const;

export type BeautifulThemeName = (typeof BEAUTIFUL_THEMES)[number];
export type ClassicMermaidThemeName = "default" | "dark" | "forest" | "neutral" | "base";
export type MermaidThemeName = "auto" | BeautifulThemeName | ClassicMermaidThemeName;

/**
 * Two-color foundation plus optional enrichment overrides (modeled after `beautiful-mermaid`).
 * Provide just `bg` and `fg` for Mono Mode, or add any enrichment overrides.
 */
export interface DiagramColors {
  bg: string;
  fg: string;
  line?: string;
  accent?: string;
  muted?: string;
  surface?: string;
  border?: string;
}

/** Minimal subset of Shiki's `ThemeRegistrationResolved` object (no hard dependency on `shiki`). */
export interface ShikiThemeLike {
  type?: string;
  colors?: Record<string, string>;
  tokenColors?: Array<{
    scope?: string | string[];
    settings?: { foreground?: string };
  }>;
}

/**
 * Extract `DiagramColors` from any VS Code / Shiki theme object,
 * matching `beautiful-mermaid`'s `fromShikiTheme()`.
 */
export function fromShikiTheme(theme: ShikiThemeLike): DiagramColors {
  const c = theme.colors ?? {};
  const dark = theme.type === "dark";

  const tokenColor = (scope: string): string | undefined =>
    theme.tokenColors?.find((t) =>
      Array.isArray(t.scope) ? t.scope.includes(scope) : t.scope === scope
    )?.settings?.foreground;

  return {
    bg: c["editor.background"] ?? (dark ? "#1e1e1e" : "#ffffff"),
    fg: c["editor.foreground"] ?? (dark ? "#d4d4d4" : "#333333"),
    line: c["editorLineNumber.foreground"] ?? undefined,
    accent: c["focusBorder"] ?? tokenColor("keyword") ?? undefined,
    muted: tokenColor("comment") ?? c["editorLineNumber.foreground"] ?? undefined,
    surface: c["editor.selectionBackground"] ?? undefined,
    border: c["editorWidget.border"] ?? undefined,
  };
}
