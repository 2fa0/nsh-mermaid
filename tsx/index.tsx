import { MermaidView } from "nsh-mermaid";

export {
  BEAUTIFUL_THEMES,
  fromShikiTheme,
  type BeautifulThemeName,
  type ClassicMermaidThemeName,
  type DiagramColors,
  type MermaidThemeName,
  type ShikiThemeLike,
} from "./themes";
export {
  MermaidDiagram,
  type EdgeCurveName,
  type FlowchartLayoutName,
  type MermaidDiagramProps,
  type MermaidErrorEvent,
  type MermaidErrorKind,
  type MermaidRenderEvent,
} from "./diagram";
export {
  MermaidBridge,
  exportMermaidPngBase64,
  exportMermaidSvg,
  getMermaidCapabilities,
  type MermaidCapabilities,
  type MermaidExportOptions,
} from "./bridge";
export { MermaidViewer, type MermaidViewerProps } from "./viewer";
export {
  isBlockStreaming,
  isMermaidLanguage,
  mermaidBlockAnchor,
  resolveMermaidStreamId,
  type MermaidIdentityOptions,
  type TextViewCodeBlock,
} from "./block-identity";
export {
  createMermaidCodeBlockRenderer,
  type MermaidCodeBlockOptions,
} from "./text-view";
export { MermaidView };
