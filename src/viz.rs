//! L2: minimal SVG renderer for human review.
//!
//! Not a GUI — just enough output to eyeball a layout in a browser or an image
//! viewer. Copper on dark green, silkscreen reference designators, dimension
//! callouts. Deterministic: same board -> same SVG bytes.

use crate::board::PlacedBoard;
use crate::footprint::PadShape;
use crate::sexpr::fmt_num;

pub fn to_svg(b: &PlacedBoard, scale: f64) -> String {
    to_svg_layer(b, scale, None)
}

/// `layer`: `None` draws both sides, `Some(true)` only the back, `Some(false)`
/// only the front. Pads and the pour stay in every view — they are the context
/// that makes a track on one side readable.
pub fn to_svg_layer(b: &PlacedBoard, scale: f64, layer: Option<bool>) -> String {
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

    // board substrate
    s.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"#0b3b2b\" stroke=\"#2ea043\" stroke-width=\"0.1\"/>\n",
        fmt_num(b.board.width), fmt_num(b.board.height), fmt_num(b.board.corner_r)
    ));

    // pour fill, slightly lighter than the substrate so the plane reads as
    // copper under mask rather than as empty board
    let mut plane = String::new();
    // Prefer what the file says it filled; a board straight out of `build` has
    // no fill yet, so compute the same rings the writer would have.
    let (top, bottom) = if b.copper_top.is_empty() && b.copper_bottom.is_empty() {
        match &b.pour {
            Some(p) => (crate::fill::fill(b, p, false), crate::fill::fill(b, p, true)),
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
        plane.push_str("Z\" fill=\"#17624a\"/>\n");
    }
    s.push_str(&plane);

    // copper tracks: back layer first, so front copper reads on top
    for t in &b.tracks {
        if !t.back {
            continue;
        }
        if layer == Some(false) {
            continue;
        }
        s.push_str(&format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#1f6feb\" stroke-width=\"{}\" stroke-linecap=\"round\" opacity=\"0.5\"/>\n",
            fmt_num(t.x1), fmt_num(t.y1), fmt_num(t.x2), fmt_num(t.y2), fmt_num(t.width)
        ));
    }
    for t in &b.tracks {
        if t.back {
            continue;
        }
        if layer == Some(true) {
            continue;
        }
        s.push_str(&format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#c9a227\" stroke-width=\"{}\" stroke-linecap=\"round\"/>\n",
            fmt_num(t.x1), fmt_num(t.y1), fmt_num(t.x2), fmt_num(t.y2), fmt_num(t.width)
        ));
    }

    // pads
    for fp in &b.footprints {
        for p in &fp.pads {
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

    // reference designators above each part
    for fp in &b.footprints {
        let (x0, y0, _, _) = fp.pad_bbox();
        s.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" font-family=\"monospace\" font-size=\"1.6\" fill=\"#e6edf3\" text-anchor=\"middle\">{}</text>\n",
            fmt_num((x0 + fp.pad_bbox().2) / 2.0),
            fmt_num(y0 - 0.8),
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