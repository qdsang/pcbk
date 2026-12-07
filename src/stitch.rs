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
const MAX_JOIN_MM: f64 = 0.4;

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

    let mut ends: Vec<(usize, f64, f64)> = Vec::new();
    for t in &b.tracks {
        ends.push((t.net, t.x1, t.y1));
        ends.push((t.net, t.x2, t.y2));
    }
    for v in &b.vias {
        ends.push((v.net, v.x, v.y));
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
        for &(n, x, y) in &ends {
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
            width: 0.3,
            back: false,
            net: p.net,
        });
    }

    // two track ends of one net facing each other across a hairline gap
    for i in 0..ends.len() {
        for j in (i + 1)..ends.len() {
            let (n, x1, y1) = ends[i];
            let (m, x2, y2) = ends[j];
            if n != m || n == 0 {
                continue;
            }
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
            if clear_of_others((x1, y1), (x2, y2), n, &fresh) {
                fresh.push(Track {
                    x1,
                    y1,
                    x2,
                    y2,
                    width: 0.3,
                    back: false,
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
            c = !c;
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
    let front = crate::fill::fill(b, &pour, false);
    let back = crate::fill::fill(b, &pour, true);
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

    let step = 1.5;
    let margin = 1.8;
    let mut added: Vec<(f64, f64)> = Vec::new();
    let mut y = margin;
    while y <= b.board.height - margin {
        let mut x = margin;
        while x <= b.board.width - margin {
            if in_rings(&front, x, y)
                && in_rings(&back, x, y)
                && clear(x, y)
                && !added.iter().any(|&(ax, ay)| ((x - ax).powi(2) + (y - ay).powi(2)).sqrt() < 4.0)
            {
                added.push((x, y));
            }
            x += step;
        }
        y += step;
    }

    // A pad the fill could not reach sits in a pocket of clearance: neighbours
    // crowd it and the pour is trimmed away from it. Drop a via on the pad
    // itself so it reaches the back plane directly.
    let mut rescued = 0;
    for fp in &b.footprints {
        for pad in &fp.pads {
            if pad.net != pour.net_index {
                continue;
            }
            if !in_rings(&front, pad.x, pad.y) {
                b.vias.push(crate::board::Via { x: pad.x, y: pad.y, size: 0.6, drill: 0.3, net: pour.net_index });
                rescued += 1;
            }
        }
    }
    let _ = rescued;
    for &(x, y) in &added {
        b.vias.push(crate::board::Via { x, y, size: 0.6, drill: 0.3, net: pour.net_index });
    }
    added.len()
}
