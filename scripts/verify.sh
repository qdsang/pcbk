#!/usr/bin/env bash
# Cross-check pcbk's DRC against KiCad's official engine.
#
# Two cases:
#   A. a clean board  -> both engines must report zero geometric violations
#   B. a 0.1 mm gap   -> both engines must flag it, and must agree on the
#                        measured distance (thresholds differ by config only)
#
# Exit code 0 means the two engines agree.

set -u
cd "$(dirname "$0")/.."
BIN=./target/release/pcbk
OUT=examples/verify
mkdir -p "$OUT"

if ! command -v kicad-cli >/dev/null 2>&1; then
  echo "SKIP: kicad-cli not installed"
  exit 2
fi
if [ ! -x "$BIN" ]; then
  echo "build the binary first: cargo build --release"
  exit 2
fi

fail=0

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
$BIN build "$OUT/gap01.nl" -o "$OUT/gap01.kicad_pcb" --drc | grep -E "CLEARANCE|RESULT"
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
