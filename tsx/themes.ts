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
 * TextMate scopes of one rule, split the way the Rust parser splits them: a `scope` string may
 * hold a comma-separated selector list, not just one selector.
 */
function ruleScopes(rule: { scope?: string | string[] }): string[] {
  const raw = rule.scope;
  if (!raw) return [];
  const items = Array.isArray(raw) ? raw : [raw];
  return items
    .flatMap((item) => item.split(","))
    .map((item) => item.trim())
    .filter(Boolean);
}

/** Whether `child` is `parent` or sits below it (`parent.foo`). */
function isDottedChild(child: string, parent: string): boolean {
  return child === parent || child.startsWith(`${parent}.`);
}

/**
 * Foreground of the rule matching `scope`, mirroring `ShikiTheme::token_color` in Rust.
 *
 * An exact scope wins; otherwise the first rule whose scope is a dotted parent in either
 * direction is used. Rules without a foreground only set a font style and are skipped. Keeping
 * this identical to the Rust side is what makes the same theme render the same colors through
 * either entry point.
 */
function tokenColor(theme: ShikiThemeLike, scope: string): string | undefined {
  const rules = (theme.tokenColors ?? []).filter((rule) => rule.settings?.foreground);
  const scopes = rules.map(ruleScopes);
  const exact = rules.find((_, index) => scopes[index].includes(scope));
  if (exact) return exact.settings?.foreground;
  const related = rules.find((_, index) =>
    scopes[index].some(
      (ruleScope) => isDottedChild(ruleScope, scope) || isDottedChild(scope, ruleScope)
    )
  );
  return related?.settings?.foreground;
}

// Match Rust's is_dark_hex for themes that omit the editor polarity.
function isDarkBackground(background: string | undefined): boolean {
  const hex = background?.trim().replace(/^#/, "");
  if (!hex || !/^(?:[0-9a-f]{3}|[0-9a-f]{6})$/i.test(hex)) return false;
  const rgb = parseInt(hex.length === 3 ? hex.replace(/./g, "$&$&") : hex, 16);
  const r = rgb >> 16;
  const g = (rgb >> 8) & 255;
  const b = rgb & 255;
  // Rust rounds each f32 operation. At the threshold (e.g. #4baf19)
  // evaluating in JS double precision can select the opposite foreground.
  const f = Math.fround;
  const redGreen = f(f(f(0.299) * r) + f(f(0.587) * g));
  return f(redGreen + f(f(0.114) * b)) < 128;
}

/**
 * Extract `DiagramColors` from any VS Code / Shiki theme object,
 * matching `beautiful-mermaid`'s `fromShikiTheme()`.
 */
export function fromShikiTheme(theme: ShikiThemeLike): DiagramColors {
  const c = theme.colors ?? {};
  const dark = typeof theme.type === "string"
    ? theme.type.toLowerCase() === "dark"
    : isDarkBackground(c["editor.background"]);

  return {
    bg: c["editor.background"] ?? (dark ? "#1e1e1e" : "#ffffff"),
    fg: c["editor.foreground"] ?? (dark ? "#d4d4d4" : "#333333"),
    line: c["editorLineNumber.foreground"] ?? undefined,
    accent: c["focusBorder"] ?? tokenColor(theme, "keyword") ?? undefined,
    muted: tokenColor(theme, "comment") ?? c["editorLineNumber.foreground"] ?? undefined,
    surface: c["editor.selectionBackground"] ?? undefined,
    border: c["editorWidget.border"] ?? undefined,
  };
}
