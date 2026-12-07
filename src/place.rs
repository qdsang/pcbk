//! Automatic placement.
//!
//! A netlist without coordinates is not a board. This module turns one into a
//! board: it decides where every footprint goes, then leaves the routing to the
//! DSN export.
//!
//! The problem is the classical one — place rectangles so the total wire length
//! is short and nothing overlaps. The cost is half-perimeter wire length over
//! the real pad coordinates (not component centres, which lie for a 38-pad
//! module), and the search is simulated annealing with a hard overlap test, so
//! every candidate it accepts is physically legal and no legalisation pass is
//! needed afterwards.
//!
//! Connectors are not annealed. A header belongs on an edge, square to it, and
//! letting the annealer move it would only trade a real constraint for a
//! slightly shorter net. They are assigned to the edges first, and everything
//! else is packed into what is left.

use crate::footprint::FootprintSpec;
use crate::model::{Netlist, Part};

/// Distance from the board edge to the outside of a connector.
const PAD_GAP: f64 = 0.6;
const EDGE: f64 = 1.6;
/// Copper-free corridor between two footprints, so the router has a lane.
const LANE: f64 = 0.9;
/// Footprints this close to a mounting hole would block the screw head.
const HOLE_CLEAR: f64 = 2.2;

/// Width and height of a footprint at its current rotation.
fn extents(p: &Part) -> (f64, f64) {
    let (mut x0, mut x1) = (f64::MAX, f64::MIN);
    let (mut y0, mut y1) = (f64::MAX, f64::MIN);
    for pad in p.spec.pads() {
        let (dx, dy) = crate::board::rotate(pad.x, pad.y, p.rot);
        x0 = x0.min(dx - pad.w / 2.0);
        x1 = x1.max(dx + pad.w / 2.0);
        y0 = y0.min(dy - pad.h / 2.0);
        y1 = y1.max(dy + pad.h / 2.0);
    }
    if x0 > x1 {
        return (1.0, 1.0);
    }
    (x1 - x0, y1 - y0)
}

fn is_header(p: &Part) -> bool {
    matches!(p.spec, FootprintSpec::Header { .. })
}

fn is_usb(p: &Part) -> bool {
    matches!(&p.spec, FootprintSpec::Custom { name, .. } if name == "usbc")
}

/// Where a connector goes: left, right, top or bottom edge.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Edge {
    Left,
    Right,
    Bottom,
    Top,
}

/// Absolute pad centres, used by the cost function.
fn pad_points(p: &Part) -> Vec<(f64, f64)> {
    p.spec
        .pads()
        .into_iter()
        .map(|pad| {
            let (dx, dy) = crate::board::rotate(pad.x, pad.y, p.rot);
            (p.x + dx, p.y + dy)
        })
        .collect()
}

/// What the annealer is allowed to care about.
///
/// Wire length alone gets the parts roughly right and then makes two mistakes.
/// A net with two ends is one trace and its length is the whole cost of not
/// placing those two parts together; a power rail touches fifteen parts, so its
/// bounding box barely moves whichever way they go — weighting the two the same
/// lets the rail swamp the cost and pulls everything to the middle. And a
/// decoupling capacitor is not "a part with two nets": it exists to sit at one
/// pin of one IC, which the half-perimeter of a 3V3 net can never express,
/// because 3V3 touches half the board.
struct Weights {
    net: Vec<f64>,
    /// (capacitor, the IC it decouples)
    bind: Vec<(usize, usize)>,
}

fn is_rail(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    ["VCC", "VDD", "3V3", "5V", "+5", "+3", "VBUS", "VBAT", "VIN"]
        .iter()
        .any(|k| n.contains(k))
}

fn prepare(nl: &Netlist) -> Weights {
    let pour = nl.pour.as_ref().map(|p| p.net.as_str());
    let mut net = vec![0.0f64; nl.nets.len()];
    for (i, n) in nl.nets.iter().enumerate() {
        if n.pins.len() < 2 {
            continue;
        }
        // Ground is not useless information: a part whose only real partner is
        // the crystal network still has to end up next to the chip. Give it a
        // token weight — enough to pull it in, too small to steer the layout.
        if Some(n.name.as_str()) == pour {
            net[i] = 0.02;
            continue;
        }
        net[i] = if n.pins.len() == 2 {
            3.0
        } else if is_rail(&n.name) {
            0.25
        } else {
            1.0
        };
    }

    // A part that hangs off a rail and off nothing but ground is a decoupling
    // capacitor. Bind it to the biggest part on that rail — the IC it protects —
    // so the annealer puts it there instead of wherever the rail's centre is.
    let mut bind = Vec::new();
    for (ci, cap) in nl.parts.iter().enumerate() {
        let pads = cap.spec.pads();
        if pads.len() != 2 {
            continue;
        }
        let mut on_rail = None;
        let mut on_ground = false;
        for pad in &pads {
            let Some(net_name) = nl.net_of(&cap.reference, &pad.number) else { continue };
            if Some(net_name) == pour {
                on_ground = true;
            } else if is_rail(net_name) {
                on_rail = Some(net_name.to_string());
            }
        }
        let (Some(rail), true) = (on_rail, on_ground) else { continue };
        let mut best: Option<(usize, usize)> = None;
        for (pi, p) in nl.parts.iter().enumerate() {
            if pi == ci {
                continue;
            }
            let n = p.spec.pads().len();
            if p.spec.pads().iter().any(|pad| nl.net_of(&p.reference, &pad.number) == Some(rail.as_str())) {
                if best.map(|b| n > b.1).unwrap_or(true) {
                    best = Some((pi, n));
                }
            }
        }
        if let Some((pi, _)) = best {
            bind.push((ci, pi));
        }
    }

    Weights { net, bind }
}

/// Weighted half-perimeter wire length plus the decoupling bonds.
fn cost(nl: &Netlist, w: &Weights) -> f64 {
    let mut at: std::collections::HashMap<&str, Vec<(f64, f64)>> = std::collections::HashMap::new();
    for p in &nl.parts {
        at.insert(p.reference.as_str(), pad_points(p));
    }
    let mut total = 0.0;
    for (i, net) in nl.nets.iter().enumerate() {
        let wt = w.net[i];
        if wt <= 0.0 || net.pins.len() < 2 {
            continue;
        }
        let (mut x0, mut x1) = (f64::MAX, f64::MIN);
        let (mut y0, mut y1) = (f64::MAX, f64::MIN);
        for (r, pin) in &net.pins {
            let Some(pts) = at.get(r.as_str()) else { continue };
            let idx: usize = match pin.parse::<usize>() {
                Ok(n) if n >= 1 && n <= pts.len() => n - 1,
                _ => continue,
            };
            let (x, y) = pts[idx];
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
        if x0 <= x1 {
            total += wt * ((x1 - x0) + (y1 - y0));
        }
    }
    for &(a, b) in &w.bind {
        let (pa, pb) = (&nl.parts[a], &nl.parts[b]);
        total += 6.0 * (pa.x - pb.x).hypot(pa.y - pb.y);
    }
    total
}

/// Rectangles that already occupy the board and must not be covered.
struct Fixed {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn overlaps(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// Deterministic PRNG: the same netlist must always produce the same board, or
/// a diff of two runs is meaningless.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

/// Place every part that has no explicit `@ x y`.
///
/// Returns the number of parts it moved, so `build` can say so.
pub fn place(nl: &mut Netlist) -> usize {
    let todo: Vec<usize> = nl
        .parts
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.placed)
        .map(|(i, _)| i)
        .collect();
        if todo.is_empty() {
        return 0;
    }

    let (bw, bh) = (nl.board.width, nl.board.height);

    // Sizes first: everything below is in absolute millimetres.
    let mut size: Vec<(f64, f64)> = vec![(0.0, 0.0); nl.parts.len()];
    for (i, p) in nl.parts.iter().enumerate() {
        size[i] = extents(p);
    }

    // ── connectors on the edges ────────────────────────────────────
    // A header is placed square to the edge it sits on, so a 1x15 changes the
    // axis it occupies. Left/right take the tall ones, top/bottom the rest,
    // and USB goes to the bottom because that is where a cable arrives.
    let mut headers: Vec<usize> = todo.iter().copied().filter(|&i| is_header(&nl.parts[i])).collect();
    headers.sort_by(|&a, &b| {
        let (wa, ha) = size[a];
        let (wb, hb) = size[b];
        (wb.max(hb))
            .partial_cmp(&wa.max(ha))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // A 1x15 header is 38 mm long. Lying flat it eats half the board and splits
    // it in two; stood on end it costs 2.5 mm of one edge and every other part
    // keeps a clear run to it. So: anything long enough to matter is turned
    // upright and sent to a side edge.
    for &i in &headers {
        let (w, h) = size[i];
        if w > h && w > 15.0 {
            nl.parts[i].rot = 90.0;
            size[i] = extents(&nl.parts[i]);
        }
    }

    let mut cursor = [0usize; 4]; // left, right, top, bottom used length
    let mut locks: Vec<(usize, Edge)> = Vec::new();
    for &i in &headers {
        let (w, h) = size[i];
        let tall = h >= w;
        let edge = if tall {
            if cursor[0] <= cursor[1] {
                cursor[0] += h as usize + 1;
                Edge::Left
            } else {
                cursor[1] += h as usize + 1;
                Edge::Right
            }
        } else if cursor[3] <= cursor[2] {
            cursor[3] += w as usize + 1;
            Edge::Bottom
        } else {
            cursor[2] += w as usize + 1;
            Edge::Top
        };
        locks.push((i, edge));
    }
    for &i in &todo {
        if is_usb(&nl.parts[i]) {
            locks.push((i, Edge::Bottom));
        }
    }

    // Spread the connectors of one edge evenly instead of stacking them.
    let mut by_edge: std::collections::BTreeMap<u8, Vec<usize>> = Default::default();
    for &(i, e) in &locks {
        by_edge.entry(e as u8).or_default().push(i);
    }
    for (&e, list) in &by_edge {
        let n = list.len();
        for (k, &i) in list.iter().enumerate() {
            let (w, h) = size[i];
            let frac = (k as f64 + 0.5) / n as f64;
            match e {
                0 => {
                    nl.parts[i].x = EDGE + w / 2.0;
                    nl.parts[i].y = bh * frac;
                }
                1 => {
                    nl.parts[i].x = bw - EDGE - w / 2.0;
                    nl.parts[i].y = bh * frac;
                }
                2 => {
                    nl.parts[i].x = bw * frac;
                    nl.parts[i].y = EDGE + h / 2.0;
                }
                _ => {
                    nl.parts[i].x = bw * frac;
                    nl.parts[i].y = bh - EDGE - h / 2.0;
                }
            }
            nl.parts[i].y = nl.parts[i].y.clamp(h / 2.0 + EDGE, bh - h / 2.0 - EDGE);
            nl.parts[i].x = nl.parts[i].x.clamp(w / 2.0 + EDGE, bw - w / 2.0 - EDGE);
        }
    }

    // Everything else is packed into the area the connectors left free.
    let mut inner = (EDGE, EDGE, bw - EDGE, bh - EDGE);
    for &(i, _) in &locks {
        let (w, h) = size[i];
        let (x, y) = (nl.parts[i].x, nl.parts[i].y);
        let (x0, y0, x1, y1) = (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0);
        if x0 <= inner.0 + 0.01 && x1 < bw / 2.0 {
            inner.0 = x1.max(inner.0);
        } else if x1 >= inner.2 - 0.01 && x0 > bw / 2.0 {
            inner.2 = x0.min(inner.2);
        } else if y0 <= inner.1 + 0.01 {
            inner.1 = y1.max(inner.1);
        } else if y1 >= inner.3 - 0.01 {
            inner.3 = y0.min(inner.3);
        }
    }
    inner.0 += LANE;
    inner.1 += LANE;
    inner.2 -= LANE;
    inner.3 -= LANE;

    let free: Vec<usize> = todo
        .iter()
        .copied()
        .filter(|i| !locks.iter().any(|(j, _)| j == i))
        .collect();

    let mut taken: Vec<Fixed> = nl
        .holes
        .iter()
        .map(|h| Fixed { x0: h.x - h.d / 2.0 - HOLE_CLEAR, y0: h.y - h.d / 2.0 - HOLE_CLEAR, x1: h.x + h.d / 2.0 + HOLE_CLEAR, y1: h.y + h.d / 2.0 + HOLE_CLEAR })
        .collect();
    for &(i, _) in &locks {
        let (w, h) = size[i];
        let (x, y) = (nl.parts[i].x, nl.parts[i].y);
        taken.push(Fixed { x0: x - w / 2.0 - PAD_GAP, y0: y - h / 2.0 - PAD_GAP, x1: x + w / 2.0 + PAD_GAP, y1: y + h / 2.0 + PAD_GAP });
    }

    // ── constructive pass ──────────────────────────────────────────
    // Packing in rows is what made the first version look like a shopping list:
    // eight capacitors in a line along the top, nowhere near the chip they
    // decouple. Instead every part is hung off the part it is actually wired to.
    // ── constructive pass ──────────────────────────────────────────
    // Packing in rows is what made the first version look like a shopping list:
    // eight capacitors in a line along the top, nowhere near the chip they
    // decouple. Instead every part is hung off the part it is actually wired to.
    // The biggest chip takes the middle of the free area, then the rest are
    // visited largest first and dropped into the first free spot in a spiral
    // around their strongest partner. A 2-pin net counts triple, so a crystal
    // load cap lands at the crystal and a current-limit resistor lands at its
    // LED, while a rail that touches fifteen parts only breaks ties.

    let mut index_of: std::collections::HashMap<String, usize> = Default::default();
    for (i, p) in nl.parts.iter().enumerate() {
        index_of.insert(p.reference.clone(), i);
    }
    let mut settled = vec![false; nl.parts.len()];
    for &(i, _) in &locks {
        settled[i] = true;
    }

    let pad_n: Vec<usize> = nl.parts.iter().map(|p| p.spec.pads().len()).collect();
    let pads_of = |i: usize| pad_n[i];
    let mut order: Vec<usize> = free.clone();
    order.sort_by(|&a, &b| pads_of(b).cmp(&pads_of(a)));


    // ── constructive pass ─────────────────────────────────────────
    // Spiral packing around a partner produced clusters: every small part
    // landed in the first hole near its mate, tore a notch in the neighbour,
    // and the board ended up crowded in the middle with empty corners. Bands
    // are the opposite trade: slightly worse wire length, but a board a person
    // can read. The main chip takes the middle, the rest is sorted into the
    // four corridors around it by which side of the chip they are wired to,
    // and each corridor is filled in order.
    let weights = prepare(nl);

    let mut index_of: std::collections::HashMap<String, usize> = Default::default();
    for (i, p) in nl.parts.iter().enumerate() {
        index_of.insert(p.reference.clone(), i);
    }
    let mut settled = vec![false; nl.parts.len()];
    for &(i, _) in &locks {
        settled[i] = true;
    }
    let pad_n: Vec<usize> = nl.parts.iter().map(|p| p.spec.pads().len()).collect();
    let mut order: Vec<usize> = free.clone();
    order.sort_by(|&a, &b| pad_n[b].cmp(&pad_n[a]));

    let cx = (inner.0 + inner.2) / 2.0;
    let cy = (inner.1 + inner.3) / 2.0;

    /// Strongest partner among the parts that already have a position.
    fn partner_of(
        i: usize,
        nl: &Netlist,
        w: &Weights,
        settled: &[bool],
        index_of: &std::collections::HashMap<String, usize>,
        pad_n: &[usize],
    ) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        for (k, net) in nl.nets.iter().enumerate() {
            let wt = w.net[k];
            if wt <= 0.0 || !net.pins.iter().any(|(r, _)| r.as_str() == nl.parts[i].reference) {
                continue;
            }
            for (r, _) in &net.pins {
                if r.as_str() == nl.parts[i].reference {
                    continue;
                }
                let Some(&j) = index_of.get(r.as_str()) else { continue };
                if !settled[j] {
                    continue;
                }
                let score = wt * (1.0 + pad_n[j] as f64 * 0.05);
                if best.map(|b| score > b.0).unwrap_or(true) {
                    best = Some((score, j));
                }
            }
        }
        best.map(|(_, j)| j)
    }

    let (mw, mh) = order.first().map(|&i| size[i]).unwrap_or((0.0, 0.0));
    if let Some(&main) = order.first() {
        nl.parts[main].x = cx;
        nl.parts[main].y = cy;
        taken.push(Fixed { x0: cx - mw / 2.0 - PAD_GAP, y0: cy - mh / 2.0 - PAD_GAP, x1: cx + mw / 2.0 + PAD_GAP, y1: cy + mh / 2.0 + PAD_GAP });
        settled[main] = true;
    }

    // Corridors: [0]=left, [1]=right, [2]=top, [3]=bottom.
    let anchor: Vec<Option<(f64, f64)>> = (0..nl.parts.len())
        .map(|i| {
            partner_of(i, nl, &weights, &settled, &index_of, &pad_n)
                .map(|j| (nl.parts[j].x, nl.parts[j].y))
        })
        .collect();
    let mut bands: [Vec<usize>; 4] = Default::default();
    for &i in order.iter().skip(1) {
        let side = match anchor[i] {
            Some((ax, ay)) => {
                let (dx, dy) = (ax - cx, ay - cy);
                if dx.abs() >= dy.abs() {
                    if dx < 0.0 { 0 } else { 1 }
                } else if dy < 0.0 {
                    2
                } else {
                    3
                }
            }
            // Nothing to go by: keep it out of the middle so it cannot block a
            // trace, and let the right corridor take it.
            None => 1,
        };
        bands[side].push(i);
    }

    let left_x1 = cx - mw / 2.0 - LANE - 0.5;
    let right_x0 = cx + mw / 2.0 + LANE + 0.5;
    let top_y1 = cy - mh / 2.0 - LANE - 0.5;
    let bot_y0 = cy + mh / 2.0 + LANE + 0.5;

    // Vertical corridors stack downward from the top of the free area; the
    // width of a column is the widest part in it, so they line up like a real
    // board instead of each taking its own x.
    for side in [0usize, 1] {
        let (lo, hi) = if side == 0 { (inner.0, left_x1) } else { (right_x0, inner.2) };
        if hi <= lo {
            continue;
        }
        // Order by where their partner sits, so the parts wired to the top half
        // of the chip end up in the top half of the corridor.
        bands[side].sort_by(|&a, &b| {
            let ay = anchor[a].map(|p| p.1).unwrap_or(cy);
            let by = anchor[b].map(|p| p.1).unwrap_or(cy);
            ay.partial_cmp(&by).unwrap_or(std::cmp::Ordering::Equal)
        });
        let col_w = bands[side].iter().map(|&i| size[i].0).fold(0.0f64, f64::max);
        let x = if side == 0 { hi - col_w / 2.0 } else { lo + col_w / 2.0 };
        let mut y = inner.1;
        for &i in &bands[side] {
            let (w, h) = size[i];
            if y + h > inner.3 || w > col_w + 0.01 || x - w / 2.0 < inner.0 || x + w / 2.0 > inner.2 {
                y = inner.3 + 1.0; // no room left in this corridor
            }
            if y + h > inner.3 {
                nl.parts[i].x = x.clamp(inner.0 + w / 2.0, inner.2 - w / 2.0);
                nl.parts[i].y = (inner.3 - h / 2.0).max(inner.1 + h / 2.0);
            } else {
                nl.parts[i].x = x;
                nl.parts[i].y = y + h / 2.0;
                y += h + 0.8;
            }
            taken.push(Fixed { x0: nl.parts[i].x - w / 2.0 - PAD_GAP, y0: nl.parts[i].y - h / 2.0 - PAD_GAP, x1: nl.parts[i].x + w / 2.0 + PAD_GAP, y1: nl.parts[i].y + h / 2.0 + PAD_GAP });
            settled[i] = true;
        }
    }

    for side in [2usize, 3] {
        let (lo, hi) = if side == 2 { (inner.1, top_y1) } else { (bot_y0, inner.3) };
        if hi <= lo {
            continue;
        }
        bands[side].sort_by(|&a, &b| {
            let ax = anchor[a].map(|p| p.0).unwrap_or(cx);
            let bx = anchor[b].map(|p| p.0).unwrap_or(cx);
            ax.partial_cmp(&bx).unwrap_or(std::cmp::Ordering::Equal)
        });
        let row_h = bands[side].iter().map(|&i| size[i].1).fold(0.0f64, f64::max);
        let y = if side == 2 { hi - row_h / 2.0 } else { lo + row_h / 2.0 };
        let mut x = inner.0;
        for &i in &bands[side] {
            let (w, h) = size[i];
            if x + w > inner.2 {
                x = inner.0;
            }
            nl.parts[i].x = x + w / 2.0;
            nl.parts[i].y = y.clamp(inner.1 + h / 2.0, inner.3 - h / 2.0);
            x += w + 0.8;
            taken.push(Fixed { x0: nl.parts[i].x - w / 2.0 - PAD_GAP, y0: nl.parts[i].y - h / 2.0 - PAD_GAP, x1: nl.parts[i].x + w / 2.0 + PAD_GAP, y1: nl.parts[i].y + h / 2.0 + PAD_GAP });
            settled[i] = true;
        }
    }

    // ── anneal ─────────────────────────────────────────────────────
    // Moves are bounded by the free area, so the walk stays inside the board
    // instead of relying on a rejection test against the edge.
    let mut rects: Vec<(f64, f64, f64, f64)> = vec![(0.0, 0.0, 0.0, 0.0); nl.parts.len()];
    for (i, p) in nl.parts.iter().enumerate() {
        let (w, h) = size[i];
        rects[i] = (p.x - w / 2.0, p.y - h / 2.0, p.x + w / 2.0, p.y + h / 2.0);
    }
    let fits = |rects: &Vec<(f64, f64, f64, f64)>, idx: usize, r: (f64, f64, f64, f64), taken: &Vec<Fixed>| -> bool {
        let r = (r.0 - PAD_GAP, r.1 - PAD_GAP, r.2 + PAD_GAP, r.3 + PAD_GAP);
        if r.0 < inner.0 - 0.01 || r.1 < inner.1 - 0.01 || r.2 > inner.2 + 0.01 || r.3 > inner.3 + 0.01 {
            return false;
        }
        for f in taken {
            if overlaps(r, (f.x0, f.y0, f.x1, f.y1)) {
                return false;
            }
        }
        for (j, other) in rects.iter().enumerate() {
            if j != idx && overlaps(r, *other) {
                return false;
            }
        }
        true
    };

    let mut rng = Rng(0x9e3779b97f4a7c15);
    let mut cur = cost(nl, &weights);
    let mut best = cur;
    let mut best_pos: Vec<(f64, f64)> = nl.parts.iter().map(|p| (p.x, p.y)).collect();
    let steps = 24_000;
    for step in 0..steps {
        let t = 1.0 - step as f64 / steps as f64;
        // Temperature in millimetres of wire: high enough at the start to jump a
        // part across the board, low enough at the end to settle one grid step.
        let temp = 0.03 + 6.0 * t * t * t;
        let &i = free.get((rng.next() * free.len() as f64) as usize % free.len().max(1)).unwrap_or(&free[0]);
        let (w, h) = size[i];
        let reach = 1.0 + 3.5 * t;
        let nx = nl.parts[i].x + rng.range(-reach, reach);
        let ny = nl.parts[i].y + rng.range(-reach, reach);
        let nr = (nx - w / 2.0, ny - h / 2.0, nx + w / 2.0, ny + h / 2.0);
        if !fits(&rects, i, nr, &taken) {
            continue;
        }
        let old = (nl.parts[i].x, nl.parts[i].y);
        let old_rect = rects[i];
        nl.parts[i].x = nx;
        nl.parts[i].y = ny;
        rects[i] = nr;
        let next = cost(nl, &weights);
        let delta = next - cur;
        if delta <= 0.0 || rng.next() < (-delta / temp).exp() {
            cur = next;
            if next < best - 1e-9 {
                best = next;
                best_pos = nl.parts.iter().map(|p| (p.x, p.y)).collect();
            }
        } else {
            nl.parts[i].x = old.0;
            nl.parts[i].y = old.1;
            rects[i] = old_rect;
        }
    }

    for (i, p) in nl.parts.iter_mut().enumerate() {
        p.x = (best_pos[i].0 * 2.0).round() / 2.0;
        p.y = (best_pos[i].1 * 2.0).round() / 2.0;
        p.placed = true;
    }
    // Written straight back into the netlist so `pcbk place` can dump it and
    // `pcbk build` can use the same code path.
    let _ = (cur, best);
    free.len()
}