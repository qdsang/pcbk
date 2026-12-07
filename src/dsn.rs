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

pub fn export(b: &PlacedBoard, name: &str) -> String {
    let mut o = String::new();
    o.push_str(&format!("(pcb {}\n", name));
    o.push_str("  (parser\n    (string_quote \")\n    (space_in_quoted_tokens on)\n    (host_cad \"pcbk\")\n    (host_version \"0.1\")\n  )\n");
    o.push_str("  (resolution um 10)\n  (unit um)\n");

    // structure: layers, board edge, via, default rules
    o.push_str("  (structure\n");
    o.push_str("    (layer F.Cu\n      (type signal)\n      (property\n        (index 0)\n      )\n    )\n");
    o.push_str("    (layer B.Cu\n      (type signal)\n      (property\n        (index 1)\n      )\n    )\n");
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
    o.push_str("    (via \"Via[0-1]_600:300_um\")\n");
    o.push_str(&format!(
        "    (rule\n      (width {})\n      (clearance {})\n    )\n",
        u(200.0),
        u(200.0)
    ));
    o.push_str("  )\n");

    // placement
    o.push_str("  (placement\n");
    for fp in &b.footprints {
        o.push_str(&format!("    (component \"{}\"\n", fp.lib_name));
        o.push_str(&format!(
            "      (place {} {} {} front {})\n",
            fp.reference,
            x_of(fp.x),
            y_of(fp.y),
            u(fp.rot)
        ));
        o.push_str("    )\n");
    }
    o.push_str("  )\n");

    // library: one image per distinct footprint, one padstack per pad shape
    o.push_str("  (library\n");
    let mut images: Vec<&str> = Vec::new();
    for fp in &b.footprints {
        if images.contains(&fp.lib_name.as_str()) {
            continue;
        }
        images.push(&fp.lib_name);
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
        o.push_str(&format!("    (image \"{}\"\n", fp.lib_name));
        o.push_str(&format!(
            "      (outline (path signal 100  {} {}  {} {}  {} {}  {} {}))\n",
            u(bx.0 * 1000.0),
            u(-by.0 * 1000.0),
            u(bx.1 * 1000.0),
            u(-by.0 * 1000.0),
            u(bx.1 * 1000.0),
            u(-by.1 * 1000.0),
            u(bx.0 * 1000.0),
            u(-by.1 * 1000.0)
        ));
        for pad in &fp.pads {
            let (lx, ly) = local(pad.x, pad.y);
            o.push_str(&format!(
                "      (pin {} {} {} {})\n",
                pad_name(pad.w, pad.h, pad.drill.is_some()),
                pad.number,
                u(lx * 1000.0),
                u(-ly * 1000.0)
            ));
        }
        o.push_str("    )\n");
    }

    // padstacks, one per distinct pad geometry
    let mut seen: Vec<String> = Vec::new();
    for fp in &b.footprints {
        for pad in &fp.pads {
            let nm = pad_name(pad.w, pad.h, pad.drill.is_some());
            if seen.contains(&nm) {
                continue;
            }
            seen.push(nm.clone());
            let (hw, hh) = (pad.w * 500.0, pad.h * 500.0);
            let mut shapes = String::new();
            shapes.push_str(&format!(
                "      (shape (rect F.Cu {} {} {} {}))\n",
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
    o.push_str("    (padstack \"Via[0-1]_600:300_um\"\n      (shape (circle F.Cu 600))\n      (shape (circle B.Cu 600))\n      (attach off)\n    )\n");
    o.push_str("  )\n");

    // network
    o.push_str("  (network\n");
    // The poured net is not routed on purpose: the pour already connects every
    // one of its pads, and a router asked to tie them together as well will
    // spend the whole board on redundant stubs that end in the middle of the
    // plane. Leaving it out is how a two-layer board is normally done.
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
        o.push_str(")\n    )\n");
    }
    o.push_str("  )\n");
    o.push_str(")\n");
    o
}