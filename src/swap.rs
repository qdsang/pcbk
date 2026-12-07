//! Pin swapping.
//!
//! Two connectors wired in opposite pin order make every trace cross once. On
//! the ESP32 demo that was 26 crossings on one side of the module — the board
//! was routable, it just looked like a bird's nest, and no router setting fixes
//! it because the crossings are in the netlist, not in the geometry.
//!
//! When a set of pins is declared interchangeable (`swap J2 1 2 4 5 ...`), the
//! nets on those pins can be permuted freely. Sorting them by the position of
//! the far end and assigning in that order makes the whole group monotone, so
//! traces run parallel instead of crossing.

use crate::model::Netlist;

/// Absolute position of one pad.
fn pin_xy(nl: &Netlist, reference: &str, pin: &str) -> Option<(f64, f64)> {
    let part = nl.parts.iter().find(|p| p.reference == reference)?;
    let pad = part.spec.pads().into_iter().find(|p| p.number == pin)?;
    let (dx, dy) = crate::board::rotate(pad.x, pad.y, part.rot);
    Some((part.x + dx, part.y + dy))
}

/// Reassign nets inside every declared swap group. Returns how many pins moved.
pub fn untangle(nl: &mut Netlist) -> usize {
    let groups = nl.swap.clone();
    let mut moved = 0;

    for (reference, pins) in groups {
        // Which axis does this group run along?
        let mut self_pts: Vec<(usize, (f64, f64))> = pins
            .iter()
            .filter_map(|&p| pin_xy(nl, &reference, &p.to_string()).map(|xy| (p, xy)))
            .collect();
        if self_pts.len() < 2 {
            continue;
        }
        let (mut x0, mut x1) = (f64::MAX, f64::MIN);
        let (mut y0, mut y1) = (f64::MAX, f64::MIN);
        for (_, (x, y)) in &self_pts {
            x0 = x0.min(*x);
            x1 = x1.max(*x);
            y0 = y0.min(*y);
            y1 = y1.max(*y);
        }
        let along_y = (y1 - y0) >= (x1 - x0);
        let key = |p: (f64, f64)| if along_y { p.1 } else { p.0 };

        self_pts.sort_by(|a, b| key(a.1).partial_cmp(&key(b.1)).unwrap_or(std::cmp::Ordering::Equal));

        // The net currently on each pin, tagged with where its far end sits.
        let mut items: Vec<(String, f64)> = Vec::new();
        for (pin, _) in &self_pts {
            let pstr = pin.to_string();
            let Some(net) = nl
                .nets
                .iter()
                .find(|n| n.pins.iter().any(|(r, p)| r == &reference && p == &pstr))
            else {
                continue;
            };
            // A net with three ends has no single far point to line up against.
            if net.pins.len() != 2 {
                continue;
            }
            let Some((far_ref, far_pin)) = net.pins.iter().find(|(r, _)| r != &reference) else {
                continue;
            };
            let Some(far) = pin_xy(nl, far_ref, far_pin) else {
                continue;
            };
            items.push((net.name.clone(), key(far)));
        }
        if items.len() < 2 {
            continue;
        }
        items.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

        // Build the permutation, then apply it in one pass so removing a pin
        // from one net cannot shift the lookup for the next.
        let plan: Vec<(String, String)> = self_pts
            .iter()
            .zip(items.iter())
            .map(|((pin, _), (net, _))| (pin.to_string(), net.clone()))
            .collect();

        // Strip only the pins this permutation actually claims. The previous
        // version removed every pin of the part and wrote back just the planned
        // ones, so a pin whose net has three or more ends — GND, EN — or whose
        // far point could not be resolved, silently lost its net. On the ESP32
        // board that quietly unwired J2.3 (EN) and J2.15 (GND), and nothing
        // downstream noticed because a pad with no net is not a violation.
        let planned: Vec<String> = plan.iter().map(|(p, _)| p.clone()).collect();
        let mut keep: Vec<(String, String)> = Vec::new();
        for net in nl.nets.iter() {
            for (r, p) in &net.pins {
                if r == &reference && !planned.contains(p) {
                    keep.push((p.clone(), net.name.clone()));
                }
            }
        }
        for net in nl.nets.iter_mut() {
            net.pins
                .retain(|(r, p)| !(r == &reference && planned.contains(p)));
        }
        for (pin, net_name) in plan {
            if let Some(net) = nl.nets.iter_mut().find(|n| n.name == net_name) {
                net.pins.push((reference.clone(), pin));
                moved += 1;
            }
        }
        for (pin, net_name) in keep {
            if let Some(net) = nl.nets.iter_mut().find(|n| n.name == net_name) {
                net.pins.push((reference.clone(), pin));
            }
        }
    }

    moved
}