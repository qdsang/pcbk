//! Assembly outputs: bill of materials and pick-and-place.
//!
//! Both are plain CSV on purpose. A fab that accepts Gerber will accept CSV;
//! anything richer (xlsx, custom XML) turns a five-minute import into a support
//! ticket, and an agent cannot verify a spreadsheet it cannot diff.

use crate::board::PlacedBoard;
use crate::footprint::Layer;

/// Bill of materials, grouped by (value, footprint, layer).
///
/// Grouping is the convention every assembly house expects: one line per
/// distinct part, designators comma-separated, quantity in a column. Sorting is
/// by designator so the output is stable across runs regardless of netlist order.
pub fn bom_csv(b: &PlacedBoard) -> String {
    let mut groups: Vec<(String, String, &'static str, Vec<String>)> = Vec::new();
    for fp in &b.footprints {
        let side = match fp.layer {
            Layer::Front => "top",
            Layer::Back => "bottom",
        };
        match groups
            .iter_mut()
            .find(|g| g.0 == fp.value && g.1 == fp.lib_name && g.2 == side)
        {
            Some(g) => g.3.push(fp.reference.clone()),
            None => groups.push((
                fp.value.clone(),
                fp.lib_name.clone(),
                side,
                vec![fp.reference.clone()],
            )),
        }
    }
    for g in &mut groups {
        g.3.sort();
    }
    groups.sort_by(|a, b| a.3.first().cmp(&b.3.first()));

    let mut s = String::from("Quantity,Value,Footprint,Side,Designators\n");
    for (value, lib, side, refs) in groups {
        s.push_str(&format!(
            "{},{},{},{},{}\n",
            refs.len(),
            csv_field(&value),
            csv_field(&lib),
            side,
            refs.join(" ")
        ));
    }
    s
}

/// Pick-and-place file.
///
/// Column set and Y-axis convention follow `kicad-cli pcb export pos` so the
/// same file feeds the same machine settings: millimetres, `PosY` negated
/// (Gerber's Y grows up, the board's grows down), six-decimal rotation.
pub fn position_csv(b: &PlacedBoard) -> String {
    let mut fps: Vec<_> = b.footprints.iter().collect();
    fps.sort_by(|a, b| a.reference.cmp(&b.reference));

    // Matches `kicad-cli pcb export pos` byte for byte: quoted fields, library
    // prefix stripped from the package name, six decimals everywhere.
    let mut s = String::from("Ref,Val,Package,PosX,PosY,Rot,Side\n");
    for fp in fps {
        let side = match fp.layer {
            Layer::Front => "top",
            Layer::Back => "bottom",
        };
        let pkg = fp.lib_name.rsplit(':').next().unwrap_or(&fp.lib_name);
        s.push_str(&format!(
            "\"{}\",\"{}\",\"{}\",{:.6},{:.6},{:.6},{}\n",
            fp.reference.replace('"', "\"\""),
            fp.value.replace('"', "\"\""),
            pkg,
            fp.x,
            -fp.y,
            fp.rot,
            side
        ));
    }
    s
}

/// Quote a field only when it would otherwise break the row.
fn csv_field(v: &str) -> String {
    if v.contains(',') || v.contains('"') || v.contains('\n') {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v.to_string()
    }
}