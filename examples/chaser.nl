# LED chaser — 555 无稳态振荡 + CD4017 十进制计数器 + 10 路 LED
#
# 85×55mm，28 个器件，4 个 M3 安装孔。
# 555 出约 2Hz 方波，4017 每个时钟把下一路输出拉高，十路 LED 依次点亮。
#
#   555 OUT(3) ──▶ 4017 CLK(14)
#   4017 Q0..Q9 ──▶ 470Ω ──▶ LED ──▶ GND
#
# 坐标是手摆的：上半区时基与计数器，下半区一排限流电阻、一排 LED，
# 一一对齐，走线从 U2 两侧扇出到电阻，电阻直接落到正下方的 LED。

board 85 55 1.6 r3
pour GND both

title LED Chaser 10 路流水灯
rev 1.0
company pcbk
date 2026-12-06

# M3 安装孔（3.2mm 非金属化）
hole 4 4 3.2
hole 81 4 3.2
hole 4 51 3.2
hole 81 51 3.2

# ── 时基：555 无稳态 ──────────────────────────────────────────
part U1 NE555  soic:8:p1.27:w6.0:l0.5  @ 16 10
part R1 10k    0603                    @ 9 5
part R2 100k   0603                    @ 9 15
part C1 10uF   0805                    @ 24 5
part C2 100n   0603                    @ 24 15

# ── 计数：CD4017 ─────────────────────────────────────────────
part U2 CD4017 soic:16:p1.27:w7.5:l0.5 @ 40 11
part C3 100n   0603                    @ 50 12

# ── 十路输出 ─────────────────────────────────────────────────
part R4  470 0603 @ 10 30
part R5  470 0603 @ 16 30
part R6  470 0603 @ 22 30
part R7  470 0603 @ 28 30
part R8  470 0603 @ 34 30
part R9  470 0603 @ 40 30
part R10 470 0603 @ 46 30
part R11 470 0603 @ 52 30
part R12 470 0603 @ 58 30
part R13 470 0603 @ 64 30

part D1 LED 0805 @ 10 41
part D2 LED 0805 @ 16 41
part D3 LED 0805 @ 22 41
part D4 LED 0805 @ 28 41
part D5 LED 0805 @ 34 41
part D6 LED 0805 @ 40 41
part D7 LED 0805 @ 46 41
part D8 LED 0805 @ 52 41
part D9 LED 0805 @ 58 41
part D10 LED 0805 @ 64 41

part J1 5V hdr:1x2 @ 7 47

# ── 电源 ─────────────────────────────────────────────────────
net +5V  J1.1 U1.8 U1.4 R1.1 U2.16 C3.1
net GND  J1.2 U1.1 U2.8 U2.13 U2.15 C1.2 C2.2 C3.2 D1.2 D2.2 D3.2 D4.2 D5.2 D6.2 D7.2 D8.2 D9.2 D10.2

# ── 振荡 ─────────────────────────────────────────────────────
net DISCH  R1.2 R2.1 U1.7
net THRES  R2.2 C1.1 U1.6 U1.2
net CONT   U1.5 C2.1
net CLK    U1.3 U2.14

# ── 十路：Qn → 限流电阻 → LED ───────────────────────────────
net Q0 R4.1  U2.3
net Q1 R5.1  U2.2
net Q2 R6.1  U2.4
net Q3 R7.1  U2.7
net Q4 R8.1  U2.10
net Q5 R9.1  U2.1
net Q6 R10.1 U2.5
net Q7 R11.1 U2.6
net Q8 R12.1 U2.9
net Q9 R13.1 U2.11

net L1  R4.2  D1.1
net L2  R5.2  D2.1
net L3  R6.2  D3.1
net L4  R7.2  D4.1
net L5  R8.2  D5.1
net L6  R9.2  D6.1
net L7  R10.2 D7.1
net L8  R11.2 D8.1
net L9  R12.2 D9.1
net L10 R13.2 D10.1