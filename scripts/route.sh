#!/usr/bin/env bash
# Route a board without a GUI.
#
# Everything here is headless and nothing here needs KiCad installed:
#   pcbk dsn        -> Specctra DSN (board edge, pads, nets)
#   freerouting     -> SES (needs a real display, hence Xvfb)
#   pcbk import-ses -> board with tracks, vias and a freshly filled pour
#
# Usage: scripts/route.sh examples/node.nl build/node
#
# Needs: java 17 and freerouting ($FR_JAR, default /tmp/fr.jar), Xvfb.

set -euo pipefail
cd "$(dirname "$0")/.."

NL=${1:-examples/node.nl}
OUT=${2:-build/node}
BIN=./target/release/pcbk
JAVA=${JAVA:-/usr/lib/jvm/java-17-openjdk-amd64/bin/java}
FR_JAR=${FR_JAR:-/tmp/fr.jar}
PY=${PY:-python3}

for f in "$JAVA" "$FR_JAR"; do
  [ -e "$f" ] || { echo "route: missing $f"; exit 2; }
done

mkdir -p "$(dirname "$OUT")"
$BIN build "$NL" -o "$OUT.kicad_pcb"

$BIN dsn "$OUT.kicad_pcb" -o "$OUT.dsn"

DISPLAY_NUM=${DISPLAY_NUM:-:99}
if ! pgrep -f "Xvfb $DISPLAY_NUM" >/dev/null 2>&1; then
  Xvfb "$DISPLAY_NUM" -screen 0 1280x1024x24 >/dev/null 2>&1 &
  sleep 2
fi
DISPLAY=$DISPLAY_NUM "$JAVA" -jar "$FR_JAR" -de "$OUT.dsn" -do "$OUT.ses" -mp "${MAX_PASSES:-100}" 2>&1 \
  | grep -E "Auto-routing was|optimization was" | sed 's/^.*INFO  /  route     /'

$BIN import-ses "$OUT.kicad_pcb" "$OUT.ses" -o "${OUT}_routed.kicad_pcb"

kicad-cli pcb drc --format json -o "$OUT.drc.json" "${OUT}_routed.kicad_pcb" >/dev/null 2>&1 || true
$PY - "$OUT.drc.json" <<'PY'
import json, sys, collections
d = json.load(open(sys.argv[1]))
c = collections.Counter(v["type"] for v in d["violations"])
print(f"  drc       {len(d['violations'])} violations {dict(c)}, {len(d['unconnected_items'])} unconnected")
sys.exit(1 if c or d["unconnected_items"] else 0)
PY