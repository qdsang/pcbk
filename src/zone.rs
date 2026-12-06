//! L2: copper pour.
//!
//! A ground pour is the difference between a board that works and a board that
//! works *and* has a return path. Doing it properly means polygon booleans —
//! subtract every foreign pad, add thermal spokes, split islands — which is a
//! problem with more edge cases than a PCB router, so this module deliberately
//! solves the narrow version:
//!
//! * one zone per side, covering the whole board inset by a margin
//! * holes for every pad grown by clearance, poured-net pads included
//! * pads on the poured net reconnect through four thermal spokes
//! * copper that ends up connected to nothing is found by flood fill and cut
//!   back out
//!
//! Thermal relief exists because a solid-connected ground pad on a plane sinks
//! heat from the iron fast enough that hand soldering a 0603 becomes a fight.
//! Four spokes keep the electrical path short and still leave the iron time to
//! work.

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
    /// Gap between a poured-net pad and the surrounding copper.
    pub thermal_gap: f64,
    /// Width of each of the four spokes joining a pad to the plane.
    pub thermal_width: f64,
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
            thermal_gap: 0.3,
            thermal_width: 0.4,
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
/// Spokes that join a poured-net pad to the plane. Returned as axis-aligned
/// rectangles in board coordinates: the horizontal pair plus the vertical pair,
/// each long enough to reach past the clearance ring on both sides.
/// How far a spoke has to run, measured from the pad centre, before it is
/// clear of the relief gap and the fill margin and lands on the plane.
pub fn spoke_reach(pad: &crate::board::AbsPad, p: &Pour) -> f64 {
    let (hw, hh) = (pad.w / 2.0, pad.h / 2.0);
    hw.max(hh) + p.clearance + p.thermal_gap.min(p.clearance) + 0.4
}

pub fn thermal_spokes(pad: &crate::board::AbsPad, p: &Pour) -> Vec<(f64, f64, f64, f64)> {
    let (hw, hh) = (pad.w / 2.0, pad.h / 2.0);
    // Reach past the relief *and* past the fill margin: the plane is pulled
    // back by an extra grid margin on top of the clearance, so a spoke that
    // only spans clearance + gap would barely touch the copper at all.
    let reach_x = hw + p.clearance + p.thermal_gap.min(p.clearance) + 0.3;
    let reach_y = hh + p.clearance + p.thermal_gap.min(p.clearance) + 0.3;
    let w = p.thermal_width / 2.0;
    vec![
        // horizontal: spans the pad and pokes out both sides
        (pad.x - reach_x, pad.y - w, pad.x + reach_x, pad.y + w),
        // vertical
        (pad.x - w, pad.y - reach_y, pad.x + w, pad.y + reach_y),
    ]
}

/// Pads that sit on the poured net — these are the ones that get spokes.
pub fn poured_pads<'a>(b: &'a PlacedBoard, p: &Pour) -> Vec<&'a crate::board::AbsPad> {
    let mut out = Vec::new();
    for fp in &b.footprints {
        for pad in &fp.pads {
            if pad.net == p.net_index {
                out.push(pad);
            }
        }
    }
    out
}

/// Copper left stranded by the clearance holes.
///
/// Flood fill on a 0.25 mm grid from every poured-net pad: whatever copper the
/// fill never reaches is attached to nothing and gets cut away. Returns merged
/// row runs as rectangles, which is exact enough for copper — a stranded
/// sliver only has to disappear, it does not have to be pretty.
pub fn islands(b: &PlacedBoard, p: &Pour) -> Vec<(f64, f64, f64, f64)> {
    const CELL: f64 = 0.25;
    let poly = outline(b, p);
    if poly.len() < 3 {
        return Vec::new();
    }
    let (w, h) = (b.board.width, b.board.height);
    let nx = (w / CELL).ceil() as usize;
    let ny = (h / CELL).ceil() as usize;

    // 0 = outside copper, 1 = copper, 2 = visited
    let mut grid = vec![0u8; nx * ny];
    let holes: Vec<(f64, f64, f64, f64)> = b
        .footprints
        .iter()
        .flat_map(|fp| fp.pads.iter())
        .map(|pad| {
            let g = p.clearance.max(p.thermal_gap);
            (pad.x - pad.w / 2.0 - g, pad.y - pad.h / 2.0 - g,
             pad.x + pad.w / 2.0 + g, pad.y + pad.h / 2.0 + g)
        })
        .collect();

    for j in 0..ny {
        let y = (j as f64 + 0.5) * CELL;
        for i in 0..nx {
            let x = (i as f64 + 0.5) * CELL;
            if !point_in_poly(&poly, x, y) {
                continue;
            }
            if holes.iter().any(|&(x0, y0, x1, y1)| x >= x0 && x <= x1 && y >= y0 && y <= y1) {
                continue;
            }
            grid[j * nx + i] = 1;
        }
    }

    // seeds: the pads that own the pour, plus their spokes
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for pad in poured_pads(b, p) {
        for (x0, y0, x1, y1) in thermal_spokes(pad, p) {
            let i0 = ((x0 / CELL).floor().max(0.0)) as usize;
            let i1 = ((x1 / CELL).ceil() as usize).min(nx - 1);
            let j0 = ((y0 / CELL).floor().max(0.0)) as usize;
            let j1 = ((y1 / CELL).ceil() as usize).min(ny - 1);
            for j in j0..=j1 {
                for i in i0..=i1 {
                    if grid[j * nx + i] == 1 {
                        grid[j * nx + i] = 2;
                        stack.push((i, j));
                    }
                }
            }
        }
    }

    while let Some((i, j)) = stack.pop() {
        for (di, dj) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
            let (ni, nj) = (i as i32 + di, j as i32 + dj);
            if ni < 0 || nj < 0 || ni >= nx as i32 || nj >= ny as i32 {
                continue;
            }
            let k = nj as usize * nx + ni as usize;
            if grid[k] == 1 {
                grid[k] = 2;
                stack.push((ni as usize, nj as usize));
            }
        }
    }

    // merge each row's stranded runs into one rectangle
    let mut out = Vec::new();
    for j in 0..ny {
        let mut i = 0;
        while i < nx {
            if grid[j * nx + i] != 1 {
                i += 1;
                continue;
            }
            let start = i;
            while i < nx && grid[j * nx + i] == 1 {
                i += 1;
            }
            out.push((
                start as f64 * CELL,
                j as f64 * CELL,
                i as f64 * CELL,
                (j + 1) as f64 * CELL,
            ));
        }
    }
    out
}

pub fn point_in_poly(poly: &Poly, x: f64, y: f64) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}
