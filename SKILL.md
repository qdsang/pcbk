---
name: pcbk
description: 用声明式网表生成 KiCad 板文件、做几何 DRC、导出 Gerber/钻孔，并提供 MCP stdio 服务。当用户要求"不装 EDA 出板"、"用脚本生成 PCB"、"检查板子能不能投产"、"把网表变成能投板的制造文件"时使用。不用于布线、不判断电气正确性。
---

# pcbk

把网表编译成 `.kicad_pcb`，给出可判定的 DRC 结论，并导出制造文件。无 GUI、无 license、单文件二进制 955 KB。

## 什么时候用

- 用户要"不安装 EDA 软件"就产出一块板
- 要把一组器件/网络批量转成板文件（CI、批量生成、模板化）
- 要对已有 `.kicad_pcb` 做几何/工艺预检（间距、板边、环宽、孔径）
- 需要确定性输出：同输入必须字节一致，能 diff、能进版本库

## 什么时候不要用

- 需要自动布线 —— pcbk 不布线，只做布局和检查
- 需要 xlsx 格式的 BOM —— 只出 CSV，且不打算改
- 需要判断电路能不能工作 —— 只做几何与工艺，不碰电气正确性
- 需要精确复刻某颗料的官方封装 —— 封装是按 IPC-7351 公式合成的，六种规格对 KiCad 官方库零偏差，但不是逐颗料的库

## 四个工具

| 工具 | 作用 |
|---|---|
| `pcb_build` | 网表 → `.kicad_pcb`，顺带回 DRC 摘要；传 `schematic_path` 同时出 `.kicad_sch` |
| `pcb_drc` | 对已有板文件跑规则检查，返回结构化 violations |
| `pcb_inspect` | 读出板结构：尺寸、器件、焊盘、网络 |
| `pcb_export` | 导出 Gerber 七层 + 钻孔、BOM、坐标文件；其余格式明确报错 |

## 网表语法

```
board <宽> <高> [厚度] [r<圆角半径>]
part <位号> <值> <封装> [@ <x> <y> [旋转角度]]
net <网络名> <位号>.<脚号> ...
```

要点：

- 不写 `@` 坐标就走自动布局（先分行、再行内均布、行间均布），结果可复现。
- 一个焊盘只能属于一个网络，冲突会直接报错并给出行号。
- 脚号必须落在封装的实际焊盘数范围内。
- `#` 开头是注释。
- 圆角写成 `board 40 30 1.6 r3`，半径必须 `0 <= r <= min(宽, 高) / 2`，超出直接报错。
- 铺铜写成 `pour GND top`（或 `bottom` / `both`）。GND 焊盘用 4 条辐条热焊盘连接，非 GND 焊盘按 0.3mm 外扩挖空。
  `filled_polygon` 由 pcbk 自己在 0.2mm 栅格上算好，不需要在 KiCad 里按 B 重填；Gerber 与板文件用的是同一份填充。
- 位号重复会直接报错（`DUPLICATE_REF`）；板子太挤导致位号压到焊盘会报 `SILK_OVER_PAD` 警告。

示例：

```
board 40 30
part U1 STM32G071 soic:8:p1.27:w5.4:l0.5
part R1 10k 0603
part J1 SWD hdr:2x3
net GND U1.4 R1.2 J1.2
net 3V3 U1.8 J1.1
```

## 封装语法

```
0402 | 0603 | 0805 | 1206
soic:<脚数>:p<间距>:w<跨距>:l<引脚宽>     例 soic:8:p1.27:w5.4:l0.5
qfp:<脚数>:p<间距>:w<引脚宽>:bx<体宽>:by<体高>
hdr:<行>x<列>
```

跨距 `w` 指两排焊盘的中心距，不是本体宽度。

## 工作流

1. `pcb_build` 出第一版，看 DRC 是否 PASS。
2. 有 `PART_OUTSIDE` → 板框太小，加大 `board` 或给显式坐标。
3. 有 `CLEARANCE` → 器件挨太近，调显式坐标或缩小封装。
4. `pcb_inspect` 核对器件数、网络数是否与预期一致。
5. 需要人看布局时出 SVG：`pcbk svg out.kicad_pcb -o out.svg`。
6. 需要给人看或签字，`pcb_build` 传 `schematic_path`（或命令行 `pcbk sch`）出原理图。别反向操作：原理图是产物，网表才是输入。
   想让 ERC 不报 `lib_symbol_issues`，先跑一次 `pcbk symlib <netlist> -o <dir> --install` 注册符号库（全局表，绝对路径）。
   器件多到一页放不下，加 `--pages <每页器件数>`，-o 那个文件变成顶层，页面文件是 `<stem>_pN.kicad_sch`。跨页网络自动用 global label。
7. 要投板时 `pcb_export` 出 Gerber，默认阻焊每边扩 0.05mm，板厂要求 0.1 就用 `--mask-expand 0.1`。
   贴片要 BOM 和坐标：`pcb_export` 传 `format: "bom"` / `"position"`，坐标文件与 KiCad 官方逐字节一致。
8. 交付前必须说明：DRC 只覆盖几何与工艺，电气正确性仍需人工复核；未布线网络属预期。

## 作为 MCP server 运行

```
pcbk mcp        # JSON-RPC 2.0 over stdio，一行一个 JSON
```

支持 `initialize`、`tools/list`、`tools/call`、`ping`。客户端配置里直接写这条命令即可。
`pcbk mcp-schema` 只打印 schema，用于检查工具面大小。

## 输出契约

`pcb_drc --json` 返回：

```json
{
  "ok": false,
  "errors": 1,
  "violations": [
    {"rule": "CLEARANCE", "severity": "error", "at": "R1.2 <-> R2.1",
     "measured": 0.15, "required": 0.15, "message": "..."}
  ]
}
```

`ok` 为 `false` 时进程退出码为 1，可直接用于 CI 门禁。

## 已知边界

- KiCad 8 文件格式（version 20240108）；更早/更晚版本未验证。
- 生成的文件与 KiCad 8.0.9 逐项对账过：DRC、Gerber 七层、钻孔、BOM、坐标文件、原理图网表往返、ERC。
- 运行时不依赖 KiCad。`scripts/selfcheck.sh` 只用一个二进制跑 9 组自检，裸机可用；`scripts/verify.sh` 是对账套件，需要 KiCad 当独立裁判。
- 不布线：路由交给外部布线器（DSN 出去、SES 回来），pcbk 只负责两端格式。
- 不判断电气正确性：DRC 只覆盖几何与工艺。
- 不做 3D、不做多 zone/内层负片平面（四层板未支持）。
- 原理图上多点网络全是 label，没有 T 形分支；符号统一 passive 电气类型，ERC 的电源/输出冲突查不出来。