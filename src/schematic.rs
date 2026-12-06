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
/// Height reserved at the bottom of every sheet for the title block.
const TITLE_AREA: f64 = 25.0;

/// The title block is a fixed box in the bottom-right corner, not a strip
/// across the page: keeping parts above a 25 mm band wastes the whole left
/// side, and is not enough on the right, where the block is ~56 mm tall.
const TITLE_H: f64 = 58.0;
const TITLE_W: f64 = 115.0;

/// Would any part sit on top of the title block?
fn hits_title(pos: &[(f64, f64)], pw: f64, ph: f64) -> bool {
    let (x0, y0) = (pw - TITLE_W, ph - TITLE_H);
    pos.iter()
        .any(|&(x, y)| x + 12.0 > x0 && y + 9.0 > y0)
}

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
#[allow(dead_code)]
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
    /// Pin numbers in the same order as `pins`; may skip (a 48-pin package with
    /// 19 wired pins carries 1..19 as they appear in the netlist, not 1..48).
    pub nums: Vec<String>,
    /// Half extent above/below the origin, used for spacing.
    pub half_h: f64,
    /// Body half-extents; wires must not cross this.
    pub body: (f64, f64),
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

fn pin(number: &str, x: f64, y: f64, ang: usize, len: f64, name: &str) -> String {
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
    let nums: Vec<String> = (1..=n).map(|i| i.to_string()).collect();
    block_sym_nums(&nums, names)
}

/// Box symbol carrying an explicit pin-number list.
///
/// The numbers must be the ones the netlist uses, not `1..n`: a 48-pin package
/// whose designer only wired 19 pins must show 19 pins, or ERC reports the other
/// 29 as dangling and the sheet is unreadable.
fn block_sym_nums(nums: &[String], names: &[String]) -> Sym {
    let n = nums.len();
    let g = geom(n);
    let name = format!("BLOCK{n}{}", sym_tag(nums, names));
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
        s.push_str(&pin(&nums[i], px, py, ang, PIN_LEN, &pname));
        pins.push((px, py, ang));
    }
    s.push_str("      )\n    )\n");
    Sym {
        name,
        pins,
        nums: nums.to_vec(),
        half_h: bottom.abs().max(top),
        body: (BODY_W / 2.0, top.abs().max(bottom.abs())),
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
    s.push_str(&pin("1", -TWO_PIN_REACH, 0.0, 0, pin_len, "~"));
    s.push_str(&pin("2", TWO_PIN_REACH, 0.0, 180, pin_len, "~"));
    s.push_str("      )\n    )\n");

    Sym {
        name,
        pins: vec![(-TWO_PIN_REACH, 0.0, 0), (TWO_PIN_REACH, 0.0, 180)],
        nums: vec!["1".to_string(), "2".to_string()],
        half_h: 2.54,
        body: (body.max(0.508), 1.27),
        def: s,
    }
}

/// Lay out in two passes: pack into rows, then spread each row evenly across
/// the usable width. Greedy packing alone leaves a large ragged hole on the
/// right of the last row, and a schematic that looks half-empty reads as
/// unfinished.
fn flow(nl: &Netlist, parts: &[&Part], usable: f64) -> (Vec<(f64, f64)>, f64, f64) {
    let mut rows: Vec<Vec<(usize, f64, f64)>> = Vec::new();
    let mut cur: Vec<(usize, f64, f64)> = Vec::new();
    let mut cur_w = 0.0f64;
    for (i, part) in parts.iter().enumerate() {
        let k = kind_of(part);
        let (w, h) = if k == SymKind::Block {
            // the box is drawn from the pins on paper, not from the package:
            // measuring a 48-pad part by its 19 wired pins is the difference
            // between a full row and 120 mm of white space under it
            let g = geom(used_pins(nl, part).len());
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
        // Cap the spread: on a nearly empty sheet even spreading pushes two
        // parts to opposite corners, and then nothing can be wired because the
        // run between them is a third of the page.
        const MAX_GAP: f64 = 25.4;
        let gap = (raw_gap.min(MAX_GAP) / 1.27).floor() * 1.27;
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
fn layout(nl: &Netlist, parts: &[&Part]) -> (String, f64, f64, Vec<(f64, f64)>) {
    for &(name, pw, ph) in PAPERS {
        let (pos, bottom, right) = flow(nl, parts, pw - 2.0 * MARGIN);
        // the title block owns the bottom-right corner; a row laid over it is
        // not "just tight", it is unreadable, and KiCad clips it at the border
        if right <= pw && bottom <= ph - TITLE_AREA && !hits_title(&pos, pw, ph) {
            return (name.to_string(), pw, ph, center(pos, bottom, ph - TITLE_AREA));
        }
    }
    // too big for any standard sheet: grow a custom one
    let (_, pw, _ph) = PAPERS[PAPERS.len() - 1];
    let (pos, bottom, right) = flow(nl, parts, pw - 2.0 * MARGIN);
    ("User".to_string(), right + MARGIN, bottom + MARGIN, pos)
}

/// Split the ordered parts into pages that each fit A4.
///
/// Greedy, and it re-runs the layout for every candidate count — O(n^2) on a
/// few hundred parts is nothing next to writing the files, and it is the only
/// way to ask the real layout function instead of guessing a capacity.
fn fill_pages<'a>(nl: &Netlist, ordered: &[&'a Part]) -> Vec<Vec<&'a Part>> {
    let (_, pw, ph) = PAPERS[0];
    let mut pages = Vec::new();
    let mut i = 0;
    while i < ordered.len() {
        let mut k = 1;
        while i + k < ordered.len() {
            let (pos, bottom, right) = flow(nl, &ordered[i..i + k + 1], pw - 2.0 * MARGIN);
            if right > pw || bottom > ph - TITLE_AREA {
                break;
            }
            if hits_title(&pos, pw, ph) && k > 0 {
                break;
            }
            k += 1;
        }
        pages.push(ordered[i..i + k].to_vec());
        i += k;
    }
    pages
}

/// Push the drawing down so the space above and below matches.
///
/// A few parts pinned to the top edge of A4 reads as a page that was abandoned,
/// not one that was laid out. The shift is truncated to the 1.27 mm connection
/// grid: moving by a free amount puts every pin off-grid and KiCad then treats
/// the whole sheet as unconnected.
fn center(mut pos: Vec<(f64, f64)>, content_bottom: f64, ph: f64) -> Vec<(f64, f64)> {
    let free = ph - MARGIN - content_bottom;
    if free <= 0.0 {
        return pos;
    }
    let dy = (free / 2.0 / 1.27).floor() * 1.27;
    for p in &mut pos {
        p.1 += dy;
    }
    pos
}

/// The symbol a part instantiates, with the pin names that belong to it.
fn sym_for(nl: &Netlist, part: &Part) -> Sym {
    let nums = used_pins(nl, part);
    let names: Vec<String> = nums
        .iter()
        .map(|p| {
            nl.pin_names
                .get(&(part.reference.clone(), p.clone()))
                .cloned()
                .unwrap_or_default()
        })
        .collect();
    let k = kind_of(part);
    if k == SymKind::Block {
        block_sym_nums(&nums, &names)
    } else {
        make_sym(k, nums.len(), &names)
    }
}

/// Pin numbers the part carries on paper: exactly those the netlist mentions.
///
/// The package may have far more pads than the design uses. Drawing them all is
/// a schematic nobody reviews — and ERC counts every unmentioned pad as a
/// dangling pin, which buries the real findings.
fn used_pins(nl: &Netlist, part: &Part) -> Vec<String> {
    let mut set: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (r, p) in nl.pin_names.keys() {
        if r == &part.reference {
            set.insert(p.clone());
        }
    }
    for net in &nl.nets {
        for (r, p) in &net.pins {
            if r == &part.reference {
                set.insert(p.clone());
            }
        }
    }
    if set.is_empty() {
        return (1..=part.spec.pads().len()).map(|i| i.to_string()).collect();
    }
    let mut v: Vec<String> = set.into_iter().collect();
    v.sort_by_key(|s| s.parse::<u32>().unwrap_or(u32::MAX));
    v
}

/// Order parts so that connected ones land next to each other.
///
/// A plain netlist order puts the MCU top-left and everything it talks to
/// scattered across the sheet, which makes any wire between them long enough to
/// be unreadable. Breadth-first over the connectivity graph keeps each cluster
/// together, starting from the most-connected part — that is the one a reader
/// looks for first anyway.
fn order_parts(nl: &Netlist) -> Vec<&Part> {
    let n = nl.parts.len();
    let mut index: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, p) in nl.parts.iter().enumerate() {
        index.insert(p.reference.as_str(), i);
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for net in &nl.nets {
        let ps: Vec<usize> = net
            .pins
            .iter()
            .filter_map(|(r, _)| index.get(r.as_str()).copied())
            .collect();
        for i in 0..ps.len() {
            for j in i + 1..ps.len() {
                adj[ps[i]].push(ps[j]);
                adj[ps[j]].push(ps[i]);
            }
        }
    }
    for a in &mut adj {
        a.sort_unstable();
        a.dedup();
    }

    let mut seen = vec![false; n];
    let mut order: Vec<usize> = Vec::with_capacity(n);
    while order.len() < n {
        // most-connected unvisited part starts the next cluster
        let start = (0..n)
            .filter(|i| !seen[*i])
            .max_by_key(|i| (adj[*i].len(), std::cmp::Reverse(*i)))
            .unwrap();
        let mut queue = std::collections::VecDeque::from([start]);
        seen[start] = true;
        while let Some(v) = queue.pop_front() {
            order.push(v);
            let mut next = adj[v].clone();
            next.sort_by_key(|x| (std::cmp::Reverse(adj[*x].len()), *x));
            for w in next {
                if !seen[w] {
                    seen[w] = true;
                    queue.push_back(w);
                }
            }
        }
    }
    order.into_iter().map(|i| &nl.parts[i]).collect()
}

/// Route a two-pin net with actual wire segments instead of two labels.
///
/// Only straight or one-bend paths are considered: anything more is schematic
/// routing, and a wire that wanders around three components is worse to read
/// than two labels. Returns the polyline when a path stays out of every symbol
/// body and away from every other pin, `None` otherwise.
fn route(
    a: (f64, f64),
    b: (f64, f64),
    dir_a: f64,
    dir_b: f64,
    bodies: &[(f64, f64, f64, f64)],
    other_pins: &[(f64, f64)],
) -> Option<Vec<(f64, f64)>> {
    const LEAD: f64 = 2.54;
    // Always leave a pin along its own axis first: walking straight towards the
    // body of the part you just left looks broken even when it connects.
    let oa = (a.0 + dir_a * LEAD, a.1);
    let ob = (b.0 + dir_b * LEAD, b.1);
    // Every candidate is orthogonal: a diagonal wire on a schematic is not a
    // stylistic choice, it is a sign the router gave up.
    let mut candidates: Vec<Vec<(f64, f64)>> = vec![
        vec![a, oa, (ob.0, oa.1), ob, b],
        vec![a, oa, (oa.0, ob.1), ob, b],
    ];
    if (a.1 - b.1).abs() < 1e-9 {
        candidates.insert(0, vec![a, oa, ob, b]);
    }
    // detours around a row of parts, in both directions
    for k in [4.0, 6.0, 8.0, 11.0] {
        let dy = 1.27 * k;
        candidates.push(vec![a, oa, (oa.0, oa.1 + dy), (ob.0, ob.1 + dy), ob, b]);
        candidates.push(vec![a, oa, (oa.0, oa.1 - dy), (ob.0, ob.1 - dy), ob, b]);
    }
    for path in candidates {
        let mut ok = true;
        for w in path.windows(2) {
            if crate::drc::seg_hits_rect(w[0], w[1], (0.0, 0.0, 0.0, 0.0)) {
                ok = false;
                break;
            }
            for &r in bodies {
                if crate::drc::seg_hits_rect(w[0], w[1], r) {
                    ok = false;
                    break;
                }
            }
            if !ok {
                break;
            }
            for &p in other_pins {
                if crate::drc::seg_hits_rect(w[0], w[1], (p.0 - 0.3, p.1 - 0.3, p.0 + 0.3, p.1 + 0.3)) {
                    ok = false;
                    break;
                }
            }
            if !ok {
                break;
            }
        }
        if ok {
            return Some(path);
        }
    }
    None
}

/// Emit the whole schematic as KiCad S-expression text.
fn render_page(
    nl: &Netlist,
    parts: &[&Part],
    global_nets: Option<&std::collections::BTreeSet<String>>,
    with_wires: bool,
    base: usize,
) -> String {
    // pin -> net name, restricted to the parts on this page
    let mut pin_net: BTreeMap<(String, String), String> = BTreeMap::new();
    for net in &nl.nets {
        for (r, p) in &net.pins {
            if parts.iter().any(|x| &x.reference == r) {
                pin_net.insert((r.clone(), p.clone()), net.name.clone());
            }
        }
    }

    let (paper, pw, ph, pos) = layout(nl, parts);

    // one symbol definition per (kind, pin count on paper)
    //
    // The name has to come from the same call that the placed instances use,
    // otherwise the instances point at a definition that is not embedded here
    // and KiCad drops the whole part without a word.
    let mut defs: Vec<Sym> = Vec::new();
    for part in parts {
        let sym = sym_for(nl, part);
        if defs.iter().any(|d| d.name == sym.name) {
            continue;
        }
        defs.push(sym);
    }

    let root = uuid(base);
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

    // resolve every placed pin once: position on the sheet, net, orientation
    struct Placed {
        part: usize,
        pin: usize,
        at: (f64, f64),
        ang: usize,
        net: String,
    }
    let mut placed: Vec<Placed> = Vec::new();
    let mut bodies: Vec<(f64, f64, f64, f64)> = Vec::new();
    for (idx, part) in parts.iter().enumerate() {
        let s = sym_for(nl, part);
        let (x, y) = pos[idx];
        let (bw, bh) = s.body;
        bodies.push((x - bw, y - bh, x + bw, y + bh));
        for (i, num) in s.nums.iter().enumerate() {
            let Some(net) = pin_net.get(&(part.reference.clone(), num.clone())) else {
                continue;
            };
            let Some(&(px, py, ang)) = s.pins.get(i) else { continue };
            placed.push(Placed {
                part: idx,
                pin: i,
                at: (x + px, y - py),
                ang,
                net: net.clone(),
            });
        }
    }

    // A net with exactly two pins is drawn as wire when a path exists; anything
    // wider stays on labels, because choosing which of five pins to string
    // together is a design decision, not a layout one.
    let mut by_net: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, p) in placed.iter().enumerate() {
        by_net.entry(p.net.as_str()).or_default().push(i);
    }
    let mut wires: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut labelled: Vec<usize> = Vec::new();
    for (_, idxs) in &by_net {
        if idxs.len() == 2 {
            let (a, b) = (placed[idxs[0]].at, placed[idxs[1]].at);
            // A wire that crosses more than a row is unreadable: follow it with
            // a finger and you lose the thread, and on a dense sheet it slices
            // through everything in between. Past that length the name is
            // cheaper to read than the line. Same-row parts sit ~63 mm apart
            // once the row is spread, so the limit has to clear that.
            let span = (a.0 - b.0).abs() + (a.1 - b.1).abs();
            let dy = (a.1 - b.1).abs();
            if span > 80.0 || dy > 60.0 || !with_wires {
                labelled.extend(idxs.iter().copied());
                continue;
            }
            let others: Vec<(f64, f64)> = placed
                .iter()
                .enumerate()
                .filter(|(i, _)| !idxs.contains(i))
                .map(|(_, p)| p.at)
                .collect();
            let da = if placed[idxs[0]].ang == 0 { -1.0 } else { 1.0 };
            let db = if placed[idxs[1]].ang == 0 { -1.0 } else { 1.0 };
            if let Some(path) = route(a, b, da, db, &bodies, &others) {
                wires.push(path);
                // Keep a label on one end anyway: a wire connects the two pins
                // but KiCad would then name the net after a pin, and the name is
                // the part a human reads. One label carries it.
                labelled.push(idxs[0]);
                continue;
            }
        }
        labelled.extend(idxs.iter().copied());
    }

    let mut counter = 1usize;
    for (idx, part) in parts.iter().enumerate() {
        let s = sym_for(nl, part);
        let (x, y) = pos[idx];
        o.push_str(&instance(part, &s, x, y, base + counter));
        counter += 1;
    }
    for path in &wires {
        for (i, w) in path.windows(2).enumerate() {
            o.push_str(&format!(
                "  (wire (pts (xy {} {}) (xy {} {}))\n    (stroke (width 0) (type default))\n    (uuid {})\n  )\n",
                num(w[0].0),
                num(w[0].1),
                num(w[1].0),
                num(w[1].1),
                uuid(900_000 + base * 1000 + counter * 10 + i)
            ));
        }
    }
    for &i in &labelled {
        let p = &placed[i];
        let (lx, ly) = p.at;
        // left-side pins get the text running leftwards, otherwise the label
        // sits on top of the pin number
        let justify = if p.ang == 0 { "right bottom" } else { "left bottom" };
        let id = uuid(base * 1000 + counter * 100 + p.part * 10 + p.pin);
        // A local label only joins what is on its own sheet; a net that also
        // lands on another page has to be global or the two halves stay apart.
        let global = global_nets.map(|g| g.contains(&p.net)).unwrap_or(false);
        if global {
            o.push_str(&format!(
                "  (global_label \"{}\" (shape input) (at {} {} 0) (fields_autoplaced yes)\n    (effects (font (size 1.27 1.27)) (justify {}))\n    (uuid {})\n    (property \"Intersheetrefs\" \"${{INTERSHEET_REFS}}\" (at {} {} 0) (effects (font (size 1.27 1.27)) hide))\n  )\n",
                esc(&p.net),
                num(lx),
                num(ly),
                if p.ang == 0 { "right" } else { "left" },
                id,
                num(lx),
                num(ly)
            ));
        } else {
            o.push_str(&format!(
                "  (label \"{}\" (at {} {} 0)\n    (effects (font (size 1.27 1.27)) (justify {}))\n    (uuid {})\n  )\n",
                esc(&p.net),
                num(lx),
                num(ly),
                justify,
                id
            ));
        }
    }

    o.push_str("  (sheet_instances (path \"/\" (page \"1\")))\n)\n");
    o
}

/// Flat single-page schematic: everything on one sheet.
pub fn to_kicad_sch(nl: &Netlist) -> String {
    render_page(nl, &order_parts(nl), None, true, 0)
}

/// A paginated drawing: one sheet instance per page on a top-level sheet, each
/// page in its own file. Nets that cross a page boundary are drawn with global
/// labels so the two halves still join.
pub struct Hierarchy {
    pub top: String,
    pub pages: Vec<String>,
}

/// `stem` is the top sheet's file name without extension: page files are named
/// `<stem>_p1.kicad_sch`, `<stem>_p2.kicad_sch` beside it.
pub fn to_hierarchy(nl: &Netlist, per_page: usize, stem: &str) -> Hierarchy {
    let ordered = order_parts(nl);
    // per_page == 0 asks for automatic paging: fill each sheet until the next
    // part would overflow A4. A fixed count cannot know that six resistors on a
    // page look abandoned while twelve are dense.
    let chunks: Vec<Vec<&Part>> = if per_page == 0 {
        fill_pages(nl, &ordered)
    } else {
        ordered.chunks(per_page.max(1)).map(|c| c.to_vec()).collect()
    };

    // which nets reach more than one page
    let mut page_of: BTreeMap<&str, usize> = BTreeMap::new();
    let mut split: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (pi, chunk) in chunks.iter().enumerate() {
        for net in &nl.nets {
            let touches = net.pins.iter().any(|(r, _)| chunk.iter().any(|p| &p.reference == r));
            if !touches {
                continue;
            }
            if let Some(prev) = page_of.get(net.name.as_str()) {
                if *prev != pi {
                    split.insert(net.name.clone());
                }
            } else {
                page_of.insert(net.name.as_str(), pi);
            }
        }
    }

    let pages: Vec<String> = chunks
        .iter()
        .enumerate()
        .map(|(i, chunk)| render_page(nl, chunk, Some(&split), true, (i + 1) * 10_000))
        .collect();

    let mut o = String::new();
    o.push_str("(kicad_sch (version 20231120) (generator eeschema)\n");
    o.push_str(&format!("  (uuid {})\n", uuid(0)));
    o.push_str("  (paper \"A3\")\n");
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
    o.push_str("  (lib_symbols)\n");
    for i in 0..chunks.len() {
        let col = i % 2;
        let row = i / 2;
        let x = 30.0 + col as f64 * 100.0;
        let y = 30.0 + row as f64 * 70.0;
        o.push_str(&format!(
            "  (sheet (at {X} {Y}) (size 60 40)\n    (stroke (width 0.1524) (type solid))\n    (fill (color 0 0 0 0.0000))\n    (uuid {U})\n    (property \"Sheetname\" \"P{N}\" (at {X} {YT} 0) (effects (font (size 2 2)) (justify left bottom)))\n    (property \"Sheetfile\" \"{F}\" (at {X} {YB} 0) (effects (font (size 1.27 1.27)) (justify left top)))\n  )\n",
            X = num(x),
            Y = num(y),
            YT = num(y - 1.0),
            YB = num(y + 41.0),
            U = uuid(1000 + i),
            N = i + 1,
            F = esc(&format!("{stem}_p{}.kicad_sch", i + 1)),
        ));
    }
    o.push_str("  (sheet_instances (path \"/\" (page \"1\")))\n)\n");
    Hierarchy { top: o, pages }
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
    for (i, n) in s.nums.iter().enumerate() {
        o.push_str(&format!("    (pin \"{}\" (uuid {}))\n", n, uuid(id * 1000 + i)));
    }
    o.push_str(&format!(
        "    (instances (project \"pcbk\" (path \"/{}\" (reference \"{}\") (unit 1))))\n  )\n",
        uuid(0),
        esc(&part.reference)
    ));
    o
}


/// Short content tag so two six-pin parts with different pin names do not
/// collide on one `BLOCK6`. Without it the library holds whichever variant was
/// written last and KiCad reports the other as "modified in library".
fn sym_tag(nums: &[String], names: &[String]) -> String {
    let mut hasher: u64 = 0xcbf29ce484222325;
    for s in nums.iter().chain(names.iter()) {
        for b in s.as_bytes() {
            hasher ^= *b as u64;
            hasher = hasher.wrapping_mul(0x100000001b3);
        }
        hasher ^= 0x1f;
        hasher = hasher.wrapping_mul(0x100000001b3);
    }
    if names.iter().all(|n| n.is_empty()) {
        return String::new();
    }
    format!("_{:06x}", hasher & 0xffffff)
}

/// Symbols for one design, exactly as the schematic embeds them.
///
/// `to_kicad_sym_full` carries one empty-named variant of every pin count,
/// which is right for an install-once library but can never match a schematic
/// that shows real pin names. Building the library from the netlist makes the
/// two byte-identical, and that is what ERC's `lib_symbol_issues` compares.
pub fn to_kicad_sym_for(nl: &crate::model::Netlist) -> String {
    let mut defs: Vec<Sym> = Vec::new();
    for k in [
        SymKind::Resistor,
        SymKind::Capacitor,
        SymKind::Inductor,
        SymKind::Diode,
        SymKind::Led,
        SymKind::Crystal,
        SymKind::TwoPin,
    ] {
        defs.push(make_sym(k, 2, &[]));
    }
    for part in &nl.parts {
        let sym = sym_for(nl, part);
        if !defs.iter().any(|d| d.name == sym.name) {
            defs.push(sym);
        }
    }
    let mut o = String::new();
    o.push_str("(kicad_symbol_lib (version 20231120) (generator pcbk)\n");
    for d in &defs {
        let body = d.def.replacen(&format!("\"{}\"", lib_id(&d.name)), &format!("\"{}\"", d.name), 1);
        o.push_str(&body);
    }
    o.push_str(")\n");
    o
}

/// Emit a standalone `.kicad_sym` library holding the same symbols, so KiCad
/// stops calling them "not found in any library".
/// Upper bound on the box-symbol pin count the library carries.
pub const MAX_BLOCK_PINS: usize = 64;

/// Every symbol pcbk can emit, independent of any particular netlist.
///
/// The library is an install-once asset. Generating it from the netlist at hand
/// means the schematic built yesterday reports "Symbol not found" as soon as
/// today's build overwrites the file with a different (smaller) set — a failure
/// that only shows up in the editor, long after the netlist comparison passed.
pub fn to_kicad_sym_full() -> String {
    let mut defs: Vec<Sym> = Vec::new();
    for k in [
        SymKind::Resistor,
        SymKind::Capacitor,
        SymKind::Inductor,
        SymKind::Diode,
        SymKind::Led,
        SymKind::Crystal,
        SymKind::TwoPin,
    ] {
        defs.push(make_sym(k, 2, &[]));
    }
    for n in 2..=MAX_BLOCK_PINS {
        defs.push(make_sym(SymKind::Block, n, &[]));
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