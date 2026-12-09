//! L2: deterministic design-rule checks.
//!
//! Scope is deliberately narrow and honest: these are *geometry* rules that can
//! be decided from the board file alone. Electrical correctness (power
//! integrity, EMC, decoupling adequacy) is out of scope and the report says so.
//!
//! Geometry note: pad-to-pad distance uses exact circle math for circular pads
//! and an axis-aligned-box metric for rectangular / rounded pads. The box metric
//! is exact for rectangles and slightly conservative at rounded corners, so it
//! can over-report but never under-reports a violation.

use crate::board::{AbsPad, PlacedBoard};
use crate::footprint::PadShape;
use crate::sexpr::fmt_num;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warn,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warn => "warn",
        }
    }
}

/// Tolerance for float comparison. Two pads sitting exactly at the rule limit
/// must pass, otherwise 0.15 vs 0.15 reports as a violation.
const EPS: f64 = 1e-6;

#[derive(Debug, Clone)]
pub struct Violation {
    pub rule: &'static str,
    pub severity: Severity,
    pub where_: String,
    pub measured: f64,
    pub required: f64,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct Rules {
    /// minimum copper-to-copper clearance, mm
    pub clearance: f64,
    /// minimum copper to board edge, mm
    pub edge_clearance: f64,
    /// minimum annular ring, mm
    pub min_annular: f64,
    /// minimum drill diameter a fab can produce, mm
    pub min_drill: f64,
    /// minimum wall-to-wall distance between two drilled holes, mm
    pub hole_to_hole: f64,
}

impl Default for Rules {
    fn default() -> Self {
        // Matches a common 4-layer, 1oz prototype process (JLC/PCBWay class):
        // 0.15 mm spacing, 0.3 mm edge clearance, 0.13 mm annular ring,
        // 0.2 mm minimum drill.
        Rules {
            clearance: 0.15,
            edge_clearance: 0.30,
            min_annular: 0.13,
            min_drill: 0.20,
            hole_to_hole: 0.45,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DrcReport {
    pub violations: Vec<Violation>,
    pub rules: Rules,
    pub pad_count: usize,
    pub net_count: usize,
    pub part_count: usize,
}

impl DrcReport {
    pub fn errors(&self) -> usize {
        self.violations.iter().filter(|v| v.severity == Severity::Error).count()
    }
    pub fn warnings(&self) -> usize {
        self.violations.iter().filter(|v| v.severity == Severity::Warn).count()
    }
    pub fn ok(&self) -> bool {
        self.errors() == 0
    }
}

pub(crate) fn pad_half(p: &AbsPad) -> (f64, f64) {
    (p.w / 2.0, p.h / 2.0)
}

/// Distance between two pads (edge-to-edge, negative when overlapping).
fn pad_distance(a: &AbsPad, b: &AbsPad) -> f64 {
    let round = |p: &AbsPad| matches!(p.shape, PadShape::Circle | PadShape::Oval);
    if round(a) && round(b) {
        let ra = a.w.min(a.h) / 2.0;
        let rb = b.w.min(b.h) / 2.0;
        let d = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
        return d - ra - rb;
    }
    let (ahx, ahy) = pad_half(a);
    let (bhx, bhy) = pad_half(b);
    let dx = ((a.x - b.x).abs() - (ahx + bhx)).max(0.0);
    let dy = ((a.y - b.y).abs() - (ahy + bhy)).max(0.0);
    if dx == 0.0 && dy == 0.0 {
        // overlapping boxes: report the negative penetration depth
        let ox = (ahx + bhx) - (a.x - b.x).abs();
        let oy = (ahy + bhy) - (a.y - b.y).abs();
        return -ox.min(oy);
    }
    (dx * dx + dy * dy).sqrt()
}

fn pad_to_edge(p: &AbsPad, w: f64, h: f64) -> f64 {
    let (hx, hy) = pad_half(p);
    let left = p.x - hx;
    let right = w - (p.x + hx);
    let top = p.y - hy;
    let bottom = h - (p.y + hy);
    left.min(right).min(top).min(bottom)
}

pub fn run(b: &PlacedBoard, rules: &Rules) -> DrcReport {
    let mut v: Vec<Violation> = Vec::new();
    let (w, h) = (b.board.width, b.board.height);

    if w <= 0.0 || h <= 0.0 {
        v.push(Violation {
            rule: "EDGE_MISSING",
            severity: Severity::Error,
            where_: "board".into(),
            measured: 0.0,
            required: 1.0,
            message: "no Edge.Cuts outline found; board dimensions are unknown".into(),
        });
    }

    // Flatten pads with their owner for readable messages.
    struct Tagged<'a> {
        fp: &'a str,
        pad: &'a AbsPad,
        // Solder-side parts cannot clash with front-side copper, and a
        // through-hole header is on both sides, so it never gets a pass.
        back: bool,
        through: bool,
    }
    let mut all: Vec<Tagged> = Vec::new();
    for fp in &b.footprints {
        for p in &fp.pads {
            all.push(Tagged {
                fp: &fp.reference,
                pad: p,
                back: fp.layer.as_str() == "B.Cu",
                through: p.drill.is_some(),
            });
        }
    }

    // R1: part outside the board outline
    for fp in &b.footprints {
        let (x0, y0, x1, y1) = fp.pad_bbox();
        if fp.pads.is_empty() {
            continue;
        }
        if x0 < 0.0 || y0 < 0.0 || x1 > w || y1 > h {
            v.push(Violation {
                rule: "PART_OUTSIDE",
                severity: Severity::Error,
                where_: fp.reference.clone(),
                measured: 0.0,
                required: 0.0,
                message: format!(
                    "{} pads extend outside the outline (bbox {} {} -> {} {})",
                    fp.reference,
                    fmt_num(x0), fmt_num(y0), fmt_num(x1), fmt_num(y1)
                ),
            });
        }
    }

    // R2: copper to board edge
    if w > 0.0 && h > 0.0 {
        for t in &all {
            let d = pad_to_edge(t.pad, w, h);
            if d < rules.edge_clearance - EPS {
                v.push(Violation {
                    rule: "EDGE_CLEARANCE",
                    severity: if d < 0.0 { Severity::Error } else { Severity::Warn },
                    where_: format!("{}.{}", t.fp, t.pad.number),
                    measured: d,
                    required: rules.edge_clearance,
                    message: format!(
                        "copper is {} mm from the board edge (requires {} mm)",
                        fmt_num(d), fmt_num(rules.edge_clearance)
                    ),
                });
            }
        }
    }

    // R3: pad to pad clearance across different nets (and unconnected pads)
    for i in 0..all.len() {
        for j in (i + 1)..all.len() {
            let a = all[i].pad;
            let bpad = all[j].pad;
            if a.net != 0 && a.net == bpad.net {
                continue; // same net: shorts are legal by definition
            }
            if all[i].fp == all[j].fp {
                continue; // within one footprint, the package geometry defines it
            }
            if all[i].back != all[j].back && !all[i].through && !all[j].through {
                continue; // opposite sides
            }
            let d = pad_distance(a, bpad);
            if d < rules.clearance - EPS {
                v.push(Violation {
                    rule: "CLEARANCE",
                    severity: Severity::Error,
                    where_: format!(
                        "{}.{} <-> {}.{}",
                        all[i].fp, a.number, all[j].fp, bpad.number
                    ),
                    measured: d,
                    required: rules.clearance,
                    message: format!(
                        "pad spacing {} mm is below {} mm",
                        fmt_num(d), fmt_num(rules.clearance)
                    ),
                });
            }
        }
    }

    // R4: annular ring and drill size on through-hole pads
    for t in &all {
        if let Some(d) = t.pad.drill {
            let ann = (t.pad.w.min(t.pad.h) - d) / 2.0;
            if ann < rules.min_annular - EPS {
                v.push(Violation {
                    rule: "ANNULAR_RING",
                    severity: Severity::Error,
                    where_: format!("{}.{}", t.fp, t.pad.number),
                    measured: ann,
                    required: rules.min_annular,
                    message: format!(
                        "annular ring {} mm is below {} mm",
                        fmt_num(ann), fmt_num(rules.min_annular)
                    ),
                });
            }
            if d < rules.min_drill - EPS {
                v.push(Violation {
                    rule: "MIN_DRILL",
                    severity: Severity::Error,
                    where_: format!("{}.{}", t.fp, t.pad.number),
                    measured: d,
                    required: rules.min_drill,
                    message: format!(
                        "drill {} mm is below the {} mm process minimum",
                        fmt_num(d), fmt_num(rules.min_drill)
                    ),
                });
            }
        }
    }

    // R4b: vias get their own annular-ring and drill check. Pads are checked
    // above, but a via's ring is `(size - drill) / 2` and nothing was looking at
    // it: `via 0.6 0.4` in a netlist passes every pad rule and still cannot be
    // plated.
    for v0 in &b.vias {
        let ann = (v0.size - v0.drill) / 2.0;
        if ann < rules.min_annular - EPS {
            v.push(Violation {
                rule: "VIA_ANNULAR",
                severity: Severity::Error,
                where_: format!("via ({}, {})", fmt_num(v0.x), fmt_num(v0.y)),
                measured: ann,
                required: rules.min_annular,
                message: format!(
                    "via ring {} mm ({} / {}) is below {} mm",
                    fmt_num(ann), fmt_num(v0.size), fmt_num(v0.drill), fmt_num(rules.min_annular)
                ),
            });
        }
        if v0.drill < rules.min_drill - EPS {
            v.push(Violation {
                rule: "MIN_DRILL",
                severity: Severity::Error,
                where_: format!("via ({}, {})", fmt_num(v0.x), fmt_num(v0.y)),
                measured: v0.drill,
                required: rules.min_drill,
                message: format!(
                    "via drill {} mm is below the {} mm process minimum",
                    fmt_num(v0.drill), fmt_num(rules.min_drill)
                ),
            });
        }
    }

    // R4c: wall-to-wall hole spacing. Two holes closer than the drill can
    // separate break out into one slot — the fab rejects the job, and the net
    // they belonged to was never the point.
    {
        let mut holes: Vec<(f64, f64, f64, String)> = Vec::new();
        for t in &all {
            if let Some(d) = t.pad.drill {
                holes.push((t.pad.x, t.pad.y, d, format!("{}.{}", t.fp, t.pad.number)));
            }
        }
        for v0 in &b.vias {
            holes.push((v0.x, v0.y, v0.drill, format!("via ({}, {})", fmt_num(v0.x), fmt_num(v0.y))));
        }
        for hh in &b.holes {
            holes.push((hh.x, hh.y, hh.d, format!("hole ({}, {})", fmt_num(hh.x), fmt_num(hh.y))));
        }
        for i in 0..holes.len() {
            for j in (i + 1)..holes.len() {
                let (ax, ay, ad, an) = &holes[i];
                let (bx, by, bd, bn) = &holes[j];
                let c = ((ax - bx).powi(2) + (ay - by).powi(2)).sqrt();
                let wall = c - ad / 2.0 - bd / 2.0;
                if wall < rules.hole_to_hole - EPS {
                    v.push(Violation {
                        rule: "HOLE_TO_HOLE",
                        severity: Severity::Error,
                        where_: format!("{} <-> {}", an, bn),
                        measured: wall,
                        required: rules.hole_to_hole,
                        message: format!(
                            "hole wall gap {} mm is below {} mm; the drills break out",
                            fmt_num(wall), fmt_num(rules.hole_to_hole)
                        ),
                    });
                }
            }
        }
    }

    // R2b: routed copper to the board edge, same rule name as pads — edge
    // clearance is a property of the board, not of the object that violates it.
    if w > 0.0 && h > 0.0 {
        for t in &b.tracks {
            let mut d = f64::MAX;
            for (x, y) in [(t.x1, t.y1), (t.x2, t.y2)] {
                d = d.min(x - t.width / 2.0)
                    .min(w - x - t.width / 2.0)
                    .min(y - t.width / 2.0)
                    .min(h - y - t.width / 2.0);
            }
            if d < rules.edge_clearance - EPS {
                v.push(Violation {
                    rule: "EDGE_CLEARANCE",
                    severity: if d < 0.0 { Severity::Error } else { Severity::Warn },
                    where_: format!(
                        "track ({},{})-({},{}) L{}",
                        fmt_num(t.x1), fmt_num(t.y1), fmt_num(t.x2), fmt_num(t.y2), t.layer
                    ),
                    measured: d,
                    required: rules.edge_clearance,
                    message: format!(
                        "track copper is {} mm from the board edge (requires {} mm)",
                        fmt_num(d), fmt_num(rules.edge_clearance)
                    ),
                });
            }
        }
        for v0 in &b.vias {
            let d = (v0.x - v0.size / 2.0)
                .min(w - v0.x - v0.size / 2.0)
                .min(v0.y - v0.size / 2.0)
                .min(h - v0.y - v0.size / 2.0);
            if d < rules.edge_clearance - EPS {
                v.push(Violation {
                    rule: "EDGE_CLEARANCE",
                    severity: if d < 0.0 { Severity::Error } else { Severity::Warn },
                    where_: format!("via ({}, {})", fmt_num(v0.x), fmt_num(v0.y)),
                    measured: d,
                    required: rules.edge_clearance,
                    message: format!(
                        "via copper is {} mm from the board edge (requires {} mm)",
                        fmt_num(d), fmt_num(rules.edge_clearance)
                    ),
                });
            }
        }
    }

    // R7: floating pour. A piece of copper with no pad or via of its net is
    // electrically dead. Only reported when the copper cache is populated, so
    // running DRC on a board read from disk simply skips it instead of lying.
    {
        let isl = crate::connect::islands(b);
        for f in &isl.floating {
            v.push(Violation {
                rule: "ISLAND",
                severity: Severity::Warn,
                where_: format!(
                    "{}.Cu @({}, {})",
                    match f.layer {
                        0 => "F",
                        1 => "In1",
                        2 => "In2",
                        _ => "B",
                    },
                    fmt_num(f.x),
                    fmt_num(f.y)
                ),
                measured: f.area,
                required: 1.0,
                message: format!(
                    "{} mm² of copper is not connected to any pad or via of its net",
                    fmt_num(f.area)
                ),
            });
        }
    }

    // R5: duplicate reference designators. The netlist parser rejects a pin on
    // two nets, but says nothing about two parts sharing one ref — and a
    // duplicated ref silently breaks the assembly file, the BOM and the
    // silkscreen at once.
    let mut seen: Vec<&str> = Vec::new();
    for fp in &b.footprints {
        if seen.contains(&fp.reference.as_str()) {
            v.push(Violation {
                rule: "DUPLICATE_REF",
                severity: Severity::Error,
                where_: fp.reference.clone(),
                measured: 2.0,
                required: 1.0,
                message: format!("reference {} appears more than once", fp.reference),
            });
        } else {
            seen.push(&fp.reference);
        }
    }

    // R6: reference designator ink landing on a pad. Placement already tries to
    // avoid this; the rule exists so the guarantee is checked rather than
    // assumed, and so a board that ran out of space says so out loud.
    const CAP: f64 = 1.0;
    let refs = crate::gerber::reference_positions(b, CAP);
    for (fi, fp) in b.footprints.iter().enumerate() {
        if fp.reference.is_empty() {
            continue;
        }
        let (tx, ty, _rot) = refs[fi];
        let strokes = crate::silk_font::strokes(&fp.reference, tx, ty, CAP);
        let mut reported = false;
        for other in &b.footprints {
            if reported {
                break;
            }
            for pad in &other.pads {
                let (px0, py0, px1, py1) = (
                    pad.x - pad.w / 2.0,
                    pad.y - pad.h / 2.0,
                    pad.x + pad.w / 2.0,
                    pad.y + pad.h / 2.0,
                );
                let hit = strokes
                    .iter()
                    .any(|(a, bnd)| seg_hits_rect(*a, *bnd, (px0, py0, px1, py1)));
                if hit {
                    v.push(Violation {
                        rule: "SILK_OVER_PAD",
                        severity: Severity::Warn,
                        where_: format!("{} -> {}.{}", fp.reference, other.reference, pad.number),
                        measured: 0.0,
                        required: 0.0,
                        message: format!(
                            "reference {} overlaps pad {}.{}; assembly may misread it",
                            fp.reference, other.reference, pad.number
                        ),
                    });
                    reported = true;
                    break;
                }
            }
        }
    }

    // Two designators on top of each other are unreadable even when neither
    // touches copper. Report it instead of silently letting the anchor fall
    // back to its first choice.
    for i in 0..b.footprints.len() {
        for j in (i + 1)..b.footprints.len() {
            let (ax, ay, _) = refs[i];
            let (bx, by, _) = refs[j];
            if b.footprints[i].reference.is_empty() || b.footprints[j].reference.is_empty() {
                continue;
            }
            let aw = crate::silk_font::width(&b.footprints[i].reference, CAP);
            let bw = crate::silk_font::width(&b.footprints[j].reference, CAP);
            if !(ax + aw < bx || bx + bw < ax || ay + CAP < by || by + CAP < ay) {
                v.push(Violation {
                    rule: "SILK_REF_OVERLAP",
                    severity: Severity::Warn,
                    where_: format!("{} / {}", b.footprints[i].reference, b.footprints[j].reference),
                    measured: 0.0,
                    required: 0.0,
                    message: format!(
                        "designators {} and {} overlap; no clear spot near the part",
                        b.footprints[i].reference, b.footprints[j].reference
                    ),
                });
            }
        }
    }

    // Stable reporting order so two runs diff cleanly.
    v.sort_by(|a, b| {
        (a.rule, &a.where_)
            .cmp(&(b.rule, &b.where_))
    });

    DrcReport {
        violations: v,
        rules: rules.clone(),
        pad_count: all.len(),
        net_count: b.nets.len().saturating_sub(1),
        part_count: b.footprints.len(),
    }
}

pub fn format_report(r: &DrcReport) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "DRC  parts={} pads={} nets={}  rules: clearance={} edge={} annular={} drill={} hole-gap={}\n",
        r.part_count,
        r.pad_count,
        r.net_count,
        fmt_num(r.rules.clearance),
        fmt_num(r.rules.edge_clearance),
        fmt_num(r.rules.min_annular),
        fmt_num(r.rules.min_drill),
        fmt_num(r.rules.hole_to_hole)
    ));
    if r.violations.is_empty() {
        s.push_str("RESULT: PASS (0 violations)\n");
        return s;
    }
    for v in &r.violations {
        s.push_str(&format!(
            "[{}] {:<16} {:<24} measured={:.3} required={:.3}  {}\n",
            v.severity.as_str(),
            v.rule,
            v.where_,
            v.measured,
            v.required,
            v.message
        ));
    }
    s.push_str(&format!(
        "RESULT: {} ({} error, {} warn)\n",
        if r.ok() { "PASS" } else { "FAIL" },
        r.errors(),
        r.warnings()
    ));
    s.push_str("NOTE: geometry/manufacturing checks only. Electrical correctness\n");
    s.push_str("      (power integrity, EMC, decoupling) requires human review.\n");
    s
}
/// Does the segment `a -> b` touch the axis-aligned box? Liang–Barsky clipping:
/// a segment misses the box only when it is fully outside one of its four slabs.
pub(crate) fn seg_hits_rect(a: (f64, f64), b: (f64, f64), r: (f64, f64, f64, f64)) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    for (p, q) in [
        (-dx, a.0 - r.0),
        (dx, r.2 - a.0),
        (-dy, a.1 - r.1),
        (dy, r.3 - a.1),
    ] {
        if p.abs() < 1e-12 {
            // parallel to this slab: reject only if it starts outside
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > t1 {
                    return false;
                }
                if t > t0 {
                    t0 = t;
                }
            } else {
                if t < t0 {
                    return false;
                }
                if t < t1 {
                    t1 = t;
                }
            }
        }
    }
    t0 <= t1
}
