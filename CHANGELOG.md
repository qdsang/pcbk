# 变更记录

## 未发布

### 新增

- 网表新增 `fp <名字> <x> <y> <宽> <高> [round]`：逐 pad 定义自定义封装，pad 按出现顺序编号 1..n，上限 256。`part` 用 `fp:<名字>` 引用。模块类器件（ESP32-WROOM 的 38 个 1.27mm 焊盘、USB-C 的 0.5mm 双排、SOT-223 的散热片）靠它才能写进网表。
- 网表新增 `hole <x> <y> <直径>`：NPTH 安装孔，0.5–12mm。孔不进 BOM、不进坐标文件，只在板文件里写 `np_thru_hole`、在钻孔文件里出一刀。
- 新增两个样板：`examples/chaser.nl`（555 + CD4017 十路流水灯，28 器件 / 85×55）和 `examples/esp32dev.nl`（ESP32 开发板，27 器件 / 156 pad / 80×52）。两块板都是 **0 未连**。

### 修正

- **DSN 把焊盘坐标写成了已旋转的板坐标，布线器又按 `(place ... rot)` 转了一次。** 凡是旋转 90° 的器件（排针、竖放的插座），布线器眼里的焊盘位置与实际相差十几毫米，于是它布到"它以为的"焊盘附近就停下，回到 KiCad 就是几条断网。现在 `dsn` 与 `to_kicad_pcb` 一样按封装局部坐标输出，图片轮廓也用局部 bbox。这是 ESP32 板反复出现未连的根因。
- `import-ses` 新增**过孔缝合**（`ses::stitch_vias`）：两层走线端点严格重合却没有过孔时补一个。落在 PTH 焊盘上的不补（两个孔在一个位置，工厂会退）。
- `import-ses` 新增**短头补线**（`stitch::close_heads`）：焊盘旁 3mm 内、孤立的同网络走线端点，直线接过去，前提是这条直线离其他网络都还有余量；超过 3mm 的缺口只报 warning，不画长直线掩盖布局问题。
- KiCad 文件现在写出 `net_class`（clearance 0.15 / 走线 0.3 / 过孔 0.6-0.3）。之前没有 net class，KiCad 按默认 0.2 判，布线器按 0.2 布，浮点误差落在 0.19 就报 `clearance`。
- 相邻焊盘间距小于 0.5mm 的焊盘改用 `zone_connect 2`（实心连接）。0.5mm pitch 的 USB-C 与两侧焊盘之间塞不下两根辐条，留热焊只会被 DRC 判 `starved_thermal`，焊接时也是冷焊。
- 铺铜离边 0.5 → 0.6mm。KiCad 自己的边缘规则是 0.5，正好压线时圆角处会判违规。
- `pcbk svg` 给器件本体填了半透明底色。之前只有 pad 和一格细线框，一块本来装好的板渲染出来像散落的金色矩形。

- 带旋转的器件，`to_kicad_pcb` 写 pad 时未反旋转，读回时又转一次，同一块板在 pcbk 眼里和 KiCad 眼里方向相反。现在 pad 按封装局部坐标写出：`(at x y rot)` 交给 KiCad 自己转。
- `rotate()` 在 Y 轴向下的板坐标系里按数学方向旋转，正角度转了反方向。
- 铺铜不避让 NPTH 孔，安装孔周围留一圈铜，KiCad DRC 报 `hole_clearance`。`fill` 现在把孔当圆形障碍，半径加 clearance。
- 铺铜在板角和孔周围留下面积小于 1mm² 的孤立碎片，DRC 报 `isolated_copper`。填充后按环面积过滤。
- `pcbk svg` 不画铺铜、不画安装孔、不画器件轮廓。现在三者都画：板文件里有 `filled_polygon` 就用它，没有就按同样参数现算。
- 填充栅格 0.2mm → 0.1mm，简化容差 0.14 → 0.10；板边和孔的铜皮边缘不再有明显阶梯。`import-ses` 单板耗时 200ms → 800ms。

- `filled_polygon` 现在显式闭合（末点重复首点），与 KiCad 自己写出的格式一致。之前不闭合也能渲染，但文件不同。
- 输出路径的父目录不存在时自动创建。之前 `pcbk sch ... -o new/dir/x.kicad_sch` 直接报 `No such file or directory`。
- `sch --pages` 单页时输出 `1 page`，不再打印 `1 pages`。
- `examples/gap01.nl` 入库。它是 `verify.sh` 的固定输入，原先只在本地生成过，新克隆的仓库跑对账会在 Case B 断掉。
- 新增 `scripts/selfcheck.sh`：不需要 KiCad、freerouting、Java，只用二进制跑 9 组自证检查。
- `selfcheck.sh` 兼容 macOS 的 BSD 工具：`sha256sum` 换 `shasum -a 256`，`wc -l` 的前导空格用 `tr -d ' '` 抹掉。否则 release 流水线在两个 macOS job 上必挂。

### 文档

- README 重构：结论前置，深度推导移到 `docs/design-notes.md`（封装校准、铺铜参数取舍、原理图网格约束、布局实验对照、敌意输入五个静默失败）。
- 新增 `docs/index.html`：中英双语介绍页，单文件、零外部请求，发布在 GitHub Pages。
- 新增 `RELEASE_NOTES.md`，Release 正文由 `gh release edit` 写入。

## 0.1.0 — 2026-12-06

首个可发布版本。一条命令把声明式网表编译成 KiCad 板文件，给出可判定的 DRC 结论，并导出制造文件；全链路不打开 GUI，不需要 license。

### 引擎

- **L0 语法层**：自带 S-expression 读写，能解析任意 KiCad 板文件，不依赖 KiCad 库。
- **L1 语义层**：网表模型（器件 / 网络 / 引脚名 / 铺铜请求 / 标题栏），封装按 IPC-7351 参数现算，不建库。
- **L2 几何层**：布局、板框（圆角）、丝印单线字体与避让、铺铜轮廓。
- **L3 制造层**：DRC（间距 / 板边 / 环宽 / 孔径 / 重复位号 / 丝印压焊盘）、Gerber + Excellon、BOM、贴片坐标。
- **L4 Agent 层**：MCP stdio 服务，4 个工具，schema 3.1 KB。

### 铺铜自己算

`filled_polygon` 由 pcbk 在 0.2mm 栅格上做布尔得到，不再调用 `pcbnew` 的 `ZONE_FILLER`。顺序是：铺满 → 挖外来铜 → 清一格宽细条 → 打热焊盘辐条 → 从 GND 焊盘泛滥剪孤岛 → 给封闭孔洞开走廊 → 边界追踪成环 → Douglas-Peucker 简化（0.14mm）。轮廓因此没有 0.2mm 的直角锯齿。

### 布线

自己导 Specctra DSN、自己回读 SES，中间用 freerouting 做实际布线。`scripts/route.sh` 只需 pcbk + java 17 + freerouting + Xvfb。

### 原理图

从同一份网表出 `.kicad_sch`：按位号画真实符号、引脚名、标题栏、纸张自适应、`--pages auto` 自动分页、跨行连线。`symlib` 按设计生成符号库并注册到 KiCad 全局表，ERC 的 `lib_symbol_issues` 归零。

### 验证

- 与 KiCad 8.0.9 全链路对账：DRC、Gerber、钻孔、BOM、坐标文件、网表往返。
- `scripts/verify.sh` 9 个用例（A–I），含 32 器件端到端案例。
- `cargo test` 52 项。
- 32 器件板：408 走线 / 12 过孔 / 12 填充多边形，KiCad DRC 0 违规 0 未连。
- 确定性：同输入两次构建 sha256 一致。