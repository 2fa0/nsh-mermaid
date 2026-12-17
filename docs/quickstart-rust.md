# 用 Rust 生成第一张 Mermaid 流程图

准备好 Rust 1.97+ 和 Cargo，首次构建需要联网下载依赖。`rust-version` 是整包级声明，Cargo 不能按 feature 降级：只开无头引擎时依赖的最低版本是 1.95，但构建仍按 1.97 检查。下面固定使用 `0.7.0` 标签，不需要 NSH、Node.js 或浏览器参与渲染。想跟 `main` 上还没发布的改动，见文末「用 main 上的开发版」。

## 1. 创建项目

```sh
cargo new mermaid-demo
cd mermaid-demo
```

把下面一行加到 `Cargo.toml` 已有的 `[dependencies]` 下。已有同名依赖时，替换那一行。

```toml
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.7.0", default-features = false, features = ["fast"] }
```

## 2. 替换 src/main.rs

```rust
use nsh_mermaid::{RenderOptions, render_mermaid};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = "flowchart LR\nA[输入] --> B[渲染] --> C[完成]";
    let diagram = render_mermaid(source, &RenderOptions::default())?;
    std::fs::write("diagram.svg", diagram.svg)?;
    println!("Saved diagram.svg");
    Ok(())
}
```

## 3. 运行并查看

```sh
cargo run
```

终端出现 `Saved diagram.svg` 后，在项目根目录打开 `diagram.svg`，可以看到从左到右的「输入 → 渲染 → 完成」。再次运行会覆盖当前目录的同名文件（库本身不写文件，路径和覆盖策略由你决定）。

要画自己的图，把 `source` 换成 Mermaid 源码。若已有 `diagram.mmd`，把读取和渲染两行改为以下内容。

```rust
let source = std::fs::read_to_string("diagram.mmd")?;
let diagram = render_mermaid(&source, &RenderOptions::default())?;
```

## 4. 换成别的主题

```rust
use nsh_mermaid::{MermaidTheme, RenderOptions};

let options = RenderOptions::with_theme(MermaidTheme::TokyoNight).transparent(true);
let diagram = render_mermaid(source, &options)?;
```

`transparent(true)` 去掉不透明底色，适合贴在自己的深色卡片上；可用主题名见 README 的「内置主题」，拼错名会被 `diagnose()` 指出来。

## 5. 导出 PNG（需要 `png` feature）

`to_png` 从 `0.4.0` 起提供，要显式打开 `png` feature：

```toml
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", tag = "0.7.0", default-features = false, features = ["fast", "png"] }
```

```rust
let png = diagram.to_png(2.0)?;          // 2 倍分辨率，16 MP 上限
std::fs::write("diagram.png", png)?;
```

PNG 是把同一份 SVG 光栅化，所以主题、透明背景和留白与预览一致。字体来自系统：容器里没有中文字体时用 `PngOptions::with_font_files(["/path/NotoSansCJKsc-Regular.otf"])` 补，再用 `diagram.missing_font_families(&options)` 确认是否有整条字体栈没命中。

## 6. 在终端看图

`render_mermaid_ascii` 不需要额外 feature：

```rust
use nsh_mermaid::{AsciiRenderOptions, render_mermaid_ascii};

let text = render_mermaid_ascii(source, &AsciiRenderOptions::default())?;
println!("{text}");
```

`AsciiRenderOptions::default()` 是 Unicode 线框；`.use_ascii(true)` 换成纯 ASCII，`.color_mode(ColorMode::TrueColor)` 加颜色，`.color_mode(ColorMode::Auto)` 交给终端自己判断（重定向到文件时保持纯文本）。终端渲染器支持流程图、状态图、时序图、类图、ER 图、饼图、甘特图、思维导图和 XY 图，其它类型会直接报错而不是画半张。

## 7. 不想装 Rust 依赖时

`render` 子命令和 `--help` 从 `0.4.0` 起提供。发布包里带一个零依赖的命令行工具，stdin 进、文件出：

```sh
nsh-mermaid-cli render diagram.mmd -o diagram.svg
nsh-mermaid-cli render diagram.mmd -o diagram.png --scale 2
nsh-mermaid-cli render diagram.mmd --format unicode
```

下载地址和按平台解压的命令见 README 的「下载命令行工具」。

## 用 `main` 上的开发版

想试用 `main` 上尚未打标签的改动时，把依赖换成：

```toml
nsh-mermaid = { git = "https://github.com/2fa0/nsh-mermaid", branch = "main", default-features = false, features = ["fast", "png"] }
```

使用开发版时，把第 2 步中的 `diagram.svg` 字段访问改为 `diagram.svg()`。宽高通过 `width()`、`height()` 读取，按需调用 `to_data_uri()` 生成 URI。

终端渲染默认接受去除首尾空白后不超过 128 KiB 的源码，协作式超时为 2 秒。流程图默认最多 1,000 条边。大图可用 `AsciiRenderOptions::default().limits(RenderBudget::Confirmed.limits())`。需要取消时，调用 `render_mermaid_ascii_controlled(source, &options, &control)`，并在 `OperationControl` 上设置截止时间。传入的 control 会接管超时设置。三项终端间距各自最多为 64 个字符单元。

`main` 上的接口不保证向后兼容。各版本的破坏性升级与迁移写法（含 `0.6.0` 的 `RenderError` 新变体与 `MermaidViewProps` 字段增长）见 [CHANGELOG.md](../CHANGELOG.md)。

## XY 图、主题 JSON 与浏览器换肤（0.4.0 起）

```rust
use nsh_mermaid::{
    DiagramColors, MermaidTheme, RenderOptions, SvgColorMode, from_shiki_theme_json,
};

// 这一块可以单独复制：所有名字都在上面的 `use` 里，读取主题文件用的是 `Box<dyn Error>`。
fn xy_and_themes() -> Result<(), Box<dyn std::error::Error>> {
    // XY 图默认走原生渲染器：点阵网格、圆角柱、平滑曲线、同色系多系列色板。
    let chart = RenderOptions::with_theme(MermaidTheme::TokyoNight)
        .interactive(true)          // 纯 CSS 悬停气泡
        .xychart_native(true);      // 需要和 Mermaid v12 逐像素比对时改为 false

    // 直接读 VS Code / Shiki 主题文件（JSONC 注释、尾逗号、8 位 Alpha 色都能处理）。
    let colors: DiagramColors = from_shiki_theme_json(&std::fs::read_to_string("theme.json")?)?;
    let themed = RenderOptions::default().colors(colors);

    // 浏览器端换肤：输出 var(--bg) 与 color-mix()，改根节点变量即可，无需重新渲染。
    let web = RenderOptions::with_theme(MermaidTheme::TokyoNight)
        .color_mode(SvgColorMode::CssVars);

    // PNG 只能栅格化 SvgColorMode::Resolved 的产物；CssVars 会返回 PngError::CssVariables。
    let _ = (chart, themed, web);
    Ok(())
}
```

## 遇到问题

- **duplicate key**　检查 `[dependencies]` 下是否同时写了两条 `nsh-mermaid`。
- **找不到 `to_png`**　`png` feature 没开，或依赖写成了 `default-features = false` 却没带 `png`。
- **中文显示为方框**　先确认 SVG 文本中包含中文，再检查查看器 / 光栅化器可用的中文字体；PNG 用 `missing_font_families` 或 `--font-file`。
- **解析失败**　输入文件只放 Mermaid 源码，去掉 Markdown 的起止围栏和语言标记；需要行列号时用 `diagnose(source)`，它只在你写的原文能映射时才给位置。
