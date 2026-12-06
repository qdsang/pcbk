//! L2: minimal SVG renderer for human review.
//!
//! Not a GUI — just enough output to eyeball a layout in a browser or an image
//! viewer. Copper on dark green, silkscreen reference designators, dimension
//! callouts. Deterministic: same board -> same SVG bytes.

use crate::board::PlacedBoard;
use crate::footprint::PadShape;
use crate::sexpr::fmt_num;

pub fn to_svg(b: &PlacedBoard, scale: f64) -> String {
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
        "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" rx=\"1.5\" fill=\"#0f4d3a\" stroke=\"#2ea043\" stroke-width=\"0.1\"/>\n",
        fmt_num(b.board.width), fmt_num(b.board.height)
    ));

    // copper tracks: back layer first, so front copper reads on top
    for t in &b.tracks {
        if !t.back {
            continue;
        }
        s.push_str(&format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#1f6feb\" stroke-width=\"{}\" stroke-linecap=\"round\" opacity=\"0.55\"/>\n",
            fmt_num(t.x1), fmt_num(t.y1), fmt_num(t.x2), fmt_num(t.y2), fmt_num(t.width)
        ));
    }
    for t in &b.tracks {
        if t.back {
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