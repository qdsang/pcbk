# pcbk

无界面、确定性的 PCB 构建器。一条命令把声明式网表编译成 KiCad 板文件，并给出可判定的 DRC 结论。

```
netlist.nl  ->  placed board  ->  .kicad_pcb  ->  DRC report / SVG preview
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
| 二进制体积 | 725 KB（无外部动态库） |
| MCP 工具 schema | 2597 字节 / 约 721 token，4 个工具 |
| 样板板构建 | 8 器件 / 26 焊盘 / 8 网络，8068 字节，1.33 ms |
| 确定性 | 同输入两次构建 sha256 完全一致（`4d1bceb1035969b0…`） |
| 单元测试 | 38 项全部通过 |
| 第三方解析 | kiutils 独立读取成功，网络连接 8/8 与网表一致 |
| 官方验证 | KiCad 8.0.9 `kicad-cli pcb drc`：**0 违规**（含库注册后、含丝印压铜检查），只剩 16 条未布线 |
| 数值对账 | 0.1mm 间距用例：pcbk `0.100` / KiCad `0.1000`，对象与数值完全一致 |
| 封装校准 | 6 种封装（2–32 脚）对官方库最大偏差 **0.000 mm** |
| Gerber 对账 | 6 层 + 钻孔，逐对象坐标与孔径尺寸与官方导出器**完全一致** |

## 用法

```bash
cargo build --release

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

# 只打印工具定义
./target/release/pcbk mcp-schema
```

### 网表格式

```
board 40 30 1.6                    # 宽 高 [厚度]
part U1 STM32G071 soic:8:p1.27:w5.4:l0.5
part R1 10k 0603                   # 不写坐标 = 自动布局
part C1 100nF 0603 @ 24 9 90       # 显式坐标 + 旋转
net GND U1.4 C1.2 J1.2
```

### 封装语法

| 写法 | 含义 |
|---|---|
| `0402` `0603` `0805` `1206` | 片式阻容 |
| `soic:<脚数>:p<间距>:w<跨距>:l<引脚宽>` | 翼形引脚，如 `soic:8:p1.27:w5.4:l0.5` |
| `qfp:<脚数>:p<间距>:w<引脚宽>:bx<体宽>:by<体高>` | 四边引脚 |
| `hdr:<行>x<列>` | 2.54mm 通孔排针 |

封装是**算出来的**，不是查库。系数不再靠猜，而是从 KiCad 官方库反推出来的（见下一节）。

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
```

生成 `out/pcbk.pretty/*.kicad_mod` 和 `out/fp-lib-table`。板文件里的封装是内嵌的，不导库也能打开；导库的意义是让 KiCad 的 `lib_footprint_issues` 消失、并支持“从库更新封装”。

注意：项目级 `fp-lib-table` 需要同目录有 `.kicad_pro` 才会被读取；命令行 `kicad-cli` 只认全局表（`~/.config/kicad/8.0/fp-lib-table`）。

## 制造文件导出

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

位号用内置单线笔画字体（`src/silk_font.rs`）渲染，字高 1.0mm、笔画 0.15mm，位于焊盘 bbox 上方 1.45mm。

不做 TrueType 轮廓填充的原因：填充字形在 Gerber 里需要 `G36/G37` 区域，而带内孔的字（A、O、R）还得再切一层 `LPC` 负片，一条路径出错就是整层报废。丝印只需要"看得见"，笔画字体是 36 个字符的常量表，零依赖、确定性强、逐笔可查。

丝印层与官方导出器的对象数不同（108 vs 147）：字体不同，笔画数天然不等，这一层不做逐对象对账，只保证官方 DRC 的 `silk_over_copper` 为 0——也就是不压焊盘。这条检查已从 `verify.sh` 的忽略列表里去掉，现在是硬性通过项。

实现细节：4.6 定标、毫米、省略前导零；Gerber 的 Y 轴相对 KiCad 取反；圆角焊盘用与 KiCad 同参数顺序的 `RoundRect` 光圈宏；创建时间戳固定为 `2026-01-01T00:00:00+00:00`，保证重复导出字节一致。

**限制**：丝印不避让器件本体（只保证不压焊盘），位号密集时会与元件轮廓重叠；板框圆角 `corner_r` 仍未接通。

## 铺铜

```
board 40 30 1.6 r3
pour GND top          # top / bottom / both
```

一块七器件的样例板，24 个焊盘、7 个在 GND 上，导出后铜皮为 **1 个 region + 17 个挖空**：非 GND 焊盘按 0.3mm 外扩挖掉，GND 焊盘实连。

<RichMediaCard>{"refs":["/home/user/Doubao/chats/38457916514252034/pcbk/docs/pour_preview.png"]}</RichMediaCard>

实现走的是 Gerber 负片：`G36/G37` 画一整块内缩轮廓（板框内缩 0.5mm，圆角同步减半径），再用 `%LPC*%` 把非 GND 焊盘挖掉，最后 `%LPD*%` 恢复。

**这里踩了一个会直接废板的坑**：负片 flash 会擦掉它下面的一切，包括已经画好的焊盘。第一版先画焊盘再挖孔，结果每个非 GND 焊盘被自己的 clearance 环整个吃掉——铜皮正确、孔正确、焊盘没了，而任何 DRC 都不会报。正确的顺序是：铺铜 → 挖孔 → 重画焊盘。

**限制（都是刻意的）**：
- GND 焊盘实连，不做热焊盘。实连电感更低、电气更好，代价是手工焊接散热快。做半吊子的热焊盘比不做更糟。
- 只支持单层单个 zone。多 zone、孤岛处理、优先级需要完整的多边形布尔库，那是另一个量级的工程。
- 板文件里写的是 `(zone ...)` 轮廓，**不含填充多边形**。KiCad 打开后按 `B` 填充即可，填充结果与我们的 Gerber 在拓扑上等价但不逐对象一致——两种合法的剖分方式。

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

`pcbk sch` 从同样的网表生成 `.kicad_sch`，用来看、来签名、来争执——不是用来当输入。输入始终是网表，原理图是它的可视化产物，方向是单向的：网表 → 原理图，绝不是原理图 → 网表。

```bash
./target/release/pcbk sch examples/pour.nl -o pour.kicad_sch
kicad-cli sch export svg --output ./svg pour.kicad_sch     # 或者直接双击打开
```

```
sch: 7 parts / 5 nets -> pour.kicad_sch  (13395 bytes)
```

连接方式用**网络标签（label）**，不画走线。这不是偷懒：原理图里连线本身就是一个布线问题，而 label 是工程师画密集图时的标准做法——同名即同网。

**验证方法**：让 KiCad 自己读回去，`kicad-cli sch export netlist` 导出的网络必须与输入网表一个不差。

```
netlist   5 nets / 19 pins match KiCad's exported netlist
```

`scripts/compare_netlists.py` 只比 ≥2 引脚的网，并剥掉 KiCad 自动加的 `/` 根前缀。为确认它不会永远通过，做过一次负面测试：把一个 label 改成 `SWDIO_X`，脚本正确报 `MISMATCH 1 net(s) differ  SWDIO: missing=['J1.3','U1.2']`。

**ERC 现状**：只剩 `pin_not_connected` 5 条，这是真实的设计事实——样板里 U1 的 5/6/7 脚和 J1 的 5/6 脚确实悬空。另有 7 条 `lib_symbol_issues`，原因是通用符号定义是内嵌在文件里的、没进全局符号表；这跟封装库那边的处理一样，正解是导出 `.kicad_sym` + `sym-lib-table`，还没做。

踩过的坑：

- 引脚端点必须落在 **1.27mm 网格**上。第一版布局的 x=45 不是倍数，ERC 报 off-grid；更糟的是某些编辑器对这种引脚静默不连接——不报错，但网表里少了。
- KiCad 8.0.9 不认识 `(embedded_fonts no)`，会 `Failed to load schematic file`。
- 引脚间距 2.54mm 打出来 label 挤成一团，改成 5.08；左侧引脚的 label 得右对齐、右侧左对齐，否则文字压住引脚号。
- 符号里的 y 轴向上，图纸 y 轴向下，引脚绝对坐标是 `Y - pin_y`。这一条弄反了，整个符号上下镜像，而 ERC 一条都不报。

![schematic](docs/schematic_preview.png)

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
- ~~不生成 Gerber/钻孔~~ 已实现（2026-12-06），六层坐标与官方导出器逐对象一致。丝印文字仍未渲染。
- **不验证电气正确性**。电源完整性、EMC、去耦是否够，机器判不了。DRC 报告尾部每次都打印这句免责。
- **封装对齐的是官方库，不是实物**。六种封装对 `kicad-footprints` 零偏差，但官方库本身是通用推荐值；某些封装厂商会给出自己的 land pattern 建议，偏差可能到 ±0.1mm。关键器件建议用厂商 datasheet 复核。

## 验证口径

- 内部：`cargo test`（15 项），覆盖 S-expr 往返、封装几何、网表非法输入、字节级确定性、DRC 正负用例。
- 外部：用 Python 的 `kiutils` 独立解析生成文件，核对器件数、焊盘数、网络连接。
- **官方引擎对账**：已安装 KiCad 8.0.9，跑通 `scripts/verify.sh`：

  | 用例 | pcbk | KiCad 官方 | 结论 |
  |---|---|---|---|
  | 合规板（8 器件） | 0 违规 | 0 几何违规 | 一致 |
  | 0.1mm 焊盘间距 | `CLEARANCE measured=0.100` | `clearance actual 0.1000 mm` | 数值零误差 |
  | Gerber 六层 + 钻孔 | 逐对象坐标 | 逐对象坐标 | 全 match |

  官方报告里仍会出现 `lib_footprint_issues`（封装库未注册）与 `unconnected_items`（未布线，本就不做），两者都不属于几何规则。

- **已知差异**：KiCad 默认 netclass 间距是 0.20mm，pcbk 默认 0.15mm。这是配置口径不同，不是计算分歧；实操时应把netclass 调成与板厂工艺一致。