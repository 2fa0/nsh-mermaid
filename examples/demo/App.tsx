import { mount, Scroll, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { MermaidDiagram, type MermaidThemeName } from "nsh-mermaid/tsx";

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
  B --> C[Merman Rust Engine]
  C --> D[Base64 SVG Data URI]
  D --> E[Native resvg Image]`,
  },
  {
    id: "sequence",
    label: "Sequence",
    code: `sequenceDiagram
  participant App as NSH TSX App
  participant Ext as nsh-mermaid (Rust)
  participant Engine as Merman
  App->>Ext: <MermaidView code theme />
  Ext->>Engine: RenderRequest::svg
  Engine-->>Ext: SVG + ViewBox
  Ext-->>App: Native <Image> (resvg)`,
  },
  {
    id: "state",
    label: "State",
    code: `stateDiagram-v2
  [*] --> Idle
  Idle --> Parsing: code changed
  Parsing --> Cached: SVG ready
  Cached --> Idle: cache hit`,
  },
  {
    id: "class",
    label: "Class",
    code: `classDiagram
  class MermaidView {
    +String code
    +String theme
    +Option~f32~ width
    +Option~f32~ height
  }
  class RenderedDiagram {
    +String svg
    +String data_uri
    +f32 width
    +f32 height
  }
  MermaidView --> RenderedDiagram : renders`,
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
    string data_uri
  }`,
  },
];

const THEMES: MermaidThemeName[] = ["auto", "default", "dark", "forest", "neutral"];

function App() {
  const selectedId = signal(SAMPLES[0].id);
  const selectedTheme = signal<MermaidThemeName>("auto");

  const currentSample = () => SAMPLES.find((s) => s.id === selectedId()) ?? SAMPLES[0];

  return (
    <View class="flex-1 bg-background p-5 gap-4">
      <View class="gap-1">
        <Text class="text-xl font-semibold text-foreground">nsh-mermaid</Text>
        <Text class="text-sm text-muted-foreground">
          Native Mermaid diagrams in NSH powered by Merman — zero WebView
        </Text>
      </View>

      <View class="flex-row flex-wrap gap-2">
        {SAMPLES.map((sample) => (
          <Button
            onPress={() => selectedId.set(sample.id)}
            class={() =>
              selectedId() === sample.id
                ? "px-3 py-1.5 rounded-lg bg-primary"
                : "px-3 py-1.5 rounded-lg bg-secondary"
            }
          >
            <Text
              class={() =>
                selectedId() === sample.id
                  ? "text-sm font-medium text-primary-foreground"
                  : "text-sm text-secondary-foreground"
              }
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
            onPress={() => selectedTheme.set(t)}
            class={() =>
              selectedTheme() === t
                ? "px-2.5 py-1 rounded-md bg-accent border border-border"
                : "px-2.5 py-1 rounded-md border border-border"
            }
          >
            <Text class="text-xs text-foreground">{t}</Text>
          </Button>
        ))}
      </View>

      <Scroll class="flex-1 rounded-xl border border-border bg-card p-4">
        <MermaidDiagram code={currentSample().code} theme={selectedTheme()} />
      </Scroll>
    </View>
  );
}

mount(App);
