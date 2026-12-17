import assert from "node:assert/strict";
import test from "node:test";
import {
  isBlockStreaming,
  isMermaidLanguage,
  mermaidBlockAnchor,
  resolveMermaidStreamId,
  resolveBlockState,
} from "../tsx/block-identity.ts";

const first = "flowchart LR\n  A[Input] --> B[Render] --> C[Done]";
const second = "sequenceDiagram\n  App->>Ext: POST /render";

test("each diagram in one message gets its own identity", () => {
  const options = { streamIdPrefix: "msg-1" };
  const a = resolveMermaidStreamId({ language: "mermaid", code: first, index: 0 }, options);
  const b = resolveMermaidStreamId({ language: "mermaid", code: second, index: 1 }, options);
  assert.equal(a, "msg-1:index:0");
  assert.equal(b, "msg-1:index:1");
  assert.notEqual(a, b);
});

test("the opening line names a block without an index, and survives streaming", () => {
  const options = { streamIdPrefix: "msg-2" };
  const partial = resolveMermaidStreamId(
    { language: "mermaid", code: "flowchart LR\n  A[Inp", closed: false },
    options,
  );
  const complete = resolveMermaidStreamId(
    { language: "mermaid", code: first, closed: false },
    options,
  );
  assert.match(partial, /^msg-2:anchor:/);
  assert.equal(partial, complete, "appending text at the tail keeps the id");

  // Different diagrams in the same message no longer share one id.
  const other = resolveMermaidStreamId({ language: "mermaid", code: second }, options);
  assert.notEqual(other, complete);
});

test("two blocks that open with the same line share the anchor, as documented", () => {
  const options = { streamIdPrefix: "msg-3" };
  const a = resolveMermaidStreamId({ language: "mermaid", code: "flowchart LR\n  A --> B" }, options);
  const b = resolveMermaidStreamId({ language: "mermaid", code: "flowchart LR\n  C --> D" }, options);
  assert.equal(a, b, "the fallback cannot tell them apart");

  // Which is exactly why the layer's own id wins when it has one.
  const indexed = resolveMermaidStreamId(
    { language: "mermaid", code: "flowchart LR\n  A --> B", index: 1 },
    options,
  );
  assert.equal(indexed, "msg-3:index:1");
});

test("an explicit streamId wins over everything else", () => {
  assert.equal(
    resolveMermaidStreamId(
      { language: "mermaid", code: first, index: 3, blockId: "ignored" },
      { streamIdPrefix: "msg", streamId: "literal" },
    ),
    "literal",
  );
  assert.equal(
    resolveMermaidStreamId(
      { language: "mermaid", code: first, index: 3 },
      { streamIdPrefix: "msg", streamId: (block) => `custom:${block.index}` },
    ),
    "custom:3",
  );
});

test("the layer's own block id is scoped by the prefix", () => {
  assert.equal(
    resolveMermaidStreamId({ language: "mermaid", code: first, blockId: "b7" }, { streamIdPrefix: "msg" }),
    "msg:id:b7",
  );
  assert.equal(
    resolveMermaidStreamId({ language: "mermaid", code: first, id: "b8", blockId: "" }, { streamIdPrefix: "msg" }),
    "msg:id:b8",
  );
});

test("without a scope no id is invented", () => {
  assert.equal(resolveMermaidStreamId({ language: "mermaid", code: first }, {}), undefined);
  assert.equal(
    resolveMermaidStreamId({ language: "mermaid", code: first }, { streamId: "" }),
    undefined,
    "an empty explicit id falls through to the scope check",
  );
});

test("a block reports its own streaming state when it has one", () => {
  assert.equal(isBlockStreaming({ language: "mermaid", code: first, closed: false }, () => false), true);
  assert.equal(isBlockStreaming({ language: "mermaid", code: first, closed: true }, () => true), false);
  assert.equal(isBlockStreaming({ language: "mermaid", code: first }, () => true), true);
  assert.equal(isBlockStreaming({ language: "mermaid", code: first }, () => false), false);
});

test("only mermaid and mmd fences are handled", () => {
  for (const language of ["mermaid", "MMD", " mermaid "]) {
    assert.equal(isMermaidLanguage(language), true, language);
  }
  for (const language of ["ts", "mmdx", "", null, undefined]) {
    assert.equal(isMermaidLanguage(language), false, String(language));
  }
});

test("the anchor skips blank leading lines", () => {
  assert.equal(mermaidBlockAnchor("\n  \nsequenceDiagram\n  A->>B"), "sequenceDiagram");
  assert.equal(mermaidBlockAnchor("   "), "");
});

test("host ids cannot impersonate an index or a generated anchor", () => {
  const options = { streamIdPrefix: "msg" };
  const resolve = (fields) => resolveMermaidStreamId({ code: first, ...fields }, options);
  assert.notEqual(resolve({ id: "block-1" }), resolve({ index: 1 }));
  assert.notEqual(resolve({ id: "index:1" }), resolve({ index: 1 }));
  assert.notEqual(resolve({ id: resolve({}).slice(4) }), resolve({}));
});

test("unfinished opening lines keep a stable fallback identity", () => {
  const id = code => resolveMermaidStreamId({ code, closed: false }, { streamIdPrefix: "msg" });
  for (const code of ["flow", "flowchart", "flowchart LR", "\n flowchart LR"]) {
    assert.equal(id(code), id(""));
  }
  assert.equal(id("flowchart LR\n"), id(first));
});

test("completed single-line diagrams keep their own identity", () => {
  const options = { streamIdPrefix: "msg", streaming: true };
  const id = code => resolveMermaidStreamId({ code, closed: true }, options);
  assert.notEqual(id("graph LR; A-->B"), id("graph LR; B-->C"));
});

test("tsx module graph has no circular imports and index preserves all exports", async () => {
  const { readdirSync, readFileSync } = await import("node:fs");
  const { join, dirname } = await import("node:path");
  const { fileURLToPath } = await import("node:url");

  const tsxDir = join(dirname(fileURLToPath(import.meta.url)), "..", "tsx");
  const files = readdirSync(tsxDir).filter((f) => f.endsWith(".ts") || f.endsWith(".tsx"));
  const byStem = new Map(files.map((f) => [f.replace(/\.tsx?$/, ""), f]));

  const graph = new Map();
  for (const file of files) {
    const src = readFileSync(join(tsxDir, file), "utf8");
    const deps = [];
    for (const match of src.matchAll(/\bfrom\s+["']\.\/([^"']+)["']/g)) {
      const target = byStem.get(match[1]);
      assert.ok(target, `${file} imports unknown local module ./${match[1]}`);
      deps.push(target);
    }
    graph.set(file, deps);
  }

  // Standard 3-color DFS cycle detection across all files in tsx/.
  const state = new Map(); // 0=unvisited, 1=visiting, 2=done
  const dfs = (node, stack) => {
    state.set(node, 1);
    for (const dep of graph.get(node) ?? []) {
      const st = state.get(dep) ?? 0;
      assert.notEqual(st, 1, `circular import detected: ${[...stack, dep].join(" -> ")}`);
      if (st === 0) dfs(dep, [...stack, dep]);
    }
    state.set(node, 2);
  };
  for (const file of files) {
    if ((state.get(file) ?? 0) === 0) dfs(file, [file]);
  }

  // Verify index.tsx re-exports all public symbols.
  const indexSrc = readFileSync(join(tsxDir, "index.tsx"), "utf8");
  for (const symbol of [
    "MermaidDiagram",
    "MermaidDiagramProps",
    "MermaidErrorEvent",
    "MermaidErrorKind",
    "MermaidRenderEvent",
    "MermaidViewer",
    "MermaidViewerProps",
    "createMermaidCodeBlockRenderer",
    "MermaidCodeBlockOptions",
    "MermaidView",
    "BEAUTIFUL_THEMES",
    "fromShikiTheme",
    "MermaidBridge",
  ]) {
    assert.ok(indexSrc.includes(symbol), `tsx/index.tsx must continue exporting ${symbol}`);
  }
});

test("closing a single-line fence commits unchanged text under the final anchor", () => {
  const options = { streamIdPrefix: "msg" };
  for (const revision of [undefined, 42]) {
    const block = { code: "graph LR; A-->B", revision };
    const draft = resolveBlockState({ ...block, closed: false }, options);
    const final = resolveBlockState({ ...block, closed: true }, options);
    assert.notEqual(draft.streamId, final.streamId);
    assert.equal(draft.streamVersion, undefined);
    assert.ok(Number.isFinite(final.streamVersion));
    const named = resolveBlockState({ ...block, closed: false, index: 0 }, options);
    assert.equal(named.streamVersion, revision);
  }
});
