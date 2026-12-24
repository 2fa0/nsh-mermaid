import { colorScheme } from "nsh";
import { MermaidBridge } from "nsh-mermaid";

import type { EdgeCurveName, FlowchartLayoutName } from "./diagram";
import type { DiagramColors, MermaidThemeName } from "./themes";

/** Native capabilities compiled into the `nsh-mermaid` Rust extension. */
export interface MermaidCapabilities {
  /** Whether the `png` Cargo feature (resvg PNG rasterization) is enabled. */
  png: boolean;
}

/**
 * Render options accepted by [`MermaidBridge`] for on-demand SVG / PNG export.
 * Mirrors [`MermaidDiagramProps`] styling fields so exported output matches what is on screen.
 */
export interface MermaidExportOptions {
  theme?: MermaidThemeName;
  lightTheme?: Exclude<MermaidThemeName, "auto">;
  darkTheme?: Exclude<MermaidThemeName, "auto">;
  /** Resolved appearance used when `theme` is `"auto"`. Defaults to `colorScheme() === "dark"`. */
  isDark?: boolean;
  colors?: Partial<DiagramColors>;
  font?: string;
  transparent?: boolean;
  padding?: number;
  nodeSpacing?: number;
  layerSpacing?: number;
  layout?: FlowchartLayoutName;
  curve?: EdgeCurveName;
  customCss?: string;
  strokeWidth?: number;
  borderRadius?: number;
  fontSize?: number;
  bypassLimits?: boolean;
}

interface RawMermaidBridge {
  capabilities?: () => string | MermaidCapabilities;
  getSvg?: (code: string, optionsJson: string) => Promise<string>;
  get_svg?: (code: string, optionsJson: string) => Promise<string>;
  exportPngBase64?: (code: string, optionsJson: string) => Promise<string>;
  export_png_base64?: (code: string, optionsJson: string) => Promise<string>;
}

const rawBridge = MermaidBridge as unknown as RawMermaidBridge | undefined;

function serializeExportOptions(
  options?: MermaidExportOptions,
  extra?: Record<string, unknown>,
): string {
  return JSON.stringify({
    transparent: true,
    ...options,
    ...extra,
    isDark: options?.isDark ?? colorScheme() === "dark",
  });
}

/** Reports optional native capabilities compiled into this build (such as PNG export). */
export function getMermaidCapabilities(): MermaidCapabilities {
  if (!rawBridge?.capabilities) {
    return { png: false };
  }
  try {
    const raw = rawBridge.capabilities();
    const caps = typeof raw === "string" ? (JSON.parse(raw) as MermaidCapabilities) : raw;
    return { png: Boolean(caps?.png) };
  } catch {
    return { png: false };
  }
}

/**
 * Returns the rendered SVG markup for `code` via the native Rust bridge, hitting the shared
 * LRU cache when available instead of copying markup across the bridge on every render.
 */
export async function exportMermaidSvg(
  code: string,
  options?: MermaidExportOptions,
): Promise<string> {
  const fn = rawBridge?.getSvg ?? rawBridge?.get_svg;
  if (!fn) {
    throw new Error("MermaidBridge.getSvg is not available in this build");
  }
  return fn(code, serializeExportOptions(options));
}

/**
 * Rasterizes `code` to a Base64-encoded PNG data URI (`data:image/png;base64,...`) via the
 * native Rust bridge. Requires the `png` Cargo feature to be enabled.
 */
export async function exportMermaidPngBase64(
  code: string,
  scale = 2,
  options?: MermaidExportOptions,
): Promise<string> {
  const fn = rawBridge?.exportPngBase64 ?? rawBridge?.export_png_base64;
  if (!fn) {
    throw new Error("MermaidBridge.exportPngBase64 is not available in this build");
  }
  return fn(code, serializeExportOptions(options, { scale }));
}

export { MermaidBridge };
