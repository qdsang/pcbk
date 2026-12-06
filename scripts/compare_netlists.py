#!/usr/bin/env python3
"""Compare a pcbk netlist against a netlist exported by KiCad from the
schematic we generated.

The whole point of the schematic generator is that it is not trusted: the file
is handed to KiCad, KiCad tells us what it thinks the circuit is, and that
answer is compared against the netlist we started from. Single-pin nets are
ignored — KiCad turns every unconnected pin into its own net, which is a fact
about the design, not a mismatch.
"""
import re
import sys


def parse_pcbk(path):
    nets = {}
    for line in open(path):
        line = line.split("#", 1)[0].strip()
        if not line or not line.startswith("net "):
            continue
        toks = line.split()
        name, pins = toks[1], toks[2:]
        nets[name] = {tuple(p.rsplit(".", 1)) for p in pins}
    return nets


def parse_kicad(path):
    text = open(path).read()
    start = text.find("(nets")
    if start < 0:
        return {}
    body = text[start:]
    nets = {}
    # one block per net: (net (code "1") (name "/GND") ... (node (ref "R1") (pin "2") ...))
    for m in re.finditer(r'\(net \(code "\d+"\) \(name "([^"]+)"\)(.*?)(?=\n    \(net |\Z)', body, re.S):
        name = m.group(1)
        # KiCad prefixes every net with its sheet path: "/GND" on a flat sheet,
        # "P1/GND" inside a hierarchical one. Neither prefix is part of the name.
        name = re.sub(r"^(/[^/]*)+/", "", name).lstrip("/")
        pins = set(re.findall(r'\(node \(ref "([^"]+)"\) \(pin "([^"]+)"\)', m.group(2)))
        nets[name] = pins
    return nets


def main():
    if len(sys.argv) != 3:
        print("usage: compare_netlists.py <in.nl> <kicad.net>")
        return 2
    want = {k: v for k, v in parse_pcbk(sys.argv[1]).items() if len(v) > 1}
    got_all = parse_kicad(sys.argv[2])
    got = {k: v for k, v in got_all.items() if len(v) > 1}

    bad = []
    for name in sorted(set(want) | set(got)):
        a, b = want.get(name, set()), got.get(name, set())
        if a != b:
            missing = sorted(f"{r}.{p}" for r, p in a - b)
            extra = sorted(f"{r}.{p}" for r, p in b - a)
            bad.append((name, missing, extra))

    total_pins = sum(len(v) for v in want.values())
    if bad:
        print(f"  netlist   MISMATCH  {len(bad)} net(s) differ")
        for name, missing, extra in bad:
            print(f"    {name}: missing={missing} extra={extra}")
        return 1
    print(f"  netlist   {len(want)} nets / {total_pins} pins match KiCad's exported netlist")
    return 0


if __name__ == "__main__":
    sys.exit(main())