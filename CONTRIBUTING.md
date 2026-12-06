# 参与开发

## 构建与测试

```bash
cargo build --release          # 零依赖，约 30 秒
cargo test  --release          # 56 项单元测试
bash scripts/selfcheck.sh      # 9 组自证，不需要 KiCad
bash scripts/verify.sh         # 与 KiCad 官方引擎逐项对账，需要 kicad-cli 8
```

前三项在任何机器上都该通过。`verify.sh` 故意依赖 KiCad：它是裁判，被测对象自己给自己打分没有意义。

## 三条硬约束

**1. 不引入依赖。** `Cargo.toml` 里只有 `serde_json`。S-expression 解析、Gerber 写出、单线字体、栅格填充全是自己写的。加一个 crate 之前先想清楚能不能 60 行写完——这个项目的卖点之一是 `ldd` 只列出 libc/libm。

**2. 输出必须确定。** 同样的输入必须产出字节相同的文件。这意味着：

- 不用 `HashMap` 的迭代顺序，要用 `BTreeMap` 或先排序；
- 不写时间戳，Gerber 里的是固定值 `2026-01-01T00:00:00+00:00`；
- 不引入随机数、不做并发归约、不用 `f64::to_string` 直接输出（走 `fmt_num`，统一位数）；
- UUID 由内容哈希生成，不是随机的。

`selfcheck.sh` 的第 3 项会把 32 器件板构建两次比 sha256，破坏这条会立刻红。

**3. 几何改动要有对账。** 动了封装系数、铺铜参数、Gerber 写法，跑 `verify.sh`，看逐对象比较是否还 match。铺铜的 `SIMPLIFY`、`MARGIN` 两个常量和热焊盘辐条宽度互相咬合（`SIMPLIFY < MARGIN` 且 `SIMPLIFY < 辐条半宽`），单改一个会把辐条削断——试过 0.15 就断。

## 代码分层

```
src/sexpr.rs        L0  S-expression 读写
src/model.rs        L1  网表模型 + 布局
src/footprint.rs    L1  封装参数合成
src/board.rs        L1  .kicad_pcb 写出 / 回读
src/zone.rs         L2  铺铜轮廓、热焊盘
src/fill.rs         L2  栅格填充、边界追踪、RDP 简化
src/outline.rs      L2  板框、圆角
src/silk_font.rs    L2  单线笔画字体
src/schematic.rs    L3  .kicad_sch 生成、符号库
src/drc.rs          L3  规则引擎
src/gerber.rs       L3  Gerber / Excellon
src/manufacturing.rs L3 BOM / 坐标文件
src/dsn.rs / ses.rs L3  Specctra 导出 / 回读
src/lib_export.rs   L3  .kicad_mod + fp-lib-table
src/viz.rs          L3  SVG 预览
src/mcp.rs          L4  MCP stdio
src/main.rs         CLI 分发
```

改哪一层，先看那一层顶部的 `//!` 注释——踩过的坑都记在那里。

## 提交信息

中文，一句话说清"改了什么/为什么"，正文给数字。例：

```
fix(fill): 简化容差 0.15 会把热焊盘辐条削断

node 板的 C1 pad2 报 starved_thermal。0.14 通过，0.15 断。
```

## 不要做的事

- 不要给 `.kicad_pcb` 加 GUI 或交互式编辑。
- 不要试图内置自动布线器。
- 不要在 README 里写"已验证"而不说在哪个版本上验的。
- 不要为了通过 DRC 而放宽规则——规则是产品，不是障碍。