#!/usr/bin/env bash
# Route a board without a GUI.
#
# pcbk stops at a placed, DRC-clean board. Routing is a separate step and this
# is the one that runs on a headless box: Specctra DSN out, freerouting through
# a virtual display, SES back in, then KiCad's own zone filler.
#
# Usage: scripts/route.sh examples/node.nl build/node
#
# Needs: java 17, freerouting jar ($FR_JAR, default /tmp/fr.jar), Xvfb, and the
# pcbnew python module that ships with KiCad (system python 3.10, not a venv).

set -euo pipefail
cd "$(dirname "$0")/.."

NL=${1:-examples/node.nl}
OUT=${2:-build/node}
BIN=./target/release/pcbk
JAVA=${JAVA:-/usr/lib/jvm/java-17-openjdk-amd64/bin/java}
FR_JAR=${FR_JAR:-/tmp/fr.jar}
PY=${PY:-/usr/bin/python3}

for f in "$JAVA" "$FR_JAR"; do
  [ -e "$f" ] || { echo "route: missing $f"; exit 2; }
done
$PY -c "import pcbnew" 2>/dev/null || { echo "route: pcbnew module not importable by $PY"; exit 2; }
DISPLAY_NUM=${DISPLAY_NUM:-:99}

mkdir -p "$(dirname "$OUT")"
$BIN build "$NL" -o "$OUT.kicad_pcb"

# The pour is exported as a plane, and a router does not route a plane: leaving
# it in makes freerouting skip GND entirely and the board comes back with every
# ground pad unconnected. Drop the zone for the DSN, restore the real board for
# the import.
$PY - "$OUT" <<'PY'
import pcbnew, sys
out = sys.argv[1]
b = pcbnew.LoadBoard(f"{out}.kicad_pcb")
for z in list(b.Zones()):
    b.Remove(z)
pcbnew.ExportSpecctraDSN(b, f"{out}.dsn")
print(f"  dsn       {out}.dsn (zone removed for the router)")
PY

if ! ping -c1 -W1 "${DISPLAY_NUM/:/}" >/dev/null 2>&1; then
  Xvfb "$DISPLAY_NUM" -screen 0 1280x1024x24 >/dev/null 2>&1 &
  sleep 2
fi
DISPLAY=$DISPLAY_NUM "$JAVA" -jar "$FR_JAR" -de "$OUT.dsn" -do "$OUT.ses" -mp "${MAX_PASSES:-100}" 2>&1 \
  | grep -E "Auto-routing was|optimization was" | sed 's/^.*INFO  /  route     /'

$PY - "$OUT" <<'PY'
import pcbnew, sys
out = sys.argv[1]
b = pcbnew.LoadBoard(f"{out}.kicad_pcb")
pcbnew.ImportSpecctraSES(b, f"{out}.ses")
b.BuildConnectivity()
pcbnew.ZONE_FILLER(b).Fill(b.Zones())
pcbnew.SaveBoard(f"{out}_routed.kicad_pcb", b)
tracks = [t for t in b.GetTracks() if t.Type() == pcbnew.PCB_TRACE_T]
vias = [t for t in b.GetTracks() if t.Type() == pcbnew.PCB_VIA_T]
print(f"  import    {len(tracks)} tracks, {len(vias)} vias -> {out}_routed.kicad_pcb")
PY

kicad-cli pcb drc --format json -o "$OUT.drc.json" "${OUT}_routed.kicad_pcb" >/dev/null 2>&1 || true
$PY - "$OUT.drc.json" <<'PY'
import json, sys, collections
d = json.load(open(sys.argv[1]))
c = collections.Counter(v["type"] for v in d["violations"])
print(f"  drc       {len(d['violations'])} violations {dict(c)}, {len(d['unconnected_items'])} unconnected")
sys.exit(1 if c or d["unconnected_items"] else 0)
PY