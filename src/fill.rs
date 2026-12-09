//! Zone filling without KiCad.
//!
//! `build` used to emit a zone outline and leave the copper to whoever opened
//! the board — KiCad fills on load and on the `B` key. That made the last step
//! of the pipeline depend on the very program this tool exists to avoid, so the
//! fill is computed here instead and written out as `filled_polygon` entries.
//!
//! The geometry is done on a 0.2 mm grid rather than by exact polygon booleans.
//! Booleans against rounded pad shapes and arbitrary track angles mean a
//! general clipper with its own class of numerical failures; a grid with a
//! conservative margin is dumber but it cannot produce an illegal shape. The
//! cost is that the copper edge is stepped at 0.2 mm and sits a little further
//! back from obstacles than the rules require — both harmless, one visible at
//! high zoom.
//!
//! Order of operations mirrors what a person does by hand: pour the plane,
//! knock out everything foreign, put thermal spokes back on the pads that
//! belong to the net, then flood fill from those pads and delete whatever the
//! fill never reached.

use crate::board::PlacedBoard;
use crate::zone::Pour;

/// Grid pitch. 0.2 mm keeps the step below the 0.25 mm zone `min_thickness`,
/// so no rectangle is too thin for KiCad to keep.
const CELL: f64 = 0.1;

/// Extra pull-back on top of the rule clearance. The grid test is done at the
/// cell centre, so a cell that passes can still have a corner `CELL * sqrt(2)/2`
/// closer to the obstacle; this covers that with room to spare.
const MARGIN: f64 = 0.26;

/// Rings smaller than this are fragments left in corners by keep-outs, never
/// copper that carries anything.
const MIN_ISLAND_MM2: f64 = 1.0;

struct R {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl R {
    fn hit(&self, x: f64, y: f64) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }
}

/// Everything the plane has to keep away from, in the form the grid test
/// wants. Kept as data so the spoke stamp can ask the same question.
struct Blocker {
    hard: Vec<R>,
    thermal: Vec<R>,
    segs: Vec<(f64, f64, f64, f64, f64)>,
    dots: Vec<(f64, f64, f64)>,
}

impl Blocker {
    /// True when copper may not be placed at this point.
    fn hit(&self, x: f64, y: f64) -> bool {
        if self.hard.iter().any(|r| r.hit(x, y)) {
            return true;
        }
        if self.segs.iter().any(|&(x1, y1, x2, y2, r)| seg_dist(x, y, x1, y1, x2, y2) < r) {
            return true;
        }
        if self.dots.iter().any(|&(cx, cy, r)| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() < r) {
            return true;
        }
        false
    }

    /// Same question, ignoring the thermal gap: a spoke is allowed inside its
    /// own pad's relief, just not inside anyone else's copper.
    fn hit_foreign(&self, x: f64, y: f64) -> bool {
        if self.hard.iter().any(|r| r.hit(x, y)) {
            return true;
        }
        if self.segs.iter().any(|&(x1, y1, x2, y2, r)| seg_dist(x, y, x1, y1, x2, y2) < r) {
            return true;
        }
        if self.dots.iter().any(|&(cx, cy, r)| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() < r) {
            return true;
        }
        false
    }
}

fn seg_dist(px: f64, py: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let (dx, dy) = (x2 - x1, y2 - y1);
    let len2 = dx * dx + dy * dy;
    if len2 <= 1e-12 {
        return ((px - x1).powi(2) + (py - y1).powi(2)).sqrt();
    }
    let t = (((px - x1) * dx + (py - y1) * dy) / len2).clamp(0.0, 1.0);
    let (cx, cy) = (x1 + t * dx, y1 + t * dy);
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// Copper rectangles for one side of the board, already free of stranded
/// slivers. Empty when the board has no pour.
/// `layer` is the copper layer being poured, matching `Track.layer`: 0 = F.Cu,
/// 1/2 = the inner pair, 3 = B.Cu. An inner pour only sees through-hole pads —
/// a surface pad has no copper there — and the tracks routed on that layer.
pub fn fill(b: &PlacedBoard, p: &Pour, layer: u8) -> Vec<Vec<(f64, f64)>> {
    let poly = crate::zone::outline(b, p);
    if poly.len() < 3 {
        return Vec::new();
    }
    // A declared inner plane carries its own net; the outer pours carry the
    // netlist's `pour` net. Everything below (clearance, thermal spokes, seeds)
    // has to agree with that choice or the plane comes out carved by the wrong
    // owner's keep-outs.
    let target = b.plane_net(layer).unwrap_or(p.net_index);
    let (w, h) = (b.board.width, b.board.height);
    let nx = (w / CELL).ceil() as usize;
    let ny = (h / CELL).ceil() as usize;
    if nx == 0 || ny == 0 {
        return Vec::new();
    }

    // obstacles: full clearance around foreign copper, thermal gap around our
    // own pads (the spokes go back in afterwards)
    let mut hard: Vec<R> = Vec::new();
    let thermal: Vec<R> = Vec::new();
    for fp in &b.footprints {
        for pad in &fp.pads {
            // surface pads only exist on the top; through holes on both
            if layer != 0 && pad.drill.is_none() {
                continue;
            }
            let (hw, hh) = (pad.w / 2.0, pad.h / 2.0);
            if pad.net == target {
                // Solid connection. A thermal relief needs four spokes, and a
                // 0.5 mm pitch connector shell or a SOIC corner pad has no room
                // for them: the fill ends up isolated from the pad and the net
                // reads as open. Copper over copper of the same net is simply
                // connected, so the pour is allowed to swallow the pad whole.
                continue;
            } else {
                let g = p.clearance + MARGIN;
                hard.push(R { x0: pad.x - hw - g, y0: pad.y - hh - g, x1: pad.x + hw + g, y1: pad.y + hh + g });
            }
        }
    }

    // tracks and vias of other nets; the poured net's own copper is part of
    // the plane and needs no gap
    let mut segs: Vec<(f64, f64, f64, f64, f64)> = Vec::new();
    for t in &b.tracks {
        if t.layer != layer || t.net == target {
            continue;
        }
        segs.push((t.x1, t.y1, t.x2, t.y2, t.width / 2.0 + p.clearance + MARGIN));
    }
    let mut dots: Vec<(f64, f64, f64)> = Vec::new();
    for v in &b.vias {
        if v.net == target {
            continue;
        }
        dots.push((v.x, v.y, v.size / 2.0 + p.clearance + MARGIN));
    }
    // NPTH mounting holes are bare board: the plane has to keep the same
    // clearance from the hole wall as it does from any other small hole.
    for h in &b.holes {
        dots.push((h.x, h.y, h.d / 2.0 + p.clearance + MARGIN));
    }

    let blocker = Blocker { hard, thermal, segs, dots };

    // 0 = no copper, 1 = copper, 2 = reached from a poured pad
    let mut grid = vec![0u8; nx * ny];
    for j in 0..ny {
        let y = (j as f64 + 0.5) * CELL;
        for i in 0..nx {
            let x = (i as f64 + 0.5) * CELL;
            if !crate::zone::point_in_poly(&poly, x, y) {
                continue;
            }
            if blocker.thermal.iter().any(|r| r.hit(x, y)) || blocker.hit(x, y) {
                continue;
            }
            grid[j * nx + i] = 1;
        }
    }

    // copper one cell wide reads as a sliver to KiCad's DRC, which refuses to
    // keep anything thinner than the zone's min_thickness. Done before the
    // spokes go back so the thinning cannot eat a spoke down to one arm.
    strip_slivers(&mut grid, nx, ny);

    // Put the spokes back: they cross their own thermal gap by design, but the
    // old version stamped them blind, and a spoke that ran into a neighbouring
    // net's track put copper inside its clearance. Every cell is now checked
    // against foreign copper only.
    for pad in crate::zone::poured_pads(b, p, target) {
        for (x0, y0, x1, y1) in crate::zone::thermal_spokes(pad, p) {
            stamp(&mut grid, nx, ny, x0, y0, x1, y1, &blocker);
        }
    }

    let seeds = seed_cells(b, p, target, nx, ny, layer);
    prune(&mut grid, nx, ny, &seeds);

    // Sealed voids. A pad in the middle of the plane is enclosed by its own
    // clearance, and a single closed ring cannot describe a region with a hole
    // in it — KiCad stores fills fractured, with a zero-width cut. This writes
    // a cut of one cell instead, from every enclosed void to the nearest
    // outside copper, so all rings come out simply connected. One cell is
    // below what a fabricator resolves, and the plane stays one net on both
    // sides of the cut.
    carve_voids(&mut grid, nx, ny);

    // cutting corridors can strand a piece; drop whatever no longer touches a
    // pad of the net
    prune(&mut grid, nx, ny, &seeds);

    // A corner sliver between a mounting hole's keep-out and the board edge is
    // copper as far as the flood is concerned, but it touches nothing, so every
    // DRC reports it as an isolated island. Drop rings too small to be useful.
    contours(&grid, nx, ny)
        .into_iter()
        .filter(|ring| ring_area(ring) >= MIN_ISLAND_MM2)
        .collect()
}

/// Shoelace area, in mm².
fn ring_area(ring: &[(f64, f64)]) -> f64 {
    if ring.len() < 3 {
        return 0.0;
    }
    let mut a = 0.0;
    for i in 0..ring.len() {
        let (x1, y1) = ring[i];
        let (x2, y2) = ring[(i + 1) % ring.len()];
        a += x1 * y2 - x2 * y1;
    }
    (a / 2.0).abs()
}

/// Open a corridor from every enclosed void out to the board edge.
fn carve_voids(grid: &mut [u8], nx: usize, ny: usize) {
    let outside = |grid: &[u8], i: usize, j: usize| grid[j * nx + i] == 0;

    loop {
        // flood the outside of the copper
        let mut reach = vec![false; nx * ny];
        let mut stack: Vec<usize> = Vec::new();
        for i in 0..nx {
            for j in [0, ny - 1] {
                let k = j * nx + i;
                if outside(grid, i, j) && !reach[k] {
                    reach[k] = true;
                    stack.push(k);
                }
            }
        }
        for j in 0..ny {
            for i in [0, nx - 1] {
                let k = j * nx + i;
                if outside(grid, i, j) && !reach[k] {
                    reach[k] = true;
                    stack.push(k);
                }
            }
        }
        while let Some(k) = stack.pop() {
            let (i, j) = (k % nx, k / nx);
            for (di, dj) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let (a, b) = (i as i32 + di, j as i32 + dj);
                if a < 0 || b < 0 || a >= nx as i32 || b >= ny as i32 {
                    continue;
                }
                let kk = b as usize * nx + a as usize;
                if grid[kk] == 0 && !reach[kk] {
                    reach[kk] = true;
                    stack.push(kk);
                }
            }
        }

        // first cell that is empty but unreachable: the seed of a sealed void
        let seed = (0..nx * ny).find(|&k| grid[k] == 0 && !reach[k]);
        let Some(seed) = seed else { return };

        // breadth-first through copper, looking for the reachable side
        let mut prev = vec![usize::MAX; nx * ny];
        let mut queue: Vec<usize> = vec![seed];
        prev[seed] = seed;
        let mut hit = usize::MAX;
        let mut head = 0;
        while head < queue.len() && hit == usize::MAX {
            let k = queue[head];
            head += 1;
            let (i, j) = (k % nx, k / nx);
            for (di, dj) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let (a, b) = (i as i32 + di, j as i32 + dj);
                if a < 0 || b < 0 || a >= nx as i32 || b >= ny as i32 {
                    continue;
                }
                let kk = b as usize * nx + a as usize;
                if prev[kk] != usize::MAX {
                    continue;
                }
                if reach[kk] {
                    prev[kk] = k;
                    hit = kk;
                    break;
                }
                prev[kk] = k;
                queue.push(kk);
            }
        }
        if hit == usize::MAX {
            // nothing reachable: leave it, the island pass will drop it
            grid[seed] = 1;
            continue;
        }

        // walk back and clear the corridor
        let mut k = hit;
        while k != seed {
            if grid[k] != 0 {
                grid[k] = 0;
            }
            k = prev[k];
        }
        grid[seed] = 0;
    }
}


fn stamp(grid: &mut [u8], nx: usize, ny: usize, x0: f64, y0: f64, x1: f64, y1: f64, blocker: &Blocker) {
    let i0 = (x0 / CELL).floor().max(0.0) as usize;
    let i1 = ((x1 / CELL).ceil() as usize).min(nx.saturating_sub(1));
    let j0 = (y0 / CELL).floor().max(0.0) as usize;
    let j1 = ((y1 / CELL).ceil() as usize).min(ny.saturating_sub(1));
    for j in j0..=j1 {
        let y = (j as f64 + 0.5) * CELL;
        for i in i0..=i1 {
            let x = (i as f64 + 0.5) * CELL;
            if blocker.hit_foreign(x, y) {
                continue;
            }
            grid[j * nx + i] = 1;
        }
    }
}

/// Trace the boundary of the filled grid into closed rings, one per connected
/// region plus one per hole inside it.
///
/// Why not rectangles: KiCad decides `isolated_copper` per stored polygon, not
/// on the union of them, so 846 one-cell rectangles turn into hundreds of
/// "islands" that are electrically one plane. A single ring per region is what
/// KiCad itself writes, and it is also far smaller.
pub fn contours(grid: &[u8], nx: usize, ny: usize) -> Vec<Vec<(f64, f64)>> {
    use std::collections::HashMap;

    let solid = |i: i32, j: i32| -> bool {
        i >= 0 && j >= 0 && (i as usize) < nx && (j as usize) < ny && grid[j as usize * nx + i as usize] != 0
    };

    // directed boundary edges, copper kept on the right; coordinates are grid
    // vertices, so a cell (i,j) spans (i,j)..(i+1,j+1)
    let mut next: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    for j in 0..ny as i32 {
        for i in 0..nx as i32 {
            if !solid(i, j) {
                continue;
            }
            let mut add = |a: (i32, i32), b: (i32, i32)| {
                next.entry(a).or_default().push(b);
            };
            if !solid(i, j - 1) {
                add((i, j), (i + 1, j));
            }
            if !solid(i + 1, j) {
                add((i + 1, j), (i + 1, j + 1));
            }
            if !solid(i, j + 1) {
                add((i + 1, j + 1), (i, j + 1));
            }
            if !solid(i - 1, j) {
                add((i, j + 1), (i, j));
            }
        }
    }

    let dir_of = |a: (i32, i32), b: (i32, i32)| -> i32 {
        match (b.0 - a.0, b.1 - a.1) {
            (1, 0) => 0,
            (0, 1) => 1,
            (-1, 0) => 2,
            _ => 3,
        }
    };

    // Walk every boundary edge exactly once. Each step removes the edge it
    // used, otherwise the same outline gets traced again from the next vertex
    // on it and the board ends up with hundreds of duplicate rings.
    let mut rings: Vec<Vec<(i32, i32)>> = Vec::new();
    let mut starts: Vec<(i32, i32)> = next.keys().copied().collect();
    starts.sort();
    for start in starts {
        loop {
            let Some(out) = next.get_mut(&start).and_then(|v| if v.is_empty() { None } else { Some(v.remove(0)) }) else {
                break;
            };
            let mut ring: Vec<(i32, i32)> = vec![start];
            let mut cur = start;
            let mut step = out;
            let mut closed = false;
            loop {
                ring.push(step);
                if step == start {
                    closed = true;
                    break;
                }
                let d = dir_of(cur, step);
                let mut chosen = None;
                for k in [1, 0, 3, 2] {
                    let want = (d + k) % 4;
                    if let Some(v) = next.get_mut(&step) {
                        if let Some(pos) = v.iter().position(|c| dir_of(step, *c) == want) {
                            chosen = Some(v.remove(pos));
                            break;
                        }
                    }
                }
                match chosen {
                    Some(n) => {
                        cur = step;
                        step = n;
                    }
                    None => break,
                }
            }
            if closed && ring.len() >= 4 {
                rings.push(ring);
            }
        }
    }

    // drop repeated vertices and collinear runs
    let mut out = Vec::new();
    for r in rings {
        let mut pts: Vec<(i32, i32)> = Vec::new();
        for p in r {
            if pts.last() == Some(&p) {
                continue;
            }
            pts.push(p);
        }
        let mut simp: Vec<(i32, i32)> = Vec::new();
        let n = pts.len();
        for i in 0..n {
            let a = pts[(i + n - 1) % n];
            let b = pts[i];
            let c = pts[(i + 1) % n];
            let cross = (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0);
            if cross != 0 {
                simp.push(b);
            }
        }
        if simp.len() >= 3 {
            let ring: Vec<(f64, f64)> =
                simp.into_iter().map(|(x, y)| (x as f64 * CELL, y as f64 * CELL)).collect();
            out.push(simplify_ring(&ring, SIMPLIFY));
        }
    }
    out
}

/// Grid cells that belong to the poured net's pads, used as flood seeds.
fn seed_cells(b: &PlacedBoard, p: &Pour, target: usize, nx: usize, ny: usize, layer: u8) -> Vec<usize> {
    let mut out = Vec::new();
    for pad in crate::zone::poured_pads(b, p, target) {
        for (x0, y0, x1, y1) in crate::zone::thermal_spokes(pad, p) {
            let i0 = (x0 / CELL).floor().max(0.0) as usize;
            let i1 = ((x1 / CELL).ceil() as usize).min(nx.saturating_sub(1));
            let j0 = (y0 / CELL).floor().max(0.0) as usize;
            let j1 = ((y1 / CELL).ceil() as usize).min(ny.saturating_sub(1));
            for j in j0..=j1 {
                for i in i0..=i1 {
                    out.push(j * nx + i);
                }
            }
        }
    }
    // An inner-layer plane has no pads of its own to start from — every
    // surface pad lives on an outer layer — so the stitching vias are the only
    // copper that reaches it. Without them the flood never starts and the
    // plane comes out empty.
    if layer == 1 || layer == 2 {
        for v in b.vias.iter().filter(|v| v.net == target) {
            let i0 = ((v.x - 0.5) / CELL).floor().max(0.0) as usize;
            let i1 = (((v.x + 0.5) / CELL).ceil() as usize).min(nx.saturating_sub(1));
            let j0 = ((v.y - 0.5) / CELL).floor().max(0.0) as usize;
            let j1 = (((v.y + 0.5) / CELL).ceil() as usize).min(ny.saturating_sub(1));
            for j in j0..=j1 {
                for i in i0..=i1 {
                    out.push(j * nx + i);
                }
            }
        }
    }
    out
}

/// Keep only copper reachable from a seed, walking 4-connected.
/// Copper that no seed reaches is an island. KiCad drops them all; a plane
/// with a 20 mm² hole under a module is worse than one floating patch, and a
/// fabricator sees the hole. Islands at or above `MIN_ISLAND` (mm²) are kept.
const MIN_ISLAND: f64 = 25.0;

fn prune(grid: &mut [u8], nx: usize, ny: usize, seeds: &[usize]) {
    let mut seen = vec![false; nx * ny];
    let mut stack: Vec<usize> = Vec::new();
    for &k in seeds {
        if grid[k] != 0 && !seen[k] {
            seen[k] = true;
            stack.push(k);
        }
    }
    while let Some(k) = stack.pop() {
        let (i, j) = (k % nx, k / nx);
        for (di, dj) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
            let (a, b) = (i as i32 + di, j as i32 + dj);
            if a < 0 || b < 0 || a >= nx as i32 || b >= ny as i32 {
                continue;
            }
            let kk = b as usize * nx + a as usize;
            if grid[kk] != 0 && !seen[kk] {
                seen[kk] = true;
                stack.push(kk);
            }
        }
    }
    // Second pass over what the seeds did not reach: label each island and
    // keep the ones big enough to be worth copper.
    let mut island = vec![0u32; nx * ny];
    let mut next = 0u32;
    let mut areas: Vec<usize> = vec![0];
    let min_cells = (MIN_ISLAND / (CELL * CELL)).round() as usize;
    for k in 0..nx * ny {
        if grid[k] == 0 || seen[k] || island[k] != 0 {
            continue;
        }
        next += 1;
        island[k] = next;
        let mut count = 0usize;
        stack.clear();
        stack.push(k);
        while let Some(c) = stack.pop() {
            count += 1;
            let (i, j) = (c % nx, c / nx);
            for (di, dj) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let (a, b) = (i as i32 + di, j as i32 + dj);
                if a < 0 || b < 0 || a >= nx as i32 || b >= ny as i32 {
                    continue;
                }
                let kk = b as usize * nx + a as usize;
                if grid[kk] != 0 && !seen[kk] && island[kk] == 0 {
                    island[kk] = next;
                    stack.push(kk);
                }
            }
        }
        areas.push(count);
    }
    for k in 0..nx * ny {
        if grid[k] != 0 && !seen[k] {
            let id = island[k] as usize;
            if id != 0 && areas.get(id).copied().unwrap_or(0) < min_cells {
                grid[k] = 0;
            }
        }
    }
}

/// Delete copper that is only one cell thick. A 0.2 mm ribbon is under the
/// zone's 0.25 mm min_thickness and DRC reports it as a sliver; the plane does
/// not need those threads, and whatever hung off them alone goes in `prune`.
/// Grid boundaries are staircases: a 45-degree trace or a round pad clearance
/// comes out as a run of one-cell right angles, which reads as a sawblade at
/// any zoom. Douglas-Peucker collapses each staircase into the line it was
/// approximating. The tolerance stays under `MARGIN`, so the straightened edge
/// can never reach into the clearance it was cut for.
const SIMPLIFY: f64 = 0.10;

fn simplify_ring(ring: &[(f64, f64)], tol: f64) -> Vec<(f64, f64)> {
    if ring.len() <= 4 {
        return ring.to_vec();
    }
    // split at the vertex farthest from the first one so both halves are
    // well-conditioned for an open-polyline pass
    let (x0, y0) = ring[0];
    let mut far = 0;
    let mut best = 0.0;
    for (i, (x, y)) in ring.iter().enumerate() {
        let d = (x - x0).powi(2) + (y - y0).powi(2);
        if d > best {
            best = d;
            far = i;
        }
    }
    let mut a: Vec<(f64, f64)> = rdp(&ring[..=far], tol);
    let mut b: Vec<(f64, f64)> = rdp(&ring[far..], tol);
    a.pop();
    b.pop();
    let mut out = a;
    out.extend(b);
    if out.len() < 3 {
        ring.to_vec()
    } else {
        out
    }
}

fn rdp(pts: &[(f64, f64)], tol: f64) -> Vec<(f64, f64)> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    let mut idx = 0;
    let mut worst = 0.0;
    for (i, p) in pts.iter().enumerate().take(pts.len() - 1).skip(1) {
        let d = if len < 1e-12 {
            ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt()
        } else {
            ((dx * (a.1 - p.1) - (a.0 - p.0) * dy) / len).abs()
        };
        if d > worst {
            worst = d;
            idx = i;
        }
    }
    if worst <= tol {
        return vec![a, b];
    }
    let mut left = rdp(&pts[..=idx], tol);
    let right = rdp(&pts[idx..], tol);
    left.pop();
    left.extend(right);
    left
}

fn solid_at(grid: &[u8], nx: usize, ny: usize, i: i32, j: i32) -> bool {
    i >= 0 && j >= 0 && (i as usize) < nx && (j as usize) < ny && grid[j as usize * nx + i as usize] != 0
}

fn strip_slivers(grid: &mut [u8], nx: usize, ny: usize) {
    macro_rules! solid {
        ($i:expr, $j:expr) => {
            solid_at(grid, nx, ny, $i, $j)
        };
    }
    // Two passes: a straight ribbon, then the staircase-diagonal ribbon that
    // survives the first test. A cell whose 3x3 neighbourhood holds four or
    // fewer copper cells is a throat, not area.
    for _ in 0..3 {
        let mut kill = vec![false; nx * ny];
        for j in 0..ny as i32 {
            for i in 0..nx as i32 {
                if !solid!(i, j) {
                    continue;
                }
                let vert = !solid!(i, j - 1) && !solid!(i, j + 1);
                let horz = !solid!(i - 1, j) && !solid!(i + 1, j);
                let mut around = 0;
                for dj in -1..=1 {
                    for di in -1..=1 {
                        if solid!(i + di, j + dj) {
                            around += 1;
                        }
                    }
                }
                if vert || horz || around <= 5 {
                    kill[j as usize * nx + i as usize] = true;
                }
            }
        }
        let mut n = 0;
        for (k, v) in kill.iter().enumerate() {
            if *v {
                grid[k] = 0;
                n += 1;
            }
        }
        if n == 0 {
            break;
        }
    }
}
