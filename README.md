# pcbk

[![ci](https://github.com/qdsang/pcbk/actions/workflows/ci.yml/badge.svg)](https://github.com/qdsang/pcbk/actions/workflows/ci.yml)
[![release](https://github.com/qdsang/pcbk/actions/workflows/release.yml/badge.svg)](https://github.com/qdsang/pcbk/actions/workflows/release.yml)
[![license](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**[介绍页](https://qdsang.github.io/pcbk/)** · [下载 v0.1.0](https://github.com/qdsang/pcbk/releases) · [设计笔记](docs/design-notes.md)

一份文本网表进，一块能投板的 KiCad 板子出。无界面、无依赖、同输入同输出。

```
netlist.nl ──▶ 布局 ──▶ .kicad_pcb ──▶ DRC ──▶ Gerber + 钻孔 + BOM + 坐标
                    │                └──▶ check  连通性：每个网络是不是一整块铜
                    ├──▶ .kicad_sch  原理图 + ERC
                    ├──▶ 3d          等轴测预览，一个 SVG
                    ├──▶ panel       拼板，每块保留自己的铣槽轮廓
                    └──▶ stackup     叠层与线宽阻抗
```

单个二进制 955 KB，`ldd` 只有 glibc。不需要 KiCad 就能建板、查规则、出制造文件。

## 三十秒

不想装 Rust，去 [Releases](https://github.com/qdsang/pcbk/releases) 下对应平台的包，解压即用：

```bash
sha256sum -c SHA256SUMS                       # macOS 用 shasum -a 256 -c
tar xzf pcbk-v0.1.0-linux-x86_64.tar.gz
./pcbk -V                                     # pcbk 0.1.0
```

想自己编，`cargo build --release` 三十秒（Rust 1.70+，无系统依赖）。

然后：

```bash
./target/release/pcbk build examples/sample.nl -o out.kicad_pcb --drc
```

```
built out.kicad_pcb  8 parts / 26 pads / 8 nets  8170 bytes  3.6 ms
DRC  parts=8 pads=26 nets=8  rules: clearance=0.15 edge=0.3 annular=0.13 drill=0.2
RESULT: PASS (0 violations)
```

![8 器件样板](docs/sample_board.png)

*40×30mm，8 个器件，3.6ms 出板。就是 `examples/sample.nl` 原样。*

## 为什么做这个

EDA 的安装包是几百 MB 到几 GB，还要 license、还要 GUI。但机器要的从来不是界面，是"这块板能不能造"的判定：

- 文件格式能不能被 KiCad 和板厂接受
- 焊盘间距、板边距、环宽、孔径是否满足工艺
- 同样输入是不是同样输出（能不能进 CI、能不能 diff）

pcbk 只做这三件事，把渲染、拖拽、布线器全部砍掉。**它不是 KiCad 的替代品，是 KiCad 前面的那道确定性门禁。**

## 命令

| 命令 | 作用 |
|---|---|
| `build <nl> -o <pcb>` | 网表 → 板文件，`--drc` 顺带自检 |
| `drc <pcb>` | 检查任意 KiCad 板文件（包括别人画的） |
| `check <pcb>` | 连通性：每个网络是不是一整块铜 |
| `audit <nl> <pcb>` | 网表每个脚是否在板上、网络对不对 |
| `islands <pcb>` | 铺铜切出的每片铜是否连到本网焊盘/过孔 |
| `routability <pcb>` | 每个焊盘能不能出线，被谁堵住 |
| `3d <pcb> -o <svg>` | 等轴测 3D 预览 |
| `panel <pcb> -o <out>` | 拼板：`--cols 2 --rows 2 --gap 3 --rail 5` |
| `stackup <pcb>` | 叠层与线宽阻抗，层数读板文件，可 `--layers 2\|4` 覆盖 |
| `inspect <pcb> --json` | 读板结构：尺寸、器件、焊盘数、网络 |
| `parse <pcb>` | 只做 S-expression 语法检查 |
| `svg <pcb> -o <svg>` | 目检渲染，`--layer F\|B\|In1\|In2` |
| `gerber <pcb> -o <dir>` | 七层（四层板九层）Gerber + Excellon 钻孔 |
| `bom` / `pos <pcb> -o <csv>` | 装配文件 |
| `sch <nl> -o <sch>` | 原理图，`--pages auto` 自动分页 |
| `symlib <nl> -o <dir>` | 导出 `.kicad_sym` 符号库 |
| `lib <nl> -o <dir>` | 导出 `.kicad_mod` 封装库 |
| `dsn` / `import-ses` | 与外部布线器往返 |
| `mcp` | stdio JSON-RPC 服务，四个工具 |
| `mcp-schema` | 只打印工具定义 |

建板、DRC、Gerber、原理图、MCP 全部只靠这一个二进制。KiCad 8 只在两类可选环节出现：跑 `scripts/verify.sh` 做官方对账，以及用编辑器打开看。

## 网表

```
board 40 30 1.6                    # 宽 高 [厚度] [圆角 r3]
part U1 STM32G071 soic:8:p1.27:w5.4:l0.5
part R1 10k 0603                   # 不写坐标 = 自动布局
part C1 100nF 0603 @ 24 9 90       # 显式坐标 + 旋转
net GND U1.4 C1.2 J1.2

# 工艺参数：过孔成品孔径与钻径（默认 0.6 / 0.3）
via 0.45 0.25

# 四层时指定内层平面（默认 In1 铺 GND、In2 走信号）
plane In1 GND
plane In2 3V3

# 分区：把一组器件圈在一个矩形里（可选）
region usb 6 44 38 68
group usb J1 U2 R3 R4

# 以下只影响原理图，不影响板文件
title 温湿度记录仪 主控板
rev 1.0
company pcbk
date 2026-12-06
pin U1.1 PA0                        # 引脚名
```

板框可以带圆角：

![圆角板框](docs/round_board_preview.png)

*`r3` 是四个真圆弧（`gr_arc`），不是切角近似——官方 Gerber 的 `G75` 圆弧段逐条一致。*

### 封装

| 写法 | 含义 |
|---|---|
| `0402` `0603` `0805` `1206` | 片式阻容 |
| `soic:<脚数>:p<间距>:w<跨距>:l<引脚宽>` | 翼形引脚，如 `soic:8:p1.27:w5.4:l0.5` |
| `qfp:<脚数>:p<间距>:w<引脚宽>:bx<体宽>:by<体高>` | 四边引脚 |
| `hdr:<行>x<列>` | 2.54mm 通孔排针 |
| `fp:<名字>` | 自定义封装，用 `fp` 行逐 pad 定义 |

库里的四类封装覆盖不了模块和连接器——ESP32-WROOM 是 38 个 1.27 间距的焊盘，USB-C 是 0.5 间距双排加四个固定脚，SOT-223 的散热片比三个引脚都宽。这些用 `fp` 逐 pad 写：

```
fp esp32 -9.000 -10.795 1.7 0.9      # 名字 相对 x y 宽 高 [round]
fp esp32 -9.000 -9.525 1.7 0.9
...
part U1 ESP32-WROOM-32 fp:esp32 @ 35 17
```

pad 按出现顺序自动编号 1..n，和 datasheet 的阅读顺序一致；坐标相对封装原点，可正可负。安装孔用单独一行，不进 BOM：

```
hole 4 4 3.2                         # NPTH，0.5–12mm
```

封装是**算出来的**，不是查库：输入参数按 IPC-7351 现算 land pattern，六种封装对 `kicad-footprints` 8.0.9 逐脚比对，最大偏差 0.000 mm。系数怎么反推的写在 [docs/design-notes.md](docs/design-notes.md)。

一个细节值得说：焊盘宽度必须让位给 pitch，`pad_wid = min(lead_w + 2×side, pitch − 0.2)`。不这么做，0.5mm pitch 的 QFP-48 焊盘会首尾相接，而 pcbk 自己的 DRC 因为跳过封装内部间距，一条都不报——那次是 KiCad 报了 17 条 `shorting_items` 才发现的。

## DRC

| 规则 | 默认阈值 | 说明 |
|---|---|---|
| `CLEARANCE` | 0.15 mm | 不同网络焊盘间距 |
| `EDGE_CLEARANCE` | 0.30 mm | 铜到板边 |
| `PART_OUTSIDE` | — | 器件的焊盘越出板框 |
| `ANNULAR_RING` | 0.13 mm | 通孔环宽 |
| `MIN_DRILL` | 0.20 mm | 最小钻孔 |
| `EDGE_MISSING` | — | 找不到 Edge.Cuts |
| `DUPLICATE_REF` | — | 两个器件同位号 |
| `SILK_OVER_PAD` | — | 位号笔画压到焊盘（warn） |
| `SILK_REF_OVERLAP` | — | 两个位号叠在一起（warn） |
| `VIA_ANNULAR` | 0.13 mm | 过孔环宽，`(外径-钻径)/2` |
| `HOLE_TO_HOLE` | 0.45 mm | 任意两孔的孔壁间距，不分网络 |
| `ISLAND` | 1.0 mm² | 铺铜浮空片（warn，仅在铜缓存已填充时） |

后几条是自己加的：重复位号会同时毁掉 BOM、坐标文件和丝印；丝印压焊盘是贴片厂最容易看错的返工点；过孔环宽过去没人看——`via 0.6 0.4` 能过全部焊盘规则却镀不出来；孔壁间距是钻孔工序的硬约束，与网络无关，两个不同网络的孔只要离得近一样会钻穿成一条槽。位号放置本来就会找空位，丝印那两条的作用是**证明**这件事而不是假设。

`EDGE_CLEARANCE` 不只查焊盘：走线和过孔也按同一条规则算，边距是板子的属性，不是对象的属性。`--hole-gap` 可以按板厂工艺覆盖孔距阈值（默认 0.45 mm，保守工艺可抬到 0.5）。

七块板按这套规则跑下来全是 `PASS`，其中 devkitc / esp32dev_regions / node / p4can3 各带 1–2 条 `ISLAND` warn（浮空片位置写在报告里）。规则收紧过程中抓出并修掉的真问题：缝合孔压到排针 GND 脚（同网不短路但属于叠孔）、`rescue` 回退到 0.35/0.2 导致环宽 0.075 mm、DSN 里没给 net 指定 `(via …)` 时布线器自用 0.35/0.2 的默认孔。

圆焊盘用精确圆距，矩形/圆角矩形用轴对齐包围盒——对矩形精确，对圆角略保守，**只会多报不会漏报**。

## 制造文件

```bash
./target/release/pcbk gerber out.kicad_pcb -o gerbers/
```

七层 Gerber + 一个 Excellon 钻孔：`F_Cu` `B_Cu` `F_Mask` `B_Mask` `F_Paste` `F_Silkscreen` `Edge_Cuts` `*.drl`。四层板再加 `In1_Cu.g2` `In2_Cu.g3`。

![Gerber 叠加预览](docs/gerber_preview.png)

*七层叠加渲染：焊盘、阻焊开窗、丝印、板框。*

与官方导出器逐层对账（同一块板，`gerbonara` 解析后逐对象比坐标）：

| 层 | pcbk | KiCad |
|---|---|---|
| F.Cu | 26 | 26 |
| B.Cu | 6 | 6 |
| F.Mask | 26 | 26 |
| B.Mask | 6 | 6 |
| F.Paste | 20 | 20 |
| Edge.Cuts | 8 | 8 |
| 钻孔 | 6 | 6 |

坐标与孔径全一致。阻焊膨胀计入光圈尺寸后同样逐对象一致（pad 0.80×0.95 → mask 0.90×1.05，四边各外扩 0.05mm，`RoundRect` 圆角半径同步）。

![丝印层](docs/silk_preview.png)

*丝印：36 字符单线笔画字体，字高 1.0mm、笔画 0.15mm，不压焊盘。*

不做 TrueType 轮廓填充，因为带内孔的字要多切一层负片，一条路径错就整层报废。这一层不做逐对象对账（字体不同，笔画数天然不等），只硬性保证官方 DRC 的 `silk_over_copper` 为 0。

位号位置只有一个来源：`reference_anchor` 试 10 个候选位（上、下、左、右、四角、再外一圈），每个都要求离**所有**器件的焊盘 0.15 mm 以上，并且避开**已经放下的位号**——写盘的 `pcbk build`、出 Gerber 的丝印层、DRC 和 SVG 预览都走同一个函数，所以"图上看着不压焊盘"和"文件里不压焊盘"是同一件事。这一条是这轮补上的：原先只避焊盘不避位号，两颗 0402 挨着时 `C8` 和 `C9` 会直接叠成一团。

**限制**：丝印不避让器件本体轮廓，也不做旋转；六颗 0402 密排成一列时仍会挤在一起，只能靠改布局或手动调整。

## 铺铜

```
board 40 30 1.6 r3
pour GND top          # top / bottom / both
```

![铺铜](docs/node_copper.png)

*32 器件板顶层铜。金色是铜，深绿是挖空，闭合环是隔离焊盘，四段缺口是 GND 热焊盘。*

一块七器件样例板导出后是 **1 个 region + 24 个挖空**：非本网络的焊盘按间隙挖掉，本网络的焊盘则直接吞进铜里——铜压铜就是连通，不必再绕一圈辐条。

![铺铜局部](docs/pour_preview.png)

*左边三个 0603 的两只焊盘正好对照：闭合一圈的是普通焊盘，切成四段的是 GND 焊盘。*

填充是 pcbk 自己算的，写进 `(filled_polygon ...)`，打开就带铜、不用按 `B`。用 0.2mm 栅格布尔而不是精确多边形裁切——精确布尔要对着圆角焊盘和任意角度走线做一遍 clipper，那是另一类数值失败；栅格笨，但不会算出不合法的形状。

三个必须这么写的理由（都是 DRC 逼出来的）和 0.14mm 简化容差的取值过程，见 [design-notes](docs/design-notes.md)。约束是 `SIMPLIFY < MARGIN` 且 `< 辐条半宽`，0.15 会把某只焊盘的辐条削成孤岛。

热焊盘做成实连是权衡后的结果：四向辐条在 0.5mm 间距的连接器和 SOIC 角焊盘上根本长不出来，KiCad 直接报 `starved_thermal`，网表里那只脚就是断的。**热焊盘让位于连通性**——真要手工焊 0603 地脚，把 `thermal_gap` 调大重生成即可。

`pour GND both` 会写两个 zone，前后各一，各自带自己的 `filled_polygon`。这一点曾经是错的：只写了一个顶层 zone，底层从来没铜，于是顶层被信号线切成的每一块孤立铜都无处可去，DRC 报一片 `unconnected`。

两层合起来才算一张平面。顶层被走线切开以后，靠 **缝合孔** 把碎块接到底层：在前后都有铜、且离任何异网对象还有 0.75mm 的点上按 1.5mm 网格打过孔，同簇 4mm 内只留一个。esp32 样板打完 86 个 GND 缝合孔（板上共 106 个过孔），顶层碎块并回底层整片。

孤岛怎么处理是个取舍。KiCad 默认把洪泛到不了、与任何种子不连通的铜删掉，这块板上就会出现模组正下方一大片没有铜的空洞。现在改成 **保留 ≥ 25 mm² 的孤岛**，并给每片配一个缝合孔去接对侧：铜面完整了，代价是过孔数量上升——esp32 样板从 43 个涨到 106 个、填充块从 9 片变 30 片。小于 25 mm² 的碎屑仍然丢弃，否则栅格边缘会长出几百根细丝。

**限制**：孤岛只是被保留了，能否真正接到对侧取决于孔位处另一层有没有铜，没接上的那片在地网络里是浮空的（DRC 不报，但严格审查会提）；辐条仍按四向算（斜放焊盘也走这四条，几何上连通，只是不是最短路径）；被焊盘自己的间隙完全封死的焊盘（USB-C 0.5mm 间距中间那几脚）在顶层长不出铜，只能在该焊盘中心补一个过孔下到底层——kiCad 会把它记作 via-in-pad，批量生产时需要填孔。

## 铜区连通性 `pcbk islands`

铺铜切出的每一片铜未必都连到本网络的焊盘或过孔：被一圈走线围死的区域在电气上是浮空的，
它对地平面没有贡献，只会在回流路径上留一个孤点。`islands` 把每层铺铜按 0.25 mm 栅格化、
洪泛标号，逐片判断「同网络焊盘或过孔是否落在该片内」：

```bash
pcbk islands build/esp32dev_routed.kicad_pcb          # 文本摘要
pcbk islands build/esp32dev_routed.kicad_pcb --json   # 结构化
```

末行是结论：`RESULT: ANCHORED` 表示每片都有归属，`RESULT: N FLOATING` 会同时列出浮空片的层、
面积和中心坐标（阈值 1.0 mm²，更小的碎片当作栅格噪声不报）。

`import` 阶段先自愈一次：`stitch::refresh_copper` 把内存里的铺铜缓存填好，再对新出现的浮空片
调用 `rescue_floating`——在该片**自身**区域内（不给包围盒，L 形片的盒子会盖到邻片）沿对侧层
也铺了铜的位置补一个缝合孔，优先板级过孔尺寸，空间不足时退到 0.35/0.2 mm。

七块板实测：

| 板 | 浮空 | 处理 |
| --- | --- | --- |
| chaser / esp32dev / can3 / p4can3 | 0 | ANCHORED（esp32dev 自愈补 1 孔） |
| esp32dev_regions | 2（F 59.2 mm² @77.1,33.8；B 145.4 mm² @8.3,38.3） | 密集信号区放不下孔，报出 |
| node | 2（B 1.4 mm² @47.2,26.9；B 15.6 mm² @41.8,29.6） | 同上 |
| devkitc | 2 | 同上 |

未救回的三块不是补孔算法失效，而是那几片周围被异网走线贴满，连 0.375 mm 的净空都没有。
这类浮空是布局阶段就定下的，正确做法是回布局/走线留出缝合通道；`islands` 的作用是把它们
从「看不出来的隐患」变成「带坐标的待办」。

## 过孔

```
via 0.45 0.25      # 成品外径 / 钻径，默认 0.6 / 0.3
```

一个数字贯穿整条链路：`dsn` 用它生成 `Via[0-1]_450:250_um`（四层是 `[0-3]`）的 padstack 名并声明给布线器，`import-ses` 从 SES 里的同名 padstack 反解出外径与钻径，缝合孔沿用板级参数、只有塞不下的地方才退到 0.35 mm。原先这四处各写各的 600:300，网表想改孔径只能改代码。

`via 0.45 0.25` 是 0.4 mm 间距 QFN 上能用的尺寸（环宽 0.2 mm，正好卡在多数板厂的最小环宽）；再小就要上激光孔，那已经不是这套流程的范围。

## 装配文件

```bash
./target/release/pcbk bom board.kicad_pcb -o bom.csv
./target/release/pcbk pos board.kicad_pcb -o positions.csv
```

BOM 按 (值, 封装, 面) 分组，行按首位号排序，两次生成结果一致——可以进版本库做 diff。

坐标文件对齐 `kicad-cli pcb export pos`，实测**逐字节相同**：

```
Ref,Val,Package,PosX,PosY,Rot,Side
"C1","100nF","Chip_0603",6.725000,-6.032000,0.000000,top
```

选 CSV 不是偷懒：板厂收 Gerber 就一定收 CSV；换成 xlsx 或自定义格式，导入环节从五分钟变成一张工单，而且 Agent 没法 diff 电子表格。

## 原理图

![原理图](docs/node_sch.png)

*32 器件案例第一页：U1 只画网表用到的 19 个脚，其余靠 label。*

方向是单向的：**网表 → 原理图**。输入始终是网表，原理图是它的可视化产物。

```bash
./target/release/pcbk sch examples/demo.nl -o demo.kicad_sch
./target/release/pcbk sch big.nl -o board.kicad_sch --pages auto   # 自动分页
```

符号按位号前缀选：`R/RN/RV`→矩形、`C`→平行板、`L/FB`→三段半圆、`D`→二极管（值含 LED 则发光管）、`Y/X/XTAL`→晶振，其余多脚器件画成带指纹的方框（`pcbk:BLOCK8_3fa2c1`）。

**只画网表里出现的引脚**。QFP-48 只用了 19 个脚，就画 19 脚方框——按 48 画会有 29 个悬空引脚，ERC 一条条报 `pin_not_connected`，真问题会被埋掉。代价写在明处：符号引脚数小于封装焊盘数，KiCad 的 "Update PCB from schematic" 走不通，pcbk 的板本来也不走那条路。

纸张按 A4→A3→A2→A1→A0 依次试，装得下就用；布局均布后的间距必须量化到 1.27mm 整数倍，否则 ERC 报 `endpoint_off_grid`，而某些编辑器遇到 off-grid 引脚是静默不连接的。

两个引脚的网直接画正交导线，绕不过去才退回 label；多点网络一律 label。跨页用 global label——local label 只连同一张图，跨页还用就永远接不上，而 DRC 一条都不报。

**ERC 现状**：4 条 `pin_not_connected`，都是设计事实（U1 的 BOOT0、J1 两只 NC、J2 一只脚确实没接）。0 条 `endpoint_off_grid`，0 条 `lib_symbol_issues`。

## 布线：交给外部布线器

布线器不是这个项目要解决的问题——KiCad 的推挤布线器调了十几年，从零写一个只能更差。所以：DSN 出去，外部布线器跑，SES 回来。

默认用 [fastroute](https://fastroute.baltavista.com/)：它是 freerouting 的 Rust 重写，DSN/SES 格式完全一样，但不需要 JVM，修掉了几个影响结果的 bug——其中一个直接相关：**freerouting 在布线器自己停下之后不再跑优化器**，所以板子停在"能连上但没优化"的状态。fastroute 的日志里能看到优化器真的在跑：

```bash
scripts/route.sh examples/esp32dev.nl build/esp32
```

```
route     Auto-routing stage completed: 61 unrouted nets -> 0, in 0.31 s
route     Optimizer pass #1 completed in 1.72 s, score 997.81 -> 754.69
import    387 tracks (+74 bridged), 42 vias, 6 fill polygons
RESULT: PASS (0 violations)
```

没有 fastroute 时回退到 freerouting（需要 Java 17 + Xvfb，`-headless` 会崩在 `getScreenSize`）。两个布线器都有一条同样的限制：**DSN 不能带铺铜**，布线器不碰 plane，GND 会整片不布。

### 引脚交换

一块板乱不乱，很多时候在布线之前就定了。esp32 样板原来把 GPIO3..17 按数字顺序接到 J2 的 1..14 针，而模块的 pad 是从下往上排、排针是从上往下排——26 根线每根都要交叉一次。这不是布线器能救的，交叉在网表里。

`swap` 声明一组功能等价的引脚，pcbk 在布线前按两端的物理位置重排它们的网络：

```
swap J2 1 2 4 5 6 7 8 9 10 11 12 13 14
swap J3 2 3 4 5 6 7 8 9 10 11 12 13 14
```

```
  swap      26 pins reassigned to remove crossings
```

同一块板，同一套规则：

| | freerouting | fastroute | + swap |
|---|---|---|---|
| 走线 | 389 | 213 | 193 |
| 过孔 | 55 | 31 | 20 |
| 总长 | — | 1830 mm | 1721 mm |

### 自动布局

`part` 不写 `@ x y` 时，`build` 会先跑一次布局。它现在不是"随便摆摆"，而是按电路关系分区：

1. **连接器贴边**。长条排针（1x15 这类）先转 90° 立起来送左右两边——躺着放会把板子劈成两半，立着只占一条 2.5mm 的边。
2. **主芯片居中**。按 pad 数排序，最大的那颗占板子中间。
3. **其余器件按"最亲的邻居"分到四条走廊**。一条 2 脚网络（晶振→负载电容、限流电阻→LED）权重是电源轨的十几倍，所以这些成对的东西会分到同一条走廊，而 GND 只给 0.02 的权重，够把它们拉近、不够指挥整个布局。
4. **走廊内按锚点坐标排序后堆叠**。连到芯片上半部分的进上半段，下半部分的进下半段，出来是整齐的一列而不是一团。

`pcbk build` 会打印 `place  N parts auto-placed`。同一份网表结果逐字节相同。

实测一份去掉全部坐标的 ESP32 网表（42 net）：**0 未连、DRC 0 violation**，左侧 GPIO 扇出成平行线。它比手写坐标差在哪：手写版知道"CH340 挨着 USB-C、AMS1117 挨着电源入口"，而算法只按网络关系走，会把它们排到同一条走廊里不同高度。所以**有明确位置要求的板子，手写坐标仍然是质量上限**，自动布局用于快速起步和改板。

![自动布局](docs/esp32_autoplace.png)

*去掉全部坐标后自动布局 + 布线：主芯片居中，排针立边，GPIO 平行扇出。*

### 出线走廊（fanout）

一个网络"布不通"，多数时候不是布线器的错，是布局把引脚围起来了。

ESP32 模块右列两个焊盘中心距 1.27 mm，焊盘高 0.9 mm，中间只剩 0.37 mm。而一条 0.2 mm 的线加两侧 0.21 mm 间距需要 0.62 mm——这排引脚不是拥塞，是被墙封死。把去耦电容一排贴着这一列放，`GPIO27`/`GPIO28` 就必然布不通，其余 40 个网络却全部正常，结果看起来像布线器不稳定。

fastroute 的 `--diagnose` 是判这句的：它把每个未布网络单独放到空板上再跑一遍，两个都报 `blocked`、`from_alone` 和 `to_alone` 同样失败——说明不是拥塞，是几何上没有出口。

所以布局器在装箱*之前*先把两列焊盘各外扩 1.3 mm 的走廊从可用区域里减掉，剩下的矩形才用来装器件（`subtract()` + 最紧矩形优先）。事后推挤行不通：走廊在一间已经装满的屋里又是一堵墙，器件没地方去，只能压到邻居身上。

同一块板：

| | 未连 | 走线 | 过孔 | DRC |
|---|---|---|---|---|
| 电容贴死右列 | 2/42 | 409 | 45 | 0 |
| 预留 1.3 mm 走廊 | **0/42** | 451 | 57 | 0 |

![出线走廊预留后的布局](docs/esp32_fanout.png)

### 出线可行性：`pcbk routability`

连通性检查是事后诸葛——板已经布完才说断了几条。这个检查在布线器之前问同一件事：**每个焊盘有没有路可走**。

从焊盘边缘向四个方向各探 0.9 mm，通道宽度按真实线宽 0.2 mm 算（不是按焊盘宽度算，USB-C 那种 0.5 mm 间距的壳子会被焊盘宽度误伤成"全堵死"），与任何别的焊盘间隙小于 0.15 mm 就算这一侧不通。四面都不通，这个引脚在**任何层**都布不出来：第一跳必须踩到焊盘上，过孔 0.6 mm 比线还宽，更放不进去。

这就是"元器件位置好不好"的自动化判据。同一份网表，只改走廊：

| | 无出线走廊 | 预留 1.3 mm |
|---|---|---|
| 被墙死的焊盘 | **6 / 156** | 0 / 156 |
| 未连网络 | 2 / 42 | 0 / 42 |

两点校准，都是被实测数据纠出来的：同封装的两个焊盘之间不算墙（0603 两颗焊盘间那 0.75 mm 正是走线的地方，当成墙会把完全可布的小电阻报成死件）；探测长度 0.9 mm 而器件间隙只有 0.96 mm 时必须判堵，`node` 例板就是这么死的——C6.1、R3.1 被芯片自己的焊盘列压到 0.96 mm 处，三个焊盘四面无路，布线器跑十几轮仍是 3 条未连。

`build` 现在会自动跑这一句；不是只警告，而是**先把器件挪开**：对每个被墙死的焊盘，沿远离阻挡者的方向按 1.2 mm 步进，四个方向逐一试，要求不越板边、不与别的器件压叠，重建板再探，最多 12 轮。

```
25 parts slid clear of their neighbours
RESULT: ROUTABLE (every pad has at least one side with a lane)
```

挪不动就失败退出，不出半成品：

```
error: 3 pins still have no lane out after moving their parts: C6.1, R3.1, R4.2
```

### 脚序完整性

交换引脚（`swap`）会把同一器件的几个脚按网络重排，以减少交叉。重排只对"两端网络"有意义 —— 有三端以上的网络（GND、EN）没有唯一的对端可对齐，不参与重排。第一版实现在重写这些脚时，先把整颗器件的脚从所有网络里删掉、再只写回参与重排的那部分，于是不参与的脚连同网络一起消失。

这不是 DRC 能发现的问题：没有网络的焊盘不是违规，它只是不再属于任何铜。ESP32 例板上 `J2.3`（EN）、`J2.15`（GND）、`J3.1`（3V3）、`J3.15`（GND）四颗脚就是这样被静默断开的，而 `check` 照样报 0 open —— 因为检查器也只看到"这几个焊盘没有网络"。

两次修都栽在同一处细节上，值得记下来：第一次修只删"参与重排的脚"，但写完后又把没参与重排的脚推回网络一遍，于是 GND 从 24 脚变成 26 脚；第二次才对齐成"删多少写多少"。`build` 里那句 `swap changed net membership` 就是在这中间拦下来的 —— 如果没有它，重复的脚会以两块同名铜的形式进板，照样跑得通、照样报绿。

修法是把删除范围收窄到真正参与重排的脚，其余脚原样保留。另加一道校验：`build` 结束后逐个核对网表里的每个 `ref.pin` 是否在板上带着对应网络，缺一个就报错并以非零退出。

```
error: 4 pins named in the netlist are not on the board: J2.3 (EN), J2.15 (GND), J3.1 (3V3)
```

再往下是 `pcbk audit`，它拿**原始网表文件**和成品板再对一遍，不依赖 build 过程中的任何中间状态：

```bash
pcbk audit examples/esp32dev_regions.nl build/j2r_routed.kicad_pcb
# audit  128 pins in netlist, 128 on the board  (parts 27, nets 42)
# RESULT: AUDIT PASS (every netlist pin is on the board under its net)
```

比对口径是每个 `(器件, 网络)` 的脚数，而不是脚号 —— `swap` 的任务就是把网络在排针脚之间挪位置，脚号必然变；不变量是"这个网络在这颗器件上占几只脚"。旧板在这里会直接点名：

```
no net  J2.3
no net  J2.15
count   J3 on 3V3: netlist 1, board 0
count   J3 on GND: netlist 1, board 0
```

三道关卡现在是这样分工的：

| 关卡 | 问题 | 时机 |
|---|---|---|
| `swap changed net membership` | 重排把脚弄丢或弄重 | `build` 内，交换前后计数比对 |
| `N pins ... not on the board` | 板上有脚没网络 | `build` 结束前，逐脚核对 |
| `pcbk audit` | 原始网表 vs 成品板 | `route.sh` 布线前后各一次 |

`scripts/audit.py` 是同一口径的**第二套独立实现**（Python，不调用 `pcbk` 任何解析器），用来交叉验证 Rust 侧没有自证其说。

### 连通性：`pcbk check`

`drc` 回答的是"两块铜是不是靠太近"，`check` 回答的是"一个网络是不是一整块铜"。这两件事没有交集：一条走线停在离焊盘 0.3 mm 的半空，间距合规、DRC 全绿，电气上是断路。渲染图里它看起来也像布好了。

`check` 把焊盘、走线、过孔建成一张图再并查集：同网络的走线端点在焊盘内、压在另一条走线上、或落在过孔上就合并，最后看每个网络的焊盘是不是都在同一个连通块里。铺铜按整片连通处理（铺铜由网表生成，每个焊盘都拿到连接）。

```
$ pcbk check build/r3_routed.kicad_pcb
check  451 tracks, 57 vias, 42 nets with two or more pads
RESULT: CONNECTED (42 nets, 0 open)
```

不通过时直接报哪两个引脚断开，并把悬空端点坐标列出来：

```
  [open] GPIO27     J3.9 | U1.27
  [dangling] 2 track ends stop in mid-air:
      at (41.90, 21.53) net GPIO27
```

`scripts/route.sh` 现在在 DRC 之后自动跑这一句，布完就能看到连通性结论。

### 3D 预览

3D 视图要回答的问题只有两个：这个连接器有多高，模块本体会不会碰到旁边的东西。所以不需要 3D 引擎——等轴投影 + 立方体 + 画家算法排序就够了，输出仍然是一个 SVG 文件。

器件高度按封装族名取（排针 8.5 mm、USB-C 3.2、模块 2.5、SOIC 1.6、0603 0.45），本体比焊盘缩 0.12 mm，让金色焊盘从边上露出来。这里按高度分成两层绘制：先画板体，再按深度画立在上面的东西——如果混在一起按深度排序，板顶面的四角之和是整块板上最大的深度，所有器件都会被板面盖住。

![等轴测 3D 预览](docs/esp32_3d.png)

```
$ pcbk 3d build/r3_routed.kicad_pcb -o out.svg --scale 3
```

### 拼板

拼板不是"放大板"。每块副本保留自己的轮廓，这些内轮廓就是厂里铣掉的槽；铜箔、钻孔、器件按偏移量原样复制，不重新布局也不重新布线——拼板和它的单板只要有一处不同，就是 bug。

参考号按 `_行-列` 加后缀（KiCad 不接受重复参考号，厂里也按这个后缀认"第几块"），网络不变，所以每块上的铜含义一致。

```
$ pcbk panel build/r3_routed.kicad_pcb -o panel2x2.kicad_pcb --cols 2 --rows 2 --gap 3
panel  2x2 of 100 x 70 mm  ->  213.0 x 153.0 mm  gap 3 rail 5
```

2 × 2 拼板，板间 3 mm 铣槽、四周 5 mm 工艺边，DRC 仍然 0 违规。

![2x2 拼板](docs/esp32_panel2x2.png)

### 叠层与阻抗

这是打样回来才会疼的那件事：1.6 mm 两层板做不出 50 Ω 的细线，因为线下面的介质就是 1.5 mm 的整块芯板。拿这条去布 USB，回来眼图就是闭的。

`stackup` 按板上实际存在的线宽逐档算阻抗（IPC-2141 / Wheeler 闭式解，几个百分点以内，属估算不是场解），并反过来解出真正能到 50 Ω 的线宽：

```
$ pcbk stackup build/r3_routed.kicad_pcb
width               Z0        vs 50Ω
0.150            149.8          +100
0.200            141.4           +91
0.300            128.7           +79

50 Ω single-ended: 2.888 mm wide
```

2.9 mm 的线不实用，这不是公式的问题，是叠层的问题。同样一份文件按四层算（地平面在顶层下面 0.2 mm）：

```
$ pcbk stackup build/r3_routed.kicad_pcb --layers 4
0.200             66.6           +17
0.300             54.0            +4
50 Ω single-ended: 0.339 mm wide
```

0.339 mm 正是常规四层板走的宽度——这就是四层的理由，用一条曲线和一条实测宽度说清楚，比"建议四层"有用。

### 分区：`region` 和 `group`

线长目标函数表达不了一件事：**这块电路应该待在那个角**。USB 前端必须贴着连接器，LDO 必须挨着电源入口，两个按键得放在拇指够得着的地方。这些都不是"更短的网"，是地理约束。交给纯线长优化，它会用一个毫米的收益把它们换掉，于是自动布局排出来的板子，做过硬件的人一眼就认不出。

```
region usb 6 44 38 68
group usb J1 U2 R3 R4

region power 64 44 96 68
group power U3 C7 C8 R5 R6 R7 D1 D2
```

`region` 是一个矩形围栏（板坐标 mm，Y 向下，和 `part @ x y` 同一套），`group` 把器件归进去。一个器件只能属于一个组，组名必须对应一个已定义的 region，否则直接报错——静默忽略是更坏的结果，板子看起来正常，唯独用户要求的那件事没做。

行为是硬约束，不是偏好：

- **围栏内自由，围栏外禁止**。器件先被装进矩形，用行式装箱（按面积降序、行内垂直居中、行与行之间均匀拉开），再在矩形内做一次短退火优化线长。出界候选直接丢弃，不是罚分。
- **矩形变成障碍**。围栏之外的器件绕着它排，不会把一颗去耦电容丢进别人的房间。
- **成排的围栏当作条带切分**。三个 region 沿板底排开时，自由区在它们上方结束——否则主芯片会被居中到条带正中，再被合法化推开，看起来像是约束把布局搞坏了。
- **装不下就报错**。区域太小会打印 `region X is too small for its N parts`，那些器件退回开放式布局，而不是悄悄挤出边界。

顺带修掉的两个真问题：

1. **区域内的退火是相对初始位置抖动，不是从上一步继续走**。原先 4000 步累积随机游走会把排好的一行器件拖成一列，贴着芯片右侧的焊盘——DRC 不报，但视觉上就是"挤成一坨"。
2. **坐标取整从 0.5 mm 改成 0.1 mm**。焊盘间隙 PAD_GAP 是 0.6 mm，两个相邻器件各被四舍五入 0.25，间隙就没了，实测出现过 −0.05 mm 的负间距。0.1 mm 网格最多吃掉 0.1。

实测 `examples/esp32dev_regions.nl`：27 器件 / 156 pad / 42 net，同一份电路去掉全部坐标后加四个分区，DRC 0 violation（含丝印压焊盘清零），布局 0.5 秒。`examples/esp32dev.nl` 是同一个电路的手写坐标版，可以直接对比。

![分区前后](docs/zones_compare.png)

*左：无分区自动布局，器件贴着芯片排成一条竖线。右：四个分区，USB、按键、电源各归一位，主控和它的外围器件聚成一块。*

词源上这不是新东西：IC 布局里叫 **fence region**（DREAMPlace 从 ICCAD 2020 起支持），PCB 侧 Altium 叫 **Room**。pcbk 之前没有这个能力，KiCad 也还没有（官方 issue #9618 从 2021 年开到现在的替代方案是手工 "Pack and Move Footprints"）。

### 布局后端

`build` 默认走上面那套走廊布局。想换全局优化的结果，可以交给 [boardc](https://github.com/owahltinez/boardc)——Rust 写的无界面 PCB 编译器，MIT。

```
cargo install boardc --root .tools/boardc
bash scripts/boardc_build.sh examples/esp32dev.nl build/esp32
```

`scripts/boardc_place.py` 把网表变成 boardc 的 spec，锁住连接器（`BOARDC_LOCK="J1 J2 J3"` 可改），跑 `boardc place --floorplan`，再把 x/y/旋转写回网表。坐标要换算：boardc 用 nm 加 Y 向上，pcbk 用 mm 加 Y 向下。

两条约束值得说：

- **只给真去耦电容加邻近约束**。两脚、一脚 GND、一脚电源的，绑到驱动那条电源的芯片上（3mm）。第一版给所有两脚器件都加了，结果整块板挤进 U1 左上角——wirelength 本身就在收拢器件，再叠一条"靠近"只会收得更狠。
- **晶振单独绑主芯片**（6mm）。它只连负载电容和地、不连芯片，光靠线长放不动它，会掉到板角。

实测同一份 ESP32 网表（27 器件 / 156 pad / 42 net）：DRC 0 error、2 条丝印压焊盘 warning，布局本身 0.46 秒。

![两种布局](docs/placer_compare.png)

*左：走廊布局；右：boardc floorplanner。右边收得更紧，但两者下半块板都空着。*

这个对比暴露了根子：HPWL 类目标函数的最优解就是往连接中心收敛，和"铺满板面"是相反方向。手写坐标好看，是因为人把"CH340 挨 USB-C、LDO 挨电源入口、排针按功能分组"这些电路常识编码了进去。自动布局要接近手工水平，缺的不是更快的布线器，是这些人为约束——下一步是让网表能声明分组和区域，布局器按区域放。

### 两层怎么分工

先说结论：**GND 不进 DSN 的 network**。铺铜已经把它每一只脚连上了，再交给布线器去连一遍，它会把半块板的空间花在几十条原地打转的短线上，那些线头停在平面中间，看着就是"布线失败"。

去掉 GND 之后 esp32 板从 151 条顶层走线降到 92 条。剩下的网络布线器优先走顶层，不够时才打孔——这本身是对的，过孔是成本和失效点，能不打就不打。所以**底层不承担信号，它就是地平面**：`pour GND both` 铺两面，缝合孔把两面钉在一起。这是双层板最常见的分工，也是这块板 0 未连的原因。

如果要求"两层都必须有信号"，那是四层板的内层走线习惯，双层板照做只会让回流路径变长。

### 收尾

布线器不保证收干净。跑完 200 轮协商，常见的是某几个网络停在离焊盘一两毫米的地方——板上看着布完了，电气上是断的。`import-ses` 之后跑两件事：

- **过孔缝合**：上下两层走线端点坐标完全重合却没有过孔（布线器把最后一跳留在了另一层），补一个。只认严格重合，差一点的一律不缝，免得把真断口盖住。
- **短头补线**：焊盘边上 3mm 以内的同网络走线端点，直线连过去，前提是这条线离别的网络都够远。远的缺口不补，打印成 warning ——那是布局问题，画一条长直线只会把看得见的缺陷变成看不见的短路。

补线本身踩过一个坑：脑子里只有"两个同网络端点，连起来"，忘了看**层**。排针扇出的头都在 `B.Cu`，桥接却写死在 `F.Cu`，于是每补一处就多出一根两面都不挨着的浮空短线——连通性检查里正好是"dangling"。修法是端点带上层号、只桥两边共同所在的那一层（过孔算全层），并且先查中途是否已有同网络铜盖住，已有就跳过。七块样板重跑后 `dangling` 全部归零。

## 样板

七块板，从入门到难，都能一条命令跑完（`bash scripts/route.sh examples/<x>.nl build/<x>` 走完整链路：build → audit → routability → dsn → 布线 → import → drc → check）：

| 板 | 网表 | 规模 | 看点 |
|---|---|---|---|
| LED 流水灯 | `examples/chaser.nl` | 28 器件 / 76 pad / 26 net，85×55 | 555 + CD4017，十路 LED 排成一行，手摆坐标 |
| ESP32 开发板 | `examples/esp32dev.nl` | 27 器件 / 156 pad / 42 net，100×70 | `fp` 自定义 38 脚模块、USB-C、SOT-223、轻触开关 |
| ESP32 分区版 | `examples/esp32dev_regions.nl` | 同上，全部坐标去掉 | 四个 fence region，布局 0.5 s、DRC 0 |
| 传感器节点 | `examples/node.nl` | 32 器件 / 124 pad / 26 net，100×75 | QFP-48 主控 + 多页原理图 |
| 官方 DevKitC 复刻 | `examples/esp32-devkitc.nl` | 26 器件 / 161 pad / 43 net，54.4×27.9 | 按 Espressif 官方 BOM 与尺寸：WROOM-32E、CP2102N、AMS1117、Micro-USB、2×19 排针 |
| ESP32 三路 CAN | `examples/esp32can3.nl` | 50 器件 / 273 pad / 51 net，80×60 | WROOM-32E + CP2102N/Micro-USB + 3×MCP2515 + 3×SN65HVD230 + 3×120 Ω + 3×2P 端子，双层两面铺铜 |
| ESP32-P4 三路 CAN | `examples/esp32p4can3.nl` | 38 器件 / 258 pad / 38 net，60×40 | P4 三路内置 TWAI + 3×SN65HVD230，Type-C 直连 USB HS PHY，C6 走 SDIO 供 WiFi/BLE；网表带 `stackup 4`，In1 做 GND 平面、In2 走信号，9 层 Gerber |
| 同上 · 双平面 | `examples/esp32p4can3-planes.nl` | 同上 | `plane In1 GND` + `plane In2 3V3`：两层内层都整层给网络，实测 0 未连、In2 只剩 2 段扇出 |

![流水灯](docs/chaser_board.png)

*LED 流水灯：上半区时基与计数器，下半区一排限流电阻对齐一排 LED，四角 M3 安装孔。*

![ESP32 开发板](docs/esp32_board.png)

*ESP32 开发板：模块 38 pad 分列两侧，USB-C 落在底边中间，AMS1117 与两颗轻触开关在右下。*

### 官方 DevKitC V4 尺寸复刻

`examples/esp32-devkitc.nl` 不是自拟板：轮廓 54.4×27.9 mm（含天线）、板体 48.26×27.94、两排 2×19 排针、2.54 mm 栅格，器件按官方原理图取 WROOM-32E、CP2102N、AMS1117-3.3、Micro-USB、两颗 S8050 做自动下载、EN/BOOT 按键，阻容 0402/0805。

![DevKitC 正面](docs/devkitc_front.png)
![DevKitC 背面](docs/devkitc_back.png)

*官方尺寸复刻板：正面布器件与走线，背面是底层走线加一片地铜。模组占右半边，USB 在左端，排针沿上下两缘。*

```bash
pcbk build examples/esp32-devkitc.nl -o build/devkitc.kicad_pcb
pcbk dsn   build/devkitc.kicad_pcb -o build/devkitc.dsn
fastroute  -de build/devkitc.dsn -do build/devkitc.ses -mp 40 --max-time 60
pcbk import-ses build/devkitc.kicad_pcb build/devkitc.ses -o build/devkitc_routed.kicad_pcb
```

实测：26 器件 / 161 pad / 43 net，`audit` 140 脚全在板上，`routability` 每个焊盘都有出线，`drc` 0 error，`check` **43 网络 0 未连**、0 幽灵铜、**0 悬空端点**。布线结果 439 段 + 62 过孔（其中 24 个是铺地缝合孔），两面各一块 `pour GND` 拆成 13 个填充岛。BOM 15 行 26 器件，与网表一致；Gerber 7 层 + 钻。

这块板暴露了两个**同封装豁免掩盖的错**，都写在本仓库的焊盘定义里，值得单列：

- QFN-28 的上下两排焊盘被写成 0.9×0.25（沿 x 长、沿 y 窄），而它们本该是 0.25×0.9。相邻焊盘横向重叠 0.4 mm，DRC 不报——同一封装内的焊盘对本来就不做间距检查，这是包络几何的职责。布线器却因此永远扇不出上排的 5V/3V3，跑 200 轮仍剩 2 条未连。
- ESP32 模组 38 个焊盘同理被写成 1.7×0.9，相邻 pad 重叠 0.43 mm，`routability` 把整排记成墙。

改对长宽后，同一份网表、同一套坐标，从"3 条未连、110 条布线器自认修不好的违规"变成"0 未连、0 违规"。教训：**同封装豁免只该用于真实固定的包络**，写错的长宽拿它当挡箭牌，会把几何错误藏到布线阶段。

样板板的坐标都是手写的——这是刻意的，样板要当"正确长什么样"的参照。自动布局见上面一节：能出 0 未连的板，但摆位精度不如人。

七块样板重跑后都是 **0 未连、0 悬空端点**：布线器收尾时留下的半截线由 `import-ses` 自己接上，见下面"收尾"。


### ESP32 三路 CAN 开发板

`examples/esp32can3.nl`：80×60 mm、双层、两面铺 GND、四角 M3 安装孔。主控 WROOM-32E，CP2102N + Micro-USB 管串口与自动下载，三路 CAN 各由一颗 MCP2515（SPI 转 CAN，配 8 MHz 3225 晶振）+ 一颗 SN65HVD230 收发器 + 120 Ω 终端 + 2P 螺钉端子组成。三路共用 SPI（SCK=IO18、MISO=IO19、MOSI=IO23），CS 分别是 IO5 / IO17 / IO16，INT 分别是 IO34 / IO35 / IO32；其余没被占用的 GPIO 从 1×15 排针引出。MCP2515 的 RESET 直接接 3V3，省掉一路复位上拉。

三条通道按 y = 12 / 30 / 48 三条水平带排布，每带从左到右是 MCP2515、8 MHz 晶振、收发器、120 Ω、端子。SPI 总线从模组右侧扇形展开，直接进入第一列 MCP2515，通道之间不交叉。

![三路 CAN 正面](docs/esp32can3_F.png)
![三路 CAN 背面](docs/esp32can3_B.png)

*80×60 三路 CAN 板：左半是模组、USB、串口、电源和自动下载，右半是三条等高的 CAN 通道带，背面承接第二层走线。*

![三路 CAN 3D](docs/esp32can3_3d.png)

```bash
python3 scripts/gen_esp32can.py            # 生成 examples/esp32can3.nl
pcbk build examples/esp32can3.nl -o build/can3.kicad_pcb
pcbk dsn   build/can3.kicad_pcb -o build/can3.dsn
fastroute  -de build/can3.dsn -do build/can3.ses -mp 32 --max-time 120
pcbk import-ses build/can3.kicad_pcb build/can3.ses -o build/can3_routed.kicad_pcb
```

实测：50 器件 / 273 pad / 51 net，`audit` 214 脚全在板上，`routability` 273 个焊盘全部可出线，`drc` 0 error，`check` **51 网络 0 未连**、0 幽灵铜、0 悬空端点；873 段走线 + 141 过孔（其中 56 个 GND 缝合孔），102 段由 `import-ses` 桥接。BOM 24 行 50 器件，Gerber 7 层 + 钻，`panel` 2×2 出 172×132 mm 拼板。

这块板也把自动布局的边界露出来了：50 个器件的网表交给 SA 摆，SA 会把 CP2102N 和第一颗 MCP2515 压到模组焊盘上——14 条 CLEARANCE、最深 −0.535 mm，另有 8 个焊盘被围死。结构性的位置（模组、USB、三条通道、端子、电源电容、自动下载区）只能由人写死，剩下的阻容再交给 SA。写死之后 DRC 一次过，布线器一次收满分。

### ESP32-P4 + C6 三路 CAN（60×40）

上一块三路 CAN 板用 MCP2515 走 SPI 转 CAN，每帧都要过一趟 SPI，吞吐被卡在 SPI 时钟和芯片内部 3 个发送缓冲上。这块换掉整套架构：

- **ESP32-P4 自己就有 3 个 TWAI 控制器**，三路 CAN 直接由硬件 CAN 外设驱动，只留 SN65HVD230 收发器。TWAI 只支持 ISO 11898-1 经典帧，FD 帧会被当错误。
- **P4 内置 USB 2.0 高速 OTG PHY**，USB_DM/DP 直连 16-pin Type-C，配 USB Serial/JTAG 就能烧录和串口，CP2102N、自动下载三极管那一对全部去掉。
- **P4 没有射频**，WiFi 6 / BLE 由 ESP32-C6（QFN40 5×5）承担，走 4-bit SDIO 挂在 P4 的 SDHOST 上。

板 60×40 mm、四角 M2 安装孔；`examples/esp32p4can3.nl` 里带着 `stackup 4`，所以默认出的是四层板——把那一行删掉就退回两层（同一份排版与网表）。排版是分区写死：Type-C 在左缘，P4 居中偏左，C6 在右中，三路 CAN 按 y=8/20/32 三条水平带排在右侧，两颗 40 MHz 晶振各贴自家芯片，底部一条横排收 22 Ω / CC 下拉 / 去耦 / 指示灯。

![P4 三路 CAN 正面](docs/p4can3_4l_F.png)
![P4 三路 CAN 背面](docs/p4can3_4l_B.png)

*60×40 四层三路 CAN 板：左缘 Type-C、中间 P4、右中 C6，右侧三条等高的 CAN 通道带。外层只剩扇出与几段短线，密集走线在内层。*

![P4 三路 CAN 3D](docs/p4can3_4l_3d.png)

```bash
python3 scripts/gen_p4can3.py                # 生成 examples/esp32p4can3.nl
pcbk build examples/esp32p4can3.nl -o build/p4can3.kicad_pcb
pcbk dsn   build/p4can3.kicad_pcb -o build/p4can3.dsn
fastroute  -de build/p4can3.dsn -do build/p4can3.ses -mp 32 --max-time 120
pcbk import-ses build/p4can3.kicad_pcb build/p4can3.ses -o build/p4can3_routed.kicad_pcb
```

实测（四层）：38 器件 / 258 pad / 38 net，`audit` 258 个焊盘全部在板上且挂对网络，`routability` 258 个焊盘全部可出线，`drc` 0 error，`check` **38 网络 0 未连**、0 幽灵铜、0 悬空端点，450 段走线 + 80 过孔。两层版同一份网表是 998.93/1000 且留 1 根没布完。BOM 23 行 38 器件，Gerber 7 层 + 钻。

这块板踩到三个坑，两个是本仓库自己的：

1. **Type-C 焊盘长宽又写反了**。0.3×1.2 的长边落在 0.5 mm 间距方向上，相邻焊盘直接重叠 0.7 mm。同封装焊盘对不做间距检查，DRC 一片绿，布线器却一个焊盘都连不上——12 个 pad 全被记成"blocked by pins"。16P 的真实焊盘是 0.7×0.3，长边沿 x 朝外。
2. **QFN 焊盘分布写错**。0.4 间距、26 个焊盘要占 10 mm，起始点该是 −5.0；写成 −2.6 后整排焊盘挤到 +7.4，越过本体、压到旁边的阻容。
3. **导出的 DSN 里 `outline` 被布线器当成 keepout**，不是注释。闭合框把元件内部整块封死，焊盘全在框里的器件（Type-C 就是）一个都扇不出来。现在 `dsn` 不再输出元件 outline，只给焊盘几何；旧的三块样板重跑仍然 0 未连。

局限：QFN104 的 0.4 mm 间距在两层板上是靠"外圈扇出 + 底层绕"硬撑出来的——四层版见下一节，换成"内层走线 + In1 整层地"就没有这个压力；网表里的管脚序号是排版占位，投板前要按 P4 datasheet 表 2-1 重新映射。

### 四层板：`stackup 4`

同一块 P4 板，网表里加一行 `stackup 4`，整条链路就换成四层：

```bash
pcbk build examples/esp32p4can3.nl -o build/p4can3_4l.kicad_pcb   # 网表里已有 stackup 4
pcbk dsn   build/p4can3_4l.kicad_pcb -o build/p4can3_4l.dsn
fastroute  -de build/p4can3_4l.dsn -do build/p4can3_4l.ses -mp 128 --max-time 180
pcbk import-ses build/p4can3_4l.kicad_pcb build/p4can3_4l.ses -o build/p4can3_4l_routed.kicad_pcb
pcbk drc   build/p4can3_4l_routed.kicad_pcb
pcbk check build/p4can3_4l_routed.kicad_pcb
pcbk gerber build/p4can3_4l_routed.kicad_pcb -o build/p4can3_4l_gerber
```

层不再是一个布尔量。`Track.layer` 是 `0 = F.Cu / 1 = In1.Cu / 2 = In2.Cu / 3 = B.Cu`，两层板里只会出现 0 和 3，行为和旧版逐位相同——三块两层样板重跑后仍是 51 / 43 / 38 网 0 未连。

**内层的分工由网表决定**。`plane In1 GND` / `plane In2 3V3` 把某一层整层交给一个网络，`dsn` 相应声明为 `(type plane)`，布线器不再往这层走线；没写就退回默认（In1 铺 GND、In2 走信号）。同一块 P4 板实测两种配置都能 0 未连：默认版 450 段 + 80 过孔，双平面版（In1=GND、In2=3V3）452 段 + 115 过孔、In2 只剩 2 段扇出。

```
(layer In1.Cu (type plane) (property (index 1) (net GND)) ...)
(layer In2.Cu (type signal) (property (index 2)) ...)
```

布线器认这个声明。实测这一版的三层信号分布是 F.Cu 209 段、In2.Cu 30 段、B.Cu 5 段，In1 一段都没有——平面被保住了，密集的水平走线全落到内层 2。

结果：**0 unrouted**，布线器 999.28/1000；`import-ses` 得到 504 段走线 + 80 过孔，`drc` 0 违规，`check` **38 网络 0 未连**。两层版同样的网表是 998.93/1000 且留 1 根没布完，差别就在这里。

制造文件从 7 层变 9 层：`In1_Cu.g2`、`In2_Cu.g3` 插在顶层和底层之间，`%TF.FileFunction` 按真实堆叠编号（四层时底层是 `Copper,L4,Bot`）。

内层平面由 `fill` 自己算，不走 KiCad。这里有个必须处理的细节：内层没有任何表面焊盘，铺铜的"种子"只能来自**缝合过孔**——没有它们，洪泛填充一个格子都填不出来，平面会是空的。填出来的铜写成 `filled_polygon`，KiCad 打开就是已经填好的状态。

叠层报告也跟着变：

```
$ pcbk stackup build/p4can3_4l_routed.kicad_pcb
stackup  4 layers, 1.60 mm, FR4 er 4.2, 0.035 mm copper
F.Cu    copper   0.035 mm
prepreg FR4      0.200 mm
In1.Cu  copper   0.035 mm
core    FR4      1.060 mm
...
50 Ω single-ended: 0.339 mm wide
inner layers are stripline, 1.060 mm between the two planes
50 Ω inner trace: 1.390 mm wide
```

两层 1.6 mm 板上 0.15 mm 线是 149.8 Ω，四层板表层同样 0.15 mm 是 54 Ω——外层下面只剩 0.2 mm prepreg，这才是四层真正买到的东西，不只是多两层走线。

内层可以单独看：`pcbk svg <pcb> -o in1.svg --layer In1`（`In2` 同理），平面、反焊盘、过孔一眼能分清。

![四层正面](docs/p4can3_4l_F.png)
![四层 In1 地平面](docs/p4can3_4l_In1.png)

*左：四层版正面，只剩扇出和短线；右：In1 整层 GND 平面，孔位与反焊盘以外全是铜。*

写这段时抓到的一个真问题：Gerber 的铺铜原来是"整块铜 + 只挖焊盘"，同层的信号走线没有挖。两层板上信号线和铺铜叠在一起，Gerber 里就是短接——KiCad 打开是好的（zone 会自己填），投板文件是坏的。现在同层异网的走线和过孔按"线宽 + 两侧间距"擦除，和 `fill` 的口径一致。

## 端到端案例

![布线后的板](docs/node_board.png)

*`examples/node_routed.kicad_pcb`：金顶层、蓝底层、白圈过孔，KiCad DRC 0 违规 0 未连。*

`examples/node.nl` 是一块能拿去投板的完整设计：STM32G071（QFP-48）+ LDO + 8 个去耦 + 4 路 LED + 4 路按键 + USB + 晶振 + 排针，100×75mm，26 个网络。

```bash
pcbk sch  examples/node.nl -o build/node.kicad_sch --pages auto   # 2 页
pcbk build examples/node.nl -o build/node.kicad_pcb
scripts/route.sh examples/node.nl build/node
```

自动分页成 2 页（主控与去耦 / 按键 LED 接口），从顶层导出网表 26 网络 89 引脚与输入一字不差。

## MCP

Agent 不需要点鼠标，它需要能调的函数。`pcbk mcp` 起 stdio JSON-RPC 服务，四个工具，schema 3097 字节（约 860 token）：

| 工具 | 入参 | 作用 |
|---|---|---|
| `pcb_build` | `netlist` `output_path` `schematic_path?` | 网表 → 板文件，返回 DRC 摘要 |
| `pcb_drc` | `path` `clearance?` | 任意板文件跑规则检查 |
| `pcb_inspect` | `path` | 读板结构 |
| `pcb_export` | `path` `format` `output_dir` | gerber / drill / bom / position |

```json
{
  "mcpServers": {
    "pcbk": { "command": "/absolute/path/to/pcbk", "args": ["mcp"] }
  }
}
```

工具面跟二进制走：`pcbk mcp-schema` 打印的就是 `tools/list` 的返回，改代码就得改它，不会漂移。

## 实测

| 指标 | 数值 |
|---|---|
| 二进制 | 955 KB（977680 字节） |
| MCP schema | 3097 字节 / 约 860 token |
| 样板板 | 8 器件 / 26 焊盘 / 8 网络，3.6 ms |
| 端到端 | 27 器件 / 156 焊盘 / 16 网络，80×52mm，约 120 ms（含双层铺铜与缝合孔） |
| 确定性 | 同输入两次构建 sha256 一致（`fb75b246f8907ea2…`） |
| 测试 | `cargo test` 70 项全绿 |
| 自检 | `selfcheck.sh` 9 组，不需要 KiCad |
| 官方对账 | KiCad 8.0.9 DRC 0 违规 0 未布线 |
| 封装校准 | 6 种封装（2–32 脚）最大偏差 0.000 mm |
| Gerber 对账 | 7 层 + 钻孔逐对象一致 |

## 验证口径

**运行时不依赖 KiCad**：源码里没有一处 `Command::new("kicad-cli")`，所有几何（铺铜、热焊、Gerber、SVG、坐标文件）都是自己算的。

KiCad 只出现在 `scripts/verify.sh`，那是**对账套件**——专门拿官方引擎当裁判。被测对象自己给自己打分没有意义。

三层验证，从轻到重：

```bash
bash scripts/selfcheck.sh      # 只要二进制，9 组检查，14 项断言
cargo test                     # 52 项：S-expr 往返、封装几何、非法输入、字节确定性、DRC 正负例
bash scripts/verify.sh         # 需要 KiCad 8.0.9，九用例 A–I 逐对象对账
```

```bash
$ bash scripts/selfcheck.sh
...
SELF-CHECK PASSED (no KiCad needed)
```

`verify.sh` 九个用例里最关键的三个：

| 用例 | pcbk | KiCad 官方 | 结论 |
|---|---|---|---|
| 合规板（8 器件） | 0 违规 | 0 几何违规 | 一致 |
| 0.1mm 焊盘间距 | `CLEARANCE measured=0.100` | `clearance actual 0.1000 mm` | 零误差 |
| Gerber 七层（四层九层）+ 钻孔 | 逐对象坐标 | 逐对象坐标 | 全 match |

官方报告里仍会出现 `lib_footprint_issues`（封装库未注册）和 `unconnected_items`（未布线，本就不做），两者都不属于几何规则。

**已知差异**：KiCad 默认 netclass 间距 0.20mm，pcbk 默认 0.15mm。这是配置口径不同，不是计算分歧，实操时应把 netclass 调成与板厂工艺一致。

## 架构

```
src/sexpr.rs          L0  S-expression 解析/写出（KiCad 格式底座）
src/board.rs          L0/L2 .kicad_pcb 写出 + 回读（可读任意 KiCad 文件）
src/footprint.rs      L1  参数化封装合成 + pad 几何
src/model.rs          L1  网表解析、输入校验、行式自动布局
src/schematic.rs      L1  .kicad_sch 生成 + .kicad_sym 导出
src/drc.rs            L2  几何/工艺规则引擎
src/viz.rs            L2  SVG 目检渲染
src/zone.rs           L2  铺铜轮廓、挖空、热焊盘、孤岛
src/fill.rs           L2  栅格填充 → 边界环（写 filled_polygon）
src/gerber.rs         L3  Gerber (RS-274X) + Excellon
src/lib_export.rs     L3  .kicad_mod + fp-lib-table
src/manufacturing.rs  L3  BOM / 坐标文件
src/outline.rs        L3  板框几何（直线 + 圆角弧），板与 Gerber 共用
src/dsn.rs            L3  Specctra DSN 导出
src/ses.rs            L3  Specctra SES 回读
src/mcp.rs            L4  MCP 工具面 + stdio server
```

分层规则和提交约定见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 不做的事

- **不布线**。自动布线器的复杂度远大于本项目全部代码，硬做只会得到不可信的结果。
- **不验证电气正确性**。电源完整性、EMC、去耦够不够，机器判不了。DRC 报告尾部每次都打印这句免责。
- **封装对齐的是官方库，不是实物**。六种封装对官方库零偏差，但官方库本身是通用推荐值；某些厂商的 land pattern 建议可能差 ±0.1mm，关键器件请用 datasheet 复核。

## 还缺什么

`docs/roadmap.md` 按层列了完成度和实测数据。当前明确未做：多点网络无 T 形分支（全用 label）、符号只有 passive 电气类型、无层次化 sheet pin、圆角焊盘按矩形算、多 zone 与内层负片平面未做、布局是行式贪心（试过二维装箱，数据更差，见 design-notes）。

## 文档

| 文件 | 内容 |
|---|---|
| [docs/design-notes.md](docs/design-notes.md) | 推导、失败记录、参数怎么定的 |
| [docs/roadmap.md](docs/roadmap.md) | 分层进度、实测对照表 |
| [SKILL.md](SKILL.md) | 给 Agent 用的调用说明 |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 三条硬约束、代码分层、提交风格 |
| [CHANGELOG.md](CHANGELOG.md) | 版本变更 |

MIT。