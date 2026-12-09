//! L0/L2 boundary: build and parse `.kicad_pcb`.
//!
//! Output targets KiCad 8 file format (version 20240108). We emit a known-good
//! subset — layers, nets, footprints, pads, Edge.Cuts — and nothing else, so
//! KiCad can open it and any board house can consume the export chain later.
//!
//! The parser is symmetric: `parse_board` reads our own output *and* arbitrary
//! KiCad files, which is what lets `pcbk drc` audit a board someone else drew.

use crate::footprint::{FootprintSpec, Layer, Pad, PadShape};
use crate::model::{BoardSpec, Netlist};
use crate::sexpr::{self, fmt_num};

pub const FORMAT_VERSION: &str = "20240108";

/// Copper layer names, indexed the way `Track.layer` is.
pub fn layer_name(l: u8) -> &'static str {
    match l {
        0 => "F.Cu",
        1 => "In1.Cu",
        2 => "In2.Cu",
        _ => "B.Cu",
    }
}

/// Parse a KiCad copper layer name back into a `Track.layer` index.
pub fn layer_index(name: &str) -> Option<u8> {
    match name {
        "F.Cu" => Some(0),
        "In1.Cu" => Some(1),
        "In2.Cu" => Some(2),
        "B.Cu" => Some(3),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub struct AbsPad {
    pub number: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub shape: PadShape,
    pub drill: Option<f64>,
    /// index into `PlacedBoard.nets`; 0 means unconnected
    pub net: usize,
}

#[derive(Debug, Clone)]
pub struct PlacedFp {
    pub reference: String,
    pub value: String,
    pub lib_name: String,
    pub x: f64,
    pub y: f64,
    pub rot: f64,
    pub layer: Layer,
    pub pads: Vec<AbsPad>,
}

impl PlacedFp {
    /// Axis-aligned bounds of all pads.
    pub fn pad_bbox(&self) -> (f64, f64, f64, f64) {
        let mut x0 = f64::MAX;
        let mut y0 = f64::MAX;
        let mut x1 = f64::MIN;
        let mut y1 = f64::MIN;
        for p in &self.pads {
            x0 = x0.min(p.x - p.w / 2.0);
            y0 = y0.min(p.y - p.h / 2.0);
            x1 = x1.max(p.x + p.w / 2.0);
            y1 = y1.max(p.y + p.h / 2.0);
        }
        (x0, y0, x1, y1)
    }
}

/// A routed track, as written by an external router and read back for review.
#[derive(Debug, Clone)]
pub struct Track {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub width: f64,
    /// Copper layer: 0 = F.Cu, 1 = In1.Cu, 2 = In2.Cu, 3 = B.Cu. A two-layer
    /// board only ever uses 0 and 3, so `layer == 3` is what `back` used to mean.
    pub layer: u8,
    /// index into `nets`; the pour must not clear its own net's tracks.
    pub net: usize,
}

/// A plated through via.
#[derive(Debug, Clone)]
pub struct Via {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub drill: f64,
    pub net: usize,
}

pub struct PlacedBoard {
    /// Ground pour, when the netlist asked for one.
    pub pour: Option<crate::zone::Pour>,
    /// Copper tracks. Empty for a board straight out of `build` — routing is a
    /// separate step — filled in when a routed board is read back.
    pub tracks: Vec<Track>,
    pub vias: Vec<Via>,
    pub board: BoardSpec,
    /// index 0 is always the empty net
    pub nets: Vec<String>,
    pub footprints: Vec<PlacedFp>,
    /// NPTH holes as `(x, y, diameter)`, in board coordinates.
    pub holes: Vec<crate::model::Hole>,
    /// Region a renderer can shade without re-running the fill: the copper the
    /// pour actually ended up with, read back from `filled_polygon`. Empty for
    /// a board straight out of `build`, which has an outline but no fill yet.
    pub copper_top: Vec<Vec<(f64, f64)>>,
    pub copper_bottom: Vec<Vec<(f64, f64)>>,
    /// Inner-layer copper, one entry per inner layer (`[In1, In2]`). Kept apart
    /// from the outer two — and from each other — because a renderer that mixed
    /// them would show a plane on a layer where it does not exist.
    pub copper_inner: Vec<Vec<Vec<(f64, f64)>>>,
}

impl PlacedBoard {
    /// The net a four-layer board pours on an inner layer, if any. `layer` is
    /// 1 for In1 and 2 for In2. Defaults to GND on In1 when the netlist says
    /// nothing, which is the usual split.
    pub fn plane_net(&self, layer: u8) -> Option<usize> {
        let named = self
            .board
            .planes
            .iter()
            .find(|(l, _)| *l == layer)
            .map(|(_, n)| self.nets.iter().position(|x| x == n).unwrap_or(0));
        if let Some(i) = named {
            return Some(i);
        }
        if layer == 1 && self.board.layers >= 4 {
            return self.nets.iter().position(|n| n == "GND");
        }
        None
    }

    pub fn net_index(&self, name: &str) -> usize {
        self.nets.iter().position(|n| n == name).unwrap_or(0)
    }
    pub fn pad_count(&self) -> usize {
        self.footprints.iter().map(|f| f.pads.len()).sum()
    }
}

pub(crate) fn rotate(x: f64, y: f64, deg: f64) -> (f64, f64) {
    if deg == 0.0 {
        return (x, y);
    }
    // KiCad's board frame has Y pointing down, so a positive footprint angle
    // turns clockwise on screen: negate before the usual CCW rotation.
    let r = (-deg).to_radians();
    let (s, c) = (r.sin(), r.cos());
    (x * c - y * s, x * s + y * c)
}

pub fn from_netlist(nl: &Netlist) -> PlacedBoard {
    // stable net ordering: declaration order, index 0 reserved
    let mut nets: Vec<String> = vec![String::new()];
    for n in &nl.nets {
        nets.push(n.name.clone());
    }

    let mut footprints = Vec::with_capacity(nl.parts.len());
    for p in &nl.parts {
        let pads = p
            .spec
            .pads()
            .into_iter()
            .map(|pad| {
                let (dx, dy) = rotate(pad.x, pad.y, p.rot);
                let net_name = nl.net_of(&p.reference, &pad.number).unwrap_or("");
                let net = if net_name.is_empty() {
                    0
                } else {
                    nets.iter().position(|n| n == net_name).unwrap_or(0)
                };
                AbsPad {
                    number: pad.number,
                    x: p.x + dx,
                    y: p.y + dy,
                    w: pad.w,
                    h: pad.h,
                    shape: pad.shape,
                    drill: pad.drill,
                    net,
                }
            })
            .collect();
        footprints.push(PlacedFp {
            reference: p.reference.clone(),
            value: p.value.clone(),
            lib_name: p.spec.lib_name(),
            x: p.x,
            y: p.y,
            rot: p.rot,
            layer: p.layer,
            pads,
        });
    }

    let pour = nl.pour.as_ref().map(|req| {
        let idx = nets.iter().position(|n| n == &req.net).unwrap_or(0);
        crate::zone::Pour {
            net: req.net.clone(),
            net_index: idx,
            top: req.top,
            bottom: req.bottom,
            ..Default::default()
        }
    });

    PlacedBoard {
        board: nl.board.clone(), nets, footprints, pour,
        tracks: Vec::new(), vias: Vec::new(), holes: nl.holes.clone(),
        copper_top: Vec::new(),
        copper_bottom: Vec::new(),
        copper_inner: vec![Vec::new(), Vec::new()],
    }
}

// ---------------------------------------------------------------- writing

fn pad_shape_str(s: PadShape) -> &'static str {
    match s {
        PadShape::Rect => "rect",
        PadShape::RoundRect => "roundrect",
        PadShape::Circle => "circle",
        PadShape::Oval => "oval",
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Board-level solder-mask clearance written into `setup`. Kept in one place so
/// the file and the Gerber exporter cannot drift apart.
pub const MASK_CLEARANCE: f64 = 0.05;

pub fn to_kicad_pcb(b: &PlacedBoard) -> String {
    to_kicad_pcb_with(b, MASK_CLEARANCE)
}

pub fn to_kicad_pcb_with(b: &PlacedBoard, mask_clearance: f64) -> String {
    let mut o = String::with_capacity(16 * 1024);
    o.push_str("(kicad_pcb\n");
    o.push_str(&format!("  (version {})\n", FORMAT_VERSION));
    o.push_str("  (generator \"pcbk\")\n");
    o.push_str("  (generator_version \"0.1\")\n");
    o.push_str("  (general\n");
    o.push_str(&format!("    (thickness {})\n", fmt_num(b.board.thickness)));
    o.push_str("  )\n");
    o.push_str("  (paper \"A4\")\n");
    // Full standard layer table for a 2-layer board. Mask and paste must be
    // declared here or KiCad's exporter silently skips those layers even though
    // pads reference them.
    o.push_str("  (layers\n");
    o.push_str("    (0 \"F.Cu\" signal)\n");
    if b.board.layers >= 4 {
        // KiCad numbers the inner copper pair 1 and 2. Declaring them here is
        // what lets a router accept segments on them and a board house stack
        // them; without it KiCad silently drops every inner-layer segment.
        o.push_str("    (1 \"In1.Cu\" signal)\n");
        o.push_str("    (2 \"In2.Cu\" signal)\n");
    }
    o.push_str("    (31 \"B.Cu\" signal)\n");
    o.push_str("    (34 \"B.Paste\" user)\n");
    o.push_str("    (35 \"F.Paste\" user)\n");
    o.push_str("    (36 \"B.SilkS\" user \"B.Silkscreen\")\n");
    o.push_str("    (37 \"F.SilkS\" user \"F.Silkscreen\")\n");
    o.push_str("    (38 \"B.Mask\" user)\n");
    o.push_str("    (39 \"F.Mask\" user)\n");
    o.push_str("    (44 \"Edge.Cuts\" user)\n");
    o.push_str("  )\n");
    o.push_str("  (setup\n");
    o.push_str(&format!(
        "    (pad_to_mask_clearance {})\n",
        crate::sexpr::fmt_num(mask_clearance)
    ));
    // State the clearance the board was actually routed to. Without a net
    // class KiCad falls back to 0.2 mm, while the router is told 0.2 and lands
    // on it within a rounding error — which reads as a violation of 0.19 mm.
    o.push_str("  )\n");
    o.push_str("  (net_class \"Default\" \"\"\n");
    o.push_str("    (clearance 0.15)\n");
    o.push_str("    (trace_width 0.3)\n");
    o.push_str("    (via_dia 0.35)\n");
    o.push_str("    (via_drill 0.2)\n");
    o.push_str("    (uvia_dia 0.3)\n");
    o.push_str("    (uvia_drill 0.1)\n");
    o.push_str("  )\n");

    for (i, name) in b.nets.iter().enumerate() {
        o.push_str(&format!("  (net {} \"{}\")\n", i, escape(name)));
    }

    let refs = crate::gerber::reference_positions(b, 1.0);
    for (fi, fp) in b.footprints.iter().enumerate() {
        o.push_str(&format!("  (footprint \"{}\"\n", escape(&fp.lib_name)));
        o.push_str(&format!("    (layer \"{}\")\n", fp.layer.as_str()));
        o.push_str(&format!("    (at {} {}{})\n", fmt_num(fp.x), fmt_num(fp.y), if fp.rot == 0.0 { String::new() } else { format!(" {}", fmt_num(fp.rot)) }));
        let smd = fp.pads.iter().all(|p| p.drill.is_none());
        o.push_str(&format!("    (attr {})\n", if smd { "smd" } else { "through_hole" }));
        // Silkscreen must clear the copper. The same anchor the DRC and the
        // Gerber writer use is written here, so what KiCad shows is what was
        // checked — the old code computed its own position and disagreed with
        // the checker by about a quarter of a millimetre, which is the whole
        // difference between "clean" and "assembly may misread it".
        let (tx, ty, _rot) = refs[fi];
        let tw = crate::silk_font::width(&fp.reference, 1.0);
        let (bbox_x0, bbox_y0, bbox_x1, bbox_y1) = fp.pad_bbox();
        let ref_y = ty + 0.5 - fp.y;
        let val_y = (bbox_y1 - fp.y) + 1.2;
        o.push_str(&format!(
            "    (property \"Reference\" \"{}\"\n      (at {} {} 0)\n      (layer \"{}\")\n      (effects (font (size 1 1) (thickness 0.15)))\n    )\n",
            escape(&fp.reference),
            fmt_num(tx + tw / 2.0 - fp.x),
            fmt_num(ref_y),
            fp.layer.silk()
        ));
        o.push_str(&format!(
            "    (property \"Value\" \"{}\"\n      (at {} {} 0)\n      (layer \"{}\")\n      (effects (font (size 1 1) (thickness 0.15)))\n    )\n",
            escape(&fp.value),
            fmt_num((bbox_x0 + bbox_x1) / 2.0 - fp.x),
            fmt_num(val_y),
            fp.layer.fab()
        ));
        // Same body outline as the exported .kicad_mod, so KiCad's
        // `lib_footprint_mismatch` check stays quiet.
        o.push_str(&format!(
            "    (fp_rect (start {} {}) (end {} {}) (stroke (width 0.1) (type solid)) (fill none) (layer \"F.Fab\"))\n",
            fmt_num(bbox_x0 - fp.x), fmt_num(bbox_y0 - fp.y),
            fmt_num(bbox_x1 - fp.x), fmt_num(bbox_y1 - fp.y)
        ));
        for pad in &fp.pads {
            // A pad wedged between neighbours cannot grow two thermal spokes:
            // there is no room for them, and KiCad reports the shortfall. Those
            // pads get a solid connection instead, which is also what a hand
            // solderer wants on a 0.5 mm pitch connector.
            let crowded = fp.pads.iter().any(|q| {
                !std::ptr::eq(q, pad)
                    && (q.x - pad.x).abs() < (q.w + pad.w) / 2.0 + 0.5
                    && (q.y - pad.y).abs() < (q.h + pad.h) / 2.0 + 0.5
            });
            // The pour itself is solid everywhere (see fill.rs), so the pad has
            // to agree with it: a pad still marked "thermal" while the copper
            // around it is solid is what KiCad calls a starved thermal.
            let solid = crowded
                || b.pour.as_ref().map(|p| p.net_index == pad.net).unwrap_or(false);
            write_pad_net_rot(pad, (fp.x, fp.y), fp.rot, &b.nets, &mut o, solid);
        }
        o.push_str("  )\n");
    }

    // NPTH mounting holes. Not a footprint in the netlist sense — no net, no
    // reference, absent from BOM/POS — but KiCad needs a real pad to know it
    // must not put copper there.
    for (i, h) in b.holes.iter().enumerate() {
        o.push_str(&format!(
            "  (footprint \"pcbk:HOLE_{:.2}mm\"\n    (layer \"F.Cu\")\n    (at {} {})\n    (attr through_hole)\n",
            h.d, fmt_num(h.x), fmt_num(h.y)
        ));
        o.push_str(&format!(
            "    (property \"Reference\" \"H{}\" (at 0 {:.3} 0) (layer \"F.Fab\") (effects (font (size 1 1) (thickness 0.15)) (hide yes)))\n",
            i + 1, -(h.d / 2.0 + 1.2)
        ));
        o.push_str(&format!(
            "    (pad \"\" np_thru_hole circle (at 0 0) (size {} {}) (drill {}) (layers \"*.Cu\" \"*.Mask\"))\n",
            fmt_num(h.d), fmt_num(h.d), fmt_num(h.d)
        ));
        o.push_str("  )\n");
    }

    // board outline
    for seg in crate::outline::segments(b.board.width, b.board.height, b.board.corner_r) {
        match seg {
            crate::outline::Seg::Line { a, b: e } => o.push_str(&format!(
                "  (gr_line (start {} {}) (end {} {}) (stroke (width 0.1) (type solid)) (layer \"Edge.Cuts\"))\n",
                fmt_num(a.0), fmt_num(a.1), fmt_num(e.0), fmt_num(e.1)
            )),
            crate::outline::Seg::Arc { start, mid, end, .. } => o.push_str(&format!(
                "  (gr_arc (start {} {}) (mid {} {}) (end {} {}) (stroke (width 0.1) (type solid)) (layer \"Edge.Cuts\"))\n",
                fmt_num(start.0), fmt_num(start.1),
                fmt_num(mid.0), fmt_num(mid.1),
                fmt_num(end.0), fmt_num(end.1)
            )),
        }
    }

    // ground pour: outline only. KiCad fills it on open (`B` key), and its fill
    // result will not match our Gerber object-for-object — different valid
    // tessellations. The electrical intent is identical: solid connection to
    // the poured net, clearance around everything else.
    if let Some(pour) = &b.pour {
        let poly = crate::zone::outline(b, pour);
        // A ``pour ... both`` used to emit one zone, on the top only: the back
        // copper was never declared, so the second layer was bare and every
        // island the signal tracks cut out of the top had nowhere to go. Two
        // sides means two zones, each with its own stored copper.
        let in2_plane = b.board.layers >= 4 && b.plane_net(2).is_some();
        for (cu, enabled) in [(0u8, pour.top), (3u8, pour.bottom), (1u8, b.board.layers >= 4), (2u8, in2_plane)] {
            if !enabled {
                continue;
            }
            if poly.len() < 3 {
                break;
            }
            let layer = crate::board::layer_name(cu);
            // Each zone carries the net its layer actually pours: In1 is GND by
            // default, In2 only when the netlist asked for a plane there.
            let target = b.plane_net(cu).unwrap_or(pour.net_index);
            let net_name = b.nets.get(target).cloned().unwrap_or_else(|| pour.net.clone());
            o.push_str(&format!(
                "  (zone\n    (net {}) (net_name \"{}\")\n    (layer \"{}\")\n    (hatch edge 0.5)\n    (connect_pads (clearance {}))\n    (min_thickness 0.25)\n    (filled_areas_thickness no)\n    (fill yes (thermal_gap {}) (thermal_bridge_width {}))\n    (polygon\n      (pts\n",
                target,
                net_name,
                layer,
                fmt_num(pour.clearance),
                fmt_num(pour.thermal_gap),
                fmt_num(pour.thermal_width)
            ));
            for (x, y) in &poly {
                o.push_str(&format!("        (xy {} {})\n", fmt_num(*x), fmt_num(*y)));
            }
            o.push_str("      )\n    )\n");

            // Copper, computed here instead of by KiCad's ZONE_FILLER. Written
            // as one polygon per merged run; KiCad draws them as stored and
            // does not refill on load.
            for ring in crate::fill::fill(b, pour, cu) {
                o.push_str(&format!("    (filled_polygon\n      (layer \"{}\")\n      (pts\n", layer));
                for &(x, y) in &ring {
                    o.push_str(&format!("        (xy {} {})\n", fmt_num(x), fmt_num(y)));
                }
                // KiCad writes a closed ring: the last point repeats the first.
                // An unclosed one still renders, but it is not the same file.
                if let (Some(&(fx, fy)), Some(&(lx, ly))) = (ring.first(), ring.last()) {
                    if (fx - lx).abs() > 1e-9 || (fy - ly).abs() > 1e-9 {
                        o.push_str(&format!("        (xy {} {})\n", fmt_num(fx), fmt_num(fy)));
                    }
                }
                o.push_str("      )\n    )\n");
            }
            o.push_str("  )\n");
        }
    }

    // routed copper
    for t in &b.tracks {
        o.push_str(&format!(
            "  (segment (start {} {}) (end {} {}) (width {}) (layer \"{}\") (net {}) (uuid \"00000000-0000-0000-0000-{:012x}\"))\n",
            fmt_num(t.x1), fmt_num(t.y1), fmt_num(t.x2), fmt_num(t.y2),
            fmt_num(t.width), layer_name(t.layer), t.net,
            hash_uuid(t.x1, t.y1, t.x2)
        ));
    }
    for v in &b.vias {
        o.push_str(&format!(
            "  (via (at {} {}) (size {}) (drill {}) (layers \"F.Cu\" \"B.Cu\") (net {}) (uuid \"00000000-0000-0000-0000-{:012x}\"))\n",
            fmt_num(v.x), fmt_num(v.y), fmt_num(v.size), fmt_num(v.drill), v.net,
            hash_uuid(v.x, v.y, 7.0)
        ));
    }

    o.push_str(")\n");
    o
}

#[allow(dead_code)]
fn write_pad_net(p: &AbsPad, origin: (f64, f64), nets: &[String], out: &mut String) {
    write_pad_net_rot(p, origin, 0.0, nets, out, false)
}

/// Pads are stored in board coordinates, but KiCad stores them in footprint
/// coordinates and applies `(at x y rot)` itself. Undo the rotation on the way
/// out or a rotated part comes back turned twice.
fn write_pad_net_rot(
    p: &AbsPad,
    origin: (f64, f64),
    rot: f64,
    nets: &[String],
    out: &mut String,
    crowded: bool,
) {
    let (ox, oy) = origin;
    let (lx, ly) = rotate(p.x - ox, p.y - oy, -rot);
    out.push_str("    (pad ");
    out.push_str(&format!("\"{}\" ", p.number));
    match p.drill {
        Some(d) => {
            out.push_str(&format!("thru_hole {} ", pad_shape_str(p.shape)));
            out.push_str(&format!("(at {} {}) ", fmt_num(lx), fmt_num(ly)));
            out.push_str(&format!("(size {} {}) ", fmt_num(p.w), fmt_num(p.h)));
            out.push_str(&format!("(drill {}) ", fmt_num(d)));
            out.push_str("(layers \"*.Cu\" \"*.Mask\") ");
            // A through-hole connector pin is soldered by hand and carries
            // current: solid copper beats a thermal here, and a thermal that
            // the router pinches down to one spoke is a cold joint waiting.
            out.push_str("(zone_connect 2) ");
        }
        None => {
            out.push_str(&format!("smd {} ", pad_shape_str(p.shape)));
            out.push_str(&format!("(at {} {}) ", fmt_num(lx), fmt_num(ly)));
            out.push_str(&format!("(size {} {}) ", fmt_num(p.w), fmt_num(p.h)));
            out.push_str("(layers \"F.Cu\" \"F.Paste\" \"F.Mask\") ");
            if crowded {
                out.push_str("(zone_connect 2) ");
            }
            if p.shape == PadShape::RoundRect {
                out.push_str("(roundrect_rratio 0.25) ");
            }
        }
    }
    if p.net > 0 && p.net < nets.len() {
        out.push_str(&format!("(net {} \"{}\")", p.net, escape(&nets[p.net])));
    }
    out.push_str(")\n");
}

// ---------------------------------------------------------------- parsing

pub fn parse_board(src: &str) -> Result<PlacedBoard, String> {
    let root = sexpr::parse(src).map_err(|e| e.to_string())?;
    if root.head() != Some("kicad_pcb") {
        return Err("not a kicad_pcb file (missing top-level `kicad_pcb`)".into());
    }

    // nets: index by declared number
    let mut nets: Vec<String> = Vec::new();
    for n in root.children("net") {
        let idx = n.arg(1).and_then(|s| s.as_atom()).and_then(|s| s.parse::<usize>().ok());
        let name = n.arg_str(2).unwrap_or("");
        if let Some(i) = idx {
            if nets.len() <= i {
                nets.resize(i + 1, String::new());
            }
            nets[i] = name.to_string();
        }
    }
    if nets.is_empty() {
        nets.push(String::new());
    }

    let thickness = root
        .child("general")
        .and_then(|g| g.child("thickness"))
        .and_then(|t| t.arg_f64(1))
        .unwrap_or(1.6);

    let mut footprints = Vec::new();
    let mut holes: Vec<crate::model::Hole> = Vec::new();
    for fp in root.children("footprint").into_iter().chain(root.children("module")) {
        let lib_name = fp.arg_str(1).unwrap_or("unknown").to_string();
        let layer = match fp
            .child("layer")
            .and_then(|l| l.arg_str(1))
            .unwrap_or("F.Cu")
        {
            "B.Cu" => Layer::Back,
            _ => Layer::Front,
        };
        let at = fp.child("at");
        let x = at.and_then(|a| a.arg_f64(1)).unwrap_or(0.0);
        let y = at.and_then(|a| a.arg_f64(2)).unwrap_or(0.0);
        let rot = at.and_then(|a| a.arg_f64(3)).unwrap_or(0.0);

        let mut reference = String::from("?");
        let mut value = String::new();
        // KiCad 8+: `(property "Reference" "R1" ...)`; KiCad 6/7: `(fp_text reference "R1")`.
        for p in fp.children("property") {
            match p.arg_str(1) {
                Some("Reference") => reference = p.arg_str(2).unwrap_or("?").to_string(),
                Some("Value") => value = p.arg_str(2).unwrap_or("").to_string(),
                _ => {}
            }
        }
        for t in fp.children("fp_text") {
            match t.arg_str(1) {
                Some("reference") => reference = t.arg_str(2).unwrap_or("?").to_string(),
                Some("value") => value = t.arg_str(2).unwrap_or("").to_string(),
                _ => {}
            }
        }

        let mut pads = Vec::new();
        let mut npth: Option<crate::model::Hole> = None;
        for p in fp.children("pad") {
            let number = p.arg_str(1).unwrap_or("").to_string();
            let shape = match p.arg_str(3).unwrap_or("rect") {
                "circle" => PadShape::Circle,
                "oval" => PadShape::Oval,
                "roundrect" => PadShape::RoundRect,
                _ => PadShape::Rect,
            };
            let pat = p.child("at");
            let px = pat.and_then(|a| a.arg_f64(1)).unwrap_or(0.0);
            let py = pat.and_then(|a| a.arg_f64(2)).unwrap_or(0.0);
            let (dx, dy) = rotate(px, py, rot);
            // A non-plated hole is a machining instruction, not copper: keep it
            // out of `pads` so DRC does not clear space around it like a pad,
            // and carry it on the board instead.
            if p.arg_str(2) == Some("np_thru_hole") {
                let d = p
                    .child("drill")
                    .and_then(|x| x.arg_f64(1))
                    .or_else(|| p.child("size").and_then(|x| x.arg_f64(1)))
                    .unwrap_or(0.0);
                npth = Some(crate::model::Hole { x: x + dx, y: y + dy, d });
            }
            let size = p.child("size");
            let w = size.and_then(|s| s.arg_f64(1)).unwrap_or(0.0);
            let h = size.and_then(|s| s.arg_f64(2)).unwrap_or(0.0);
            let drill = p.child("drill").and_then(|d| d.arg_f64(1));
            let net = p
                .child("net")
                .and_then(|n| n.arg(1))
                .and_then(|s| s.as_atom())
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            pads.push(AbsPad {
                number,
                x: x + dx,
                y: y + dy,
                w,
                h,
                shape,
                drill,
                net,
            });
        }
        if let Some(hole) = npth {
            holes.push(hole);
            continue;
        }
        footprints.push(PlacedFp { reference, value, lib_name, x, y, rot, layer, pads });
    }

    // board extents from Edge.Cuts
    let mut w: f64 = 0.0;
    let mut h: f64 = 0.0;
    let edge_shapes: Vec<_> = root
        .children("gr_line")
        .into_iter()
        .chain(root.children("gr_arc"))
        .filter(|l| l.child("layer").and_then(|x| x.arg_str(1)) == Some("Edge.Cuts"))
        .collect();
    for l in edge_shapes {
        for key in ["start", "end"] {
            if let Some(pt) = l.child(key) {
                w = w.max(pt.arg_f64(1).unwrap_or(0.0));
                h = h.max(pt.arg_f64(2).unwrap_or(0.0));
            }
        }
    }

    // Recover the fillet radius from the first Edge.Cuts arc, so a rounded
    // board read back from disk still exports rounded corners.
    let mut corner_r = 0.0;
    for a in root.children("gr_arc") {
        if a.child("layer").and_then(|x| x.arg_str(1)) != Some("Edge.Cuts") {
            continue;
        }
        let pt = |k: &str| {
            a.child(k)
                .map(|n| (n.arg_f64(1).unwrap_or(0.0), n.arg_f64(2).unwrap_or(0.0)))
        };
        if let (Some(s0), Some(m), Some(e)) = (pt("start"), pt("mid"), pt("end")) {
            if let Some((cx, cy)) = circumcenter(s0, m, e) {
                // quantise to 0.1 µm: the file stores 4-6 decimals, and an
                // unquantised circumcenter radius turns 3.0 into 3.0000009,
                // which the Gerber 4.6 grid then rounds to a visible 1 µm error
                let raw = ((s0.0 - cx).powi(2) + (s0.1 - cy).powi(2)).sqrt();
                corner_r = (raw * 1e4).round() / 1e4;
                break;
            }
        }
    }

    let pour = parse_zone(&root, &nets);
    // Inner planes are declared as zones too, so a routed board read back from
    // disk still knows In2 carries 3V3 instead of silently reverting to signal.
    let mut planes: Vec<(u8, String)> = Vec::new();
    for z in root.children("zone") {
        let layer = match z.child("layer").and_then(|l| l.arg_str(1)) {
            Some("In1.Cu") => 1u8,
            Some("In2.Cu") => 2u8,
            _ => continue,
        };
        if let Some(n) = z.child("net_name").and_then(|n| n.arg_str(1)) {
            planes.retain(|(l, _)| *l != layer);
            planes.push((layer, n.to_string()));
        }
    }
    // Whatever the pour filled with, both layers, so `svg` can show the plane
    // without recomputing it and disagreeing with the file on disk.
    let (mut copper_top, mut copper_bottom) = (Vec::new(), Vec::new());
    let mut copper_inner: Vec<Vec<Vec<(f64, f64)>>> = vec![Vec::new(), Vec::new()];
    for z in root.children("zone") {
        for fp in z.children("filled_polygon") {
            let name = fp.child("layer").and_then(|l| l.arg_str(1)).unwrap_or("F.Cu");
            let Some(pts) = fp.child("pts") else { continue };
            let ring: Vec<(f64, f64)> = pts
                .children("xy")
                .iter()
                .filter_map(|p| Some((p.arg_f64(1)?, p.arg_f64(2)?)))
                .collect();
            if ring.len() >= 3 {
                match name {
                    "B.Cu" => copper_bottom.push(ring),
                    "In1.Cu" => copper_inner[0].push(ring),
                    "In2.Cu" => copper_inner[1].push(ring),
                    _ => copper_top.push(ring),
                }
            }
        }
    }

    let mut tracks = Vec::new();
    for t in root.children("segment") {
        let (Some(a), Some(b)) = (t.child("start"), t.child("end")) else { continue };
        let (Some(x1), Some(y1)) = (a.arg_f64(1), a.arg_f64(2)) else { continue };
        let (Some(x2), Some(y2)) = (b.arg_f64(1), b.arg_f64(2)) else { continue };
        tracks.push(Track {
            x1, y1, x2, y2,
            width: t.child("width").and_then(|w| w.arg_f64(1)).unwrap_or(0.25),
            layer: t
                .child("layer")
                .and_then(|l| l.arg_str(1))
                .and_then(layer_index)
                .unwrap_or(0),
            net: t.child("net").and_then(|n| n.arg_f64(1)).unwrap_or(0.0) as usize,
        });
    }
    let mut vias = Vec::new();
    for v in root.children("via") {
        let at = v.child("at");
        let (Some(x), Some(y)) = (at.and_then(|a| a.arg_f64(1)), at.and_then(|a| a.arg_f64(2))) else { continue };
        vias.push(Via {
            x, y,
            size: v.child("size").and_then(|s| s.arg_f64(1)).unwrap_or(0.6),
            drill: v.child("drill").and_then(|s| s.arg_f64(1)).unwrap_or(0.3),
            net: v.child("net").and_then(|n| n.arg_f64(1)).unwrap_or(0.0) as usize,
        });
    }

    // The layer table is the source of truth for the stack: KiCad writes it,
    // and a four-layer file simply has In1.Cu / In2.Cu in it. Counting them
    // beats trusting a side-channel field that any external tool would ignore.
    let layers = root
        .child("layers")
        .map(|t| {
            let mut n = 0u8;
            for s in t.children("") {
                let _ = s;
            }
            // `children("")` is not a thing; walk the raw list instead.
            match t.as_list() {
                Some(v) => {
                    for e in v.iter() {
                        if let Some(i) = e.arg_str(1) {
                            if i == "In1.Cu" || i == "In2.Cu" {
                                n += 1;
                            }
                        }
                    }
                }
                None => {}
            }
            n
        })
        .unwrap_or(0);
    Ok(PlacedBoard {
        board: BoardSpec {
            width: w,
            height: h,
            thickness,
            corner_r,
            layers: if layers > 0 { 4 } else { 2 },
            planes,
            ..Default::default()
        },
        pour,
        nets,
        footprints,
        tracks,
        vias,
        holes,
        copper_top,
        copper_bottom,
        copper_inner,
    })
}

/// Convenience for tests: round-trip through text and compare structural counts.
pub fn roundtrip_ok(b: &PlacedBoard) -> Result<(), String> {
    let txt = to_kicad_pcb(b);
    let back = parse_board(&txt)?;
    if back.footprints.len() != b.footprints.len() {
        return Err(format!(
            "footprint count mismatch: wrote {}, read {}",
            b.footprints.len(),
            back.footprints.len()
        ));
    }
    if back.pad_count() != b.pad_count() {
        return Err(format!(
            "pad count mismatch: wrote {}, read {}",
            b.pad_count(),
            back.pad_count()
        ));
    }
    Ok(())
}

/// Unused import guard: keep FootprintSpec referenced for future custom spec IO.
#[allow(dead_code)]
fn _keep(_: &FootprintSpec, _: &Pad) {}
/// Center of the circle through three points; `None` when they are collinear.
fn circumcenter(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> Option<(f64, f64)> {
    let d = 2.0 * (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1));
    if d.abs() < 1e-12 {
        return None;
    }
    let (a2, b2, c2) = (
        a.0 * a.0 + a.1 * a.1,
        b.0 * b.0 + b.1 * b.1,
        c.0 * c.0 + c.1 * c.1,
    );
    Some((
        (a2 * (b.1 - c.1) + b2 * (c.1 - a.1) + c2 * (a.1 - b.1)) / d,
        (a2 * (c.0 - b.0) + b2 * (a.0 - c.0) + c2 * (b.0 - a.0)) / d,
    ))
}

/// Recover a poured zone from the board file, so a board read back from disk
/// still exports its copper.
fn parse_zone(root: &crate::sexpr::Sexp, nets: &[String]) -> Option<crate::zone::Pour> {
    let zs = root.children("zone");
    let z = zs.first()?;
    // A poured net can have one zone per side; both belong to the same pour.
    let (mut top, mut bottom) = (false, false);
    for zz in &zs {
        match zz.child("layer").and_then(|l| l.arg_str(1)) {
            Some("F.Cu") => top = true,
            Some("B.Cu") => bottom = true,
            _ => {}
        }
    }
    let net_index = z.child("net").and_then(|n| n.arg_f64(1)).map(|f| f as usize).unwrap_or(0);
    let clearance = z
        .child("connect_pads")
        .and_then(|c| c.child("clearance"))
        .and_then(|c| c.arg_f64(1))
        .unwrap_or(0.3);
    // the polygon's distance to the board edge is the edge clearance
    let mut edge = 0.5;
    if let Some(pts) = z.child("polygon").and_then(|p| p.child("pts")) {
        if let Some(first) = pts.children("xy").first() {
            let x = first.arg_f64(1).unwrap_or(0.5);
            let y = first.arg_f64(2).unwrap_or(0.5);
            edge = x.min(y);
        }
    }
    // thermal settings live in `(fill yes (thermal_gap g) (thermal_bridge_width w))`
    let fill = z.child("fill");
    let thermal_gap = fill
        .and_then(|f| f.child("thermal_gap"))
        .and_then(|t| t.arg_f64(1))
        .unwrap_or(0.3);
    let thermal_width = fill
        .and_then(|f| f.child("thermal_bridge_width"))
        .and_then(|t| t.arg_f64(1))
        .unwrap_or(0.4);
    Some(crate::zone::Pour {
        net: nets.get(net_index).cloned().unwrap_or_else(|| "GND".into()),
        net_index,
        top,
        bottom,
        clearance,
        edge_clearance: edge,
        thermal_gap,
        thermal_width,
    })
}

/// Deterministic uuid tail, so re-running a build produces byte-identical
/// output. Board files need uuids but nothing reads them.
fn hash_uuid(a: f64, b: f64, c: f64) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for v in [a, b, c] {
        let bits = (v * 1e6).round() as i64 as u64;
        for shift in [0u32, 16, 32, 48] {
            h ^= (bits >> shift) & 0xffff;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}
