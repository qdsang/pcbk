一份文本网表直接出板，不用装 KiCad、不用点鼠标。

**下载**：按平台选一个包，四个都是单文件二进制，解压即用（Windows 是 zip）。下完先校验：

```
sha256sum -c SHA256SUMS      # Linux
shasum -a 256 -c SHA256SUMS  # macOS
```

然后 `./pcbk -V` 应该打印 `pcbk 0.1.0`。

**这一版能做的事**：网表 → `.kicad_pcb`、DRC、Gerber + BOM + 坐标文件、多页原理图、铺铜与热焊盘、
MCP 四个工具（`pcb_build` / `pcb_drc` / `pcb_inspect` / `pcb_export`）、freerouting 往返
（`dsn` → 外部布线 → `import-ses`）。

**已知限制**：自动布局是行式的，比人手工摆的差；没有自动布线器；没有四层板。
细节和实测数据都在 README 和 `docs/roadmap.md` 里。
