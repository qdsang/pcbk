#!/usr/bin/env python3
"""Compare a netlist with the board built from it, pin by pin.

This is deliberately a second, independent implementation: the Rust code
builds the board, so asking the same code whether it built correctly proves
nothing. Here a pin either exists on the board with the right net or it does
not.

Pin numbers are not compared absolutely, because `swap` deliberately permutes
nets across a header's pins. What must hold is the count per (reference, net):
a swap may move a net from pin 1 to pin 14, it may not drop one.

Usage: audit.py <netlist.nl> <board.kicad_pcb>
"""
import re
import sys


def netlist(path):
    parts, nets, swaps = {}, {}, {}
    for line in open(path, encoding="utf-8"):
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        tok = line.split()
        if tok[0] == "part":
            parts[tok[1]] = tok[2]
        elif tok[0] == "net":
            nets[tok[1]] = [p for p in tok[2:]]
        elif tok[0] == "swap":
            swaps[tok[1]] = tok[2:]
    return parts, nets, swaps


def board(path):
    src = open(path, encoding="utf-8").read()
    refs = {}
    for chunk in src.split("\n  (footprint ")[1:]:
        m = re.search(r'\(property "Reference" "([^"]+)"', chunk)
        if not m:
            continue
        ref = m.group(1)
        pads = {}
        # Each pad is one balanced s-expression; take the (net N "NAME") inside.
        for pm in re.finditer(r'\(pad "([^"]+)"', chunk):
            start = pm.start()
            depth, i = 0, start
            while i < len(chunk):
                if chunk[i] == "(":
                    depth += 1
                elif chunk[i] == ")":
                    depth -= 1
                    if depth == 0:
                        break
                i += 1
            body = chunk[start:i]
            nm = re.search(r'\(net (\d+) "([^"]*)"\)', body)
            pads[pm.group(1)] = nm.group(2) if nm and nm.group(1) != "0" else None
        refs[ref] = pads
    return refs


def main():
    nl_path, pcb_path = sys.argv[1], sys.argv[2]
    parts, nets, swaps = netlist(nl_path)
    refs = board(pcb_path)

    problems = []

    # 1. every part named in the netlist reached the board
    for ref in parts:
        if ref not in refs:
            problems.append(f"missing part {ref}")

    # 2. per (reference, net) pin count is preserved — swap may permute, not delete
    want, have = {}, {}
    for net, pins in nets.items():
        for p in pins:
            ref, _, pin = p.partition(".")
            want[(ref, net)] = want.get((ref, net), 0) + 1
    named = set()
    for net, pins in nets.items():
        for p in pins:
            r, _, pn = p.partition(".")
            named.add((r, pn))
    for ref, pads in refs.items():
        for pin, net in pads.items():
            if net is None and (ref, pin) in named:
                problems.append(f"pad {ref}.{pin} is in the netlist but has no net")
            elif net is not None:
                have[(ref, net)] = have.get((ref, net), 0) + 1

    for key, n in sorted(want.items()):
        if have.get(key, 0) != n:
            problems.append(f"{key[0]} on {key[1]}: netlist {n}, board {have.get(key, 0)}")
    for key, n in sorted(have.items()):
        if key not in want:
            problems.append(f"{key[0]} on {key[1]}: {n} pads on board, not in netlist")

    # 3. each net exists on the board at all
    for net in nets:
        if not any(net == v for pads in refs.values() for v in pads.values()):
            problems.append(f"net {net} has no pad on the board")

    pins_nl = sum(len(v) for v in nets.values())
    pins_pcb = sum(1 for pads in refs.values() for v in pads.values() if v is not None)
    print(f"netlist pins {pins_nl}  board pads with net {pins_pcb}  parts {len(parts)}")
    if problems:
        print(f"FAIL {len(problems)}")
        for p in problems[:20]:
            print("  " + p)
        return 1
    print("AUDIT PASS (every netlist pin is on the board under its net)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
