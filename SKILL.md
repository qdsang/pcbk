---
name: pcbk
description: 用声明式网表生成 KiCad 板文件并做几何 DRC。当用户要求"不装 EDA 出板"、"用脚本生成 PCB"、"检查板子能不能投产"、或需要把电路描述批量转成 .kicad_pcb 时使用。不用于布线、不用于生成 Gerber、不判断电气正确性。
---

# pcbk

把网表编译成 `.kicad_pcb`，并给出可判定的 DRC 结论。无 GUI、无 license、单文件二进制 517KB。

## 什么时候用

- 用户要"不安装 EDA 软件"就产出一块板
- 要把一组器件/网络批量转成板文件（CI、批量生成、模板化）
- 要对已有 `.kicad_pcb` 做几何/工艺预检（间距、板边、环宽、孔径）
- 需要确定性输出：同输入必须字节一致，能 diff、能进版本库

## 什么时候不要用

- 需要自动布线 —— pcbk 不布线，只做布局和检查
- 需要 Gerber/钻孔/坐标文件 —— 未实现，调用会返回 `NOT_IMPLEMENTED`
- 需要判断电路能不能工作 —— 只做几何与工艺，不碰电气正确性
- 需要精确复刻某颗料的官方封装 —— 当前封装由公式合成，未经实测校准

## 四个工具

| 工具 | 作用 |
|---|---|
| `pcb_build` | 网表 → `.kicad_pcb`，顺带回 DRC 摘要 |
| `pcb_drc` | 对已有板文件跑规则检查，返回结构化 violations |
| `pcb_inspect` | 读出板结构：尺寸、器件、焊盘、网络 |
| `pcb_export` | 仅 `kicad_pcb` 可用；其余返回未实现 |

## 网表语法

```
board <宽> <高> [厚度]
part <位号> <值> <封装> [@ <x> <y> [旋转角度]]
net <网络名> <位号>.<脚号> ...
```

要点：

- 不写 `@` 坐标就走自动布局（先分行、再行内均布、行间均布），结果可复现。
- 一个焊盘只能属于一个网络，冲突会直接报错并给出行号。
- 脚号必须落在封装的实际焊盘数范围内。
- `#` 开头是注释。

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
6. 交付前必须说明：DRC 只覆盖几何与工艺，电气正确性仍需人工复核。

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
- 没有用官方 `kicad-cli` 验证过加载，只用了第三方 `kiutils` 交叉解析。
- 布线、Gerber、3D、原理图全部不在范围内。