/**
 * Per-block identity for Mermaid fences rendered inside a Markdown view.
 *
 * These helpers hold no NSH or JSX imports, so they are the part of the `TextView` adapter that
 * can be unit-tested from Node (`node --test tests/text-view.test.mjs`).
 */

/** Shape passed to `nsh/base`'s `<TextView renderCodeBlock={...} />`. */
export interface TextViewCodeBlock {
  language?: string | null;
  code: string;
  /**
   * `CodeBlock.id`: the Markdown layer's own stable id for this block, when it assigns one.
   * `nsh/base` hands the id back with a block's actions, so it is the best identity available.
   */
  id?: string | null;
  /** A stable id for this block under any other name the layer uses. Wins over `id`. */
  blockId?: string | null;
  /**
   * Zero-based position of the block in the document. When present, it is turned into
   * `<prefix>:index:<index>`, so several diagrams in one message never share an identity.
   */
  index?: number;
  /**
   * Revision of `code`, bumped by the layer every time it writes this block. Forwarded as
   * `streamVersion` so a new block holding an identical diagram still gets its own render.
   */
  revision?: number;
  /** Whether the fence is finished. `false` means the block is still being generated. */
  closed?: boolean;
}

/** The identity-related part of the adapter options. */
export interface MermaidIdentityOptions {
  /**
   * Whether the surrounding Markdown document is still streaming.
   * Accepts a boolean or a reactive getter `() => boolean` (for example `() => streaming()`).
   * A block's own `closed` field wins when the layer provides one.
   */
  streaming?: boolean | (() => boolean);
  /**
   * Scope for the ids this adapter derives, typically the message id (`"msg-42"`). Blocks of
   * different messages must not share an identity, or a recycled view can show one message's
   * diagram in another.
   */
  streamIdPrefix?: string;
  /** Optional per-block `streamId` resolver. Takes precedence over every derived identity. */
  streamId?: string | ((block: TextViewCodeBlock) => string | undefined);
}

const MERMAID_LANGUAGES = new Set(["mermaid", "mmd"]);

/** Returns whether a fenced code block language tag targets Mermaid. */
export function isMermaidLanguage(language?: string | null): boolean {
  if (!language) return false;
  return MERMAID_LANGUAGES.has(language.trim().toLowerCase());
}

/**
 * The stable part of a block's text: its first non-empty line.
 *
 * A block being generated grows at its tail, so the head is the only part that can name it
 * without changing on every token. Two blocks that open with the same line (two `flowchart LR`
 * fences in one message) share this anchor, which is why the Markdown layer should pass
 * `blockId` / `index` whenever it can.
 */
export function mermaidBlockAnchor(code: string): string {
  for (const line of code.split("\n")) {
    const trimmed = line.trim();
    if (trimmed.length > 0) {
      return trimmed;
    }
  }
  return "";
}

/** FNV-1a over a short string: stable across runs, and short enough for a prop value. */
function shortHash(value: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < value.length; i += 1) {
    hash ^= value.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(36);
}

/**
 * The identity this adapter gives one Mermaid block.
 *
 * Order of preference:
 *
 * 1. the explicit `streamId` option (a string, or a function of the block);
 * 2. the layer's own `blockId` / `id`;
 * 3. the block's `index`;
 * 4. the block's opening line, scoped by `streamIdPrefix`.
 *
 * The first three are exact. The fourth needs `streamIdPrefix` to be meaningful across
 * messages, and cannot tell two blocks that open with the same line apart.
 */
export function resolveMermaidStreamId(
  block: TextViewCodeBlock,
  options: MermaidIdentityOptions = {},
): string | undefined {
  if (typeof options.streamId === "function") {
    return options.streamId(block);
  }
  if (options.streamId) {
    return options.streamId;
  }
  const scope = options.streamIdPrefix;
  if (!scope) {
    // Without a scope an id would collide with the same id in another message.
    return undefined;
  }
  const explicit = block.blockId || block.id;
  if (typeof explicit === "string" && explicit.length > 0) {
    return `${scope}:id:${explicit}`;
  }
  if (typeof block.index === "number" && Number.isFinite(block.index)) {
    return `${scope}:index:${block.index}`;
  }
  const anchor = mermaidBlockAnchor(block.code);
  if (anchor.length === 0) {
    return `${scope}:anchor:`;
  }
  return `${scope}:anchor:${shortHash(anchor)}`;
}

/**
 * Whether a block is still being generated.
 *
 * A block that knows its own state decides: `closed: false` is still being written however the
 * rest of the document is doing, and `closed: true` is finished even while a later fence is
 * streaming. Without the field the host's document-level flag is the answer.
 */
export function isBlockStreaming(
  block: TextViewCodeBlock,
  fallback: () => boolean,
): boolean {
  if (block.closed === false) return true;
  if (block.closed === true) return false;
  return fallback();
}
