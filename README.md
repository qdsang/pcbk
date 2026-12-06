# pcbk

[![ci](https://github.com/qdsang/pcbk/actions/workflows/ci.yml/badge.svg)](https://github.com/qdsang/pcbk/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

无界面、确定性的 PCB 构建器。一条命令把声明式网表编译成 KiCad 板文件、可判定的 DRC 结论、七层 Gerber 和钻孔，外加一份能打开的原理图。

```
netlist.nl -> placed board -> .kicad_pcb -> DRC -> gerber + drill + bom + pos
                          \-> .kicad_sch (schematic + ERC)
```

## 为什么

EDA 的安装包是几百 MB 到几 GB 的量级，还要 license、还要 GUI。但 Agent 需要的从来不是界面，是"能不能造"的判定：

- 文件格式能不能被 KiCad 和板厂接受
- 焊盘间距、板边距、环宽、孔径是否满足工艺
- 同样输入是不是同样输出（能不能进 CI、能不能 diff）

pcbk 只做这三件事，把渲染、拖拽、布线器全部砍掉。**它不是 KiCad 的替代品，是 KiCad 前面的那道确定性门禁。**

## 实测（本机，release）

| 指标 | 数值 |
|---|---|
| 二进制体积 | 955 KB（977680 字节，无外部动态库） |
| MCP 工具 schema | 3097 字节 / 约 860 token，4 个工具 |
| 样板板构建 | 8 器件 / 26 焊盘 / 8 网络，8170 字节，3.6 ms |
| 端到端案例 | 32 器件 / 124 焊盘 / 26 网络，100×75 板，46175 字节，约 90 ms（含自算铺铜填充） |
| 确定性 | 同输入两次构建 sha256 完全一致（`94684616999c48be…`） |
| 单元测试 | 52 项全部通过 |
| 第三方解析 | kiutils 独立读取成功，网络连接 8/8 与网表一致 |
| 官方验证 | KiCad 8.0.9 `kicad-cli pcb drc`：**0 违规、0 未布线**（布线后） |
| 数值对账 | 0.1mm 间距用例：pcbk `0.100` / KiCad `0.1000`，对象与数值完全一致 |
| 封装校准 | 6 种封装（2–32 脚）对官方库最大偏差 **0.000 mm** |
| Gerber 对账 | 6 层 + 钻孔，逐对象坐标与孔径尺寸与官方导出器**完全一致** |

## 用法

只需要 Rust（1.70+），没有系统依赖，单个二进制。不想装 Rust 也行：[Releases](https://github.com/qdsang/pcbk/releases) 里有四个平台的预编译包（`linux-x86_64` / `macos-aarch64` / `macos-x86_64` / `windows-x86_64`）和合并后的 `SHA256SUMS`，解压即用、无需安装。自己编也一样，`cargo build --release` 三十秒。

![8 器件样板](docs/sample_board.png)

*40×30mm 的样板，8 个器件，2.5ms 出板——`examples/sample.nl` 原样。*

```bash
cargo build --release
./target/release/pcbk -V          # pcbk 0.1.0

# 构建 + 自检
./target/release/pcbk build examples/sample.nl -o out.kicad_pcb --drc

# 检查任意 KiCad 板文件（包括别人画的）
./target/release/pcbk drc out.kicad_pcb --clearance 0.15
./target/release/pcbk inspect out.kicad_pcb --json

# SVG 预览
./target/release/pcbk svg out.kicad_pcb -o out.svg --scale 10

# 制造文件（Gerber + Excellon）
./target/release/pcbk gerber out.kicad_pcb -o gerbers/

# 作为 MCP server 运行（stdio JSON-RPC）
./target/release/pcbk mcp

# 原理图（人看，KiCad 打开）+ 符号库
./target/release/pcbk sch  examples/demo.nl -o demo.kicad_sch
./target/release/pcbk sch  examples/demo.nl -o demo.kicad_sch --pages 4   # 分层图
./target/release/pcbk symlib examples/demo.nl -o out/sym --install

# 只打印工具定义
./target/release/pcbk mcp-schema
```

构建、DRC、Gerber、原理图、MCP 全部只靠这个二进制。KiCad 8 只在两类地方用到，都是**可选的核对环节**：跑 `scripts/verify.sh` 做官方的逐项对账，以及用编辑器打开生成的文件看。`scripts/route.sh` 还需要 Java 17 + freerouting + Xvfb（布线器是外部的，pcbk 只负责前后两端的格式）。

### 网表格式

```
board 40 30 1.6                    # 宽 高 [厚度]
part U1 STM32G071 soic:8:p1.27:w5.4:l0.5
part R1 10k 0603                   # 不写坐标 = 自动布局
part C1 100nF 0603 @ 24 9 90       # 显式坐标 + 旋转
net GND U1.4 C1.2 J1.2

# 以下只影响原理图，不影响板文件
title 温湿度记录仪 主控板
rev 1.0
company pcbk
date 2026-12-06
pin U1.1 PA0                        # 引脚名
```

板框可以带圆角，写 `board 40 30 1.6 r3`：

![圆角板框](docs/round_board_preview.png)

*`r3` 的四个角是真的圆弧（`gr_arc`），不是切角近似——官方 Gerber 的 `G75` 圆弧段逐条一致。*

### 封装语法

| 写法 | 含义 |
|---|---|
| `0402` `0603` `0805` `1206` | 片式阻容 |
| `soic:<脚数>:p<间距>:w<跨距>:l<引脚宽>` | 翼形引脚，如 `soic:8:p1.27:w5.4:l0.5` |
| `qfp:<脚数>:p<间距>:w<引脚宽>:bx<体宽>:by<体高>` | 四边引脚 |
| `hdr:<行>x<列>` | 2.54mm 通孔排针 |

封装是**算出来的**，不是查库。系数不再靠猜，而是从 KiCad 官方库反推出来的（见下一节）。

### 焊盘宽度按 pitch 收口

焊盘宽度算的是 `lead_w + 2×side`，但侧向余量必须让位给 pitch：

```rust
pad_wid = (lead_w + SIDE * 2.0).min(pitch - 0.2)
```

0.5 mm pitch 的 QFP-48、1.27 mm pitch 的 SOIC-8，按原式算出来是 0.5 mm 和 0.6 mm——前者正好等于 pitch，相邻焊盘首尾相接；后者两边只剩 0.15 mm 的网，多数板厂做不出来。KiCad 对这块板报了 17 条 `shorting_items` 和 44 条 `solder_mask_bridge`，而 pcbk 自己的 DRC 一条没报，因为它跳过同一封装内部的间距（封装几何由封装负责）。**那次是官方引擎抓到了我们自己看不到的短路。**

### 校准结果

用 `kicad-footprints` 8.0.9（211MB，按 IPC-7351B 制作）做基准，逐脚比对位置与尺寸：

| 封装 | 焊盘数 | 最大偏差 |
|---|---|---|
| 0402 (`R_0402_1005Metric`) | 2 | **0.000 mm** |
| 0603 (`R_0603_1608Metric`) | 2 | **0.000 mm** |
| 0805 (`R_0805_2012Metric`) | 2 | **0.000 mm** |
| 1206 (`R_1206_3216Metric`) | 2 | **0.000 mm** |
| SOIC-8 (`SOIC-8_3.9x4.9mm_P1.27mm`) | 8 | **0.000 mm** |
| LQFP-32 (`LQFP-32_7x7mm_P0.8mm`) | 32 | **0.000 mm** |

反推出来的规律：

- 片式阻容：`gap + pad_w = 官方中心距`，四个尺寸直接取官方值。
- 翼形引脚（SOIC）：焊盘内边缘 = 本体边 - 0.45mm，外边缘 = 引脚末端 + 0.45mm，宽 = 引脚宽 + 0.2mm。
- 四边引脚（QFP）：焊盘内边缘 = 本体边 - 0.075mm，长 ≈ 0.9 + 0.75 × 间距，宽 = 引脚宽 + 0.2mm。

校准过程中还抓到一个**引脚朝向**问题：1 脚原本被我放在左下，官方在左上（KiCad Y 轴向下）。这个错误不会让 DRC 报错，但会让器件焊反，已修正。

### 导出封装库

```bash
./target/release/pcbk lib examples/sample.nl -o out/
./target/release/pcbk lib a.nl b.nl c.nl -o out/   # 多个网表的并集
```

生成 `out/pcbk.pretty/*.kicad_mod` 和 `out/fp-lib-table`。

这里要说清一件事，因为很容易被当成必需步骤：**DRC 不需要这个库**。`.kicad_pcb` 把每个封装的全部几何内嵌在自己的 `(footprint ...)` 段里，实测在完全没有库表的环境下（`HOME` 指向空目录）跑 `kicad-cli pcb drc`，`lib_footprint_issues` 是 0。

导库的真实用途只有两个，都在 GUI 里：器件面板能浏览这些封装，以及"从库更新封装"这个菜单能用。`--install` 会往 `~/.config/kicad/8.0/fp-lib-table` 写一条绝对路径条目——这一步会改你的全局配置，脚本里不必跑。

## 制造文件导出

![Gerber 叠加预览](docs/gerber_preview.png)

*七层 Gerber 叠加渲染：焊盘、阻焊开窗、丝印、板框。*

```bash
./target/release/pcbk gerber out.kicad_pcb -o gerbers/
```

输出 7 个 Gerber 层 + 1 个 Excellon 钻孔：

| 文件 | 层 |
|---|---|
| `*-F_Cu.gtl` / `*-B_Cu.gbl` | 顶层 / 底层铜 |
| `*-F_Mask.gts` / `*-B_Mask.gbs` | 顶层 / 底层阻焊 |
| `*-F_Paste.gtp` | 顶层钢网 |
| `*-F_Silkscreen.gto` | 丝印（外框 + 位号笔画文字） |
| `*-Edge_Cuts.gm1` | 板框 |
| `*.drl` | 钻孔（Excellon，公制小数） |

与官方导出器逐层对账（同一块板，`gerbonara` 解析后比较每个对象的坐标）：

| 层 | pcbk | KiCad | 结论 |
|---|---|---|---|
| F.Cu | 26 | 26 | 坐标完全一致 |
| B.Cu | 6 | 6 | 一致 |
| F.Mask | 26 | 26 | 一致 |
| B.Mask | 6 | 6 | 一致 |
| F.Paste | 20 | 20 | 一致 |
| Edge.Cuts | 8 | 8 | 一致 |
| 钻孔 | 6 | 6 | 孔位与孔径一致 |

阻焊膨胀计入光圈尺寸后同样逐对象一致：pad 0.80 × 0.95 在 mask 层导出为 0.90 × 1.05，四边各外扩 0.05mm，`RoundRect` 圆角半径同步变为 0.225。板文件 `setup` 里写 `(pad_to_mask_clearance 0.05)`，与官方导出器口径对齐；`--mask-expand` 可覆盖，且同时作用于 `build`（写进 `setup`）和 `gerber`（写进光圈），两边不会走偏。实测 0.1mm 时官方与 pcbk 的 mask 层 bbox 仍逐位一致。

### 丝印文字

![丝印层](docs/silk_preview.png)

*丝印层，位号用 36 字符单线笔画字体，不压焊盘。*

位号用内置单线笔画字体（`src/silk_font.rs`）渲染，字高 1.0mm、笔画 0.15mm，位于焊盘 bbox 上方 1.45mm。

不做 TrueType 轮廓填充的原因：填充字形在 Gerber 里需要 `G36/G37` 区域，而带内孔的字（A、O、R）还得再切一层 `LPC` 负片，一条路径出错就是整层报废。丝印只需要"看得见"，笔画字体是 36 个字符的常量表，零依赖、确定性强、逐笔可查。

丝印层与官方导出器的对象数不同（108 vs 147）：字体不同，笔画数天然不等，这一层不做逐对象对账，只保证官方 DRC 的 `silk_over_copper` 为 0——也就是不压焊盘。这条检查已从 `verify.sh` 的忽略列表里去掉，现在是硬性通过项。

实现细节：4.6 定标、毫米、省略前导零；Gerber 的 Y 轴相对 KiCad 取反；圆角焊盘用与 KiCad 同参数顺序的 `RoundRect` 光圈宏；创建时间戳固定为 `2026-01-01T00:00:00+00:00`，保证重复导出字节一致。

**限制**：丝印不避让器件本体（只保证不压焊盘），位号密集时会与元件轮廓重叠。

## 铺铜

![铺铜](docs/node_copper.png)

*32 器件板顶层铜。深绿是挖空区域，闭合环是隔离焊盘，四段缺口是 GND 热焊盘。*

```
board 40 30 1.6 r3
pour GND top          # top / bottom / both
```

一块七器件的样例板，24 个焊盘、7 个在 GND 上。导出后铜皮为 **1 个 region + 24 个挖空 + 14 条热焊盘辐条**：每个焊盘都按间隙挖掉（GND 焊盘也挖，那圈缝就是热焊盘的间隙），GND 焊盘再用 4 条辐条接回铜皮。

![铺铜局部：闭合环是普通焊盘，四段缺口是 GND 热焊盘辐条](docs/pour_preview.png)

金色是铜，深绿是挖掉的部分。左边三个 0603 的两只焊盘正好是对照：闭合的一圈是普通焊盘（完全隔离），被切成四段的是 GND 焊盘（四段缺口就是四条辐条接回铜皮）。右侧通孔里中间那只也是热焊盘。

实现走的是 Gerber 负片，顺序是**铺铜 → 挖孔（含孤岛）→ 走辐条 → 重画焊盘**：

- `G36/G37` 画一整块内缩轮廓（板框内缩 0.5mm，圆角同步减半径）
- `%LPC*%` 把每个焊盘按间隙挖掉：非 GND 用 0.3mm，GND 用 0.3mm 的热间隙
- 孤岛在这里一并挖掉
- `%LPD*%` 画回 GND 焊盘的 4 条辐条（宽 0.4mm，伸出间隙 0.3mm）
- 最后重画全部焊盘

**这里踩过一个会直接废板的坑**：负片 flash 会擦掉它下面的一切，包括已经画好的焊盘。第一版先画焊盘再挖孔，结果每个焊盘被自己的 clearance 环整个吃掉——铜皮正确、孔正确、焊盘没了，而任何 DRC 都不会报。

### 填充是 pcbk 自己算的

铜最终要写进 `.kicad_pcb` 的 `filled_polygon`，一开始这一步留给了 KiCad（打开板子按 `B`）。这意味着链路末端仍然要装 KiCad 的 python 模块，和"免安装"直接冲突，所以改成了自己算。

做法是 0.2mm 栅格上的布尔，不是精确的多边形裁切：精确布尔要对着圆角焊盘和任意角度的走线做一遍 clipper，那是另一类数值失败；栅格笨，但不会算出不合法的形状。格子判定在格心，多留 0.26mm 余量，保证格子的角也不会侵入间隙。

顺序：铺满 → 挖掉外来铜（焊盘按 clearance、走线按半宽+clearance）→ 清掉一格宽的细条 → 打辐条 → 从 GND 焊盘泛滥，删掉泛滥不到的 → 给封闭孔洞开一条一格宽的走廊 → 再删一次泛滥不到的 → 沿边界追踪成环 → 每个环做一次 Douglas-Peucker 简化。

三个必须这么做的理由，都是实测撞出来的：

- **KiCad 的 `isolated_copper` 是逐个 `filled_polygon` 判的**，不是先并集再判。最早写成 846 个矩形，几何上连成一片，KiCad 报 199 个"孤立铜"——它不认共享边。
- **孔必须自己切开**。一个焊盘在铜皮中间，周围那圈间隙是闭合孔，单个环描述不了带孔区域；KiCad 落盘时是"切割"过的，这里用一格宽的走廊代替零宽切缝。
- **一格宽的铜会被判 `copper_sliver`**（`min_thickness` 是 0.25mm），所以铺完之后要先清细条，再打辐条——顺序反了会把辐条削瘦，DRC 又变成 `starved_thermal`。

**锯齿**：栅格布尔算出来的边界天生是 0.2mm 的直角阶梯，斜着的隔离带看起来是楼梯。最后一环把每个环的顶点过一遍 Douglas-Peucker，容差 0.14mm——刚好吃掉一个格子台阶的一半以上，又小于辐条半宽（0.2mm），不会把热焊盘的脚削断。容差再往上（0.15 就够）会把某个焊盘的辐条简化成孤岛，KiCad 直接报 `starved_thermal`，所以 0.14 是这块板实测出来的上限。

代价：孔口多一条 0.2mm 的隔离缝，电气上等价（缝两侧是同网络）。

![32 器件板的顶层铜](docs/node_copper.png)

上面是 32 器件板的顶层铜，KiCad 自己渲染的——金色是铜，深绿是挖空。C1–C8 那一排焊盘周围能看出四段缺口，就是热焊盘的辐条；斜向的长条是走线的隔离带。板顶那条直缝是给一个封闭孔洞开的走廊。

### 热焊盘

GND 焊盘不实连，而是挖一圈 0.3mm 的缝、再用 4 条 0.4mm 宽的辐条接回铜皮。理由很实在：整块平面直接连到焊盘上，烙铁的热量瞬间被导走，0603 的电容能焊到你怀疑人生。辐条保持电气路径短，同时给烙铁留出加热时间。

参数在 `Pour::thermal_gap` / `thermal_width`，板文件里同步写进 `(fill yes (thermal_gap 0.3) (thermal_bridge_width 0.4))`，KiCad 打开按 `B` 填充时用的是同一套数值。

### 孤岛移除

铜皮被一圈孔围住、跟任何 GND 焊盘都不连通的那块，是一根天线而不是地平面，必须切掉。

做法是 0.25mm 网格上的 flood fill：从每个 GND 焊盘（连同它的辐条）出发往里灌，灌不到的铜就是孤岛，按行合并成矩形，再用 `%LPC*%` 挖掉。样例板上没有孤岛（整板一圈都连通），单测里专门构造了一个被 4 个焊盘封死的中心小块验证能抓到。

### 走线与过孔

Gerber 会画 `(segment)` 和 `(via)`：走线用圆形光圈两头圆（`stroke-linecap: round` 对应 Gerber 的圆头线），过孔是 flash。

绘制顺序是 铺铜 region → LPC 挖孔/孤岛 → 辐条 → **走线** → 焊盘 flash。走线排在挖孔之后，否则会被负片擦掉；排在焊盘之前，否则线头会露在焊盘边上。

### 限制（都是刻意的）

- 只支持单层单个 zone。多 zone 与优先级需要完整的多边形布尔库。
- 辐条只在焊盘的上下左右四个方向，斜着放的焊盘也是这四条——几何上仍然连通，只是不是最短路径。
- 填充多边形是 pcbk 自己算的，写进 `(filled_polygon ...)`，打开就带铜、不用按 `B`。剖分方式与 KiCad 不同（每块一个环，而不是上千个矩形），几何等价，KiCad 的 DRC 认。

## 装配文件

```bash
./target/release/pcbk bom board.kicad_pcb -o bom.csv
./target/release/pcbk pos board.kicad_pcb -o positions.csv
```

BOM 按 (值, 封装, 面) 分组，同一行里多个位号用空格分隔，行按首位号排序——两次生成结果一致，可以进版本库做 diff。

坐标文件对齐 `kicad-cli pcb export pos` 的格式：字段加引号、封装名去掉库前缀、6 位小数、`PosY` 取负（Gerber 的 Y 向上，板子的 Y 向下）。实测与官方导出**逐字节相同**：

```
Ref,Val,Package,PosX,PosY,Rot,Side
"C1","100nF","Chip_0603",6.725000,-6.032000,0.000000,top
```

选 CSV 不是偷懒：板厂收 Gerber 就一定收 CSV；换成 xlsx 或自定义 XML，导入环节就从五分钟变成一张工单，而且 Agent 没法 diff 一个电子表格。

## 原理图

![原理图](docs/node_sch.png)

*32 器件案例的第一页：U1 只画网表用到的 19 个脚，其余靠 label。*

`pcbk sch` 从同样的网表生成 `.kicad_sch`。方向是单向的：**网表 → 原理图**，不是反过来。输入始终是网表，原理图是它的可视化产物。

```bash
./target/release/pcbk sch examples/demo.nl -o demo.kicad_sch
kicad-cli sch export svg --output ./svg demo.kicad_sch
```

```
sch: 8 parts / 7 nets -> demo.kicad_sch  (20075 bytes)
```

![schematic](docs/schematic_preview.png)

### 符号按位号前缀画

网表里没有封装类别，能依据的只有位号前缀，所以符号形状从位号推：

| 前缀 | 符号 | 画法 |
|---|---|---|
| `R` / `RN` / `RV` | `pcbk:R` | IEC 矩形 |
| `C` | `pcbk:C` | 两片平行板 |
| `L` / `FB` | `pcbk:L` | 三段半圆 |
| `D`（值含 LED） | `pcbk:LED` | 三角形 + 两条出射箭头 |
| `D` | `pcbk:D` | 三角形 + 阴极竖线 |
| `Y` / `X` / `XTAL` | `pcbk:Y` | 两块极板 + 中间矩形 |
| 其余 ≥3 脚 | `pcbk:BLOCK<n>_<指纹>` | 方框 + 左右两列引脚 |

两个引脚之外的"R"（排阻）会被降级成方框——一个 4 脚的电阻符号画成电阻是错的。 指纹是引脚名的内容哈希（如 `BLOCK8_3fa2c1`），引脚名不同就是两个符号，不会共用一个定义。

### 只画网表里出现的引脚

符号的引脚数取自**网表里这个器件实际出现的引脚**，不是封装的焊盘数。

QFP-48 的 MCU 只用了 19 个脚时，按 48 画就有 29 个悬空引脚，ERC 一条条报 `pin_not_connected`，真的问题会被埋掉。所以 U1 在这块板上就是一个 19 脚的方框，编号 1…19。

代价要写清楚：原理图符号的引脚数小于封装焊盘数，KiCad 的 "Update PCB from schematic" 会不知道 20–48 号焊盘属于谁。pcbk 的板是从网表直接建的，不走那条路。

### 引脚名

网表里的 `pin <ref>.<n> <name>` 会写进符号定义，IC 的 `PA0`、`VDD`、`BOOT0` 就是这么来的。不写就没有名字，只有引脚号。

### 纸张自动选

A4 → A3 → A2 → A1 → A0 依次试，第一个装得下就用；全装不下就按内容撑一张 `User` 纸。布局是两遍：先按纸宽折行，再让每行在可用宽度上均布。均布后的间距**必须量化到 1.27mm 的整数倍**——这一点踩着过一次：每行按比例均分，x 坐标就成了 52.07 这类怪数，ERC 直接报 6 条 `endpoint_off_grid`，而某些编辑器遇到这种引脚是静默不连接的。

### 标题栏

```
title 温湿度记录仪 主控板
rev 1.0
company pcbk
date 2026-12-06
```

四行都写进 `(title_block ...)`。日期不自动取当天，否则同一个网表两次构建就不是字节一致的了。

### 连线

两个引脚的网络直接画正交导线，绕不过去（要穿过器件本体、或两端水平距离超过 80mm、或不在同一行——垂直间距超过 60mm）才退回 label。多点网络一律用 label——从五个引脚里挑哪两个去连线，那是设计决定，不是布局决定。

导线路径先沿引脚自身方向出来 2.54mm，再折两次，全程只有水平段和垂直段。斜线不做：在原理图上，一根斜线不是风格，是布线放弃了的信号。

走线后仍然保留**一个** label。这不是冗余——只连线的话 KiCad 会拿引脚名给网络命名（`Net-(J1-SWDIO)`），网表就跟输入对不上了。

器件顺序按连接性重排（从连接最多的器件出发做广度优先），否则 MCU 在左上角、它连的每个东西散落在纸的各处，任何一条线都长得没法看。

### 多页

```bash
./target/release/pcbk sch big.nl -o board.kicad_sch --pages 12
```

每页 12 个器件，`board.kicad_sch` 变成顶层，页面文件是 `board_p1.kicad_sch`、`board_p2.kicad_sch`……

`--pages auto` 不给数字，按 A4 容量自动分页：每页一直加器件，直到再放一个就要压到标题栏或出边框。固定数字猜不准——6 个电阻在 A4 上像没画完，12 个才像张图。

跨页的网络用 **global label**，页内的用 local label。这不是风格问题：local label 只连同一张图，跨页还用它，两个半张图就永远接不上，而 DRC 一条都不报。验证还是那一条——`kicad-cli sch export netlist` 从顶层读，导出的网表必须和输入一个不差。

### 验证

`kicad-cli sch export netlist` 读回生成的原理图，导出的网表必须和输入一个不差：

```
netlist   7 nets / 24 pins match KiCad's exported netlist
```

`scripts/compare_netlists.py` 只比 ≥2 引脚的网，并剥掉 KiCad 自动加的 `/` 根前缀。做过负面测试确认它不会永远通过：改坏一个 label 后正确报 `MISMATCH 1 net(s) differ  SWDIO: missing=['J1.3','U1.2']`。

### 符号库注册

`.kicad_sch` 同样把符号定义内嵌在 `lib_symbols` 段里，所以 **ERC 也不需要外部库**：实测同一个原理图，装不装 `sym-lib-table`，`kicad-cli sch erc` 的输出完全一样（都是 4 条 `pin_not_connected`）。

```bash
./target/release/pcbk symlib examples/demo.nl -o out/sym           # 只生成，够了
./target/release/pcbk symlib examples/demo.nl -o out/sym --install # 顺便注册给 GUI
```

传了网表就只生成**这份设计**用到的符号，引脚名和原理图内嵌的那份逐字节一致，所以不会出现"符号被修改过"的提示。符号名带内容指纹（`BLOCK8_3fa2c1`），两个同引脚数、不同引脚名的器件不会撞到同一个定义。

`--install` 往 `~/.config/kicad/8.0/sym-lib-table` 写绝对路径——同样会改全局配置，只在你想在编辑器里手动改图时才需要。

### ERC 现状

```
erc       4 findings: {'pin_not_connected': 4}
```

四条都是设计事实：U1 的 BOOT0、J1 的两个 `NC`、J2 的一只脚确实没接。没有 `endpoint_off_grid`，没有 `lib_symbol_issues`。

### 踩过的坑

- 引脚端点必须落在 **1.27mm 网格**上。行内均布不做量化就会全掉网格，ERC 报 off-grid，某些编辑器静默不连——不报错，网表里直接少一个脚。
- 符号坐标 y 向上、图纸 y 向下，引脚绝对坐标是 `Y − pin_y`。弄反整个符号上下镜像，ERC 一条都不报。
- KiCad 8.0.9 不认识 `(embedded_fonts no)`，会 `Failed to load schematic file`。
- 引脚间距 2.54mm 打出来 label 挤成一团，用 5.08；左侧引脚的 label 要右对齐，否则文字压住引脚号。
- `kicad-cli sch export svg` 出的中文标题在无中文字体的环境里会显示成方块，这是渲染环境的字体缺失，不是文件的问题，KiCad GUI 打开正常。

## 端到端案例：32 器物节点板

![布线后的板](docs/node_board.png)

*`examples/node_routed.kicad_pcb`：金顶层、蓝底层、白圈过孔，KiCad DRC 0 违规 0 未连。*

`examples/node.nl` 是一块能拿去投板的完整设计：STM32G071（QFP-48）+ LDO + 8 个去耦 + 4 路 LED + 4 路按键 + USB + 晶振 + 排针，100×75 mm。

```bash
pcbk sch  examples/node.nl -o build/node.kicad_sch --pages auto   # 2 页原理图
pcbk build examples/node.nl -o build/node.kicad_pcb               # 板
scripts/route.sh examples/node.nl build/node                      # 布线 + 铺铜
```

自动分页的结果是 2 页：第一页主控与去耦，第二页按键、LED、接口。从顶层导出网表，26 网络 / 89 引脚与输入一个不差。

### 布线：为什么不在引擎里

布线器本身不是这个项目要解决的问题——KiCad 的推挤布线器调了十几年，从零写一个只能更差。所以链路是：DSN 出去，freerouting 无界面跑，SES 回来。

```bash
scripts/route.sh examples/node.nl build/node
  route     Auto-routing was completed in 5.48 seconds.
  route     Route optimization was completed in 1 minute(s) 5.55 seconds and it improved the design by ~49.86%.
  import    408 tracks, 12 vias, 12 fill polygons -> build/node_routed.kicad_pcb
  drc       0 violations {}, 0 unconnected
```

两个坑都是实测踩出来的：

- **DSN 里不能带铺铜**。zone 导出成 plane，布线器不碰 plane，GND 就整片不布，板子回来 63 个焊盘全悬空。
- **freerouting 1.9 的入口是 GUI 类**，`-Djava.awt.headless=true` 会崩在 `getScreenSize`。要真 Xvfb，而且要装 `openjdk-17-jre`（不是 `-headless` 那个包，缺 `libawt_xawt.so`）。

布线后由 pcbk 自己填铜（见下节），KiCad 只在最后用来核对，不参与生成。

## MCP 接口

Agent 不需要点鼠标，它需要能调的函数。`pcbk mcp` 起一个 stdio JSON-RPC 服务，四个工具，schema 3097 字节（约 860 token）：

| 工具 | 入参 | 作用 |
|---|---|---|
| `pcb_build` | `netlist` `output_path` `schematic_path?` | 网表 → 板文件，顺带返回 DRC 摘要；给了 `schematic_path` 就连原理图一起出 |
| `pcb_drc` | `path` `clearance?` | 对任意 `.kicad_pcb` 跑规则检查，返回结构化 violations |
| `pcb_inspect` | `path` | 读板结构：尺寸、器件、每器件焊盘数、网络 |
| `pcb_export` | `path` `format` `output_dir` | `gerber` 出七层 + 钻孔，`drill` 只出钻孔，`bom` / `position` 出装配文件；其余格式明确报错 |

客户端配置：

```json
{
  "mcpServers": {
    "pcbk": { "command": "/absolute/path/to/pcbk", "args": ["mcp"] }
  }
}
```

为什么不是 REST：工具面要跟着二进制走。`pcbk mcp-schema` 打印的 JSON 就是服务端 `tools/list` 的返回，改代码就得改它，两者不会漂移；起个 HTTP 服务反而多一层部署。

## 架构

```
src/sexpr.rs     L0  S-expression 解析/写出（KiCad 格式底座）
src/footprint.rs L1  参数化封装合成 + pad 几何
src/model.rs     L1  网表解析、跨网冲突检查、两段式自动布局
src/board.rs     L0/L2 .kicad_pcb 写出 + 回读（可读任意 KiCad 文件）
src/drc.rs       L2  几何/工艺规则引擎
src/viz.rs       L2  SVG 目检渲染
src/gerber.rs    L3  Gerber (RS-274X) + Excellon 钻孔
src/lib_export.rs L3 .kicad_mod + fp-lib-table 导出
src/zone.rs      L2  铺铜轮廓、挖空、热焊盘、孤岛
src/fill.rs      L2  栅格填充 → 边界环（写 filled_polygon）
src/dsn.rs       L3  Specctra DSN 导出
src/ses.rs       L3  Specctra SES 回读
src/schematic.rs L1  .kicad_sch 生成（符号形状 / 布局 / 纸张 / 标题栏）+ .kicad_sym 导出
src/mcp.rs       L4  MCP 工具面 + stdio server
src/manufacturing.rs  L3  BOM / 坐标文件
src/outline.rs   L3  板框几何（直线 + 圆角弧），板文件与 Gerber 共用
```

## DRC 规则

| 规则 | 默认阈值 | 说明 |
|---|---|---|
| `CLEARANCE` | 0.15 mm | 不同网络焊盘间距 |
| `EDGE_CLEARANCE` | 0.30 mm | 铜到板边 |
| `PART_OUTSIDE` | — | 器件的焊盘越出板框 |
| `ANNULAR_RING` | 0.13 mm | 通孔环宽 |
| `MIN_DRILL` | 0.20 mm | 最小钻孔 |
| `EDGE_MISSING` | — | 找不到 Edge.Cuts |
| `DUPLICATE_REF` | — | 两个器件同位号（error） |
| `SILK_OVER_PAD` | — | 位号笔画压到焊盘（warn） |

后两条是自己实现的，不依赖 KiCad：重复位号会同时毁掉 BOM、坐标文件和丝印，而丝印压焊盘是贴片厂最容易看错的返工点。位号放置本来就会找空位（上→下→左→右），`SILK_OVER_PAD` 的作用是**证明**这件事而不是假设——板子真的挤满时会明确报出来，而不是静默重叠。

圆焊盘用精确圆距，矩形/圆角矩形用轴对齐包围盒——对矩形精确，对圆角略保守，**只会多报不会漏报**。

## 明确不做的事

- **不布线**。自动布线器的复杂度远大于本项目全部代码，硬做只会得到一个不可信的结果。
- **不验证电气正确性**。电源完整性、EMC、去耦是否够，机器判不了。DRC 报告尾部每次都打印这句免责。
- **封装对齐的是官方库，不是实物**。六种封装对 `kicad-footprints` 零偏差，但官方库本身是通用推荐值；某些封装厂商会给出自己的 land pattern 建议，偏差可能到 ±0.1mm。关键器件建议用厂商 datasheet 复核。

## 验证口径

**pcbk 运行时不依赖 KiCad。** 二进制只链接 glibc 自带的 libc / libm / libgcc_s，`ldd` 看不到任何 KiCad 库，源码里也没有一处 `Command::new("kicad-cli")`——所有几何（铺铜、热焊、Gerber、SVG、坐标文件）都是自己算的。

KiCad 只出现在一个地方：`scripts/verify.sh`，那是**对账套件**，专门拿官方引擎当裁判，逐对象比 pcbk 的输出。裁判当然得独立，被测对象自己给自己打分没有意义。

不想装 KiCad 也能完整自证：`scripts/selfcheck.sh` 只用一个二进制跑 9 组检查（构建、DRC 正反例、两次构建字节一致、Gerber 层集、装配文件、MCP、原理图网格、铺铜环闭合、32 器件端到端），不需要 KiCad / freerouting / Java。

```
$ bash scripts/selfcheck.sh
...
SELF-CHECK PASSED (no KiCad needed)
```

- 内部：`cargo test`（52 项），覆盖 S-expr 往返、封装几何、网表非法输入、字节级确定性、DRC 正负用例、原理图符号与库一致性。
- 外部：用 Python 的 `kiutils` 独立解析生成文件，核对器件数、焊盘数、网络连接。
- **官方引擎对账**：`scripts/verify.sh` 九个用例（A–I）在 KiCad 8.0.9 上全过，覆盖 DRC、Gerber/钻孔逐对象、圆角板框、MCP stdio、BOM/坐标文件、铺铜、原理图往返与 ERC、32 器件端到端。下面只列其中最关键的三个：

  | 用例 | pcbk | KiCad 官方 | 结论 |
  |---|---|---|---|
  | 合规板（8 器件） | 0 违规 | 0 几何违规 | 一致 |
  | 0.1mm 焊盘间距 | `CLEARANCE measured=0.100` | `clearance actual 0.1000 mm` | 数值零误差 |
  | Gerber 七层 + 钻孔 | 逐对象坐标 | 逐对象坐标 | 全 match |

  官方报告里仍会出现 `lib_footprint_issues`（封装库未注册）与 `unconnected_items`（未布线，本就不做），两者都不属于几何规则。

- **已知差异**：KiCad 默认 netclass 间距是 0.20mm，pcbk 默认 0.15mm。这是配置口径不同，不是计算分歧；实操时应把 netclass 调成与板厂工艺一致。

## 还缺什么

功能边界没有藏起来，`docs/roadmap.md` 按层列了已完成和未完成：多点网络没有 T 形分支（全用 label）、符号只有 passive 电气类型、没有层次化 sheet pin、圆角焊盘按矩形算、多 zone 与内层负片平面未做、布线质量取决于外部布线器、布局是分行贪心。