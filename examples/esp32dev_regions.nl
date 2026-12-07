# ESP32-WROOM-32 dev board, fenced into zones
#
# Same circuit as esp32dev.nl with every coordinate removed, plus three
# regions. Placement inside a region is free; the fence is not.
#
# 100×70mm. The module's 38 pads at 1.27 mm pitch, the USB-C receptacle, the
# SOT-223 regulator and the 6 mm tact switches have no built-in footprint, so
# they are defined pad by pad with `fp`. The rest are stock 0603/0805 chips.
#
# Data path: USB-C VBUS -> AMS1117 -> 3V3, USB D+/D- -> CH340C -> UART0,
# EN and IO0 pulled up with tact switches to ground for reset and boot.

board 100 70 1.6 r3
pour GND both

title ESP32 DevKit
rev 1.0
company pcbk
date 2026-12-06

# ── 安装孔 ───────────────────────────────────────────────────
hole 4 4 3.2
hole 96 4 3.2
hole 4 66 3.2
hole 96 66 3.2

# ── 主控：ESP32-WROOM-32，38 pad ─────────────────────────────
fp esp32 -9.000 -10.795 1.7 0.9
fp esp32 -9.000 -9.525 1.7 0.9
fp esp32 -9.000 -8.255 1.7 0.9
fp esp32 -9.000 -6.985 1.7 0.9
fp esp32 -9.000 -5.715 1.7 0.9
fp esp32 -9.000 -4.445 1.7 0.9
fp esp32 -9.000 -3.175 1.7 0.9
fp esp32 -9.000 -1.905 1.7 0.9
fp esp32 -9.000 -0.635 1.7 0.9
fp esp32 -9.000 0.635 1.7 0.9
fp esp32 -9.000 1.905 1.7 0.9
fp esp32 -9.000 3.175 1.7 0.9
fp esp32 -9.000 4.445 1.7 0.9
fp esp32 -9.000 5.715 1.7 0.9
fp esp32 -9.000 6.985 1.7 0.9
fp esp32 -9.000 8.255 1.7 0.9
fp esp32 -9.000 9.525 1.7 0.9
fp esp32 -9.000 10.795 1.7 0.9
fp esp32 9.000 10.795 1.7 0.9
fp esp32 9.000 9.525 1.7 0.9
fp esp32 9.000 8.255 1.7 0.9
fp esp32 9.000 6.985 1.7 0.9
fp esp32 9.000 5.715 1.7 0.9
fp esp32 9.000 4.445 1.7 0.9
fp esp32 9.000 3.175 1.7 0.9
fp esp32 9.000 1.905 1.7 0.9
fp esp32 9.000 0.635 1.7 0.9
fp esp32 9.000 -0.635 1.7 0.9
fp esp32 9.000 -1.905 1.7 0.9
fp esp32 9.000 -3.175 1.7 0.9
fp esp32 9.000 -4.445 1.7 0.9
fp esp32 9.000 -5.715 1.7 0.9
fp esp32 9.000 -6.985 1.7 0.9
fp esp32 9.000 -8.255 1.7 0.9
fp esp32 9.000 -9.525 1.7 0.9
fp esp32 9.000 -10.795 1.7 0.9
fp esp32 9.000 -12.065 1.7 0.9
fp esp32 9.000 -13.335 1.7 0.9

# ── USB-C 16pin：上排 A1..A12，下排 B1..B12（只用 8+4 个）───────
fp usbc -1.750 -3.100 0.3 0.85
fp usbc -1.250 -3.100 0.3 0.85
fp usbc -0.750 -3.100 0.3 0.85
fp usbc -0.250 -3.100 0.3 0.85
fp usbc 0.250 -3.100 0.3 0.85
fp usbc 0.750 -3.100 0.3 0.85
fp usbc 1.250 -3.100 0.3 0.85
fp usbc 1.750 -3.100 0.3 0.85
fp usbc -1.750 3.100 0.3 0.85
fp usbc -1.250 3.100 0.3 0.85
fp usbc -0.750 3.100 0.3 0.85
fp usbc -0.250 3.100 0.3 0.85
fp usbc 0.250 3.100 0.3 0.85
fp usbc 0.750 3.100 0.3 0.85
fp usbc 1.250 3.100 0.3 0.85
fp usbc 1.750 3.100 0.3 0.85
fp usbc -3.900 -2.600 1.0 1.9
fp usbc -3.900 2.600 1.0 1.9
fp usbc 3.900 -2.600 1.0 1.9
fp usbc 3.900 2.600 1.0 1.9

# ── SOT-223：AMS1117-3.3 ─────────────────────────────────────
fp sot223 -2.300 -3.250 1.5 2.0
fp sot223 0.000 -3.250 1.5 2.0
fp sot223 2.300 -3.250 1.5 2.0
fp sot223 0.000 3.250 3.4 2.0

# ── 6mm 轻触开关 ─────────────────────────────────────────────
fp tact -3.250 -2.250 1.6 1.2
fp tact 3.250 -2.250 1.6 1.2
fp tact -3.250 2.250 1.6 1.2
fp tact 3.250 2.250 1.6 1.2

# ── 3225 贴片晶振 40MHz ──────────────────────────────────────
fp xtal3225 -1.100 -0.800 1.2 1.0
fp xtal3225 1.100 -0.800 1.2 1.0
fp xtal3225 -1.100 0.800 1.2 1.0
fp xtal3225 1.100 0.800 1.2 1.0

# ── 器件 ─────────────────────────────────────────────────────
part U1 ESP32-WROOM-32 fp:esp32
part U2 CH340C          soic:16:p1.27:w7.5:l1.0
part U3 AMS1117-3.3     fp:sot223
part Y1 40MHz           fp:xtal3225
part J1 USB-C           fp:usbc
part SW1 EN             fp:tact
part SW2 BOOT           fp:tact

part R1 10k 0603
part R2 10k 0603
part R3 5k1 0603
part R4 5k1 0603
part R5 10k 0603
part R6 1k  0603
part R7 1k  0603
part R8 10k 0603

part C1 1uF  0805
part C2 100n 0603
part C3 10uF 0805
part C4 100n 0603
part C5 22p  0603
part C6 22p  0603
part C7 10uF 0805
part C8 100n 0603

part D1 PWR  0805
part D2 STAT 0805

part J2 1x15 hdr:1x15
part J3 1x15 hdr:1x15

# ── 分区 ────────────────────────────────────────────────────
# A region is a geographic statement, not a wiring one: the USB front end
# belongs at the connector, the regulator belongs at the power entry, and the
# buttons belong side by side where a thumb reaches them. Wire length alone
# would trade all three away for a shorter GPIO bus.
# Four zones: the module and everything that has to sit at one of its pins,
# the USB front end at the connector, the regulator at the power entry, and
# the two buttons under a thumb. Wire length alone would trade all four away
# for a shorter bus.
region mcu 22 5 74 41
group mcu U1 Y1 C1 C2 C3 C4 C5 C6 R1 R2 R8

region usb 6 44 38 68
group usb J1 U2 R3 R4

region ui 40 44 62 68
group ui SW1 SW2

region power 64 44 96 68
group power U3 C7 C8 R5 R6 R7 D1 D2

swap J2 1 2 4 5 6 7 8 9 10 11 12 13 14
swap J3 2 3 4 5 6 7 8 9 10 11 12 13 14
net +5V J1.1 J1.2 J1.3 J1.4 U2.15 C7.1 U3.1
net GND J1.17 J1.18 J1.19 J1.20 U2.1 U3.2 C1.2 C2.2 C3.2 C4.2 C5.2 C6.2 C7.2 C8.2 D1.2 D2.2 U1.14 U1.38 SW1.3 SW1.4 SW2.3 SW2.4 J2.15 J3.15
net 3V3 U3.3 C1.1 C2.1 C3.1 C4.1 R1.1 R2.1 R5.1 U1.1 C8.1 J3.1
net D+ J1.9 U2.5 R3.1
net D- J1.10 U2.6 R4.1
net RST R3.2 R4.2
net U0TXD U2.2 U1.35
net U0RXD U2.3 U1.34
net EN R1.2 R8.1 SW1.1 SW1.2 U1.2 J2.3
net IO0 R2.2 SW2.1 SW2.2 U1.25
net XTAL_IN Y1.1 C5.1
net XTAL_OUT Y1.3 C6.1
net PWR_LED R5.2 D1.1
net STAT R6.1 U1.4
net STAT_LED R6.2 D2.1
net IO2 R7.1 U1.24
net GPIO3 U1.3 J2.1
net GPIO5 U1.5 J2.2
net GPIO6 U1.6 J2.4
net GPIO7 U1.7 J2.5
net GPIO8 U1.8 J2.6
net GPIO9 U1.9 J2.7
net GPIO10 U1.10 J2.8
net GPIO11 U1.11 J2.9
net GPIO12 U1.12 J2.10
net GPIO13 U1.13 J2.11
net GPIO15 U1.15 J2.12
net GPIO16 U1.16 J2.13
net GPIO17 U1.17 J2.14
net GPIO18 U1.18 J3.2
net GPIO19 U1.19 J3.3
net GPIO20 U1.20 J3.4
net GPIO21 U1.21 J3.5
net GPIO22 U1.22 J3.6
net GPIO23 U1.23 J3.7
net GPIO26 U1.26 J3.8
net GPIO27 U1.27 J3.9
net GPIO28 U1.28 J3.10
net GPIO29 U1.29 J3.11
net GPIO30 U1.30 J3.12
net GPIO31 U1.31 J3.13
net GPIO32 U1.32 J3.14

