#!/usr/bin/env bash
# Route a board without a GUI, without KiCad and without a JVM.
#
#   pcbk build      -> board (auto-places any part that has no coordinates)
#   pcbk dsn        -> Specctra DSN (edge, pads, nets, keep-outs)
#   fastroute       -> SES
#   pcbk import-ses -> tracks, vias, filled pour, stitching vias
#   pcbk drc        -> violations
#
# Usage: scripts/route.sh examples/esp32dev.nl build/esp32
#
# fastroute is a Rust port of freerouting; the routing step uses it when it is
# on PATH or in .tools/fastroute, and falls back to the freerouting jar
# otherwise. Only the fallback needs java and Xvfb.

set -euo pipefail
cd "$(dirname "$0")/.."

NL=${1:-examples/esp32dev.nl}
OUT=${2:-build/esp32}
BIN=./target/release/pcbk
MAX_PASSES=${MAX_PASSES:-100}

mkdir -p "$(dirname "$OUT")"
$BIN build "$NL" -o "$OUT.kicad_pcb"
# Every pin the netlist names must be a pad on this board. This runs before
# routing: a pin lost in placement or in the swap cannot be routed later, and
# nothing downstream would report it.
$BIN audit "$NL" "$OUT.kicad_pcb"
$BIN routability "$OUT.kicad_pcb" | tail -1
$BIN dsn "$OUT.kicad_pcb" -o "$OUT.dsn"
rm -f "$OUT.ses"

if command -v fastroute >/dev/null 2>&1; then
  FR=$(command -v fastroute)
elif [ -x .tools/fastroute/fastroute ]; then
  FR=.tools/fastroute/fastroute
else
  FR=
fi

if [ -n "$FR" ]; then
  "$FR" -de "$OUT.dsn" -do "$OUT.ses" -mp "$MAX_PASSES" \
        --report="$OUT.route.json" --max-time "${MAX_TIME:-300}" 2>&1 \
    | grep -E "saved|unrouted" | sed 's/^.*INFO  /  route     /'
else
  JAVA=${JAVA:-java}
  FR_JAR=${FR_JAR:-/tmp/fr.jar}
  DISPLAY_NUM=${DISPLAY_NUM:-:99}
  if ! pgrep -f "Xvfb $DISPLAY_NUM" >/dev/null 2>&1; then
    Xvfb "$DISPLAY_NUM" -screen 0 1280x1024x24 >/dev/null 2>&1 &
    sleep 2
  fi
  DISPLAY=$DISPLAY_NUM "$JAVA" -jar "$FR_JAR" -de "$OUT.dsn" -do "$OUT.ses" \
    -mp "$MAX_PASSES" 2>&1 | grep -E "completed in" | sed 's/^.*INFO  /  route     /'
fi

$BIN import-ses "$OUT.kicad_pcb" "$OUT.ses" -o "${OUT}_routed.kicad_pcb"
$BIN drc "${OUT}_routed.kicad_pcb" | tail -1
$BIN check "${OUT}_routed.kicad_pcb" | tail -1
# Re-run on the routed board: import has to carry every net through.
$BIN audit "$NL" "${OUT}_routed.kicad_pcb" | tail -1