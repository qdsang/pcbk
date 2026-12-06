//! Board outline, shared by the .kicad_pcb writer and the Gerber exporter.
//!
//! One source of truth matters here: if the file says the corner is round and
//! the Gerber says it is square, a fab house cuts one of them and the customer
//! finds out after paying for the panel.

/// A single outline segment. Arcs are always 90° corner fillets in this tool,
/// which keeps `mid` derivable and avoids a general arc-fitting problem.
#[derive(Debug, Clone, Copy)]
pub enum Seg {
    Line {
        a: (f64, f64),
        b: (f64, f64),
    },
    Arc {
        start: (f64, f64),
        mid: (f64, f64),
        end: (f64, f64),
        center: (f64, f64),
    },
}

/// Corner fillet radius actually usable on a `w × h` board.
///
/// A radius of half the short side turns the rectangle into a stadium; larger
/// than that has no geometric meaning, so it is clamped rather than rejected —
/// a netlist asking for `r100` on a 40 mm board still produces a legal board.
pub fn effective_radius(w: f64, h: f64, r: f64) -> f64 {
    let limit = w.min(h) / 2.0;
    if !r.is_finite() || r <= 0.0 {
        0.0
    } else {
        r.min(limit)
    }
}

/// Walk the outline clockwise as seen on screen (y grows downward):
/// top edge → right → bottom → left, with a fillet at each corner.
pub fn segments(w: f64, h: f64, r: f64) -> Vec<Seg> {
    let r = effective_radius(w, h, r);
    if r <= 0.0 {
        return vec![
            Seg::Line { a: (0.0, 0.0), b: (w, 0.0) },
            Seg::Line { a: (w, 0.0), b: (w, h) },
            Seg::Line { a: (w, h), b: (0.0, h) },
            Seg::Line { a: (0.0, h), b: (0.0, 0.0) },
        ];
    }

    let corner = |start: (f64, f64), end: (f64, f64), center: (f64, f64)| -> Seg {
        // For a 90° fillet the midpoint lies on the angle bisector, which is
        // exactly the direction of (start-c) + (end-c).
        let vx = (start.0 - center.0) + (end.0 - center.0);
        let vy = (start.1 - center.1) + (end.1 - center.1);
        let len = (vx * vx + vy * vy).sqrt();
        let (ux, uy) = if len > 0.0 { (vx / len, vy / len) } else { (1.0, 0.0) };
        Seg::Arc {
            start,
            mid: (center.0 + ux * r, center.1 + uy * r),
            end,
            center,
        }
    };

    vec![
        Seg::Line { a: (r, 0.0), b: (w - r, 0.0) },
        corner((w - r, 0.0), (w, r), (w - r, r)),
        Seg::Line { a: (w, r), b: (w, h - r) },
        corner((w, h - r), (w - r, h), (w - r, h - r)),
        Seg::Line { a: (w - r, h), b: (r, h) },
        corner((r, h), (0.0, h - r), (r, h - r)),
        Seg::Line { a: (0.0, h - r), b: (0.0, r) },
        corner((0.0, r), (r, 0.0), (r, r)),
    ]
}