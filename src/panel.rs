//! Panelisation: put the same board on one sheet several times, with a mill
//! gap between copies and a rail around the outside.
//!
//! A panel is not a bigger board. Every copy keeps its own outline, and those
//! outlines are what the fabricator mills out — so the panel file carries the
//! outer rectangle plus one closed rectangle per copy, and the copper, drills
//! and parts are copied verbatim at an offset. Nothing is re-placed and nothing
//! is re-routed: a panel that differs from the board it came from is a bug.

use crate::board::PlacedBoard;
use crate::model::BoardSpec;

/// Offset of copy `(c, r)` in board coordinates.
pub fn offsets(w: f64, h: f64, cols: usize, rows: usize, gap: f64, rail: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            out.push((rail + c as f64 * (w + gap), rail + r as f64 * (h + gap)));
        }
    }
    out
}

pub fn panel_size(w: f64, h: f64, cols: usize, rows: usize, gap: f64, rail: f64) -> (f64, f64) {
    (
        rail * 2.0 + cols as f64 * w + (cols as f64 - 1.0) * gap,
        rail * 2.0 + rows as f64 * h + (rows as f64 - 1.0) * gap,
    )
}

/// Rebuild the board as a panel of itself.
///
/// Reference designators get a `_c-r` suffix per copy: KiCad rejects duplicate
/// references, and a fabricator reads the suffix as "which copy" rather than as
/// a different part. Nets are untouched, so the copper still means the same
/// thing on every copy.
pub fn build(b: &PlacedBoard, cols: usize, rows: usize, gap: f64, rail: f64) -> PlacedBoard {
    let (w, h) = (b.board.width, b.board.height);
    let offs = offsets(w, h, cols, rows, gap, rail);
    let (pw, ph) = panel_size(w, h, cols, rows, gap, rail);

    let mut footprints = Vec::new();
    let mut tracks = Vec::new();
    let mut vias = Vec::new();
    let mut holes = Vec::new();
    let mut copper_top: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut copper_bottom: Vec<Vec<(f64, f64)>> = Vec::new();

    for (k, &(dx, dy)) in offs.iter().enumerate() {
        for fp in &b.footprints {
            let mut pads = Vec::new();
            for pad in &fp.pads {
                pads.push(crate::board::AbsPad {
                    number: pad.number.clone(),
                    x: pad.x + dx,
                    y: pad.y + dy,
                    w: pad.w,
                    h: pad.h,
                    shape: pad.shape,
                    drill: pad.drill,
                    net: pad.net,
                });
            }
            footprints.push(crate::board::PlacedFp {
                reference: format!("{}_{}-{}", fp.reference, k / cols + 1, k % cols + 1),
                value: fp.value.clone(),
                lib_name: fp.lib_name.clone(),
                x: fp.x + dx,
                y: fp.y + dy,
                rot: fp.rot,
                layer: fp.layer,
                pads,
            });
        }
        for t in &b.tracks {
            tracks.push(crate::board::Track {
                x1: t.x1 + dx,
                y1: t.y1 + dy,
                x2: t.x2 + dx,
                y2: t.y2 + dy,
                width: t.width,
                layer: t.layer,
                net: t.net,
            });
        }
        for v in &b.vias {
            vias.push(crate::board::Via { x: v.x + dx, y: v.y + dy, size: v.size, drill: v.drill, net: v.net });
        }
        for hole in &b.holes {
            holes.push(crate::model::Hole { x: hole.x + dx, y: hole.y + dy, d: hole.d });
        }
        for poly in &b.copper_top {
            copper_top.push(poly.iter().map(|&(x, y)| (x + dx, y + dy)).collect());
        }
        for poly in &b.copper_bottom {
            copper_bottom.push(poly.iter().map(|&(x, y)| (x + dx, y + dy)).collect());
        }
    }

    PlacedBoard {
        board: BoardSpec {
            width: pw,
            height: ph,
            thickness: b.board.thickness,
            corner_r: 0.0,
            layers: b.board.layers,
            via_size: b.board.via_size,
            via_drill: b.board.via_drill,
            planes: b.board.planes.clone(),
        },
        pour: b.pour.clone(),
        tracks,
        vias,
        nets: b.nets.clone(),
        holes,
        copper_top,
        copper_bottom,
        copper_inner: vec![Vec::new(), Vec::new()],
        footprints,
    }
}

/// Edge.Cuts lines for every copy's own outline. `to_kicad_pcb` writes the
/// panel's outer rectangle; these are the holes the fabricator mills inside it.
pub fn inner_outlines(b: &PlacedBoard, cols: usize, rows: usize, gap: f64, rail: f64) -> String {
    let (w, h) = (b.board.width, b.board.height);
    let mut o = String::new();
    for &(dx, dy) in &offsets(w, h, cols, rows, gap, rail) {
        let (x0, y0) = (dx, dy);
        let (x1, y1) = (dx + w, dy + h);
        for (a, c) in [
            ((x0, y0), (x1, y0)),
            ((x1, y0), (x1, y1)),
            ((x1, y1), (x0, y1)),
            ((x0, y1), (x0, y0)),
        ] {
            o.push_str(&format!(
                "  (gr_line (start {} {}) (end {} {}) (stroke (width 0.1) (type solid)) (layer \"Edge.Cuts\"))\n",
                fmt(a.0), fmt(a.1), fmt(c.0), fmt(c.1)
            ));
        }
    }
    o
}

fn fmt(v: f64) -> String {
    let s = format!("{:.4}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Splice extra Edge.Cuts geometry into a finished board file, before the
/// closing paren.
pub fn splice_outline(board: String, extra: &str) -> String {
    match board.rfind(')') {
        Some(i) => {
            let mut s = String::with_capacity(board.len() + extra.len());
            s.push_str(&board[..i]);
            s.push_str(extra);
            s.push_str(&board[i..]);
            s
        }
        None => board,
    }
}
