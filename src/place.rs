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
/// Room a chip's pad columns keep free so the router can fan out.
const ESCAPE: f64 = 1.3;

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


/// Copper corridors a chip's two pad columns need to reach the rest of the
/// board.
///
/// This is the one thing a placer keeps getting wrong and a router cannot fix:
/// drop a row of decoupling capacitors flush against the chip's right-hand pads
/// and every pin on that column has 0.37 mm of space between its neighbours,
/// which is less than one trace plus two clearances. The pins are not congested,
/// they are walled in. Every board house calls this fanout; the placer has to
/// reserve the room before anything else is allowed to sit there.
/// Remove one rectangle from a set, splitting it into the at most four
/// rectangles that remain. This is what makes "reserve a corridor, then pack"
/// possible: the corridors are just holes the packer never sees.
fn escape_bands(p: &Part, escape: f64) -> Vec<(f64, f64, f64, f64)> {
    let mut pts: Vec<(f64, f64)> = Vec::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for pad in p.spec.pads() {
        let (dx, dy) = crate::board::rotate(pad.x, pad.y, p.rot);
        let (px, py) = (p.x + dx, p.y + dy);
        pts.push((px, py));
        x0 = x0.min(px - pad.w / 2.0);
        x1 = x1.max(px + pad.w / 2.0);
        y0 = y0.min(py - pad.h / 2.0);
        y1 = y1.max(py + pad.h / 2.0);
    }
    if pts.is_empty() {
        return Vec::new();
    }
    let cx = (x0 + x1) / 2.0;
    let (mut l0, mut l1) = (f64::MAX, f64::MIN);
    let (mut r0, mut r1) = (f64::MAX, f64::MIN);
    for &(px, py) in &pts {
        if px < cx - 0.5 {
            l0 = l0.min(py);
            l1 = l1.max(py);
        } else if px > cx + 0.5 {
            r0 = r0.min(py);
            r1 = r1.max(py);
        }
    }
    let mut out = Vec::new();
    let m = escape / 2.0;
    if l0 <= l1 {
        out.push((x0 - escape, l0 - m, x0, l1 + m));
    }
    if r0 <= r1 {
        out.push((x1, r0 - m, x1 + escape, r1 + m));
    }
    out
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

/// Pack one fenced group into its rectangle, then refine inside it.
///
/// The rectangle is a hard boundary, not a hint: a part that will not fit is a
/// reported failure, because silently spilling into the rest of the board is
/// the same as ignoring the constraint. Rows are filled tallest-first so the
/// group reads as a block, and a short anneal then trades positions within the
/// fence for wire length — the constraint holds, the short nets still get
/// short.
fn pack_region(
    nl: &mut Netlist,
    idxs: &[usize],
    r: (f64, f64, f64, f64),
    size: &[(f64, f64)],
    weights: &Weights,
) -> bool {
    let (x0, y0, x1, y1) = r;
    // Inside a fence the solder gap is what matters: LANE is the space a trace
    // needs between neighbours, and packing every 0402 that far apart does not
    // fit a reference-grade board.
    let gap = 0.6;

    // The chip anchors the room. Everything else is packed into whatever
    // rectangles survive once its body, its two fanout corridors and a lane
    // around it are subtracted from the fence.
    //
    // The previous version packed rows first and moved parts out of the
    // corridors afterwards. That cannot work: a corridor wall is one more
    // obstacle in a room that was already full, so the part has nowhere to go
    // and lands on a neighbour. Reserving first, packing second has an answer
    // for every case — if it does not fit, the region really is too small.
    let chip = idxs
        .iter()
        .copied()
        .filter(|&i| nl.parts[i].spec.pads().len() >= 10)
        .max_by_key(|&i| nl.parts[i].spec.pads().len());


    // Parts that already have coordinates are layout decisions: the module at
    // the antenna end, the header rows, the USB shell at the board edge. Their
    // copper is an obstacle for this region just like the chip's fanout, so it
    // and the fence are settled before anything is packed.
    let mut fixed: Vec<(f64, f64, f64, f64)> = Vec::new();
    for (k, p) in nl.parts.iter().enumerate() {
        if !p.placed || idxs.contains(&k) {
            continue;
        }
        let (mut bx0, mut by0, mut bx1, mut by1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for pad in p.spec.pads() {
            let (dx, dy) = crate::board::rotate(pad.x, pad.y, p.rot);
            let (px, py) = (p.x + dx, p.y + dy);
            bx0 = bx0.min(px - pad.w / 2.0);
            bx1 = bx1.max(px + pad.w / 2.0);
            by0 = by0.min(py - pad.h / 2.0);
            by1 = by1.max(py + pad.h / 2.0);
        }
        if bx0 > bx1 {
            continue;
        }
        // A module's outline is its own copper; a full lane on the side facing
        // a free region eats the region (the WROOM pad row sits 1.1 mm off
        // it). Big parts get half a lane, small ones a full lane.
        let clear = if p.spec.pads().len() >= 10 { 0.5 } else { 0.9 };
        fixed.push((bx0 - clear, by0 - clear, bx1 + clear, by1 + clear));
    }

    let mut bands: Vec<(f64, f64, f64, f64)> = Vec::new();

    if let Some(ci) = chip {
        let (w, h) = size[ci];
        // A module sits at the top of its room with the connectors below it,
        // which is how the boards this models are drawn by hand.
        let cx = (x0 + x1) / 2.0;
        let cy = y0 + gap + h / 2.0;
        nl.parts[ci].x = cx;
        nl.parts[ci].y = cy;
        fixed.push((cx - w / 2.0 - PAD_GAP, cy - h / 2.0 - PAD_GAP, cx + w / 2.0 + PAD_GAP, cy + h / 2.0 + PAD_GAP));
        bands = escape_bands(&nl.parts[ci], ESCAPE);
        for b in &bands {
            fixed.push(*b);
        }
    }

    // The fence shrinks to the largest rectangle the fixed copper leaves. A
    // free list cut by guillotine slices a 4 mm strip into slivers that fit
    // nothing; shrinking one edge at a time keeps it a single room.
    let mut eff = (x0 + gap, y0 + gap, x1 - gap, y1 - gap);
    for f in &fixed {
        if !overlaps(eff, *f) {
            continue;
        }
        let (l, r, b, t) = (f.2 - eff.0, eff.2 - f.0, f.3 - eff.1, eff.3 - f.1);
        let m = l.min(r).min(b).min(t);
        if m == l {
            eff.0 = f.2;
        } else if m == r {
            eff.2 = f.0;
        } else if m == b {
            eff.1 = f.3;
        } else {
            eff.3 = f.1;
        }
    }
    if eff.2 <= eff.0 || eff.3 <= eff.1 {
        return false;
    }

    let mut rest: Vec<usize> = idxs.to_vec();
    if let Some(ci) = chip {
        rest.retain(|&i| i != ci);
    }
    rest.sort_by(|&a, &b| {
        (size[b].0 * size[b].1)
            .partial_cmp(&(size[a].0 * size[a].1))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Rows of equal-height cells, filled left to right. One cell is the body
    // plus exactly one gap; counting the gap twice is what made a 4.4 mm strip
    // hold a single column of 0402s.
    let (mut rx, mut ry, mut rowh) = (eff.0, eff.1, 0.0);
    for &i in &rest {
        let (w, h) = size[i];
        let (cw, ch) = (w + gap, h + gap);
        if rx + cw > eff.2 + 1e-9 {
            rx = eff.0;
            ry += rowh;
            rowh = 0.0;
        }
        if ry + ch > eff.3 + 1e-9 {
            if std::env::var("PCBK_PACK_DEBUG").is_ok() {
                eprintln!(
                    "  pack fails at {}: want {:.2}x{:.2}, room {:?}",
                    nl.parts[i].reference,
                    cw,
                    ch,
                    (
                        ((eff.2 - eff.0) as i32),
                        ((eff.3 - eff.1) as i32),
                        nl.parts[i].reference.clone()
                    )
                );
            }
            return false;
        }
        nl.parts[i].x = rx + cw / 2.0;
        nl.parts[i].y = ry + ch / 2.0;
        rx += cw;
        rowh = rowh.max(ch);
    }

    let mut rects: Vec<(f64, f64, f64, f64)> = vec![(0.0, 0.0, 0.0, 0.0); nl.parts.len()];
    let origin: Vec<(f64, f64)> = idxs.iter().map(|&i| (nl.parts[i].x, nl.parts[i].y)).collect();
    for &i in idxs {
        let (w, h) = size[i];
        rects[i] = (
            nl.parts[i].x - w / 2.0,
            nl.parts[i].y - h / 2.0,
            nl.parts[i].x + w / 2.0,
            nl.parts[i].y + h / 2.0,
        );
    }
    let mut rng = Rng(0x5eed_1a2b_3c4d_5e6f);
    let mut cur = cost(nl, weights);
    let steps = 4_000;
    for step in 0..steps {
        let t = 1.0 - step as f64 / steps as f64;
        let temp = 0.02 + 2.0 * t * t * t;
        let k = (rng.next() * idxs.len() as f64) as usize % idxs.len();
        let i = idxs[k];
        // The chip anchors the corridors; moving it would move the walls.
        if Some(i) == chip {
            continue;
        }
        let (w, h) = size[i];
        let reach = 0.3 + 0.9 * t;
        let nx = (origin[k].0 + rng.range(-reach, reach)).clamp(x0 + gap + w / 2.0, x1 - gap - w / 2.0);
        let ny = (origin[k].1 + rng.range(-reach, reach)).clamp(y0 + gap + h / 2.0, y1 - gap - h / 2.0);
        let nr = (nx - w / 2.0, ny - h / 2.0, nx + w / 2.0, ny + h / 2.0);
        let mut ok = true;
        // Test with the solder-side gap already applied, or two parts can end
        // up legally touching and still be a clearance violation: the pads are
        // the copper, the box is only the footprint's extent.
        let grown = (nr.0 - PAD_GAP, nr.1 - PAD_GAP, nr.2 + PAD_GAP, nr.3 + PAD_GAP);
        for &j in idxs {
            if j != i && overlaps(grown, rects[j]) {
                ok = false;
                break;
            }
        }
        for b in &bands {
            if overlaps(grown, *b) {
                ok = false;
                break;
            }
        }
        // Fixed parts are as solid as the corridor walls.
        for f in &fixed {
            if overlaps(grown, *f) {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        let old = (nl.parts[i].x, nl.parts[i].y);
        let old_rect = rects[i];
        nl.parts[i].x = nx;
        nl.parts[i].y = ny;
        rects[i] = nr;
        let delta = cost(nl, weights) - cur;
        if delta <= 0.0 || rng.next() < (-delta / temp).exp() {
            cur += delta;
        } else {
            nl.parts[i].x = old.0;
            nl.parts[i].y = old.1;
            rects[i] = old_rect;
        }
    }
    true
}


/// Push parts out of each other after the constructive pass.
///
/// The corridor layout places parts by arithmetic, not by testing: it computes
/// a row position and trusts the row had room. When a corridor is shorter than
/// the parts queued into it, the overflow lands on the chip. Teaching every
/// branch of the layout about collisions would be a maze of special cases; one
/// pass that checks each part once and slides it to the nearest free spot
/// catches all of them. Small parts are placed last so they fill the gaps a
/// big part would have swallowed.
fn legalize(
    nl: &mut Netlist,
    movable: &[usize],
    bounds: (f64, f64, f64, f64),
    size: &[(f64, f64)],
    occupied: &[Fixed],
) -> usize {
    let mut occ: Vec<(f64, f64, f64, f64)> =
        occupied.iter().map(|f| (f.x0, f.y0, f.x1, f.y1)).collect();
    let mut order = movable.to_vec();
    order.sort_by(|&a, &b| {
        (size[b].0 * size[b].1)
            .partial_cmp(&(size[a].0 * size[a].1))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut moved = 0;
    let step = 0.5;
    for &i in &order {
        let (w, h) = size[i];
        let (px, py) = (nl.parts[i].x, nl.parts[i].y);
        let rect = |x: f64, y: f64| (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0);
        let free_at = |r: (f64, f64, f64, f64)| -> bool {
            if r.0 < bounds.0 - 0.01
                || r.1 < bounds.1 - 0.01
                || r.2 > bounds.2 + 0.01
                || r.3 > bounds.3 + 0.01
            {
                return false;
            }
            !occ
                .iter()
                .any(|o| overlaps((r.0 - PAD_GAP, r.1 - PAD_GAP, r.2 + PAD_GAP, r.3 + PAD_GAP), *o))
        };
        let cur = rect(px, py);
        if free_at(cur) {
            occ.push(cur);
            continue;
        }
        // Search outward from where the constructive pass wanted it, so a part
        // that only just misses gets nudged a millimetre instead of teleported
        // into the nearest corner of the board.
        let mut found: Option<(f64, f64)> = None;
        let mut ring = step;
        while ring <= 60.0 && found.is_none() {
            let mut d = -ring;
            while d <= ring + 1e-9 && found.is_none() {
                for (x, y) in [(px + d, py - ring), (px + d, py + ring), (px - ring, py + d), (px + ring, py + d)] {
                    if x - w / 2.0 < bounds.0 || x + w / 2.0 > bounds.2 || y - h / 2.0 < bounds.1 || y + h / 2.0 > bounds.3 {
                        continue;
                    }
                    if free_at(rect(x, y)) {
                        found = Some((x, y));
                        break;
                    }
                }
                d += step;
            }
            ring += step;
        }
        match found {
            Some((x, y)) => {
                nl.parts[i].x = x;
                nl.parts[i].y = y;
                moved += 1;
                occ.push(rect(x, y));
            }
            // Nothing fits anywhere: leave it where it is, so the collision
            // shows up as a DRC error instead of a part quietly disappearing
            // off the board.
            None => occ.push(cur),
        }
    }
    moved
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

    let weights = prepare(nl);

    // ── fenced groups ──────────────────────────────────────────────
    // A region is a statement the wirelength objective cannot make: "this
    // cluster lives here". So it is resolved first and unconditionally — the
    // parts get packed into their rectangle, and that rectangle then becomes
    // an obstacle the rest of the placer has to work around. Treating it as a
    // soft preference would let a shorter net dissolve the fence.
    let mut index_of: std::collections::HashMap<String, usize> = Default::default();
    for (i, p) in nl.parts.iter().enumerate() {
        index_of.insert(p.reference.clone(), i);
    }
    let mut fenced = vec![false; nl.parts.len()];
    let mut fence_rects: Vec<(f64, f64, f64, f64)> = Vec::new();
    for reg in nl.regions.clone() {
        let members: Vec<usize> = nl
            .groups
            .iter()
            .filter(|(g, _)| g == &reg.name)
            .flat_map(|(_, refs)| refs.iter())
            .filter_map(|r| index_of.get(r).copied())
            .filter(|&i| !nl.parts[i].placed)
            .collect();
        if members.is_empty() {
            continue;
        }
        let rect = (reg.x0, reg.y0, reg.x1, reg.y1);
        if !pack_region(nl, &members, rect, &size, &weights) {
            eprintln!(
                "warning: region `{}` is too small for its {} parts; they fall back to the open board",
                reg.name,
                members.len()
            );
            continue;
        }
        for &i in &members {
            fenced[i] = true;
        }
        fence_rects.push(rect);
    }

    // Anything fenced is settled; the rest of the placer must not touch it.
    let todo: Vec<usize> = nl
        .parts
        .iter()
        .enumerate()
        .filter(|(i, p)| !p.placed && !fenced[*i])
        .map(|(i, _)| i)
        .collect();
    if todo.is_empty() {
        for (i, p) in nl.parts.iter_mut().enumerate() {
            if fenced[i] {
                // 0.1 mm, not 0.5: the solder gap is 0.6 mm, so rounding two
                // neighbours by up to 0.25 each can close it.
                p.x = (p.x * 10.0).round() / 10.0;
                p.y = (p.y * 10.0).round() / 10.0;
                p.placed = true;
            }
        }
        return fenced.iter().filter(|x| **x).count();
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
    // A fence hugging an edge takes that strip out of play, exactly like a
    // connector parked on it — otherwise the corridors would be laid out over
    // the room that was just reserved. Test against the board edge, not against
    // the already-shrunk `inner`: once one fence has pulled `inner` in, every
    // other fence looks like it is on that edge too, and a chain of them
    // collapses the free area to a sliver.
    let base = (EDGE, EDGE, bw - EDGE, bh - EDGE);
    for &(x0, y0, x1, y1) in &fence_rects {
        if x0 <= base.0 + 0.01 {
            inner.0 = inner.0.max(x1 + LANE);
        }
        if x1 >= base.2 - 0.01 {
            inner.2 = inner.2.min(x0 - LANE);
        }
        if y0 <= base.1 + 0.01 {
            inner.1 = inner.1.max(y1 + LANE);
        }
        if y1 >= base.3 - 0.01 {
            inner.3 = inner.3.min(y0 - LANE);
        }
    }
    // A row of fences spanning the board is a band, and free space ends at it.
    // This is worth detecting on its own: a band is the common case — power,
    // USB and UI lined along one edge — and without it the main chip is centred
    // straight into the band and then shoved aside by the legaliser, which looks
    // like the constraint broke the layout.
    if fence_rects.len() >= 2 {
        let lo = fence_rects.iter().map(|f| f.1).fold(f64::MAX, f64::min);
        let hi = fence_rects.iter().map(|f| f.1).fold(f64::MIN, f64::max);
        if hi - lo <= 0.5 {
            let mut spans: Vec<(f64, f64)> = fence_rects.iter().map(|f| (f.0, f.2)).collect();
            spans.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let mut covered = 0.0;
            let mut cur = spans[0];
            for s in &spans[1..] {
                if s.0 <= cur.1 {
                    cur.1 = cur.1.max(s.1);
                } else {
                    covered += cur.1 - cur.0;
                    cur = *s;
                }
            }
            covered += cur.1 - cur.0;
            if covered >= (inner.2 - inner.0) * 0.85 {
                inner.3 = inner.3.min(lo - LANE);
            }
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
    // A fence is an obstacle as much as it is a container: the open-board
    // packing must not drop a decoupling cap inside someone else's room.
    for &(x0, y0, x1, y1) in &fence_rects {
        taken.push(Fixed { x0, y0, x1, y1 });
    }

    // ── constructive pass ─────────────────────────────────────────
    // Rows made the first version look like a shopping list: eight capacitors
    // in a line along the top, nowhere near the chip they decouple. Spiral
    // packing around a partner was the other extreme — every small part landed
    // in the first hole near its mate, tore a notch in the neighbour, and the
    // board ended up crowded in the middle with empty corners. Bands are the
    // middle trade: slightly worse wire length, but a board a person can read.
    // The main chip takes the middle, the rest is sorted into the four
    // corridors around it by which side of the chip they are wired to, and
    // each corridor is filled in order.
    let mut settled = vec![false; nl.parts.len()];
    for &(i, _) in &locks {
        settled[i] = true;
    }
    for (i, f) in fenced.iter().enumerate() {
        if *f {
            settled[i] = true;
        }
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
    // The constructive pass is a first guess and it does overflow, so nothing
    // below may assume the parts are already disjoint.
    let pushed = legalize(nl, &free, inner, &size, &taken);
    if pushed > 0 {
        eprintln!("         {} parts slid clear of their neighbours", pushed);
    }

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
        // Every part can be fenced away, and an empty walk indexes into an
        // empty vector on the first step.
        if free.is_empty() {
            break;
        }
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
        p.x = (best_pos[i].0 * 10.0).round() / 10.0;
        p.y = (best_pos[i].1 * 10.0).round() / 10.0;
        p.placed = true;
    }
    // Written straight back into the netlist so `pcbk place` can dump it and
    // `pcbk build` can use the same code path.
    let _ = (cur, best);
    free.len()
}

/// Parts that lost their escape lane must not reach the router: a pad walled in
/// on all four sides cannot be routed on any number of layers, because the very
/// first hop has to leave the pad. Move the offending part away from the
/// neighbour that blocks it, a step at a time, and rebuild the board to re-probe.
pub fn open_lanes(nl: &mut crate::model::Netlist) -> Vec<String> {
    const STEP: f64 = 1.2;
    const TRIES: usize = 12;
    const GAP: f64 = 0.6;

    fn box_of(p: &crate::model::Part) -> (f64, f64, f64, f64) {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for pad in p.spec.pads() {
            let (dx, dy) = crate::board::rotate(pad.x, pad.y, p.rot);
            let (px, py) = (p.x + dx, p.y + dy);
            x0 = x0.min(px - pad.w / 2.0);
            x1 = x1.max(px + pad.w / 2.0);
            y0 = y0.min(py - pad.h / 2.0);
            y1 = y1.max(py + pad.h / 2.0);
        }
        (x0, y0, x1, y1)
    }

    let mut last = Vec::new();
    for _ in 0..TRIES {
        let b = crate::board::from_netlist(nl);
        let rt = crate::routability::run(&b, 0.9, 0.12, 0.2);
        if rt.blocked.is_empty() {
            return Vec::new();
        }
        last = rt.blocked.iter().map(|x| format!("{}.{}(by {})", x.label, x.net, x.nearest)).collect();

        let mut done: Vec<String> = Vec::new();
        for blk in &rt.blocked {
            let refd = blk.label.split('.').next().unwrap_or("").to_string();
            if done.contains(&refd) {
                continue;
            }
            done.push(refd.clone());
            let Some(i) = nl.parts.iter().position(|p| p.reference == refd) else { continue };
            // A part with explicit coordinates is a layout decision, not a
            // packing result: moving it would fight the author. Report it instead.
            if nl.parts[i].placed {
                continue;
            }
            let near = blk.nearest.split('.').next().unwrap_or("");
            let away: Vec<(f64, f64)> = {
                let (px, py) = (nl.parts[i].x, nl.parts[i].y);
                let t = nl.parts.iter().find(|p| p.reference == near).map(|p| (p.x, p.y));
                let (ox, oy) = match t {
                    Some((tx, ty)) => (px - tx, py - ty),
                    None => (1.0, 0.0),
                };
                if ox.abs() < 0.01 && oy.abs() < 0.01 {
                    vec![(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)]
                } else if ox.abs() >= oy.abs() {
                    let sx = ox.signum();
                    vec![(sx, 0.0), (0.0, 1.0), (0.0, -1.0), (-sx, 0.0)]
                } else {
                    let sy = oy.signum();
                    vec![(0.0, sy), (1.0, 0.0), (-1.0, 0.0), (0.0, -sy)]
                }
            };
            let others: Vec<(f64, f64, f64, f64)> = nl
                .parts
                .iter()
                .enumerate()
                .filter(|(k, _)| *k != i)
                .map(|(_, p)| box_of(p))
                .collect();
            let mut moved = false;
            for (ux, uy) in away {
                let nx = nl.parts[i].x + ux * STEP;
                let ny = nl.parts[i].y + uy * STEP;
                nl.parts[i].x = nx;
                nl.parts[i].y = ny;
                let bx = box_of(&nl.parts[i]);
                let grown = (bx.0 - GAP, bx.1 - GAP, bx.2 + GAP, bx.3 + GAP);
                let inside = bx.0 >= 1.6 && bx.1 >= 1.6 && bx.2 <= nl.board.width - 1.6 && bx.3 <= nl.board.height - 1.6;
                let clashes = others.iter().any(|o| {
                    grown.0 < o.2 && o.0 < grown.2 && grown.1 < o.3 && o.1 < grown.3
                });
                if inside && !clashes {
                    moved = true;
                    break;
                }
                nl.parts[i].x = nx - ux * STEP;
                nl.parts[i].y = ny - uy * STEP;
            }
            if !moved {
                // No room to step aside; leave it and let the caller report.
                continue;
            }
        }
    }
    last
}
