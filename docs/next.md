# 待办

## 已完成（本轮）
- 符号只画网表里出现的引脚（封装 48 脚、只用 19 脚就是 19 脚符号）。
- `--pages auto` 按 A4 容量自动分页；每页都有标题栏；垂直居中并避让右下标题栏。
- 走线判定从 130 mm 收到 60 mm：横穿半张纸的线手指跟不上，交给 label。
- 符号库改为**全集生成**（70 个符号），一次安装不再因换工程而报 not found。
- QFP / SOIC 焊盘宽度按 `min(lead + 2×side, pitch − 0.2)` 收口。
- 通孔焊盘 `zone_connect 2`（实心连接），避免辐条被布线掐成一条。
- 端到端案例 `examples/node.nl`：32 器件，2 页原理图，布线后 KiCad DRC **0 违规 / 0 未布线**。
- `scripts/route.sh`：DSN → freerouting(Xvfb) → SES → ZONE_FILLER，无界面。
- Gerber 支持走线与过孔；SVG 预览画走线（顶层金、底层蓝、过孔白圈）。

## 原理图（主链完成）
- 已做：按位号画不同符号、引脚名、标题栏、纸张自适应、行内均布、`.kicad_sym` + `sym-lib-table` 导出与全局注册。
- 已做：KiCad 读回网表比对、ERC 归零（只剩真实未连接）、1.27 网格校验进 verify.sh。
- 已做：`--pages N` 分页 + 顶层层次图，跨页网络自动升为 global label，网表往返一致。
- 已做：两脚网络画正交导线，走不通才退回 label；器件顺序按连接性重排。
- 缺：多点网络没有 T 形分支，全用 label；真实原理图会给总线做一条主干。
- 缺：符号只有 passive 一种电气类型（全部 `passive line`），ERC 的电源/输出冲突检查因此不生效。
- 缺：没有层次化的 sheet pin（顶层方块上没有引脚），跨页全靠 global label。

## 铺铜
- 已做：**填充自己算，不再依赖 KiCad 的 ZONE_FILLER**（0.2mm 栅格 + 边界追踪写 filled_polygon）。
- 已做：`pcbk dsn` 自己写 Specctra DSN，`pcbk import-ses` 自己读回走线——布线链路里已经没有 pcbnew。
- 已做：KiCad DRC 复核 0 违规 / 0 未连（408 tracks / 12 vias）。
- 缺：铜边缘是 0.2mm 阶梯；圆角焊盘按矩形处理（间隙够，形状不精确）。
- 已做：热焊盘（4 条辐条 + 间隙）、孤岛移除（栅格 flood fill）。
- 缺：多 zone 与优先级、内层负片平面。
- 四层板：叠层与内层平面（内电层用负片，跟表面层不是一套逻辑）。

## 布线
- 已做：外部 freerouting 无界面布线 + KiCad 官方 ZONE_FILLER 填铜，实测 0 违规 0 未连。
- 缺：布线质量不可控——freerouting 会把走线排成一组长平行线，因为它只看 DSN，不知道器件会怎么用。
- 缺：没有约束驱动（等长、差分对、阻抗）。DSN 里可以带，但 freerouting 只认一部分。
- 已解决：`ZONE_FILLER` 和 `ExportSpecctraDSN` 都不再调用，链路末端只要 pcbk。

## 布局
- 已做：按器件包围盒贪心打包成行，行内均布、行间均分，留边距与板框。
- 缺：两行横条式布局，中间大片空地没利用，走线因此绕远。需要二维装箱而不是分行。

## 明确不做
- 交互式编辑。
- 交互式编辑。
