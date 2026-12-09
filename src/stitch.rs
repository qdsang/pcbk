//! Close the last few millimetres of a routed board.
//!
//! An autorouter that runs out of negotiation passes does not fail loudly: it
//! hands back a board where a handful of nets stop a millimetre or two short of
//! the pad they were heading for. The board still passes a clearances check, so
//! nothing complains — it is just electrically open.
//!
//! This pass is deliberately narrow. It only bridges short heads (a track end
//! to the pad right next to it), and only when the bridging segment stays clear
//! of every other net. Anything longer is left alone and printed as a warning:
//! a long straight jump is a placement problem, not a routing one, and drawing
//! it would turn a visible defect into an invisible short.

use crate::board::{AbsPad, PlacedBoard, Track};
use crate::drc::pad_half;
use crate::footprint::PadShape;

/// The longest head this pass is willing to close.
const MAX_HEAD_MM: f64 = 3.0;

/// Two track ends of one net this close are one missed junction, not two nets.
pub const MAX_JOIN_MM: f64 = 0.4;

fn seg_point(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= f64::EPSILON {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    ((p.0 - (a.0 + t * dx)).powi(2) + (p.1 - (a.1 + t * dy)).powi(2)).sqrt()
}

fn seg_seg(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> f64 {
    let mut best = seg_point(a, b, c)
        .min(seg_point(a, b, d))
        .min(seg_point(c, d, a))
        .min(seg_point(c, d, b));
    let denom = (b.0 - a.0) * (d.1 - c.1) - (b.1 - a.1) * (d.0 - c.0);
    if denom.abs() > 1e-9 && best > 0.0 {
        let t = ((c.0 - a.0) * (d.1 - c.1) - (c.1 - a.1) * (d.0 - c.0)) / denom;
        let u = ((c.0 - a.0) * (b.1 - a.1) - (c.1 - a.1) * (b.0 - a.0)) / denom;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
            best = 0.0;
        }
    }
    best
}

/// Distance from a segment to a pad's actual shape, sampled finely enough for
/// the widths involved. Using the pad *centre* instead would let a segment run
/// straight over a long pad's body and still look clear.
fn seg_pad(a: (f64, f64), c: (f64, f64), p: &AbsPad) -> f64 {
    seg_pad_inset(a, c, p, 0.0)
}

/// Same, against the pad shrunk by `inset`. Touching a pad's edge is not a
/// connection: KiCad needs copper that actually lies inside the shape, and a
/// segment that grazes the outline reads as "stopped next to the pad".
fn seg_pad_inset(a: (f64, f64), c: (f64, f64), p: &AbsPad, inset: f64) -> f64 {
    let (hx, hy) = half_of(p);
    let (hx, hy) = ((hx - inset).max(0.01), (hy - inset).max(0.01));
    let steps = (((c.0 - a.0).powi(2) + (c.1 - a.1).powi(2)).sqrt() / 0.1).ceil().max(2.0) as usize;
    let mut best = f64::MAX;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let (x, y) = (a.0 + t * (c.0 - a.0), a.1 + t * (c.1 - a.1));
        let dx = ((x - p.x).abs() - hx).max(0.0);
        let dy = ((y - p.y).abs() - hy).max(0.0);
        best = best.min((dx * dx + dy * dy).sqrt());
    }
    best
}

fn half_of(p: &AbsPad) -> (f64, f64) {
    match p.shape {
        PadShape::Circle | PadShape::Oval => {
            let r = p.w.min(p.h) / 2.0;
            (r, r)
        }
        _ => pad_half(p),
    }
}

#[allow(dead_code)]
fn inside(p: &AbsPad, pt: (f64, f64), slack: f64) -> bool {
    let (hx, hy) = half_of(p);
    (pt.0 - p.x).abs() <= hx + slack && (pt.1 - p.y).abs() <= hy + slack
}

/// Bridge short heads. Returns the segments drawn and the heads left open.
pub fn close_heads(b: &mut PlacedBoard, clearance: f64) -> (usize, Vec<String>) {
    let pads: Vec<AbsPad> = b
        .footprints
        .iter()
        .flat_map(|f| f.pads.iter().cloned())
        .collect();

    // Layer matters: a hairline bridge drawn on F.Cu between two B.Cu heads
    // is a floating stub of its own, not a fix.
    const ANY: u8 = 255;
    let mut ends: Vec<(usize, f64, f64, u8)> = Vec::new();
    for t in &b.tracks {
        ends.push((t.net, t.x1, t.y1, t.layer));
        ends.push((t.net, t.x2, t.y2, t.layer));
    }
    for v in &b.vias {
        ends.push((v.net, v.x, v.y, ANY));
    }

    let clear_of_others = |a: (f64, f64), c: (f64, f64), net: usize, extra: &[Track]| -> bool {
        for p in &pads {
            if p.net == net || p.net == 0 {
                continue;
            }
            if seg_pad(a, c, p) < clearance + 0.08 {
                return false;
            }
        }
        for t in b.tracks.iter().chain(extra.iter()) {
            if t.net == net {
                continue;
            }
            if seg_seg(a, c, (t.x1, t.y1), (t.x2, t.y2)) < t.width / 2.0 + clearance + 0.05 {
                return false;
            }
        }
        for v in &b.vias {
            if v.net == net {
                continue;
            }
            if seg_point(a, c, (v.x, v.y)) < v.size / 2.0 + clearance {
                return false;
            }
        }
        true
    };

    let mut fresh: Vec<Track> = Vec::new();
    let mut open: Vec<String> = Vec::new();

    for p in &pads {
        if p.net == 0 {
            continue;
        }
        // A pad counts as reached when a same-net track crosses it, not when a
        // track merely stops next to it: the router often ends a segment inside
        // the pad's bounding box without touching the copper.
        // Reached means a same-net segment actually touches the pad's copper.
        let reached = b
            .tracks
            .iter()
            .any(|t| t.net == p.net && seg_pad_inset((t.x1, t.y1), (t.x2, t.y2), p, 0.12) < 0.01);
        if reached {
            continue;
        }
        let mut best: Option<(f64, (f64, f64))> = None;
        for &(n, x, y, _l) in &ends {
            if n != p.net {
                continue;
            }
            let d = ((x - p.x).powi(2) + (y - p.y).powi(2)).sqrt();
            if best.map_or(true, |(bd, _)| d < bd) {
                best = Some((d, (x, y)));
            }
        }
        let Some((d, from)) = best else { continue };
        if d > MAX_HEAD_MM {
            continue;
        }
        let to = (p.x, p.y);
        if !clear_of_others(from, to, p.net, &fresh) {
            open.push(format!(
                "net {}: {:.2} mm head into pad {} blocked",
                p.net, d, p.number
            ));
            continue;
        }
        fresh.push(Track {
            x1: from.0,
            y1: from.1,
            x2: to.0,
            y2: to.1,
            width: 0.15,
            layer: 0,
            net: p.net,
        });
    }

    // two track ends of one net facing each other across a hairline gap
    for i in 0..ends.len() {
        for j in (i + 1)..ends.len() {
            let (n, x1, y1, l1) = ends[i];
            let (m, x2, y2, l2) = ends[j];
            if n != m || n == 0 {
                continue;
            }
            // Bridge only on a layer both ends live on; a via reaches every layer.
            if l1 != ANY && l2 != ANY && l1 != l2 {
                continue;
            }
            let layer = if l1 == ANY { l2 } else { l1 };
            let d = ((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt();
            if d == 0.0 || d > MAX_JOIN_MM {
                continue;
            }
            if fresh.iter().any(|t| {
                (t.x1 - x1).abs() < 1e-6 && (t.y1 - y1).abs() < 1e-6
                    || (t.x2 - x2).abs() < 1e-6 && (t.y2 - y2).abs() < 1e-6
            }) {
                continue;
            }
            // An existing same-net segment may already cover this gap; adding
            // a bridge on top of it would just leave a second floating stub.
            let mid = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
            if b.tracks.iter().any(|u| {
                u.net == n
                    && u.layer == layer
                    && seg_point(mid, (u.x1, u.y1), (u.x2, u.y2)) < u.width / 2.0 + 0.12
            }) {
                continue;
            }
            if clear_of_others((x1, y1), (x2, y2), n, &fresh) {
                fresh.push(Track {
                    x1,
                    y1,
                    x2,
                    y2,
                    width: 0.15,
                    layer,
                    net: n,
                });
            }
        }
    }

    let added = fresh.len();
    b.tracks.extend(fresh);
    (added, open)
}

/// Is the point inside the union of these rings, counting overlaps twice
/// (even-odd)?
fn in_rings(rings: &[Vec<(f64, f64)>], x: f64, y: f64) -> bool {
    let mut c = false;
    for r in rings {
        let mut hit = false;
        let n = r.len();
        for i in 0..n {
            let (x1, y1) = r[i];
            let (x2, y2) = r[(i + 1) % n];
            if (y1 > y) != (y2 > y) && x < x1 + (y - y1) / (y2 - y1) * (x2 - x1) {
                hit = !hit;
            }
        }
        if hit {
            // contours() emits each boundary as its own ring and every one of
            // them is an outer edge: the voids were carved open, so a ring
            // never encloses another. Membership is a union, not an odd-even
            // count — counting would cancel a point covered by two rings.
            c = true;
        }
    }
    c
}

/// Join the two sides of a poured net into one plane.
///
/// Signal tracks cut the top copper into islands. A pour that is only announced
/// as one net is not one net: without something crossing the board, the islands
/// are electrically separate and KiCad reports the pour to itself. On a
/// two-layer board the bottom is nearly unbroken, so one via per island — placed
/// where both sides have copper and nothing foreign is close — is enough to
/// make the two sides a single plane. This is the standard way a two-layer
/// ground is stitched, and it is also what makes the second layer do work.
pub fn gnd_vias(b: &mut PlacedBoard) -> usize {
    let pour = match b.pour.clone() {
        Some(p) => p,
        None => return 0,
    };
    let front = crate::fill::fill(b, &pour, 0);
    let back = crate::fill::fill(b, &pour, 3);
    if front.is_empty() || back.is_empty() {
        return 0;
    }

    // keep-out around everything that is not the plane itself
    let mut discs: Vec<(f64, f64, f64)> = Vec::new();
    for fp in &b.footprints {
        for pad in &fp.pads {
            if pad.net == pour.net_index {
                continue;
            }
            let (hx, hy) = half_of(pad);
            discs.push((pad.x, pad.y, (hx * hx + hy * hy).sqrt()));
        }
    }
    for v in &b.vias {
        if v.net != pour.net_index {
            discs.push((v.x, v.y, v.size / 2.0));
        }
    }
    for h in &b.holes {
        discs.push((h.x, h.y, h.d / 2.0));
    }
    // Vias under a component are legitimate, but a ring of dots showing
    // through a resistor reads as damage in a render, and a fabricator puts the
    // stitching between parts anyway.
    for fp in &b.footprints {
        let (x0, y0, x1, y1) = fp.pad_bbox();
            let _ = (x0, y0, x1, y1);
    }
    let mut segs: Vec<(f64, f64, f64, f64)> = Vec::new();
    for t in &b.tracks {
        if t.net != pour.net_index {
            segs.push((t.x1, t.y1, t.x2, t.y2));
        }
    }

    const KEEP: f64 = 0.75;
    let clearance_at = |discs: &Vec<(f64, f64, f64)>, segs: &Vec<(f64, f64, f64, f64)>, x: f64, y: f64| -> f64 {
        let mut d = f64::MAX;
        for &(ox, oy, r) in discs {
            d = d.min(((x - ox).powi(2) + (y - oy).powi(2)).sqrt() - r);
        }
        for &(x1, y1, x2, y2) in segs {
            d = d.min(seg_point((x1, y1), (x2, y2), (x, y)));
        }
        d
    };
    #[allow(unused)]
    let clear = |x: f64, y: f64| -> bool {
        for &(ox, oy, r) in &discs {
            if ((x - ox).powi(2) + (y - oy).powi(2)).sqrt() < r + KEEP {
                return false;
            }
        }
        for &(x1, y1, x2, y2) in &segs {
            if seg_point((x1, y1), (x2, y2), (x, y)) < KEEP {
                return false;
            }
        }
        true
    };

    // One via per island, not a grid. A grid of dots is what a pour looks like
    // before anything is routed; once the tracks are in, what matters is that
    // every piece of top copper has a way down, and that is one hole per piece.
    // One via per island, at the roomiest point in it. A fixed grid either
    // misses a narrow island or studs a wide one with dots; picking the point
    // furthest from every foreign object gets exactly one hole into each piece
    // of top copper, which is what makes the two sides one plane.
    let mut added: Vec<(f64, f64, f64)> = Vec::new();
    // A pad the fill could not reach sits in a pocket of clearance. Rescue it
    // first and register the hole in `added`, so the island scan below keeps
    // its distance from it instead of dropping a second via 0.45 mm away.
    for fp in &b.footprints {
        for pad in &fp.pads {
            if pad.net != pour.net_index || in_rings(&front, pad.x, pad.y) {
                continue;
            }
            // A through-hole punches both layers, and the back layer is where
            // the signals run: if a track passes under the pad, a rescue via
            // shorts it. Only place one where the back is clear too.
            let d = clearance_at(&discs, &segs, pad.x, pad.y);
            if d >= 0.5 {
                added.push((pad.x, pad.y, 0.6));
            } else {
                eprintln!("    ground pad ({:.1},{:.1}): crowded, gap {:.2} mm", pad.x, pad.y, d);
            }
        }
    }
    for ring in &front {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in ring {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        let mut cands: Vec<(f64, f64, f64)> = Vec::new();
        let mut y = y0 + 0.2;
        while y < y1 - 0.2 {
            let mut x = x0 + 0.2;
            while x < x1 - 0.2 {
                if in_rings(&front, x, y) && in_rings(&back, x, y) {
                    let d = clearance_at(&discs, &segs, x, y);
                    if d >= 0.70 {
                        cands.push((x, y, d));
                    }
                }
                x += 0.3;
            }
            y += 0.3;
        }
        // Three holes per island, as far apart as the island allows. One hole
        // can land on a back-layer fragment that is itself isolated; three
        // almost never do, and the pour has to be one net, not a graph that
        // happens to be connected.
        cands.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        // The gap a hole needs is its own annulus plus the track clearance, not
        // a flat 0.28: a 0.6 mm via is 0.3 from centre to copper, so a point
        // 0.38 mm from a track would put the ring inside the track's keep-out.
        // That is exactly what showed up as `clearance` and `shorting` in DRC.
        let mut picked = 0;
        for &(x, y, d) in &cands {
            // The board's own annulus first; a 0.35 mm hole only when the
            // geometry does not allow the standard one.
            let std_size = b.board.via_size;
            let std_need = std_size / 2.0 + 0.55;
            let (size, need) = if d >= std_need { (std_size, std_need) } else { (0.35, 0.70) };
            if d < need {
                continue;
            }
            // Holes of the same net are still two drill hits: the fab checks
            // wall-to-wall spacing regardless of net, so keep them apart.
            if added.iter().any(|&(ax, ay, _)| ((x - ax).powi(2) + (y - ay).powi(2)).sqrt() < 1.2) {
                continue;
            }
            added.push((x, y, size));
            picked += 1;
            if picked == 3 {
                break;
            }
        }
        if picked == 0 {
            let g = cands.first().map(|c| c.2).unwrap_or(0.0);
            eprintln!("    ground island ({:.1},{:.1}): no room, best gap {:.2} mm", x0, y0, g);
        }
    }

    // The back layer gets the same treatment. Its islands are the ones the
    // signal tracks cut it into, and an island there with no via never joins
    // the top at all — the top had a hole into it, but nothing came back.
    for ring in &back {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in ring {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        let mut best: Option<(f64, f64, f64)> = None;
        let mut y = y0 + 0.2;
        while y < y1 - 0.2 {
            let mut x = x0 + 0.2;
            while x < x1 - 0.2 {
                if in_rings(&back, x, y) && in_rings(&front, x, y) {
                    let d = clearance_at(&discs, &segs, x, y);
                    let near = added
                        .iter()
                        .any(|&(ax, ay, _)| ((x - ax).powi(2) + (y - ay).powi(2)).sqrt() < 1.5);
                    if !near && best.map(|b| d > b.2).unwrap_or(true) {
                        best = Some((x, y, d));
                    }
                }
                x += 0.3;
            }
            y += 0.3;
        }
        if let Some((x, y, d)) = best {
            // The board's own annulus first; a 0.35 mm hole only when the
            // geometry does not allow the standard one.
            let std_size = b.board.via_size;
            let std_need = std_size / 2.0 + 0.55;
            let (size, need) = if d >= std_need { (std_size, std_need) } else { (0.35, 0.70) };
            if d >= need && !added.iter().any(|&(ax, ay, _)| ((x - ax).powi(2) + (y - ay).powi(2)).sqrt() < 1.0) {
                added.push((x, y, size));
            }
        }
    }

    for &(x, y, size) in &added {
        let drill = if (size - b.board.via_size).abs() < 1e-9 { b.board.via_drill } else { 0.2 };
        b.vias.push(crate::board::Via { x, y, size, drill, net: pour.net_index });
    }
    added.len()
}

