# 带 GND 铺铜的最小样例：两层板，顶层整板铺 GND
board 40 30 1.6 r3
pour GND top

part U1 STM32G071 soic:8:p1.27:w6.0:l0.4
part R1 10k 0603
part R2 10k 0603
part C1 100nF 0603
part C2 1uF 0603
part D1 LED 0603
part J1 SWD hdr:2x3

net GND U1.4 R1.2 R2.2 C1.2 C2.2 D1.2 J1.2
net 3V3 U1.8 R1.1 R2.1 C1.1 C2.1 J1.1
net LED_A U1.1 D1.1
net SWDIO U1.2 J1.3
net SWCLK U1.3 J1.4
