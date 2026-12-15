# beautiful-mermaid 进阶能力整合方案

本文档规划将 `beautiful-mermaid` 中尚未进入 `nsh-mermaid` 的高价值能力打包落地，覆盖终端自动配色与 CLI 补齐、Shiki 主题 JSON 直读、XY Chart 进阶版渲染管线（SVG 与终端）、面向 Web 的 CSS 变量换肤模式以及终端正交布线回归校验。

目标读者为 `nsh-mermaid` 维护者与实施人员；方案基于当前 `0.4.0` 代码基线与本地 `beautiful-mermaid` 源码编写，所有模块路径、类型名和 CLI 参数均可直接按步骤实现。

## 1. 基线与边界

### 1.1 已有能力（无需重复建设）

- 主题系统：[src/theme/mod.rs](../src/theme/mod.rs) 与 [src/theme/presets.rs](../src/theme/presets.rs) 已完整实现 15 套精选主题、双色 `MIX` 派生权重表、纯 Rust sRGB 混色与 `from_shiki_theme()` 映射。
- 图表覆盖：底层基于 `merman 0.12.4`，已覆盖 34 类 Mermaid v12 图表与 9 类终端图表，超过 `beautiful-mermaid` 的 6 类范围。
- 工程特性：LRU 缓存（[src/cache.rs](../src/cache.rs)）、流式防抖（[src/stream.rs](../src/stream.rs) / [src/debounce.rs](../src/debounce.rs)）、结构化诊断（[src/diagnostic.rs](../src/diagnostic.rs)）、PNG 导出（[src/png.rs](../src/png.rs)）和 CLI Worker 协议（[src/bin/nsh-mermaid-cli/protocol.rs](../src/bin/nsh-mermaid-cli/protocol.rs)）已就绪。

### 1.2 明确不纳入的范围

- **不替换 Merman 解析与主布局内核**：Flowchart、Sequence、Class、State、ER 等图继续走 Merman，避免丢失 34 类图表兼容性。
- **不重写 Flowchart / Sequence / Class / ER 的终端渲染器**：仅在视觉差距明显的 XY Chart 上引入专用终端渲染器，其余沿用 Merman ASCII 引擎。
- **不注入 Google Fonts `@import`**：`resvg` 与离线桌面客户端无法加载远程样式表，继续保留当前系统字体栈与 `--font-file` 机制。
- **不引入 `editor/` Web 编辑器**：除非后续单独立项做 `preview` 子命令，否则不纳入核心库。

---

## 2. 需求总览与目标架构

本轮打包 5 项能力，全部按进阶版设计，保持「默认零破坏、默认 `resvg` 100% 兼容」两条底线：

| 模块 | 能力 | 参考来源（`beautiful-mermaid`） | 默认行为变化 |
| --- | --- | --- | --- |
| W1 | 终端颜色自动检测 `ColorMode::Auto` + CLI 参数补齐 | `src/ascii/ansi.ts` | 库 API 默认仍为 `ColorMode::None`；CLI 新增 `--color auto\|html`、`--bg`、`--fg`、`--shiki-theme` |
| W2 | Shiki / VS Code 主题 JSON 直接解析 | `src/theme.ts` | 纯新增 API，不影响现有 `ShikiTheme` 结构体用法 |
| W3 | XY Chart 进阶版原生渲染管线（SVG + 终端） | `src/xychart/*`、`src/ascii/xychart.ts` | XY Chart 默认启用进阶渲染，遇到未覆盖语法自动回退 Merman |
| W4 | Web 端 CSS 变量动态换肤模式 + XY Chart 交互 Tooltip | `src/theme.ts`、`src/xychart/renderer.ts` | 默认仍为 `SvgColorMode::Resolved` 与 `interactive = false` |
| W5 | 终端输出正交布线质量门禁（斜线检测） | `src/ascii/validate.ts` | 仅增测试工具与回归用例，不改变运行时输出 |

---

## 3. 详细设计与落地规格

### W1：终端颜色自动检测与 CLI 参数补齐

#### 3.1.1 核心库改动

1. 在 [src/ascii/ansi.rs](../src/ascii/ansi.rs) 扩展 `ColorMode` 与 `AsciiTheme`：
   - 新增枚举变体 `ColorMode::Auto`。
   - 新增函数 `pub fn detect_color_mode() -> ColorMode`，使用标准库 `std::io::stdout().is_terminal()`（Rust 1.70+ 内置，零新增依赖），探测顺序如下：
     1. 若环境变量 `NO_COLOR` 存在且非空，返回 `ColorMode::None`。
     2. 若标准输出不是 TTY（被管道或重定向），返回 `ColorMode::None`。
     3. 若 `COLORTERM` 小写等于 `truecolor` 或 `24bit`，返回 `ColorMode::TrueColor`。
     4. 若 `TERM` 小写包含 `256color` 或 `256`，返回 `ColorMode::Ansi256`。
     5. 若 `TERM` 非空且不等于 `dumb`，返回 `ColorMode::Ansi16`。
     6. 否则返回 `ColorMode::None`。
   - 为方便单元测试，额外提供内部可注入环境函数 `detect_color_mode_with(is_tty: bool, no_color: Option<&str>, colorterm: Option<&str>, term: Option<&str>) -> ColorMode`。
   - 在 `AsciiTheme` 结构体新增 `pub accent: Option<String>`，并在 `diagram_colors_to_ascii_theme()` 中写入 `colors.accent.clone()`，供 W3 的多系列终端 XY Chart 派生系列色。

2. 在 [src/ascii/mod.rs](../src/ascii/mod.rs) 中：
   - 在 `render_mermaid_ascii()` 入口将 `ColorMode::Auto` 解析为 `detect_color_mode()` 后再向下传递。
   - 在 [src/lib.rs](../src/lib.rs) 重导出 `detect_color_mode`。

#### 3.1.2 CLI 改动

1. 在 [src/bin/nsh-mermaid-cli/args.rs](../src/bin/nsh-mermaid-cli/args.rs) 扩展 `ColorChoice` 与 `RenderArgs`：
   - `ColorChoice` 增加 `Auto` 与 `Html`（解析名支持 `auto`、`html`）。
   - `RenderArgs` 新增：
     - `--bg <hex>`：自定义背景色。
     - `--fg <hex>`：自定义前景色。
     - `--shiki-theme <path>`：加载 VS Code / Shiki 主题 JSON 文件（见 W2）。
     - `--interactive`：仅对 SVG 生效，开启 XY Chart 悬停 Tooltip（见 W4）。
     - `--css-vars`：仅对 SVG 生效，输出 CSS 变量动态换肤 SVG（见 W4）。
   - 参数冲突校验规则保持严格模式（退出码 2）：
     - `--css-vars` 与 `--format png` 同时传入时报错，因为 `resvg` 不支持 `color-mix()` 与 CSS 自定义属性。
     - `--interactive` 与 `--format png|unicode|ascii` 同时传入时报错。
     - `--shiki-theme` 与显式 `--theme` 同时传入时，明确规定 `--shiki-theme` 优先或报错互斥（推荐报错互斥，避免隐式覆盖）。

2. 在 [src/bin/nsh-mermaid-cli/file.rs](../src/bin/nsh-mermaid-cli/file.rs) 中：
   - 当传入 `--bg` 或 `--fg` 且未指定 `--theme` 时，走 `RenderOptions::mono(bg, fg)`（仅传其一时用默认配对补齐）；同时指定 `--theme` 时走 `with_color_overrides`。
   - 终端渲染在指定 `--theme` 或 `--bg`/`--fg`/`--shiki-theme` 时，通过 `AsciiRenderOptions::with_colors()` 透传主题色板，使终端输出与 SVG 配色统一。

---

### W2：Shiki / VS Code 主题 JSON 直接解析

#### 3.2.1 痛点与边界

VS Code / Shiki 主题 JSON 文件有两个常见结构特征：

- `tokenColors[].scope` 既可能是单个逗号分隔字符串（`"comment, punctuation.definition.comment"`），也可能是字符串数组（`["comment", "string"]`）。
- `colors` 中的颜色值可能带 8 位 Alpha 通道（例如 `#264f7880`），而当前 `normalize_hex()` 仅支持 `#RGB` 与 `#RRGGBB`。

#### 3.2.2 实现规格

1. 在 [src/theme/color.rs](../src/theme/color.rs) 中：
   - 增加 `normalize_hex_or_strip_alpha(raw: &str) -> Option<String>`（或支持 `#RRGGBBAA` / `#RGBA` 与背景混色或截取 RGB），避免 VS Code 主题里的 `editor.selectionBackground`（常见 8 位十六进制）被丢弃。
   - 约定：对 `surface` 这类半透明选区色（如 `#264f7880`），若带 Alpha 通道，按 sRGB Alpha 混合到 `bg` 上再产出 6 位 `#rrggbb`，这样在 `resvg` 下视觉最贴近编辑器原效果。

2. 在 [src/theme/shiki.rs](../src/theme/shiki.rs) 中：
   - 利用已是必选依赖的 `serde_json`（不依赖可选 `serde` feature，手写 `serde_json::Value` 解析，保证无 `cli` feature 时也可用）：
     - `pub fn from_shiki_theme_json(json: &str) -> Result<DiagramColors, RenderError>`
     - `impl ShikiTheme { pub fn from_json(json: &str) -> Result<Self, RenderError> }`
   - 解析规则：
     - `type` 字段为 `"dark"`（不区分大小写）时 `is_dark = true`；缺失时按 `editor.background` 亮度自动判断 `is_dark_hex()`。
     - `colors` 仅收集值为字符串的条目。
     - `tokenColors` 支持 `scope` 为字符串（按 `,` 拆分并 `trim`）或字符串数组，支持 `settings.foreground`。
   - `token_color()` 匹配逻辑：优先精确匹配 `scope == target`（如 `"keyword"`、`"comment"`），无精确匹配时再回退前缀匹配（如 `"keyword.control"`、`"comment.line"`），大幅提高真实 VS Code 主题的命中率。

3. 在 [src/lib.rs](../src/lib.rs) 重导出 `from_shiki_theme_json`。

---

### W3：XY Chart 进阶版原生渲染管线（SVG + 终端）

这是本轮视觉提升最大的模块。`nsh-mermaid` 现有 XY Chart 依赖 Merman 输出与彩虹式 `categorical_hexes`；进阶版将 `beautiful-mermaid` 的整套 XY Chart 设计用纯 Rust 原生实现，并同时支持 SVG 与终端输出。

#### 3.3.1 同色系多系列色板（[src/theme/color.rs](../src/theme/color.rs)）

参考 `beautiful-mermaid/src/xychart/colors.ts`，新增：

```rust
pub const CHART_ACCENT_FALLBACK: &str = "#3b82f6";

/// 按 accent 生成同色系多系列色板：
/// - series 0 直接使用 accent（若饱和度过低如 Mono 灰阶主题则回退 CHART_ACCENT_FALLBACK）
/// - series 1+ 围绕主色明暗交替，并施加每层 -8° / +12° 微弱色相偏移
/// - 根据 bg 明暗自动翻转首档方向（浅底先深后浅，深底先浅后深）
pub fn monochromatic_series_hexes(accent: &str, bg: &str, count: usize) -> Vec<String>
```

柱体填充使用 `mix_hex(series_color, bg, 0.25)`（即 `bg 75% + series 25%`）搭配 `1.5px` 的 `series_color` 描边，保持柔和层次感且完全兼容 `resvg`。

#### 3.3.2 模块结构（新增 `src/xychart/`）

```text
src/xychart/
  mod.rs       // 入口、特性开关与回退逻辑
  types.rs     // XYChart、XYAxis、XYChartSeries、PositionedXYChart 等数据结构
  parser.rs    // 解析 xychart / xychart-beta [horizontal]、title、x-axis、y-axis、bar、line
  layout.rs    // 竖向/横向坐标映射、niceTickValues、柱体分组、折线点位、图例排版
  svg.rs       // SVG 渲染（支持 Resolved 与 CssVars 双模式、可选 interactive Tooltip）
  ascii.rs     // 终端渲染（竖向/横向、Unicode/ASCII、多系列着色）
```

#### 3.3.3 解析与安全回退策略（`src/xychart/parser.rs`）

支持的语法与 `beautiful-mermaid/src/xychart/parser.ts` 对齐，并补齐常见边界：

- 头部：`xychart` / `xychart-beta`，可选 `horizontal`。
- 标题：`title "..."`。
- 轴定义：`x-axis` / `y-axis`，支持带/不带轴标题、分类数组 `[a, b, c]`（支持带引号的分类名，如 `["Q1 2026", "Q2 2026"]`）、数值范围 `min --> max`（支持负数与小数）。
- 数据序列：多个 `bar [...]` 与 `line [...]` 混合叠加。
- Y 轴省略范围时自动按数据最小/最大值加 10% 上下留白，正数且最小值接近 0 时归零。
- **回退机制**：若源码包含 `%%{init:...}%%` 自定义 `xyChart` 配色/尺寸、YAML frontmatter 覆盖、或出现无法识别的非注释指令，或序列为空，返回 `XyParseOutcome::FallbackToMerman`，引擎自动无缝切回 Merman 管线，确保零兼容回归。

#### 3.3.4 SVG 视觉规格（`src/xychart/svg.rs`）

完整复刻 `beautiful-mermaid/src/xychart/renderer.ts` 的视觉层次，并针对 `resvg` 做纯 Rust 适配：

1. **点阵底纹网格**：按 X/Y 刻度间距对齐生成密度约 20px 的 `<circle r="1.5"/>` 点阵，颜色取 `inner_stroke`（与 `bg` 混色替代低透明度或保留 `opacity="0.65"`）。
2. **无轴线与无刻度线**：坐标标签自由悬浮，去除传统图表多余边框。
3. **圆角柱体**：
   - 竖向图表：顶部圆角（`r = min(8, w/2, h/2)`），底部平齐基线。
   - 横向图表：右侧圆角，左侧平齐基线。
   - 填充 `mix_hex(series, bg, 0.25)` + 描边 `series`（`stroke-width="1.5"`）。
4. **平滑曲线 + 柔和投影**：
   - 使用 Catmull-Rom 转三次贝塞尔曲线（`smoothCurvePath`），避免折线生硬折角。
   - 先绘一层偏移 `(0, 2)`、宽 `5px`、`opacity="0.12"` 的投影路径，再绘 `2.5px` 实线。
   - 当折线点数 `<= 12`（稀疏数据）时默认绘制带 `bg` 描边的数据圆点（`r="5"`）。
5. **字体与基线**：
   - 使用 `dy="0.35em"` 替代 `dominant-baseline="central"`，解决不同平台/字体在 `resvg` 中垂直居中漂移的问题。
   - 文本宽度估算同时支持 Latin 变宽与 CJK 全角字符（复用 `src/ascii/canvas.rs` 的宽字符判断思路，避免中文轴标题与分类标签截断重叠）。
6. **图例**：多于 1 个系列时自动在标题下方生成横向居中图例（柱体用 `14x14 rx=3` 色块，折线用圆头短线段）。
7. **交互式悬停 Tooltip（`interactive = true`）**：
   - 仅在用户显式开启时输出透明命中区 `<rect fill="transparent">`、原生 `<title>` 与纯 CSS `:hover` 气泡（`.xychart-tip`）。
   - 多条折线在同一 X 刻度上聚合为一张多行对比气泡。
   - 默认 `interactive = false`，不向 `resvg` 静态产物注入多余 DOM 节点。

#### 3.3.5 终端渲染规格（`src/xychart/ascii.rs`）

完整移植 `beautiful-mermaid/src/ascii/xychart.ts`，直接利用 `nsh-mermaid` 现有的 [src/ascii/canvas.rs](../src/ascii/canvas.rs) 与 [src/ascii/ansi.rs](../src/ascii/ansi.rs)：

- **竖向图表**：
  - Unicode 模式使用 `█` 绘制柱体，`╭ ╮ ╰ ╯ │ ─` 绘制连续阶梯折线，`·` 绘制背景网格点，`┤` / `┬` / `┼` 绘制坐标轴。
  - 纯 ASCII 模式降级为 `#`、`+`、`-`、`|`、`.`。
- **横向图表**：支持 `xychart-beta horizontal`，左侧对齐分类标签（按 CJK 显示宽度对齐），右侧按比例绘制横向柱条与数值标注。
- **多系列着色**：在 `AsciiCanvas` 层增加可选每格独立 hex 覆写（`HexCanvas`），让每个系列在 `Ansi16` / `Ansi256` / `TrueColor` / `Html` 模式下都能按 `monochromatic_series_hexes()` 渲染出区分度清晰的颜色，同时保留轴、网格与标题的主题语义色。
- **接入位置**：在 [src/ascii/mod.rs](../src/ascii/mod.rs) 中，检测到 `DiagramType::XYChart` 时优先走 `crate::xychart::render_xychart_ascii()`，若返回 `FallbackToMerman` 再走 Merman ASCII 渲染器。

#### 3.3.6 引擎集成与配置开关

- 在 [src/options.rs](../src/options.rs) 的 `RenderOptions` 与 `RenderOptionOverrides` 中新增：
  - `pub interactive: bool`（默认 `false`）
  - `pub xychart_native: bool`（默认 `true`，允许调用方在需要严格 Mermaid v12 像素对齐时切回 Merman 原生 XYChart）
- 在 [src/engine.rs](../src/engine.rs) 中：
  - 当 `family == DiagramType::XYChart && options.xychart_native` 时，先尝试 `xychart::render_xychart_svg(...)`；返回 `FallbackToMerman` 时走原有 Merman 流程。
  - 产出仍经过统一的 `try_apply_svg_canvas`（留白与透明背景）、`apply_svg_styles` 与 `encode_svg_data_uri`，确保与其他 33 类图表的尺寸、留白和缓存行为完全一致。

---

### W4：面向 Web 的 CSS 变量动态换肤模式

#### 3.4.1 设计目标

保留默认的 `resvg` 安全硬编码模式，同时为 Web 文档站、浏览器预览或需要零重渲染切换主题的调用方提供 CSS 变量输出模式。

#### 3.4.2 API 设计

在 [src/options.rs](../src/options.rs) 新增枚举：

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SvgColorMode {
    /// 纯 Rust 预计算 sRGB 十六进制色，100% 兼容 resvg 与原生桌面渲染（默认）。
    #[default]
    Resolved,
    /// 在 <svg style="--bg:...;--fg:..."> 注入 CSS 自定义属性与 color-mix() 派生规则，
    /// 供浏览器端通过修改 CSS 变量实时切换主题，无需重新渲染 SVG。
    CssVars,
}
```

并在 `RenderOptions` 中新增 `pub color_mode: SvgColorMode`（附 builder `.color_mode(mode)`）。

#### 3.4.3 实现机制

1. **XY Chart 原生渲染器（W3）**：原生支持双模式输出——`Resolved` 直接写入计算后的 `#rrggbb`，`CssVars` 写入 `var(--_text)`、`var(--xychart-color-N)`、`var(--xychart-bar-fill-N)` 与 `data-xychart-colors="N"` 属性。
2. **Merman 渲染的其他 33 类图表**：
   - 在 [src/svg/](../src/svg/) 新增 `css_vars.rs` 后处理模块，利用 `quick-xml` 将 `ResolvedPalette` 产出的确定性槽位色值替换为对应的 `var(--_xxx)` 引用，并在 `<svg>` 根标签写入 `--bg`、`--fg` 及已设置的 `--line` / `--accent` / `--muted` / `--surface` / `--border`，同时注入派生 `<style>` 块（不含任何远程 `@import`）。
   - 保护用户源码手写颜色：复用 [src/svg/recolor.rs](../src/svg/recolor.rs) 的 `color_declarations()`，源码显式声明的 `classDef` / `style` / `linkStyle` 颜色保持原样不被替换。
3. **安全护栏**：
   - 在 [src/png.rs](../src/png.rs) 的 `RenderedDiagram::to_png_with()` 中，若检测到 SVG 包含 `color-mix(` 或 `var(--`，返回明确的 `PngError` 提示（告知 PNG 栅格化需使用 `SvgColorMode::Resolved`），防止静默产出黑白/透明废图。

---

### W5：终端输出正交布线回归校验

参考 `beautiful-mermaid/src/ascii/validate.ts`，在测试侧建立公共辅助模块 `tests/common/ascii_validate.rs`（或在 `src/ascii/` 提供 `#[cfg(test)]` / `pub mod validate`）：

- `find_diagonal_lines(output: &str) -> Vec<DiagonalPosition>`：扫描 `/`, `\`, `╱`, `╲`，按行定位盒框边界字符（`│`, `┤`, `├`, `║`, `┃`, `|`），自动跳过落在节点框内部的斜线（例如 `feature/auth`、`v1.0/rc1`）。
- `assert_no_diagonals(output: &str, context: &str)`：在 `tests/ascii_test.rs` 中对 Flowchart、State、Sequence、Class、ER、XY Chart 的标准样例全部加上断言，防止未来升级 Merman 或改动渲染器引入斜线退化。

---

## 4. 跨层同步清单

以下文件需随上述能力一并更新，防止契约漂移：

| 文件 | 需同步的内容 |
| --- | --- |
| [src/cache.rs](../src/cache.rs) | 缓存键哈希纳入 `color_mode`、`interactive`、`xychart_native`，避免不同模式的 SVG 命中同一缓存 |
| [src/bin/nsh-mermaid-cli/protocol.rs](../src/bin/nsh-mermaid-cli/protocol.rs) | `RenderRequestJson` 新增可选字段 `interactive`、`cssVars`、`shikiTheme`（对象或字符串），保持对 0.3/0.4 旧请求 100% 向后兼容 |
| [src/component.rs](../src/component.rs) / [tsx/index.tsx](../tsx/index.tsx) | NSH 原生组件继续固定 `SvgColorMode::Resolved`（`resvg` 限制）；评估是否仅在 TSX 透传 `fromShikiTheme` 的增强匹配 |
| [tests/config_contract.rs](../tests/config_contract.rs) | 补齐新选项在 Rust API、CLI `render`、JSON Worker 之间的一致性断言 |
| [tests/resvg_compat_test.rs](../tests/resvg_compat_test.rs) | 新增原生 XY Chart（竖向、横向、柱线混合、中文标签、深浅主题、透明背景）通过 `resvg` 解析与非空像素光栅化的测试 |
| [docs/compatibility.md](../docs/compatibility.md) | 补充 XY Chart 竖向/横向/混合样例与终端渲染矩阵行 |

---

## 5. 分阶段实施路线

建议按 4 个独立可合并的 PR 推进，每个阶段都带完整测试与 `cargo clippy` / feature 矩阵验证：

### Phase 1：终端自动配色 + Shiki JSON 直读 + 正交校验（预计 0.5 天）

1. 实现 `ColorMode::Auto`、`detect_color_mode()`、`AsciiTheme.accent`。
2. 实现 `normalize_hex` Alpha 混色支持与 `from_shiki_theme_json()`。
3. CLI 补齐 `--color auto|html`、`--bg`、`--fg`、`--shiki-theme`。
4. 落地 `validate` 斜线检测并加入 `tests/ascii_test.rs`。
5. 验收：`cargo test --all-features`、`cargo test --no-default-features --features fast,cli` 全绿。

### Phase 2：XY Chart 同色系色板 + 原生 SVG 渲染管线（预计 1.5 天）

1. 在 `src/theme/color.rs` 实现 `monochromatic_series_hexes()`。
2. 实现 `src/xychart/{types,parser,layout,svg}.rs`（竖向/横向、柱/线/混合、点阵网格、平滑曲线、图例、CJK 宽度估算、Merman 自动回退）。
3. 接入 `src/engine.rs` 与 `src/cache.rs`。
4. 在 `tests/resvg_compat_test.rs` 与 `tests/png_test.rs` 验证竖向/横向/多系列/中文/透明背景的 SVG 与 PNG 输出，并生成对比图人工目检。

### Phase 3：XY Chart 终端渲染器（预计 1 天）

1. 扩展 `src/ascii/canvas.rs` 支持每格 hex 覆写（`HexCanvas`）与 `AsciiTheme.accent`。
2. 实现 `src/xychart/ascii.rs`（竖向/横向、Unicode `█` + `╭╮╰╯` 阶梯线、ASCII 降级、多系列 ANSI/HTML 着色）。
3. 接入 `src/ascii/mod.rs` 并补全 `tests/ascii_test.rs`（含斜线门禁与宽字符对齐测试）。

### Phase 4：CSS 变量动态换肤 + 交互 Tooltip + 协议与文档收尾（预计 1 天）

1. 新增 `SvgColorMode::CssVars`、`src/svg/css_vars.rs` 后处理及 `png.rs` 护栏报错。
2. 补齐 `xychart/svg.rs` 的 `interactive = true` 纯 CSS `:hover` 单列/多列 Tooltip。
3. 同步 `protocol.rs`、`args.rs`、`tests/config_contract.rs`、`README.md` / `README.en.md`、`CHANGELOG.md`。
4. 跑完整 CI 矩阵（6 组 feature 组合 + `fmt` + `clippy` + `doc` test）。

---

## 6. 风险与应对

| 风险 | 影响 | 应对措施 |
| --- | --- | --- |
| XY Chart 源码含非标准或 Mermaid 后续新增语法 | 原生解析器漏解析导致报错 | 遇到不识别指令或自定义 `xyChart` init 配置时自动 `FallbackToMerman` |
| `CssVars` 模式被误用于 PNG 导出或 NSH `<Image>` | `resvg` 忽略 `var()` / `color-mix()` 导致丢色 | 默认仍为 `Resolved`；CLI 与 `to_png_with()` 对 `CssVars` 显式报错；NSH 组件不暴露 `CssVars` |
| VS Code 主题 JSON 存在注释（JSONC）或尾逗号 | 标准 `serde_json` 解析失败 | 在 `from_shiki_theme_json()` 前做轻量 JSONC 去注释与去尾逗号预处理，避免引入重依赖 |
| XY Chart 终端多系列折线交叉导致字符冲突 | 拐角字符断裂或颜色覆盖 | 严格按 `beautiful-mermaid/src/ascii/xychart.ts` 的后绘制优先与拐角合并顺序实现，并用样例快照锁死 |
