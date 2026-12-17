# T0 性能与分配基线说明

本文件记录 `nsh-mermaid` 渲染重构前的可复现性能基线与测量方法，对应 `examples/bench_baseline.rs`。

## 基线环境

- **基线提交**：`5beb158`（含工作区既有 33 个未提交修改文件，作为重构起点保留）
- **Rust 工具链**：`rustc 1.100.1 (20ddd0171 2026-11-25)` / `cargo 1.102.0`
- **平台**：macOS ARM64（Darwin 27.2.0）
- **构建参数**：`cargo build --release --locked --no-default-features --features fast,png --example bench_baseline`
- **固定参数**：主题 `TokyoNight`、字体 `"Inter, sans-serif"`、默认预算 `RenderLimits::default()`、预热 2 次、计时重复 7 次取中位数
- **重分配统计口径**：
  - `gross_bytes`：`alloc + alloc_zeroed + realloc(new_size)`
  - `net_growth_bytes`：`alloc + alloc_zeroed + realloc(new_size.saturating_sub(old_size))`
  - 计时模式（`--mode time`）关闭分配计数器，与分配计数模式（`--mode alloc`）分开运行；峰值 RSS 每个场景独立进程测量。

## 复跑命令

```sh
# 1. 构建 release 测量程序
cargo build --release --locked --no-default-features --features fast,png --example bench_baseline

# 2. 计时（可选 --dump-dir 导出基线输出用于逐字节回归对比）
./target/release/examples/bench_baseline --mode time --dump-dir /tmp/nsh-mermaid-golden

# 3. 分配计数（稳态，计数前先预热 1 次以隔离 OnceLock 初始化）
./target/release/examples/bench_baseline --mode alloc

# 4. 独立进程峰值 RSS（macOS；Linux 可改用 /usr/bin/time -v）
for sc in flow200_resolved_uncached flow200_css_vars_uncached ascii_blank_canvas ascii_cjk_color png_first_init; do
  /usr/bin/time -l ./target/release/examples/bench_baseline --mode rss --scenario "$sc" 2>&1 \
    | awk -v sc="$sc" '/maximum resident set size/ {print sc "\tmax_rss_bytes=" $1}'
done

# 5. 优化后与基线输出逐字节对比
./target/release/examples/bench_baseline --mode time --dump-dir /tmp/nsh-mermaid-after
diff -ru /tmp/nsh-mermaid-golden /tmp/nsh-mermaid-after
```

## 首轮基线数据（T0）

| 场景 | 输出字节 | 中位耗时 (µs) | 分配次数 (alloc/realloc) | 累计分配 gross (B) | 净增长 net (B) | 独立进程峰值 RSS (B) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `flow2_resolved_uncached` | 13,046 | 5,055 | 16,830 / 1,004 | 1,586,278 | 1,442,770 | — |
| `flow2_css_vars_uncached` | 14,216 | 4,119 | 17,067 / 1,156 | 1,745,343 | 1,554,690 | — |
| `flow200_resolved_uncached` | 465,098 | 102,063 | 117,720 / 15,464 | 23,139,151 | 18,167,852 | 16,416,768 |
| `flow200_css_vars_uncached` | 468,248 | 105,161 | 123,699 / 19,378 | 28,295,286 | 21,804,868 | 17,334,272 |
| `flow200_hit_shared` | 465,098 | 68 | 0 / 0 | 0 | 0 | — |
| `flow200_hit_owned` | 465,098 | 88 | 2 / 0 | 1,085,256 | 1,085,256 | — |
| `flow200_uri_encode` | 620,158 | 1,314 | 1 / 0 | 620,158 | 620,158 | — |
| `flow200_css_vars_pass` | 468,248 | 2,719 | 5,788 / 3,922 | 5,136,386 | 3,617,169 | — |
| `flow200_style_pass` | 472,695 | 260 | 605 / 4 | 1,927,295 | 1,461,881 | — |
| `flow200_resize_only` | 71,728 | 0 | 0 / 0 | 0 | 0 | — |
| `xychart_native_uncached` | 59,420 | 422 | 5,077 / 105 | 438,556 | 408,152 | — |
| `oversized_source` | 82 | 0 | 3 / 1 | 318 | 276 | — |
| `syntax_error` | 119 | 1,279 | 12,711 / 172 | 999,599 | 952,864 | — |
| `ascii_blank_canvas` (1000×1000) | 0 | 10,964 | 4,005 / 0 | 53,120,000 | 53,120,000 | 62,488,576 |
| `ascii_cjk_color` (160×60) | 23,879 | 902 | 5,766 / 660 | 800,279 | 770,999 | 5,570,560 |
| `ascii_flowchart` | 669 | 304 | 1,327 / 32 | 170,492 | 155,041 | — |
| `png_first_init` (冷启动字体库) | 2,108 | 520,470 | 10,755 / 5,296 | 2,851,775 | 2,534,356 | 14,974,976 |
| `png_export_steady` (1x) | 2,108 | 3,270 | 1,035 / 173 | 1,880,575 | 1,797,477 | — |
