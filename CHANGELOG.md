# 变更记录

语义化版本。`0.4.0` 是破坏性升级：`MermaidViewProps` 从 23 个字段扩到 31 个，`ViewState::content` 改为接收 `&Commit`。

## 0.4.0 — 未发布

### 新增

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

- `ViewState::content(&Commit, …)`：`code` / `stream_id` / `streaming` / `text_changed` 一起提交，块切换但新文本未到时不会把上一张图记到新块名下。
- 主题解析统一到 `preprocess::parse_input`：SVG、终端、诊断三处用同一套裁剪、引号规范化与实体重试顺序。
- CLI 拆成 `args` / `protocol` / `file` 三个模块；用法错误退出码 2，渲染或 IO 失败退出码 1。
- crate 元数据：关键词改为 `mermaid`、`diagram`、`svg`、`cli`、`nsh`，描述覆盖 SVG / PNG / 终端与 CLI。

### 修复

- 两条消息正文相同时不再永久占位；消息切换后旧图也不会在主题变化时重新进入新消息（`ViewState` 记住"等待新正文"）。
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
