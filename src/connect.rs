//! Connectivity: is every net actually one piece of copper?
//!
//! `drc` answers a different question. It asks whether two bits of copper are
//! too close, too thin, or too near the edge — and a board can pass every one
//! of those while a signal stops a millimetre short of its pad, because "too
//! far apart" is not a design rule violation, it is an open circuit. Routers
//! leave exactly that behind: a trace that ends in mid-air looks routed in any
//! screenshot and reads as an unconnected net in the netlist.
//!
//! So this builds the copper graph — pads, tracks, vias — and asks the only
//! question that matters: for each net, do all its pads land in one component?

use crate::board::PlacedBoard;
use crate::footprint::Layer;

/// Union-find over every piece of copper on the board.
struct Uf {
    parent: Vec<usize>,
}

impl Uf {
    fn new(n: usize) -> Uf {
        Uf { parent: (0..n).collect() }
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent[ra] = rb;
        }
    }
}

/// Distance from a point to a segment, used to decide whether a trace ends on
/// another trace rather than beside it.
fn point_seg_dist(px: f64, py: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let (dx, dy) = (x2 - x1, y2 - y1);
    let len2 = dx * dx + dy * dy;
    if len2 <= 1e-12 {
        return ((px - x1).powi(2) + (py - y1).powi(2)).sqrt();
    }
    let t = (((px - x1) * dx + (py - y1) * dy) / len2).clamp(0.0, 1.0);
    ((px - (x1 + t * dx)).powi(2) + (py - (y1 + t * dy)).powi(2)).sqrt()
}

struct Pad {
    net: usize,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    front: bool,
    back: bool,
    label: String,
}

struct Trk {
    net: usize,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    w: f64,
    layer: u8,
}

struct ViaN {
    net: usize,
    x: f64,
    y: f64,
    size: f64,
}

pub struct Unrouted {
    pub net: String,
    /// Pin names grouped by copper component. Two or more groups is an open.
    pub groups: Vec<Vec<String>>,
}

impl Unrouted {
    /// The pairs that are actually separated, as `a | b` strings.
    pub fn pairs(&self) -> Vec<String> {
        let mut out = Vec::new();
        for i in 0..self.groups.len() {
            for j in (i + 1)..self.groups.len() {
                out.push(format!("{} | {}", self.groups[i].join(","), self.groups[j].join(",")));
            }
        }
        out
    }
}

pub struct Report {
    pub checked: usize,
    /// every net's pads, grouped by copper component — the evidence behind a
    /// single pad's verdict, so a question like "is J2.15 connected" can be
    /// answered by name instead of by re-running the analysis
    pub groups: Vec<(String, Vec<Vec<String>>)>,
    pub unrouted: Vec<Unrouted>,
    /// Track ends that touch nothing: no pad, no via, no other track. A trace
    /// can be electrically fine (its net reaches every pad) and still look
    /// broken on screen because these ends stop in mid-air.
    pub dangling: Vec<(f64, f64, usize)>,
    /// Tracks read back with no net at all.
    pub orphan: usize,
}

impl Report {
    pub fn is_clean(&self) -> bool {
        self.unrouted.is_empty()
    }
}

/// Trace and via connectivity for every net.
///
/// A ground pour counts as connecting its own net. The fill is generated from
/// the netlist and every pad of that net gets a thermal or solid connection;
/// re-deriving that here would mean duplicating the zone filler. If the fill
/// failed, `drc` reports it — this check is about tracks.
pub fn check(b: &PlacedBoard) -> Report {
    let pour_net = b.pour.as_ref().map(|p| p.net_index);

    let mut pads: Vec<Pad> = Vec::new();
    for fp in &b.footprints {
        for pad in &fp.pads {
            if pad.net == 0 {
                continue;
            }
            let thru = pad.drill.is_some();
            pads.push(Pad {
                net: pad.net,
                x: pad.x,
                y: pad.y,
                w: pad.w,
                h: pad.h,
                front: thru || fp.layer == Layer::Front,
                back: thru || fp.layer == Layer::Back,
                label: format!("{}.{}", fp.reference, pad.number),
            });
        }
    }
    let tracks: Vec<Trk> = b
        .tracks
        .iter()
        .map(|t| Trk {
            net: t.net,
            x1: t.x1,
            y1: t.y1,
            x2: t.x2,
            y2: t.y2,
            w: t.width,
            layer: t.layer,
        })
        .collect();
    let vias: Vec<ViaN> = b
        .vias
        .iter()
        .map(|v| ViaN { net: v.net, x: v.x, y: v.y, size: v.size })
        .collect();

    let np = pads.len();
    let nt = tracks.len();
    let nv = vias.len();
    let mut uf = Uf::new(np + nt + nv);
    let eps = 1e-3;

    // pad <-> pad: same net, same side, overlapping. A thermal spoke can do
    // this legitimately, and a duplicate pad must not read as an open.
    for i in 0..np {
        for j in (i + 1)..np {
            if pads[i].net != pads[j].net {
                continue;
            }
            let side = (pads[i].front && pads[j].front) || (pads[i].back && pads[j].back);
            if !side {
                continue;
            }
            let overlap = (pads[i].x - pads[j].x).abs() < (pads[i].w + pads[j].w) / 2.0 + eps
                && (pads[i].y - pads[j].y).abs() < (pads[i].h + pads[j].h) / 2.0 + eps
                && (pads[i].x - pads[j].x).abs() < (pads[i].w + pads[j].w) / 2.0
                && (pads[i].y - pads[j].y).abs() < (pads[i].h + pads[j].h) / 2.0;
            if overlap {
                uf.union(i, j);
            }
        }
    }

    // pad <-> track: a track end inside the pad (grown by half the trace width,
    // which is the copper actually reaching the pad).
    for (ti, t) in tracks.iter().enumerate() {
        let ti_node = np + ti;
        for (pi, p) in pads.iter().enumerate() {
            if p.net != t.net {
                continue;
            }
            // A surface pad only meets copper on its own side. An inner-layer
            // track reaches a pad solely through a via, so it is a different
            // node here and must not be merged directly.
            let side = match t.layer {
                0 => p.front,
                3 => p.back,
                _ => false,
            };
            if !side {
                continue;
            }
            let (hx, hy) = (p.w / 2.0 + t.w / 2.0, p.h / 2.0 + t.w / 2.0);
            for (ex, ey) in [(t.x1, t.y1), (t.x2, t.y2)] {
                if (ex - p.x).abs() <= hx + eps && (ey - p.y).abs() <= hy + eps {
                    uf.union(ti_node, pi);
                    break;
                }
            }
        }
    }

    // track <-> track: end lands on the other's copper.
    for i in 0..nt {
        for j in (i + 1)..nt {
            let (a, c) = (&tracks[i], &tracks[j]);
            if a.net != c.net || a.layer != c.layer {
                continue;
            }
            let reach = (a.w + c.w) / 2.0 + eps;
            let hit = point_seg_dist(a.x1, a.y1, c.x1, c.y1, c.x2, c.y2) <= reach
                || point_seg_dist(a.x2, a.y2, c.x1, c.y1, c.x2, c.y2) <= reach
                || point_seg_dist(c.x1, c.y1, a.x1, a.y1, a.x2, a.y2) <= reach
                || point_seg_dist(c.x2, c.y2, a.x1, a.y1, a.x2, a.y2) <= reach;
            if hit {
                uf.union(np + i, np + j);
            }
        }
    }

    // via <-> track end, and via <-> pad: a via joins both sides.
    for (vi, v) in vias.iter().enumerate() {
        let vi_node = np + nt + vi;
        for (ti, t) in tracks.iter().enumerate() {
            if t.net != v.net {
                continue;
            }
            let reach = v.size / 2.0 + t.w / 2.0 + eps;
            if point_seg_dist(v.x, v.y, t.x1, t.y1, t.x2, t.y2) <= reach {
                uf.union(vi_node, np + ti);
            }
        }
        for (pi, p) in pads.iter().enumerate() {
            if p.net != v.net {
                continue;
            }
            if (v.x - p.x).abs() <= p.w / 2.0 + v.size / 2.0 + eps
                && (v.y - p.y).abs() <= p.h / 2.0 + v.size / 2.0 + eps
            {
                uf.union(vi_node, pi);
            }
        }
    }

    // The pour is one continuous plane: merge every pad of that net.
    if let Some(net) = pour_net {
        let mut first: Option<usize> = None;
        for (pi, p) in pads.iter().enumerate() {
            if p.net == net {
                match first {
                    Some(f) => uf.union(f, pi),
                    None => first = Some(pi),
                }
            }
        }
    }

    // Group each net's pads by component root.
    let mut checked = 0;
    let mut unrouted = Vec::new();
    let mut all_groups: Vec<(String, Vec<Vec<String>>)> = Vec::new();
    let mut by_net: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for (pi, p) in pads.iter().enumerate() {
        by_net.entry(p.net).or_default().push(pi);
    }
    for (net, list) in by_net {
        if list.len() < 2 {
            continue;
        }
        checked += 1;
        let mut groups: std::collections::BTreeMap<usize, Vec<String>> = Default::default();
        for &pi in &list {
            let root = uf.find(pi);
            groups.entry(root).or_default().push(pads[pi].label.clone());
        }
        {
            let mut gs: Vec<Vec<String>> = groups.values().cloned().collect();
            gs.sort();
            all_groups.push((b.nets.get(net).cloned().unwrap_or_default(), gs));
        }
        if groups.len() > 1 {
            let mut gs: Vec<Vec<String>> = groups.into_values().collect();
            gs.sort();
            let name = b.nets.get(net).cloned().unwrap_or_default();
            unrouted.push(Unrouted { net: name, groups: gs });
        }
    }
    // Which track ends are attached to something.
    let mut attached = vec![false; 2 * nt];
    for (ti, t) in tracks.iter().enumerate() {
        for (k, (ex, ey)) in [(t.x1, t.y1), (t.x2, t.y2)].iter().enumerate() {
            for p in &pads {
                let side = match t.layer {
                    0 => p.front,
                    3 => p.back,
                    _ => false,
                };
                if p.net == t.net && side
                    && (*ex - p.x).abs() <= p.w / 2.0 + t.w / 2.0 + eps
                    && (*ey - p.y).abs() <= p.h / 2.0 + t.w / 2.0 + eps
                {
                    attached[2 * ti + k] = true;
                }
            }
            for v in &vias {
                if v.net == t.net && point_seg_dist(v.x, v.y, t.x1, t.y1, t.x2, t.y2) <= v.size / 2.0 + t.w / 2.0 + eps {
                    attached[2 * ti + k] = true;
                }
            }
            for (tj, u) in tracks.iter().enumerate() {
                if tj == ti || u.net != t.net || u.layer != t.layer {
                    continue;
                }
                if point_seg_dist(*ex, *ey, u.x1, u.y1, u.x2, u.y2) <= (t.w + u.w) / 2.0 + eps {
                    attached[2 * ti + k] = true;
                }
            }
        }
    }
    let mut dangling = Vec::new();
    for (ti, t) in tracks.iter().enumerate() {
        for (k, (ex, ey)) in [(t.x1, t.y1), (t.x2, t.y2)].iter().enumerate() {
            if !attached[2 * ti + k] {
                dangling.push((*ex, *ey, t.net));
            }
        }
    }
    let orphan = tracks.iter().filter(|t| t.net == 0).count();
    Report { checked, groups: all_groups, unrouted, dangling, orphan }
}
