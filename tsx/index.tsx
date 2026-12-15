import { Scroll, View, type StyleProp, type ViewStyle } from "nsh";
import { MermaidView } from "nsh-mermaid";

import type { DiagramColors, MermaidThemeName } from "./themes";

export {
  BEAUTIFUL_THEMES,
  fromShikiTheme,
  type BeautifulThemeName,
  type ClassicMermaidThemeName,
  type DiagramColors,
  type MermaidThemeName,
  type ShikiThemeLike,
} from "./themes";

export interface MermaidDiagramProps {
  /** Mermaid diagram source text. */
  code: string;
  /**
   * Theme preset; `"auto"` tracks NSH's reactive `colorScheme()` and picks
   * `lightTheme` (default `"tokyo-night-light"`) or `darkTheme` (default `"tokyo-night"`).
   */
  theme?: MermaidThemeName;
  /** Light preset used when `theme="auto"` (default: `"tokyo-night-light"`). */
  lightTheme?: Exclude<MermaidThemeName, "auto">;
  /** Dark preset used when `theme="auto"` (default: `"tokyo-night"`). */
  darkTheme?: Exclude<MermaidThemeName, "auto">;
  /** Overrides individual preset colors. Use `theme="base"` with `bg` and `fg` for Mono Mode. */
  colors?: Partial<DiagramColors>;
  /** Optional font family override (e.g. `"Inter, sans-serif"`). */
  font?: string;
  /** Omit the solid `<rect>` canvas backdrop so the diagram blends into the host container. */
  transparent?: boolean;
  /** Canvas padding in logical points around the SVG `viewBox` (default: `16`). */
  padding?: number;
  /** Horizontal spacing between sibling nodes. */
  nodeSpacing?: number;
  /** Vertical spacing between layers / ranks. */
  layerSpacing?: number;
  /** Optional raw CSS rules injected into the SVG `<style>` block. */
  customCss?: string;
  /** Optional stroke width override (in px) for edges and shapes. */
  strokeWidth?: number;
  /** Optional corner radius (`rx`/`ry`, in px) for node rectangles. */
  borderRadius?: number;
  /** Optional base text font size override (in px). */
  fontSize?: number;
  /** Optional explicit width in logical points. */
  width?: number;
  /** Optional explicit height in logical points. */
  height?: number;
  /**
   * `"contain"` scales the diagram down to `maxWidth` / `maxHeight`; omitted keeps the
   * explicit or natural size. A diagram is never enlarged.
   */
  fit?: "contain";
  /** Upper bound on the width in logical points, used by `fit="contain"`. */
  maxWidth?: number;
  /** Upper bound on the height in logical points, used by `fit="contain"`. */
  maxHeight?: number;
  /** Wrap the diagram in a horizontally scrollable container (default: `true`). */
  scrollable?: boolean;
  /**
   * Treat `code` as still being generated: a source that does not parse keeps the last valid
   * diagram instead of replacing it with an error (default: `false`).
   */
  streaming?: boolean;
  /**
   * Identity of the code block being shown. A new id drops the retained diagram, so a
   * component reused for another block never shows the previous block's diagram.
   */
  streamId?: string;
  /**
   * Quiet period in milliseconds before a change is committed while `streaming`
   * (default: `150`). `0` commits every change; continuous input still commits at least
   * every 600 ms.
   */
  debounceMs?: number;
  /** Accessible label for screen readers. */
  label?: string;
  class?: string;
  style?: StyleProp<ViewStyle>;
}

/**
 * Ergonomic TSX wrapper around the native Rust `<MermaidView>` component.
 * Automatically tracks NSH's light/dark `colorScheme()` when `theme="auto"`,
 * and exposes `beautiful-mermaid` two-color theming, custom SVG style overrides,
 * transparent canvas, spacing, and padding.
 */
export function MermaidDiagram(props: MermaidDiagramProps) {
  const inner = () => (
    <MermaidView
      code={props.code}
      theme={props.theme ?? "auto"}
      lightTheme={props.lightTheme}
      darkTheme={props.darkTheme}
      bg={props.colors?.bg}
      fg={props.colors?.fg}
      line={props.colors?.line}
      accent={props.colors?.accent}
      muted={props.colors?.muted}
      surface={props.colors?.surface}
      border={props.colors?.border}
      font={props.font}
      transparent={props.transparent ?? true}
      padding={props.padding}
      nodeSpacing={props.nodeSpacing}
      layerSpacing={props.layerSpacing}
      customCss={props.customCss}
      strokeWidth={props.strokeWidth}
      borderRadius={props.borderRadius}
      fontSize={props.fontSize}
      width={props.width}
      height={props.height}
      fit={props.fit}
      maxWidth={props.maxWidth}
      maxHeight={props.maxHeight}
      streaming={props.streaming}
      streamId={props.streamId}
      debounceMs={props.debounceMs}
      label={props.label}
    />
  );

  if (props.scrollable === false) {
    return (
      <View class={props.class} style={props.style}>
        {inner()}
      </View>
    );
  }

  return (
    <Scroll horizontal class={props.class} style={props.style}>
      {inner()}
    </Scroll>
  );
}

export { MermaidView };
