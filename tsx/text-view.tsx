import { Scroll, Text, View } from "nsh";

import { MermaidDiagram } from "./index";
import { MermaidViewer, type MermaidViewerProps } from "./viewer";

/** Shape passed to `nsh/base`'s `<TextView renderCodeBlock={...} />`. */
export interface TextViewCodeBlock {
  language?: string | null;
  code: string;
}

export interface MermaidCodeBlockOptions {
  /**
   * Whether the surrounding Markdown document is still streaming.
   * Accepts a boolean or a reactive getter `() => boolean` (for example `() => streaming()`).
   */
  streaming?: boolean | (() => boolean);
  /** Prefix used to derive stable `streamId` values for Mermaid blocks in this message. */
  streamIdPrefix?: string;
  /** Optional per-block `streamId` resolver (takes precedence over `streamIdPrefix`). */
  streamId?: string | ((block: TextViewCodeBlock) => string | undefined);
  /**
   * Render Mermaid blocks with the interactive [`MermaidViewer`] (default: `true`).
   * Set to `false` to render bare [`MermaidDiagram`] without a toolbar.
   */
  viewer?: boolean;
  /** Extra props forwarded to [`MermaidViewer`] / [`MermaidDiagram`]. */
  diagramProps?: Partial<
    Omit<MermaidViewerProps, "code" | "streaming" | "streamId" | "streamVersion">
  >;
  /**
   * Renderer for non-Mermaid fenced code blocks.
   * Because `TextView`'s `renderCodeBlock` replaces default code block rendering for all
   * languages, omitting this uses a clean monospace scrollable card as a fallback.
   */
  renderFallback?: (block: TextViewCodeBlock) => unknown;
}

const MERMAID_LANGUAGES = new Set(["mermaid", "mmd"]);

/** Returns whether a fenced code block language tag targets Mermaid. */
export function isMermaidLanguage(language?: string | null): boolean {
  if (!language) return false;
  return MERMAID_LANGUAGES.has(language.trim().toLowerCase());
}

function defaultCodeBlockFallback(block: TextViewCodeBlock) {
  return (
    <View class="rounded-lg border border-border bg-muted p-3 gap-1.5">
      {block.language ? (
        <Text class="text-xs font-medium text-muted-foreground">{block.language}</Text>
      ) : null}
      <Scroll horizontal>
        <Text class="font-mono text-xs text-foreground">{block.code}</Text>
      </Scroll>
    </View>
  );
}

/**
 * Creates a `renderCodeBlock` callback for `nsh/base`'s `<TextView />` that renders
 * ```` ```mermaid ```` (and ```` ```mmd ````) fences with `<MermaidViewer>` (or
 * `<MermaidDiagram>`) while delegating all other languages to `renderFallback`.
 */
export function createMermaidCodeBlockRenderer(options: MermaidCodeBlockOptions = {}) {
  const useViewer = options.viewer ?? true;
  const resolveStreaming = () =>
    typeof options.streaming === "function" ? options.streaming() : Boolean(options.streaming);

  return (block: TextViewCodeBlock) => {
    if (!isMermaidLanguage(block.language)) {
      return options.renderFallback
        ? options.renderFallback(block)
        : defaultCodeBlockFallback(block);
    }

    const streamId =
      typeof options.streamId === "function"
        ? options.streamId(block)
        : (options.streamId ??
          (options.streamIdPrefix ? `${options.streamIdPrefix}:mermaid` : undefined));

    if (useViewer) {
      return (
        <MermaidViewer
          {...options.diagramProps}
          code={block.code}
          streaming={resolveStreaming()}
          streamId={streamId}
        />
      );
    }

    return (
      <MermaidDiagram
        {...options.diagramProps}
        code={block.code}
        streaming={resolveStreaming()}
        streamId={streamId}
      />
    );
  };
}
