//! L2: minimal SVG renderer for human review.
//!
//! Not a GUI — just enough output to eyeball a layout in a browser or an image
//! viewer. Copper on dark green, silkscreen reference designators, dimension
//! callouts. Deterministic: same board -> same SVG bytes.

use crate::board::PlacedBoard;
use crate::footprint::PadShape;
use crate::sexpr::fmt_num;

/// `layer`: `None` draws every copper layer, `Some(0)` the front, `Some(3)` the
/// back, `Some(1)`/`Some(2)` the inner pair. Pads stay in every view — they are
/// the context that makes a track readable.
pub fn to_svg_layer(b: &PlacedBoard, scale: f64, layer: Option<u8>) -> String {
    // `layer`: None draws every copper layer, Some(n) only that one — 0 = F.Cu,
    // 1/2 = the inner pair, 3 = B.Cu. Pads stay in every view as context.
    let show = |l: u8| layer.map_or(true, |o| o == l);
    let margin = 4.0;
    let w = b.board.width * scale + margin * 2.0 * scale;
    let h = b.board.height * scale + margin * 2.0 * scale;
    let m = margin * scale;

    let mut s = String::new();
    s.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.0}\" height=\"{:.0}\" viewBox=\"0 0 {:.0} {:.0}\">\n",
        w, h, w, h
    ));
    s.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#0d1117\"/>\n");
    s.push_str(&format!(
        "<g transform=\"translate({:.2},{:.2}) scale({})\">\n",
        m, m, fmt_num(scale)
    ));

    // board substrate: darker on an inner-layer view so the plane reads as
    // copper rather than as the substrate it sits on
    let base = if matches!(layer, Some(1) | Some(2)) { "#0a1f18" } else { "#0b3b2b" };
    s.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\" stroke=\"#2ea043\" stroke-width=\"0.1\"/>\n",
        fmt_num(b.board.width), fmt_num(b.board.height), fmt_num(b.board.corner_r), base
    ));

    // pour fill, slightly lighter than the substrate so the plane reads as
    // copper under mask rather than as empty board
    let mut plane = String::new();
    // Prefer what the file says it filled; a board straight out of `build` has
    // no fill yet, so compute the same rings the writer would have.
    let (top, bottom) = if b.copper_top.is_empty() && b.copper_bottom.is_empty() {
        match &b.pour {
            Some(p) => (crate::fill::fill(b, p, 0), crate::fill::fill(b, p, 3)),
            None => (Vec::new(), Vec::new()),
        }
    } else {
        (b.copper_top.clone(), b.copper_bottom.clone())
    };
    // The plane stops 0.5 mm short of the edge, and on a 0.1 mm grid that
    // offset turns into a visible staircase along the rounded corners. A band
    // of substrate in the exact board shape covers it: it hides only the
    // sliver that is genuinely bare board.
    s.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"none\" stroke=\"#0b3b2b\" stroke-width=\"0.95\"/>\n",
        fmt_num(b.board.width), fmt_num(b.board.height), fmt_num(b.board.corner_r)
    ));
    for ring in bottom.iter().chain(top.iter()) {
        plane.push_str("<path d=\"M");
        for (i, (x, y)) in ring.iter().enumerate() {
            if i > 0 {
                plane.push('L');
            }
            plane.push_str(&format!("{} {}", fmt_num(*x), fmt_num(*y)));
        }
        plane.push_str("Z\" fill=\"#1b7a58\"/>\n");
    }
    s.push_str(&plane);

    // Inner-layer view: the plane only exists on the inner copper, so it is
    // computed on demand instead of coming from the cached front/back fill.
    if let Some(cu) = layer {
        if cu == 1 || cu == 2 {
            let idx = (cu - 1) as usize;
            let cached = b.copper_inner.get(idx).cloned().unwrap_or_default();
            let rings = if !cached.is_empty() {
                cached
            } else {
                b.pour.as_ref().map(|p| crate::fill::fill(b, p, cu)).unwrap_or_default()
            };
            {
                for ring in rings {
                    if ring.len() < 3 {
                        continue;
                    }
                    plane.push_str("<path d=\"");
                    for (i, (x, y)) in ring.iter().enumerate() {
                        plane.push_str(&format!(
                            "{}{},{} ",
                            if i == 0 { "M" } else { "L" },
                            fmt_num(*x),
                            fmt_num(*y)
                        ));
                    }
                    plane.push_str("Z\" fill=\"#1b7a58\"/>\n");
                }
                s.push_str(&plane);
            }
        }
    }

    // copper tracks: back layer first, so front copper reads on top
    for t in &b.tracks {
        if t.layer != 3 || !show(3) {
            continue;
        }
        s.push_str(&format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#1f6feb\" stroke-width=\"{}\" stroke-linecap=\"round\" opacity=\"0.5\"/>\n",
            fmt_num(t.x1), fmt_num(t.y1), fmt_num(t.x2), fmt_num(t.y2), fmt_num(t.width)
        ));
    }
    for t in &b.tracks {
        if t.layer != 0 || !show(0) {
            continue;
        }
        s.push_str(&format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#c9a227\" stroke-width=\"{}\" stroke-linecap=\"round\"/>\n",
            fmt_num(t.x1), fmt_num(t.y1), fmt_num(t.x2), fmt_num(t.y2), fmt_num(t.width)
        ));
    }

    // inner copper: same stroke language, different colours so a screenshot of
    // each layer is unambiguous
    for (cu, colour) in [(1u8, "#2ea043"), (2u8, "#8957e5")] {
        for t in &b.tracks {
            if t.layer != cu || !show(cu) {
                continue;
            }
            s.push_str(&format!(
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" opacity=\"0.85\"/>\n",
                fmt_num(t.x1), fmt_num(t.y1), fmt_num(t.x2), fmt_num(t.y2), colour, fmt_num(t.width)
            ));
        }
    }

    // pads
    for fp in &b.footprints {
        for p in &fp.pads {
            // On an inner-layer view only plated barrels exist; surface pads
            // would sit on copper they do not actually touch.
            let inner_view = matches!(layer, Some(1) | Some(2));
            if inner_view && p.drill.is_none() {
                continue;
            }
            let color = if p.drill.is_some() { "#e3b341" } else { "#d29922" };
            match p.shape {
                PadShape::Circle => s.push_str(&format!(
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{}\"/>\n",
                    fmt_num(p.x), fmt_num(p.y), fmt_num(p.w.min(p.h) / 2.0), color
                )),
                PadShape::Oval => {
                    let rx = p.w.min(p.h) / 2.0;
                    s.push_str(&format!(
                        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\"/>\n",
                        fmt_num(p.x - p.w / 2.0), fmt_num(p.y - p.h / 2.0),
                        fmt_num(p.w), fmt_num(p.h), fmt_num(rx), color
                    ));
                }
                _ => s.push_str(&format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\"/>\n",
                    fmt_num(p.x - p.w / 2.0), fmt_num(p.y - p.h / 2.0),
                    fmt_num(p.w), fmt_num(p.h),
                    fmt_num(0.2_f64.min(p.w * 0.25).min(p.h * 0.25)), color
                )),
            }
        }
    }

    // through-hole drills
    for fp in &b.footprints {
        for p in &fp.pads {
            if let Some(d) = p.drill {
                s.push_str(&format!(
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"#0d1117\"/>\n",
                    fmt_num(p.x), fmt_num(p.y), fmt_num(d / 2.0)
                ));
            }
        }
    }

    // vias, drawn over the copper they stitch
    for v in &b.vias {
        s.push_str(&format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"#c9a227\" stroke=\"#0d1117\" stroke-width=\"0.08\"/>\n",
            fmt_num(v.x), fmt_num(v.y), fmt_num(v.size / 2.0)
        ));
        s.push_str(&format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"#0d1117\"/>\n",
            fmt_num(v.x), fmt_num(v.y), fmt_num(v.drill / 2.0)
        ));
    }

    // Mounting holes: paint the keep-out ring in substrate colour first. The
    // fill works on a 0.2 mm grid, so the hole's clearance comes out with
    // stair-stepped edges; a circle of the same radius hides that without
    // hiding anything real, because nothing is routed inside a keep-out.
    for h in &b.holes {
        s.push_str(&format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"#0b3b2b\"/>\n",
            fmt_num(h.x), fmt_num(h.y), fmt_num(h.d / 2.0 + 0.45)
        ));
    }

    // NPTH mounting holes: bare board, no annular ring
    for h in &b.holes {
        s.push_str(&format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"#0d1117\" stroke=\"#3b4a44\" stroke-width=\"0.06\"/>\n",
            fmt_num(h.x), fmt_num(h.y), fmt_num(h.d / 2.0)
        ));
    }

    // silkscreen outline around each part, so a board reads as assembled
    // parts rather than as a field of pads
    for fp in &b.footprints {
        let (x0, y0, x1, y1) = fp.pad_bbox();
        let (x0, y0, x1, y1) = (x0 - 0.25, y0 - 0.25, x1 + 0.25, y1 + 0.25);
        // A part is not just its pads: filling the body is what makes a render
        // read as an assembled board instead of a field of gold rectangles.
        s.push_str(&format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#0d1013\" fill-opacity=\"0.62\" stroke=\"#c9d1d9\" stroke-width=\"0.12\" stroke-opacity=\"0.5\"/>\n",
            fmt_num(x0), fmt_num(y0), fmt_num(x1 - x0), fmt_num(y1 - y0)
        ));
    }

    // Reference designators, placed by the same routine the Gerber writer and
    // the DRC use. A designator dropped blindly above the part stacks on top of
    // its neighbour as soon as two 0402s sit side by side.
    const CAP: f64 = 1.3;
    let refs = crate::gerber::reference_positions(b, CAP);
    for (i, fp) in b.footprints.iter().enumerate() {
        let (tx, ty, _rot) = refs[i];
        let tw = crate::silk_font::width(&fp.reference, CAP);
        s.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" font-family=\"monospace\" font-size=\"1.6\" fill=\"#e6edf3\" text-anchor=\"middle\">{}</text>\n",
            fmt_num(tx + tw / 2.0),
            fmt_num(ty + CAP * 0.78),
            fp.reference
        ));
    }

    // dimension callout
    s.push_str(&format!(
        "<text x=\"{}\" y=\"{}\" font-family=\"monospace\" font-size=\"1.4\" fill=\"#8b949e\" text-anchor=\"end\">{} x {} mm</text>\n",
        fmt_num(b.board.width - 0.5),
        fmt_num(b.board.height - 0.5),
        fmt_num(b.board.width),
        fmt_num(b.board.height)
    ));

    s.push_str("</g>\n</svg>\n");
    s
}