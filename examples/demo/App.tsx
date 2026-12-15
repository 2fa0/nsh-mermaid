import { mount, Scroll, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import {
  BEAUTIFUL_THEMES,
  MermaidDiagram,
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

const MONO_PRESET: DiagramColors = {
  bg: "#0a1628",
  fg: "#60a5fa",
};

function App() {
  const selectedId = signal(SAMPLES[0].id);
  const selectedTheme = signal<MermaidThemeName>("auto");
  const transparent = signal(false);
  const useMonoOverride = signal(false);
  // Fits every diagram into 320 points, the narrowest window §03 asks about.
  const fitContain = signal(false);
  const streamBlock = signal("A");
  const streamCode = signal("");
  const streamStep = signal(0);
  const streaming = signal(false);
  const streamTimer = signal<number | undefined>(undefined);

  const stopStream = () => {
    clearTimeout(streamTimer());
    streamTimer.set(undefined);
  };

  const streamScript = () => STREAM_BLOCKS[streamBlock()] ?? STREAM_BLOCKS.A;

  const advanceStream = () => {
    const script = streamScript();
    const step = streamStep();
    // Streaming first: the half-written source must never be rendered as final.
    streaming.set(true);
    if (step >= script.length) {
      streamCode.set("");
      streamStep.set(0);
      return;
    }
    streamCode.set(streamCode() + script[step]);
    streamStep.set(step + 1);
  };

  const switchBlock = () => {
    stopStream();
    streamBlock.set(streamBlock() === "A" ? "B" : "A");
    streamCode.set("");
    streamStep.set(0);
    streaming.set(false);
  };

  /** Types a block out every 40 ms, faster than the component's 150 ms quiet period. */
  const autoFeed = () => {
    stopStream();
    const script = streamScript();
    streamCode.set("");
    streamStep.set(0);
    streaming.set(true);
    let next = 0;
    const tick = () => {
      if (next >= script.length) {
        streaming.set(false);
        streamTimer.set(undefined);
        return;
      }
      streamCode.set(streamCode() + script[next]);
      next += 1;
      streamStep.set(next);
      streamTimer.set(setTimeout(tick, 40));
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
          <Button
            onPress={() => {
              stopStream();
              streaming.set(false);
            }}
            class="px-2.5 py-1 rounded-md border border-border"
          >
            <Text class="text-xs text-foreground">结束生成</Text>
          </Button>
          <Button onPress={switchBlock} class="px-2.5 py-1 rounded-md border border-border">
            <Text class="text-xs text-foreground">切换消息</Text>
          </Button>
          <Text class="text-xs text-muted-foreground">
            {() =>
              `${streamBlock()} · ${streaming() ? "生成中" : "已结束"} · ${streamStep()}/${streamScript().length}`}
          </Text>
        </View>
        <View class="rounded-lg border border-border p-2">
          <MermaidDiagram
            code={streamCode()}
            streaming={streaming()}
            streamId={streamBlock()}
            theme={selectedTheme()}
            transparent={transparent()}
            scrollable={false}
          />
        </View>
      </View>

      <Scroll class="flex-1 rounded-xl border border-border bg-card p-4">
        <MermaidDiagram
          code={currentSample().code}
          theme={useMonoOverride() ? "base" : selectedTheme()}
          darkTheme="tokyo-night"
          colors={useMonoOverride() ? MONO_PRESET : undefined}
          transparent={transparent()}
          fit={fitContain() ? "contain" : undefined}
          maxWidth={fitContain() ? 320 : undefined}
        />
      </Scroll>
    </View>
  );
}

mount(App);
