//! L1: parametric footprint synthesis.
//!
//! Deliberate design choice: footprints are *computed* from package geometry,
//! not looked up in a library. A library can only cover what someone already
//! drew; a formula covers the long tail. Coefficients follow the spirit of
//! IPC-7351B (density level B / "medium"), simplified to a single clearance
//! constant per side so the numbers stay checkable by hand.
//!
//! `TOE` / `HEEL` / `SIDE` below are the pad extensions beyond the lead
//! footprint. They are exposed in `FpParams` so a caller can sweep density
//! levels (A = 0.15 conservative, B = 0.25 nominal, C = 0.35 aggressive)
//! rather than being locked to one hard-coded guess.

use crate::sexpr::fmt_num;

/// Calibrated against KiCad's official footprint library (`kicad-footprints`
/// 8.0.9, 211 MB, which is itself built to IPC-7351B). Values below were fitted
/// from real library files, not taken from the standard text.
///
/// Gull-wing (SOIC):  pad inner edge sits 0.45 mm inside the body edge,
///                    pad outer edge sits 0.45 mm past the lead tip.
/// QFP:               pad inner edge sits 0.075 mm inside the body edge,
///                    pad length ≈ 0.9 + 0.75 × pitch (1.5 mm at p=0.8).
/// Both:              pad width = lead width + 0.2 mm.
pub const SOIC_HEEL: f64 = 0.45;
pub const SOIC_TOE: f64 = 0.45;
pub const QFP_HEEL: f64 = 0.075;
pub const SIDE: f64 = 0.10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Front,
    Back,
}

impl Layer {
    pub fn as_str(&self) -> &'static str {
        match self {
            Layer::Front => "F.Cu",
            Layer::Back => "B.Cu",
        }
    }
    pub fn silk(&self) -> &'static str {
        match self {
            Layer::Front => "F.SilkS",
            Layer::Back => "B.SilkS",
        }
    }
    pub fn fab(&self) -> &'static str {
        match self {
            Layer::Front => "F.Fab",
            Layer::Back => "B.Fab",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadShape {
    Rect,
    RoundRect, // KiCad roundrect, rratio 0.25
    Circle,
    Oval,
}

#[derive(Debug, Clone)]
pub struct Pad {
    pub number: String,
    /// position relative to the part origin
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub shape: PadShape,
    /// through-hole drill diameter; `None` for SMD
    pub drill: Option<f64>,
}

#[derive(Debug, Clone)]
pub enum FootprintSpec {
    Chip { size: String, pad_w: f64, pad_h: f64, gap: f64 },
    Soic { pins: usize, pitch: f64, span: f64, lead_w: f64 },
    Qfp { pins: usize, pitch: f64, lead_w: f64, body_x: f64, body_y: f64 },
    Header { cols: usize, rows: usize, pitch: f64 },
    /// Generic escape hatch: explicit pad list, used by the verifier.
#[allow(dead_code)]
    Custom { name: String, pads: Vec<Pad> },
}

impl FootprintSpec {
    /// Library identifier written into the .kicad_pcb `footprint` field.
    pub fn lib_name(&self) -> String {
        match self {
            FootprintSpec::Chip { size, .. } => format!("pcbk:Chip_{}", size),
            FootprintSpec::Soic { pins, pitch, .. } => {
                format!("pcbk:SOIC-{}_P{}mm", pins, fmt_num(*pitch))
            }
            FootprintSpec::Qfp { pins, pitch, .. } => {
                format!("pcbk:QFP-{}_P{}mm", pins, fmt_num(*pitch))
            }
            FootprintSpec::Header { cols, rows, pitch } => {
                format!("pcbk:HDR-{}x{}_P{}mm", rows, cols, fmt_num(*pitch))
            }
            FootprintSpec::Custom { name, .. } => format!("pcbk:{}", name),
        }
    }

    pub fn pads(&self) -> Vec<Pad> {
        match self {
            FootprintSpec::Chip { pad_w, pad_h, gap, .. } => {
                let dx = (gap + pad_w) / 2.0;
                vec![
                    Pad { number: "1".into(), x: -dx, y: 0.0, w: *pad_w, h: *pad_h, shape: PadShape::RoundRect, drill: None },
                    Pad { number: "2".into(), x: dx, y: 0.0, w: *pad_w, h: *pad_h, shape: PadShape::RoundRect, drill: None },
                ]
            }
            FootprintSpec::Soic { pins, pitch, span, lead_w } => {
                let per_side = pins / 2;
                // Leads exit along X. `span` is lead tip-to-tip; body width is
                // derived from it (KiCad's SOIC family keeps body ≈ 0.65×span).
                let body_half = span * 0.65 / 2.0;
                let inner = body_half - SOIC_HEEL;
                let outer = span / 2.0 + SOIC_TOE;
                let pad_len = outer - inner;
                let row_x = (inner + outer) / 2.0;
                // same clamp as the QFP: the side growth must not eat the web,
                // a 0.95 mm SOIC with 0.8 mm pads leaves exactly the 0.15 mm
                // that most fabs will not hold
                let pad_wid = (lead_w + SIDE * 2.0).min(pitch - 0.2);
                let mut out = Vec::with_capacity(*pins);
                let y0 = (per_side as f64 - 1.0) * pitch / 2.0;
                // left column, top -> bottom (pin 1 at top-left; KiCad Y is down,
                // so "top" is negative Y — matches the official library)
                for i in 0..per_side {
                    let y = -y0 + i as f64 * pitch;
                    out.push(Pad { number: format!("{}", i + 1), x: -row_x, y, w: pad_len, h: pad_wid, shape: PadShape::RoundRect, drill: None });
                }
                // right column, bottom -> top
                for i in 0..per_side {
                    let y = y0 - i as f64 * pitch;
                    out.push(Pad { number: format!("{}", per_side + i + 1), x: row_x, y, w: pad_len, h: pad_wid, shape: PadShape::RoundRect, drill: None });
                }
                out
            }
            FootprintSpec::Qfp { pins, pitch, lead_w, body_x, body_y } => {
                let per_side = pins / 4;
                let pad_len = 0.9 + 0.75 * pitch;
                // Side growth is clamped by the pitch: on a 0.5 mm QFP the naive
                // `lead + 2*side` is 0.5 mm wide, i.e. exactly the pitch, and
                // every neighbouring pair of pads is a short. Leave 0.2 mm of
                // web instead — that is what the packages are designed for.
                let pad_wid = (lead_w + SIDE * 2.0).min(pitch - 0.2);
                let hx = body_x / 2.0 - QFP_HEEL + pad_len / 2.0;
                let hy = body_y / 2.0 - QFP_HEEL + pad_len / 2.0;
                let span_x = (per_side as f64 - 1.0) * pitch / 2.0;
                let span_y = (per_side as f64 - 1.0) * pitch / 2.0;
                let mut out = Vec::with_capacity(*pins);
                let mut n = 1;
                // left column, top -> bottom
                for i in 0..per_side {
                    let y = -span_y + i as f64 * pitch;
                    out.push(Pad { number: format!("{}", n), x: -hx, y, w: pad_len, h: pad_wid, shape: PadShape::RoundRect, drill: None });
                    n += 1;
                }
                // bottom row, left -> right (bottom = +Y)
                for i in 0..per_side {
                    let x = -span_x + i as f64 * pitch;
                    out.push(Pad { number: format!("{}", n), x, y: hy, w: pad_wid, h: pad_len, shape: PadShape::RoundRect, drill: None });
                    n += 1;
                }
                // right column, bottom -> top
                for i in 0..per_side {
                    let y = span_y - i as f64 * pitch;
                    out.push(Pad { number: format!("{}", n), x: hx, y, w: pad_len, h: pad_wid, shape: PadShape::RoundRect, drill: None });
                    n += 1;
                }
                // top row, right -> left (top = -Y)
                for i in 0..per_side {
                    let x = span_x - i as f64 * pitch;
                    out.push(Pad { number: format!("{}", n), x, y: -hy, w: pad_wid, h: pad_len, shape: PadShape::RoundRect, drill: None });
                    n += 1;
                }
                out
            }
            FootprintSpec::Header { cols, rows, pitch } => {
                let mut out = Vec::new();
                let ox = (cols - 1) as f64 * pitch / 2.0;
                let oy = (rows - 1) as f64 * pitch / 2.0;
                let mut n = 1;
                for r in 0..*rows {
                    for c in 0..*cols {
                        out.push(Pad {
                            number: format!("{}", n),
                            x: -ox + c as f64 * pitch,
                            y: oy - r as f64 * pitch,
                            w: pitch * 0.6,
                            h: pitch * 0.6,
                            shape: PadShape::Circle,
                            drill: Some(pitch * 0.32),
                        });
                        n += 1;
                    }
                }
                out
            }
            FootprintSpec::Custom { pads, .. } => pads.clone(),
        }
    }

    /// Body box (no pads) used for silkscreen and courtyard.
#[allow(dead_code)]
    pub fn body(&self) -> (f64, f64) {
        match self {
            FootprintSpec::Chip { pad_w, pad_h, gap, .. } => (gap + pad_w, *pad_h),
            FootprintSpec::Soic { pins, pitch, span, .. } => {
                // pins run along Y, so body height follows the pin stack and
                // body width follows the lead span.
                let per_side = *pins as f64 / 2.0;
                (span * 0.65, per_side * pitch)
            }
            FootprintSpec::Qfp { body_x, body_y, .. } => (*body_x, *body_y),
            FootprintSpec::Header { cols, rows, pitch } => (
                (*cols as f64) * pitch,
                (*rows as f64) * pitch,
            ),
            FootprintSpec::Custom { pads, .. } => {
                let mut x0 = f64::MAX;
                let mut x1 = f64::MIN;
                let mut y0 = f64::MAX;
                let mut y1 = f64::MIN;
                for p in pads {
                    x0 = x0.min(p.x - p.w / 2.0);
                    x1 = x1.max(p.x + p.w / 2.0);
                    y0 = y0.min(p.y - p.h / 2.0);
                    y1 = y1.max(p.y + p.h / 2.0);
                }
                if pads.is_empty() {
                    (0.0, 0.0)
                } else {
                    (x1 - x0, y1 - y0)
                }
            }
        }
    }

    /// Bounding box of the pads, used by the auto-placer.
    pub fn extent(&self) -> (f64, f64, f64, f64) {
        let pads = self.pads();
        let mut x0 = f64::MAX;
        let mut x1 = f64::MIN;
        let mut y0 = f64::MAX;
        let mut y1 = f64::MIN;
        for p in &pads {
            x0 = x0.min(p.x - p.w / 2.0);
            x1 = x1.max(p.x + p.w / 2.0);
            y0 = y0.min(p.y - p.h / 2.0);
            y1 = y1.max(p.y + p.h / 2.0);
        }
        if pads.is_empty() {
            (0.0, 0.0, 0.0, 0.0)
        } else {
            (x0, y0, x1, y1)
        }
    }
}

/// Parse a compact footprint token such as `0402`, `soic:8:p1.27:w5.4:l0.6`,
/// `qfp:32:p0.8:w0.3:bx7:by7`, `hdr:1x4`.
pub fn parse_spec(tok: &str) -> Result<FootprintSpec, String> {
    let t = tok.trim();
    let lower = t.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("soic:") {
        let f: Vec<&str> = rest.split(':').collect();
        if f.len() < 4 {
            return Err(format!("soic spec needs pins:pitch:span:leadw, got `{}`", tok));
        }
        return Ok(FootprintSpec::Soic {
            pins: f[0].parse().map_err(|_| "bad pin count")?,
            pitch: f[1].trim_start_matches('p').parse().map_err(|_| "bad pitch")?,
            span: f[2].trim_start_matches('w').parse().map_err(|_| "bad span")?,
            lead_w: f[3].trim_start_matches('l').parse().map_err(|_| "bad lead width")?,
        });
    }
    if let Some(rest) = lower.strip_prefix("qfp:") {
        let f: Vec<&str> = rest.split(':').collect();
        if f.len() < 5 {
            return Err(format!("qfp spec needs pins:pitch:leadw:bx:by, got `{}`", tok));
        }
        return Ok(FootprintSpec::Qfp {
            pins: f[0].parse().map_err(|_| "bad pin count")?,
            pitch: f[1].trim_start_matches('p').parse().map_err(|_| "bad pitch")?,
            lead_w: f[2].trim_start_matches('w').parse().map_err(|_| "bad lead width")?,
            body_x: f[3].trim_start_matches("bx").parse().map_err(|_| "bad body x")?,
            body_y: f[4].trim_start_matches("by").parse().map_err(|_| "bad body y")?,
        });
    }
    if let Some(rest) = lower.strip_prefix("hdr:") {
        let dims: Vec<&str> = rest.split('x').collect();
        if dims.len() != 2 {
            return Err(format!("hdr spec must be RxC, got `{}`", tok));
        }
        return Ok(FootprintSpec::Header {
            rows: dims[0].parse().map_err(|_| "bad rows")?,
            cols: dims[1].parse().map_err(|_| "bad cols")?,
            pitch: 2.54,
        });
    }
    // passive chip sizes
    // (pad_w, pad_h, gap) taken from KiCad's Resistor_SMD/Capacitor_SMD
    // `*_Metric` footprints. Verified: gap + pad_w equals the official
    // centre-to-centre span for every entry.
    let (w, h, gap) = match lower.as_str() {
        "0402" => (0.54, 0.64, 0.48),
        "0603" => (0.80, 0.95, 0.85),
        "0805" => (1.025, 1.400, 0.800),
        "1206" => (1.125, 1.750, 1.800),
        _ => return Err(format!("unknown footprint `{}`", tok)),
    };
    Ok(FootprintSpec::Chip {
        size: lower.to_string(),
        pad_w: w,
        pad_h: h,
        gap,
    })
}