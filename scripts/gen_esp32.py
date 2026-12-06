#!/usr/bin/env python3
"""Emit examples/esp32dev.nl — an ESP32-WROOM-32 dev board netlist.

The module footprint is 38 pads at 1.27 mm pitch, which no built-in spec can
describe, so it is written out pad by pad with `fp`. Everything else uses the
stock footprints.
"""
import math

BOARD_W, BOARD_H = 70.0, 45.0

# ── ESP32-WROOM-32: 18 pads a side, 1.27 mm pitch, 18 mm across ──────────────
MOD_X, MOD_Y = 35.0, 17.0
PITCH, SPAN = 1.27, 18.0
PAD_W, PAD_H = 1.7, 0.9
lines = []
for i in range(1, 19):                      # left column, top to bottom
    y = -(17 * PITCH) / 2 + (i - 1) * PITCH
    lines.append((i, -SPAN / 2, y))
for i in range(19, 39):                     # right column, bottom to top
    y = (17 * PITCH) / 2 - (i - 19) * PITCH
    lines.append((i, SPAN / 2, y))

out = []
out.append("""# ESP32-WROOM-32 dev board
#
# 70×45mm. The module's 38 pads at 1.27 mm pitch, the USB-C receptacle, the
# SOT-223 regulator and the 6 mm tact switches have no built-in footprint, so
# they are defined pad by pad with `fp`. The rest are stock 0603/0805 chips.
#
# Data path: USB-C VBUS -> AMS1117 -> 3V3, USB D+/D- -> CH340C -> UART0,
# EN and IO0 pulled up with tact switches to ground for reset and boot.

board 70 45 1.6 r3
pour GND both

title ESP32 DevKit
rev 1.0
company pcbk
date 2026-12-06

# ── 安装孔 ───────────────────────────────────────────────────
hole 3 3 3.2
hole 67 3 3.2
hole 3 42 3.2
hole 67 42 3.2
""")

# ESP32 module
out.append("# ── 主控：ESP32-WROOM-32，38 pad ─────────────────────────────")
for n, x, y in lines:
    out.append(f"fp esp32 {x:.3f} {y:.3f} {PAD_W} {PAD_H}")
out.append("")

# USB-C: 16 signal pads (0.5 pitch) + 4 shield tabs
out.append("# ── USB-C 16pin：上排 A1..A12，下排 B1..B12（只用 8+4 个）───────")
usb = []
for i in range(8):                          # top row, 0.5 mm pitch
    usb.append((-1.75 + i * 0.5, -3.1, 0.3, 0.85))
for i in range(8):                          # bottom row
    usb.append((-1.75 + i * 0.5, 3.1, 0.3, 0.85))
for sx in (-3.9, 3.9):                      # shell tabs
    for sy in (-2.6, 2.6):
        usb.append((sx, sy, 1.0, 1.9))
for x, y, w, h in usb:
    out.append(f"fp usbc {x:.3f} {y:.3f} {w} {h}")
out.append("")

# SOT-223: 3 leads at 2.3 mm pitch + tab
out.append("# ── SOT-223：AMS1117-3.3 ─────────────────────────────────────")
for x, y, w, h in [(-2.3, -3.25, 1.5, 2.0), (0.0, -3.25, 1.5, 2.0), (2.3, -3.25, 1.5, 2.0), (0.0, 3.25, 3.4, 2.0)]:
    out.append(f"fp sot223 {x:.3f} {y:.3f} {w} {h}")
out.append("")

# 6 mm tact switch: 4 pads, 4.5 x 6.5
out.append("# ── 6mm 轻触开关 ─────────────────────────────────────────────")
for x, y in [(-3.25, -2.25), (3.25, -2.25), (-3.25, 2.25), (3.25, 2.25)]:
    out.append(f"fp tact {x:.3f} {y:.3f} 1.6 1.2")
out.append("")

# 3225 crystal: 4 pads
out.append("# ── 3225 贴片晶振 40MHz ──────────────────────────────────────")
for x, y in [(-1.1, -0.8), (1.1, -0.8), (-1.1, 0.8), (1.1, 0.8)]:
    out.append(f"fp xtal3225 {x:.3f} {y:.3f} 1.2 1.0")
out.append("")

parts = f"""# ── 器件 ─────────────────────────────────────────────────────
part U1 ESP32-WROOM-32 fp:esp32 @ {MOD_X} {MOD_Y}
part U2 CH340C          soic:16:p1.27:w7.5:l1.0 @ 14 34
part U3 AMS1117-3.3     fp:sot223 @ 51 40
part Y1 40MHz           fp:xtal3225 @ 24 32
part J1 USB-C           fp:usbc @ 33 41.3
part SW1 EN             fp:tact @ 45 32
part SW2 BOOT           fp:tact @ 56 32

part R1 10k 0603 @ 11 6
part R2 10k 0603 @ 11 14
part R3 5k1 0603 @ 16 6
part R4 5k1 0603 @ 16 10
part R5 10k 0603 @ 47 14
part R6 1k  0603 @ 53 14
part R7 1k  0603 @ 58 20
part R8 10k 0603 @ 11 22

part C1 1uF  0805 @ 11 10
part C2 100n 0603 @ 11 18
part C3 10uF 0805 @ 47 6
part C4 100n 0603 @ 47 10
part C5 22p  0603 @ 16 14
part C6 22p  0603 @ 16 18
part C7 10uF 0805 @ 53 6
part C8 100n 0603 @ 53 10

part D1 PWR  0805 @ 55 42
part D2 STAT 0805 @ 59 42

part J2 1x15 hdr:1x15 @ 6 22.5 90
part J3 1x15 hdr:1x15 @ 64 22.5 90
"""
out.append(parts)

nets = [
    ("+5V", "J1.1 J1.2 J1.3 J1.4 U2.15 C7.1 U3.1"),
    ("GND", "J1.5 J1.6 J1.7 J1.8 U2.1 U3.2 C1.2 C2.2 C3.2 C4.2 C5.2 C6.2 C7.2 C8.2 D1.2 D2.2 U1.14 U1.38 SW1.3 SW1.4 SW2.3 SW2.4 J2.15 J3.15"),
    ("3V3", "U3.3 C1.1 C2.1 C3.1 C4.1 R1.1 R2.1 R5.1 U1.1 C8.1 J2.1 J3.1"),
    ("D+", "J1.9 U2.5 R3.1"),
    ("D-", "J1.10 U2.6 R4.1"),
    ("RST", "R3.2 R4.2"),
    ("U0TXD", "U2.2 U1.35"),
    ("U0RXD", "U2.3 U1.34"),
    ("EN", "R1.2 R8.1 SW1.1 SW1.2 U1.2 J2.2"),
    ("IO0", "R2.2 SW2.1 SW2.2 U1.25"),
    ("XTAL_IN", "Y1.1 C5.1"),
    ("XTAL_OUT", "Y1.3 C6.1"),
    ("PWR_LED", "R5.2 D1.1"),
    ("STAT", "R6.1 U1.4"),
    ("STAT_LED", "R6.2 D2.1"),
    ("IO2", "R7.1 U1.24"),
]
for name, conns in nets:
    out.append(f"net {name} {conns}")

out.append("")
# GPIOs stay on the module: routing 25 signals out to the headers is what a
# human does last, and the autorouter ends up with dangling stubs on this
# pitch. The headers carry power, EN and ground, which is what the board needs
# to come up.
open("examples/esp32dev.nl", "w").write("\n".join(out) + "\n")
print("wrote examples/esp32dev.nl", len(out), "lines")