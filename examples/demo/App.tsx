import { mount, Scroll, signal, Text, View } from "nsh";
import { Button, TextView } from "nsh/base";
import {
  BEAUTIFUL_THEMES,
  MermaidDiagram,
  MermaidViewer,
  createMermaidCodeBlockRenderer,
  type DiagramColors,
  type MermaidThemeName,
} from "nsh-mermaid/tsx";

interface Sample {
  id: string;
  label: string;
  code: string;
}

const SAMPLES: Sample[] = [
  {
    id: "flowchart",
    label: "Flowchart",
    code: `flowchart TD
  A[Markdown Fence] --> B[nsh-mermaid nshm]
  B --> C[Two-Color sRGB Palette]
  C --> D[Merman Rust Engine]
  D --> E[Native resvg Image]`,
  },
  {
    id: "sequence",
    label: "Sequence",
    code: `sequenceDiagram
  participant App as NSH TSX App
  participant Ext as nsh-mermaid (Rust)
  participant Engine as Merman
  App->>Ext: <MermaidDiagram theme colors />
  Ext->>Engine: RenderRequest::svg
  Engine-->>Ext: SVG + ViewBox + Backdrop
  Ext-->>App: Native <Image> (resvg)`,
  },
  {
    id: "state",
    label: "State",
    code: `stateDiagram-v2
  [*] --> Idle
  Idle --> Parsing: code or theme changed
  Parsing --> Cached: SVG ready
  Cached --> Idle: cache hit`,
  },
  {
    id: "class",
    label: "Class",
    code: `classDiagram
  class DiagramColors {
    +String bg
    +String fg
    +Option~String~ accent
    +Option~String~ line
  }
  class RenderOptions {
    +MermaidTheme theme
    +bool transparent
    +Option~f32~ padding
  }
  RenderOptions --> DiagramColors : resolves`,
  },
  {
    id: "er",
    label: "ER Diagram",
    code: `erDiagram
  APP ||--o{ DIAGRAM : renders
  DIAGRAM ||--|| CACHE_ENTRY : stores
  CACHE_ENTRY {
    string source
    string theme
    bool transparent
    string data_uri
  }`,
  },
];

const THEMES: MermaidThemeName[] = ["auto", ...BEAUTIFUL_THEMES];

/**
 * Source the demo types out in pieces, the way an agent streams a fence: the first
 * presses leave the flowchart half-written so it does not parse.
 */
const STREAM_BLOCKS: Record<string, string[]> = {
  A: ["flowchart LR\n  A[开始", "] --> B", "[结束", "]"],
  B: ["sequenceDiagram\n  App->>Ext: render", "\n  Ext-->>App: SVG"],
};

/**
 * Long enough for about two seconds of continuous input at `SUSTAINED_INTERVAL_MS`.
 * With the default 150 ms quiet period and the 600 ms commit cap it committed 6 times
 * over ~3.5 s in a headless run, instead of once per character.
 */
const SUSTAINED_SOURCE = `flowchart LR
  A[输入] --> B[解析] --> C[布局] --> D[渲染] --> E[缓存] --> F[显示] --> G[完成]`;

const SUSTAINED_INTERVAL_MS = 25;

/** The text both A and B can end up holding, for the "same text, new message" case. */
const SHARED_TEXT = "flowchart LR\n  A[开始] --> B[结束]";

/** Not started, being generated, or finished: only a finished block shows parse errors. */
type StreamPhase = "idle" | "streaming" | "done";

const MONO_PRESET: DiagramColors = {
  bg: "#0a1628",
  fg: "#60a5fa",
};

const MARKDOWN_SAMPLE = [
  "### AI Agent Architecture",
  "",
  "Mixed Markdown rendered via `nsh/base` `<TextView>` + `createMermaidCodeBlockRenderer`:",
  "",
  "```mermaid",
  "flowchart LR",
  "  Prompt[User Prompt] --> Agent[AI Agent]",
  "  Agent --> TextView[NSH TextView]",
  "  TextView --> Viewer[MermaidViewer]",
  "```",
  "",
  "Non-Mermaid fenced blocks fall back cleanly:",
  "",
  "```rust",
  "let options = RenderOptions::with_theme(MermaidTheme::Auto);",
  "let diagram = render_mermaid(source, &options)?;",
  "```",
].join("\n");

function App() {
  const selectedId = signal(SAMPLES[0].id);
  const selectedTheme = signal<MermaidThemeName>("auto");
  const transparent = signal(false);
  const useMonoOverride = signal(false);
  // Fits every diagram into 320 points, the narrowest window §03 asks about.
  const fitContain = signal(false);
  const showMarkdownDemo = signal(false);
  const streamBlock = signal("A");
  const streamCode = signal("");
  // Progress is "done / total" with the unit of the current mode: segments while stepping by
  // hand, characters while typing continuously. Mixing the two made the numerator exceed the
  // denominator.
  const streamDone = signal(0);
  const streamTotal = signal(0);
  // Bumped on every write to `streamCode`: the component uses it to tell "this message has the
  // same text as the previous one" from "this message's text has not arrived".
  const streamRevision = signal(0);
  // `idle` and `streaming` both pass `streaming` to the component, so an empty or half-written
  // source stays a placeholder instead of flashing `Mermaid source is empty` before the first
  // character arrives. Only `done` may report a parse error.
  const streamPhase = signal<StreamPhase>("idle");
  const streamTimer = signal<number | undefined>(undefined);
  // Unmounting the diagram mid-stream must not leave a timer that writes afterwards.
  const diagramMounted = signal(true);
  // Result of the scripted-timer self check, shown next to its button.
  const timerCheck = signal<"" | "运行中" | "通过：旧定时器已取消" | "失败：旧定时器仍在写入">("");

  const stopStream = () => {
    clearTimeout(streamTimer());
    streamTimer.set(undefined);
  };

  const streamScript = () => STREAM_BLOCKS[streamBlock()] ?? STREAM_BLOCKS.A;

  const writeCode = (next: string) => {
    streamCode.set(next);
    streamRevision.set(streamRevision() + 1);
  };

  const advanceStream = () => {
    // A running feed would keep appending between presses; manual steps take over.
    stopStream();
    const script = streamScript();
    const done = streamDone();
    streamPhase.set("streaming");
    streamTotal.set(script.length);
    if (done >= script.length) {
      writeCode("");
      streamDone.set(0);
      streamTotal.set(0);
      return;
    }
    writeCode(streamCode() + script[done]);
    streamDone.set(done + 1);
    // The last segment completes the text: the numerator lands on the denominator and the
    // block stops generating on its own.
    if (done + 1 === script.length) {
      streamPhase.set("done");
    }
  };

  const switchBlock = () => {
    stopStream();
    // Order matters, because every write is a commit of its own: the new block is never
    // paired with text typed for the old one, and an empty block is never marked finished.
    // A new message has not started generating: nothing to parse, so nothing to report.
    streamPhase.set("idle");
    streamBlock.set(streamBlock() === "A" ? "B" : "A");
    writeCode("");
    streamDone.set(0);
    streamTotal.set(0);
  };

  /** A finished message whose text is byte-identical to the other block's. */
  const switchToSameText = () => {
    stopStream();
    streamPhase.set("done");
    streamBlock.set(streamBlock() === "A" ? "B" : "A");
    writeCode(SHARED_TEXT);
    streamDone.set(1);
    streamTotal.set(1);
  };

  /**
   * Runs a feed and takes over by hand in the same tick, then checks that the feed's timer is
   * gone: a surviving one would append another segment after the takeover.
   */
  const runTimerCheck = () => {
    stopStream();
    timerCheck.set("运行中");
    autoFeed();
    const afterFeed = streamCode();
    advanceStream();
    const afterTakeover = streamCode();
    if (afterTakeover === afterFeed) {
      timerCheck.set("失败：手动一步没有写入");
      return;
    }
    setTimeout(() => {
      timerCheck.set(
        streamCode() === afterTakeover
          ? "通过：旧定时器已取消"
          : "失败：旧定时器仍在写入",
      );
    }, 300);
  };

  const endStream = () => {
    stopStream();
    // Commits the text still pending in the component at once, then reports its errors.
    streamPhase.set("done");
    streamDone.set(streamTotal());
  };

  /** Types the block's segments every 40 ms, faster than the component's 150 ms quiet period. */
  const autoFeed = () => {
    const script = streamScript();
    stopStream();
    streamPhase.set("streaming");
    streamTotal.set(script.length);
    streamDone.set(0);
    writeCode("");
    let next = 0;
    const tick = () => {
      if (next >= script.length) {
        streamPhase.set("done");
        streamTimer.set(undefined);
        return;
      }
      writeCode(streamCode() + script[next]);
      next += 1;
      streamDone.set(next);
      streamTimer.set(setTimeout(tick, 40));
    };
    tick();
  };

  /** Feeds one character every 25 ms for about two seconds of continuous input. */
  const sustainedFeed = () => {
    stopStream();
    const source = SUSTAINED_SOURCE;
    streamPhase.set("streaming");
    streamTotal.set(source.length);
    streamDone.set(0);
    writeCode("");
    let next = 0;
    const tick = () => {
      if (next >= source.length) {
        streamPhase.set("done");
        streamTimer.set(undefined);
        return;
      }
      writeCode(streamCode() + source[next]);
      next += 1;
      streamDone.set(next);
      streamTimer.set(setTimeout(tick, SUSTAINED_INTERVAL_MS));
    };
    tick();
  };

  const currentSample = () => SAMPLES.find((s) => s.id === selectedId()) ?? SAMPLES[0];

  return (
    <View class="flex-1 bg-background p-5 gap-4">
      <View class="gap-1">
        <Text class="text-xl font-semibold text-foreground">nsh-mermaid</Text>
        <Text class="text-sm text-muted-foreground">
          Native Mermaid diagrams in NSH with beautiful-mermaid theming — zero WebView
        </Text>
      </View>

      <View class="flex-row flex-wrap gap-2">
        {SAMPLES.map((sample) => (
          <Button
            onPress={() => selectedId.set(sample.id)}
            class="px-3 py-1.5 rounded-lg"
            classList={{
              "bg-primary": selectedId() === sample.id,
              "bg-secondary": selectedId() !== sample.id,
            }}
          >
            <Text
              class="text-sm"
              classList={{
                "font-medium": selectedId() === sample.id,
                "text-primary-foreground": selectedId() === sample.id,
                "text-secondary-foreground": selectedId() !== sample.id,
              }}
            >
              {sample.label}
            </Text>
          </Button>
        ))}
      </View>

      <View class="flex-row flex-wrap items-center gap-2">
        <Text class="text-xs text-muted-foreground">Theme:</Text>
        {THEMES.map((t) => (
          <Button
            onPress={() => {
              useMonoOverride.set(false);
              selectedTheme.set(t);
            }}
            class="px-2.5 py-1 rounded-md border border-border"
            classList={{ "bg-accent": !useMonoOverride() && selectedTheme() === t }}
          >
            <Text class="text-xs text-foreground">{t}</Text>
          </Button>
        ))}
      </View>

      <View class="flex-row flex-wrap items-center gap-2">
        <Button
          onPress={() => transparent.set(!transparent())}
          class="px-2.5 py-1 rounded-md border border-border"
          classList={{ "bg-accent": transparent() }}
        >
          <Text class="text-xs text-foreground">
            {() => (transparent() ? "Transparent: ON" : "Transparent: OFF")}
          </Text>
        </Button>

        <Button
          onPress={() => useMonoOverride.set(!useMonoOverride())}
          class="px-2.5 py-1 rounded-md border border-border"
          classList={{ "bg-accent": useMonoOverride() }}
        >
          <Text class="text-xs text-foreground">
            {() => (useMonoOverride() ? "Mono Mode (#0a1628 / #60a5fa): ON" : "Try Mono Mode")}
          </Text>
        </Button>

        <Button
          onPress={() => fitContain.set(!fitContain())}
          class="px-2.5 py-1 rounded-md border border-border"
          classList={{ "bg-accent": fitContain() }}
        >
          <Text class="text-xs text-foreground">
            {() => (fitContain() ? "Fit 320: ON" : "Fit 320: OFF")}
          </Text>
        </Button>

        <Button
          onPress={() => showMarkdownDemo.set(!showMarkdownDemo())}
          class="px-2.5 py-1 rounded-md border border-border"
          classList={{ "bg-accent": showMarkdownDemo() }}
        >
          <Text class="text-xs text-foreground">
            {() => (showMarkdownDemo() ? "TextView Markdown: ON" : "TextView Markdown: OFF")}
          </Text>
        </Button>
      </View>

      <View class="gap-2 rounded-xl border border-border p-3">
        <View class="flex-row flex-wrap items-center gap-2">
          <Text class="text-xs text-muted-foreground">Streaming:</Text>
          <Button onPress={advanceStream} class="px-2.5 py-1 rounded-md border border-border">
            <Text class="text-xs text-foreground">逐段输入</Text>
          </Button>
          <Button onPress={autoFeed} class="px-2.5 py-1 rounded-md border border-border">
            <Text class="text-xs text-foreground">自动输入</Text>
          </Button>
          <Button onPress={sustainedFeed} class="px-2.5 py-1 rounded-md border border-border">
            <Text class="text-xs text-foreground">持续输入 2s</Text>
          </Button>
          <Button onPress={endStream} class="px-2.5 py-1 rounded-md border border-border">
            <Text class="text-xs text-foreground">结束生成</Text>
          </Button>
          <Button onPress={switchBlock} class="px-2.5 py-1 rounded-md border border-border">
            <Text class="text-xs text-foreground">切换消息</Text>
          </Button>
          <Button
            onPress={switchToSameText}
            class="px-2.5 py-1 rounded-md border border-border"
          >
            <Text class="text-xs text-foreground">相同正文的消息</Text>
          </Button>
          <Button
            onPress={runTimerCheck}
            class="px-2.5 py-1 rounded-md border border-border"
          >
            <Text class="text-xs text-foreground">定时器自检</Text>
          </Button>
          <Button
            onPress={() => diagramMounted.set(!diagramMounted())}
            class="px-2.5 py-1 rounded-md border border-border"
            classList={{ "bg-accent": !diagramMounted() }}
          >
            <Text class="text-xs text-foreground">
              {() => (diagramMounted() ? "卸载流式图" : "挂载流式图")}
            </Text>
          </Button>
          <Text class="text-xs text-muted-foreground">
            {() => {
              const phase =
                streamPhase() === "idle" ? "未开始" : streamPhase() === "streaming" ? "生成中" : "已结束";
              // Two counters in the unit of the current mode; the numerator never exceeds the
              // denominator because both are set when a mode starts.
              const check = timerCheck() ? ` · ${timerCheck()}` : "";
              return `${streamBlock()} · ${phase} · ${streamDone()}/${streamTotal()}${check}`;
            }}
          </Text>
        </View>
        <View class="gap-2 rounded-lg border border-border p-2">
          {() =>
            diagramMounted() ? (
              <MermaidDiagram
                code={streamCode()}
                streaming={streamPhase() !== "done"}
                streamId={streamBlock()}
                streamVersion={streamRevision()}
                theme={selectedTheme()}
                transparent={transparent()}
                showStreamStats
                scrollable={false}
              />
            ) : (
              <Text class="text-xs text-muted-foreground">流式图已卸载</Text>
            )
          }
        </View>
      </View>

      <Scroll class="flex-1 rounded-xl border border-border bg-card p-4">
        {() =>
          showMarkdownDemo() ? (
            <TextView
              markdown={MARKDOWN_SAMPLE}
              class="gap-3 text-sm text-foreground"
              renderCodeBlock={createMermaidCodeBlockRenderer({
                streamIdPrefix: "demo-md",
                diagramProps: {
                  theme: useMonoOverride() ? "base" : selectedTheme(),
                  darkTheme: "tokyo-night",
                  colors: useMonoOverride() ? MONO_PRESET : undefined,
                  transparent: transparent(),
                },
              })}
            />
          ) : (
            <MermaidViewer
              title={currentSample().label}
              code={currentSample().code}
              theme={useMonoOverride() ? "base" : selectedTheme()}
              darkTheme="tokyo-night"
              colors={useMonoOverride() ? MONO_PRESET : undefined}
              transparent={transparent()}
              fit={fitContain() ? "contain" : undefined}
              maxWidth={fitContain() ? 320 : undefined}
            />
          )
        }
      </Scroll>
    </View>
  );
}

mount(App);
