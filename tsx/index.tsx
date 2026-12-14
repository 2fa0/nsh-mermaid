import { colorScheme, Scroll, View, type StyleProp, type ViewStyle } from "nsh";
import { MermaidView } from "nsh-mermaid";

export type MermaidThemeName = "auto" | "default" | "dark" | "forest" | "neutral" | "base";

export interface MermaidDiagramProps {
  /** Mermaid diagram source text. */
  code: string;
  /** Theme preset; `"auto"` tracks NSH's reactive `colorScheme()`. */
  theme?: MermaidThemeName;
  /** Optional explicit width in logical points. */
  width?: number;
  /** Optional explicit height in logical points. */
  height?: number;
  /** Wrap the diagram in a horizontally scrollable container (default: `true`). */
  scrollable?: boolean;
  /** Accessible label for screen readers. */
  label?: string;
  class?: string;
  style?: StyleProp<ViewStyle>;
}

/**
 * Ergonomic TSX wrapper around the native Rust `<MermaidView>` component.
 * Automatically tracks NSH's light/dark `colorScheme()` when `theme="auto"`.
 */
export function MermaidDiagram(props: MermaidDiagramProps) {
  const resolvedTheme = () => {
    const requested = props.theme ?? "auto";
    if (requested === "auto") {
      return colorScheme() === "dark" ? "dark" : "default";
    }
    return requested;
  };

  const inner = () => (
    <MermaidView
      code={props.code}
      theme={resolvedTheme()}
      width={props.width}
      height={props.height}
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
