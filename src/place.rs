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

/// Half-perimeter wire length of the whole board.
fn cost(nl: &Netlist, skip: Option<&str>) -> f64 {
    let mut at: std::collections::HashMap<&str, Vec<(f64, f64)>> = std::collections::HashMap::new();
    for p in &nl.parts {
        at.insert(p.reference.as_str(), pad_points(p));
    }
    let mut total = 0.0;
    for net in &nl.nets {
        if Some(net.name.as_str()) == skip || net.pins.len() < 2 {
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
            total += (x1 - x0) + (y1 - y0);
        }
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
            // Clear the corners: a 3.2 mm hole at (4,4) sits under a header that
            // starts at y=0.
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

    // Initial packing: one row per part, largest first, inside `inner`.
    let mut free: Vec<usize> = todo
        .iter()
        .copied()
        .filter(|i| !locks.iter().any(|(j, _)| j == i))
        .collect();
    free.sort_by(|&a, &b| {
        let (wa, ha) = size[a];
        let (wb, hb) = size[b];
        (wb * hb).partial_cmp(&(wa * ha)).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut taken: Vec<Fixed> = nl
        .holes
        .iter()
        .map(|h| Fixed { x0: h.x - h.d / 2.0 - HOLE_CLEAR, y0: h.y - h.d / 2.0 - HOLE_CLEAR, x1: h.x + h.d / 2.0 + HOLE_CLEAR, y1: h.y + h.d / 2.0 + HOLE_CLEAR })
        .collect();
    for &(i, _) in &locks {
        let (w, h) = size[i];
        let (x, y) = (nl.parts[i].x, nl.parts[i].y);
        taken.push(Fixed { x0: x - w / 2.0, y0: y - h / 2.0, x1: x + w / 2.0, y1: y + h / 2.0 });
    }

    let mut cursor_x = inner.0;
    let mut cursor_y = inner.1;
    let mut row_h: f64 = 0.0;
    for &i in &free {
        let (w, h) = size[i];
        if cursor_x + w > inner.2 {
            cursor_x = inner.0;
            cursor_y += row_h + LANE;
            row_h = 0.0;
        }
        nl.parts[i].x = cursor_x + w / 2.0;
        nl.parts[i].y = cursor_y + h / 2.0;
        cursor_x += w + LANE;
        row_h = row_h.max(h);
    }

    // ── anneal ─────────────────────────────────────────────────────
    // Moves are bounded by the free area, so the walk stays inside the board
    // instead of relying on a rejection test against the edge.
    let skip_net = nl.pour.as_ref().map(|p| p.net.clone());
    let mut rects: Vec<(f64, f64, f64, f64)> = vec![(0.0, 0.0, 0.0, 0.0); nl.parts.len()];
    for (i, p) in nl.parts.iter().enumerate() {
        let (w, h) = size[i];
        rects[i] = (p.x - w / 2.0, p.y - h / 2.0, p.x + w / 2.0, p.y + h / 2.0);
    }
    let fits = |rects: &Vec<(f64, f64, f64, f64)>, idx: usize, r: (f64, f64, f64, f64), taken: &Vec<Fixed>| -> bool {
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
    let mut cur = cost(nl, skip_net.as_deref());
    let mut best = cur;
    let mut best_pos: Vec<(f64, f64)> = nl.parts.iter().map(|p| (p.x, p.y)).collect();
    let steps = 60_000;
    for step in 0..steps {
        let t = 1.0 - step as f64 / steps as f64;
        // Temperature in millimetres of wire: high enough at the start to jump a
        // part across the board, low enough at the end to settle one grid step.
        let temp = 0.05 + 30.0 * t * t * t;
        let &i = free.get((rng.next() * free.len() as f64) as usize % free.len().max(1)).unwrap_or(&free[0]);
        let (w, h) = size[i];
        let reach = 4.0 + 26.0 * t;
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
        let next = cost(nl, skip_net.as_deref());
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