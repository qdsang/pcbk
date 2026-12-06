//! L2: copper pour.
//!
//! A ground pour is the difference between a board that works and a board that
//! works *and* has a return path. Doing it properly means polygon booleans —
//! subtract every foreign pad, add thermal spokes, split islands — which is a
//! problem with more edge cases than a PCB router, so this module deliberately
//! solves the narrow version:
//!
//! * one zone per side, covering the whole board inset by a margin
//! * holes for every pad that is **not** on the poured net, grown by clearance
//! * pads on the poured net are connected solid (no thermal relief)
//!
//! Solid connection is a real, legal choice: it is better electrically (lower
//! inductance) and slightly harder to hand-solder. Thermal spokes are a later
//! problem, and pretending to do them badly would be worse than not doing them.

use crate::board::PlacedBoard;

/// Parameters of a pour, parsed from the netlist.
#[derive(Debug, Clone, PartialEq)]
pub struct Pour {
    /// Net that owns the copper, usually "GND".
    pub net: String,
    /// 0-based net index in the board's net table.
    pub net_index: usize,
    /// Which sides to pour.
    pub top: bool,
    pub bottom: bool,
    /// Gap around foreign pads.
    pub clearance: f64,
    /// Gap between copper and the board edge.
    pub edge_clearance: f64,
}

impl Default for Pour {
    fn default() -> Self {
        Pour {
            net: "GND".into(),
            net_index: 0,
            top: true,
            bottom: false,
            clearance: 0.3,
            edge_clearance: 0.5,
        }
    }
}

/// A closed polygon in board coordinates (y grows downward).
pub type Poly = Vec<(f64, f64)>;

/// Outline of the poured area: the board rectangle inset by `edge_clearance`,
/// with the corner fillet reduced to match. Arcs are flattened at 8 segments
/// per quarter — at 0.1 mm resolution that is below the Gerber grid.
pub fn outline(b: &PlacedBoard, p: &Pour) -> Poly {
    let inset = p.edge_clearance;
    let (w, h) = (b.board.width, b.board.height);
    let x0 = inset;
    let y0 = inset;
    let x1 = w - inset;
    let y1 = h - inset;
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }

    let r = crate::outline::effective_radius(w, h, b.board.corner_r);
    let r = (r - inset).max(0.0);
    if r <= 0.0 {
        return vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    }

    // walk the same clockwise route as the board outline, corners replaced by
    // 8-segment chords
    const STEPS: usize = 8;
    let mut poly: Poly = Vec::new();
    poly.push((x0 + r, y0));
    poly.push((x1 - r, y0));
    let mut arc = |cx: f64, cy: f64, start_deg: f64, poly: &mut Poly| {
        for i in 1..=STEPS {
            let t = start_deg + (90.0 * i as f64 / STEPS as f64);
            let (s, c) = t.to_radians().sin_cos();
            poly.push((cx + r * c, cy + r * s));
        }
    };
    // top-right: from -90 deg to 0
    arc(x1 - r, y0 + r, -90.0, &mut poly);
    poly.push((x1, y1 - r));
    // bottom-right: 0 to 90
    arc(x1 - r, y1 - r, 0.0, &mut poly);
    poly.push((x0 + r, y1));
    // bottom-left: 90 to 180
    arc(x0 + r, y1 - r, 90.0, &mut poly);
    poly.push((x0, y0 + r));
    // top-left: 180 to 270
    arc(x0 + r, y0 + r, 180.0, &mut poly);
    poly
}

/// Pads that must be cut out of the pour: anything not on the poured net.
/// Returns the pad references plus the extra growth applied to each.
pub fn cutouts<'a>(b: &'a PlacedBoard, p: &Pour) -> Vec<&'a crate::board::AbsPad> {
    let mut out = Vec::new();
    for fp in &b.footprints {
        for pad in &fp.pads {
            if pad.net != p.net_index {
                out.push(pad);
            }
        }
    }
    out
}

/// Area of a polygon, used for reporting how much copper a pour actually adds.
pub fn area(poly: &Poly) -> f64 {
    if poly.len() < 3 {
        return 0.0;
    }
    let mut a = 0.0;
    for i in 0..poly.len() {
        let (x0, y0) = poly[i];
        let (x1, y1) = poly[(i + 1) % poly.len()];
        a += x0 * y1 - x1 * y0;
    }
    (a / 2.0).abs()
}