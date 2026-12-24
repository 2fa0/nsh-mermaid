# NSH 集成指南（TSX & Rust）

`nsh-mermaid` 默认启用 `nsh` 与 `fast` feature，提供三层 NSH 原生接入方式：

1. **`<MermaidViewer>`（推荐）**：带工具栏的交互式阅读器，内置图表/源码切换、缩放、全屏 `<Dialog>`、复制源码、按需导出 SVG / PNG，以及基于 `onError.kind` 的错误恢复栏。
2. **`createMermaidCodeBlockRenderer()`**：把 `nsh/base` 的 `<TextView renderCodeBlock={...} />` 中的 ` ```mermaid ` / ` ```mmd ` 代码块自动交给 `<MermaidViewer>` 或 `<MermaidDiagram>`。
3. **`<MermaidDiagram>` / `mermaid_view()`**：无工具栏的轻量原生视图，适合自定义外壳或直接嵌在 Rust UI 树中。

## 安装与权限

在 NSH 应用目录添加依赖：

```bash
nsh add github:2fa0/nsh-mermaid@0.9.0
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
- `source_too_large` / `output_too_large` / `too_large`：提供 **Render anyway**，把这张图换到确认档预算（512 KiB 源码 / 16 MiB SVG / 96 MP 画布 / 2,000 节点 / 4,000 流程图边 / 10 秒）重绘。预算被抬高，但没有被取消——模型写的围栏始终算不可信输入。
- `timeout` / `engine` / `cancelled` / `queue_full` / `queue_timeout`：提供 **Retry**（递增内部版本重新提交渲染）。`queue_*` 表示这次根本没开始解析：队列满或排队太久，等列表安静下来再试即可。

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
- 由于 `TextView` 的 `renderCodeBlock` 会接管所有语言的代码块，非 Mermaid 代码块默认渲染为等宽可横向滚动卡片（没有语法高亮）。把宿主自己的高亮组件传给 `renderFallback` 是目前唯一可靠的做法；返回 `null` / `undefined` 会原样交给 `TextView`，只有在它允许空内容时才会落到自己的渲染路径。「让自定义渲染器返回未处理、再回退到内置高亮」需要上游加 API，尚未发布。

### 每个块的身份

一条消息里的多张图必须各有各的身份，否则虚拟列表回收组件、重新生成答案或重新编辑消息时，旧图可能留在新块的槽位里。`createMermaidCodeBlockRenderer()` 按以下顺序取身份：

1. `streamId` 选项（字符串或 `(block) => string`）；
2. Markdown 层给块的 `blockId` / `id`，生成 `<prefix>:id:<id>`；
3. 块的 `index`，生成 `<prefix>:index:<n>`；
4. 块的首行文本（首行写完后保持稳定），生成 `<prefix>:anchor:<hash>`。

第 4 种是兜底：同一条消息里两个块的**首行相同**（例如两个都以 `flowchart LR` 开头）时它们会共用锚点。要精确区分，让 Markdown 层把 `index` 或 `blockId` 传进 `TextViewCodeBlock`，或者自己用 `streamId` 回调给出 `mermaid:block-0/1/2`。

`TextViewCodeBlock` 还接受 `revision`（作为 `streamVersion` 传入）与 `closed`（`false` 表示围栏仍在生成，优先于全局 `streaming` 选项）。这些字段（以及可选的 `index` / `blockId`）就位后，同一个适配器同时能处理静态历史消息和正在生成长回答。

> `nsh/base` 目前只在应用自己标注的块上设置 `CodeBlock.id`，`renderCodeBlock` 回调并不携带块序号。需要严格身份时请用 `streamId` 回调或 `streamIdPrefix` + 首行锚点；向上游建议增加 "传入块 key 或 index" 的 API 仍在推进中。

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
- **绕过预算**：传入 `bypassLimits={true}` 会把这张图升到确认档（512 KiB 源码 / 16 MiB SVG / 96 MP 画布 / 2,000 节点 / 4,000 流程图边 / 10 秒），而不是取消限制；只有 Rust 侧的 `RenderLimits::offline()` 才是无上限。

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

导出桥对选项是严格校验的：`layout` / `curve` 传入未知名字会直接 reject（不会静默回落），`layout: "shoal"` 与 `curve` / `nodeSpacing` / `layerSpacing` 同时传入也会 reject——Shoal 布局固定间距、不支持曲线，这几项会被忽略。组件属性（`<MermaidDiagram>` / `<MermaidViewer>` 的 `layout` / `curve`）与 `theme` 一致，保持宽松：未知名字回落到 `auto` / 无曲线。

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
- **按优先级出队**：流式渲染、确认档和导出使用 `Interactive`，其余视图使用 `Visible`。同级先进先出。`Prefetch` 和 `Normal` 每等 750 ms 提升一档，最高到 `Visible`。工作线程每次取任务前优先清理已等待 10 秒的请求并返回 `QueueTimeout`。所有线程都忙时，通知可能晚于 10 秒。
- **队列已满**：高优先级任务只能替换有效优先级低于 `Visible` 的低优先级任务。被替换或无法入队的请求收到 `QueueFull`。
- **自动重试**：遇到上述两种错误时，视图从 250 ms 开始倍增等待时间，单次最多 2 秒，最多重试 5 次，期间保留占位符或上一张图。导出最多尝试 3 次，PNG 光栅化单独限制为并发 1。
- **Web / WASM**：浏览器构建没有 Worker，未命中渲染仍在引擎线程同步完成，这是已知限制，后续版本才会拆开。
