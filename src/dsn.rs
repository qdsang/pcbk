//! Specctra DSN export.
//!
//! This is the file a router reads: board edge, where each component sits, the
//! shape of every pad, and which pins belong to which net. KiCad can write it,
//! but asking KiCad to write the file a router then reads is the same
//! dependency this tool exists to remove, so it is written here.
//!
//! Only what a router needs is emitted. Pads become plain rectangles rather
//! than the rounded corners KiCad draws: the router only uses them for obstacle
//! geometry, and a corner radius of 0.08 mm does not change where a 0.2 mm
//! trace can go. Through holes appear on both copper layers, surface pads on
//! the front only.
//!
//! Units are micrometres with the y axis pointing up, which is what the format
//! declares and what freerouting expects.

use crate::board::PlacedBoard;

/// Padstack name the router and `import-ses` both key off: `Via[0-3]_600:300_um`.
/// The numbers are the finished outer diameter and the drill, in micrometres.
pub(crate) fn via_padstack(layers: u8, size: f64, drill: f64) -> String {
    let outer = if layers >= 4 { "0-3" } else { "0-1" };
    format!(
        "Via[{}]_{}:{}_um",
        outer,
        (size * 1000.0).round() as i64,
        (drill * 1000.0).round() as i64
    )
}

fn u(v: f64) -> String {
    // micrometres, trailing zeros trimmed so the file stays readable
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".to_string() } else { s }
}

fn x_of(v: f64) -> String {
    u(v * 1000.0)
}

fn y_of(v: f64) -> String {
    u(-v * 1000.0)
}

fn pad_name(w: f64, h: f64, drill: bool) -> String {
    let kind = if drill { "T" } else { "S" };
    format!("{}Pad_{}x{}", kind, u(w * 1000.0), u(h * 1000.0))
}


/// The part's own body, in footprint-local coordinates: the rectangle between
/// the two pad rows. A router has no idea a resistor exists — it only sees two
/// pads — so it happily runs tracks between them, and the board comes back with
/// copper underneath every part. Writing the body into the image as a pin that
/// belongs to no net turns it into an obstacle the router avoids.
fn body_rect(fp: &crate::board::PlacedFp) -> Option<(f64, f64, f64, f64)> {
    let (mut l, mut r) = (Vec::new(), Vec::new());
    for pad in &fp.pads {
        let (lx, _) = crate::board::rotate(pad.x - fp.x, pad.y - fp.y, -fp.rot);
        if lx < 0.0 {
            l.push((lx + pad.w / 2.0, lx - pad.w / 2.0));
        } else {
            r.push((lx + pad.w / 2.0, lx - pad.w / 2.0));
        }
    }
    // Only a real IC or module has a body between two pin columns. A two-pad
    // 0603 or a four-pad tact switch splits into 1+1 / 2+2 and the "body"
    // would be the sliver between neighbouring pads, which the router then
    // reports as a clearance violation against the pads it sits between.
    if l.len() < 3 || r.len() < 3 {
        return None;
    }
    let inner_l = l.iter().map(|v| v.0).fold(f64::MIN, f64::max);
    let inner_r = r.iter().map(|v| v.1).fold(f64::MAX, f64::min);
    if inner_r - inner_l < 0.35 {
        return None;
    }
    let mut y0 = f64::MAX;
    let mut y1 = f64::MIN;
    for pad in &fp.pads {
        let (_, ly) = crate::board::rotate(pad.x - fp.x, pad.y - fp.y, -fp.rot);
        y0 = y0.min(ly - pad.h / 2.0);
        y1 = y1.max(ly + pad.h / 2.0);
    }
    // Shrink by the clearance the router enforces against pads, otherwise the
    // body edge touches the pad edge and every pin is reported as a
    // zero-clearance pair before routing even starts.
    let gap = 0.25;
    if inner_r - gap - (inner_l + gap) < 0.3 {
        return None;
    }
    Some((inner_l + gap, y0, inner_r - gap, y1))
}

pub fn export(b: &PlacedBoard, name: &str) -> String {
    let mut o = String::new();
    o.push_str(&format!("(pcb {}\n", name));
    o.push_str("  (parser\n    (string_quote \")\n    (space_in_quoted_tokens on)\n    (host_cad \"pcbk\")\n    (host_version \"0.1\")\n  )\n");
    o.push_str("  (resolution um 10)\n  (unit um)\n");

    // structure: layers, board edge, via, default rules
    o.push_str("  (structure\n");
    // A preferred direction per layer is the cheapest way to make a routed
    // board look drawn rather than dragged: the router still optimises length,
    // but it prefers horizontal runs on the front and vertical on the back, so
    // the wires gather into bundles instead of a fan of 45-degree diagonals.
    let four = b.board.layers >= 4;
    o.push_str("    (layer F.Cu\n      (type signal)\n      (property\n        (index 0)\n      )\n      (direction horizontal)\n    )\n");
    if four {
        // Four-layer: the inner pair routes signal too, in the directions
        // crossed against the outer layers so a via is usually worth it.
        // Inner layer 1 is a ground plane, not a routing layer: a four-layer
        // board without one is four signal layers and a worse reference than
        // the two-layer version it replaces. FastRoute keeps the plane intact
        // as long as the layer is declared as one.
        // Which net owns which inner layer comes from `plane In1 <net>` /
        // `plane In2 <net>`; a four-layer board with no declaration keeps the
        // usual split (In1 GND, In2 signal).
        for (layer, rot) in [(1u8, "vertical"), (2u8, "horizontal")] {
            let name = if layer == 1 { "In1.Cu" } else { "In2.Cu" };
            match b.plane_net(layer) {
                Some(idx) => {
                    let net = b.nets.get(idx).cloned().unwrap_or_default();
                    o.push_str(&format!(
                        "    (layer {}\n      (type plane)\n      (property\n        (index {})\n        (net {})\n      )\n      (direction {})\n    )\n",
                        name, layer, net, rot
                    ))
                }
                None => o.push_str(&format!(
                    "    (layer {}\n      (type signal)\n      (property\n        (index {})\n      )\n      (direction {})\n    )\n",
                    name, layer, rot
                )),
            }
        }
    }
    // The back layer is a plane, not a routing layer. Declared as `signal` the
    // router happily runs tracks across it, those tracks cut the ground pour
    // into islands, and every island then needs its own via — which is how a
    // board ends up with 150 stitching holes and still reports shorted ground.
    // `power` tells the router it may drop a via here but must not lay copper
    // along it, so the plane stays whole and one via per top island is enough.
    o.push_str(&format!(
        "    (layer B.Cu\n      (type signal)\n      (property\n        (index {})\n      )\n      (direction vertical)\n    )\n",
        if four { 3 } else { 1 }
    ));
    // The router has no idea a bare board edge needs 0.3 mm of copper-free
    // margin, and happily runs tracks along it. Hand it a boundary inset by
    // that margin and the tracks come back legal without any post-processing.
    const INSET: f64 = 0.55;
    let (w, h) = (b.board.width - INSET, b.board.height - INSET);
    o.push_str("    (boundary\n      (path pcb 0");
    for (x, y) in [(INSET, INSET), (w, INSET), (w, h), (INSET, h)] {
        o.push_str(&format!("  {} {}", x_of(x), y_of(y)));
    }
    o.push_str(")\n    )\n");
    let via_name = via_padstack(b.board.layers, b.board.via_size, b.board.via_drill);
    o.push_str(&format!("    (via \"{}\")\n", via_name));
    o.push_str(&format!(
        "    (rule\n      (width {})\n      (clearance {})\n    )\n",
        u(150.0),
        u(150.0)
    ));
    o.push_str("  )\n");

    // placement
    o.push_str("  (placement\n");
    for fp in &b.footprints {
        let side = if fp.layer.as_str() == "B.Cu" { "back" } else { "front" };
        let lib = if side == "back" { format!("{}_B", fp.lib_name) } else { fp.lib_name.clone() };
        o.push_str(&format!("    (component \"{}\"\n", lib));
        o.push_str(&format!(
            "      (place {} {} {} {} {})\n",
            fp.reference,
            x_of(fp.x),
            y_of(fp.y),
            side,
            u(fp.rot)
        ));
        o.push_str("    )\n");
    }
    o.push_str("  )\n");

    // library: one image per distinct footprint, one padstack per pad shape
    o.push_str("  (library\n");
    let mut images: Vec<String> = Vec::new();
    for fp in &b.footprints {
        let back = fp.layer.as_str() == "B.Cu";
        let lib = if back { format!("{}_B", fp.lib_name) } else { fp.lib_name.clone() };
        if images.contains(&lib) {
            continue;
        }
        images.push(lib.clone());
        let fp_lib = lib.as_str();
        // Image geometry is expressed in the footprint's own frame: the
        // placement below carries the rotation, and the router applies it. A
        // pin written in already-rotated board coordinates gets turned a
        // second time, which puts every pad of a rotated part in the wrong
        // place — the router then stops short of pads it believes are
        // somewhere else, and the board comes back with a few nets torn.
        let local = |x: f64, y: f64| crate::board::rotate(x - fp.x, y - fp.y, -fp.rot);
        let mut bx: (f64, f64) = (f64::MAX, f64::MIN);
        let mut by: (f64, f64) = (f64::MAX, f64::MIN);
        for pad in &fp.pads {
            let (lx, ly) = local(pad.x, pad.y);
            for (cx, cy) in [
                (lx - pad.w / 2.0, ly - pad.h / 2.0),
                (lx + pad.w / 2.0, ly + pad.h / 2.0),
            ] {
                bx.0 = bx.0.min(cx);
                bx.1 = bx.1.max(cx);
                by.0 = by.0.min(cy);
                by.1 = by.1.max(cy);
            }
        }
        o.push_str(&format!("    (image \"{}\"\n", fp_lib));
        // No component outline. fastroute treats the image outline as a
        // keepout, not as documentation: a closed loop around a part seals the
        // whole image interior and every pin inside it is reported as
        // "blocked by keepouts" and skipped. A Type-C receptacle, whose pads
        // all sit inside the connector body, lost all 12 of its pins that way.
        // Pin geometry alone is enough for the router to place the part.
        if let Some((k0, j0, k1, j1)) = body_rect(fp) {
            o.push_str(&format!(
                "      (pin {} 0 {} {})\n",
                pad_name(k1 - k0, j1 - j0, false),
                u((k0 + k1) / 2.0 * 1000.0),
                u(-(j0 + j1) / 2.0 * 1000.0)
            ));
        }
        let back = fp.layer.as_str() == "B.Cu";
        for pad in &fp.pads {
            let (lx, ly) = local(pad.x, pad.y);
            let mut nm = pad_name(pad.w, pad.h, pad.drill.is_some());
            if back {
                nm.push_str("_B");
            }
            // The router mirrors a back-side placement about the component
            // origin when it projects the image onto the board. Pre-mirroring
            // the image put the pads back where the board actually has them; a
            // symmetric 0402 hid this by swapping pad 1 and pad 2, which turned
            // every decoupler into an open net.
            let mx = if back { -lx } else { lx };
            o.push_str(&format!(
                "      (pin {} {} {} {})\n",
                nm,
                pad.number,
                u(mx * 1000.0),
                u(-ly * 1000.0)
            ));
        }
        o.push_str("    )\n");
    }

    // padstacks, one per distinct pad geometry
    let mut seen: Vec<String> = Vec::new();
    for fp in &b.footprints {
        if let Some((k0, j0, k1, j1)) = body_rect(fp) {
            let nm = pad_name(k1 - k0, j1 - j0, false);
            if seen.contains(&nm) {
                continue;
            }
            seen.push(nm.clone());
            let (hw, hh) = ((k1 - k0) * 500.0, (j1 - j0) * 500.0);
            // Both layers. The module sits on a shielded can: a track running
            // under it is not just ugly in a render, it is shorted to the
            // shield in the real part. Blocking only F.Cu let the bottom layer
            // slide under the body.
            o.push_str(&format!(
                "    (padstack {}\n      (shape (rect F.Cu {} {} {} {}))\n      (shape (rect B.Cu {} {} {} {}))\n      (attach off)\n    )\n",
                nm,
                u(-hw),
                u(-hh),
                u(hw),
                u(hh),
                u(-hw),
                u(-hh),
                u(hw),
                u(hh)
            ));
        }
    }
    for fp in &b.footprints {
        // A part on the solder side exposes its pads on B.Cu only. Declaring
        // them on F.Cu puts them on top of whatever sits on the front, and the
        // router then reports a hundred "pre-existing" conflicts.
        let back = fp.layer.as_str() == "B.Cu";
        for pad in &fp.pads {
            let mut nm = pad_name(pad.w, pad.h, pad.drill.is_some());
            if back {
                nm.push_str("_B");
            }
            if seen.contains(&nm) {
                continue;
            }
            seen.push(nm.clone());
            let (hw, hh) = (pad.w * 500.0, pad.h * 500.0);
            let mut shapes = String::new();
            let face = if back { "B.Cu" } else { "F.Cu" };
            shapes.push_str(&format!(
                "      (shape (rect {} {} {} {} {}))\n",
                face,
                u(-hw),
                u(-hh),
                u(hw),
                u(hh)
            ));
            if pad.drill.is_some() {
                shapes.push_str(&format!(
                    "      (shape (rect B.Cu {} {} {} {}))\n",
                    u(-hw),
                    u(-hh),
                    u(hw),
                    u(hh)
                ));
            }
            o.push_str(&format!("    (padstack {}\n{}      (attach off)\n    )\n", nm, shapes));
        }
    }
    let via_name = via_padstack(b.board.layers, b.board.via_size, b.board.via_drill);
    {
        let name = via_name.clone();
        let d = (b.board.via_size * 1000.0).round() as i64;
        let mut shapes = String::new();
        for l in ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"] {
            if four || l == "F.Cu" || l == "B.Cu" {
                shapes.push_str(&format!("      (shape (circle {} {}))\n", l, d));
            }
        }
        o.push_str(&format!("    (padstack {}\n{}      (attach off)\n    )\n", name, shapes));
    }
    o.push_str("  )\n");

    // network
    o.push_str("  (network\n");
    // The poured net is not routed on purpose: the pour already connects every
    // one of its pads, and a router asked to tie them together as well will
    // spend the whole board on redundant stubs that end in the middle of the
    // plane. Leaving it out is how a two-layer board is normally done.
    // The poured net is not routed: the pour connects every one of its pads,
    // and a router asked to draw it anyway spends the board on stubs that end
    // in the middle of the plane.
    let poured = b.pour.as_ref().map(|p| p.net_index);
    for (i, net) in b.nets.iter().enumerate() {
        if i == 0 || net.is_empty() || Some(i) == poured {
            continue;
        }
        let mut pins = Vec::new();
        for fp in &b.footprints {
            for pad in &fp.pads {
                if pad.net == i {
                    pins.push(format!("{}-{}", fp.reference, pad.number));
                }
            }
        }
        if pins.is_empty() {
            continue;
        }
        o.push_str(&format!("    (net {}\n      (pins", net));
        for (k, p) in pins.iter().enumerate() {
            if k % 8 == 0 {
                o.push_str("\n       ");
            }
            o.push_str(&format!(" {}", p));
        }
        o.push_str(&format!(")\n      (via \"{}\")\n    )\n", via_name));
    }
    o.push_str("  )\n");
    o.push_str(")\n");
    o
}