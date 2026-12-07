//! Netlist against board, pin by pin.
//!
//! `check` asks whether the copper on a finished board is electrically whole.
//! It cannot ask whether every pin the netlist names ever became a pad: a pad
//! with no net violates no rule, so it is invisible to DRC and to the
//! connectivity sweep alike. The swap pass had exactly that failure mode — it
//! rewrote a part's pins, dropped the ones it did not permute, and every
//! downstream check stayed green.
//!
//! This pass compares the *source* netlist with the board, counting pins per
//! (reference, net). A swap may move a net from one pin to another; it may not
//! change how many pins of a part that net owns.

use crate::board::PlacedBoard;
use crate::model::Netlist;
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct Report {
    /// Pins the netlist names.
    pub pins: usize,
    /// Of those, pins that exist on the board carrying the right net.
    pub placed: usize,
    /// Netlist pins with no pad at all.
    pub absent: Vec<String>,
    /// Pad exists but carries no net, while the netlist puts it on one.
    pub unconnected: Vec<String>,
    /// Per (reference, net): count in the netlist vs on the board.
    pub mismatch: Vec<String>,
    /// Pads carrying a net the netlist does not know.
    pub extra: Vec<String>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.absent.is_empty()
            && self.unconnected.is_empty()
            && self.mismatch.is_empty()
            && self.extra.is_empty()
    }
}

pub fn run(nl: &Netlist, b: &PlacedBoard) -> Report {
    let mut want: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut named: BTreeMap<(String, String), bool> = BTreeMap::new();
    let mut pins = 0;
    for net in &nl.nets {
        for (r, p) in &net.pins {
            *want.entry((r.clone(), net.name.clone())).or_insert(0) += 1;
            named.insert((r.clone(), p.clone()), true);
            pins += 1;
        }
    }

    let mut have: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut r = Report { pins, ..Default::default() };
    for fp in &b.footprints {
        for pad in &fp.pads {
            let net = b.nets.get(pad.net).cloned().unwrap_or_default();
            if pad.net == 0 {
                if named.contains_key(&(fp.reference.clone(), pad.number.clone())) {
                    r.unconnected.push(format!("{}.{}", fp.reference, pad.number));
                }
                continue;
            }
            if net.is_empty() {
                continue;
            }
            *have.entry((fp.reference.clone(), net.clone())).or_insert(0) += 1;
        }
    }

    // A pin in the netlist must exist as a pad number on that part.
    for net in &nl.nets {
        for (refd, pin) in &net.pins {
            match b.footprints.iter().find(|f| &f.reference == refd) {
                None => r.absent.push(format!("{}.{} (no part)", refd, pin)),
                Some(fp) => {
                    if !fp.pads.iter().any(|pad| &pad.number == pin) {
                        r.absent.push(format!("{}.{} (no pad)", refd, pin));
                    }
                }
            }
        }
    }

    for (key, n) in &want {
        let got = have.get(key).copied().unwrap_or(0);
        if got != *n {
            r.mismatch.push(format!(
                "{} on {}: netlist {}, board {}",
                key.0, key.1, n, got
            ));
        }
    }
    for (key, n) in &have {
        if !want.contains_key(key) {
            r.extra.push(format!("{} on {}: {} pads, not in netlist", key.0, key.1, n));
        }
    }

    r.placed = pins - r.absent.len() - r.unconnected.len();
    r
}
