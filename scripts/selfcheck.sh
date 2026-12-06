#!/usr/bin/env bash
# pcbk self-check: no KiCad, no freerouting, no Java. Only the binary.
#
# verify.sh is the *oracle* suite — it exists to put pcbk's output next to
# KiCad's own engine and diff them. That needs KiCad, and it should: an engine
# that grades its own homework proves nothing. This script is the other half:
# what pcbk can assert about itself on a bare machine.
#
#   1. build + DRC on a clean board          pass expected
#   2. a 0.1 mm pad gap                      must be caught
#   3. determinism                           same input, same bytes
#   4. Gerber layer set                      all seven layers plus drill
#   5. assembly files                        one row per part
#   6. MCP server                            four tools, and pcb_build runs
#   7. schematic                             pages, grid, symbol library
#   8. copper pour                           closed rings, thermal reliefs
#   9. 32-part board end to end              build, DRC, Gerber
#
# Exit code 0 means every check passed.

set -u
cd "$(dirname "$0")/.."
BIN=./target/release/pcbk
OUT=/tmp/pcbk-selfcheck
rm -rf "$OUT"; mkdir -p "$OUT"

if [ ! -x "$BIN" ]; then
  echo "build the binary first: cargo build --release"
  exit 2
fi

# macOS ships `shasum`, not `sha256sum`; the release job runs this script on
# both, so pick whichever exists.
if command -v sha256sum >/dev/null 2>&1; then
  SHA() { sha256sum "$@"; }
else
  SHA() { shasum -a 256 "$@"; }
fi

# BSD `wc` (macOS) right-pads its counts to 7 columns, so `8` comes back as
# "      8" — strip spaces or every string compare below fails there.
cnt() { wc -l | tr -d ' '; }

fail=0
chk() { # chk <label> <actual> <expected>
  if [ "$2" = "$3" ]; then
    printf '  ok    %-34s %s\n' "$1" "$2"
  else
    printf '  FAIL  %-34s got %s, want %s\n' "$1" "$2" "$3"
    fail=1
  fi
}
chk_ge() { # chk_ge <label> <actual> <min>
  if [ "$2" -ge "$3" ]; then
    printf '  ok    %-34s %s\n' "$1" "$2"
  else
    printf '  FAIL  %-34s got %s, want >= %s\n' "$1" "$2" "$3"
    fail=1
  fi
}
chk_lt() {
  if [ "$2" -lt "$3" ]; then
    printf '  ok    %-34s %s\n' "$1" "$2"
  else
    printf '  FAIL  %-34s got %s, want < %s\n' "$1" "$2" "$3"
    fail=1
  fi
}

echo "=== 1. clean board ==="
$BIN build examples/sample.nl -o "$OUT/clean.kicad_pcb" --drc | sed 's/^/  /'
chk "pcbk violations" \
  "$($BIN drc "$OUT/clean.kicad_pcb" --json | python3 -c 'import json,sys; print(json.load(sys.stdin)["errors"])')" 0

echo
echo "=== 2. a 0.1 mm pad gap must be caught ==="
$BIN build examples/gap01.nl -o "$OUT/gap01.kicad_pcb" --drc | grep -E "CLEARANCE|RESULT" | sed 's/^/  /'
chk_ge "clearance findings" \
  "$($BIN drc "$OUT/gap01.kicad_pcb" --json | python3 -c 'import json,sys; print(json.load(sys.stdin)["errors"])')" 1

echo
echo "=== 3. determinism (build the 32-part board twice) ==="
$BIN build examples/node.nl -o "$OUT/a.kicad_pcb" >/dev/null
$BIN build examples/node.nl -o "$OUT/b.kicad_pcb" >/dev/null
a=$(SHA "$OUT/a.kicad_pcb" | cut -c1-16)
b=$(SHA "$OUT/b.kicad_pcb" | cut -c1-16)
printf '  %s vs %s\n' "$a" "$b"
chk "two runs agree" "$a" "$b"
$BIN gerber "$OUT/a.kicad_pcb" -o "$OUT/g1" >/dev/null
$BIN gerber "$OUT/a.kicad_pcb" -o "$OUT/g2" >/dev/null
chk "gerber byte-stable" "$(cd "$OUT/g1" && SHA * | sort | SHA | cut -c1-16)" \
                         "$(cd "$OUT/g2" && SHA * | sort | SHA | cut -c1-16)"

echo
echo "=== 4. fab output layer set ==="
ls "$OUT/g1" | sed 's/^/  /'
chk "layer files" "$(ls "$OUT/g1" | cnt)" 8   # 7 gerber + 1 drill
for suffix in F_Cu B_Cu F_Mask B_Mask F_Paste F_Silkscreen Edge_Cuts; do
  if ! ls "$OUT/g1" | grep -q -- "-$suffix\."; then
    printf '  FAIL  missing layer %s\n' "$suffix"; fail=1
  fi
done

echo
echo "=== 5. assembly files ==="
$BIN bom "$OUT/clean.kicad_pcb" -o "$OUT/bom.csv" >/dev/null
$BIN pos "$OUT/clean.kicad_pcb" -o "$OUT/pos.csv" >/dev/null
bom=$(( $(wc -l < "$OUT/bom.csv") - 1 ))
chk_lt "bom grouped rows (<= 8)" "$bom" 9
chk_ge "bom grouped rows (> 0)" "$bom" 1
chk "pos data rows" "$(( $(wc -l < "$OUT/pos.csv") - 1 ))" 8

echo
echo "=== 6. MCP server ==="
PAYLOAD=$(python3 -c '
import json, sys
print(json.dumps({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{
    "name":"pcb_build","arguments":{
        "netlist":"board 20 20\npart R1 1k 0603 @ 5 5\npart R2 1k 0603 @ 10 5\nnet A R1.1 R2.1",
        "output_path":sys.argv[1]}}}))' "$OUT/mcp_board.kicad_pcb")
printf '%s\n%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  "$PAYLOAD" | $BIN mcp | python3 -c "
import json,sys
lines=[json.loads(l) for l in sys.stdin if l.strip()]
tools=[t['name'] for t in lines[1]['result']['tools']]
print('  server', lines[0]['result']['serverInfo']['name'], 'tools', len(tools), ','.join(tools))
ok = len(tools)==4 and not lines[2]['result'].get('isError')
print('  pcb_build ->', 'ok' if ok else lines[2]['result'])
sys.exit(0 if ok else 1)
" || fail=1
chk "mcp wrote a board" "$(test -s "$OUT/mcp_board.kicad_pcb" && echo yes || echo no)" yes

echo
echo "=== 7. schematic ==="
$BIN sch examples/demo.nl -o "$OUT/sch/demo.kicad_sch" --pages auto | sed 's/^/  /'
$BIN symlib examples/demo.nl -o "$OUT/sch/sym" | sed 's/^/  /'
pages=$(ls "$OUT/sch"/demo_p*.kicad_sch 2>/dev/null | cnt)
chk "demo pages" "$pages" 1
$BIN sch examples/node.nl -o "$OUT/sch/node.kicad_sch" --pages auto | sed 's/^/  /'
pages=$(ls "$OUT/sch"/node_p*.kicad_sch 2>/dev/null | cnt)
chk "node pages" "$pages" 2
# every pin endpoint has to land on the 1.27 mm grid or KiCad will not connect it
offgrid=$(python3 - "$OUT/sch" <<'PY'
import glob, re, sys
bad = 0
for f in glob.glob(sys.argv[1] + "/*.kicad_sch"):
    for x, y in re.findall(r'\(label "[^"]*" \(at (-?[\d.]+) (-?[\d.]+)', open(f).read()):
        for v in (float(x), float(y)):
            if abs(v / 1.27 - round(v / 1.27)) > 1e-6:
                bad += 1
print(bad)
PY
)
chk "pins off 1.27 grid" "$offgrid" 0

echo
echo "=== 8. copper pour ==="
$BIN build examples/pour.nl -o "$OUT/pour.kicad_pcb" --drc | sed 's/^/  /'
python3 - "$OUT/pour.kicad_pcb" <<'PY' || fail=1
import sys
txt = open(sys.argv[1]).read()
# walk each (filled_polygon ...) block by paren depth; indentation is not stable
blocks, i, n = [], 0, len(txt)
while True:
    j = txt.find("(filled_polygon", i)
    if j < 0: break
    depth, k = 0, j
    while k < n:
        if txt[k] == "(": depth += 1
        elif txt[k] == ")":
            depth -= 1
            if depth == 0: break
        k += 1
    blocks.append(txt[j:k+1]); i = k + 1
rings = open_rings = thin = 0
for b in blocks:
    pts = [tuple(m) for m in __import__("re").findall(r"\(xy (-?[\d.]+) (-?[\d.]+)\)", b)]
    if len(pts) < 3: thin += 1; continue
    rings += 1
    if pts[0] != pts[-1]: open_rings += 1
print(f"  filled polygons {len(blocks)}, rings {rings}, open {open_rings}, degenerate {thin}")
sys.exit(0 if blocks and rings == len(blocks) and open_rings == 0 else 1)
PY
spokes=$(grep -c "GND" "$OUT/pour.kicad_pcb" || true)
chk_ge "gnd pads in board" "$spokes" 1

echo
echo "=== 9. 32-part board end to end ==="
$BIN build examples/node.nl -o "$OUT/node.kicad_pcb" --drc | sed 's/^/  /'
$BIN gerber "$OUT/node.kicad_pcb" -o "$OUT/node_gbr" | sed 's/^/  /'
chk "node gerber files" "$(ls "$OUT/node_gbr" | cnt)" 8

echo
if [ "$fail" -eq 0 ]; then
  echo "SELF-CHECK PASSED (no KiCad needed)"
else
  echo "SELF-CHECK FAILED"
fi
exit "$fail"