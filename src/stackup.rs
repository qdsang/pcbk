//! Stackup and impedance, from the numbers the board already has.
//!
//! The question this answers is the one that bites after the board comes back:
//! a two-layer 1.6 mm board cannot make 50 Ω on a thin trace, because the
//! dielectric under the trace is the whole 1.5 mm core. People route USB at
//! 0.25 mm on a 1.6 mm stack and then wonder why the eye is closed. Printing
//! the impedance for each trace width, and the width that would actually give
//! 50 Ω, makes that impossible to miss.
//!
//! Formulas are the closed-form IPC-2141 / Wheeler ones — good to a few percent
//! for the geometries a hobby-to-production board uses, and honest about being
//! an estimate rather than a field solve.

pub struct Stack {
    /// (name, material, thickness in mm)
    pub layers: Vec<(String, String, f64)>,
    pub er: f64,
}

impl Stack {
    pub fn two_layer(total: f64, copper: f64) -> Stack {
        Stack {
            layers: vec![
                ("F.Cu".into(), "copper".into(), copper),
                ("core".into(), "FR4".into(), total - 2.0 * copper),
                ("B.Cu".into(), "copper".into(), copper),
            ],
            er: 4.2,
        }
    }

    /// The four-layer stack this tool builds: signals on the outside and on
    /// both inner layers, with 0.2 mm prepreg under each outer layer so a
    /// 0.15 mm trace is close to 50 Ω instead of the 150 Ω a 1.6 mm core gives.
    pub fn four_layer(total: f64, copper: f64) -> Stack {
        let core = total - 4.0 * copper - 2.0 * 0.2;
        Stack {
            layers: vec![
                ("F.Cu".into(), "copper".into(), copper),
                ("prepreg".into(), "FR4".into(), 0.2),
                ("In1.Cu".into(), "copper".into(), copper),
                ("core".into(), "FR4".into(), core),
                ("In2.Cu".into(), "copper".into(), copper),
                ("prepreg".into(), "FR4".into(), 0.2),
                ("B.Cu".into(), "copper".into(), copper),
            ],
            er: 4.2,
        }
    }

    /// Height from the trace to its reference plane: for the two-layer board
    /// that is the full core, for the four-layer board 0.2 mm of prepreg.
    pub fn reference_height(&self) -> f64 {
        let mut h = 0.0;
        for (name, _, t) in &self.layers {
            if name.contains("prepreg") || name == "core" {
                h += t;
                break;
            }
        }
        h
    }
}

/// Microstrip over a plane (outer layer).
pub fn microstrip_z0(w: f64, h: f64, t: f64, er: f64) -> f64 {
    87.0 / (er + 1.41).sqrt() * (5.98 * h / (0.8 * w + t)).ln()
}

/// Stripline between two planes (inner layer), `h` is plane-to-plane.
pub fn stripline_z0(w: f64, h: f64, t: f64, er: f64) -> f64 {
    60.0 / er.sqrt() * (4.0 * h / (0.67 * (0.8 * w + t))).ln()
}

/// Differential pair, edge-coupled microstrip.
pub fn diff_z0(z0: f64, s: f64, h: f64) -> f64 {
    2.0 * z0 * (1.0 - 0.48 * (-0.96 * s / h).exp())
}

/// Width of a microstrip that lands on `target` ohms, by bisection.
pub fn width_for(z0_fn: impl Fn(f64) -> f64, target: f64, lo: f64, hi: f64) -> f64 {
    let (mut lo, mut hi) = (lo, hi);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if z0_fn(mid) > target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

pub fn report(widths: &[f64], stack: &Stack, copper: f64) -> String {
    let mut o = String::new();
    let total: f64 = stack.layers.iter().map(|l| l.2).sum();
    o.push_str(&format!(
        "stackup  {} layers, {:.2} mm, FR4 er {:.1}, {:.3} mm copper\n",
        stack.layers.iter().filter(|l| l.1 == "copper").count(),
        total,
        stack.er,
        copper
    ));
    o.push_str(&format!("{:<16}{:<12}{:>10}\n", "layer", "material", "thickness"));
    for (name, mat, t) in &stack.layers {
        o.push_str(&format!("{:<16}{:<12}{:>9.3} mm\n", name, mat, t));
    }

    let h = stack.reference_height();
    o.push_str(&format!("\nreference plane {:.3} mm below the top copper\n", h));
    o.push_str(&format!("\n{:<10}{:>12}{:>14}\n", "width", "Z0", "vs 50Ω"));
    for w in widths {
        let z0 = microstrip_z0(*w, h, copper, stack.er);
        o.push_str(&format!("{:<10.3}{:>12.1}{:>14}\n", w, z0, format!("{:+.0}", z0 - 50.0)));
    }

    // Inner layers sit between two planes, so they are stripline, not
    // microstrip: the plane-to-plane spacing is the core between In1 and In2.
    let cu_layers = stack.layers.iter().filter(|l| l.1 == "copper").count();
    let mut h_inner = 0.0;
    for (name, _, t) in &stack.layers {
        if name == "core" {
            h_inner = *t;
        }
    }
    if cu_layers >= 4 && h_inner > 0.0 {
        o.push_str(&format!(
            "\ninner layers are stripline, {:.3} mm between the two planes\n",
            h_inner
        ));
        o.push_str(&format!("{:<10}{:>12}{:>14}\n", "width", "Z0", "vs 50Ω"));
        for w in widths {
            let z0 = stripline_z0(*w, h_inner, copper, stack.er);
            o.push_str(&format!("{:<10.3}{:>12.1}{:>14}\n", w, z0, format!("{:+.0}", z0 - 50.0)));
        }
        let w50i = width_for(|w| stripline_z0(w, h_inner, copper, stack.er), 50.0, 0.02, 20.0);
        o.push_str(&format!("\n50 Ω inner trace: {:.3} mm wide\n", w50i));
    }

    let w50 = width_for(|w| microstrip_z0(w, h, copper, stack.er), 50.0, 0.02, 20.0);
    if w50 > 12.0 {
        o.push_str(&format!(
            "\n50 Ω needs a {:.1} mm trace on this stack — not practical.\n\
             That is the whole argument for four layers: the same 50 Ω on the top\n\
             layer needs {:.3} mm once the plane sits 0.2 mm below it.\n",
            w50,
            width_for(|w| microstrip_z0(w, 0.2, copper, 4.2), 50.0, 0.02, 20.0)
        ));
    } else {
        o.push_str(&format!("\n50 Ω single-ended: {:.3} mm wide\n", w50));
    }

    // differential, at twice the single-ended width, 0.2 mm gap
    let z0 = microstrip_z0(widths.first().copied().unwrap_or(0.2), h, copper, stack.er);
    let zd = diff_z0(z0, 0.2, h);
    o.push_str(&format!(
        "\ndifferential pair ({:.2} mm trace, 0.2 mm gap): {:.0} Ω\n",
        widths.first().copied().unwrap_or(0.2),
        zd
    ));
    o
}
