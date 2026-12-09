board 54.4 27.9 1.6 r1.5

# Official DevKitC pours ground on both sides, same as the real module board.
pour GND both
# ESP32-DevKitC V4 replica: official outline, official 2x19 header grid.

fp esp32 -11.430 -9.000 0.9 1.7
fp esp32 -10.160 -9.000 0.9 1.7
fp esp32 -8.890 -9.000 0.9 1.7
fp esp32 -7.620 -9.000 0.9 1.7
fp esp32 -6.350 -9.000 0.9 1.7
fp esp32 -5.080 -9.000 0.9 1.7
fp esp32 -3.810 -9.000 0.9 1.7
fp esp32 -2.540 -9.000 0.9 1.7
fp esp32 -1.270 -9.000 0.9 1.7
fp esp32 0.000 -9.000 0.9 1.7
fp esp32 1.270 -9.000 0.9 1.7
fp esp32 2.540 -9.000 0.9 1.7
fp esp32 3.810 -9.000 0.9 1.7
fp esp32 5.080 -9.000 0.9 1.7
fp esp32 6.350 -9.000 0.9 1.7
fp esp32 7.620 -9.000 0.9 1.7
fp esp32 8.890 -9.000 0.9 1.7
fp esp32 10.160 -9.000 0.9 1.7
fp esp32 11.430 -9.000 0.9 1.7
fp esp32 11.430 9.000 0.9 1.7
fp esp32 10.160 9.000 0.9 1.7
fp esp32 8.890 9.000 0.9 1.7
fp esp32 7.620 9.000 0.9 1.7
fp esp32 6.350 9.000 0.9 1.7
fp esp32 5.080 9.000 0.9 1.7
fp esp32 3.810 9.000 0.9 1.7
fp esp32 2.540 9.000 0.9 1.7
fp esp32 1.270 9.000 0.9 1.7
fp esp32 0.000 9.000 0.9 1.7
fp esp32 -1.270 9.000 0.9 1.7
fp esp32 -2.540 9.000 0.9 1.7
fp esp32 -3.810 9.000 0.9 1.7
fp esp32 -5.080 9.000 0.9 1.7
fp esp32 -6.350 9.000 0.9 1.7
fp esp32 -7.620 9.000 0.9 1.7
fp esp32 -8.890 9.000 0.9 1.7
fp esp32 -10.160 9.000 0.9 1.7
fp esp32 -11.430 9.000 0.9 1.7
fp qfn28 -2.650 -1.500 0.9 0.25
fp qfn28 -2.650 -1.000 0.9 0.25
fp qfn28 -2.650 -0.500 0.9 0.25
fp qfn28 -2.650 0.000 0.9 0.25
fp qfn28 -2.650 0.500 0.9 0.25
fp qfn28 -2.650 1.000 0.9 0.25
fp qfn28 -2.650 1.500 0.9 0.25
fp qfn28 -1.500 2.650 0.25 0.9
fp qfn28 -1.000 2.650 0.25 0.9
fp qfn28 -0.500 2.650 0.25 0.9
fp qfn28 0.000 2.650 0.25 0.9
fp qfn28 0.500 2.650 0.25 0.9
fp qfn28 1.000 2.650 0.25 0.9
fp qfn28 1.500 2.650 0.25 0.9
fp qfn28 2.650 1.500 0.9 0.25
fp qfn28 2.650 1.000 0.9 0.25
fp qfn28 2.650 0.500 0.9 0.25
fp qfn28 2.650 0.000 0.9 0.25
fp qfn28 2.650 -0.500 0.9 0.25
fp qfn28 2.650 -1.000 0.9 0.25
fp qfn28 2.650 -1.500 0.9 0.25
fp qfn28 1.500 -2.650 0.25 0.9
fp qfn28 1.000 -2.650 0.25 0.9
fp qfn28 0.500 -2.650 0.25 0.9
fp qfn28 0.000 -2.650 0.25 0.9
fp qfn28 -0.500 -2.650 0.25 0.9
fp qfn28 -1.000 -2.650 0.25 0.9
fp qfn28 -1.500 -2.650 0.25 0.9
fp sot23 -1.000 -0.950 0.6 1.0
fp sot23 -1.000  0.950 0.6 1.0
fp sot23  1.000  0.000 0.6 1.0
fp sot223 -2.300 -2.600 1.5 2.0
fp sot223  0.000 -2.600 1.5 2.0
fp sot223  2.300 -2.600 1.5 2.0
fp sot223  0.000  2.600 3.4 2.0
fp tact -2.250 -2.000 1.30 1.30
fp tact  2.250 -2.000 1.30 1.30
fp tact -2.250  2.000 1.30 1.30
fp tact  2.250  2.000 1.30 1.30
fp microusb -1.300 -1.600 0.40 1.35
fp microusb -0.650 -1.600 0.40 1.35
fp microusb 0.000 -1.600 0.40 1.35
fp microusb 0.650 -1.600 0.40 1.35
fp microusb 1.300 -1.600 0.40 1.35
fp microusb -2.600 1.600 1.4 2.0
fp microusb  2.600 1.600 1.4 2.0

# Official BOM (V4 schematic). Coordinates follow the board layout:
# module at the antenna end, USB bridge at the other, LDO between them.
part U1 ESP32-WROOM-32E fp:esp32 @ 33.50 13.95
part U3 CP2102N-A02-GQFN28 fp:qfn28 @ 11.70 13.95
part U2 AMS1117-3.3 fp:sot223 @ 49.00 13.90
part J1 Micro-USB fp:microusb @ 5.00 13.95 0
part SW1 EN fp:tact @ 4.40 6.40
part SW2 BOOT fp:tact @ 4.40 21.40
part Q1 S8050 fp:sot23 @ 8.90 21.60
part Q2 S8050 fp:sot23 @ 8.90 6.20
part D1 5V-LED 0805 @ 19.40 17.40

part R1 10k 0402 @ 16.30 4.90
part R2 10k 0402 @ 16.30 18.90
part R3 10k 0402 @ 19.40 5.60
part R4 10k 0402 @ 19.40 18.90
part R5 1k 0402 @ 16.30 6.40
part R6 22R 0402 @ 16.30 20.40
part R7 22R 0402 @ 19.40 20.40

part C1 10uF 0805 @ 19.40 7.35
part C3 10uF 0805 @ 16.30 7.90
part C5 1uF 0402 @ 19.40 9.05
part C7 1uF 0402 @ 16.30 17.40

# The four 100 nF decouplers and the LDO line the free column right of the
# header row, next to the module they feed.
part C2 100n 0402 @ 47.00 5.60
part C4 100n 0402 @ 47.00 8.20
part C6 100n 0402 @ 47.00 19.60
part C8 100n 0402 @ 47.00 22.20

part J2 1x19 hdr:1x19 @ 24.13 2.54
part J3 1x19 hdr:1x19 @ 24.13 25.36

# Nets. Header pins carry the same names as the official pinout table, so the
# board reads like the reference design rather than an arbitrary harness.
net 3V3 J2.1 U1.2 U2.2 U2.4 C3.1 C4.1 C5.1 C7.1 C8.1 U3.6 U3.7 U3.9 U3.12 C6.1 R1.1 R2.1
net 5V J2.19 J1.1 U2.3 C1.1 C2.1 U3.8 R5.1
net DTR U3.18 R3.1
net EN J2.2 U1.3 Q1.3 R1.2 SW1.1
net GND J2.14 J3.1 J3.7 U1.1 U1.15 U1.38 J1.6 J1.7 U2.1 C1.2 C2.2 C3.2 C4.2 C5.2 C7.2 C8.2 U3.3 U3.27 U3.28 C6.2 Q1.2 Q2.2 SW1.2 SW2.2 D1.2
net IO0 J3.14 U1.25 Q2.3 R2.2 SW2.1
net IO1 J3.4 U1.35 U3.17
net IO10 J2.17 U1.18
net IO11 J2.18 U1.19
net IO12 J2.13 U1.14
net IO13 J2.15 U1.16
net IO14 J2.12 U1.13
net IO15 J3.16 U1.23
net IO16 J3.12 U1.27
net IO17 J3.11 U1.28
net IO18 J3.9 U1.30
net IO19 J3.8 U1.31
net IO2 J3.15 U1.24
net IO21 J3.6 U1.33
net IO22 J3.3 U1.36
net IO23 J3.2 U1.37
net IO25 J2.9 U1.10
net IO26 J2.10 U1.11
net IO27 J2.11 U1.12
net IO3 J3.5 U1.34 U3.16
net IO32 J2.7 U1.8
net IO33 J2.8 U1.9
net IO34 J2.5 U1.6
net IO35 J2.6 U1.7
net IO36 J2.3 U1.4
net IO39 J2.4 U1.5
net IO4 J3.13 U1.26
net IO5 J3.10 U1.29
net IO6 J3.19 U1.20
net IO7 J3.18 U1.21
net IO8 J3.17 U1.22
net IO9 J2.16 U1.17
net LEDA R5.2 D1.1
net Q1B R3.2 Q1.1
net Q2B R4.2 Q2.1
net RTS U3.19 R4.1
net USB_DM J1.2 U3.5 R6.1 R6.2
net USB_DP J1.3 U3.4 R7.1 R7.2

# Header pins may be swapped to shorten the bus: the electrical net is what
# matters, the pin order remains the physical 1..19 of the module header.
swap J2 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19
swap J3 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19
