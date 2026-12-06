# 设计笔记

README 里放结论，这里放推导、失败记录和"为什么不能那样写"。每条都是当时拿真实输出撞出来的，不是推演。

## 封装校准：六个系数怎么来的

基准是 `kicad-footprints` 8.0.9（211MB，按 IPC-7351B 制作），逐脚比对位置与尺寸。

| 封装 | 焊盘数 | 最大偏差 |
|---|---|---|
| 0402 (`R_0402_1005Metric`) | 2 | 0.000 mm |
| 0603 (`R_0603_1608Metric`) | 2 | 0.000 mm |
| 0805 (`R_0805_2012Metric`) | 2 | 0.000 mm |
| 1206 (`R_1206_3216Metric`) | 2 | 0.000 mm |
| SOIC-8 (`SOIC-8_3.9x4.9mm_P1.27mm`) | 8 | 0.000 mm |
| LQFP-32 (`LQFP-32_7x7mm_P0.8mm`) | 32 | 0.000 mm |

反推出来的规律：

- **片式阻容**：`gap + pad_w = 官方中心距`，四个尺寸直接取官方值。
- **翼形引脚（SOIC）**：焊盘内边缘 = 本体边 − 0.45mm，外边缘 = 引脚末端 + 0.45mm，宽 = 引脚宽 + 0.2mm。
- **四边引脚（QFP）**：焊盘内边缘 = 本体边 − 0.075mm，长 ≈ 0.9 + 0.75 × 间距，宽 = 引脚宽 + 0.2mm。

系数表：`SOIC_HEEL=0.45` `SOIC_TOE=0.45` `QFP_HEEL=0.075` `SIDE=0.10`。

校准过程中抓到一个**引脚朝向**问题：1 脚原本放在左下，官方在左上（KiCad 的 Y 轴向下）。这个错误不会让 DRC 报错，但会让器件焊反。

## 焊盘宽度必须让位给 pitch

焊盘宽度算的是 `lead_w + 2×side`，但侧向余量要让位给 pitch：

```rust
pad_wid = (lead_w + SIDE * 2.0).min(pitch - 0.2)
```

不这么做，0.5mm pitch 的 QFP-48 算出来 0.5mm（等于 pitch，相邻焊盘首尾相接），1.27mm pitch 的 SOIC-8 算出来 0.6mm（两边只剩 0.15mm 的网，多数板厂做不出来）。

KiCad 对这块板报了 17 条 `shorting_items` 和 44 条 `solder_mask_bridge`，而 pcbk 自己的 DRC 一条没报——因为它跳过同一封装内部的间距（封装几何由封装负责）。**那次是官方引擎抓到了我们自己看不到的短路。**

结论：封装内部的间距不能省，靠外部 DRC 兜不住。

## 铺铜：为什么是栅格布尔

精确的多边形裁切要对着圆角焊盘和任意角度走线做一遍 clipper，那是另一类数值失败（自交、退化边、浮点误差累积）。栅格笨，但不会算出不合法的形状。

参数：`CELL=0.2mm`，格子判定取格心，`MARGIN=0.26mm` 保证格子的角也不侵入间隙，`SIMPLIFY=0.14mm`。

顺序：铺满 → 挖掉外来铜（焊盘按 clearance、走线按半宽+clearance）→ 清掉一格宽的细条 → 打辐条 → 从 GND 焊盘泛滥，删掉泛滥不到的 → 给封闭孔洞开一条一格宽的走廊 → 再删一次泛滥不到的 → 沿边界追踪成环 → 每个环过一遍 Douglas-Peucker。

三个理由都是撞出来的：

1. **KiCad 的 `isolated_copper` 是逐个 `filled_polygon` 判的**，不是先并集再判。最早写成 846 个矩形，几何上连成一片，KiCad 报 199 个"孤立铜"——它不认共享边。
2. **孔必须自己切开**。一个焊盘在铜皮中间，周围那圈间隙是闭合孔，单个环描述不了带孔区域；KiCad 落盘时是"切割"过的，这里用一格宽的走廊代替零宽切缝。
3. **一格宽的铜会被判 `copper_sliver`**（`min_thickness` 是 0.25mm），所以铺完要先清细条再打辐条——顺序反了会把辐条削瘦，DRC 变成 `starved_thermal`。

### 简化容差 0.14 是实测上限

栅格布尔的边界天生是 0.2mm 直角阶梯，斜的隔离带看起来是楼梯。Douglas-Peucker 容差：

| 容差 | 结果 |
|---|---|
| 0.24 | 观感光滑，斜边台阶消失 |
| 0.17 | 与 0.24 接近 |
| 0.15 | 某个焊盘的辐条被简化成孤岛，KiCad 报 `starved_thermal` |
| **0.14** | 吃掉半个格子台阶，又不碰辐条半宽（0.2mm），采用 |
| 0.12 | 斜边仍有轻微台阶 |

约束是 `SIMPLIFY < MARGIN` 且 `SIMPLIFY < 辐条半宽`。

### 负片顺序：焊盘最后画

Gerber 负片 flash 会擦掉它下面的一切。第一版先画焊盘再挖孔，结果每个焊盘被自己的 clearance 环整个吃掉——铜皮正确、孔正确、焊盘没了，而任何 DRC 都不会报。

正确顺序：铺铜 region → `%LPC*%` 挖孔/孤岛 → 辐条 → **走线** → 焊盘 flash。走线排在挖孔之后（否则被负片擦掉），排在焊盘之前（否则线头露在焊盘边上）。

## 丝印为什么用笔画字体

不做 TrueType 轮廓填充：填充字形在 Gerber 里需要 `G36/G37` 区域，带内孔的字（A、O、R）还得再切一层 `LPC` 负片，一条路径出错就是整层报废。

丝印只需要"看得见"，所以用 36 个字符的常量表（`src/silk_font.rs`），零依赖、逐笔可查。字高 1.0mm、笔画 0.15mm，位于焊盘 bbox 上方 1.45mm。

代价：丝印层对象数与官方导出器不同（108 vs 147），字体不同笔画数天然不等，这一层不做逐对象对账，只保证官方 DRC 的 `silk_over_copper` 为 0。

## 原理图：五条不能碰的约束

- 引脚端点必须落在 **1.27mm 网格**上。行内均布不做量化就会全掉网格，ERC 报 `endpoint_off_grid`，某些编辑器遇到这种引脚是静默不连接的——不报错，但网表里直接少一个脚。
- 符号坐标 y 向上、图纸 y 向下，引脚绝对坐标是 `Y − pin_y`。弄反整个符号上下镜像，ERC 一条都不报。
- KiCad 8.0.9 不认识 `(embedded_fonts no)`，会 `Failed to load schematic file`。
- 引脚间距 2.54mm 打出来 label 挤成一团，用 5.08；左侧引脚的 label 要右对齐，否则文字压住引脚号。
- `kicad-cli sch export svg` 出的中文标题在无中文字体的环境里显示成方块，这是渲染环境缺字体，不是文件的问题，GUI 打开正常。

## 跨页为什么必须是 global label

local label 只连同一张图。跨页还用 local label，两个半张图就永远接不上，而 DRC 一条都不报。

验证只有一条：`kicad-cli sch export netlist` 从顶层读，导出的网表必须和输入一个不差。`scripts/compare_netlists.py` 只比 ≥2 引脚的网，并剥掉 KiCad 自动加的 `/` 根前缀。做过负面测试确认它不会永远通过——改坏一个 label 后正确报 `MISMATCH 1 net(s) differ  SWDIO: missing=['J1.3','U1.2']`。

## 布局：试过二维装箱，数据不支持

原方案是行式布局（按位号排序后折行）。试过 bottom-left skyline 装箱 + HPWL 扫参（50%–100% 板宽取 6 个 alpha），四个样例 DRC 全 PASS，但布线结果更差：

| 布局 | tracks | vias | 未连 | DRC |
|---|---|---|---|---|
| 行式（现在） | 408 | 12 | 0 | 0 |
| skyline + HPWL | 402 | 28 | 2 | 26 |
| 行式 + 高度排序 | 400 | 12 | 0 | 5 |

skyline 把 32 器件压成 42×11mm 一团塞在 100×75 板中央：面积省了，线长了。高度排序省行高，但换来 3 条 `starved_thermal` 和 2 条 `isolated_copper`。

两种都比原方案差，已回退。

## 布线器为什么不自己写

KiCad 的推挤布线器调了十几年，从零写一个只能更差。链路是 DSN 出去、freerouting 无界面跑、SES 回来。

两个坑：

- **DSN 里不能带铺铜**。zone 导出成 plane，布线器不碰 plane，GND 就整片不布，板子回来 63 个焊盘全悬空。
- **freerouting 1.9 的入口是 GUI 类**，`-Djava.awt.headless=true` 会崩在 `getScreenSize`。要真 Xvfb，而且要装 `openjdk-17-jre`（不是 `-headless`，那个包缺 `libawt_xawt.so`）。

## 敌意输入：五个静默失败

一轮针对非法输入的测试找出五处"不该静默"的地方，全部改成解析期报错：

| 输入 | 原来的行为 |
|---|---|
| 板尺寸非正 / 超限 | 算出负数几何，写出畸形板 |
| 空 `net` 行 | 静默跳过 |
| `pour` 指向不存在的网络 | 静默忽略 |
| `--pages abc` | 静默退化成单页 |

另外 `board 3000 3000` + `pour` 实测被 OOM killer 打死，因此加了 `MAX_BOARD_MM = 1200.0` 上限。

## 格式层面的坑

- `kicad-cli pcb export svg -o <dir>` 必须给完整文件名，给目录会失败。
- `kicad-cli pcb export` 没有 dsn 子命令，DSN 只能自己写。
- `pcbnew` 只在系统 python 3.10 里可用，3.12 装不上。
- `verify.sh` 一开始用 `--install` 往 `~/.config` 写库表。做了对照实验后才发现没必要：`.kicad_pcb` 内嵌 `(footprint ...)` 全文、`.kicad_sch` 内嵌 `lib_symbols`，把 `fp-lib-table` / `sym-lib-table` 整个移走重跑，`kicad-cli` 的 DRC/ERC 输出一字不差。库只对 GUI 有用。