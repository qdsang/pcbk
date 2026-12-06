//! Regression tests. Each one encodes a number that was measured by hand
//! during bring-up, so a future refactor that changes behavior fails loudly.

use crate::{board, drc, footprint, model, sexpr};

#[test]
fn sexpr_roundtrip_preserves_structure() {
    let src = r#"(root (a "x y") (b 1.5) (c (d)))"#;
    let ast = sexpr::parse(src).expect("parse");
    assert_eq!(ast.head(), Some("root"));
    let out = ast.to_string_pretty();
    let again = sexpr::parse(&out).expect("reparse");
    assert_eq!(ast, again);
}

#[test]
fn sexpr_rejects_unbalanced_parens() {
    assert!(sexpr::parse("(a (b)").is_err());
    assert!(sexpr::parse(")(").is_err());
}

#[test]
fn fmt_num_trims_and_normalizes() {
    assert_eq!(sexpr::fmt_num(1.100000), "1.1");
    assert_eq!(sexpr::fmt_num(2.0), "2");
    assert_eq!(sexpr::fmt_num(-0.0), "0");
    assert_eq!(sexpr::fmt_num(0.000001), "0.000001");
}

#[test]
fn chip_0402_geometry_matches_table() {
    let spec = footprint::parse_spec("0402").unwrap();
    let pads = spec.pads();
    assert_eq!(pads.len(), 2);
    // Matches KiCad R_0402_1005Metric exactly: pad 0.54 x 0.64, centre ±0.51
    assert!((pads[0].w - 0.54).abs() < 1e-9);
    assert!((pads[0].h - 0.64).abs() < 1e-9);
    assert!((pads[0].x + 0.51).abs() < 1e-9);
    assert!((pads[1].x - 0.51).abs() < 1e-9);
}

#[test]
fn soic8_has_eight_pads_in_two_rows() {
    let spec = footprint::parse_spec("soic:8:p1.27:w6.0:l0.4").unwrap();
    let pads = spec.pads();
    assert_eq!(pads.len(), 8);
    let left = pads.iter().filter(|p| p.x < 0.0).count();
    let right = pads.iter().filter(|p| p.x > 0.0).count();
    assert_eq!((left, right), (4, 4));
    // Calibrated against KiCad SOIC-8_3.9x4.9mm_P1.27mm:
    // pad 1.95 x 0.60, row centres at ±2.475, pin 1 at top-left (negative Y).
    let minx = pads.iter().map(|p| p.x).fold(f64::MAX, f64::min);
    let maxx = pads.iter().map(|p| p.x).fold(f64::MIN, f64::max);
    assert!((maxx - minx - 4.95).abs() < 1e-9);
    assert!((pads[0].w - 1.95).abs() < 1e-9);
    assert!((pads[0].h - 0.60).abs() < 1e-9);
    assert!((pads[0].y + 1.905).abs() < 1e-9, "pin 1 must be at top-left");
}

#[test]
fn qfp32_has_eight_pads_per_side() {
    let spec = footprint::parse_spec("qfp:32:p0.8:w0.3:bx7:by7").unwrap();
    let pads = spec.pads();
    assert_eq!(pads.len(), 32);
    let nums: Vec<&str> = pads.iter().map(|p| p.number.as_str()).collect();
    assert_eq!(nums.first(), Some(&"1"));
    assert_eq!(nums.last(), Some(&"32"));
}

#[test]
fn header_2x3_has_six_through_holes() {
    let spec = footprint::parse_spec("hdr:2x3").unwrap();
    let pads = spec.pads();
    assert_eq!(pads.len(), 6);
    assert!(pads.iter().all(|p| p.drill.is_some()));
}

#[test]
fn netlist_rejects_pin_on_two_nets() {
    let src = "board 20 20\npart R1 1k 0603\nnet A R1.1\nnet B R1.1\n";
    let err = model::parse_netlist(src).unwrap_err();
    assert!(err.contains("also on net"), "unexpected error: {}", err);
}

#[test]
fn netlist_rejects_out_of_range_pin() {
    let src = "board 20 20\npart R1 1k 0603\nnet A R1.9\n";
    assert!(model::parse_netlist(src).is_err());
}

#[test]
fn build_is_byte_deterministic() {
    let src = "board 30 20\npart R1 1k 0603\npart C1 100n 0603\nnet A R1.1 C1.1\n";
    let nl = model::parse_netlist(src).unwrap();
    let a = board::to_kicad_pcb(&board::from_netlist(&nl));
    let nl2 = model::parse_netlist(src).unwrap();
    let b = board::to_kicad_pcb(&board::from_netlist(&nl2));
    assert_eq!(a, b);
}

#[test]
fn board_roundtrips_through_text() {
    let src = "board 30 20\npart U1 MCU soic:8:p1.27:w6.0:l0.4\npart R1 1k 0603\nnet A U1.1 R1.1\n";
    let nl = model::parse_netlist(src).unwrap();
    let placed = board::from_netlist(&nl);
    board::roundtrip_ok(&placed).expect("roundtrip");
    let back = board::parse_board(&board::to_kicad_pcb(&placed)).unwrap();
    assert_eq!(back.footprints.len(), 2);
    assert_eq!(back.pad_count(), 10);
    assert!(back.footprints.iter().any(|f| f.reference == "U1"));
}

#[test]
fn clean_board_passes_drc() {
    let src = "board 40 30\npart R1 1k 0603 @ 10 10\npart R2 1k 0603 @ 20 10\nnet A R1.1 R2.1\n";
    let nl = model::parse_netlist(src).unwrap();
    let placed = board::from_netlist(&nl);
    let report = drc::run(&placed, &drc::Rules::default());
    assert!(report.ok(), "expected pass, got {:?}", report.violations);
}

#[test]
fn drc_catches_close_pads() {
    // 0603 pads: centre offset 0.775, half width 0.4 -> inner edges 0.15 apart
    let src = "board 20 20\npart R1 1k 0603 @ 5 5\npart R2 1k 0603 @ 7.02 5\nnet A R1.1\nnet B R2.1\n";
    let nl = model::parse_netlist(src).unwrap();
    let placed = board::from_netlist(&nl);
    let report = drc::run(&placed, &drc::Rules::default());
    assert!(!report.ok(), "expected a clearance violation");
    assert!(report.violations.iter().any(|v| v.rule == "CLEARANCE"));
}

#[test]
fn drc_catches_part_outside_outline() {
    let src = "board 10 10\npart R1 1k 0603 @ 30 30\n";
    let nl = model::parse_netlist(src).unwrap();
    let placed = board::from_netlist(&nl);
    let report = drc::run(&placed, &drc::Rules::default());
    assert!(report.violations.iter().any(|v| v.rule == "PART_OUTSIDE"));
}

#[test]
fn drc_catches_missing_outline() {
    let src = "(kicad_pcb (version 20240108) (net 0 \"\"))";
    let b = board::parse_board(src).unwrap();
    let report = drc::run(&b, &drc::Rules::default());
    assert!(report.violations.iter().any(|v| v.rule == "EDGE_MISSING"));
}
#[test]
fn gerber_inverts_y_and_scales_to_4_6() {
    // KiCad Y grows down, Gerber Y grows up; 1mm must become 1_000_000 units.
    let src = "board 30 20\npart R1 1k 0603 @ 10 5\nnet A R1.1\n";
    let nl = model::parse_netlist(src).unwrap();
    let placed = board::from_netlist(&nl);
    let g = crate::gerber::layer_file(&placed, crate::gerber::Layer::FCu);
    assert!(g.contains("%FSLAX46Y46*%"));
    // pad 1 of a 0603 sits left of the part origin: x = 10 - 0.825 = 9.175
    // y = 5, inverted -> -5000000
    assert!(g.contains("X9175000Y-5000000D03*"), "gerber body:\n{}", g);
}

#[test]
fn gerber_declares_round_rect_macro_for_smd_pads() {
    let src = "board 30 20\npart R1 1k 0603 @ 10 5\nnet A R1.1\n";
    let nl = model::parse_netlist(src).unwrap();
    let placed = board::from_netlist(&nl);
    let g = crate::gerber::layer_file(&placed, crate::gerber::Layer::FCu);
    assert!(g.contains("%AMRoundRect*"));
    assert!(g.contains("RoundRect,"));
    assert!(g.ends_with("M02*\n"));
}

#[test]
fn paste_layer_excludes_through_holes() {
    let src = "board 40 30\npart J1 H hdr:1x2\npart R1 1k 0603 @ 20 10\nnet A J1.1 R1.1\n";
    let nl = model::parse_netlist(src).unwrap();
    let placed = board::from_netlist(&nl);
    let paste = crate::gerber::layer_file(&placed, crate::gerber::Layer::FPaste);
    // only the 0603's two pads, not the header's two through-holes
    assert_eq!(paste.matches("D03*").count(), 2);
    let drill = crate::gerber::drill(&placed);
    assert!(drill.contains("M48"));
    assert!(drill.contains("M30"));
    assert_eq!(drill.matches("\nX").count(), 2);
}

#[test]
fn gerber_output_is_deterministic() {
    let src = "board 30 20\npart R1 1k 0603\npart C1 100n 0603\nnet A R1.1 C1.1\n";
    let a = board::from_netlist(&model::parse_netlist(src).unwrap());
    let b = board::from_netlist(&model::parse_netlist(src).unwrap());
    for l in [crate::gerber::Layer::FCu, crate::gerber::Layer::Silk, crate::gerber::Layer::Edge] {
        assert_eq!(crate::gerber::layer_file(&a, l), crate::gerber::layer_file(&b, l));
    }
    assert_eq!(crate::gerber::drill(&a), crate::gerber::drill(&b));
}

#[test]
fn every_reference_character_has_a_glyph() {
    for c in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-.".chars() {
        assert!(crate::silk_font::glyph(c).is_some(), "missing glyph for {c}");
    }
    assert!(crate::silk_font::glyph('~').is_none());
}

#[test]
fn silk_text_is_stroked_inside_its_box() {
    let strokes = crate::silk_font::strokes("U1", 10.0, 20.0, 1.0);
    assert!(strokes.len() > 6);
    for (a, b) in &strokes {
        // 0.5 wide + 0.18 gap per char, two chars, 1.0 tall
        assert!(a.0 >= 9.99 && a.0 <= 10.0 + 1.2, "x out of box: {a:?}");
        assert!(a.1 >= 19.99 && a.1 <= 21.01, "y out of box: {a:?}");
        assert!(b.0 >= 9.99 && b.0 <= 10.0 + 1.2);
    }
}

#[test]
fn solder_mask_is_larger_than_copper() {
    let src = "board 30 20\npart R1 1k 0603\n";
    let placed = board::from_netlist(&model::parse_netlist(src).unwrap());
    let cu = crate::gerber::layer_file_with(&placed, crate::gerber::Layer::FCu, &crate::gerber::Opts { mask_expand: 0.0 });
    let mask = crate::gerber::layer_file_with(&placed, crate::gerber::Layer::FMask, &crate::gerber::Opts { mask_expand: 0.05 });
    assert_ne!(cu, mask);
    // a 0.05 mm ring on each side turns the 0.80 x 0.95 pad into 0.90 x 1.05:
    // r = 0.225, corner offsets ±0.225 / ±0.30 in the RoundRect macro
    assert!(mask.contains("0.225000X-0.225000X-0.300000"), "mask macro: {mask}");
    let plain = crate::gerber::layer_file_with(&placed, crate::gerber::Layer::FMask, &crate::gerber::Opts { mask_expand: 0.0 });
    // only the FileFunction header differs once the expansion is zero
    let body = |t: &str| t.split("G04 APERTURE END LIST*%").nth(1).unwrap_or("").to_string();
    assert_eq!(body(&plain), body(&cu));
}

#[test]
fn silkscreen_contains_reference_designators() {
    let src = "board 30 20\npart R1 1k 0603\npart C7 100n 0603\n";
    let placed = board::from_netlist(&model::parse_netlist(src).unwrap());
    let silk = crate::gerber::layer_file(&placed, crate::gerber::Layer::Silk);
    // 2 outlines (4 strokes each) + R1 and C7 strokes
    let strokes = silk.matches("D01*").count();
    assert!(strokes > 8 + 8, "expected glyph strokes, got {strokes}");
}

#[test]
fn rounded_outline_replaces_corners_with_arcs() {
    let segs = crate::outline::segments(40.0, 30.0, 3.0);
    assert_eq!(segs.len(), 8);
    assert_eq!(segs.iter().filter(|s| matches!(s, crate::outline::Seg::Arc { .. })).count(), 4);
    // every arc is a 90 degree fillet: chord = r * sqrt(2)
    for s in &segs {
        if let crate::outline::Seg::Arc { start, end, center, mid } = s {
            let chord = ((start.0 - end.0).powi(2) + (start.1 - end.1).powi(2)).sqrt();
            assert!((chord - 3.0 * 2f64.sqrt()).abs() < 1e-9);
            let rm = ((mid.0 - center.0).powi(2) + (mid.1 - center.1).powi(2)).sqrt();
            assert!((rm - 3.0).abs() < 1e-9, "mid must sit on the arc");
        }
    }
}

#[test]
fn corner_radius_is_clamped_to_half_the_short_side() {
    assert_eq!(crate::outline::effective_radius(40.0, 30.0, 100.0), 15.0);
    assert_eq!(crate::outline::effective_radius(40.0, 30.0, 0.0), 0.0);
    assert_eq!(crate::outline::effective_radius(40.0, 30.0, -5.0), 0.0);
}

#[test]
fn corner_radius_survives_a_round_trip() {
    let src = "board 40 30 1.6 r3\npart R1 1k 0603\n";
    let placed = board::from_netlist(&model::parse_netlist(src).unwrap());
    assert_eq!(placed.board.corner_r, 3.0);
    let text = board::to_kicad_pcb(&placed);
    assert_eq!(text.matches("gr_arc").count(), 4);
    let back = board::parse_board(&text).unwrap();
    assert_eq!(back.board.corner_r, 3.0, "radius must be recoverable from the file");
    assert_eq!((back.board.width, back.board.height), (40.0, 30.0));
}

#[test]
fn reference_moves_when_its_default_slot_is_taken() {
    let src = "board 40 30\npart R1 1k 0603 @ 20 12 0\npart R2 1k 0603 @ 20 10 0\n";
    let placed = board::from_netlist(&model::parse_netlist(src).unwrap());
    let r1 = placed.footprints.iter().find(|f| f.reference == "R1").unwrap();
    let (_, ty) = crate::gerber::reference_anchor(r1, &placed.footprints, 1.0, &placed.board);
    // R2 sits right above R1, so the "above" slot is blocked: the label must
    // end up somewhere other than the default y0 - 1.45
    let (_, y0, _, _) = r1.pad_bbox();
    assert!((ty - (y0 - 1.45)).abs() > 0.1, "label stayed in the blocked slot");
}

#[test]
fn reference_stays_above_on_an_empty_board() {
    let src = "board 40 30\npart R1 1k 0603 @ 20 15 0\n";
    let placed = board::from_netlist(&model::parse_netlist(src).unwrap());
    let r1 = &placed.footprints[0];
    let (_, ty) = crate::gerber::reference_anchor(r1, &placed.footprints, 1.0, &placed.board);
    let (_, y0, _, _) = r1.pad_bbox();
    assert!((ty - (y0 - 1.45)).abs() < 1e-9);
}

#[test]
fn bom_groups_identical_parts() {
    let src = "board 40 30\npart R1 10k 0603\npart R2 10k 0603\npart R3 1k 0603\npart U1 MCU soic:8:p1.27:w6.0:l0.4\n";
    let b = board::from_netlist(&model::parse_netlist(src).unwrap());
    let csv = crate::manufacturing::bom_csv(&b);
    assert!(csv.starts_with("Quantity,Value,Footprint,Side,Designators\n"));
    let rows: Vec<&str> = csv.lines().skip(1).collect();
    assert_eq!(rows.len(), 3, "10k/0603 group must collapse into one line: {csv}");
    assert!(rows.iter().any(|r| r.starts_with("2,10k,") && r.contains("R1 R2")));
}

#[test]
fn position_file_matches_kicad_export_format() {
    let src = "board 40 30\npart R1 1k 0603 @ 12.775 15 0\n";
    let b = board::from_netlist(&model::parse_netlist(src).unwrap());
    let csv = crate::manufacturing::position_csv(&b);
    assert_eq!(
        csv,
        "Ref,Val,Package,PosX,PosY,Rot,Side\n\"R1\",\"1k\",\"Chip_0603\",12.775000,-15.000000,0.000000,top\n"
    );
}

#[test]
fn drc_flags_duplicate_references() {
    let src = "board 40 30\npart R1 1k 0603 @ 10 10 1\npart U1 MCU soic:8:p1.27:w6.0:l0.4 @ 25 15 0\n";
    let b = board::from_netlist(&model::parse_netlist(src).unwrap());
    let mut text = board::to_kicad_pcb(&b);
    text = text.replace("\"Reference\" \"U1\"", "\"Reference\" \"R1\"");
    let back = board::parse_board(&text).unwrap();
    let r = drc::run(&back, &drc::Rules::default());
    assert!(
        r.violations.iter().any(|v| v.rule == "DUPLICATE_REF"),
        "duplicate ref must be reported: {:?}",
        r.violations.iter().map(|v| v.rule).collect::<Vec<_>>()
    );
}

#[test]
fn drc_accepts_silk_on_a_roomy_board() {
    let b = board::from_netlist(&model::parse_netlist("board 40 30\npart R1 1k 0603\npart U1 MCU soic:8:p1.27:w6.0:l0.4\n").unwrap());
    let r = drc::run(&b, &drc::Rules::default());
    assert!(
        !r.violations.iter().any(|v| v.rule == "SILK_OVER_PAD"),
        "roomy board should place every label: {:?}",
        r.violations.iter().map(|v| (v.rule, &v.where_)).collect::<Vec<_>>()
    );
}

#[test]
fn drc_flags_silk_when_the_board_is_packed() {
    let mut src = String::from("board 12 10\n");
    let mut i = 0;
    for y in [2.0, 3.1, 4.2, 5.3, 6.4, 7.5] {
        for x in [2.0, 3.1, 4.2, 5.3, 6.4, 7.5, 8.6, 9.7] {
            i += 1;
            src.push_str(&format!("part R{i} 1k 0603 @ {x} {y} 0\n"));
        }
    }
    let b = board::from_netlist(&model::parse_netlist(&src).unwrap());
    let r = drc::run(&b, &drc::Rules::default());
    let silk = r.violations.iter().filter(|v| v.rule == "SILK_OVER_PAD").count();
    assert!(silk > 0, "packed board must surface the overlap instead of hiding it");
}

#[test]
fn pour_outline_is_inset_and_rounded() {
    let src = "board 40 30 1.6 r3\npour GND top\npart R1 1k 0603\nnet GND R1.2\n";
    let b = board::from_netlist(&model::parse_netlist(src).unwrap());
    let p = b.pour.as_ref().expect("pour must be parsed");
    assert_eq!(p.net, "GND");
    assert!(p.top && !p.bottom);

    let poly = crate::zone::outline(&b, p);
    // 2 + 8 + 1 + 8 + 1 + 8 + 1 + 8 points
    assert_eq!(poly.len(), 37);
    for (x, y) in &poly {
        assert!(*x >= 0.5 - 1e-9 && *x <= 39.5 + 1e-9, "outside inset: {x}");
        assert!(*y >= 0.5 - 1e-9 && *y <= 29.5 + 1e-9, "outside inset: {y}");
    }
    // 39 x 29 minus four fillet corners of radius 2.5
    let a = crate::zone::area(&poly);
    let expect = 39.0 * 29.0 - 4.0 * (2.5 * 2.5) * (1.0 - std::f64::consts::PI / 4.0);
    assert!((a - expect).abs() < 1.0, "area {a} vs {expect}");
}

#[test]
fn pour_cuts_only_foreign_pads() {
    let src = "board 40 30\npour GND top\npart R1 1k 0603\npart U1 MCU soic:8:p1.27:w6.0:l0.4\nnet GND R1.2 U1.4\nnet A R1.1 U1.1\n";
    let b = board::from_netlist(&model::parse_netlist(src).unwrap());
    let p = b.pour.as_ref().unwrap();
    let holes = crate::zone::cutouts(&b, p);
    // 10 pads total, 2 on GND
    assert_eq!(holes.len(), 8);
    assert!(holes.iter().all(|pad| pad.net != p.net_index));
}

#[test]
fn gerber_carries_the_pour_as_region_plus_holes() {
    let src = "board 40 30\npour GND top\npart R1 1k 0603\npart U1 MCU soic:8:p1.27:w6.0:l0.4\nnet GND R1.2 U1.4\nnet A R1.1 U1.1\n";
    let b = board::from_netlist(&model::parse_netlist(src).unwrap());
    let cu = crate::gerber::layer_file(&b, crate::gerber::Layer::FCu);
    assert_eq!(cu.matches("G36*").count(), 1);
    assert_eq!(cu.matches("G37*").count(), 1);
    assert_eq!(cu.matches("%LPC*%").count(), 1);
    // every negative flash is a clearance-grown cutout, then polarity returns
    let after = cu.split("%LPC*%").nth(1).unwrap();
    let neg = after.split("%LPD*%").next().unwrap();
    assert_eq!(neg.split("D03*").count() - 1, 8);
    // pads must be re-drawn after the negatives, or the cutouts eat them
    let redrawn = after.split("%LPD*%").nth(1).unwrap();
    assert_eq!(redrawn.split("D03*").count() - 1, 10, "all 10 pads re-emitted");
}

#[test]
fn board_file_carries_a_zone_definition() {
    let src = "board 40 30 1.6 r3\npour GND top\npart R1 1k 0603\nnet GND R1.2\n";
    let b = board::from_netlist(&model::parse_netlist(src).unwrap());
    let text = board::to_kicad_pcb(&b);
    assert!(text.contains("(zone"));
    assert!(text.contains("(net_name \"GND\")"));
    let back = board::parse_board(&text).unwrap();
    let p = back.pour.expect("zone must survive a round trip");
    assert_eq!(p.net, "GND");
    assert!((p.edge_clearance - 0.5).abs() < 1e-9);
}

#[test]
fn pour_is_absent_when_not_requested() {
    let b = board::from_netlist(&model::parse_netlist("board 40 30\npart R1 1k 0603\n").unwrap());
    assert!(b.pour.is_none());
    let cu = crate::gerber::layer_file(&b, crate::gerber::Layer::FCu);
    assert!(!cu.contains("G36*"));
}

#[test]
fn schematic_emits_one_label_per_connected_pin() {
    let nl = model::parse_netlist("board 40 30\npart R1 1k 0603\npart C1 100n 0603\nnet A R1.1 C1.1\nnet GND R1.2 C1.2\n").unwrap();
    let sch = crate::schematic::to_kicad_sch(&nl);
    assert_eq!(sch.matches("(label ").count(), 4);
    assert!(sch.contains("\"A\""));
    assert!(sch.contains("\"GND\""));
    // an R and a C do not share a symbol: each kind draws its own shape
    assert_eq!(sch.matches("(symbol \"pcbk:R\"").count(), 1, "resistor drawn once");
    assert_eq!(sch.matches("(symbol \"pcbk:C\"").count(), 1, "capacitor drawn once");
    assert_eq!(sch.matches("(lib_id \"pcbk:R\")").count(), 1);
    assert_eq!(sch.matches("(lib_id \"pcbk:C\")").count(), 1);
}

#[test]
fn schematic_pin_endpoints_stay_on_the_connection_grid() {
    let nl = model::parse_netlist("board 40 30\npart U1 MCU soic:8:p1.27:w6.0:l0.4\nnet A U1.1\n").unwrap();
    let sch = crate::schematic::to_kicad_sch(&nl);
    for line in sch.lines().filter(|l| l.trim_start().starts_with("(label ")) {
        let at = line.split("(at ").nth(1).unwrap();
        let mut it = at.split_whitespace();
        let x: f64 = it.next().unwrap().parse().unwrap();
        let y: f64 = it.next().unwrap().parse().unwrap();
        // KiCad's default grid is 1.27 mm; off-grid pins fail to connect
        assert!(((x / 1.27).round() * 1.27 - x).abs() < 1e-6, "x off grid: {x}");
        assert!(((y / 1.27).round() * 1.27 - y).abs() < 1e-6, "y off grid: {y}");
    }
}

#[test]
fn schematic_is_deterministic() {
    let src = "board 40 30\npart R1 1k 0603\npart U1 MCU soic:8:p1.27:w6.0:l0.4\nnet A R1.1 U1.1\n";
    let a = crate::schematic::to_kicad_sch(&model::parse_netlist(src).unwrap());
    let b = crate::schematic::to_kicad_sch(&model::parse_netlist(src).unwrap());
    assert_eq!(a, b, "uuid generation must be deterministic");
}

#[test]
fn schematic_picks_a_symbol_shape_from_the_reference() {
    let nl = model::parse_netlist(
        "board 40 30\npart U1 MCU soic:8:p1.27:w6.0:l0.4\npart R1 10k 0603\npart C1 100n 0603\npart D1 LED 0603\npart D2 1N4148 0603\npart Y1 8MHz 0603\n",
    )
    .unwrap();
    let sch = crate::schematic::to_kicad_sch(&nl);
    for want in ["pcbk:R", "pcbk:C", "pcbk:LED", "pcbk:D", "pcbk:Y", "pcbk:BLOCK8"] {
        assert!(sch.contains(&format!("(symbol \"{want}\"")), "missing symbol {want}");
    }
    // bodies differ per kind: the diode is a closed triangle, the resistor a box
    assert!(sch.contains("(polyline (pts (xy -1.27 -1.27) (xy -1.27 1.27) (xy 1.27 0) (xy -1.27 -1.27))"),
        "diode drawn as a triangle");
    assert!(sch.contains("(rectangle (start -1.905 -0.889) (end 1.905 0.889)"),
        "resistor drawn as an IEC box");
}

#[test]
fn schematic_carries_pin_names_and_the_title_block() {
    let nl = model::parse_netlist(
        "title 测试板\nrev 2.1\ncompany pcbk\ndate 2026-12-06\nboard 40 30\npart U1 MCU soic:8:p1.27:w6.0:l0.4\npin U1.1 VDD\npin U1.2 GND\nnet A U1.1\nnet GND U1.2\n",
    )
    .unwrap();
    let sch = crate::schematic::to_kicad_sch(&nl);
    assert!(sch.contains("(name \"VDD\""), "pin name must land inside the symbol");
    assert!(sch.contains("(name \"GND\""));
    assert!(sch.contains("(title \"测试板\")"));
    assert!(sch.contains("(rev \"2.1\")"));
    assert!(sch.contains("(date \"2026-12-06\")"));
    assert!(sch.contains("(company \"pcbk\")"));
}

#[test]
fn symbol_library_drops_the_library_prefix() {
    let nl = model::parse_netlist("board 40 30\npart R1 10k 0603\npart U1 MCU soic:8:p1.27:w6.0:l0.4\nnet A R1.1 U1.1\n").unwrap();
    let lib = crate::schematic::to_kicad_sym(&nl);
    assert!(lib.starts_with("(kicad_symbol_lib"));
    assert!(!lib.contains("pcbk:"), "a standalone library must not prefix its own names");
    assert!(lib.contains("(symbol \"R\""));
    assert!(lib.contains("(symbol \"BLOCK8\""));
}

#[test]
fn sheet_grows_only_when_the_drawing_no_longer_fits() {
    let small = model::parse_netlist("board 40 30\npart R1 10k 0603\npart R2 10k 0603\nnet A R1.1 R2.1\n").unwrap();
    let big_src = (0..120)
        .map(|i| format!("part R{i} 10k 0603\n"))
        .collect::<String>();
    let big = model::parse_netlist(&format!("board 400 300\n{big_src}")).unwrap();
    let a = crate::schematic::to_kicad_sch(&small);
    let b = crate::schematic::to_kicad_sch(&big);
    assert!(a.contains("(paper \"A4\")"), "two parts fit on A4");
    assert!(!b.contains("(paper \"A4\")"), "120 parts must move to a bigger sheet");
}

#[test]
fn labels_avoid_pin_numbers_on_both_sides() {
    let nl = model::parse_netlist("board 40 30\npart U1 MCU soic:8:p1.27:w6.0:l0.4\nnet A U1.1\nnet B U1.5\n").unwrap();
    let sch = crate::schematic::to_kicad_sch(&nl);
    // the justify flag sits on the line after the label header, so grab the block
    let blocks: Vec<&str> = sch.split("(label ").skip(1).collect();
    let left = blocks.iter().find(|b| b.starts_with("\"A\"")).unwrap();
    let right = blocks.iter().find(|b| b.starts_with("\"B\"")).unwrap();
    assert!(left[..120].contains("right bottom"), "left pin label runs leftwards: {}", &left[..120]);
    assert!(right[..120].contains("left bottom"), "right pin label runs rightwards");
}
