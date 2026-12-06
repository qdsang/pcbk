# 案例：STM32G071 环境监测节点，多页制图
title 环境监测节点 主控板
rev 1.0
company pcbk
date 2026-12-06

board 100 75 1.6 r3

part U1 STM32G071 qfp:48:0.5:0.3:7:7
part U2 LDO_3V3 soic:6:p0.95:w2.9:l0.6
part C1 100nF 0603
part C2 100nF 0603
part C3 100nF 0603
part C4 100nF 0603
part C5 100nF 0603
part C6 100nF 0603
part C7 100nF 0603
part C8 100nF 0603
part R1 1k 0603
part R2 1k 0603
part R3 1k 0603
part R4 1k 0603
part R5 1k 0603
part R6 1k 0603
part R7 1k 0603
part R8 1k 0603
part R9 22R 0603
part R10 22R 0603
part D1 LED 0603
part D2 LED 0603
part D3 LED 0603
part D4 LED 0603
part Y1 8MHz 0603
part SW1 KEY hdr:1x2
part SW2 KEY hdr:1x2
part SW3 KEY hdr:1x2
part SW4 KEY hdr:1x2
part J1 USB hdr:1x4
part J2 IO hdr:1x10
part J3 PWR hdr:1x2

pin U1.1 PA0
pin U1.2 PA1
pin U1.3 PA2
pin U1.4 PA3
pin U1.5 PA4
pin U1.6 PA5
pin U1.7 PA6
pin U1.8 PA7
pin U1.9 PA8
pin U1.10 PA9
pin U1.11 PA11
pin U1.12 PA12
pin U1.13 PA13
pin U1.14 PA14
pin U1.15 OSC_IN
pin U1.16 OSC_OUT
pin U1.17 NRST
pin U1.18 VDD
pin U1.19 VSS
pin U2.1 IN
pin U2.3 GND
pin U2.5 OUT
pin J1.1 VBUS
pin J1.2 GND
pin J1.3 D+
pin J1.4 D-

net GND U1.19 U2.3 C1.2 C2.2 C3.2 C4.2 C5.2 C6.2 C7.2 C8.2 D1.2 D2.2 D3.2 D4.2 SW1.2 SW2.2 SW3.2 SW4.2 J1.2 J2.10 J3.2
net 3V3 U1.18 U2.5 R5.2 R6.2 R7.2 R8.2 C1.1 C2.1 C3.1 C4.1 C5.1 C6.1 C7.1 C8.1 J2.1
net 5V U2.1 J1.1 J3.1
net USB_DM J1.4 R10.1
net USB_DP J1.3 R9.1
net MCU_DM R10.2 U1.12
net MCU_DP R9.2 U1.11
net LED1 U1.1 R1.1
net LEDA1 R1.2 D1.1
net LED2 U1.2 R2.1
net LEDA2 R2.2 D2.1
net LED3 U1.3 R3.1
net LEDA3 R3.2 D3.1
net LED4 U1.4 R4.1
net LEDA4 R4.2 D4.1
net KEY1 U1.5 SW1.1 R5.1
net KEY2 U1.6 SW2.1 R6.1
net KEY3 U1.7 SW3.1 R7.1
net KEY4 U1.8 SW4.1 R8.1
net NRST U1.17 J2.2
net XIN U1.15 Y1.1
net XOUT U1.16 Y1.2
net TX U1.10 J2.3
net RX U1.9 J2.4
net SDA U1.13 J2.5
net SCL U1.14 J2.6
pour GND
