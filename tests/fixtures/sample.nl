# pcbk sample: STM32G071 minimal system + SWD header + power LED
# Layout is auto-placed (no `@`), so the result is fully reproducible.

board 40 30

part U1  STM32G071  soic:8:p1.27:w6.0:l0.4
part R1  10k        0603
part R2  10k        0603
part C1  100nF      0603
part C2  1uF        0603
part J1  SWD        hdr:2x3
part D1  LED        0603
part R3  1k         0603

net GND    U1.4 C1.2 C2.2 J1.2 J1.5 D1.2
net 3V3    U1.8 C1.1 C2.1 J1.1 R1.2 R2.2
net SWDIO  U1.1 J1.3
net SWCLK  U1.2 J1.4
net NRST   U1.7 R1.1
net BOOT0  U1.6 R2.1
net LED_A  U1.5 R3.1
net LED_K  R3.2 D1.1