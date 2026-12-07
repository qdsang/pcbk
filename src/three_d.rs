//! A 3D preview without a 3D engine.
//!
//! The point of a 3D view is not photorealism, it is the two questions a flat
//! render cannot answer: how tall is that connector, and does the module's body
//! clear the parts next to it. So this projects the board isometrically and
//! draws boxes — copper as flat gold plates, parts as blocks whose height comes
//! from the package family. Everything is painter's-algorithm polygons sorted by
//! depth, which is enough for a board seen from one fixed angle and keeps the
//! whole thing a single SVG file.

use crate::board::{PlacedBoard, PlacedFp};

const DEG: f64 = 30.0;

fn project(x: f64, y: f64, z: f64) -> (f64, f64) {
    let a = DEG.to_radians();
    ((x - y) * a.cos(), (x + y) * a.sin() - z)
}

struct Face {
    pts: Vec<(f64, f64)>,
    fill: &'static str,
    /// depth key: larger is nearer, drawn later
    key: f64,
}

/// Split the drawing into the board itself and everything standing on it.
/// Sorting one flat list by depth would put the top plate last — its four
/// corners sum to the largest depth on the board — and bury every part under
/// it. Parts sit on top of the plate, so they are always painted after it.
struct Layers {
    base: Vec<Face>,
    objects: Vec<Face>,
}

#[allow(clippy::too_many_arguments)]
fn prism(
    out: &mut Layers,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    z0: f64,
    z1: f64,
    top: &'static str,
    side: &'static str,
) {
    let to_objects = z1 > 0.08;
    // top
    let face = Face {
        pts: vec![
            project(x0, y0, z1),
            project(x1, y0, z1),
            project(x1, y1, z1),
            project(x0, y1, z1),
        ],
        fill: top,
        key: (x0 + x1 + y0 + y1) / 2.0,
    };
    if to_objects { out.objects.push(face) } else { out.base.push(face) }
    // front face (y = y1)
    let face = Face {
        pts: vec![
            project(x0, y1, z1),
            project(x1, y1, z1),
            project(x1, y1, z0),
            project(x0, y1, z0),
        ],
        fill: side,
        key: (x0 + x1 + y0 + y1) / 2.0 + 0.5,
    };
    if to_objects { out.objects.push(face) } else { out.base.push(face) }
    // right face (x = x1)
    let face = Face {
        pts: vec![
            project(x1, y1, z1),
            project(x1, y1, z0),
            project(x1, y0, z0),
            project(x1, y0, z1),
        ],
        fill: side,
        key: (x0 + x1 + y0 + y1) / 2.0 + 0.5,
    };
    if to_objects { out.objects.push(face) } else { out.base.push(face) }
}

/// Height of a package, in mm, from the name the netlist gave it. A real
/// library would carry this; the footprint set here is small enough that the
/// family name is the honest source.
fn height_of(fp: &PlacedFp) -> f64 {
    let n = fp.lib_name.to_ascii_lowercase();
    let hints: &[(&str, f64)] = &[
        ("hdr", 8.5),
        ("usbc", 3.2),
        ("esp32", 2.5),
        ("tact", 2.0),
        ("sot223", 1.7),
        ("soic", 1.6),
        ("xtal", 0.9),
        ("electro", 5.4),
        ("0805", 0.55),
        ("0603", 0.45),
        ("chip", 0.45),
    ];
    for (k, h) in hints {
        if n.contains(k) {
            return *h;
        }
    }
    1.0
}

pub fn to_svg(b: &PlacedBoard, scale: f64) -> String {
    let t = b.board.thickness;
    let (w, h) = (b.board.width, b.board.height);
    let mut faces = Layers { base: Vec::new(), objects: Vec::new() };

    // board body: top plate at z=0, bottom at -t
    prism(&mut faces, 0.0, 0.0, w, h, -t, 0.0, "#1d6f47", "#14522f");

    // copper: pads as thin plates sitting on the top surface
    for fp in &b.footprints {
        for pad in &fp.pads {
            let (x0, x1) = (pad.x - pad.w / 2.0, pad.x + pad.w / 2.0);
            let (y0, y1) = (pad.y - pad.h / 2.0, pad.y + pad.h / 2.0);
            prism(&mut faces, x0, y0, x1, y1, 0.0, 0.04, "#c8a13a", "#9a7a26");
        }
    }

    // parts: block over the pad footprint
    for fp in &b.footprints {
        let (px0, py0, px1, py1) = fp.pad_bbox();
        // A package body is smaller than its pads: shrink the block so the gold
        // land shows around it, the way a real SMD part sits on its footprint.
        let shrink = 0.12_f64.min((px1 - px0) * 0.1).max(0.0);
        let (x0, x1) = (px0 + shrink, px1 - shrink);
        let sh = 0.12_f64.min((py1 - py0) * 0.1).max(0.0);
        let (y0, y1) = (py0 + sh, py1 - sh);
        let hh = height_of(fp);
        prism(&mut faces, x0, y0, x1, y1, 0.04, hh, "#37474f", "#243138");
        // a light rim so the block reads as an object, not a hole
        faces.objects.push(Face {
            pts: vec![
                project(x0, y0, hh),
                project(x1, y0, hh),
                project(x1, y1, hh),
                project(x0, y1, hh),
            ],
            fill: "#3d4f58",
            key: x0 + x1 + y0 + y1 + 4.0 * hh + 0.01,
        });
    }

    // mounting holes: dark cylinders sunk into the board
    for hole in &b.holes {
        let r = hole.d / 2.0;
        prism(
            &mut faces,
            hole.x - r,
            hole.y - r,
            hole.x + r,
            hole.y + r,
            -t,
            0.02,
            "#0b1a12",
            "#0b1a12",
        );
    }

    faces
        .objects
        .sort_by(|a, c| a.key.partial_cmp(&c.key).unwrap_or(std::cmp::Ordering::Equal));

    // fit to the drawing area
    let (mut minx, mut miny, mut maxx, mut maxy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for f in faces.base.iter().chain(faces.objects.iter()) {
        for &(x, y) in &f.pts {
            minx = minx.min(x);
            maxx = maxx.max(x);
            miny = miny.min(y);
            maxy = maxy.max(y);
        }
    }
    let margin = 2.0;
    let vbw = (maxx - minx) + 2.0 * margin;
    let vbh = (maxy - miny) + 2.0 * margin;
    let (pw, ph) = (vbw * scale, vbh * scale);

    let mut o = String::new();
    o.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.0}\" height=\"{:.0}\" viewBox=\"0 0 {:.2} {:.2}\">\n",
        pw, ph, vbw, vbh
    ));
    o.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#0d1117\"/>\n");
    for f in faces.base.iter().chain(faces.objects.iter()) {
        o.push_str("<polygon points=\"");
        for (i, (x, y)) in f.pts.iter().enumerate() {
            if i > 0 {
                o.push(' ');
            }
            o.push_str(&format!("{:.3},{:.3}", x - minx + margin, y - miny + margin));
        }
        o.push_str(&format!("\" fill=\"{}\" stroke=\"#00000040\" stroke-width=\"0.03\"/>\n", f.fill));
    }
    o.push_str(&format!(
        "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"monospace\" font-size=\"1.1\" fill=\"#7d8c96\">{:.0} x {:.0} mm, 1.6 mm, {} parts</text>\n",
        margin, vbh - margin * 0.4, w, h, b.footprints.len()
    ));
    o.push_str("</svg>\n");
    o
}
