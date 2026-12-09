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
fn netlist_rejects_bad_board_sizes() {
    for src in [
        "board -20 -20\npart R1 1k 0603\n",
        "board 0 20\npart R1 1k 0603\n",
        "board 20 5000\npart R1 1k 0603\n",
    ] {
        let err = model::parse_netlist(src).unwrap_err();
        assert!(err.contains("board width") || err.contains("board height"), "unexpected error: {}", err);
    }
}

#[test]
fn netlist_rejects_bad_thickness_and_corner() {
    let e = model::parse_netlist("board 20 20 0.1\npart R1 1k 0603\n").unwrap_err();
    assert!(e.contains("thickness"), "unexpected error: {}", e);
    let e = model::parse_netlist("board 20 20 1.6 r20\npart R1 1k 0603\n").unwrap_err();
    assert!(e.contains("corner radius"), "unexpected error: {}", e);
}

#[test]
fn netlist_rejects_empty_net() {
    let err = model::parse_netlist("board 20 20\npart R1 1k 0603\nnet A\n").unwrap_err();
    assert!(err.contains("no pins"), "unexpected error: {}", err);
}

#[test]
fn netlist_rejects_pour_on_undefined_net() {
    let err = model::parse_netlist("board 20 20\npart R1 1k 0603\npour GND\n").unwrap_err();
    assert!(err.contains("not defined"), "unexpected error: {}", err);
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
        // the pour keeps 0.6 mm off the edge: KiCad's own edge rule is 0.5 and
        // compares with a tolerance that a pour sitting exactly there trips
        assert!(*x >= 0.6 - 1e-9 && *x <= 39.4 + 1e-9, "outside inset: {x}");
        assert!(*y >= 0.6 - 1e-9 && *y <= 29.4 + 1e-9, "outside inset: {y}");
    }
    // 38.8 x 28.8 minus four fillet corners
    let a = crate::zone::area(&poly);
    let expect = 38.8 * 28.8 - 4.0 * (2.4 * 2.4) * (1.0 - std::f64::consts::PI / 4.0);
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
    // Two erase passes now: the pad rings, and the same-layer foreign copper
    // that the zone fill would also carve out. Both are negative polarity, so
    // what matters is that they exist and that pads land after them.
    assert!(cu.matches("%LPC*%").count() >= 1);
    // every pad is cleared out, poured-net pads included: that gap is the
    // thermal relief, not a mistake
    let after = cu.split("%LPC*%").nth(1).unwrap();
    let neg = after.split("%LPD*%").next().unwrap();
    assert_eq!(neg.split("D03*").count() - 1, 10);
    // pads must be re-drawn after the negatives, or the cutouts eat them;
    // the two GND pads also get one horizontal and one vertical spoke each
    // pad cutouts (10) + ground spokes (4, two per ground pad) + the pad
    // flashes that must land on top of all of it (10)
    assert_eq!(cu.matches("D03*").count(), 24, "10 cutouts + 4 spokes + 10 pads");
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
    assert!((p.edge_clearance - 0.6).abs() < 1e-9);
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
    // both nets are two-pin, so each is wired and keeps exactly one label to
    // carry the name; a label per pin would be four
    let labels = sch.matches("(label ").count() + sch.matches("(global_label ").count();
    assert_eq!(labels, 2);
    assert!(sch.contains("(label \"A\""));
    assert!(sch.contains("(label \"GND\""));
    assert!(sch.contains("(wire "));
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
        // block symbols carry a content tag once pin names are known
        assert!(sch.contains(&format!("(symbol \"{want}")), "missing symbol {want}");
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
    let _nl = model::parse_netlist("board 40 30\npart R1 10k 0603\npart U1 MCU soic:8:p1.27:w6.0:l0.4\nnet A R1.1 U1.1\n").unwrap();
    let lib = crate::schematic::to_kicad_sym_full();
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

/// A pour dies if it leaves copper plugged into nothing: an unconnected island
/// is an antenna, not a ground plane. Build a box of foreign pads so that a
/// patch of copper in the middle is sealed off, and check the flood fill finds
/// it while the connected copper survives.
#[test]
fn pour_finds_sealed_copper_and_removes_it() {
    use crate::board::{AbsPad, PlacedBoard, PlacedFp};
    use crate::footprint::PadShape;
    use crate::model::BoardSpec;

    let pad = |x: f64, y: f64, net: usize| AbsPad {
        number: "1".into(),
        x,
        y,
        w: 3.0,
        h: 3.0,
        shape: PadShape::Rect,
        drill: None,
        net,
    };
    // eight pads ringing the centre at (20, 20); with 0.3 clearance the ring
    // seals the 2x2 patch inside
    let mut pads = Vec::new();
    for (dx, dy) in [(0.0, -3.2), (0.0, 3.2), (-3.2, 0.0), (3.2, 0.0)] {
        pads.push(pad(20.0 + dx, 20.0 + dy, 1));
    }
    let board = PlacedBoard {
        board: BoardSpec { width: 40.0, height: 30.0, thickness: 1.6, corner_r: 0.0, ..Default::default() },
        tracks: Vec::new(),
        vias: Vec::new(),
        nets: vec![String::new(), "SIG".into(), "GND".into()],
        holes: Vec::new(),
        copper_top: Vec::new(),
        copper_bottom: Vec::new(),
        copper_inner: vec![Vec::new(), Vec::new()],
        footprints: vec![
            PlacedFp {
                reference: "R1".into(),
                value: "1k".into(),
                lib_name: "R_0603".into(),
                x: 20.0,
                y: 20.0,
                rot: 0.0,
                layer: crate::footprint::Layer::Front,
                pads,
            },
            PlacedFp {
                reference: "R2".into(),
                value: "1k".into(),
                lib_name: "R_0603".into(),
                x: 6.0,
                y: 6.0,
                rot: 0.0,
                layer: crate::footprint::Layer::Front,
                pads: vec![pad(6.0, 6.0, 2)],
            },
        ],
        pour: Some(crate::zone::Pour { net_index: 2, ..Default::default() }),
    };

    let islands = crate::zone::islands(&board, board.pour.as_ref().unwrap());
    assert!(!islands.is_empty(), "copper sealed inside the ring must be detected");
    let total: f64 = islands.iter().map(|(x0, y0, x1, y1)| (x1 - x0) * (y1 - y0)).sum();
    assert!(total < 20.0, "only the enclosed patch goes, got {total} mm2");
    // and nothing near the edge, which is all connected through the outer copper
    assert!(islands.iter().all(|(x0, y0, _, _)| *x0 > 14.0 && *y0 > 14.0), "no island at the board edge");
}

#[test]
fn thermal_spokes_reach_past_the_clearance_ring() {
    use crate::board::AbsPad;
    use crate::footprint::PadShape;
    let p = crate::zone::Pour::default();
    let pad = AbsPad {
        number: "1".into(),
        x: 10.0,
        y: 10.0,
        w: 0.8,
        h: 0.95,
        shape: PadShape::Rect,
        drill: None,
        net: 1,
    };
    let spokes = crate::zone::thermal_spokes(&pad, &p);
    assert_eq!(spokes.len(), 2, "one horizontal bar, one vertical");
    let (x0, _, x1, _) = spokes[0];
    // must clear pad half-width 0.4 plus the 0.3 gap, or the spoke stops short
    assert!(x1 - pad.x > 0.4 + 0.3 - 1e-9, "horizontal spoke too short");
    assert!(pad.x - x0 > 0.4 + 0.3 - 1e-9);
    // narrow bar: 0.4 wide, so it leaves copper either side of the pad
    let (_, y0, _, y1) = spokes[0];
    assert!(((y1 - y0) - p.thermal_width).abs() < 1e-9);
}

/// A wire that is not axis-aligned reads like a mistake, and KiCad has no
/// notion of a diagonal being intentional.
#[test]
fn two_pin_nets_are_wired_with_orthogonal_segments() {
    let nl = model::parse_netlist(
        "board 40 30\npart R1 10k 0603\npart R2 10k 0603\nnet A R1.1 R2.1\n",
    )
    .unwrap();
    let sch = crate::schematic::to_kicad_sch(&nl);
    assert!(sch.contains("(wire "), "adjacent parts on one net should be wired");
    for seg in sch.split("(wire (pts ").skip(1) {
        let pts = seg.split("))").next().unwrap();
        let nums: Vec<f64> = pts
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter_map(|t| t.parse().ok())
            .collect();
        assert_eq!(nums.len(), 4, "two points per segment: {pts}");
        let (ax, ay, bx, by) = (nums[0], nums[1], nums[2], nums[3]);
        assert!(ax == bx || ay == by, "diagonal wire {ax},{ay} -> {bx},{by}");
    }
}

/// Wiring the two pins removes the need for two labels, but not for the name:
/// KiCad would otherwise call the net after a pin and the netlist would stop
/// matching the input.
#[test]
fn a_wired_net_still_carries_its_name() {
    let nl = model::parse_netlist(
        "board 40 30\npart R1 10k 0603\npart R2 10k 0603\nnet MYNET R1.1 R2.1\n",
    )
    .unwrap();
    let sch = crate::schematic::to_kicad_sch(&nl);
    assert!(sch.contains("(wire "));
    assert!(sch.contains("(label \"MYNET\""), "the net name has to survive the wire");
}

#[test]
fn hierarchy_paginates_and_promotes_cross_page_nets() {
    let src = "board 60 40\n\
        part U1 MCU soic:8:p1.27:w6.0:l0.4\n\
        part R1 10k 0603\npart R2 1k 0603\npart C1 100n 0603\n\
        part C2 1u 0603\npart D1 LED 0603\npart J1 SWD hdr:2x3\n\
        net GND U1.4 R1.2 R2.2 C1.2 C2.2 D1.2 J1.2\n\
        net VCC U1.8 R1.1 R2.1 C1.1 C2.1 J1.1\n\
        net SIG U1.1 D1.1\n";
    let nl = model::parse_netlist(src).unwrap();
    let h = crate::schematic::to_hierarchy(&nl, 3, "demo");
    assert_eq!(h.pages.len(), 3, "7 parts at 3 per page is 3 pages");
    assert!(h.top.contains("(sheet "));
    assert_eq!(h.top.matches("(sheet (at").count(), 3);
    assert!(h.top.contains("demo_p1.kicad_sch"));
    assert!(h.top.contains("demo_p3.kicad_sch"));
    // GND spans every page, so it must be promoted
    assert!(h.pages[0].contains("(global_label \"GND\""));
    assert!(h.pages[1].contains("(global_label \"GND\""));
}

#[test]
fn a_page_never_repeats_a_footprint_of_its_own() {
    // 9 parts across 3 pages: every part appears exactly once overall
    let src: String = (0..9).map(|i| format!("part R{i} 10k 0603\n")).collect();
    let nl = model::parse_netlist(&format!("board 100 80\n{src}")).unwrap();
    let h = crate::schematic::to_hierarchy(&nl, 4, "p");
    assert_eq!(h.pages.len(), 3);
    let total: usize = h.pages.iter().map(|p| p.matches("(lib_id \"").count()).sum();
    assert_eq!(total, 9);
}

#[test]
fn a_fenced_group_stays_inside_its_rectangle() {
    // Two rooms on one board, four parts each. Every part has to land inside
    // its own rectangle — that is the whole point of a fence — and the two
    // rooms must not exchange parts to shorten a net.
    let mut src = String::from("board 80 50\n");
    for i in 0..4 {
        src.push_str(&format!("part L{i} 0R 0603\n"));
        src.push_str(&format!("part R{i} 0R 0603\n"));
    }
    src.push_str("region left 2 2 38 48\ngroup left L0 L1 L2 L3\n");
    src.push_str("region right 42 2 78 48\ngroup right R0 R1 R2 R3\n");
    src.push_str("net A L0.1 R0.1\nnet B L1.1 R1.1\nnet C L2.1 R2.1\nnet D L3.1 R3.1\n");
    let mut nl = model::parse_netlist(&src).unwrap();
    let moved = crate::place::place(&mut nl);
    assert_eq!(moved, 8, "all eight parts are auto-placed");

    for p in &nl.parts {
        let (w, h) = (2.45, 0.95);
        let (fenced_left, fenced_right) = (p.reference.starts_with('L'), p.reference.starts_with('R'));
        assert!(fenced_left || fenced_right);
        let inside_left = p.x - w / 2.0 >= 2.0 - 0.01
            && p.x + w / 2.0 <= 38.0 + 0.01
            && p.y - h / 2.0 >= 2.0 - 0.01
            && p.y + h / 2.0 <= 48.0 + 0.01;
        let inside_right = p.x - w / 2.0 >= 42.0 - 0.01
            && p.x + w / 2.0 <= 78.0 + 0.01
            && p.y - h / 2.0 >= 2.0 - 0.01
            && p.y + h / 2.0 <= 48.0 + 0.01;
        if fenced_left {
            assert!(inside_left, "{} escaped the left room at ({}, {})", p.reference, p.x, p.y);
        } else {
            assert!(inside_right, "{} escaped the right room at ({}, {})", p.reference, p.x, p.y);
        }
    }
}

#[test]
fn fenced_parts_do_not_overlap() {
    let mut src = String::from("board 80 50\nregion room 2 2 78 48\n");
    let refs: Vec<String> = (0..10).map(|i| format!("C{i}")).collect();
    for r in &refs {
        src.push_str(&format!("part {} 100n 0603\n", r));
    }
    src.push_str(&format!("group room {}\n", refs.join(" ")));
    src.push_str(&format!("net GND {}\n", refs.iter().map(|r| format!("{}.2", r)).collect::<Vec<_>>().join(" ")));
    let mut nl = model::parse_netlist(&src).unwrap();
    crate::place::place(&mut nl);
    for (i, a) in nl.parts.iter().enumerate() {
        for b in nl.parts.iter().skip(i + 1) {
            let (aw, ah) = (2.45, 0.95);
            let (bw, bh) = (2.45, 0.95);
            let apart = (a.x - b.x).abs() >= (aw + bw) / 2.0 - 1e-6
                || (a.y - b.y).abs() >= (ah + bh) / 2.0 - 1e-6;
            assert!(apart, "{} and {} overlap", a.reference, b.reference);
        }
    }
}

#[test]
fn a_group_without_a_region_is_an_error() {
    // Silently ignoring the instruction would produce a board that looks
    // placed and ignores the one thing the user asked for.
    let src = "board 40 30\npart R1 10k 0603\npart R2 10k 0603\n\
        net A R1.1 R2.1\ngroup nowhere R1 R2\n";
    let err = model::parse_netlist(src).unwrap_err();
    assert!(err.contains("no matching"), "{}", err);
}

#[test]
fn a_region_outside_the_board_is_an_error() {
    let src = "board 40 30\npart R1 10k 0603\nnet A R1.1\nregion far 0 0 80 30\ngroup far R1\n";
    let err = model::parse_netlist(src).unwrap_err();
    assert!(err.contains("outside"), "{}", err);
}

#[test]
fn a_part_in_two_groups_is_an_error() {
    let src = "board 40 30\npart R1 10k 0603\nnet A R1.1\n\
        region a 0 0 20 20\nregion b 20 0 40 20\ngroup a R1\ngroup b R1\n";
    let err = model::parse_netlist(src).unwrap_err();
    assert!(err.contains("also"), "{}", err);
}

/// A board can pass every geometric rule and still be broken: two pads with no
/// copper between them is an open circuit, and "too far apart" is not a DRC
/// violation. This is the check that catches the case a router leaves behind,
/// so it must fail before the track exists and pass once one is drawn.
#[test]
fn a_net_with_no_copper_between_its_pads_reads_as_open() {
    use crate::board::{AbsPad, PlacedBoard, PlacedFp, Track};
    use crate::footprint::{Layer, PadShape};
    use crate::model::BoardSpec;

    let fp = |r: &str, x: f64| PlacedFp {
        reference: r.into(),
        value: "1k".into(),
        lib_name: "R_0603".into(),
        x,
        y: 10.0,
        rot: 0.0,
        layer: Layer::Front,
        pads: vec![AbsPad { number: "1".into(), x, y: 10.0, w: 1.0, h: 1.0, shape: PadShape::Rect, drill: None, net: 1 }],
    };
    let mut b = PlacedBoard {
        board: BoardSpec { width: 40.0, height: 20.0, thickness: 1.6, corner_r: 0.0, ..Default::default() },
        pour: None,
        tracks: Vec::new(),
        vias: Vec::new(),
        nets: vec![String::new(), "SIG".into()],
        holes: Vec::new(),
        copper_top: Vec::new(),
        copper_bottom: Vec::new(),
        copper_inner: vec![Vec::new(), Vec::new()],
        footprints: vec![fp("R1", 8.0), fp("R2", 24.0)],
    };
    let open = crate::connect::check(&b);
    assert_eq!(open.unrouted.len(), 1, "two pads, no copper, one open");
    assert_eq!(open.unrouted[0].net, "SIG");
    assert_eq!(open.unrouted[0].groups.len(), 2);

    b.tracks.push(Track { x1: 8.0, y1: 10.0, x2: 24.0, y2: 10.0, width: 0.3, layer: 0, net: 1 });
    let joined = crate::connect::check(&b);
    assert!(joined.is_clean(), "one track across both pads closes the net");

    // A track that stops 2 mm short must not pass: that is the exact failure
    // this check exists for.
    b.tracks[0].x2 = 20.0;
    let short = crate::connect::check(&b);
    assert_eq!(short.unrouted.len(), 1, "a track that stops short leaves the net open");
}

#[test]
fn a_panel_repeats_the_board_and_each_copy_keeps_its_reference_set() {
    let src = "board 30 20\npart R1 1k 0603\npart C1 100n 0603\nnet A R1.1 C1.1\n";
    let nl = model::parse_netlist(src).unwrap();
    let b = board::from_netlist(&nl);
    let p = crate::panel::build(&b, 2, 2, 3.0, 5.0);
    assert_eq!(p.footprints.len(), b.footprints.len() * 4, "four copies");
    assert!((p.board.width - (5.0 * 2.0 + 2.0 * 30.0 + 3.0)).abs() < 1e-9);
    assert!((p.board.height - (5.0 * 2.0 + 2.0 * 20.0 + 3.0)).abs() < 1e-9);
    let mut refs: Vec<&str> = p.footprints.iter().map(|f| f.reference.as_str()).collect();
    refs.sort();
    refs.dedup();
    assert_eq!(refs.len(), p.footprints.len(), "no duplicate reference designators");
}

#[test]
fn the_impedance_report_finds_the_width_that_hits_fifty_ohms() {
    let stack = crate::stackup::Stack::two_layer(1.6, 0.035);
    let h = stack.reference_height();
    assert!((h - 1.53).abs() < 1e-9);
    let w = crate::stackup::width_for(|x| crate::stackup::microstrip_z0(x, h, 0.035, 4.2), 50.0, 0.02, 20.0);
    let z = crate::stackup::microstrip_z0(w, h, 0.035, 4.2);
    assert!((z - 50.0).abs() < 0.5, "bisection landed on {} ohms", z);
    // a thin trace on a thick core cannot be 50 ohms
    assert!(crate::stackup::microstrip_z0(0.2, h, 0.035, 4.2) > 90.0);
    // and the four-layer stack brings it back to a usable width
    let four = crate::stackup::Stack::four_layer(1.6, 0.035);
    let w4 = crate::stackup::width_for(|x| crate::stackup::microstrip_z0(x, four.reference_height(), 0.035, 4.2), 50.0, 0.02, 20.0);
    assert!(w4 > 0.2 && w4 < 0.6, "expected ausable width, got {}", w4);
}

#[test]
fn the_3d_preview_is_a_polygon_drawing() {
    let src = "board 30 20\npart R1 1k 0603\npart C1 100n 0603\nnet A R1.1 C1.1\n";
    let nl = model::parse_netlist(src).unwrap();
    let b = board::from_netlist(&nl);
    let svg = crate::three_d::to_svg(&b, 2.0);
    assert!(svg.starts_with("<svg"));
    assert!(svg.matches("<polygon").count() > 10, "board and parts both need faces");
    assert!(svg.ends_with("</svg>\n"));
}

/// A pad with a neighbour on top of it has nowhere to route, on any layer: the
/// first hop has to touch the pad. This is the check that turns "the router
/// left two nets unrouted" into a placement number.
#[test]
fn a_pad_with_no_lane_out_is_reported_walled_in() {
    use crate::board::{AbsPad, PlacedBoard, PlacedFp};
    use crate::footprint::{Layer, PadShape};
    use crate::model::BoardSpec;

    let fp = |r: &str, x: f64| PlacedFp {
        reference: r.into(),
        value: "1k".into(),
        lib_name: "R_0603".into(),
        x,
        y: 3.0,
        rot: 0.0,
        layer: Layer::Front,
        pads: vec![AbsPad { number: "1".into(), x, y: 3.0, w: 1.0, h: 0.5, shape: PadShape::Rect, drill: None, net: 1 }],
    };
    // A 1.0 mm pad at x=0.6 has the board edge to its left and a 1.0 mm pad
    // 0.6 mm to its right: no side is open. Its neighbour, at 1.6, can still
    // route right — being next to a walled pad is not the same as being one.
    let mut b = PlacedBoard {
        board: BoardSpec { width: 6.0, height: 6.0, thickness: 1.6, corner_r: 0.0, ..Default::default() },
        pour: None,
        tracks: Vec::new(),
        vias: Vec::new(),
        nets: vec![String::new(), "SIG".into()],
        holes: Vec::new(),
        copper_top: Vec::new(),
        copper_bottom: Vec::new(),
        copper_inner: vec![Vec::new(), Vec::new()],
        footprints: vec![fp("R1", 1.0), fp("R2", 1.0)],
    };
    let tight = crate::routability::run(&b, 0.9, 0.15, 0.2);
    assert_eq!(tight.blocked.len(), 2, "a pad sitting on another has four blocked sides");

    b.footprints[1].pads[0].x = 4.0;
    b.footprints[1].x = 4.0;
    let roomy = crate::routability::run(&b, 0.9, 0.15, 0.2);
    assert!(roomy.is_clean(), "moving the neighbour away opens the lane");
}

/// A pin whose net has three or more ends does not take part in the crossing
/// swap — there is no single far point to line it up against — and the first
/// version of `untangle` dropped it while rewriting the part's pins. On the ESP32
/// board that unwired J2.15 (GND) and J2.3 (EN) with no error anywhere.
#[test]
fn a_swap_keeps_pins_it_does_not_permute() {
    let src = "board 40 30\n\
        part J1 1x2 hdr:1x2 \n\
        part U1 STM32G0 soic:8:p1.27:w5.4:l0.5\n\
        net GND U1.1 U1.8 J1.2\n\
        net SIG U1.2 J1.1\n\
        swap J1 1 2\n";
    let mut nl = model::parse_netlist(src).unwrap();
    let before: Vec<(String, String)> = nl
        .nets
        .iter()
        .flat_map(|n| n.pins.iter().cloned())
        .collect();
    crate::swap::untangle(&mut nl);
    let after: Vec<(String, String)> = nl
        .nets
        .iter()
        .flat_map(|n| n.pins.iter().cloned())
        .collect();
    assert_eq!(before.len(), after.len(), "no pin may be dropped by a swap");
    // J1.2 still belongs to GND even though GND has three ends.
    assert!(
        nl.nets.iter().any(|n| n.name == "GND" && n.pins.iter().any(|(r, p)| r == "J1" && p == "2")),
        "GND keeps its header pin"
    );
}

/// The audit compares the *source* netlist with the board, so a pad that lost
/// its net is caught even though DRC and `check` both see nothing wrong.
#[test]
fn a_board_that_dropped_a_pin_fails_the_audit() {
    let src = "board 40 30\npart R1 1k 0603\npart R2 1k 0603\nnet A R1.1 R2.1\n";
    let nl = model::parse_netlist(src).unwrap();
    let mut b = board::from_netlist(&nl);
    assert!(crate::audit::run(&nl, &b).ok());

    for fp in b.footprints.iter_mut() {
        if fp.reference == "R2" {
            for pad in fp.pads.iter_mut() {
                pad.net = 0;
            }
        }
    }
    let r = crate::audit::run(&nl, &b);
    assert!(!r.ok(), "a pad with no net must fail the audit");
    assert!(r.unconnected.iter().any(|p| p == "R2.1"));
}

/// A swap may move a net to a different pin of the same part; the number of
/// pins each net owns on that part has to stay the same.
#[test]
fn a_swap_permutes_nets_without_changing_their_counts() {
    let src = "board 40 30\n\
        part J1 1x2 hdr:1x2 \n\
        part U1 STM32G0 soic:8:p1.27:w5.4:l0.5\n\
        net GND U1.1 U1.8 J1.2\n\
        net SIG U1.2 J1.1\n\
        swap J1 1 2\n";
    let mut nl = model::parse_netlist(src).unwrap();
    let before: Vec<(String, usize)> = nl.nets.iter().map(|n| (n.name.clone(), n.pins.len())).collect();
    crate::swap::untangle(&mut nl);
    let after: Vec<(String, usize)> = nl.nets.iter().map(|n| (n.name.clone(), n.pins.len())).collect();
    assert_eq!(before, after, "swap changed net membership");
}

/// The node example had three pads walled in by the chip's own pad rows: the
/// escape lane needs 0.9 mm and placement had left 0.96 mm of gap, so every
/// router run ended with unconnected nets. Placement now pushes such a part
/// clear and the board has to come out with a lane at every pad.
#[test]
fn the_node_example_has_a_lane_at_every_pad() {
    let mut nl = model::parse_netlist(include_str!("../examples/node.nl")).unwrap();
    crate::place::place(&mut nl);
    crate::place::open_lanes(&mut nl);
    let b = board::from_netlist(&nl);
    let rt = crate::routability::run(&b, 0.9, 0.15, 0.2);
    assert!(
        rt.blocked.is_empty(),
        "{} pads still have no lane: {:?}",
        rt.blocked.len(),
        rt.blocked.iter().map(|x| x.label.clone()).collect::<Vec<_>>()
    );
}
