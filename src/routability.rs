//! Can every pin actually leave its pad?
//!
//! This is the automated version of the question "is the placement good",
//! asked before a router ever runs. A pin is unroutable when copper walls it in
//! on all four sides — and no router can route it, on any number of layers,
//! because the first hop has to touch the pad. The two nets that kept coming
//! back `blocked` were exactly this: the pads were fine, the neighbours were in
//! the way.
//!
//! So: for every pad, probe a short escape lane out each side and report the
//! ones with nowhere to go, plus the neighbour that is closest. Run it after
//! `build` and a bad placement is a number, not a screenshot.

use crate::board::PlacedBoard;
use crate::footprint::Layer;

pub struct Pad {
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub net: usize,
    /// Side of the board. Parts on opposite sides cannot block each other.
    pub back: bool,
    /// Which footprint this pad belongs to. Two pads of the same part are
    /// spaced by the package, not by placement: the 0.75 mm between two 0603
    /// pads is where a trace actually goes, so counting a neighbour pad of the
    /// same part as a wall reports a part that is perfectly routable.
    pub fp: usize,
}

/// Half-width of a trace plus the clearance it needs: the copper a lane has to
/// be able to hold before a router can use it.
fn lane_half(clearance: f64, width: f64) -> f64 {
    width / 2.0 + clearance
}

fn gather(b: &PlacedBoard) -> Vec<Pad> {
    let mut out = Vec::new();
    for (fi, fp) in b.footprints.iter().enumerate() {
        if fp.layer != Layer::Front && fp.layer != Layer::Back {
            continue;
        }
        // A pad's size is stored in the footprint's own frame; a part rotated
        // 90 degrees has its width and height the other way round.
        let quarter = ((fp.rot / 90.0).round() as i64).rem_euclid(2) == 1;
        for pad in &fp.pads {
            let (w, h) = if quarter { (pad.h, pad.w) } else { (pad.w, pad.h) };
            out.push(Pad {
                label: format!("{}.{}", fp.reference, pad.number),
                x: pad.x,
                y: pad.y,
                w,
                h,
                net: pad.net,
                back: fp.layer == Layer::Back,
                fp: fi,
            });
        }
    }
    out
}

/// Clear gap between an axis-aligned box and a pad, 0 when they touch.
fn box_gap(x0: f64, y0: f64, x1: f64, y1: f64, c: &Pad) -> f64 {
    let dx = ((x0 + x1) / 2.0 - c.x).abs() - ((x1 - x0) / 2.0 + c.w / 2.0);
    let dy = ((y0 + y1) / 2.0 - c.y).abs() - ((y1 - y0) / 2.0 + c.h / 2.0);
    if dx <= 0.0 && dy <= 0.0 {
        return 0.0;
    }
    dx.max(0.0).hypot(dy.max(0.0))
}

pub struct Blocked {
    pub label: String,
    pub net: String,
    /// the neighbour that blocks the closest side
    pub nearest: String,
    pub gap: f64,
}

pub struct Report {
    pub pads: usize,
    pub blocked: Vec<Blocked>,
}

impl Report {
    pub fn is_clean(&self) -> bool {
        self.blocked.is_empty()
    }
}

/// `escape`: how far a trace must be able to travel before it reaches open
/// board. 0.9 mm is one trace plus a via landing zone.
/// `clearance` and `width`: design rules, used to test whether the lane is wide
/// enough for real copper rather than just empty.
pub fn run(b: &PlacedBoard, escape: f64, clearance: f64, width: f64) -> Report {
    let pads = gather(b);
    let _ = lane_half(clearance, width);
    let (bw, bh) = (b.board.width, b.board.height);

    let mut blocked = Vec::new();
    for (i, p) in pads.iter().enumerate() {
        // Four probing lanes, one per side, each as wide as the trace that would
        // run down it — not as wide as the pad. A USB-C shell has 0.5 mm pitch
        // and 0.3 mm pads: a 0.2 mm trace leaving the middle of a pad clears its
        // neighbour by 0.25 mm, which is fine, while probing the full pad width
        // would report every one of those pads as walled in.
        let boxes = [
            (p.x - p.w / 2.0 - escape, p.y - width / 2.0, p.x - p.w / 2.0, p.y + width / 2.0),
            (p.x + p.w / 2.0, p.y - width / 2.0, p.x + p.w / 2.0 + escape, p.y + width / 2.0),
            (p.x - width / 2.0, p.y - p.h / 2.0 - escape, p.x + width / 2.0, p.y - p.h / 2.0),
            (p.x - width / 2.0, p.y + p.h / 2.0, p.x + width / 2.0, p.y + p.h / 2.0 + escape),
        ];
        let mut open = 0;
        let mut nearest = (f64::MAX, String::new());
        for (k, &(x0, y0, x1, y1)) in boxes.iter().enumerate() {
            // Off the board edge counts as blocked: no copper there either.
            let edge = clearance + 0.15;
            let outside = x0 < edge || y0 < edge || x1 > bw - edge || y1 > bh - edge;
            let mut hit = outside;
            for (j, q) in pads.iter().enumerate() {
                if i == j || p.fp == q.fp || p.back != q.back {
                    continue;
                }
                let g = box_gap(x0, y0, x1, y1, q);
                if k == 0 && g < nearest.0 {
                    nearest = (g, q.label.clone());
                }
                if g < clearance {
                    hit = true;
                }
            }
            if !hit {
                open += 1;
            }
        }
        if open == 0 {
            blocked.push(Blocked {
                label: p.label.clone(),
                net: b.nets.get(p.net).cloned().unwrap_or_default(),
                nearest: nearest.1,
                gap: if nearest.0 == f64::MAX { 0.0 } else { nearest.0 },
            });
        }
    }
    Report { pads: pads.len(), blocked }
}
