import { Clipboard, Scroll, Text, View, effect, signal } from "nsh";
import { Button, Dialog } from "nsh/base";

import {
  exportMermaidPngBase64,
  exportMermaidSvg,
  getMermaidCapabilities,
  type MermaidExportOptions,
} from "./bridge";
import {
  MermaidDiagram,
  type MermaidDiagramProps,
  type MermaidErrorEvent,
  type MermaidRenderEvent,
} from "./diagram";

const ZOOM_STEPS = [0.5, 0.75, 1, 1.25, 1.5, 2, 2.5, 3] as const;

export interface MermaidViewerProps extends MermaidDiagramProps {
  /** Optional header label shown in the toolbar (default: `"Mermaid"`). */
  title?: string;
  /** Initial view mode (default: `"diagram"`). */
  initialMode?: "diagram" | "source";
  /** Show the interactive toolbar above the diagram (default: `true`). */
  showToolbar?: boolean;
  /** Enable the fullscreen dialog button (default: `true`). */
  allowFullscreen?: boolean;
  /** Enable zoom controls (`-`, `100%`, `+`) (default: `true`). */
  allowZoom?: boolean;
  /** Enable the copy-source button (default: `true`). */
  allowCopy?: boolean;
  /** Enable the SVG export button (default: `true`). */
  allowExportSvg?: boolean;
  /**
   * Show the PNG export button when native PNG support is available (default: true).
   */
  allowExportPng?: boolean;
  /** Pixel scale factor for PNG rasterization (default: `2`). */
  pngScale?: number;
  /** Custom handler when copying Mermaid source; defaults to `Clipboard.writeText(code)`. */
  onCopySource?: (code: string) => void | Promise<void>;
  /**
   * Called with the rendered SVG markup when the user clicks "SVG".
   * If omitted, the SVG markup is copied to the system clipboard via `Clipboard.writeText`.
   */
  onExportSvg?: (svg: string, code: string) => void | Promise<void>;
  /**
   * Called with a `data:image/png;base64,...` data URI when the user clicks "PNG".
   * If omitted, the data URI is copied to the system clipboard via `Clipboard.writeText`.
   */
  onExportPng?: (pngDataUri: string, code: string) => void | Promise<void>;
}

function clampZoom(next: number): number {
  return Math.max(ZOOM_STEPS[0], Math.min(ZOOM_STEPS[ZOOM_STEPS.length - 1], next));
}

function stepZoom(current: number, direction: -1 | 1): number {
  if (direction > 0) {
    const higher = ZOOM_STEPS.find((step) => step > current + 0.001);
    return higher ?? ZOOM_STEPS[ZOOM_STEPS.length - 1];
  }
  for (let i = ZOOM_STEPS.length - 1; i >= 0; i -= 1) {
    if (ZOOM_STEPS[i] < current - 0.001) {
      return ZOOM_STEPS[i];
    }
  }
  return ZOOM_STEPS[0];
}

function isTooLargeError(error: MermaidErrorEvent | null): boolean {
  if (!error) return false;
  return (
    error.kind === "source_too_large" ||
    error.kind === "output_too_large" ||
    error.kind === "too_large"
  );
}

function isRetryableError(error: MermaidErrorEvent | null): boolean {
  if (!error) return false;
  return (
    error.kind === "timeout" ||
    error.kind === "engine" ||
    error.kind === "cancelled" ||
    // Nothing was parsed: the queue was busy or the render waited too long. Retrying later is
    // exactly the right move once the transcript has settled.
    error.kind === "queue_full" ||
    error.kind === "queue_timeout"
  );
}

/**
 * Interactive Mermaid viewer built on top of [`MermaidDiagram`].
 *
 * Adds a compact toolbar (diagram/source toggle, zoom controls, fullscreen `<Dialog>`, copy
 * source, and on-demand SVG / PNG export via [`MermaidBridge`]) plus structured error recovery
 * actions driven by `onError.kind`.
 */
export function MermaidViewer(props: MermaidViewerProps) {
  const mode = signal<"diagram" | "source">(props.initialMode ?? "diagram");
  const zoom = signal(1);
  const naturalSize = signal<MermaidRenderEvent | null>(null);
  const fullscreen = signal(false);
  const lastError = signal<MermaidErrorEvent | null>(null);
  const bypassLimits = signal(Boolean(props.bypassLimits));
  const retryCount = signal(0);
  const busyExport = signal<"" | "svg" | "png">("");
  const status = signal<string | null>(null);

  // Clear stale error/sizing/bypass state when the host switches diagram source or block.
  let prevCode = props.code;
  let prevStreamId = props.streamId;
  effect(() => {
    const nextCode = props.code;
    const nextStreamId = props.streamId;
    if (nextCode !== prevCode || nextStreamId !== prevStreamId) {
      const blockChanged = nextStreamId !== prevStreamId;
      prevCode = nextCode;
      prevStreamId = nextStreamId;
      lastError.set(null);
      naturalSize.set(null);
      bypassLimits.set(Boolean(props.bypassLimits));
      if (blockChanged) {
        zoom.set(1);
      }
    }
  });

  let statusTimer: number | undefined;
  const flashStatus = (text: string) => {
    status.set(text);
    if (statusTimer !== undefined) {
      clearTimeout(statusTimer);
    }
    statusTimer = setTimeout(() => {
      status.set(null);
      statusTimer = undefined;
    }, 2200);
  };

  const capabilities = getMermaidCapabilities();
  const canExportPng = () =>
    capabilities.png && props.allowExportPng !== false;

  const exportOptions = (): MermaidExportOptions => ({
    theme: props.theme ?? "auto",
    lightTheme: props.lightTheme,
    darkTheme: props.darkTheme,
    colors: props.colors,
    font: props.font,
    transparent: props.transparent ?? true,
    padding: props.padding,
    nodeSpacing: props.nodeSpacing,
    layerSpacing: props.layerSpacing,
    layout: props.layout,
    curve: props.curve,
    customCss: props.customCss,
    strokeWidth: props.strokeWidth,
    borderRadius: props.borderRadius,
    fontSize: props.fontSize,
    bypassLimits: bypassLimits() || props.bypassLimits,
  });

  const handleCopySource = async () => {
    try {
      if (props.onCopySource) {
        await props.onCopySource(props.code);
      } else {
        await Clipboard.writeText(props.code);
      }
      flashStatus("Source copied");
    } catch (err) {
      flashStatus(err instanceof Error ? err.message : "Copy failed");
    }
  };

  const handleExportSvg = async () => {
    if (busyExport()) return;
    busyExport.set("svg");
    try {
      const code = props.code;
      const svg = await exportMermaidSvg(code, exportOptions());
      if (props.onExportSvg) {
        await props.onExportSvg(svg, code);
        flashStatus("SVG exported");
      } else {
        await Clipboard.writeText(svg);
        flashStatus("SVG copied");
      }
    } catch (err) {
      flashStatus(err instanceof Error ? err.message : "SVG export failed");
    } finally {
      busyExport.set("");
    }
  };

  const handleExportPng = async () => {
    if (busyExport()) return;
    busyExport.set("png");
    try {
      const code = props.code;
      const pngDataUri = await exportMermaidPngBase64(
        code,
        props.pngScale ?? 2,
        exportOptions(),
      );
      if (props.onExportPng) {
        await props.onExportPng(pngDataUri, code);
        flashStatus("PNG exported");
      } else {
        await Clipboard.writeText(pngDataUri);
        flashStatus("PNG data URI copied");
      }
    } catch (err) {
      flashStatus(err instanceof Error ? err.message : "PNG export failed");
    } finally {
      busyExport.set("");
    }
  };

  const handleRender = (event: MermaidRenderEvent) => {
    naturalSize.set(event);
    lastError.set(null);
    props.onRender?.(event);
  };

  const handleError = (event: MermaidErrorEvent) => {
    lastError.set(event);
    props.onError?.(event);
  };

  const handleRetry = () => {
    lastError.set(null);
    retryCount.set(retryCount() + 1);
  };

  const handleBypassLimits = () => {
    lastError.set(null);
    bypassLimits.set(true);
  };

  const fittedBaseSize = (inFullscreen: boolean): { width: number; height: number } | null => {
    const nat = naturalSize();
    const baseW = props.width ?? nat?.width;
    const baseH = props.height ?? nat?.height;
    if (baseW === undefined || baseH === undefined || baseW <= 0 || baseH <= 0) {
      return null;
    }
    if (inFullscreen || props.fit !== "contain") {
      return { width: baseW, height: baseH };
    }
    let scale = 1;
    if (props.maxWidth !== undefined && props.maxWidth > 0 && baseW > props.maxWidth) {
      scale = Math.min(scale, props.maxWidth / baseW);
    }
    if (props.maxHeight !== undefined && props.maxHeight > 0 && baseH > props.maxHeight) {
      scale = Math.min(scale, props.maxHeight / baseH);
    }
    return { width: baseW * scale, height: baseH * scale };
  };

  const scaledWidth = (inFullscreen: boolean) => {
    const z = zoom();
    if (Math.abs(z - 1) < 0.001) return props.width;
    const base = fittedBaseSize(inFullscreen)?.width ?? props.width ?? naturalSize()?.width;
    return base !== undefined ? base * z : undefined;
  };

  const scaledHeight = (inFullscreen: boolean) => {
    const z = zoom();
    if (Math.abs(z - 1) < 0.001) return props.height;
    const base = fittedBaseSize(inFullscreen)?.height ?? props.height ?? naturalSize()?.height;
    return base !== undefined ? base * z : undefined;
  };

  const effectiveStreamVersion = () => {
    const retries = retryCount();
    if (props.streamVersion === undefined && retries === 0) return undefined;
    return (props.streamVersion ?? 0) + retries;
  };

  const renderDiagramSurface = (inFullscreen: boolean) => {
    const horizontal = (
      <Scroll horizontal class={inFullscreen ? "flex-1" : undefined}>
        <MermaidDiagram
          code={props.code}
          theme={props.theme}
          lightTheme={props.lightTheme}
          darkTheme={props.darkTheme}
          colors={props.colors}
          font={props.font}
          transparent={props.transparent}
          padding={props.padding}
          nodeSpacing={props.nodeSpacing}
          layerSpacing={props.layerSpacing}
          layout={props.layout}
          curve={props.curve}
          customCss={props.customCss}
          strokeWidth={props.strokeWidth}
          borderRadius={props.borderRadius}
          fontSize={props.fontSize}
          width={scaledWidth(inFullscreen)}
          height={scaledHeight(inFullscreen)}
          fit={Math.abs(zoom() - 1) < 0.001 ? props.fit : undefined}
          maxWidth={inFullscreen ? undefined : props.maxWidth}
          maxHeight={inFullscreen ? undefined : props.maxHeight}
          scrollable={false}
          streaming={props.streaming}
          streamId={props.streamId}
          streamVersion={effectiveStreamVersion()}
          debounceMs={props.debounceMs}
          showStreamStats={props.showStreamStats}
          bypassLimits={bypassLimits() || props.bypassLimits}
          onRender={handleRender}
          onError={handleError}
          label={props.label}
        />
      </Scroll>
    );

    if (!inFullscreen && props.maxHeight !== undefined && props.maxHeight > 0) {
      return (
        <Scroll style={{ maxHeight: props.maxHeight }}>{horizontal}</Scroll>
      );
    }
    return horizontal;
  };

  const renderSourceSurface = () => (
    <Scroll horizontal class="rounded-lg bg-muted p-3">
      <Text class="font-mono text-xs text-foreground">{props.code}</Text>
    </Scroll>
  );

  const renderToolbar = (inFullscreen: boolean) => (
    <View class="flex-row flex-wrap items-center justify-between gap-2 border-b border-border px-3 py-2">
      <View class="flex-row items-center gap-2">
        <Text class="text-xs font-medium text-muted-foreground">
          {props.title ?? "Mermaid"}
        </Text>
        {() =>
          status() ? (
            <Text class="text-xs text-muted-foreground">{`· ${status()}`}</Text>
          ) : null
        }
      </View>

      <View class="flex-row flex-wrap items-center gap-1.5">
        <Button
          onPress={() => mode.set(mode() === "diagram" ? "source" : "diagram")}
          class="rounded-md border border-border px-2 py-1"
          classList={{ "bg-accent": mode() === "source" }}
        >
          <Text class="text-xs text-foreground">
            {() => (mode() === "diagram" ? "Source" : "Diagram")}
          </Text>
        </Button>

        {() =>
          props.allowZoom !== false && mode() === "diagram" ? (
            <View class="flex-row items-center gap-1">
              <Button
                onPress={() => zoom.set(stepZoom(zoom(), -1))}
                class="rounded-md border border-border px-2 py-1"
              >
                <Text class="text-xs text-foreground">-</Text>
              </Button>
              <Button
                onPress={() => zoom.set(clampZoom(1))}
                class="rounded-md border border-border px-2 py-1"
              >
                <Text class="text-xs text-foreground">
                  {() => `${Math.round(zoom() * 100)}%`}
                </Text>
              </Button>
              <Button
                onPress={() => zoom.set(stepZoom(zoom(), 1))}
                class="rounded-md border border-border px-2 py-1"
              >
                <Text class="text-xs text-foreground">+</Text>
              </Button>
            </View>
          ) : null
        }

        {props.allowCopy !== false ? (
          <Button
            onPress={handleCopySource}
            class="rounded-md border border-border px-2 py-1"
          >
            <Text class="text-xs text-foreground">Copy</Text>
          </Button>
        ) : null}

        {props.allowExportSvg !== false ? (
          <Button
            onPress={handleExportSvg}
            class="rounded-md border border-border px-2 py-1"
          >
            <Text class="text-xs text-foreground">
              {() => (busyExport() === "svg" ? "SVG…" : "SVG")}
            </Text>
          </Button>
        ) : null}

        {() =>
          canExportPng() ? (
            <Button
              onPress={handleExportPng}
              class="rounded-md border border-border px-2 py-1"
            >
              <Text class="text-xs text-foreground">
                {() => (busyExport() === "png" ? "PNG…" : "PNG")}
              </Text>
            </Button>
          ) : null
        }

        {props.allowFullscreen !== false ? (
          <Button
            onPress={() => fullscreen.set(!inFullscreen)}
            class="rounded-md border border-border px-2 py-1"
          >
            <Text class="text-xs text-foreground">
              {inFullscreen ? "Close" : "Fullscreen"}
            </Text>
          </Button>
        ) : null}
      </View>
    </View>
  );

  const renderRecoveryBar = () => {
    const err = lastError();
    if (!err || props.streaming) return null;

    return (
      <View class="flex-row flex-wrap items-center gap-2 border-t border-border bg-muted px-3 py-2">
        <Text class="text-xs text-muted-foreground">
          {err.line !== undefined
            ? `Error (${err.kind}) at line ${err.line}${err.column ? `:${err.column}` : ""}`
            : `Error (${err.kind})`}
        </Text>

        {err.kind === "parse" && mode() !== "source" ? (
          <Button
            onPress={() => mode.set("source")}
            class="rounded-md border border-border bg-background px-2 py-1"
          >
            <Text class="text-xs text-foreground">View source</Text>
          </Button>
        ) : null}

        {isTooLargeError(err) && !bypassLimits() ? (
          <Button
            onPress={handleBypassLimits}
            class="rounded-md border border-border bg-background px-2 py-1"
          >
            <Text class="text-xs text-foreground">Render anyway</Text>
          </Button>
        ) : null}

        {isRetryableError(err) ? (
          <Button
            onPress={handleRetry}
            class="rounded-md border border-border bg-background px-2 py-1"
          >
            <Text class="text-xs text-foreground">Retry</Text>
          </Button>
        ) : null}

        {props.allowCopy !== false ? (
          <Button
            onPress={handleCopySource}
            class="rounded-md border border-border bg-background px-2 py-1"
          >
            <Text class="text-xs text-foreground">Copy source</Text>
          </Button>
        ) : null}
      </View>
    );
  };

  return (
    <View
      class={props.class ?? "rounded-xl border border-border bg-card"}
      style={props.style}
    >
      {props.showToolbar !== false ? renderToolbar(false) : null}

      <View class="p-3">
        {() => (mode() === "source" ? renderSourceSurface() : renderDiagramSurface(false))}
      </View>

      {() => renderRecoveryBar()}

      {props.allowFullscreen !== false ? (
        <Dialog
          open={fullscreen()}
          onOpenChange={({ open }) => fullscreen.set(open)}
        >
          <View class="flex-1 bg-background">
            {renderToolbar(true)}
            <Scroll class="flex-1 p-4">
              {() =>
                mode() === "source" ? renderSourceSurface() : renderDiagramSurface(true)
              }
            </Scroll>
            {() => renderRecoveryBar()}
          </View>
        </Dialog>
      ) : null}
    </View>
  );
}
