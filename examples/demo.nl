# 原理图示例：带引脚名与标题栏
title 温湿度记录仪 主控板
rev 1.0
company pcbk
date 2026-12-06

board 60 40 1.6 r2

part U1 STM32G071 soic:8:p1.27:w6.0:l0.4
part R1 10k 0603
part R2 1k 0603
part C1 100nF 0603
part C2 1uF 0603
part D1 LED 0603
part J1 SWD hdr:2x3
part J2 USB hdr:1x4

pin U1.1 PA0
pin U1.2 PA1
pin U1.3 PA2
pin U1.4 VSS
pin U1.5 PA3
pin U1.6 PA4
pin U1.7 BOOT0
pin U1.8 VDD
pin J1.1 3V3
pin J1.2 GND
pin J1.3 SWDIO
pin J1.4 SWCLK
pin J1.5 NC
pin J1.6 NC

net GND U1.4 R2.2 C1.2 C2.2 D1.2 J1.2 J2.1
net 3V3 U1.8 R1.1 C1.1 C2.1 J1.1 J2.2
net LED U1.1 R2.1 D1.1
net SWDIO U1.2 J1.3
net SWCLK U1.3 J1.4
net USB_DP U1.5 J2.3
net USB_DM U1.6 J2.4
