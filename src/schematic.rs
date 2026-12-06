//! L1: schematic generation.
//!
//! The board flow starts from a netlist, which is what a schematic *compiles
//! to*. That is fine for an agent but leaves a human with nothing to look at,
//! so this module goes back up one level and emits a real `.kicad_sch`.
//!
//! Design choice — connectivity by label, not by wire:
//! every pin gets a local label carrying its net name, and KiCad joins labels
//! with the same text. Drawing actual wires would mean routing a schematic,
//! which is the same NP-hard graph problem as routing a board; labels are how
//! engineers draw dense schematics by hand anyway.
//!
//! Verification is the interesting part: `kicad-cli sch export netlist` reads
//! the generated file and hands back a netlist, which is compared against the
//! one we started from. If the two disagree, the schematic is wrong — no
//! eyeballing required.

use crate::model::{Netlist, Part};
use std::collections::BTreeMap;

/// Symbol body width, mm.
const BODY_W: f64 = 12.7;
/// Pin length, mm.
const PIN_LEN: f64 = 3.81;
/// Pin pitch, mm. Two grid steps instead of one: at 2.54 the net labels of a
/// 4-pin-per-side symbol collide in a printout, and a schematic nobody can read
/// is not worth generating.
const PITCH: f64 = 5.08;
/// Horizontal distance between placed symbols, mm — a multiple of 1.27 so pin
/// endpoints land on KiCad's connection grid (off-grid pins make ERC complain
/// and, worse, silently fail to connect in some editors).
const CELL_W: f64 = 76.2;
/// Left margin and row gap, also grid multiples.
const MARGIN: f64 = 45.72;
const ROW_GAP: f64 = 38.1;

/// Deterministic UUID so two runs produce byte-identical files.
fn uuid(n: usize) -> String {
    format!("{:08x}-0000-4000-8000-{:012x}", n, n)
}

/// Pin geometry of the generic box symbol used for every part.
struct Geom {
    pins: usize,
    rows_left: usize,
    rows_right: usize,
    top_y: f64,
    height: f64,
}

fn geom(n: usize) -> Geom {
    let rows_left = n.div_ceil(2);
    let rows_right = n / 2;
    let rows = rows_left.max(rows_right).max(1);
    let top_y = (rows as f64 - 1.0) * PITCH / 2.0;
    Geom {
        pins: n,
        rows_left,
        rows_right,
        top_y,
        height: (rows as f64 - 1.0) * PITCH + 2.0 * PITCH,
    }
}

/// Position of pin `i` (0-based) in symbol coordinates, plus its orientation.
fn pin_pos(g: &Geom, i: usize) -> (f64, f64, usize) {
    let (side, row) = if i < g.rows_left {
        (0usize, i)
    } else {
        (1usize, i - g.rows_left)
    };
    let x = if side == 0 {
        -(BODY_W / 2.0 + PIN_LEN)
    } else {
        BODY_W / 2.0 + PIN_LEN
    };
    let y = g.top_y - row as f64 * PITCH;
    (x, y, if side == 0 { 0 } else { 180 })
}

/// Emit the whole schematic as KiCad S-expression text.
pub fn to_kicad_sch(nl: &Netlist) -> String {
    // pin -> net name, from the netlist itself
    let mut pin_net: BTreeMap<(String, String), String> = BTreeMap::new();
    for net in &nl.nets {
        for (r, p) in &net.pins {
            pin_net.insert((r.clone(), p.clone()), net.name.clone());
        }
    }

    // every distinct pin count gets one symbol definition
    let mut pin_counts: Vec<usize> = Vec::new();
    for part in &nl.parts {
        let n = part.spec.pads().len();
        if !pin_counts.contains(&n) {
            pin_counts.push(n);
        }
    }
    pin_counts.sort_unstable();

    let root = uuid(0);
    let mut o = String::new();
    o.push_str("(kicad_sch (version 20231120) (generator eeschema)\n");
    o.push_str(&format!("  (uuid {root})\n"));
    o.push_str("  (paper \"A3\")\n");
    o.push_str("  (lib_symbols\n");
    for &n in &pin_counts {
        o.push_str(&symbol_def(n));
    }
    o.push_str("  )\n");

    // place parts on a 3-column grid, row heights driven by the tallest symbol
    let mut counter = 1usize;
    let mut x = MARGIN;
    let mut y = MARGIN;
    let mut row_h = 0.0f64;
    let mut col = 0;

    for part in &nl.parts {
        let pads = part.spec.pads();
        let n = pads.len();
        let g = geom(n);
        if col == 3 {
            col = 0;
            x = MARGIN;
            y += row_h + ROW_GAP;
            row_h = 0.0;
        }
        row_h = row_h.max(g.height);

        o.push_str(&instance(part, n, x, y, counter));
        counter += 1;

        // labels sit exactly on the pin endpoints; that is what makes the
        // connection exist as far as KiCad is concerned
        for (i, pad) in pads.iter().enumerate() {
            let pin_no = pad.number.to_string();
            let Some(net) = pin_net.get(&(part.reference.clone(), pin_no.clone())) else {
                continue;
            };
            let (px, py, ang) = pin_pos(&g, i);
            // symbol space has y growing up, the sheet has y growing down
            let lx = x + px;
            let ly = y - py;
            // left-side pins get the text running leftwards, otherwise the label
            // sits on top of the pin number
            let justify = if ang == 0 { "right bottom" } else { "left bottom" };
            o.push_str(&format!(
                "  (label \"{}\" (at {} {} 0)\n    (effects (font (size 1.27 1.27)) (justify {}))\n    (uuid {})\n  )\n",
                esc(&net),
                num(lx),
                num(ly),
                justify,
                uuid(counter * 100 + i)
            ));
        }

        x += CELL_W;
        col += 1;
    }

    o.push_str(&format!(
        "  (sheet_instances (path \"/\" (page \"1\")))\n)\n"
    ));
    o
}

fn symbol_def(n: usize) -> String {
    let g = geom(n);
    let name = format!("DIP{n}");
    let top = g.top_y + PITCH;
    let bottom = g.top_y - (g.rows_left.max(g.rows_right) as f64 - 1.0) * PITCH - PITCH;
    let mut s = String::new();
    s.push_str(&format!(
        "    (symbol \"pcbk:{name}\"\n      (pin_names (offset 1.016)) (exclude_from_sim no) (in_bom yes) (on_board yes)\n"
    ));
    s.push_str(&format!(
        "      (property \"Reference\" \"U\" (at 0 {} 0) (effects (font (size 1.27 1.27))))\n",
        num(top + 1.27)
    ));
    s.push_str(&format!(
        "      (property \"Value\" \"{name}\" (at 0 {} 0) (effects (font (size 1.27 1.27))))\n",
        num(bottom - 1.27)
    ));
    s.push_str("      (property \"Footprint\" \"\" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))\n");
    s.push_str("      (property \"Datasheet\" \"\" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))\n");
    s.push_str(&format!(
        "      (symbol \"{name}_0_1\"\n        (rectangle (start {} {}) (end {} {})\n          (stroke (width 0.254) (type default)) (fill (type background)))\n      )\n",
        num(-BODY_W / 2.0),
        num(top),
        num(BODY_W / 2.0),
        num(bottom)
    ));
    s.push_str(&format!("      (symbol \"{name}_1_1\"\n"));
    for i in 0..n {
        let (px, py, ang) = pin_pos(&g, i);
        s.push_str(&format!(
            "        (pin passive line (at {} {} {}) (length {})\n          (name \"~\" (effects (font (size 1.27 1.27)))) (number \"{}\" (effects (font (size 1.27 1.27)))))\n",
            num(px),
            num(py),
            ang,
            num(PIN_LEN),
            i + 1
        ));
    }
    s.push_str("      )\n    )\n");
    s
}

fn instance(part: &Part, n: usize, x: f64, y: f64, id: usize) -> String {
    let g = geom(n);
    let top = g.top_y + PITCH;
    let bottom = g.top_y - (g.rows_left.max(g.rows_right) as f64 - 1.0) * PITCH - PITCH;
    let mut s = String::new();
    s.push_str(&format!(
        "  (symbol (lib_id \"pcbk:DIP{n}\") (at {} {} 0) (unit 1)\n    (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no)\n    (uuid {})\n",
        num(x),
        num(y),
        uuid(id)
    ));
    s.push_str(&format!(
        "    (property \"Reference\" \"{}\" (at {} {} 0) (effects (font (size 1.27 1.27))))\n",
        esc(&part.reference),
        num(x),
        num(y - top - 1.5)
    ));
    s.push_str(&format!(
        "    (property \"Value\" \"{}\" (at {} {} 0) (effects (font (size 1.27 1.27))))\n",
        esc(&part.value),
        num(x),
        num(y - bottom + 1.5)
    ));
    s.push_str(&format!(
        "    (property \"Footprint\" \"{}\" (at {} {} 0) (effects (font (size 1.27 1.27)) hide))\n",
        esc(&part.spec.lib_name()),
        num(x),
        num(y)
    ));
    s.push_str(&format!(
        "    (property \"Datasheet\" \"\" (at {} {} 0) (effects (font (size 1.27 1.27)) hide))\n",
        num(x),
        num(y)
    ));
    for i in 0..n {
        s.push_str(&format!("    (pin \"{}\" (uuid {}))\n", i + 1, uuid(id * 1000 + i)));
    }
    s.push_str(&format!(
        "    (instances (project \"pcbk\" (path \"/{}\" (reference \"{}\") (unit 1))))\n  )\n",
        uuid(0),
        esc(&part.reference)
    ));
    s
}

fn esc(v: &str) -> String {
    v.replace('\\', "\\\\").replace('"', "\\\"")
}

fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}