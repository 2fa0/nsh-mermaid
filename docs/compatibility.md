# 兼容性清单 · Compatibility matrix

从官方 Mermaid 迁过来时，最想知道的是"我用的语法这里支持吗"。这份表把每个结论都挂到一个可运行的样例上，样例在 [`tests/compatibility_test.rs`](../tests/compatibility_test.rs)，改表的同时改代码。

Every row below points at a runnable sample in `tests/compatibility_test.rs`; changing a row means changing that file too.

## 怎么看

结论分三层，表格里分开标注，不混在一起：

| 层次 | 含义 | 谁来保证 |
| --- | --- | --- |
| 类型识别 | `detect_diagram_type` 认出了预期类型 | 测试断言 |
| 渲染成功 | 产出非空 SVG、有可测尺寸 | 测试断言 |
| 人工视觉对照 | 和官方 Mermaid 的同图逐项比对 | 人工，见下表"已对照" |

"终端"一列只看 ASCII / Unicode 渲染器：`✅` 表示测试断言它能出图，`—` 表示渲染器明确拒绝，不假装支持。

## 矩阵

生成方式：`cargo test --test compatibility_test -- --ignored --nocapture`，改样例后重新跑一遍再贴。

| 图表类型 | 语法点 | 样例 | SVG | 终端 | 已对照 | 已知差异 |
| --- | --- | --- | --- | --- | --- | --- |
| Flowchart | 方向、节点形状、带标签连线 | `flowchart-basic` | ✅ | ✅ | 是 | 无 |
| Flowchart | 嵌套子图与跨子图连线 | `flowchart-subgraph` | ✅ | ✅ | 是 | 无 |
| Flowchart | `classDef` / `class` / `linkStyle` 手写样式 | `flowchart-classdef` | ✅ | ✅ | 否 | 终端不体现手写样式 |
| Flowchart | 长中文标签与中文边标签 | `flowchart-chinese` | ✅ | ✅ | 是 | 终端按字符宽度重新排版 |
| Flowchart | 标签内换行（`<br/>`） | `flowchart-linebreak` | ✅ | ✅ | 否 | 换行保留为多行文本，不保证逐行基线一致 |
| Sequence | 参与者别名、消息、`loop` / `alt` 片段 | `sequence-basic` | ✅ | ✅ | 是 | 无 |
| Sequence | `Note over` 与自消息 | `sequence-note` | ✅ | ✅ | 否 | 无 |
| Class | 成员、方法、关系与泛型 | `class-basic` | ✅ | ✅ | 是 | 无 |
| State | 初始状态、带标签迁移、复合状态 | `state-basic` | ✅ | ✅ | 是 | 无 |
| State | `choice` 与 `note` | `state-choice` | ✅ | ✅ | 否 | 无 |
| Er | 关系基数与实体属性 | `er-basic` | ✅ | ✅ | 是 | 无 |
| QuadrantChart | 象限图 | `quadrant-chart` | ✅ | — | 否 | 终端渲染器不支持该类型，SVG 正常 |

"已对照 = 否"不是没验证，而是只做到了自动断言（类型识别 + 出图），还没和官方 Mermaid 逐格比对。对照时固定官方 Mermaid 版本、字体和主题，否则排版差异说明不了任何问题。

## PNG 与字体

`png` feature 用 resvg 栅格化最终 SVG，所以预览是什么样，PNG 就是什么样。中文标签依赖系统字体：macOS 上实测 `开始 / 结束 / 完成` 正常出字形（无方框、无裁切），Linux 和 Windows 没有在干净环境里验证过，跨平台逐像素一致不做承诺。

## 依赖写法

NSH 应用（需要原生组件和 `theme="auto"` 跟随深浅色）：

```toml
[dependencies]
nsh-mermaid = "0.3"
```

纯 Rust 无头调用（不需要 NSH 运行时；要 PNG 再加 `png`）：

```toml
[dependencies]
nsh-mermaid = { version = "0.3", default-features = false, features = ["fast", "png"] }
```

两段分开写是有意的：同一份 `[dependencies]` 里放两行 `nsh-mermaid` 会重复键，复制过来直接编译失败。

## 发现差异怎么办

留最小复现：一段能跑的最短源码 + 期望画面 + 实际画面，在 [`tests/compatibility_test.rs`](../tests/compatibility_test.rs) 里加一行样例和对应的断言。修不了就先在"已知差异"里写清楚，别让它只存在于某个 issue 的评论里。
