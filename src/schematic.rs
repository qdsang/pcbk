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

/// Pin pitch, mm. Two grid steps instead of one: at 2.54 the net labels of a
/// 4-pin-per-side symbol collide in a printout, and a schematic nobody can read
/// is not worth generating.
const PITCH: f64 = 5.08;
/// Pin length on the generic box symbol, mm.
const PIN_LEN: f64 = 3.81;
/// Body width of the generic box symbol, mm.
const BODY_W: f64 = 15.24;
/// Two-terminal parts are drawn horizontally with their pin ends here.
const TWO_PIN_REACH: f64 = 5.08;
/// Sheet margin, mm — a multiple of 1.27 so pin ends stay on the grid.
const MARGIN: f64 = 25.4;
/// Vertical gap between rows, mm.
const ROW_GAP: f64 = 20.32;
/// Cell widths: a two-terminal part needs far less room than a box symbol.
const CELL_SMALL: f64 = 38.1;
const CELL_BIG: f64 = 76.2;

const ALLOWED_TOLERANCE: f64 = 1e-9;

/// Sheet sizes in mm, portrait-free (width, height), smallest usable first.
const PAPERS: &[(&str, f64, f64)] = &[
    ("A4", 297.0, 210.0),
    ("A3", 420.0, 297.0),
    ("A2", 594.0, 420.0),
    ("A1", 841.0, 594.0),
    ("A0", 1189.0, 841.0),
];

/// Deterministic UUID so two runs produce byte-identical files.
fn uuid(n: usize) -> String {
    format!("{:08x}-0000-4000-8000-{:012x}", n, n)
}

/// What the part looks like on paper. Derived from the reference designator —
/// the netlist carries no package class, and a resistor drawn as a box with
/// two pins labelled "1" and "2" is not a schematic anybody will sign.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SymKind {
    Resistor,
    Capacitor,
    Inductor,
    Diode,
    Led,
    Crystal,
    /// Two-terminal part with no better guess: drawn as a plain rectangle.
    TwoPin,
    /// Everything else: a box with pins down both sides.
    Block,
}

pub fn kind_of(part: &Part) -> SymKind {
    let pins = part.spec.pads().len();
    let prefix: String = part
        .reference
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_uppercase();
    let value = part.value.to_ascii_uppercase();
    let k = match prefix.as_str() {
        "R" | "RN" | "RV" => SymKind::Resistor,
        "C" => SymKind::Capacitor,
        "L" | "FB" => SymKind::Inductor,
        "D" => {
            if value.contains("LED") {
                SymKind::Led
            } else {
                SymKind::Diode
            }
        }
        "Y" | "X" | "XTAL" => SymKind::Crystal,
        _ => {
            if pins == 2 {
                SymKind::TwoPin
            } else {
                SymKind::Block
            }
        }
    };
    // a 4-pin resistor network is a block, not a resistor
    if pins != 2 && k != SymKind::Block {
        SymKind::Block
    } else {
        k
    }
}

/// Pin geometry of the box symbol.
struct Geom {
    rows_left: usize,
    rows_right: usize,
    top_y: f64,
    bottom_y: f64,
}

fn geom(n: usize) -> Geom {
    let rows_left = n.div_ceil(2);
    let rows_right = n / 2;
    let rows = rows_left.max(rows_right).max(1);
    let top_y = (rows as f64 - 1.0) * PITCH / 2.0;
    Geom { rows_left, rows_right, top_y, bottom_y: top_y - (rows as f64 - 1.0) * PITCH }
}

fn box_pin_pos(g: &Geom, i: usize) -> (f64, f64, usize) {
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

/// A resolved symbol: its library name, its pin endpoints, plus the S-expr for
/// the definition and its bounding size.
pub struct Sym {
    pub name: String,
    pub pins: Vec<(f64, f64, usize)>,
    /// Half extent above/below the origin, used for spacing.
    pub half_h: f64,
    def: String,
}

/// Build the symbol definition for a given kind / pin count.
pub fn make_sym(kind: SymKind, n: usize, pin_names: &[String]) -> Sym {
    match kind {
        SymKind::Block => block_sym(n, pin_names),
        k => two_terminal_sym(k),
    }
}

fn lib_id(name: &str) -> String {
    format!("pcbk:{name}")
}

fn header(name: &str, top: f64, bottom: f64) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "    (symbol \"{}\"\n      (pin_names (offset 1.016)) (exclude_from_sim no) (in_bom yes) (on_board yes)\n",
        lib_id(name)
    ));
    s.push_str(&format!(
        "      (property \"Reference\" \"U\" (at 0 {} 0) (effects (font (size 1.27 1.27))))\n",
        num(top + 1.27)
    ));
    s.push_str(&format!(
        "      (property \"Value\" \"{}\" (at 0 {} 0) (effects (font (size 1.27 1.27))))\n",
        name,
        num(bottom - 1.27)
    ));
    s.push_str("      (property \"Footprint\" \"\" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))\n");
    s.push_str("      (property \"Datasheet\" \"\" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))\n");
    s
}

fn pin(number: usize, x: f64, y: f64, ang: usize, len: f64, name: &str) -> String {
    format!(
        "        (pin passive line (at {} {} {}) (length {})\n          (name \"{}\" (effects (font (size 1.27 1.27)))) (number \"{}\" (effects (font (size 1.27 1.27)))))\n",
        num(x),
        num(y),
        ang,
        num(len),
        esc(name),
        number
    )
}

fn block_sym(n: usize, names: &[String]) -> Sym {
    let g = geom(n);
    let name = format!("BLOCK{n}");
    let top = g.top_y + PITCH;
    let bottom = g.bottom_y - PITCH;
    let mut s = header(&name, top, bottom);
    s.push_str(&format!(
        "      (symbol \"{name}_0_1\"\n        (rectangle (start {} {}) (end {} {})\n          (stroke (width 0.254) (type default)) (fill (type background)))\n      )\n",
        num(-BODY_W / 2.0),
        num(top),
        num(BODY_W / 2.0),
        num(bottom)
    ));
    s.push_str(&format!("      (symbol \"{name}_1_1\"\n"));
    let mut pins = Vec::new();
    for i in 0..n {
        let (px, py, ang) = box_pin_pos(&g, i);
        let pname = names.get(i).cloned().unwrap_or_default();
        s.push_str(&pin(i + 1, px, py, ang, PIN_LEN, &pname));
        pins.push((px, py, ang));
    }
    s.push_str("      )\n    )\n");
    Sym {
        name,
        pins,
        half_h: bottom.abs().max(top),
        def: s,
    }
}

/// Draw a two-terminal symbol with its pin ends at ±`TWO_PIN_REACH`.
fn two_terminal_sym(kind: SymKind) -> Sym {
    let name = match kind {
        SymKind::Resistor => "R",
        SymKind::Capacitor => "C",
        SymKind::Inductor => "L",
        SymKind::Diode => "D",
        SymKind::Led => "LED",
        SymKind::Crystal => "Y",
        _ => "TP",
    }
    .to_string();

    // (half body width, graphics)
    let (body, gfx) = match kind {
        SymKind::Resistor => (
            1.905,
            "        (rectangle (start -1.905 -0.889) (end 1.905 0.889)\n          (stroke (width 0.254) (type default)) (fill (type none)))\n".to_string(),
        ),
        SymKind::Capacitor => (
            0.508,
            format!(
                "        (polyline (pts (xy -0.508 -1.27) (xy -0.508 1.27)) (stroke (width 0.3048) (type default)) (fill (type none)))\n        (polyline (pts (xy 0.508 -1.27) (xy 0.508 1.27)) (stroke (width 0.3048) (type default)) (fill (type none)))\n"
            ),
        ),
        SymKind::Inductor => (
            1.905,
            "        (arc (start -1.905 0) (mid -1.27 0.635) (end -0.635 0) (stroke (width 0.254) (type default)) (fill (type none)))\n\
             (arc (start -0.635 0) (mid 0 0.635) (end 0.635 0) (stroke (width 0.254) (type default)) (fill (type none)))\n\
             (arc (start 0.635 0) (mid 1.27 0.635) (end 1.905 0) (stroke (width 0.254) (type default)) (fill (type none)))\n"
                .to_string(),
        ),
        SymKind::Diode => (
            1.27,
            "        (polyline (pts (xy -1.27 -1.27) (xy -1.27 1.27) (xy 1.27 0) (xy -1.27 -1.27)) (stroke (width 0.254) (type default)) (fill (type none)))\n\
             (polyline (pts (xy 1.27 -1.27) (xy 1.27 1.27)) (stroke (width 0.254) (type default)) (fill (type none)))\n"
                .to_string(),
        ),
        SymKind::Led => (
            1.27,
            "        (polyline (pts (xy -1.27 -1.27) (xy -1.27 1.27) (xy 1.27 0) (xy -1.27 -1.27)) (stroke (width 0.254) (type default)) (fill (type none)))\n\
             (polyline (pts (xy 1.27 -1.27) (xy 1.27 1.27)) (stroke (width 0.254) (type default)) (fill (type none)))\n\
             (polyline (pts (xy 1.27 1.524) (xy 2.54 2.794)) (stroke (width 0.254) (type default)) (fill (type none)))\n\
             (polyline (pts (xy 2.54 2.794) (xy 1.905 2.667)) (stroke (width 0.254) (type default)) (fill (type none)))\n\
             (polyline (pts (xy 2.54 2.794) (xy 2.413 2.159)) (stroke (width 0.254) (type default)) (fill (type none)))\n\
             (polyline (pts (xy 0.254 2.032) (xy 1.524 3.302)) (stroke (width 0.254) (type default)) (fill (type none)))\n\
             (polyline (pts (xy 1.524 3.302) (xy 0.889 3.175)) (stroke (width 0.254) (type default)) (fill (type none)))\n\
             (polyline (pts (xy 1.524 3.302) (xy 1.397 2.667)) (stroke (width 0.254) (type default)) (fill (type none)))\n"
                .to_string(),
        ),
        SymKind::Crystal => (
            1.27,
            "        (polyline (pts (xy -1.27 -1.27) (xy -1.27 1.27)) (stroke (width 0.3048) (type default)) (fill (type none)))\n\
             (polyline (pts (xy 1.27 -1.27) (xy 1.27 1.27)) (stroke (width 0.3048) (type default)) (fill (type none)))\n\
             (rectangle (start -0.635 -0.889) (end 0.635 0.889) (stroke (width 0.254) (type default)) (fill (type none)))\n"
                .to_string(),
        ),
        _ => (
            1.905,
            "        (rectangle (start -1.905 -0.889) (end 1.905 0.889)\n          (stroke (width 0.254) (type default)) (fill (type none)))\n".to_string(),
        ),
    };

    let pin_len = TWO_PIN_REACH - body;
    let mut s = header(&name, 2.54, -2.54);
    s.push_str(&format!("      (symbol \"{name}_0_1\"\n{gfx}      )\n"));
    s.push_str(&format!("      (symbol \"{name}_1_1\"\n"));
    s.push_str(&pin(1, -TWO_PIN_REACH, 0.0, 0, pin_len, "~"));
    s.push_str(&pin(2, TWO_PIN_REACH, 0.0, 180, pin_len, "~"));
    s.push_str("      )\n    )\n");

    Sym {
        name,
        pins: vec![(-TWO_PIN_REACH, 0.0, 0), (TWO_PIN_REACH, 0.0, 180)],
        half_h: 2.54,
        def: s,
    }
}

/// Lay out in two passes: pack into rows, then spread each row evenly across
/// the usable width. Greedy packing alone leaves a large ragged hole on the
/// right of the last row, and a schematic that looks half-empty reads as
/// unfinished.
fn flow(parts: &[&Part], usable: f64) -> (Vec<(f64, f64)>, f64, f64) {
    let mut rows: Vec<Vec<(usize, f64, f64)>> = Vec::new();
    let mut cur: Vec<(usize, f64, f64)> = Vec::new();
    let mut cur_w = 0.0f64;
    for (i, part) in parts.iter().enumerate() {
        let k = kind_of(part);
        let (w, h) = if k == SymKind::Block {
            let g = geom(part.spec.pads().len());
            (CELL_BIG, (g.top_y + PITCH - (g.bottom_y - PITCH)).max(10.16))
        } else {
            (CELL_SMALL, 5.08)
        };
        if !cur.is_empty() && cur_w + w > usable {
            rows.push(std::mem::take(&mut cur));
            cur_w = 0.0;
        }
        cur.push((i, w, h));
        cur_w += w;
    }
    if !cur.is_empty() {
        rows.push(cur);
    }

    let mut pos = vec![(0.0f64, 0.0f64); parts.len()];
    let mut y = MARGIN;
    let mut max_x = 0.0f64;
    for row in &rows {
        let sum_w: f64 = row.iter().map(|r| r.1).sum();
        let h = row.iter().map(|r| r.2).fold(0.0f64, f64::max);
        // Even spreading must stay on the 1.27 mm connection grid, otherwise
        // every pin of a spreadsheet-spaced part is off-grid and KiCad quietly
        // refuses to connect it. Truncate the gap and leave the slack on the
        // right rather than round — rounding can still drift by a millimetre.
        let raw_gap = if row.len() > 1 {
            ((usable - sum_w) / (row.len() - 1) as f64).max(0.0)
        } else {
            0.0
        };
        let gap = (raw_gap / 1.27).floor() * 1.27;
        let mut x = MARGIN;
        for &(i, w, _) in row {
            pos[i] = (x + w / 2.0, y + h / 2.0);
            x += w + gap;
            max_x = max_x.max(x - gap);
        }
        y += h + ROW_GAP;
    }
    (pos, y - ROW_GAP, max_x)
}

/// Try every sheet from A4 upwards and keep the first one the drawing fits on.
/// The layout depends on the sheet width, so this cannot be decided after the
/// fact by measuring the widest row.
fn layout(parts: &[&Part]) -> (String, f64, f64, Vec<(f64, f64)>) {
    for &(name, pw, ph) in PAPERS {
        let (pos, bottom, right) = flow(parts, pw - 2.0 * MARGIN);
        if right <= pw && bottom <= ph {
            return (name.to_string(), pw, ph, pos);
        }
    }
    // too big for any standard sheet: grow a custom one
    let (_, pw, _ph) = PAPERS[PAPERS.len() - 1];
    let (pos, bottom, right) = flow(parts, pw - 2.0 * MARGIN);
    ("User".to_string(), right + MARGIN, bottom + MARGIN, pos)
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

    let parts: Vec<&Part> = nl.parts.iter().collect();
    let (paper, pw, ph, pos) = layout(&parts);

    // one symbol definition per (kind, pin count)
    let mut defs: Vec<Sym> = Vec::new();
    for part in &parts {
        let n = part.spec.pads().len();
        let k = kind_of(part);
        let names: Vec<String> = (1..=n)
            .map(|i| nl.pin_names.get(&(part.reference.clone(), i.to_string())).cloned().unwrap_or_default())
            .collect();
        let key = if k == SymKind::Block { format!("BLOCK{n}") } else { format!("{:?}", k) };
        if defs.iter().any(|d| d.name == key) {
            continue;
        }
        defs.push(make_sym(k, n, &names));
    }

    let root = uuid(0);
    let mut o = String::new();
    o.push_str("(kicad_sch (version 20231120) (generator eeschema)\n");
    o.push_str(&format!("  (uuid {root})\n"));
    if paper == "User" {
        o.push_str(&format!("  (paper \"User\" {} {})\n", num(pw), num(ph)));
    } else {
        o.push_str(&format!("  (paper \"{paper}\")\n"));
    }
    let t = &nl.title;
    if !(t.title.is_empty() && t.date.is_empty() && t.rev.is_empty() && t.company.is_empty()) {
        o.push_str("  (title_block\n");
        if !t.title.is_empty() {
            o.push_str(&format!("    (title \"{}\")\n", esc(&t.title)));
        }
        if !t.date.is_empty() {
            o.push_str(&format!("    (date \"{}\")\n", esc(&t.date)));
        }
        if !t.rev.is_empty() {
            o.push_str(&format!("    (rev \"{}\")\n", esc(&t.rev)));
        }
        if !t.company.is_empty() {
            o.push_str(&format!("    (company \"{}\")\n", esc(&t.company)));
        }
        o.push_str("  )\n");
    }
    o.push_str("  (lib_symbols\n");
    for d in &defs {
        o.push_str(&d.def);
    }
    o.push_str("  )\n");

    let mut counter = 1usize;
    for (idx, part) in parts.iter().enumerate() {
        let n = part.spec.pads().len();
        let k = kind_of(part);
        let s = make_sym(
            k,
            n,
            &(1..=n)
                .map(|i| {
                    nl.pin_names
                        .get(&(part.reference.clone(), i.to_string()))
                        .cloned()
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>(),
        );
        let (x, y) = pos[idx];
        o.push_str(&instance(part, &s, x, y, counter));
        counter += 1;

        // labels sit exactly on the pin endpoints; that is what makes the
        // connection exist as far as KiCad is concerned
        for (i, pad) in part.spec.pads().iter().enumerate() {
            let pin_no = pad.number.to_string();
            let Some(net) = pin_net.get(&(part.reference.clone(), pin_no.clone())) else {
                continue;
            };
            let Some(&(px, py, ang)) = s.pins.get(i) else { continue };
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
    }

    o.push_str("  (sheet_instances (path \"/\" (page \"1\")))\n)\n");
    o
}

fn instance(part: &Part, s: &Sym, x: f64, y: f64, id: usize) -> String {
    let mut o = String::new();
    o.push_str(&format!(
        "  (symbol (lib_id \"{}\") (at {} {} 0) (unit 1)\n    (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no)\n    (uuid {})\n",
        lib_id(&s.name),
        num(x),
        num(y),
        uuid(id)
    ));
    o.push_str(&format!(
        "    (property \"Reference\" \"{}\" (at {} {} 0) (effects (font (size 1.27 1.27))))\n",
        esc(&part.reference),
        num(x),
        num(y - s.half_h - 1.5)
    ));
    o.push_str(&format!(
        "    (property \"Value\" \"{}\" (at {} {} 0) (effects (font (size 1.27 1.27))))\n",
        esc(&part.value),
        num(x),
        num(y + s.half_h + 1.5)
    ));
    o.push_str(&format!(
        "    (property \"Footprint\" \"{}\" (at {} {} 0) (effects (font (size 1.27 1.27)) hide))\n",
        esc(&part.spec.lib_name()),
        num(x),
        num(y)
    ));
    o.push_str(&format!(
        "    (property \"Datasheet\" \"\" (at {} {} 0) (effects (font (size 1.27 1.27)) hide))\n",
        num(x),
        num(y)
    ));
    for i in 0..s.pins.len() {
        o.push_str(&format!("    (pin \"{}\" (uuid {}))\n", i + 1, uuid(id * 1000 + i)));
    }
    o.push_str(&format!(
        "    (instances (project \"pcbk\" (path \"/{}\" (reference \"{}\") (unit 1))))\n  )\n",
        uuid(0),
        esc(&part.reference)
    ));
    o
}

/// Emit a standalone `.kicad_sym` library holding the same symbols, so KiCad
/// stops calling them "not found in any library".
pub fn to_kicad_sym(nl: &Netlist) -> String {
    let mut defs: Vec<Sym> = Vec::new();
    for part in &nl.parts {
        let n = part.spec.pads().len();
        let k = kind_of(part);
        let key = if k == SymKind::Block { format!("BLOCK{n}") } else { format!("{:?}", k) };
        if defs.iter().any(|d| d.name == key) {
            continue;
        }
        let names: Vec<String> = (1..=n)
            .map(|i| nl.pin_names.get(&(part.reference.clone(), i.to_string())).cloned().unwrap_or_default())
            .collect();
        defs.push(make_sym(k, n, &names));
    }
    let mut o = String::new();
    o.push_str("(kicad_symbol_lib (version 20231120) (generator pcbk)\n");
    for d in &defs {
        // strip the library prefix: inside its own file a symbol is just "R"
        let body = d.def.replacen(&format!("\"{}\"", lib_id(&d.name)), &format!("\"{}\"", d.name), 1);
        o.push_str(&body);
    }
    o.push_str(")\n");
    o
}

/// The `sym-lib-table` entry that points KiCad at the generated library.
pub fn sym_lib_table(file: &str) -> String {
    format!(
        "(sym_lib_table\n  (lib (name \"pcbk\")(type \"KiCad\")(uri \"{}\")(options \"\")(descr \"pcbk generated symbols\"))\n)\n",
        file
    )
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

#[allow(dead_code)]
fn on_grid(v: f64) -> bool {
    ((v / 1.27).round() * 1.27 - v).abs() < ALLOWED_TOLERANCE
}