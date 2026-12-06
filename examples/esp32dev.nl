# ESP32-WROOM-32 dev board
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
part U1 ESP32-WROOM-32 fp:esp32 @ 35.0 17.0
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

net +5V J1.1 J1.2 J1.3 J1.4 U2.15 C7.1 U3.1
net GND J1.5 J1.6 J1.7 J1.8 U2.1 U3.2 C1.2 C2.2 C3.2 C4.2 C5.2 C6.2 C7.2 C8.2 D1.2 D2.2 U1.14 U1.38 SW1.3 SW1.4 SW2.3 SW2.4 J2.15 J3.15
net 3V3 U3.3 C1.1 C2.1 C3.1 C4.1 R1.1 R2.1 R5.1 U1.1 C8.1 J2.1 J3.1
net D+ J1.9 U2.5 R3.1
net D- J1.10 U2.6 R4.1
net RST R3.2 R4.2
net U0TXD U2.2 U1.35
net U0RXD U2.3 U1.34
net EN R1.2 R8.1 SW1.1 SW1.2 U1.2 J2.2
net IO0 R2.2 SW2.1 SW2.2 U1.25
net XTAL_IN Y1.1 C5.1
net XTAL_OUT Y1.3 C6.1
net PWR_LED R5.2 D1.1
net STAT R6.1 U1.4
net STAT_LED R6.2 D2.1
net IO2 R7.1 U1.24

