#!/usr/bin/env bash
# Build a netlist with boardc doing the placement.
#
# pcbk's own placer spreads parts into corridors around the main chip; boardc's
# is a global wirelength floorplanner followed by a legaliser. They disagree
# about what a good board looks like, so both are kept and this script is the
# switch:
#
#     scripts/boardc_build.sh examples/esp32dev.nl build/esp32
#
# produces build/esp32.kicad_pcb with boardc's coordinates, then routes it the
# usual way. Requires .tools/boardc/boardc (see README, "布局后端").
set -euo pipefail

nl=${1:?usage: boardc_build.sh <netlist.nl> <out-prefix>}
out=${2:?usage: boardc_build.sh <netlist.nl> <out-prefix>}

here=$(cd "$(dirname "$0")/.." && pwd)
boardc=${BOARDC:-$here/.tools/boardc/boardc}
if [ ! -x "$boardc" ]; then
    echo "boardc_build: no boardc at $boardc" >&2
    echo "  install: cargo install boardc --root $here/.tools/boardc" >&2
    exit 1
fi

placed=$(mktemp -t pcbk-boardc-XXXXXX.nl)
trap 'rm -f "$placed"' EXIT

echo "  place     boardc floorplanner"
"$here/scripts/boardc_place.py" "$nl" "$placed"

"$here/target/release/pcbk" build "$placed" -o "$out.kicad_pcb"
echo "  board     $out.kicad_pcb"
echo "  route     bash scripts/route.sh $placed $out"