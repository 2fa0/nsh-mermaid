# 变更记录

语义化版本。`0.4.0` 是破坏性升级：`MermaidViewProps` 从 23 个字段扩到 31 个，`ViewState::content` 改为接收 `&Commit`。`0.5.0` 同样是破坏性升级：`ViewContent::Diagram` 与 `ViewState` 改为持有 `Arc<RenderedDiagram>`。`0.6.0` 是破坏性升级：`RenderError` 细分超限/超时/取消变体，`MermaidViewProps` 从 33 个字段扩到 34 个。

## 0.6.0 — 2026-12-15

### 新增

- **全局共享渲染调度器（`RenderScheduler`）**：`MermaidView` 的未命中渲染改由有界共享调度器（默认并发 2、队列上限 128）管理，排队期间不再占用 `nsh_core::blocking` 线程；支持同源码同选项的在途请求合并（in-flight deduplication）与订阅者计数取消（最后一个订阅者离开时才取消底层 `OperationControl`），且渲染超时预算从 Worker 实际开始执行时起算，不再在队列等待期间提前耗尽。
- **交互式阅读器 `<MermaidViewer>`**：在保持 `<MermaidDiagram>` 完全兼容的基础上，新增开箱即用的 TSX 交互封装，内置图表/源码切换、缩放（`-` / `100%` / `+`）、全屏 `<Dialog>`、一键复制源码（`Clipboard.writeText`）、按需导出 SVG / PNG，以及基于 `onError.kind` 的恢复操作栏（`Retry`、`Render anyway`、`View source`、`Copy source`）。
- **`TextView` Markdown 适配器**：新增 `createMermaidCodeBlockRenderer()` 与 `isMermaidLanguage()`，可直接接入 `nsh/base` 的 `<TextView renderCodeBlock={...} />`，自动接管 `mermaid` 代码块并保留非 Mermaid 代码块的默认渲染回退。
- **按需导出原生桥（`MermaidBridge`）**：在 `nsh` feature 下新增 `#[module] MermaidBridge`，向 TSX 提供 `capabilities()`、`get_svg()` 与 `export_png_base64()`（对应 TSX 辅助函数 `getMermaidCapabilities`、`exportMermaidSvg`、`exportMermaidPngBase64`），命中共享 LRU 缓存并避免每次渲染跨桥拷贝整段 SVG。
- **按需绕过默认预算**：`MermaidViewProps` / `MermaidDiagramProps` 新增 `bypass_limits` / `bypassLimits`，供用户确认后对超大图表放开默认源码/SVG/超时上限。
- **结构化错误分类**：`onError` 回调载荷新增必填字段 `kind`（`"empty" | "no_diagram" | "source_too_large" | "output_too_large" | "too_large" | "timeout" | "cancelled" | "parse" | "engine"`），宿主无需再匹配错误字符串前缀。

### 变更

- **破坏性变更（`RenderError`）**：源码和 SVG 超限从 `RenderError::TooLarge` 拆分为 `SourceTooLarge { bytes, limit }` 和 `OutputTooLarge { bytes, limit }`（终端画布等其他上限仍返回 `TooLarge(String)`）；超时与主动取消分别返回 `RenderError::Timeout` 和 `RenderError::Cancelled`，不再包装在 `RenderError::Engine` 中。穷尽匹配 `RenderError` 的调用方需要补齐新变体。
- **破坏性变更（`MermaidViewProps`）**：字段数从 33 个扩到 34 个，新增 `bypass_limits: Prop<bool>`（默认 `false`）。使用 `mermaid_view()` builder 的代码无需改动；逐字段构造结构体字面量的调用方需补 `..Default::default()`。
- **Demo 升级**：`examples/demo` 接入 `<MermaidViewer>` 与 `TextView` Markdown 渲染示例，并在 `examples/demo/nsh.json` 中启用 `clipboard` 能力。

## 0.5.0 — 2026-12-15

### 新增

- **资源预算**：`RenderOptions` 新增 `limits`（`RenderLimits`），默认限制源码 128 KiB、产物 SVG 4 MiB、整次渲染 2 秒。源码上限在任何解析和缓存查询之前生效，SVG 上限在 Base64 编码之前生效，时间上限通过 `OperationControl::with_deadline` 交给 Merman 在自身检查点观察；超限返回 `RenderError::TooLarge`，超时或取消返回以 `render cancelled` 开头的 `RenderError::Engine`。缓存命中同样受产物上限约束；`RenderLimits::unlimited()` 供离线批处理放开全部预算。
- **可取消渲染**：`render_mermaid_uncached_controlled()` 公开接收 `OperationControl`，配合 `render_mermaid_uncached()` 让调用方自行取消或计时；`OperationControl` 一并从 crate 根导出。
- **内存感知缓存**：LRU 在 64 条之外再受 16 MiB 载荷预算约束（源码 + SVG + Data URI 估算）。超过总预算 1/4 的单张大图不入缓存，避免一张图挤掉整段会话历史；新增 `CACHE_MAX_BYTES` 与 `render_cache_bytes()`。
- **零拷贝命中**：`render_mermaid_shared()` / `cached_mermaid()` 返回 `Arc<RenderedDiagram>`，命中缓存时不再深拷贝 SVG 与 Base64 字符串。
- **异步渲染**：`MermaidView` 不再在响应式更新里同步渲染。缓存命中仍在当帧完成（滚动历史消息不闪占位符），未命中则交给 `nsh_core::blocking` 的阻塞线程池，结果回到引擎线程再提交；解析、布局、SVG 生成都不再占用 UI 更新。
- **取消与防乱序**：新请求或新文本到达时取消上一个 `OperationControl`，Merman 在下一个检查点退出；`render_task::Seq` 给每次请求编号，只有最新编号的回包会写入视图，慢渲染不会把旧图盖回屏幕。
- **渲染并发闸门**：`render_task::RenderGate`（`MAX_CONCURRENT_RENDERS = 2`），一次滚动里挂载的多张图排队而不是同时布局；排队中的渲染被取消后立即离开队列，不占槽位。
- **流式占位策略**：新增 `ViewState::begin()`——新块在自己的图算好之前显示占位符，同一块继续显示已有图，避免切块时闪上一张图。
- **渲染回调**：`MermaidViewProps` 新增 `on_render` / `on_error`（TSX `onRender` / `onError`）。`onRender` 收到 `{ width, height }`，不再把整段 SVG 跨 QuickJS 桥序列化；`onError` 收到 `message` 与解析器给出的 `code` / `help` / `line` / `column`。两个回调都只在相应结果真的显示时触发：流式生成中的半截源码保留上一张图，不会报错。
- **默认错误卡片带诊断**：没有传 `onError` 时，错误卡片从一行 `Mermaid render error: …` 升级为解析器消息 + 行列号 + 修复提示（`diagnose()` 只在失败路径调用一次）。
- **真实引擎测试**：`nsh-testing` / `nsh-engine` 作为 dev-dependency，`tests/view_headless_test.rs` 在无窗口引擎上挂载 `MermaidView`，断言后台渲染会自行提交、第二次提交换成新图、解析失败显示错误而不是空帧。

### 变更

- `ViewContent::Diagram` 与 `ViewState` 持有 `Arc<RenderedDiagram>`，`ViewState::content()` 接收 `Result<Arc<RenderedDiagram>, RenderError>`；直接构造 `ViewContent::Diagram(diagram)` 的调用方需要补 `Arc::new(...)`，`render_mermaid()` 仍返回 `RenderedDiagram`。
- `RenderOptions` 新增 `limits` 字段：逐字段构造结构体字面量的调用方需要补 `limits: RenderLimits::default()` 或使用 `..Default::default()`。
- CI 增加 macOS 与 Windows 矩阵：全 feature 全 target 编译，另跑默认 feature 与纯无头 feature 的测试。
- `tests/view_headless_test.rs` 只在 `nsh` feature 下编译，`--no-default-features` 时不参与。

### 修复

- **诊断跟随渲染的生命周期**：新增 `diagnose_with_control()`，错误卡片用触发它的那次渲染自己的 `OperationControl` 解析，渲染被新请求或卸载取消时诊断同时停下，不再另开一份控制、重占一个并发名额和一段 2 秒预算；流式生成中的半截源码保留上一张图、不当成错误，也不再为了一个用不上的诊断多解析一遍。
- **取消不是解析失败**：CLI `strict` 模式下取消或超时返回 `errorCode:"render_cancelled"`，不再当成语法错误再跑一次诊断；TS 侧 `onError` 事件类型补上已经在传的 `parserMessage`。
- **同步结果与后台结果同一条提交路径**：缓存命中与准入失败也走 `deliver()`，序号检查、诊断清理和回调只在一处维护。
- **流式生成的最后一次提交不再丢失**：切换消息时对比上次收到的正文，避免把等待防抖的旧消息画到新消息中。同一条消息按上次实际提交的正文判断变化。此前防抖窗口内的新文本会提前推进基线，导致生成结束时最后一条提交被判为“文本未变”，视图一直停在占位符。
- **极端有限数值不再产出非有限坐标**：Y 轴先裁剪越界值，跨度溢出时才缩放归一化，保留极小非零柱高。X 轴跨度溢出时使用加权插值。`bar [-1e308, 0, 1e308]` 这类输入不再让 `max - min` 溢出成无穷并写出 `NaN` 路径；超出 `f64` 安全范围时退回原始有限范围。极大刻度改用科学计数法，避免单条轴标签把画布拉到几千像素宽。
- **常量数据保留自身量级**：所有值相等时按数值自身量级取范围，柱状图始终包含零基线；`bar [0.00001, 0.00001]` 不再被固定 `1.0` 范围压成零高度。
- **终端图表保留两个轴标题**：竖向输出补上数值轴标题，横向输出补上分类轴标题，画布尺寸一并计入；值恰好等于基线的柱不再画出一格实体柱。
- **原生 XY Chart 响应取消**：解析、布局、绘制之间新增检查点（`render_xychart_svg_controlled`），被新请求取代的图表不再跑完整个管线，画布处理与缓存写入之前也会再检查一次。
- **输入预算先于缓冲**：Worker 单行协议上限 8 MiB，超长行被读取丢弃后返回 `request_too_large` 并继续处理下一行；oneshot 与文件模式只读到源码上限的若干倍，不再先把超大输入整个读进内存。
- **缓存预算计入选项**：缓存估算把 `RenderOptions` 克隆持有的 `font`、`custom_css` 与调色板字符串算进 16 MiB 载荷，并在克隆前拒绝超限条目。
- **重复 `xychart` 头回退 Merman**：两个图表头不再被合并成一张多系列图，也不会被第二个头悄悄改变方向，交给上游判定输入合法性。
- **TSX 与 Rust 的 Shiki 规则一致**：`fromShikiTheme()` 现在同样拆分逗号分隔的 scope、优先精确匹配、再按点号父子关系回退，并跳过只设置字体的规则；未声明主题类型时根据背景亮度选择默认前景色，显式类型忽略大小写。
- **CLI 帮助与构建能力一致**：帮助只描述纯 Mermaid 源码输入（不再声称支持 `.md`），PNG 相关格式、`--scale`、`--font-file` 只在启用 `png` feature 时出现。错误提示和 ARM64 发布包中的使用说明也遵循相同规则。
- `examples/demo/nsh.lock` 记录的 `nsh-mermaid` 版本从 `0.4.0` 更新到 `0.5.0`。
- 删除内部的实现方案与代码审查存档（`docs/beautiful-mermaid-integration-plan.md`、`docs/workspace-review-2026-12-15.md`）。`docs/` 只保留面向使用者的兼容性清单与 Rust 快速开始，CI 的打包检查同步简化。
- `docs/quickstart-rust.md` 的依赖示例从 `0.3.0` 换到 `0.4.0`，并去掉“PNG 要等发布”的过时说明。

## 0.4.0 — 2026-12-15

### 新增

- **原生 XY Chart**：`xychart-beta`（含 `horizontal`、分类 / 数值轴、柱线混合）改由专用管线渲染——点阵网格、圆角柱、平滑曲线、图例与基于 `accent` 的同色系多系列色板；终端侧用 `█` / `╭╮╰╯` 绘制。无法识别的语法（`%%{init}%%`、YAML frontmatter、未知指令、空系列）自动回退 Merman，`RenderOptions::xychart_native(false)` 可显式切回。
- **CSS 变量换肤模式**：`SvgColorMode::CssVars` 与 CLI `--css-vars` 把颜色写成 `var(--bg)` / `color-mix()`，浏览器改根节点变量即可换肤；`resvg` 无法解析，`to_png_with()` 与 CLI 对 PNG 明确报错。
- **XY Chart 悬停气泡**：`RenderOptions::interactive(true)` / CLI `--interactive`，纯 CSS `:hover`，同一 X 刻度的多条折线合并为一张对比气泡。
- **Shiki 主题 JSON 直读**：`from_shiki_theme_json()` / `ShikiTheme::from_json()`，支持 JSONC 注释与尾逗号、逗号串或数组形式的 `scope`、8 位 Alpha 色的背景混合；`token_color()` 先精确匹配再按点号前缀双向匹配。
- **终端颜色自动检测**：`ColorMode::Auto` 与 `detect_color_mode()`，按 `NO_COLOR`、TTY、`COLORTERM`、`TERM` 选深度；CLI 新增 `--color auto|html`、`--bg`、`--fg`、`--shiki-theme`。
- **终端正交布线门禁**：`ascii::validate::{find_diagonal_lines, assert_no_diagonals}`，对 Flowchart / State / Sequence / Class / ER / XY Chart 样例断言无斜线布线（节点标签内的 `/` 不计）。
- **流式显示**：`streaming` / `streamId` / `debounceMs`，半截图不覆盖上一张有效图；持续输入最多每 600 ms 提交一次（`max(600 ms, debounceMs)`）。
- **提交计数**：`showStreamStats`（TSX `showStreamStats`）在组件下方显示提交次数、当前视图状态（diagram / placeholder / error）与耗时。
- **正文版本**：`streamVersion`（TSX `streamVersion`）——两条消息正文相同时，靠版本而不是字符串判断"这段正文属于哪条消息"。
- **窄窗口适配**：`fit="contain"` / `maxWidth` / `maxHeight`，等比缩小、永不放大。
- **PNG 导出**：`png` feature、`RenderedDiagram::to_png(scale)`、`PngOptions::with_font_files`、`RenderedDiagram::missing_font_families`；16 MP 上限。
- **CLI 文件模式**：`render <input|->`，`--format svg|png|unicode|ascii`，`--theme`、`--transparent`、`--scale`、`--color`、`--font-file`；`-h` / `--help` 返回 0。
- **CLI 管道**：`render - --format svg` 从 stdin 读源码、写 stdout。
- **严格诊断**：请求里 `"strict": true` 时返回 `errorCode` 与可映射的 `line` / `column`；`diagnose()` 先按原文解析，失败才重试实体解码，行列把前导空行也算进去。
- **可运行示例**：`examples/svg.rs`、`terminal.rs`、`png.rs`；crate 首页示例变成文档测试。
- **CI**：六种 feature 组合、MSRV 1.88、fmt / clippy、文档测试、CLI 冒烟、独立消费项目和打包内容检查。

### 变更

- `AsciiTheme` 新增 `accent` 字段（供多系列终端图表派生色板）；`ColorMode` 新增 `Auto` 变体，逐字段构造 `AsciiTheme` 字面量或对 `ColorMode` 做穷尽匹配的调用方需要补上新增项。
- `RenderOptions` 新增 `color_mode` / `interactive` / `xychart_native`，用 `..Default::default()` 构造的调用方不受影响。
- `RenderError` 新增 `TooLarge`：终端图表按数据量申请画布，超出预算时返回这个变体而不是尝试分配，穷尽匹配 `RenderError` 的调用方需要补一项。
- 缓存键按原始 `padding` 区分"未指定"与"显式零"：原生图表把默认值算作 16px，Merman 对经典主题算作 0，按解析后的值做键会把两次渲染合成一条缓存。
- `AsciiCanvas` 的自动扩容也纳入单边与总格数预算；写入越界的文本被丢弃，图表在分配前先核算尺寸并返回 `RenderError::TooLarge`。
- `svg::apply_css_vars_with_source()` 让换肤知道 Mermaid 源码里声明了哪些 `style` / `linkStyle` 属性，并按元素保护它们；原有 `apply_css_vars_with_colors()` 保持行为不变。
- `xychart::ascii::render()` 返回 `Result<String, RenderError>`；`xychart::layout` 拆出 `layout_with()`，并由 `PositionedXYChart::typography` 记录本次渲染的字号。
- `ViewState::content(&Commit, …)`：`code` / `stream_id` / `streaming` / `text_changed` 一起提交，块切换但新文本未到时不会把上一张图记到新块名下。
- 主题解析统一到 `preprocess::parse_input`：SVG、终端、诊断三处用同一套裁剪、引号规范化与实体重试顺序。
- CLI 拆成 `args` / `protocol` / `file` 三个模块；用法错误退出码 2，渲染或 IO 失败退出码 1。
- crate 元数据：关键词改为 `mermaid`、`diagram`、`svg`、`cli`、`nsh`，描述覆盖 SVG / PNG / 终端与 CLI。

### 修复

- 两条消息正文相同时不再永久占位；消息切换后旧图也不会在主题变化时重新进入新消息（`ViewState` 记住"等待新正文"）。
- XY Chart 刻度循环在数值轴跨度极小而量级极大（如 `1e16 --> 1e16+2`）时不再原地追加同一刻度直至耗尽内存：步长必须有限且大于零、下一项必须严格递增，并限制最大刻度数。
- 终端 XY Chart 的画布先核算尺寸再分配，超出统一预算时返回 `RenderError::TooLarge`；竖图柱组的分隔符先扣除再分配柱宽，横图每个分类至少占满全部柱系列的行数，柱组不再跨分类覆盖数据或坐标轴。
- CSS 变量替换不再在 `#` 后的多字节字符中间切片（`#a中文 { … }` 曾直接 panic），并且只改写声明值：选择器与 `url(#…)` 引用保持原样。
- CSS 换肤先处理渲染器生成的颜色，再注入自定义 CSS，用户显式写的固定色不再跟随主题变化，形如 `#fafafa` 的选择器也不会被改成 `var(…)`。
- 原生 XY 图解析器先取引号标题再找列表边界：`x-axis "月份 [UTC]" [Jan, Feb]` 的 UTC 不再顶掉真实分类；列表或指令后出现多余内容时回退 Merman，而不是静默丢弃。
- 全负数柱形图（如 `bar [-20, -10]`）的基线限制在有效数值范围内，柱体不再画到标题和图例上。
- 原生 XY 图尊重 `font_size` / `fontSize`：字号进入文字测量、留白与最终 SVG，轴标签、标题与图例按同一组尺寸绘制。
- 刻度标签按刻度间距选精度，必要时用科学计数法；悬停值与 `data-value` 保留有效数字，`data-value` 可往返解析。
- 同一页面内联多张 XY 图时，系列色与悬停气泡规则不再互相覆盖：每张图的颜色变量落在自己的根元素上。
- 终端正交布线检查用上下框线确定节点内部区间，两节点之间的斜线不再被当作标签内容而漏检。
- Shiki 主题中只设字体样式的规则不再挡住后续提供前景色的规则。
- Worker 复用同一进程时，`padding` 未指定与显式 `0` 不再共用缓存条目（实测 752 与 720 不再互换）。
- 终端图表的标题、轴标题、图例与数值标签宽度计入画布预算：17,000 字符的标题返回 `RenderError::TooLarge`，不再输出 17,000 列。
- 终端竖图的最小列宽按最长分类名确定，英文月份不再挤成 `SeptemNovembDecemb`。
- 数值轴标签按插值结果保留有效数字：`x-axis 0 --> 5` 显示 0、2.5、5，气泡标题为 `2.5: 2`。
- 极小刻度与气泡值保留有效数字并按需使用科学计数法（`5e-7`、`1e-10`），指数的正负号不参与千分位分组。
- 单点折线系列始终绘制可见圆点；此前同一张图里有超过 12 个点的系列会让它只剩一条 `M` 指令。
- 超出显式数值范围的数据裁剪在绘图区内：柱、折线与悬停命中区不再覆盖标题和图例，原始数值（`data-value`、气泡）不变。
- CSS 换肤不再改写 Mermaid 源码里 `style`/`linkStyle` 声明的固定色；画布背景直接输出 `var(--bg)`，换肤仍然生效。
- 数值轴尾部多余的引号文本、第二个箭头或垃圾内容回退 Merman，不再覆盖轴标题。
- 交互折线按数据点索引聚合气泡：6,100 个点的相邻分类不再合并，分组由平方级降为线性。
- 终端正交检测按显示列比较边框，`中文/路径` 这类标签不再误报；边框区间只在节点自身所在的行块内生效，同宽的其他框线不会再掩盖节点间的斜线。
- 快速入门示例补齐 `MermaidTheme` 导入，整块代码可单独复制编译。
- 刻度小数位改为纯相对容差，极小步长不再被判成整数：`1 --> 1.0000000005` 的轴标签互不相同，`x-axis` 数值分类同样按插值结果取值。
- 并列式数值范围不再当作退化区间（`0 --> 1e-16` 的柱体恢复真实高度），SVG 与终端一致。
- 平滑折线的贝塞尔控制点夹在绘图区内：曲线（含阴影）不再绕过被夹取的数据点越界进入图例或标题。
- 换肤保护改为按元素声明：只有 `style` 指定的节点属性、`linkStyle` 指定的边属性及其 `__<hex>` 标记保持固定色，其余节点文字仍随 `--fg` 换肤；同时识别 `;` 分隔的多条样式语句。
- 终端画布按每个标签的实际起点加宽度计算右边界，超限返回 `RenderError::TooLarge`；CLI 不再为“画布过大”追加“该图类型不支持终端”的误导提示。
- 大整数 `id`（超过 2^53）原样回传，不再被舍入成同一个浮点值。
- 单次模式的非法 UTF-8 输入返回一条 `invalid_json` 响应，而不是空 stdout。
- 文件写入中途失败会删除自己创建的目标文件，重试可成功，已有文件不受影响。
- `--version` 只作为唯一参数生效；`-o --version` 不再把选项当路径。
- 透明模式移除图表自带的背景矩形；圆角 / 描边只作用于节点矩形；自闭合 `<svg/>` 插入背景或样式后仍是合法 XML。
- 注释与标签里的十六进制串不再关闭 Journey 的配色重算；`gitGraph:` 被识别为 GitGraph。
- 终端画布：覆写宽字符不再留下续格，组合符 / 变体选择符 / ZWJ 不再丢失。
- Demo：逐段输入会取消自动输入的定时器，进度按当前模式的单位计数。
- `--worker=true` 在读 stdin 之前以退出码 2 失败，不再静默退回单次模式。
- SVG 输出传 `--scale 1` 也会失败，不再看起来"生效"。
- `--format` 与 `-o` 扩展名冲突时报错。
- 三处历史 clippy 告警清零（`field_reassign_with_default`、`chunks_exact_to_as_chunks`、可合并的 `if`）。

### 兼容性

- 0.3.0 能反序列化的 JSON 请求，不加 `strict` 时响应字段与取值不变；无法反序列化的请求额外带 `errorCode:"invalid_json"`。
- 已在下游小项目验证：`mermaid_view()` builder 继续编译；逐字段结构体字面量按计划失败（E0063），补 `..MermaidViewProps::default()` 后通过。

## 0.3.0

基线：纯 Rust SVG 渲染、15 套主题 + 双色派生、终端 ASCII / Unicode 渲染、JSON / NDJSON CLI、NSH 组件（主题跟踪、透明画布、样式覆盖）。
