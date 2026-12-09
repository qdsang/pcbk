#!/usr/bin/env bash
# Rebuild every image and assembly file in docs/ from build/*_routed.kicad_pcb.
# Needs cairosvg; the system python3 on this box does not have it.
set -e
cd "$(dirname "$0")/.."
PY=${PY:-/opt/python3.12/bin/python3}
BIN=./target/release/pcbk
png() {  # board out scale layer
  $BIN svg "$1" -o "/tmp/$2.svg" --scale "$3" --layer "$4" >/dev/null
  $PY -c "import cairosvg;cairosvg.svg2png(url='/tmp/$2.svg',write_to='docs/$2.png',output_width=1400)"
}
d3() {
  $BIN 3d "$1" -o /tmp/$2.svg >/dev/null
  $PY -c "import cairosvg;cairosvg.svg2png(url='/tmp/$2.svg',write_to='docs/$2.png',output_width=1400)"
}
png build/chaser_routed.kicad_pcb chaser_board 4 F
png build/esp32dev_routed.kicad_pcb esp32_board 4 F
d3 build/esp32dev_routed.kicad_pcb esp32_3d
png build/node2_routed.kicad_pcb node_board 4 F
png build/devkitc_routed.kicad_pcb devkitc_front 4 F
png build/devkitc_routed.kicad_pcb devkitc_back 4 B
d3 build/devkitc_routed.kicad_pcb devkitc_3d
png build/can3_routed.kicad_pcb esp32can3_F 4 F
png build/can3_routed.kicad_pcb esp32can3_B 4 B
d3 build/can3_routed.kicad_pcb esp32can3_3d
png build/p4can3_routed.kicad_pcb p4can3_4l_F 4 F
png build/p4can3_routed.kicad_pcb p4can3_4l_B 4 B
png build/p4can3_routed.kicad_pcb p4can3_4l_In1 4 In1
png build/p4can3_routed.kicad_pcb p4can3_4l_In2 4 In2
d3 build/p4can3_routed.kicad_pcb p4can3_4l_3d
$BIN panel build/esp32dev_routed.kicad_pcb -o /tmp/pan.kicad_pcb >/dev/null
png /tmp/pan.kicad_pcb esp32_panel2x2 2 F
for pair in chaser:chaser esp32dev:esp32dev devkitc:devkitc can3:esp32can3 p4can3:p4can3_4l node2:node; do
  b=${pair%%:*}; o=${pair##*:}
  $BIN bom build/${b}_routed.kicad_pcb -o docs/${o}_bom.csv >/dev/null
  $BIN pos build/${b}_routed.kicad_pcb -o docs/${o}_pos.csv >/dev/null
done
echo "docs rebuilt"
