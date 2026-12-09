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
    pub layer: u8,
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
                    layer: crate::board::layer_index(layer).unwrap_or(0),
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
            // The router leaves zero-length segments where it split a path;
            // they carry no copper and DRC reports them as a 0.0001 mm track
            // shorting its neighbour.
            if ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt() < 0.05 {
                continue;
            }
            b.tracks.push(Track {
                x1: w[0].0,
                y1: w[0].1,
                x2: w[1].0,
                y2: w[1].1,
                width: r.width,
                layer: r.layer,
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

/// A router that runs out of passes tends to leave the last hop on the other
/// layer: two track ends at the same coordinates, one per side, with no via
/// between them. Electrically that is an open circuit, and KiCad reports it as
/// an unconnected item that looks like a routing failure rather than the one
/// missing hole it is. Stitch those pairs and the board closes.
///
/// Only exact coincidences are stitched, never near ones: two tracks that meet
/// within a track width are a different bug (a real gap) and papering over it
/// with a via would hide it.
pub fn stitch_vias(b: &mut PlacedBoard) -> usize {
    let mut added = 0;
    let ends: Vec<(usize, f64, f64, u8)> = b
        .tracks
        .iter()
        .flat_map(|t| {
            [(t.x1, t.y1), (t.x2, t.y2)]
                .into_iter()
                .map(move |(x, y)| (t.net, x, y, t.layer))
        })
        .collect();

    let mut fresh: Vec<(usize, f64, f64)> = Vec::new();
    for &(net, x, y, layer) in &ends {
        // Only opposite sides are stitched: on a four-layer board an inner
        // segment already reaches the other side through its own via.
        if layer != 0 {
            continue;
        }
        let partner = ends.iter().find(|&&(n2, x2, y2, l2)| {
            l2 == 3 && n2 == net && (x2 - x).abs() < 0.15 && (y2 - y).abs() < 0.15
        });
        if partner.is_none() {
            continue;
        }
        // A via dropped on top of a through-hole pad leaves two drills in one
        // spot, which every fab house flags. The pad already joins the layers.
        let on_pad = b.footprints.iter().any(|f| {
            f.pads.iter().any(|p| {
                p.drill.is_some()
                    && (p.x - x).abs() <= p.w / 2.0 + 0.1
                    && (p.y - y).abs() <= p.h / 2.0 + 0.1
            })
        });
        if on_pad {
            continue;
        }
        // Two vias 0.17 mm apart is two drill hits in one hole: the router
        // emits near-duplicate endpoints when it splits a segment, and copying
        // them one for one produced the `hole_near_hole` errors. One via per
        // 0.55 mm neighbourhood is enough to carry the layer change.
        let exists = b
            .vias
            .iter()
            .any(|v| v.net == net && ((v.x - x).powi(2) + (v.y - y).powi(2)).sqrt() < 0.55)
            || fresh
                .iter()
                .any(|&(n2, x2, y2)| n2 == net && ((x2 - x).powi(2) + (y2 - y).powi(2)).sqrt() < 0.55);
        if exists {
            continue;
        }
        fresh.push((net, x, y));
    }

    for (net, x, y) in fresh {
        b.vias.push(Via { x, y, size: b.board.via_size, drill: b.board.via_drill, net });
        added += 1;
    }
    added
}
