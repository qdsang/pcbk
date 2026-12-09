//! L3: manufacturing output — RS-274X Gerber and Excellon drill.
//!
//! Conventions matched to KiCad 8's own exporter so the files drop into the same
//! fab pipeline:
//!   * 4.6 fixed-point, millimetres, leading zeros omitted
//!   * Gerber Y axis is inverted relative to KiCad's Y-down board coordinates
//!   * rounded pads use the `RoundRect` aperture macro (same parameter order)
//!
//! Determinism: no timestamps are emitted that change between runs.

use crate::board::{AbsPad, PlacedBoard, PlacedFp};
use crate::footprint::PadShape;
use std::collections::BTreeMap;

/// Scale factor for 4.6 format.
const SCALE: f64 = 1_000_000.0;
/// Fixed instead of "now", so two runs produce identical bytes.
const GEN_DATE: &str = "2026-01-01T00:00:00+00:00";

/// Export options. `mask_expand` is the solder-mask opening around each pad;
/// fab houses generally want 0.05–0.1 mm so the mask does not encroach on the
/// copper after registration error.
#[derive(Debug, Clone)]
pub struct Opts {
    pub mask_expand: f64,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { mask_expand: 0.05 }
    }
}

fn gx(v: f64) -> i64 {
    (v * SCALE).round() as i64
}
fn gy(v: f64) -> i64 {
    // Gerber's Y grows upward; KiCad's board Y grows downward.
    -((v * SCALE).round() as i64)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    FCu,
    In1Cu,
    In2Cu,
    BCu,
    FMask,
    BMask,
    FPaste,
    Silk,
    Edge,
}

impl Layer {
    pub fn file_suffix(&self) -> &'static str {
        match self {
            Layer::FCu => "F_Cu.gtl",
            Layer::In1Cu => "In1_Cu.g2",
            Layer::In2Cu => "In2_Cu.g3",
            Layer::BCu => "B_Cu.gbl",
            Layer::FMask => "F_Mask.gts",
            Layer::BMask => "B_Mask.gbs",
            Layer::FPaste => "F_Paste.gtp",
            Layer::Silk => "F_Silkscreen.gto",
            Layer::Edge => "Edge_Cuts.gm1",
        }
    }
    fn file_function(&self, layers: u8) -> &'static str {
        match self {
            Layer::FCu => "Copper,L1,Top",
            Layer::In1Cu => "Copper,L2,Inr",
            Layer::In2Cu => "Copper,L3,Inr",
            Layer::BCu => {
                if layers >= 4 {
                    "Copper,L4,Bot"
                } else {
                    "Copper,L2,Bot"
                }
            }
            Layer::FMask => "Soldermask,Top",
            Layer::BMask => "Soldermask,Bot",
            Layer::FPaste => "Paste,Top",
            Layer::Silk => "Legend,Top",
            Layer::Edge => "Profile,NP",
        }
    }
    fn is_copper(&self) -> bool {
        matches!(self, Layer::FCu | Layer::In1Cu | Layer::In2Cu | Layer::BCu)
    }
    /// Copper stack position, matching `Track.layer`.
    fn cu_index(&self) -> Option<u8> {
        match self {
            Layer::FCu => Some(0),
            Layer::In1Cu => Some(1),
            Layer::In2Cu => Some(2),
            Layer::BCu => Some(3),
            _ => None,
        }
    }
}

/// One aperture definition, keyed by its canonical description.
#[derive(Debug, Clone)]
enum Aperture {
    Circle(f64),
    Rect(f64, f64),
    Oval(f64, f64),
    RoundRect { w: f64, h: f64, r: f64 },
}

impl Aperture {
    fn key(&self) -> String {
        match self {
            Aperture::Circle(d) => format!("C{:.4}", d),
            Aperture::Rect(w, h) => format!("R{:.4}x{:.4}", w, h),
            Aperture::Oval(w, h) => format!("O{:.4}x{:.4}", w, h),
            Aperture::RoundRect { w, h, r } => format!("RR{:.4}x{:.4}x{:.4}", w, h, r),
        }
    }
}

fn pad_aperture(p: &AbsPad, expand: f64) -> Aperture {
    let w = p.w + expand * 2.0;
    let h = p.h + expand * 2.0;
    match p.shape {
        PadShape::Circle => Aperture::Circle(w.min(h)),
        PadShape::Oval => Aperture::Oval(w, h),
        PadShape::Rect => Aperture::Rect(w, h),
        PadShape::RoundRect => {
            // KiCad uses rratio 0.25 on the smaller dimension; cap at half the
            // short side so a degenerate pad cannot produce a negative body.
            let r = (0.25 * w.min(h)).min(w / 2.0).min(h / 2.0);
            Aperture::RoundRect { w, h, r }
        }
    }
}

fn round_rect_macro() -> &'static str {
    "%AMRoundRect*\n\
0 Rectangle with rounded corners*\n\
0 $1 Rounding radius*\n\
0 $2 $3 $4 $5 $6 $7 $8 $9 X,Y pos of 4 corners*\n\
0 Add a 4 corners polygon primitive as box body*\n\
4,1,4,$2,$3,$4,$5,$6,$7,$8,$9,$2,$3,0*\n\
0 Add four circle primitives for the rounded corners*\n\
1,1,$1+$1,$2,$3*\n\
1,1,$1+$1,$4,$5*\n\
1,1,$1+$1,$6,$7*\n\
1,1,$1+$1,$8,$9*\n\
0 Add four rect primitives between the rounded corners*\n\
20,1,$1+$1,$2,$3,$4,$5,0*\n\
20,1,$1+$1,$4,$5,$6,$7,0*\n\
20,1,$1+$1,$6,$7,$8,$9,0*\n\
20,1,$1+$1,$8,$9,$2,$3,0*%\n"
}

fn aperture_def(dcode: usize, a: &Aperture) -> String {
    match a {
        Aperture::Circle(d) => format!("%ADD{code}C,{:.6}*%\n", d, code = dcode),
        Aperture::Rect(w, h) => format!("%ADD{code}R,{:.6}X{:.6}*%\n", w, h, code = dcode),
        Aperture::Oval(w, h) => format!("%ADD{code}O,{:.6}X{:.6}*%\n", w, h, code = dcode),
        Aperture::RoundRect { w, h, r } => {
            // inverse of the macro: corners sit inward by the radius
            let cx = w / 2.0 - r;
            let cy = h / 2.0 - r;
            let nx = -cx;
            let ny = -cy;
            format!(
                "%ADD{code}RoundRect,{r:.6}X{nx:.6}X{ny:.6}X{cx:.6}X{ny:.6}X{cx:.6}X{cy:.6}X{nx:.6}X{cy:.6}X0*%\n",
                code = dcode,
                r = r,
                cx = cx,
                cy = cy,
                nx = nx,
                ny = ny
            )
        }
    }
}

fn header(layer: Layer, layers: u8, has_macro: bool) -> String {
    let mut s = String::new();
    s.push_str("%TF.GenerationSoftware,pcbk,pcbk,0.1*%\n");
    s.push_str(&format!("%TF.CreationDate,{}*%\n", GEN_DATE));
    s.push_str(&format!(
        "%TF.FileFunction,{}*%\n",
        layer.file_function(layers)
    ));
    s.push_str("%TF.FilePolarity,Positive*%\n");
    s.push_str("%FSLAX46Y46*%\n");
    s.push_str("%MOMM*%\n");
    s.push_str("%LPD*%\n");
    s.push_str("G01*\n");
    if has_macro {
        s.push_str(round_rect_macro());
    }
    s
}

/// Is a pour requested on this layer?
fn pour_on(pcb: &PlacedBoard, layer: Layer) -> bool {
    match (&pcb.pour, layer) {
        (Some(p), Layer::FCu) => p.top,
        (Some(p), Layer::BCu) => p.bottom,
        // A four-layer board's inner 1 is the ground plane. Inner 2 stays
        // signal so the router has somewhere to cross the board.
        (Some(_), Layer::In1Cu) => pcb.board.layers >= 4 && pcb.plane_net(1).is_some(),
        (Some(_), Layer::In2Cu) => pcb.board.layers >= 4 && pcb.plane_net(2).is_some(),
        _ => false,
    }
}

/// Collect the pads that belong on a given layer, in a stable order.
fn pads_for(b: &PlacedBoard, layer: Layer) -> Vec<&AbsPad> {
    let mut out: Vec<&AbsPad> = Vec::new();
    for fp in &b.footprints {
        for p in &fp.pads {
            let include = match layer {
                Layer::FCu => true,
                Layer::In1Cu | Layer::In2Cu | Layer::BCu => p.drill.is_some(),
                Layer::FMask => true,
                Layer::BMask => p.drill.is_some(),
                Layer::FPaste => p.drill.is_none(),
                Layer::Silk | Layer::Edge => false,
            };
            if include {
                out.push(p);
            }
        }
    }
    out
}

#[allow(dead_code)]
pub fn render(pcb: &PlacedBoard, layer: Layer) -> String {
    render_with(pcb, layer, &Opts::default())
}

pub fn render_with(pcb: &PlacedBoard, layer: Layer, opts: &Opts) -> String {
    let pads = pads_for(pcb, layer);
    let expand = if matches!(layer, Layer::FMask | Layer::BMask) {
        opts.mask_expand
    } else {
        0.0
    };

    // assign aperture codes deterministically (BTreeMap keeps ordering stable)
    let mut apertures: BTreeMap<String, (usize, Aperture)> = BTreeMap::new();
    let mut next_code = 10usize;
    // outline layers draw with a plain round pen instead of pad apertures
    if matches!(layer, Layer::Silk | Layer::Edge) {
        let pen = if layer == Layer::Edge { 0.10 } else { 0.15 };
        let a = Aperture::Circle(pen);
        apertures.insert(a.key(), (10, a));
        // silk and edge layers allocate nothing else: every stroke uses D10
    } else {
        for p in &pads {
            let a = pad_aperture(p, expand);
            let k = a.key();
            if !apertures.contains_key(&k) {
                apertures.insert(k, (next_code, a));
                next_code += 1;
            }
        }
        if layer.is_copper() {
            let cu = layer.cu_index();
            for t in pcb.tracks.iter().filter(|t| Some(t.layer) == cu) {
                let a = Aperture::Circle(t.width);
                let k = a.key();
                if !apertures.contains_key(&k) {
                    apertures.insert(k, (next_code, a));
                    next_code += 1;
                }
            }
            for v in &pcb.vias {
                let a = Aperture::Circle(v.size);
                let k = a.key();
                if !apertures.contains_key(&k) {
                    apertures.insert(k, (next_code, a));
                    next_code += 1;
                }
            }
        }
        // a pour needs every clearance ring defined up front, poured-net pads
        // included (they get the narrower thermal gap), plus the spoke bars
        if pour_on(pcb, layer) {
            if let Some(pour) = &pcb.pour {
                for p in &pads {
                    let g = if p.net == pour.net_index { pour.thermal_gap } else { pour.clearance };
                    let a = pad_aperture(p, g);
                    let k = a.key();
                    if !apertures.contains_key(&k) {
                        apertures.insert(k, (next_code, a));
                        next_code += 1;
                    }
                }
                for p in pads.iter().filter(|p| p.net == pour.net_index) {
                    for (x0, y0, x1, y1) in crate::zone::thermal_spokes(p, pour) {
                        let a = Aperture::Rect(x1 - x0, y1 - y0);
                        let k = a.key();
                        if !apertures.contains_key(&k) {
                            apertures.insert(k, (next_code, a));
                            next_code += 1;
                        }
                    }
                }
                // Foreign copper on the same layer has to be erased from the
                // flood image too. The zone fill carves it out; skipping it
                // here put every signal track on top of the plane, which is a
                // short across the whole net.
                let cu = layer.cu_index();
                for t in pcb.tracks.iter().filter(|t| Some(t.layer) == cu && t.net != pour.net_index) {
                    let a = Aperture::Circle(t.width + 2.0 * pour.clearance);
                    let k = a.key();
                    if !apertures.contains_key(&k) {
                        apertures.insert(k, (next_code, a));
                        next_code += 1;
                    }
                }
                for v in pcb.vias.iter().filter(|v| v.net != pour.net_index) {
                    let a = Aperture::Circle(v.size + 2.0 * pour.clearance);
                    let k = a.key();
                    if !apertures.contains_key(&k) {
                        apertures.insert(k, (next_code, a));
                        next_code += 1;
                    }
                }
            }
        }
    }
    let has_macro = apertures
        .values()
        .any(|(_, a)| matches!(a, Aperture::RoundRect { .. }));

    let mut s = header(layer, pcb.board.layers, has_macro);
    for (_, (code, a)) in &apertures {
        s.push_str(&aperture_def(*code, a));
    }
    s.push_str("G04 APERTURE END LIST*\n");

    // ground pour: one region for the copper, then negative apertures for the
    // gaps. Negative polarity keeps the outline a single closed polygon, which
    // every Gerber reader handles; the alternative (splitting the polygon into
    // hole-free pieces) needs a full boolean library.
    //
    // Order matters: a negative flash erases everything under it, pads included.
    // So the pour goes down first, the holes are cut, and the pads are drawn
    // afterwards by the aperture loop below.
    if pour_on(pcb, layer) {
        if let Some(pour) = &pcb.pour {
            let poly = crate::zone::outline(pcb, pour);
            if poly.len() >= 3 {
                s.push_str("%LPD*%\nG36*\n");
                for (i, (x, y)) in poly.iter().enumerate() {
                    s.push_str(&format!(
                        "X{}Y{}{}*\n",
                        gx(*x), gy(*y),
                        if i == 0 { "D02" } else { "D01" }
                    ));
                }
                s.push_str(&format!("X{}Y{}D01*\nG37*\n", gx(poly[0].0), gy(poly[0].1)));

                // Cut every pad's ring — the poured net too, which is what
                // creates the thermal gap.
                s.push_str("%LPC*%\n");
                for p in &pads {
                    let g = if p.net == pour.net_index { pour.thermal_gap } else { pour.clearance };
                    let a = pad_aperture(p, g);
                    if let Some((code, _)) = apertures.get(&a.key()) {
                        s.push_str(&format!("D{}*\nX{}Y{}D03*\n", code, gx(p.x), gy(p.y)));
                    }
                }

                // Same-layer foreign copper: tracks and vias are painted out
                // at track width plus the rule clearance on both sides.
                if let Some(cu) = layer.cu_index() {
                    s.push_str("%LPC*%\n");
                    for t in pcb.tracks.iter().filter(|t| Some(t.layer) == Some(cu) && t.net != pour.net_index) {
                        let a = Aperture::Circle(t.width + 2.0 * pour.clearance);
                        if let Some((code, _)) = apertures.get(&a.key()) {
                            s.push_str(&format!(
                                "D{}*\nX{}Y{}D02*\nX{}Y{}D01*\n",
                                code, gx(t.x1), gy(t.y1), gx(t.x2), gy(t.y2)
                            ));
                        }
                    }
                    for v in pcb.vias.iter().filter(|v| v.net != pour.net_index) {
                        let a = Aperture::Circle(v.size + 2.0 * pour.clearance);
                        if let Some((code, _)) = apertures.get(&a.key()) {
                            s.push_str(&format!("D{}*\nX{}Y{}D03*\n", code, gx(v.x), gy(v.y)));
                        }
                    }
                }

                // Copper the flood fill never reached is attached to nothing.
                let islands = crate::zone::islands(pcb, pour);
                for (x0, y0, x1, y1) in &islands {
                    s.push_str("G36*\n");
                    s.push_str(&format!("X{}Y{}D02*\n", gx(*x0), gy(*y0)));
                    s.push_str(&format!("X{}Y{}D01*\n", gx(*x1), gy(*y0)));
                    s.push_str(&format!("X{}Y{}D01*\n", gx(*x1), gy(*y1)));
                    s.push_str(&format!("X{}Y{}D01*\n", gx(*x0), gy(*y1)));
                    s.push_str(&format!("X{}Y{}D01*\nG37*\n", gx(*x0), gy(*y0)));
                }

                // Spokes go back in positive mode so they survive into the
                // final image; the pad flashes below land on top of them.
                s.push_str("%LPD*%\n");
                for p in pads.iter().filter(|p| p.net == pour.net_index) {
                    for (x0, y0, x1, y1) in crate::zone::thermal_spokes(p, pour) {
                        let a = Aperture::Rect(x1 - x0, y1 - y0);
                        if let Some((code, _)) = apertures.get(&a.key()) {
                            s.push_str(&format!(
                                "D{}*\nX{}Y{}D03*\n",
                                code,
                                gx((x0 + x1) / 2.0),
                                gy((y0 + y1) / 2.0)
                            ));
                        }
                    }
                }
                let _ = islands.len();
            }
        }
    }

    // routed copper: tracks and vias. Drawn after the pour (its LPC holes would
    // otherwise erase them) and before the pad flashes, so a track that stops
    // at a pad is covered by it instead of stopping visibly short.
    if layer.is_copper() {
        let cu = layer.cu_index();
        let mut last = 0usize;
        for t in pcb.tracks.iter().filter(|t| Some(t.layer) == cu) {
            let a = Aperture::Circle(t.width);
            if let Some((code, _)) = apertures.get(&a.key()) {
                if *code != last {
                    s.push_str(&format!("D{}*\n", code));
                    last = *code;
                }
                s.push_str(&format!(
                    "X{}Y{}D02*\nX{}Y{}D01*\n",
                    gx(t.x1), gy(t.y1), gx(t.x2), gy(t.y2)
                ));
            }
        }
        for v in &pcb.vias {
            let a = Aperture::Circle(v.size);
            if let Some((code, _)) = apertures.get(&a.key()) {
                if *code != last {
                    s.push_str(&format!("D{}*\n", code));
                    last = *code;
                }
                s.push_str(&format!("X{}Y{}D03*\n", gx(v.x), gy(v.y)));
            }
        }
    }

    // group flashes by aperture so the pen only switches when needed
    for (key, (code, _)) in &apertures {
        s.push_str(&format!("D{}*\n", code));
        for p in &pads {
            if &pad_aperture(p, expand).key() != key {
                continue;
            }
            s.push_str(&format!("X{}Y{}D03*\n", gx(p.x), gy(p.y)));
        }
    }

    // silkscreen: part outlines plus reference designators
    if layer == Layer::Silk {
        for fp in &pcb.footprints {
            let (x0, y0, x1, y1) = fp.pad_bbox();
            let pts = [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)];
            for i in 0..4 {
                s.push_str(&format!(
                    "X{}Y{}D02*\nX{}Y{}D01*\n",
                    gx(pts[i].0), gy(pts[i].1), gx(pts[i + 1].0), gy(pts[i + 1].1)
                ));
            }
        }
        // 1 mm cap height, 0.15 mm stroke (matches the aperture above)
        const CAP: f64 = 1.0;
        let refs = reference_positions(pcb, CAP);
        for (fi, fp) in pcb.footprints.iter().enumerate() {
            let (tx, ty, _rot) = refs[fi];
            for (a, b) in crate::silk_font::strokes(&fp.reference, tx, ty, CAP) {
                s.push_str(&format!(
                    "X{}Y{}D02*\nX{}Y{}D01*\n",
                    gx(a.0), gy(a.1), gx(b.0), gy(b.1)
                ));
            }
        }
    }

    // board outline
    if layer == Layer::Edge {
        let (w, h) = (pcb.board.width, pcb.board.height);
        let segs = crate::outline::segments(w, h, pcb.board.corner_r);
        let has_arc = segs.iter().any(|s| matches!(s, crate::outline::Seg::Arc { .. }));
        if has_arc {
            // multi-quadrant mode, then clockwise arcs: the outline walks
            // clockwise on screen, and the y flip does not change that, so the
            // Gerber direction stays G02.
            s.push_str("G75*\n");
        }
        for seg in segs {
            match seg {
                crate::outline::Seg::Line { a, b } => s.push_str(&format!(
                    "X{}Y{}D02*\nX{}Y{}D01*\n",
                    gx(a.0), gy(a.1), gx(b.0), gy(b.1)
                )),
                crate::outline::Seg::Arc { start, end, center, .. } => {
                    // I/J are the signed offset from the arc start to its center.
                    let i = center.0 - start.0;
                    let j = -(center.1 - start.1);
                    s.push_str(&format!(
                        "X{}Y{}D02*\nG02*\nX{}Y{}I{}J{}D01*\n",
                        gx(start.0), gy(start.1), gx(end.0), gy(end.1), gx(i), gx(j)
                    ));
                }
            }
        }
    }

    s.push_str("M02*\n");
    s
}

#[allow(dead_code)]
pub fn layer_file(pcb: &PlacedBoard, layer: Layer) -> String {
    render(pcb, layer)
}

pub fn layer_file_with(pcb: &PlacedBoard, layer: Layer, opts: &Opts) -> String {
    render_with(pcb, layer, opts)
}

/// Excellon drill file, decimal millimetres.
pub fn drill(pcb: &PlacedBoard) -> String {
    // Every hole on the board: plated pads first, then NPTH mounting holes.
    // One file, because a board house bills per hole either way and a single
    // file keeps the "seven Gerbers + one drill" output set stable.
    let mut pts: Vec<(f64, f64, f64)> = Vec::new();
    for fp in &pcb.footprints {
        for p in &fp.pads {
            if let Some(d) = p.drill {
                pts.push((p.x, p.y, d));
            }
        }
    }
    for h in &pcb.holes {
        pts.push((h.x, h.y, h.d));
    }

    // group holes by diameter, stable order
    let mut tools: BTreeMap<u64, (usize, f64)> = BTreeMap::new();
    let mut next = 1usize;
    for (_, _, d) in &pts {
        let k = (d * 1000.0).round() as u64;
        tools.entry(k).or_insert_with(|| {
            let t = (next, *d);
            next += 1;
            t
        });
    }

    let mut s = String::new();
    s.push_str("M48\n");
    s.push_str("; DRILL file generated by pcbk\n");
    s.push_str("; FORMAT={-:-/ absolute / metric / decimal}\n");
    s.push_str("FMAT,2\n");
    s.push_str("METRIC\n");
    for (_, (t, d)) in &tools {
        s.push_str(&format!("T{}C{:.3}\n", t, d));
    }
    s.push_str("%\n");
    s.push_str("G90\n");
    s.push_str("G05\n");

    for (k, (t, _)) in &tools {
        s.push_str(&format!("T{}\n", t));
        for (x, y, d) in &pts {
            if ((d * 1000.0).round() as u64) == *k {
                s.push_str(&format!("X{:.3}Y{:.3}\n", x, -y));
            }
        }
    }
    s.push_str("M30\n");
    s
}
/// Where to put a reference designator so it does not sit on top of another part.
///
/// Candidates are tried in preference order — above, below, left, right — and
/// the first one that hits neither another part's pad box nor the board edge
/// wins. Falling back to "above" keeps the output deterministic when a crowded
/// board has no clean spot: overlapping silk is a cosmetic defect, a missing
/// designator is an assembly defect.
pub(crate) fn reference_anchor(
    fp: &PlacedFp,
    all: &[PlacedFp],
    cap: f64,
    board: &crate::model::BoardSpec,
) -> (f64, f64) {
    anchor_with(fp, all, cap, board, &[])
}

/// Every reference designator on the board, in footprint order. Designators
/// avoid each other, not just the copper: `reference_anchor` on its own only
/// clears pads, so two 0402s side by side used to stack "C8" and "C9" on top of
/// one another — legible in the file, unreadable on the board.
pub(crate) fn reference_positions(b: &crate::board::PlacedBoard, cap: f64) -> Vec<(f64, f64, f64)> {
    let mut taken: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut out = Vec::with_capacity(b.footprints.len());
    for fp in &b.footprints {
        let (tx, ty) = anchor_with(fp, &b.footprints, cap, &b.board, &taken);
        let tw = crate::silk_font::width(&fp.reference, cap);
        taken.push((tx, ty, tx + tw, ty + cap));
        out.push((tx, ty, 0.0));
    }
    out
}

fn anchor_with(
    fp: &PlacedFp,
    all: &[PlacedFp],
    cap: f64,
    board: &crate::model::BoardSpec,
    taken: &[(f64, f64, f64, f64)],
) -> (f64, f64) {
    let tw = crate::silk_font::width(&fp.reference, cap);
    let (x0, y0, x1, y1) = fp.pad_bbox();
    let cx = (x0 + x1) / 2.0;
    let cy = (y0 + y1) / 2.0;
    let candidates = [
        (cx - tw / 2.0, y0 - cap - 0.45),
        (cx - tw / 2.0, y1 + 0.45),
        (x0 - 0.4 - tw, cy - cap / 2.0),
        (x1 + 0.4, cy - cap / 2.0),
        // Corners and a second ring: a 0402 wedged between two neighbours has
        // no clear side at all, and giving up on the first four candidates is
        // what put ink on a pad in the first place.
        (x0 - 0.4 - tw, y0 - cap - 0.45),
        (x1 + 0.4, y0 - cap - 0.45),
        (x0 - 0.4 - tw, y1 + 0.45),
        (x1 + 0.4, y1 + 0.45),
        (cx - tw / 2.0, y0 - cap - 1.8),
        (cx - tw / 2.0, y1 + 1.8),
    ];

    let hits = |r: (f64, f64, f64, f64)| -> bool {
        // outside the board
        if r.0 < 0.0 || r.1 < 0.0 || r.2 > board.width || r.3 > board.height {
            return true;
        }
        all.iter().any(|o| {
            let (ox0, oy0, ox1, oy1) = o.pad_bbox();
            // 0.15 mm margin = half the silk stroke
            !(r.2 < ox0 - 0.15 || r.0 > ox1 + 0.15 || r.3 < oy0 - 0.15 || r.1 > oy1 + 0.15)
        })
        || taken
            .iter()
            .any(|t| !(r.2 < t.0 - 0.12 || r.0 > t.2 + 0.12 || r.3 < t.1 - 0.12 || r.1 > t.3 + 0.12))
    };

    for (tx, ty) in candidates {
        if !hits((tx, ty, tx + tw, ty + cap)) {
            return (tx, ty);
        }
    }
    candidates[0]
}
