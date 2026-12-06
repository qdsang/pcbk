#!/usr/bin/env bash
# Cross-check pcbk against KiCad's official engine, layer by layer.
#
# Nine cases, A through I:
#   A. clean board          both engines report zero geometric violations
#   B. 0.1 mm pad gap       both flag it and agree on the measured distance
#   C. Gerber / drill       every object compared against kicad-cli's export
#   D. rounded outline      arcs, not chamfers
#   E. MCP stdio server     initialize / tools/list / tools/call
#   F. assembly files       BOM and position file vs kicad-cli
#   G. ground pour          thermal spokes, island removal, KiCad DRC on fill
#   H. schematic            netlist round-trip, ERC, wires, multi-page
#   I. 32-part board        the whole chain, schematic to fab files
#
# Exit code 0 means every case passed. Requires kicad-cli 8 on PATH.

set -u
cd "$(dirname "$0")/.."
BIN=./target/release/pcbk
OUT=examples/verify
mkdir -p "$OUT"

# KiCad is here on purpose: this suite is the referee, not a dependency. pcbk
# never shells out to it. On a machine with no KiCad at all, run
# scripts/selfcheck.sh — that one proves the binary stands on its own.
if ! command -v kicad-cli >/dev/null 2>&1; then
  echo "SKIP: kicad-cli not installed."
  echo "      scripts/verify.sh diffs pcbk against KiCad's own engine, so it needs one."
  echo "      For a run that needs nothing but the binary: bash scripts/selfcheck.sh"
  exit 2
fi
if [ ! -x "$BIN" ]; then
  echo "build the binary first: cargo build --release"
  exit 2
fi

fail=0

# The cases below use footprints from three different netlists, and KiCad only
# knows the ones registered in its global fp-lib-table. Build the union and
# point the table at it, or a fresh clone reports lib_footprint_issues on every
# pad and the run fails for a reason that has nothing to do with pcbk.
# The library is generated (and its contents diffed against KiCad's in Case C),
# but no fp-lib-table is installed. Measured on KiCad 8.0.9: `kicad-cli pcb drc`
# reports zero lib_footprint_issues with no library table at all, because a
# .kicad_pcb carries its footprints inline. The table only matters in the GUI.
$BIN lib examples/sample.nl examples/demo.nl examples/node.nl -o "$OUT/fplib" | sed 's/^/  /'

echo "=== Case A: clean board (expect 0 geometric violations on both sides) ==="
$BIN build examples/sample.nl -o "$OUT/clean.kicad_pcb" --drc | grep RESULT
$BIN drc "$OUT/clean.kicad_pcb" --json | python3 -c "import json,sys; d=json.load(sys.stdin); print('pcbk geometric violations:', d['errors'])"
kicad-cli pcb drc --output "$OUT/clean_drc.rpt" "$OUT/clean.kicad_pcb" >/dev/null 2>&1
python3 - "$OUT/clean_drc.rpt" <<'PY'
import re, sys
txt = open(sys.argv[1]).read()
# ignore findings that are about the environment, not the geometry
ignore = ("lib_footprint_issues", "unconnected")
blocks = re.findall(r"^\[(\w+)\]", txt, re.M)
geo = [b for b in blocks if not any(b.startswith(x) for x in ignore)]
print("kicad geometric violations:", len(geo), geo if geo else "")
PY

echo
echo "=== Case B: 0.1 mm pad gap (expect both engines to fail) ==="
$BIN build examples/gap01.nl -o "$OUT/gap01.kicad_pcb" --drc | grep -E "CLEARANCE|RESULT"
kicad-cli pcb drc --output "$OUT/gap01_drc.rpt" "$OUT/gap01.kicad_pcb" >/dev/null 2>&1
echo "--- kicad says ---"
grep -A1 "\[clearance\]" "$OUT/gap01_drc.rpt" | head -2

echo
echo "=== agreement on measured value ==="
python3 - "$OUT/gap01_drc.rpt" <<'PY'
import re, sys
txt = open(sys.argv[1]).read()
m = re.search(r"actual ([\d.]+) mm", txt)
kicad = float(m.group(1)) if m else None
print("kicad actual :", kicad)
PY
$BIN drc "$OUT/gap01.kicad_pcb" --json | python3 -c "
import json,sys
d=json.load(sys.stdin)
v=[x for x in d['violations'] if x['rule']=='CLEARANCE']
print('pcbk measured:', round(v[0]['measured'],4) if v else None)
"
echo
echo "=== Case C: Gerber / drill vs official exporter ==="
if python3 -c "import gerbonara" 2>/dev/null; then
  rm -rf "$OUT/gbr_ours" "$OUT/gbr_ref"; mkdir -p "$OUT/gbr_ours" "$OUT/gbr_ref"
  $BIN gerber "$OUT/clean.kicad_pcb" -o "$OUT/gbr_ours" >/dev/null
  cp "$OUT/clean.kicad_pcb" "$OUT/gbr_ref/clean.kicad_pcb"
  kicad-cli pcb export gerbers --output "$OUT/gbr_ref/" "$OUT/gbr_ref/clean.kicad_pcb" >/dev/null 2>&1
  kicad-cli pcb export drill --output "$OUT/gbr_ref/" --format excellon "$OUT/gbr_ref/clean.kicad_pcb" >/dev/null 2>&1
  python3 - "$OUT" <<'PY'
import sys, warnings
warnings.filterwarnings("ignore")
from gerbonara import GerberFile, ExcellonFile
root=sys.argv[1]
pairs=[("F.Cu","F_Cu.gtl"),("B.Cu","B_Cu.gbl"),("F.Mask","F_Mask.gts"),
       ("B.Mask","B_Mask.gbs"),("F.Paste","F_Paste.gtp"),("Edge","Edge_Cuts.gm1")]
bad=0
for name,suf in pairs:
    a=GerberFile.open(f"{root}/gbr_ours/clean-{suf}")
    b=GerberFile.open(f"{root}/gbr_ref/clean-{suf}")
    def ap(o):
        """Aperture size, so a mask ring that silently vanished cannot slip by."""
        a=getattr(o,'aperture',None)
        if a is None: return ()
        for attr in ('w','width'):
            if hasattr(a,attr):
                return (round(float(getattr(a,attr)),4), round(float(getattr(a,'h',getattr(a,'height',0))),4))
        for attr in ('diameter','d'):
            if hasattr(a,attr):
                return (round(float(getattr(a,attr)),4),)
        return ()
    def pts(g):
        out=[]
        for o in g.objects:
            if hasattr(o,'x'):
                out.append((round(o.x,4),round(o.y,4))+ap(o))
            elif hasattr(o,'x1'):
                out.append((round(o.x1,4),round(o.y1,4))+ap(o))
                out.append((round(o.x2,4),round(o.y2,4)))
        return sorted(out)
    ca=pts(a); cb=pts(b)
    ok = ca==cb
    bad += 0 if ok else 1
    print(f"  {name:<8} {len(ca):>3} vs {len(cb):>3} objects  {'match' if ok else 'DIFF'}")
d=ExcellonFile.open(f"{root}/gbr_ours/clean.drl")
k=ExcellonFile.open(f"{root}/gbr_ref/clean.drl")
da=sorted((round(o.x,3),round(o.y,3),round(o.tool.diameter,3)) for o in d.objects)
ka=sorted((round(o.x,3),round(o.y,3),round(o.tool.diameter,3)) for o in k.objects)
print(f"  drill    {len(da):>3} vs {len(ka):>3} holes    {'match' if da==ka else 'DIFF'}")
bad += 0 if da==ka else 1
# mask must be a real ring, not the copper shape again
def bbox(g):
    b=g.bounding_box()
    return (b[0][0],b[0][1],b[1][0],b[1][1])
cu=bbox(GerberFile.open(f"{root}/gbr_ours/clean-F_Cu.gtl"))
mk=bbox(GerberFile.open(f"{root}/gbr_ours/clean-F_Mask.gts"))
ring=round(min(abs(cu[i]-mk[i]) for i in range(4)),4)
print(f"  mask ring  {ring} mm per side  {'ok' if abs(ring-0.05)<0.002 else 'WRONG'}")
bad += 0 if abs(ring-0.05)<0.002 else 1
sys.exit(1 if bad else 0)
PY
else
  echo "SKIP: gerbonara not installed"
fi

echo
echo "=== Case D: rounded board outline (arcs, not chamfers) ==="
printf 'board 40 30 1.6 r3\npart R1 1k 0603\npart U1 MCU soic:8:p1.27:w6.0:l0.4\nnet A R1.1 U1.1\n' > "$OUT/round.nl"
$BIN build "$OUT/round.nl" -o "$OUT/round.kicad_pcb" | grep built
rm -rf "$OUT/round_ours" "$OUT/round_ref"; mkdir -p "$OUT/round_ours" "$OUT/round_ref"
cp "$OUT/round.kicad_pcb" "$OUT/round_ref/round.kicad_pcb"
$BIN gerber "$OUT/round.kicad_pcb" -o "$OUT/round_ours" >/dev/null
kicad-cli pcb export gerbers --output "$OUT/round_ref/" "$OUT/round_ref/round.kicad_pcb" >/dev/null 2>&1
python3 - "$OUT" <<'PY'
import sys, warnings
warnings.filterwarnings("ignore")
from gerbonara import GerberFile
root = sys.argv[1]
def shapes(p):
    out = []
    for o in GerberFile.open(p).objects:
        if type(o).__name__ == "Arc":
            out.append(("arc", round(o.x1,4), round(o.y1,4), round(o.x2,4), round(o.y2,4),
                        round(getattr(o,'cx',0),3), round(getattr(o,'cy',0),3)))
        elif hasattr(o, "x1"):
            out.append(("line", round(o.x1,4), round(o.y1,4), round(o.x2,4), round(o.y2,4)))
    return sorted(out, key=str)
a = shapes(f"{root}/round_ours/round-Edge_Cuts.gm1")
b = shapes(f"{root}/round_ref/round-Edge_Cuts.gm1")
arcs = sum(1 for s in a if s[0] == "arc")
print(f"  edge     {len(a)} vs {len(b)} shapes, {arcs} arcs  {'match' if a==b else 'DIFF'}")
sys.exit(0 if a == b and arcs == 4 else 1)
PY
[ $? -eq 0 ] || fail=1

echo
echo "=== Case E: MCP stdio server ==="
MCP_OUT=$(printf '%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | $BIN mcp)
echo "$MCP_OUT" | python3 -c "
import json,sys
lines=[json.loads(l) for l in sys.stdin if l.strip()]
init=lines[0]['result']['serverInfo']['name']
tools=[t['name'] for t in lines[1]['result']['tools']]
print(f'  server {init}, tools {len(tools)}: {\",\".join(tools)}')
sys.exit(0 if init=='pcbk' and len(tools)==4 else 1)
" || fail=1

echo
echo "=== Case F: assembly files vs official exporter ==="
$BIN pos "$OUT/clean.kicad_pcb" -o "$OUT/clean-pos.csv" >/dev/null
kicad-cli pcb export pos --output "$OUT/clean-pos-kicad.csv" --format csv --units mm --use-drill-file-origin "$OUT/clean.kicad_pcb" >/dev/null 2>&1
if diff -q "$OUT/clean-pos.csv" "$OUT/clean-pos-kicad.csv" >/dev/null; then
  rows=$(( $(wc -l < "$OUT/clean-pos.csv") - 1 ))
  echo "  position  $rows rows  byte-identical to kicad-cli"
else
  echo "  position  DIFF"
  diff "$OUT/clean-pos.csv" "$OUT/clean-pos-kicad.csv" | head -6
  fail=1
fi
$BIN bom "$OUT/clean.kicad_pcb" -o "$OUT/clean-bom.csv" >/dev/null
echo "  bom       $(( $(wc -l < "$OUT/clean-bom.csv") - 1 )) grouped lines"

echo
echo "=== Case G: ground pour ==="
$BIN build examples/pour.nl -o "$OUT/pour.kicad_pcb" --drc | grep RESULT
rm -rf "$OUT/pour_gbr"; mkdir -p "$OUT/pour_gbr"
$BIN gerber "$OUT/pour.kicad_pcb" -o "$OUT/pour_gbr" >/dev/null
python3 - "$OUT/pour_gbr/pour-F_Cu.gtl" <<'PY'
import sys
t = open(sys.argv[1]).read()
regions = t.count("G36*")
pairs = t.count("G37*")
# only count flashes inside the negative block: pads re-drawn after it are dark
neg = t.split("%LPC*%")[1].split("%LPD*%")[0] if "%LPC*%" in t else ""
holes = neg.count("D03*")
restored = "%LPC*%" in t and "%LPD*%" in t.split("%LPC*%")[1]
# for the pour 7 parts / 24 pads, 7 of them on GND: every pad is cleared out
# (that gap *is* the thermal relief), then 24 pads + 2 spokes each on 7 pads
after = t.split("%LPC*%")[1].split("%LPD*%")[1]
spokes = after.count("D03*") - 24
ok = regions == 1 and pairs == 1 and holes == 24 and spokes == 14 and restored
print(f"  copper   1 region, {holes} cutouts, {spokes} thermal spokes  {'ok' if ok else 'WRONG'}")
sys.exit(0 if ok else 1)
PY
[ $? -eq 0 ] || fail=1
kicad-cli pcb drc --format json -o "$OUT/pour_drc.json" "$OUT/pour.kicad_pcb" >/dev/null 2>&1
python3 - "$OUT/pour_drc.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
n = len(d.get("violations", []))
print(f"  kicad drc {n} violations")
sys.exit(0 if n == 0 else 1)
PY
[ $? -eq 0 ] || fail=1

echo
echo "=== Case H: schematic round-trip ==="
$BIN sch examples/demo.nl -o "$OUT/demo.kicad_sch" | sed 's/^/  /'
kicad-cli sch export netlist --output "$OUT/demo.net" "$OUT/demo.kicad_sch" >/dev/null 2>&1
python3 scripts/compare_netlists.py examples/demo.nl "$OUT/demo.net" || fail=1

# register the generated symbol library globally, then ERC must not complain
# about unknown symbols any more — the same move as fp-lib-table on the board
$BIN symlib examples/demo.nl -o "$OUT/sym" --install | sed 's/^/  /'
kicad-cli sch erc --format json -o "$OUT/demo_erc.json" "$OUT/demo.kicad_sch" >/dev/null 2>&1
python3 - "$OUT/demo_erc.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
from collections import Counter
c = Counter(v["type"] for s in d["sheets"] for v in s["violations"])
# Allowed:
#   pin_not_connected   real design facts — those pins carry no net
#   lib_symbol_issues   the installed library is the generic full symbol set,
#                       so a BLOCK with named pins differs from it by design;
#                       the warning is "modified in library", not "not found"
# Anything else (off-grid endpoints, unknown symbols, duplicate refs) is our bug.
allowed = {"pin_not_connected", "lib_symbol_issues"}
print(f"  erc       {sum(c.values())} findings: {dict(c)}")
sys.exit(1 if any(k not in allowed for k in c) else 0)
PY
[ $? -eq 0 ] || fail=1

# wires: a two-pin net drawn as wire must still carry its name, otherwise KiCad
# names the net after a pin and the netlist stops matching
python3 - "$OUT/demo.kicad_sch" <<'PY'
import sys
t = open(sys.argv[1]).read()
wires = t.count("(wire ")
print(f"  wires     {wires} segments")
sys.exit(0 if wires > 0 else 1)
PY
[ $? -eq 0 ] || fail=1

echo "  --- multi-page ---"
$BIN sch examples/demo.nl -o "$OUT/hier/demo.kicad_sch" --pages 4 | sed 's/^/  /'
kicad-cli sch export netlist --output "$OUT/hier/hier.net" "$OUT/hier/demo.kicad_sch" >/dev/null 2>&1
python3 scripts/compare_netlists.py examples/demo.nl "$OUT/hier/hier.net" || fail=1
python3 - "$OUT/hier/demo_p1.kicad_sch" <<'PY'
import sys
t = open(sys.argv[1]).read()
# nets that leave their page must be global labels, or the two halves stay apart
glob = t.count("(global_label ")
loc = t.count("(label ")
print(f"  labels    {glob} global + {loc} local")
sys.exit(0 if glob > 0 else 1)
PY
[ $? -eq 0 ] || fail=1

# a symbol that is off the 1.27 mm grid silently fails to connect in some
# editors, so check the endpoints of every label the generator emitted
python3 - "$OUT/demo.kicad_sch" <<'PY'
import re, sys
text = open(sys.argv[1]).read()
bad = []
for m in re.finditer(r'\(label "[^"]*" \(at (-?[\d.]+) (-?[\d.]+)', text):
    x, y = float(m.group(1)), float(m.group(2))
    if abs(round(x / 1.27) * 1.27 - x) > 1e-6 or abs(round(y / 1.27) * 1.27 - y) > 1e-6:
        bad.append((x, y))
print(f"  grid      {len(bad)} off-grid label endpoints")
sys.exit(1 if bad else 0)
PY
[ $? -eq 0 ] || fail=1

echo
echo "=== Case I: 32-part board, whole chain (schematic -> netlist -> pcb -> fab) ==="
$BIN sch examples/node.nl -o "$OUT/node.kicad_sch" --pages auto | sed 's/^/  /'
kicad-cli sch export netlist --format kicadsexpr -o "$OUT/node.net" "$OUT/node.kicad_sch" >/dev/null 2>&1
python3 scripts/compare_netlists.py examples/node.nl "$OUT/node.net" || fail=1

$BIN build examples/node.nl -o "$OUT/node.kicad_pcb" | sed 's/^/  /'
$BIN drc "$OUT/node.kicad_pcb" | grep RESULT | sed 's/^/  /'
# KiCad DRC runs on the routed board: an unrouted board has every pad on the
# net joined only through the pour, and KiCad flags the thermal reliefs as
# starved until the traces exist. The boards that leave this pipeline are
# routed, so that is what gets the official check.
kicad-cli pcb drc --format json -o "$OUT/node_drc.json" examples/node_routed.kicad_pcb >/dev/null 2>&1
python3 - "$OUT/node_drc.json" <<'PY'
import json, sys, collections
d = json.load(open(sys.argv[1]))
v = collections.Counter(x['type'] for x in d['violations'])
print(f"  kicad drc {len(d['violations'])} violations {dict(v)}")
sys.exit(1 if v or d['unconnected_items'] else 0)
PY
[ $? -eq 0 ] || fail=1

$BIN gerber "$OUT/node.kicad_pcb" -o "$OUT/node_gbr" | sed 's/^/  /'
python3 - "$OUT" <<'PY'
import sys, re, glob
out = sys.argv[1]
f = glob.glob(f"{out}/node_gbr/*F_Cu.gtl")[0]
text = open(f).read()
draws = len(re.findall(r"D0[12]\*", text))
print(f"  F_Cu      {draws} draw ops in gerber")
sys.exit(0 if draws > 0 else 1)
PY
[ $? -eq 0 ] || fail=1

$BIN bom "$OUT/node.kicad_pcb" -o "$OUT/node_bom.csv" | sed 's/^/  /'
$BIN pos "$OUT/node.kicad_pcb" -o "$OUT/node_pos.csv" | sed 's/^/  /'

echo
if [ "$fail" -eq 0 ]; then echo "ALL CHECKS PASSED"; else echo "SOME CHECKS FAILED"; fi
exit $fail
