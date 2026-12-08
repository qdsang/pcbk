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

        // Only pins with a resolvable, two-ended net can take part: a net with
        // three or more ends has no single far point to line up against, and a
        // pin with no far end has nothing to swap with. Collect those as one
        // set, then pair them by position with the same set ordered by far
        // position. The earlier version paired the full pin list against the
        // shorter candidate list, which shifted every net by as many pins as
        // had been skipped.
        let mut cand: Vec<(String, f64, f64, String)> = Vec::new();
        for (pin, (px, py)) in &self_pts {
            let pstr = pin.to_string();
            let Some(net) = nl
                .nets
                .iter()
                .find(|n| n.pins.iter().any(|(r, p)| r == &reference && p == &pstr))
            else {
                continue;
            };
            if net.pins.len() != 2 {
                continue;
            }
            let Some((far_ref, far_pin)) = net.pins.iter().find(|(r, _)| r != &reference) else {
                continue;
            };
            let Some(far) = pin_xy(nl, far_ref, far_pin) else {
                continue;
            };
            cand.push((pstr, key((*px, *py)), key(far), net.name.clone()));
        }
        if cand.len() < 2 {
            continue;
        }

        let mut by_pos = cand.clone();
        by_pos.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let mut by_far = cand.clone();
        by_far.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));

        // Same set on both sides, so this is a permutation and nothing else.
        let plan: Vec<(String, String)> = by_pos
            .iter()
            .zip(by_far.iter())
            .map(|(p, n)| (p.0.clone(), n.3.clone()))
            .collect();

        // Strip only the pins this permutation claims, then write it back. Pins
        // on a multi-ended net were never removed, so they must not be re-added.
        let planned: Vec<String> = plan.iter().map(|(p, _)| p.clone()).collect();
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
    }

    moved
}