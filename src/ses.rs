//! reading a Specctra session file.
//!
//! freerouting hands back a `.ses` with the wires it laid down; this pulls them
//! onto the board model so the rest of the pipeline — pour fill, Gerber, DRC —
//! carries on without a KiCad python session in the middle.
//!
//! Coordinates in a session are in units of 0.1 um and the y axis points up,
//! the opposite of the board file's 0.01 mm downward axis. Both conversions
//! live in `to_mm`.

use crate::board::{PlacedBoard, Track, Via};

pub struct Route {
    pub net: String,
    pub pts: Vec<(f64, f64)>,
    pub width: f64,
    pub back: bool,
}

pub struct SesVia {
    pub net: String,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub drill: f64,
}

/// session units (0.1 um, y up) to board millimetres (y down)
fn to_mm(x: f64, y: f64) -> (f64, f64) {
    (x / 10000.0, -y / 10000.0)
}

fn via_size(name: &str) -> (f64, f64) {
    // names look like `Via[0-1]_600:300_um`: outer 0.60 mm, drill 0.30 mm
    let body = name.split('_').nth(1).unwrap_or("");
    let mut it = body.split(':');
    let size = it.next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(600.0) / 1000.0;
    let drill = it.next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(300.0) / 1000.0;
    (size, drill)
}

pub fn parse(src: &str) -> Result<(Vec<Route>, Vec<SesVia>), String> {
    let root = crate::sexpr::parse(src).map_err(|e| format!("ses: {:?}", e))?;
    let routes = root.child("routes").ok_or("ses: no routes section")?;
    let net_out = routes.child("network_out").ok_or("ses: no network_out")?;

    let mut out_routes = Vec::new();
    let mut out_vias = Vec::new();

    for net in net_out.children("net") {
        // `(net GND ...)` — the name is the first argument, unquoted
        let name = match net.as_list().and_then(|l| l.get(1)).and_then(|s| s.as_atom()) {
            Some(n) => n.to_string(),
            None => continue,
        };

        for wire in net.children("wire") {
            let Some(path) = wire.child("path") else { continue };
            let items = path.as_list().ok_or("ses: bad path")?;
            // (path LAYER WIDTH x1 y1 x2 y2 ...)
            let layer = items.get(1).and_then(|s| s.as_atom()).unwrap_or("F.Cu");
            let width = items.get(2).and_then(|s| s.as_f64()).unwrap_or(2000.0) / 10000.0;
            let mut pts = Vec::new();
            let mut i = 3;
            while i + 1 < items.len() {
                let (Some(x), Some(y)) = (items[i].as_f64(), items[i + 1].as_f64()) else { break };
                pts.push(to_mm(x, y));
                i += 2;
            }
            if pts.len() >= 2 {
                out_routes.push(Route {
                    net: name.clone(),
                    pts,
                    width,
                    back: layer == "B.Cu",
                });
            }
        }

        for v in net.children("via") {
            let items = v.as_list().ok_or("ses: bad via")?;
            let Some(vname) = items.get(1).and_then(|s| s.as_atom()) else { continue };
            let (Some(x), Some(y)) = (
                items.get(2).and_then(|s| s.as_f64()),
                items.get(3).and_then(|s| s.as_f64()),
            ) else {
                continue;
            };
            let (size, drill) = via_size(vname);
            let (x, y) = to_mm(x, y);
            out_vias.push(SesVia { net: name.clone(), x, y, size, drill });
        }
    }

    Ok((out_routes, out_vias))
}

/// Fold a routed session into the board. Long paths are split into one segment
/// per pair because that is what the board format and DRC both expect.
pub fn apply(b: &mut PlacedBoard, routes: &[Route], vias: &[SesVia]) {
    for r in routes {
        let net = b.net_index(&r.net);
        for w in r.pts.windows(2) {
            b.tracks.push(Track {
                x1: w[0].0,
                y1: w[0].1,
                x2: w[1].0,
                y2: w[1].1,
                width: r.width,
                back: r.back,
                net,
            });
        }
    }
    for v in vias {
        b.vias.push(Via {
            x: v.x,
            y: v.y,
            size: v.size,
            drill: v.drill,
            net: b.net_index(&v.net),
        });
    }
}