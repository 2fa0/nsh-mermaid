# nsh-mermaid 接入体验改进计划

基线 0.3.0（`e1d3ada`）。这份文档给维护者拆 PR 和验收用：每一节对应一个可以独立合并的改动，写清现状、改法、边界和怎么验。

文中新增的 props、参数、命令、错误码都是提案，落地时以代码为准；标"待实测"的数字只是起点，不是结论。

七项已按顺序全部落地，状态与代码位置见文末「落地状态」。

## 先看问题

这些是接入时直接撞上的问题，优先级也按这个排。

- **生成中闪错。** [原生组件](../src/component.rs) 的 `computed` 每次 `code` 变化就同步调 `render_mermaid`，失败分支直接把画面换成 `Mermaid render error: …`。AI 逐字吐代码的那几百毫秒里，图会在上一张结果和错误文本之间来回跳。
- **窄窗口看不全。** 原生组件只认显式的 `width` / `height`（逻辑点）；[TSX 层](../tsx/index.tsx) 外面套了横向 `Scroll`，但看全图还得手动拖。
- **没有 NSH 宿主就出不了位图。** [RenderedDiagram](../src/engine.rs) 只有 SVG 和 base64 data URI，要 PNG 得自己栅格化。
- **配置写错不报错。** CLI 用 `MermaidTheme::from_str_lossy`，`"typo"` 和 `"default"` 的响应逐字节相同（0.3.0 二进制已复现，见 06）。
- **CLI 只会吐 JSON。** 想要一个 `diagram.svg`，得自己解码 data URI 再落盘。

01、02 是唯一"每次生成都会踩"的问题，改动集中在组件层，先做。03 只涉及尺寸计算。04 引入新依赖，可以和 01/02 并行。05 依赖 04 的 PNG。06、07 面向从官方 Mermaid 迁过来的用户。

## 顺序与交付边界

| 优先级 | 编号 | 交付物 | 依赖 | 完成标准 |
| --- | --- | --- | --- | --- |
| P0 | 01 | 流式显示状态 | 无 | 半截源码不覆盖上一张有效的图 |
| P0 | 02 | 合并频繁更新 | 01 | 生成结束时立刻显示最终结果 |
| P0 | 03 | 大图等比缩放 | 无 | 窄窗口能看到全图，默认滚动模式不变 |
| P0 | 04 | 可选 PNG 导出 | 无 | 关掉 `nsh` feature 也能生成 PNG |
| P1 | 05 | CLI 文件转换 | 04（仅 PNG 部分） | 一条命令产出文件 |
| P1 | 06 | 配置诊断 | 无 | 主题拼错能定位，旧请求响应不变 |
| P1 | 07 | 兼容性清单 | 无 | 每条支持声明都能追到样例 |

新增参数一律可选、默认走现有行为，所以这批改动都落在同一个 minor 版本里，不需要 major。01 和 02 改的是同一段状态机，建议同一个 PR 或至少同一位作者连着做；03 到 07 各自独立。

## 01　生成过程中保留有效图

**现状** 组件每次 `code` 变化都同步渲染，失败即显示错误。裸 Rust API（`render_mermaid`）应当继续立即返回错误，改动只发生在组件层。

**改法**

- [ ] 在 [TSX 包装层](../tsx/index.tsx) 和原生绑定增加可选的 `streaming` 与 `streamId`，默认关闭流式模式。先确认 `MermaidViewProps` 的构造方式：README 用的是 `mermaid_view()` builder，若 `Props` 派生没有提供 `Default`，新增字段会让直接写结构体的 Rust 调用方编译失败，这种情况要么补 `Default`，要么另开一个组件。
- [ ] 把状态转换写成可独立测试的纯 Rust 函数。每个组件实例只持有自己最近一次成功的结果，不从全局缓存推断上一张图。
- [ ] 宿主为每个代码块传入稳定标识；标识变化时先清空旧图。未传标识时以组件实例为界，文档里说明"复用实例的宿主在切换代码块时要重新挂载"。
- [ ] 在 [示例应用](../examples/demo) 增加逐段输入、结束生成、切换消息三个操作，原有静态示例保留。

拟议用法，`code` 始终是当前完整文本：

```tsx
<MermaidDiagram code={code} streaming={isGenerating} streamId={blockId} />
```

**边界** 解析成功但语义还没写完的图（例如括号都闭合了、后面还要追加节点）照样会变。组件不去猜生成是否结束，只按 `streaming` 显示。

**验收** 按表中顺序更新同一个组件，每一步等本次渲染完成。输入里的 `\n` 表示换行。

| 步骤 | 代码块 | 生成中 | 输入 | 预期画面 |
| --- | --- | --- | --- | --- |
| 1 | A | 是 | `flowchart LR\nA[开始` | 占位，无错误 |
| 2 | A | 是 | `flowchart LR\nA[开始] --> B` | 显示 A 到 B |
| 3 | A | 是 | `flowchart LR\nA[开始] --> B[结束` | 保留步骤 2 的图 |
| 4 | A | 否 | 与步骤 3 相同 | 显示最终解析错误 |
| 5 | A | 否 | `flowchart LR\nA[开始] --> B[结束]` | 显示修正后的图，错误消失 |
| 6 | B | 是 | 空串 | 只有占位，不能出现 A 的图 |

补测：两个组件交替更新、不传新参数时的错误展示（应与 0.3.0 一致）、生成期间切换主题。

## 02　合并频繁更新

**改法**

- [ ] 先在示例里验证 NSH 可用的计时、清理和界面更新机制，计时器不能阻塞界面线程。原生层没有合适机制就在 TSX 层调度，并在文档里注明 Rust 调用方的行为差异。
- [ ] 新增 `debounceMs`，只在生成期间生效，初值 150 ms，0 表示立即更新；持续输入时最长等 600 ms 就提交最新文本。两个数都要实测。
- [ ] 结束生成时撤销待处理任务，立刻提交最终文本；即使文本没变，也要重新判断一次错误展示。切换代码块或卸载时清理任务。异步结果按实例 + 递增版本号校验，丢弃过期结果。

**边界** 单次同步渲染本身的耗时不会因为合并而下降，`debounceMs` 只减少调用次数。真正的卡顿上限取决于 04/测量段里的超时与中断，别在这条 PR 里承诺"生成期间不卡"。

**验收** 用可控时钟模拟 10 次间隔 10 ms 的输入，静默后只提交最后一次；持续输入 2 秒时中间应有预览；最后一次输入后立刻结束，最终文本只提交一次；旧任务晚到不能覆盖新图。记录实际渲染调用次数，别只测界面刷新次数。

## 03　窄窗口中看全图

[TSX 组件](../tsx/index.tsx) 已默认横向滚动，[原生组件](../src/component.rs) 分别决定宽和高。第一步只做显式边界；容器自动测量、手势缩放、全屏预览分开评估。

**改法**

- [ ] 新增 `fit="contain"`、`maxWidth`、`maxHeight`，单位为逻辑点。省略 `fit` 时沿用现有逻辑；`fit="contain"` 下同一方向同时给了显式尺寸和上限时取较小值。
- [ ] 尺寸计算提取成纯函数。缩放比取 1、可用宽度除以图宽、可用高度除以图高中最小者，忽略缺失的约束。无效边界忽略；原图尺寸非正或非有限时返回错误。
- [ ] 宿主传入可用宽度。窗口变宽变窄只重算显示尺寸，不重新解析。保留 `scrollable`、无障碍标签和原图查看入口。

**验收** 2000 × 1000 的图限制宽度 600 时显示 600 × 300；再限制高度 200 时显示 400 × 200。小图保持原尺寸。在 320 点宽的示例窗口里切换适配模式和默认滚动模式，检查边缘文字、箭头和滚动范围。

## 04　纯 Rust 导出 PNG

[RenderedDiagram](../src/engine.rs) 已包含 SVG、data URI 和尺寸。复用最终 SVG，才能保证主题、透明背景、样式覆盖和留白跟预览一致。

**改法**

- [ ] 在 [Cargo.toml](../Cargo.toml) 增加可选 `png` feature，评估 `resvg` 及其字体、像素缓冲区依赖。关掉时不能给无头构建引入栅格化依赖。
- [ ] 新建 `src/png.rs`，通过 [库入口](../src/lib.rs) 导出。首版只提供 `RenderedDiagram::to_png(scale: f32) -> Result<Vec<u8>, PngError>`，写文件交给调用方，库不默认覆盖文件。
- [ ] 宽高分别乘倍率后向上取整。分配前检查倍率、尺寸、像素乘积和总字节数：首版上限 1600 万像素，约合 64 MB 的 RGBA 缓冲区，实际峰值还要算解析和编码。超限返回可识别的错误。
- [ ] 明确字体加载方式。用许可允许测试使用的字体验证中文标签；缺字体时记录环境和实际表现，别承诺跨平台逐像素一致。

**验收** 新增 `tests/png_test.rs`：解码输出，验证尺寸、透明角点、实色背景、非空内容；覆盖 1、1.5、2 倍，拒绝 0、负数、NaN、无穷大和超限尺寸。再用中文流程图人工对照 SVG，确认没有方框字、标签裁切和缺失箭头。

## 05　直接把 Mermaid 文件转成图片

改 [CLI 入口](../src/bin/nsh-mermaid-cli.rs) 和 [CLI 集成测试](../tests/cli_test.rs)。保留无参数 JSON、`--worker` NDJSON 和 `--version`，文件模式用明确的子命令区分。

```sh
nsh-mermaid-cli render diagram.mmd -o diagram.svg
nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2
```

**改法**

- [ ] 先让未知参数报错退出。现在参数解析只看 `--version` 和 `--worker`，其余一律落回 stdin 模式，`render x.mmd` 会静默挂住等输入。
- [ ] 按输出扩展名选格式；仅 PNG 接受倍率，未启用 `png` feature 时提示需要哪个 feature。文件模式与 `--worker` 互斥。
- [ ] 读入 UTF-8 源码，复用现有渲染选项。渲染成功后再创建输出文件，默认拒绝覆盖。错误写 stderr，失败退出码非零。
- [ ] 在临时目录测空文件、无效语法、中文和带空格路径、已存在的目标文件、未知扩展名。验证失败时源文件和已有输出都不能被改动，原有 JSON 响应仍可解析。

## 06　让配置错误可定位

当前 CLI 用 `from_str_lossy` 解析主题。以下两条请求在 0.3.0 二进制里的响应完全相同，可在仓库根目录复现：

```sh
cargo build --no-default-features --features fast,cli --bin nsh-mermaid-cli
printf '%s\n' '{"code":"flowchart LR\nA-->B","theme":"typo"}' \
  '{"code":"flowchart LR\nA-->B"}' | target/debug/nsh-mermaid-cli --worker
```

**改法**

- [ ] 先给 CLI 请求加可选 `strict`，默认关闭。严格模式下未知主题返回 `ok:false`、原请求 `id`、原有 `error` 字符串，外加 `errorCode: "unknown_theme"`；下一条请求仍能正常处理。
- [ ] 再检查 [引擎错误转换](../src/engine.rs) 能否在字符串化之前拿到源位置。只有位置能映射回用户原文时才返回行列，特别注意引号规范化和实体解码两步；拿不准就省略。
- [ ] 诊断信息加在响应层，不改 [错误类型](../src/error.rs) 的枚举，避免下游穷尽匹配编译失败。

**验收** 同一 Worker 依次处理：默认模式拼错主题、严格模式拼错主题、合法主题，应得到成功、失败、成功，且各自的请求标识正确。补测中文、多行、实体解码和缺右括号的输入。

## 07　给迁移用户一份可核对的兼容性清单

**改法**

- [ ] 从 [图表测试](../tests/diagrams_test.rs)、[流程图测试](../tests/flowchart_test.rs)、[终端测试](../tests/ascii_test.rs) 提取可复用样例，先覆盖流程图、时序图、类图、状态图、ER 图。
- [ ] 每行记录：图表类型、语法点、样例路径、SVG 结果、终端结果、已知差异、验证版本。首批加入嵌套子图、手写样式、长中文标签和换行。
- [ ] 分开记录三个层次：类型识别成功、渲染成功、人工视觉对照。对照时固定官方 Mermaid 版本、字体和主题，没验证的格子明确留空。不给运行时加浏览器依赖。
- [ ] 中英文 README 都链接清单，并分开给出 NSH 模式与无头模式的 Cargo 依赖示例，别让人复制同一段代码块后出现重复键。

**验收** 每个"已验证"的结论都能找到输入和测试。SVG 与终端的支持范围分别说明；发现差异时留下最小复现和对应测试。

## 跨项影响

- **04 → 05 → 发布产物。** [发布工作流](../.github/workflows/release.yml) 用 `cargo build --release --locked --no-default-features --features "fast,cli"` 构建 CLI。如果不在那里追加 `png`，从 Releases 下载的二进制永远不支持 `-o png`。要么把 `png` 编进官方 CLI（体积和依赖都涨），要么在 README 里说明"PNG 输出请自行带 feature 构建"。
- **新增 props 要同步的地方：** [tsx/index.tsx](../tsx/index.tsx) 的 `MermaidDiagramProps` 与 JSDoc、[src/component.rs](../src/component.rs) 的字段注释、[示例应用](../examples/demo/App.tsx)、中英文 README 的示例。`examples/demo/.nsh` 下的类型文件由 `nsh` 构建时重新生成，已被 gitignore，不用手动提交。
- **06 只动 CLI 响应**，`RenderError` 枚举保持不变，这样组件层和其他下游的穷尽匹配不受影响。

## 合并前检查

从仓库根目录执行。前三条现在就该过，后两条等 04 落地后启用。

```sh
cargo test --no-default-features
cargo test --no-default-features --features fast,cli
cargo test
cargo test --no-default-features --features fast,png
cargo test --no-default-features --features fast,cli,png
```

现状备注：

- 五条测试命令在本机全部通过（macOS，rustc 1.100.1）。
- `cargo fmt --check` 已清干净，可以写进门禁。
- clippy 还剩三条历史告警：`src/ascii/mod.rs` 的 `field_reassign_with_default`、`src/svg/base64.rs` 的 `chunks_exact` 常量块、`src/bin/nsh-mermaid-cli.rs` 里可以合并的 `if`。本次改动没有新增告警，但这三条还在，别把 clippy 当硬条件。
- 仓库目前只有 tag 触发的 Release 工作流，测试仍靠人工跑。

组件改动额外执行 `(cd examples/demo && nsh run --target macos)`，按 01 的脚本和 03 的两种模式截图。每个 PR 在描述里写清：跑过的命令、没验证的平台、旧接口回归结果、新增用法。

## 需要先测量的问题

1. **缓存上限。** [缓存](../src/cache.rs) 固定 64 条，每条同时留 SVG 和 data URI（base64 又涨约三分之一），LRU 只按条数淘汰。用小图、长时序图、大流程图分别记录首次渲染、命中、连续渲染 100 张不同图的峰值内存，并写明输入规模、构建模式、平台和字体。拿到数据再决定要不要加字节上限或按需编码。
2. **超时与中断。** merman 0.12.4 已经提供 `OperationControl::with_deadline(Duration)`、`cancel()` 和 `child()`，但 [引擎](../src/engine.rs) 每次渲染都新建一个空控制对象，这些能力一样没用。先给可疑输入配上 deadline 兜底，再试后台线程 + `cancel()`。中断粒度（布局阶段是否检查 checkpoint）要实测，验证前不要对外承诺硬超时。
3. **字体。** PNG 用 resvg 就得配 fontdb，中文标签依赖系统字体集合。先定加载范围，再谈像素一致性。
4. **`debounceMs` 取值。** 150 / 600 ms 只是起点，需要在真机上量一次输入的间隔分布。

## 落地状态

| 编号 | 状态 | 代码位置 | 备注 |
| --- | --- | --- | --- |
| 01 | 完成 | [src/stream.rs](../src/stream.rs)、[component.rs](../src/component.rs) 的 `streaming` / `streamId` | 状态机是纯函数，§01 验收脚本逐条成为单元测试 |
| 02 | 完成 | [src/debounce.rs](../src/debounce.rs)、`debounceMs` | 纯逻辑覆盖突发、持续输入上界、结束清理；界面上的实际调用次数没有自动统计，靠示例里的"自动输入"人工看 |
| 03 | 完成 | [src/layout.rs](../src/layout.rs)、`fit` / `maxWidth` / `maxHeight` | 窄窗口验收尺寸（600×300、400×200）成为单元测试；示例里有 Fit 320 开关 |
| 04 | 完成 | [src/png.rs](../src/png.rs)、`png` feature | 16 MP 上限、倍率与透明背景都有测试；中文标签在 macOS 上人工看过，Linux / Windows 未验证 |
| 05 | 完成 | [CLI](../src/bin/nsh-mermaid-cli.rs) `render` | 未知参数现在直接报错；PNG 需要 `cli,png`，Release 工作流已改为带 `png` 构建 |
| 06 | 完成 | [src/diagnostic.rs](../src/diagnostic.rs)、CLI `strict` | 主题拼错返回 `unknown_theme`；行列只在源码没被引号规范化 / 实体解码改写时给出，改写过就省略 |
| 07 | 完成 | [tests/compatibility_test.rs](../tests/compatibility_test.rs)、[compatibility.md](compatibility.md) | 表格由 `cargo test --test compatibility_test -- --ignored --nocapture` 生成，样例即断言 |

## 明确不做

- 不引入 WebView 或浏览器做兼容性对照，07 的对照结果由人工跑官方 Mermaid 得出。
- 不承诺跨平台逐像素一致，PNG 只保证尺寸、颜色和内容正确。
- 库内不默认写文件，导出路径由调用方决定。
