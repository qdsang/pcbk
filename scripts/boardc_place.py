#!/usr/bin/env python3
"""Place a netlist with boardc's floorplanner, then hand the coordinates back.

pcbk has its own placement pass, but it is a greedy one: centre the biggest chip,
then push everything else into the corridors around it, and accept whatever wire
length that produces. boardc solves it the other way round -- a global
wirelength floorplanner followed by a legaliser -- which is a better shape for
this problem.

The two tools do not share a format, so the handover goes through the one thing
they both speak: a KiCad board. pcbk writes a rough board, boardc imports it,
re-places it, and we copy the resulting coordinates back onto the netlist. pcbk
then builds the real board from those coordinates, so its footprints, DRC,
copper pours and Gerbers are untouched -- boardc only ever supplies numbers.

Connectors are pinned to their edges before the handoff. Left free, the
floorplanner treats a 15-pin header as just another part with a lot of nets and
parks it next to the chip, which collapses the ratsnest and produces a board
nobody can plug anything into.

    scripts/boardc_place.py examples/esp32dev.nl /tmp/placed.nl

Environment: PCBK and BOARDC override the binary paths.
"""

import json
import os
import re
import subprocess
import sys
import tempfile

PCBK = os.environ.get("PCBK", "./target/release/pcbk")
BOARDC = os.environ.get("BOARDC", ".tools/boardc/boardc")

# Refs that must stay on the edge they were given. Anything starting with J is a
# connector; add others on the command line with --lock.
EDGE_PREFIX = ("J",)


def run(cmd, **kw):
    r = subprocess.run(cmd, capture_output=True, text=True, **kw)
    if r.returncode != 0:
        sys.stderr.write(f"{cmd[0]} failed:\n{r.stdout}\n{r.stderr}\n")
        sys.exit(1)
    return r


def lock_and_unplace(spec: str, locked: set) -> str:
    """Keep the connectors where they are, drop everyone else's coordinates."""
    blocks = spec.split("[[placements]]")
    out = [blocks[0]]
    for b in blocks[1:]:
        m = re.search(r'refdes = "([^"]+)"', b)
        ref = m.group(1) if m else ""
        if ref in locked:
            b = b.replace("locked = false", "locked = true")
        else:
            b = re.sub(r"\[placements\.pos\]\nx = -?\d+\ny = -?\d+\n\n?", "", b)
        out.append(b)
    return "[[placements]]".join(out)



def proximity_rules(spec: str, locked: set) -> str:
    """Tell the floorplanner who belongs next to whom.

    boardc optimises half-perimeter wire length, and a crystal is invisible to
    that measure: Y1 talks to C5 and C6 and to ground, never to the chip, so its
    bounding box is unchanged whether it sits beside U1 or in a corner. The
    result is a board that routes (the trace is just long) and looks assembled
    by a machine that never read the schematic.

    cap_proximity is boardc's own answer to this. It is nominally a capacitor
    rule, but the mechanism is "keep these two parts within N mm", so it covers
    a crystal, its load caps, a current-limit resistor and its LED just as well.
    """
    import tomllib
    from collections import Counter

    data = tomllib.loads(spec)
    nets = {p["refdes"]: p.get("pin_nets", {}) for p in data.get("placements", [])}
    if not nets:
        return spec

    pins = Counter(n for d in nets.values() for n in d.values())
    ground = pins.most_common(1)[0][0] if pins else ""
    pads = {r: len(d) for r, d in nets.items()}
    main = max(pads, key=pads.get) if pads else None

    rules = []
    for ref, d in nets.items():
        if ref in locked or ref == main:
            continue
        named = [n for n in d.values() if n != ground]

        # A decoupling capacitor is two pads, one of them ground, the other a
        # rail that some chip drives. Those, and only those, get pinned close:
        # applying the same rule to every small part pulls the whole board into
        # one corner, which is exactly what a wirelength floorplanner already
        # does too well on its own.
        if len(d) == 2 and ground in d.values() and len(named) == 1:
            owners = [r for r, od in nets.items() if r != ref and named[0] in od.values()]
            if not owners:
                continue
            anchor = max(owners, key=lambda r: pads[r])
            rules.append((ref, anchor, 3_000_000))
            continue

        # A crystal talks to its load caps and to ground, never to the chip, so
        # wirelength cannot place it. Four pads with a clock-looking net is the
        # pattern worth special-casing.
        clockish = any(k in n.upper() for n in named for k in ("XTAL", "OSC", "CLK"))
        if clockish and main:
            rules.append((ref, main, 6_000_000))

    if not rules:
        return spec
    block = "".join(
        f'[[constraints.cap_proximity]]\ncap_refdes = "{r}"\nic_refdes = "{a}"\nmax_dist_nm = {d}\n\n'
        for r, a, d in rules
    )
    # The key is already declared as an empty array up in [constraints]; drop
    # that line and append the tables at the end, where nothing follows them.
    spec = spec.replace("cap_proximity = []\n", "")
    return spec.rstrip("\n") + "\n\n" + block


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) < 2:
        sys.exit(__doc__.strip().splitlines()[-1])
    inp, outp = args[0], args[1]

    locked = {r for r in (os.environ.get("BOARDC_LOCK") or "").split(",") if r}
    tmp = tempfile.mkdtemp(prefix="pcbk-boardc-")

    # 1. A rough pcbk board. Only its footprints and nets are used; the
    #    coordinates are thrown away in step 3.
    rough = os.path.join(tmp, "rough.kicad_pcb")
    run([PCBK, "build", inp, "-o", rough])

    # 2. boardc reads that as a self-contained spec.
    spec = os.path.join(tmp, "board.toml")
    run([BOARDC, "import-kicad", rough, "-o", spec])

    text = open(spec).read()
    allrefs = re.findall(r'refdes = "([^"]+)"', text)
    if not locked:
        locked = {r for r in allrefs if r.startswith(EDGE_PREFIX)}
    text = lock_and_unplace(text, locked)
    text = proximity_rules(text, locked)
    open(spec, "w").write(text)

    # 3. Global floorplan + legalisation.
    placed = os.path.join(tmp, "placed.json")
    run([BOARDC, "place", spec, "-o", placed, "--floorplan"])

    data = json.load(open(placed))

    # boardc works in nanometres with +Y up; pcbk in millimetres with +Y down.
    pos = {}
    for p in data.get("placements", []):
        r = p["refdes"]
        pos[r] = (p["pos"]["x"] / 1e6, -p["pos"]["y"] / 1e6, p.get("rot_deg", 0.0))

    # 4. Write the coordinates back onto the netlist. A part line that already
    #    had `@ x y` keeps its footprint and value, only the position changes.
    src = open(inp).read().splitlines()
    out = []
    seen = 0
    for line in src:
        stripped = line.split("#")[0].strip()
        if stripped.startswith("part "):
            toks = stripped.split()
            ref = toks[1] if len(toks) > 1 else None
            if ref and ref in pos:
                x, y, rot = pos[ref]
                head = re.sub(r"\s+@\s+[-\d.]+\s+[-\d.]+(\s+[-\d.]+)?", "", stripped)
                comment = ""
                if "#" in line:
                    comment = "  " + line[line.index("#"):].strip()
                out.append(f"{head} @ {x:.3f} {y:.3f} {rot:g}{comment}")
                seen += 1
                continue
        out.append(line)
    open(outp, "w").write("\n".join(out) + "\n")

    print(f"boardc   {seen} parts placed, {len(locked)} pinned  -> {outp}")
    print(f"         intermediates in {tmp}")


if __name__ == "__main__":
    main()