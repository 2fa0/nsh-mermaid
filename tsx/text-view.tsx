import { Scroll, Text, View } from "nsh";

import {
  isBlockStreaming,
  isMermaidLanguage,
  resolveMermaidStreamId,
  type MermaidIdentityOptions,
  type TextViewCodeBlock,
} from "./block-identity";
import { MermaidDiagram } from "./diagram";
import { MermaidViewer, type MermaidViewerProps } from "./viewer";

export type { TextViewCodeBlock };

export interface MermaidCodeBlockOptions extends MermaidIdentityOptions {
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
   *
   * `TextView`'s `renderCodeBlock` replaces the default rendering for *every* language, so this
   * adapter always gets the final say. The default is a plain monospace card, which has no
   * syntax highlighting.
   *
   * Returning `null` / `undefined` is passed through to `TextView` unchanged. That is only a
   * fallback into its own highlighter if the host tolerates an empty render — `TextView` may
   * require an element — so the reliable answer today is to plug your own highlight component
   * in here until the upstream "unhandled" return value exists.
   */
  renderFallback?: (block: TextViewCodeBlock) => unknown;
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
 *
 * Give it a `streamIdPrefix` (the message id): every Mermaid block then gets its own identity,
 * a stable one while the fence is still being written, and `streamVersion` when the Markdown
 * layer supplies a `revision`. That is what keeps a virtualized message list from showing one
 * block's diagram in another block's slot after a reload, an edit or a regeneration.
 *
 * ```tsx
 * const renderCodeBlock = createMermaidCodeBlockRenderer({
 *   streamIdPrefix: message.id,
 *   streaming: () => isStreaming(),
 * });
 * ```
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

    const streaming = isBlockStreaming(block, resolveStreaming);
    const streamId = resolveMermaidStreamId(block, { ...options, streaming });
    const streamVersion =
      typeof block.revision === "number" && Number.isFinite(block.revision)
        ? block.revision
        : undefined;

    if (useViewer) {
      return (
        <MermaidViewer
          {...options.diagramProps}
          code={block.code}
          streaming={streaming}
          streamId={streamId}
          streamVersion={streamVersion}
        />
      );
    }

    return (
      <MermaidDiagram
        {...options.diagramProps}
        code={block.code}
        streaming={streaming}
        streamId={streamId}
        streamVersion={streamVersion}
      />
    );
  };
}
