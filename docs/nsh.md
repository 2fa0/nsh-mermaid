# NSH 集成指南（TSX & Rust）

`nsh-mermaid` 默认启用 `nsh` 与 `fast` feature，提供三层 NSH 原生接入方式：

1. **`<MermaidViewer>`（推荐）**：带工具栏的交互式阅读器，内置图表/源码切换、缩放、全屏 `<Dialog>`、复制源码、按需导出 SVG / PNG，以及基于 `onError.kind` 的错误恢复栏。
2. **`createMermaidCodeBlockRenderer()`**：把 `nsh/base` 的 `<TextView renderCodeBlock={...} />` 中的 ` ```mermaid ` / ` ```mmd ` 代码块自动交给 `<MermaidViewer>` 或 `<MermaidDiagram>`。
3. **`<MermaidDiagram>` / `mermaid_view()`**：无工具栏的轻量原生视图，适合自定义外壳或直接嵌在 Rust UI 树中。

## 安装与权限

在 NSH 应用目录添加依赖：

```bash
nsh add github:2fa0/nsh-mermaid@0.6.0
```

或在 `nsh.json` 中引用本地源码：

```json
{
  "dependencies": {
    "nsh-mermaid": { "path": "../nsh-mermaid" }
  },
  "capabilities": {
    "clipboard": true
  }
}
```

> 使用 `<MermaidViewer>` 默认的复制源码 / 默认 SVG 与 PNG Data URI 复制行为时，需要在应用的 `nsh.json` 中开启 `"capabilities": { "clipboard": true }`。如果宿主自行提供 `onCopySource` / `onExportSvg` / `onExportPng`，则无需剪贴板权限。

## 1. `<MermaidViewer>` 交互式阅读器

```tsx
import { MermaidViewer } from "nsh-mermaid/tsx";

export function AgentDiagram({ code }: { code: string }) {
  return (
    <MermaidViewer
      title="Architecture"
      code={code}
      borderRadius={8}
      strokeWidth={1.5}
      onExportSvg={(svg) => {
        // 自定义保存或分享逻辑；省略时默认写入剪贴板
        console.log("SVG length:", svg.length);
      }}
      onExportPng={(pngDataUri) => {
        // data:image/png;base64,...（需开启 Cargo `png` feature）
        console.log("PNG URI length:", pngDataUri.length);
      }}
    />
  );
}
```

`<MermaidViewer>` 继承全部 `MermaidDiagramProps`，并新增以下属性：

| 属性 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `title` | `string` | `"Mermaid"` | 工具栏左侧标题 |
| `initialMode` | `"diagram" \| "source"` | `"diagram"` | 初始视图模式 |
| `showToolbar` | `boolean` | `true` | 是否显示顶部工具栏 |
| `allowZoom` | `boolean` | `true` | 启用 `-` / `100%` / `+` 缩放控制（50%–300%） |
| `allowFullscreen` | `boolean` | `true` | 启用全屏 `<Dialog>` 预览 |
| `allowCopy` | `boolean` | `true` | 启用复制源码按钮 |
| `allowExportSvg` | `boolean` | `true` | 启用按需导出 SVG 按钮 |
| `allowExportPng` | `boolean` | `true` | 构建启用 `png` feature 时显示 PNG 导出按钮 |
| `pngScale` | `number` | `2` | PNG 光栅化倍率 |
| `onCopySource` | `(code: string) => void \| Promise<void>` | `Clipboard.writeText` | 自定义复制源码回调 |
| `onExportSvg` | `(svg: string, code: string) => void \| Promise<void>` | `Clipboard.writeText` | 自定义 SVG 导出回调 |
| `onExportPng` | `(pngDataUri: string, code: string) => void \| Promise<void>` | `Clipboard.writeText` | 自定义 PNG 导出回调 |

### 结构化错误恢复栏

`<MermaidViewer>` 会根据 `onError` 返回的 `kind` 字段自动渲染对应的操作按钮（流式生成期间不弹出）：

- `parse`：提供 **View source** 与 **Copy source**，并显示出错行列号。
- `source_too_large` / `output_too_large` / `too_large`：提供 **Render anyway**（自动置位 `bypassLimits={true}` 放开默认预算重绘）。
- `timeout` / `engine` / `cancelled`：提供 **Retry**（递增内部版本重新提交渲染）。

## 2. 接入 `nsh/base` `<TextView>`（Markdown 代码块）

```tsx
import { TextView } from "nsh/base";
import { createMermaidCodeBlockRenderer } from "nsh-mermaid/tsx";

export function AssistantMessage({
  markdown,
  messageId,
  isStreaming,
}: {
  markdown: string;
  messageId: string;
  isStreaming: () => boolean;
}) {
  const renderCodeBlock = createMermaidCodeBlockRenderer({
    streaming: isStreaming,
    streamIdPrefix: messageId,
    // viewer: false 可改为轻量 <MermaidDiagram>
    diagramProps: {
      borderRadius: 8,
      strokeWidth: 1.5,
    },
  });

  return <TextView markdown={markdown} renderCodeBlock={renderCodeBlock} />;
}
```

- `isMermaidLanguage(language)` 会匹配 `mermaid` 与 `mmd`（忽略大小写与首尾空白）。
- 由于 `TextView` 的 `renderCodeBlock` 会接管所有语言的代码块，非 Mermaid 代码块默认渲染为等宽可横向滚动卡片，也可通过 `renderFallback` 替换成宿主自己的代码高亮组件。
- 若同一条消息包含多个 Mermaid 块，可通过 `streamId: (block) => ...` 为每个块提供独立标识。

## 3. `<MermaidDiagram>` 与流式输出

不想要工具栏时直接使用 `<MermaidDiagram>`（默认 `theme="auto"`，自动跟踪 `colorScheme()` 在 `tokyo-night-light` 与 `tokyo-night` 间切换，默认 `transparent={true}`）：

```tsx
import { MermaidDiagram } from "nsh-mermaid/tsx";

export function StreamingDiagram({
  code,
  isGenerating,
  blockId,
  revision,
}: {
  code: string;
  isGenerating: boolean;
  blockId: string;
  revision: number;
}) {
  return (
    <MermaidDiagram
      code={code}
      streaming={isGenerating}
      streamId={blockId}
      streamVersion={revision}
      debounceMs={150}
      fit="contain"
      maxWidth={480}
      onRender={({ width, height }) => console.log("rendered", width, height)}
      onError={({ kind, message, line, column, help }) =>
        console.log("error", kind, message, line, column, help)
      }
    />
  );
}
```

### 流式与主题要点

- **防抖与最大等待窗口**：`streaming={true}` 时，半截无法解析的源码会保留上一张有效图表而不闪错误；静默期默认 `150 ms`，持续流式输出时最多每 `max(600 ms, debounceMs)` 提交一次预览；`streaming` 变为 `false` 时立即提交最终文本。
- **消息隔离**：`streamId` 变化时会清空旧图；如果两条消息碰巧包含相同源码，传入每次写入递增的 `streamVersion` 可让新块立即渲染。
- **双色 Mono 模式**：传入 `theme="base"` 与 `colors={{ bg: "#0a1628", fg: "#60a5fa" }}` 即可自动派生完整色板；或用 `fromShikiTheme(theme)` 从 VS Code / Shiki 主题提取配色。
- **绕过预算**：传入 `bypassLimits={true}` 可对单张大图放开默认 128 KiB 源码 / 4 MiB SVG / 2 秒超时限制。

## 4. 按需导出桥（`MermaidBridge`）

`onRender` 只回传 `{ width, height }`，避免每次渲染都把整段 SVG 跨 QuickJS 桥序列化。需要导出文件或写入剪贴板时，按需调用原生桥（会直接命中共享 LRU 缓存）：

```tsx
import {
  exportMermaidPngBase64,
  exportMermaidSvg,
  getMermaidCapabilities,
} from "nsh-mermaid/tsx";

const caps = getMermaidCapabilities(); // { png: boolean }
const svg = await exportMermaidSvg(code, { theme: "tokyo-night", transparent: true });

if (caps.png) {
  const pngDataUri = await exportMermaidPngBase64(code, 2, {
    theme: "tokyo-night",
    transparent: false,
  });
}
```

## 5. NSH Rust 组件（`mermaid_view()`）

```rust
use nsh_core::prelude::*;
use nsh_mermaid::mermaid_view;

fn diagram_card() -> impl IntoElement {
    view().p_4().child(
        mermaid_view()
            .code("flowchart LR\n  A[Start] --> B[Native SVG]")
            .light_theme("github-light")
            .dark_theme("tokyo-night")
            .transparent(false),
    )
}
```

## 6. 调度与缓存机制

- **同步缓存命中**：命中 64 条 / 16 MiB 双上限 LRU 缓存时当帧零拷贝展示（`Arc<RenderedDiagram>`），滚动聊天历史不闪占位符。
- **共享有界调度器（`RenderScheduler`）**：缓存未命中进入全局共享调度器（默认最多 2 个并发 Worker、128 个排队上限），排队期间不占用 `nsh_core::blocking` 线程；相同源码与选项自动合并为一次渲染，最后一个订阅者离开时取消底层 `OperationControl`；2 秒超时预算从 Worker 实际开始执行时起算。
