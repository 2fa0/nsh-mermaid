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

const MONO_PRESET: DiagramColors = {
  bg: "#0a1628",
  fg: "#60a5fa",
};

function App() {
  const selectedId = signal(SAMPLES[0].id);
  const selectedTheme = signal<MermaidThemeName>("auto");
  const transparent = signal(false);
  const useMonoOverride = signal(false);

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
      </View>

      <Scroll class="flex-1 rounded-xl border border-border bg-card p-4">
        <MermaidDiagram
          code={currentSample().code}
          theme={useMonoOverride() ? "base" : selectedTheme()}
          darkTheme="tokyo-night"
          colors={useMonoOverride() ? MONO_PRESET : undefined}
          transparent={transparent()}
        />
      </Scroll>
    </View>
  );
}

mount(App);
