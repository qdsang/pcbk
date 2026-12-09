//! pcbk — headless, deterministic PCB builder.
//!
//! `netlist -> placed board -> .kicad_pcb -> DRC report`
//!
//! Everything is CLI-first so an agent can drive it without a GUI, a license,
//! or a 2 GB install.

mod audit;
mod board;
mod connect;
mod drc;
mod dsn;
mod fill;
mod footprint;
mod gerber;
mod lib_export;
mod manufacturing;
mod mcp;
mod model;
mod outline;
mod panel;
mod place;
mod routability;
mod schematic;
mod ses;
mod stackup;
mod stitch;
mod three_d;
mod swap;
mod sexpr;
mod silk_font;
mod viz;
mod zone;

#[cfg(test)]
mod tests;

use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

/// Write `data` to `path`, creating any missing parent directories first.
/// Every output flag accepts a path that does not exist yet; making the caller
/// `mkdir -p` by hand was a papercut that showed up the moment a script wrote
/// into a fresh directory.
fn write_out<P: AsRef<Path>, D: AsRef<[u8]>>(path: P, data: D) -> std::io::Result<()> {
    let p = path.as_ref();
    if let Some(dir) = p.parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir)?;
        }
    }
    fs::write(p, data)
}

fn usage() -> String {
    [
        "pcbk {} — headless PCB builder",
        "",
        "USAGE:",
        "  pcbk build <netlist.nl> -o <out.kicad_pcb> [--drc] [--json]",
        "  pcbk drc <file.kicad_pcb> [--json] [--clearance 0.15]
  pcbk check <file.kicad_pcb> [--json]       # every net one piece of copper
  pcbk islands <file.kicad_pcb> [--json]     # copper pieces with nothing anchoring them
  pcbk routability <file.kicad_pcb> [--json] # can every pin leave its pad?",
        "  pcbk inspect <file.kicad_pcb> [--json]",
        "  pcbk parse <file.kicad_pcb>          # L0 syntax check only",
        "  pcbk svg <file.kicad_pcb> -o <out.svg> [--scale 10]",
        "  pcbk lib <netlist.nl>... -o <dir> [--install]  # .kicad_mod + fp-lib-table",
        "  pcbk sch <netlist.nl> -o <out.kicad_sch> [--pages auto|N]",
        "  pcbk symlib [netlist.nl] -o <dir> [--install]  # symbols for ERC",
        "  pcbk gerber <file.kicad_pcb> -o <dir> # export Gerber + Excellon",
        "  pcbk bom <file.kicad_pcb> -o <bom.csv>",
        "  pcbk pos <file.kicad_pcb> -o <pos.csv>",
        "  pcbk dsn <board> -o <out.dsn>         # Specctra session for a router",
        "  pcbk import-ses <board> <route.ses> -o <out.kicad_pcb>",
        "  pcbk mcp                             # MCP server over stdio",
        "  pcbk mcp-schema                      # MCP tool definitions as JSON",
        "  pcbk -V | --version                  # print version",
        "",
        "NETLIST:",
        "  board <w> <h> [thickness] [r<corner>]",
        "  part <ref> <value> <footprint> [@ <x> <y> [rot]]",
        "  net <name> <ref>.<pin> ...",
        "  pin <ref>.<pin> <name>              # schematic pin label",
        "  pour <net> [top|bottom|both]        # ground plane",
        "  title / rev / company / date        # title block",
        "",
        "FOOTPRINT: 0402 0603 0805 1206",
        "           soic:<pins>:p<pitch>:w<span>:l<lead_w>",
        "           qfp:<pins>:p<pitch>:w<lead_w>:bx<body_x>:by<body_y>",
        "           hdr:<rows>x<cols>",
    ]
    .join("\n")
    .replace("{}", env!("CARGO_PKG_VERSION"))
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}
fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        println!("{}", usage());
        return ExitCode::SUCCESS;
    }
    match args[0].as_str() {
        "build" => cmd_build(&args),
        "drc" => cmd_drc(&args),
        "check" => cmd_check(&args),
        "islands" => cmd_islands(&args),
        "audit" => cmd_audit(&args),
        "routability" => cmd_routability(&args),
        "inspect" => cmd_inspect(&args),
        "parse" => cmd_parse(&args),
        "svg" => cmd_svg(&args),
        "3d" => cmd_3d(&args),
        "panel" => cmd_panel(&args),
        "stackup" => cmd_stackup(&args),
        "lib" => cmd_lib(&args),
        "gerber" => cmd_gerber(&args),
        "sch" => cmd_sch(&args),
        "symlib" => cmd_symlib(&args),
        "bom" => cmd_bom(&args),
        "pos" => cmd_pos(&args),
        "dsn" => cmd_dsn(&args),
        "import-ses" => cmd_import_ses(&args),
        "-V" | "--version" | "version" => {
            println!("pcbk {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "mcp-schema" => {
            println!("{}", mcp::tools_json());
            ExitCode::SUCCESS
        }
        "mcp" => {
            // stdio JSON-RPC server; stdout is the transport, so nothing else
            // may print to it
            ExitCode::from(mcp::serve() as u8)
        }
        "-h" | "--help" | "help" => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("unknown command `{}`\n\n{}", other, usage());
            ExitCode::from(2)
        }
    }
}

/// Write the Specctra DSN a router reads.
fn cmd_dsn(args: &[String]) -> ExitCode {
    let Some(input) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("dsn: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let out = arg_value(args, "-o").unwrap_or_else(|| input.replace(".kicad_pcb", ".dsn"));
    let src = match fs::read_to_string(input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("dsn: {}: {}", input, e);
            return ExitCode::from(1);
        }
    };
    let placed = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("dsn: parse: {}", e);
            return ExitCode::from(1);
        }
    };
    let name = std::path::Path::new(&out)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("board")
        .to_string();
    let txt = dsn::export(&placed, &name);
    if let Err(e) = write_out(&out, &txt) {
        eprintln!("dsn: write {}: {}", out, e);
        return ExitCode::from(1);
    }
    println!("  dsn       {} ({} parts, {} nets)", out, placed.footprints.len(), placed.nets.len().saturating_sub(1));
    ExitCode::SUCCESS
}

/// Take the wires a router laid down and merge them into the placed board,
/// then refill the pour around them.
fn cmd_import_ses(args: &[String]) -> ExitCode {
    let pos: Vec<&String> = args.iter().skip(1).filter(|a| !a.starts_with('-')).collect();
    let (Some(board), Some(ses)) = (pos.first(), pos.get(1)) else {
        eprintln!("import-ses: usage: pcbk import-ses <board> <route.ses> -o <out>");
        return ExitCode::from(2);
    };
    let out = arg_value(args, "-o").unwrap_or_else(|| board.replace(".kicad_pcb", "_routed.kicad_pcb"));

    let src = match fs::read_to_string(board.as_str()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("import-ses: {}: {}", board, e);
            return ExitCode::from(1);
        }
    };
    let mut placed = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("import-ses: parse: {}", e);
            return ExitCode::from(1);
        }
    };
    let ses_src = match fs::read_to_string(ses.as_str()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("import-ses: {}: {}", ses, e);
            return ExitCode::from(1);
        }
    };
    let (routes, vias) = match ses::parse(&ses_src) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("import-ses: {}", e);
            return ExitCode::from(1);
        }
    };

    let t0 = Instant::now();
    
    ses::apply(&mut placed, &routes, &vias);
    let stitched = ses::stitch_vias(&mut placed);
    let (bridged, unclosed) = stitch::close_heads(&mut placed, stitch::MAX_JOIN_MM);
    for note in &unclosed {
        eprintln!("  warning   {note}");
    }
    let pruned = 0;
    let stitched_gnd = stitch::gnd_vias(&mut placed);
    // Whatever the pour kept but nothing anchors gets one hole down, so the
    // copper is not floating even though it carries no pad.
    stitch::refresh_copper(&mut placed);
    let rescued = stitch::rescue_floating(&mut placed);
    stitch::refresh_copper(&mut placed);
    let txt = board::to_kicad_pcb(&placed);
    if let Err(e) = write_out(&out, &txt) {
        eprintln!("import-ses: write {}: {}", out, e);
        return ExitCode::from(1);
    }
    let fill = if placed.pour.is_some() {
        crate::fill::fill(&placed, placed.pour.as_ref().unwrap(), 0).len()
    } else {
        0
    };
    println!(
        "  import    {} tracks (+{} bridged, -{} stubs), {} vias (+{} stitched, +{} gnd, +{} rescued), {} fill polygons -> {}  ({:.1} ms)",
        placed.tracks.len(),
        bridged,
        pruned,
        placed.vias.len(),
        stitched,
        stitched_gnd,
        rescued,
        fill,
        out,
        t0.elapsed().as_secs_f64() * 1000.0
    );
    ExitCode::SUCCESS
}


fn cmd_build(args: &[String]) -> ExitCode {
    let Some(input) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("build: missing <netlist.nl>");
        return ExitCode::from(2);
    };
    let Some(out) = arg_value(args, "-o") else {
        eprintln!("build: missing -o <out.kicad_pcb>");
        return ExitCode::from(2);
    };

    let t0 = Instant::now();
    let src = match fs::read_to_string(input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("build: cannot read {}: {}", input, e);
            return ExitCode::FAILURE;
        }
    };
    let nl = match model::parse_netlist(&src) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("build: netlist error: {}", e);
            return ExitCode::FAILURE;
        }
    };
    // A netlist may leave coordinates out. The board still needs an answer, so
    // place first and let the rest of the pipeline run on a decided layout.
    let mut nl = nl;
    let auto = place::place(&mut nl);
    if auto > 0 {
        println!("  place     {} parts auto-placed", auto);
    }
    // The swap rewrites which net sits on which pin. Snapshot the counts first
    // so a permutation that quietly drops a pin is caught here, before it can
    // reach a board where nothing downstream would see it.
    let before: Vec<(String, usize)> = nl
        .nets
        .iter()
        .map(|n| (n.name.clone(), n.pins.len()))
        .collect();
    let swapped = swap::untangle(&mut nl);
    let after: Vec<(String, usize)> = nl
        .nets
        .iter()
        .map(|n| (n.name.clone(), n.pins.len()))
        .collect();
    if before != after {
        let lost: Vec<String> = before
            .iter()
            .filter_map(|(name, n)| {
                let now = after.iter().find(|(m, _)| m == name).map(|(_, k)| *k).unwrap_or(0);
                (now != *n).then(|| format!("{}: {} -> {}", name, n, now))
            })
            .collect();
        eprintln!("error: swap changed net membership: {}", lost.join(", "));
        return ExitCode::FAILURE;
    }
    if swapped > 0 {
        println!("  swap      {} pins reassigned to remove crossings", swapped);
    }
    let stats = nl.stats();
    // Push parts that lost their escape lane out of the way before the board is
    // frozen. A placement that walls a pin in is not a cosmetic problem: it is
    // a pin no router can ever connect.
    // PCBK_ALLOW_WALLED=1 writes the board even if a pad has no lane out.
    // Only for inspecting a placement that is still being tuned.
    let walled = if std::env::var("PCBK_ALLOW_WALLED").is_ok() {
        place::open_lanes(&mut nl);
        Vec::new()
    } else {
        place::open_lanes(&mut nl)
    };
    if !walled.is_empty() {
        eprintln!(
            "error: {} pins still have no lane out after moving their parts: {}",
            walled.len(),
            walled.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
        );
        return ExitCode::FAILURE;
    }
    let placed = board::from_netlist(&nl);

    // Every pin the netlist names must exist on the board with that net. A pad
    // that loses its net does not violate any rule — it simply stops being
    // copper — so a silent mismatch here is worse than a DRC error.
    let mut lost: Vec<String> = Vec::new();
    for (ni, net) in placed.nets.iter().enumerate() {
        if ni == 0 {
            continue;
        }
        let Some(src_net) = nl.nets.iter().find(|n| &n.name == net) else { continue };
        for (r, p) in &src_net.pins {
            let ok = placed
                .footprints
                .iter()
                .find(|f| &f.reference == r)
                .map(|f| f.pads.iter().any(|pad| &pad.number == p && pad.net == ni))
                .unwrap_or(false);
            if !ok {
                lost.push(format!("{}.{} ({})", r, p, net));
            }
        }
    }

    if let Err(e) = board::roundtrip_ok(&placed) {
        eprintln!("build: internal round-trip check failed: {}", e);
        return ExitCode::FAILURE;
    }

    let mask = arg_value(args, "--mask-expand")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(board::MASK_CLEARANCE);
    let text = board::to_kicad_pcb_with(&placed, mask);
    if let Err(e) = write_out(&out, &text) {
        eprintln!("build: cannot write {}: {}", out, e);
        return ExitCode::FAILURE;
    }
    let elapsed = t0.elapsed();

    let report = drc::run(&placed, &drc::Rules::default());
    if has_flag(args, "--json") {
        let j = serde_json::json!({
            "ok": report.ok(),
            "output": out,
            "bytes": text.len(),
            "parts": stats.parts,
            "pads": stats.pads,
            "nets": stats.nets,
            "elapsed_ms": elapsed.as_secs_f64() * 1000.0,
            "drc": {
                "errors": report.errors(),
                "warnings": report.warnings(),
                "violations": report.violations.iter().map(|v| serde_json::json!({
                    "rule": v.rule,
                    "severity": v.severity.as_str(),
                    "at": v.where_,
                    "measured": v.measured,
                    "required": v.required,
                })).collect::<Vec<_>>(),
            }
        });
        println!("{}", serde_json::to_string_pretty(&j).unwrap());
    } else {
        println!(
            "built {}  {} parts / {} pads / {} nets  {} bytes  {:.2} ms",
            out,
            stats.parts,
            stats.pads,
            stats.nets,
            text.len(),
            elapsed.as_secs_f64() * 1000.0
        );
        // Placement quality, before any router runs. A pad with no lane out is
        // unroutable on every layer — the first hop has to touch the pad — so
        // it belongs here, next to the part count, not in a screenshot.
        if !lost.is_empty() {
            eprintln!(
                "error: {} pins named in the netlist are not on the board: {}",
                lost.len(),
                lost.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
            );
        }
        let rt = routability::run(&placed, 0.9, 0.15, 0.2);
        if !rt.is_clean() {
            eprintln!(
                "warning: {} of {} pads have no lane out ({}); `pcbk routability {}` lists them",
                rt.blocked.len(),
                rt.pads,
                rt.blocked.iter().take(3).map(|x| x.label.clone()).collect::<Vec<_>>().join(", "),
                out
            );
        }
        if has_flag(args, "--drc") {
            print!("{}", drc::format_report(&report));
        }
    }

    if report.ok() && lost.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn cmd_audit(args: &[String]) -> ExitCode {
    let Some(nl_path) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("audit: missing <netlist.nl>");
        return ExitCode::from(2);
    };
    let Some(pcb_path) = args.get(2).filter(|a| !a.starts_with('-')) else {
        eprintln!("audit: missing <board.kicad_pcb>");
        return ExitCode::from(2);
    };
    let src = match fs::read_to_string(nl_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("audit: cannot read {}: {}", nl_path, e);
            return ExitCode::FAILURE;
        }
    };
    let nl = match model::parse_netlist(&src) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("audit: netlist error: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let bsrc = match fs::read_to_string(pcb_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("audit: cannot read {}: {}", pcb_path, e);
            return ExitCode::FAILURE;
        }
    };
    let b = match board::parse_board(&bsrc) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("audit: board parse: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let r = audit::run(&nl, &b);
    println!(
        "audit  {} pins in netlist, {} on the board  (parts {}, nets {})",
        r.pins,
        r.placed,
        b.footprints.len(),
        b.nets.len().saturating_sub(1)
    );
    for line in r.absent.iter().take(10) {
        println!("  no pad  {}", line);
    }
    for line in r.unconnected.iter().take(10) {
        println!("  no net  {}", line);
    }
    for line in r.mismatch.iter().take(10) {
        println!("  count   {}", line);
    }
    for line in r.extra.iter().take(10) {
        println!("  extra   {}", line);
    }
    if r.ok() {
        println!("RESULT: AUDIT PASS (every netlist pin is on the board under its net)");
        ExitCode::SUCCESS
    } else {
        println!("RESULT: AUDIT FAIL");
        ExitCode::from(1)
    }
}

fn cmd_drc(args: &[String]) -> ExitCode {
    let Some(path) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("drc: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("drc: cannot read {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    };
    let b = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("drc: parse failed: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let mut rules = drc::Rules::default();
    if let Some(c) = arg_value(args, "--clearance").and_then(|s| s.parse::<f64>().ok()) {
        rules.clearance = c;
    }
    if let Some(g) = arg_value(args, "--hole-gap").and_then(|s| s.parse::<f64>().ok()) {
        rules.hole_to_hole = g;
    }
    let report = drc::run(&b, &rules);

    if has_flag(args, "--json") {
        let j = serde_json::json!({
            "ok": report.ok(),
            "parts": report.part_count,
            "pads": report.pad_count,
            "nets": report.net_count,
            "errors": report.errors(),
            "warnings": report.warnings(),
            "violations": report.violations.iter().map(|v| serde_json::json!({
                "rule": v.rule,
                "severity": v.severity.as_str(),
                "at": v.where_,
                "measured": v.measured,
                "required": v.required,
                "message": v.message,
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&j).unwrap());
    } else {
        print!("{}", drc::format_report(&report));
    }

    if report.ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn cmd_islands(args: &[String]) -> ExitCode {
    let Some(path) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("islands: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("islands: cannot read {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    };
    let b = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("islands: parse failed: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let r = connect::islands(&b);
    if has_flag(args, "--json") {
        let j = serde_json::json!({
            "layers": r.per_layer.iter().map(|(l, n, a)| serde_json::json!({
                "layer": crate::board::layer_name(*l), "pieces": n, "area_mm2": a,
            })).collect::<Vec<_>>(),
            "floating": r.floating.iter().map(|i| serde_json::json!({
                "layer": crate::board::layer_name(i.layer),
                "area_mm2": i.area, "x": i.x, "y": i.y,
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&j).unwrap());
    } else {
        println!("islands  {} copper layers", r.per_layer.len());
        for (l, n, a) in &r.per_layer {
            println!(
                "  {:<8} {:>3} pieces  {:>8.1} mm²",
                crate::board::layer_name(*l),
                n,
                a
            );
        }
        if r.floating.is_empty() {
            println!("RESULT: ANCHORED (every piece of copper touches a pad or via of its net)");
        } else {
            println!("  [floating] {} pieces have no pad or via of their net:", r.floating.len());
            for i in r.floating.iter().take(20) {
                println!(
                    "      {:<8} {:>6.1} mm² at ({:.1}, {:.1})",
                    crate::board::layer_name(i.layer),
                    i.area,
                    i.x,
                    i.y
                );
            }
            println!("RESULT: {} FLOATING", r.floating.len());
        }
    }
    ExitCode::SUCCESS
}

fn cmd_check(args: &[String]) -> ExitCode {
    let Some(path) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("check: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("check: cannot read {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    };
    let b = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("check: parse failed: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let report = connect::check(&b);
    if has_flag(args, "--json") {
        let j = serde_json::json!({
            "ok": report.is_clean(),
            "nets": report.checked,
            "orphan_tracks": report.orphan,
            "groups": report.groups.iter().map(|(n, gs)| serde_json::json!({
                "net": n, "groups": gs,
            })).collect::<Vec<_>>(),
            "dangling_ends": report.dangling.iter().map(|(x, y, n)| serde_json::json!({
                "x": x, "y": y, "net": n,
            })).collect::<Vec<_>>(),
            "unrouted": report.unrouted.iter().map(|u| serde_json::json!({
                "net": u.net,
                "groups": u.groups,
                "pairs": u.pairs(),
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&j).unwrap());
    } else {
        println!(
            "check  {} tracks, {} vias, {} nets with two or more pads",
            b.tracks.len(),
            b.vias.len(),
            report.checked
        );
        if report.orphan > 0 {
            println!("  [net]  {} tracks have no net (ghost copper)", report.orphan);
        }
        for u in &report.unrouted {
            println!("  [open] {:<10} {}", u.net, u.pairs().join("  ;  "));
        }
        if !report.dangling.is_empty() {
            println!("  [dangling] {} track ends stop in mid-air:", report.dangling.len());
            for (x, y, n) in report.dangling.iter().take(12) {
                let name = b.nets.get(*n).cloned().unwrap_or_default();
                println!("      at ({:.2}, {:.2}) net {}", x, y, name);
            }
            if report.dangling.len() > 12 {
                println!("      ... and {} more", report.dangling.len() - 12);
            }
        }
        if report.is_clean() {
            println!("RESULT: CONNECTED ({} nets, 0 open)", report.checked);
        } else {
            println!("RESULT: OPEN ({} nets, {} not connected)", report.checked, report.unrouted.len());
        }
    }
    if report.is_clean() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn cmd_3d(args: &[String]) -> ExitCode {
    let Some(path) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("3d: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let out = match arg_value(args, "-o") {
        Some(p) => p,
        None => {
            eprintln!("3d: missing -o <out.svg>");
            return ExitCode::from(2);
        }
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("3d: cannot read {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    };
    let b = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("3d: parse failed: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let scale = arg_value(args, "--scale").and_then(|s| s.parse::<f64>().ok()).unwrap_or(4.0);
    match fs::write(&out, three_d::to_svg(&b, scale)) {
        Ok(()) => {
            println!("wrote {}", out);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("3d: cannot write {}: {}", out, e);
            ExitCode::FAILURE
        }
    }
}

fn cmd_panel(args: &[String]) -> ExitCode {
    let Some(path) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("panel: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let out = match arg_value(args, "-o") {
        Some(p) => p,
        None => {
            eprintln!("panel: missing -o <out.kicad_pcb>");
            return ExitCode::from(2);
        }
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("panel: cannot read {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    };
    let b = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("panel: parse failed: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let cols = arg_value(args, "--cols").and_then(|s| s.parse::<usize>().ok()).unwrap_or(2).max(1);
    let rows = arg_value(args, "--rows").and_then(|s| s.parse::<usize>().ok()).unwrap_or(2).max(1);
    let gap = arg_value(args, "--gap").and_then(|s| s.parse::<f64>().ok()).unwrap_or(2.0);
    let rail = arg_value(args, "--rail").and_then(|s| s.parse::<f64>().ok()).unwrap_or(5.0);

    let panel = panel::build(&b, cols, rows, gap, rail);
    let extra = panel::inner_outlines(&b, cols, rows, gap, rail);
    let text = panel::splice_outline(board::to_kicad_pcb(&panel), &extra);
    match fs::write(&out, text) {
        Ok(()) => {
            println!(
                "panel  {}x{} of {} x {} mm  ->  {:.1} x {:.1} mm  gap {} rail {}",
                cols, rows, b.board.width, b.board.height, panel.board.width, panel.board.height, gap, rail
            );
            println!("wrote {}", out);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("panel: cannot write {}: {}", out, e);
            ExitCode::FAILURE
        }
    }
}

fn cmd_stackup(args: &[String]) -> ExitCode {
    let Some(path) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("stackup: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("stackup: cannot read {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    };
    let b = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("stackup: parse failed: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let layers = arg_value(args, "--layers")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(b.board.layers as usize);
    let copper = b.board.thickness.min(1.6) * 0.0 + 0.035;
    let stack = if layers >= 4 {
        stackup::Stack::four_layer(b.board.thickness, copper)
    } else {
        stackup::Stack::two_layer(b.board.thickness, copper)
    };
    // the widths actually on the board, so the report is about this design
    let mut widths: Vec<f64> = b.tracks.iter().map(|t| t.width).collect();
    widths.sort_by(|a, c| a.partial_cmp(c).unwrap_or(std::cmp::Ordering::Equal));
    widths.dedup_by(|a, c| (*a - *c).abs() < 0.005);
    if widths.is_empty() {
        widths = vec![0.2];
    }
    println!("{}", stackup::report(&widths, &stack, copper));
    ExitCode::SUCCESS
}

fn cmd_routability(args: &[String]) -> ExitCode {
    let Some(path) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("routability: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("routability: cannot read {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    };
    let b = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("routability: parse failed: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let escape = arg_value(args, "--escape").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.9);
    let clearance = arg_value(args, "--clearance").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.15);
    let width = arg_value(args, "--width").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.2);
    let r = routability::run(&b, escape, clearance, width);
    if has_flag(args, "--json") {
        let j = serde_json::json!({
            "ok": r.is_clean(),
            "pads": r.pads,
            "blocked": r.blocked.iter().map(|x| serde_json::json!({
                "pad": x.label, "net": x.net, "nearest": x.nearest, "gap": x.gap,
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&j).unwrap());
    } else {
        println!("routability  {} pads, escape {:.1} mm, lane {:.2} mm", r.pads, escape, clearance + width / 2.0);
        for x in &r.blocked {
            println!("  [walled] {:<10} {:<10} nearest {} {:.2} mm", x.label, x.net, x.nearest, x.gap);
        }
        if r.is_clean() {
            println!("RESULT: ROUTABLE (every pad has at least one side with a lane)");
        } else {
            println!("RESULT: WALLED ({} of {} pads have no way out)", r.blocked.len(), r.pads);
        }
    }
    if r.is_clean() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn cmd_inspect(args: &[String]) -> ExitCode {
    let Some(path) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("inspect: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("inspect: cannot read {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    };
    let b = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("inspect: parse failed: {}", e);
            return ExitCode::FAILURE;
        }
    };
    if has_flag(args, "--json") {
        let j = serde_json::json!({
            "board": {
                "width": b.board.width,
                "height": b.board.height,
                "thickness": b.board.thickness,
            },
            "parts": b.footprints.len(),
            "pads": b.pad_count(),
            "nets": b.nets.len().saturating_sub(1),
            "footprints": b.footprints.iter().map(|f| serde_json::json!({
                "ref": f.reference,
                "value": f.value,
                "lib": f.lib_name,
                "at": [f.x, f.y, f.rot],
                "pads": f.pads.len(),
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&j).unwrap());
    } else {
        println!(
            "board {} x {} mm, {} mm thick",
            b.board.width, b.board.height, b.board.thickness
        );
        println!("{} parts, {} pads, {} nets", b.footprints.len(), b.pad_count(), b.nets.len().saturating_sub(1));
        for f in &b.footprints {
            println!(
                "  {:<6} {:<12} {:<28} at ({}, {}) rot {}",
                f.reference, f.value, f.lib_name, f.x, f.y, f.rot
            );
        }
    }
    ExitCode::SUCCESS
}

fn cmd_parse(args: &[String]) -> ExitCode {
    let Some(path) = args.get(1) else {
        eprintln!("parse: missing <file>");
        return ExitCode::from(2);
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("parse: cannot read {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    };
    match sexpr::parse(&src) {
        Ok(ast) => {
            println!(
                "OK  {} bytes  top-level: {}  children: {}",
                src.len(),
                ast.head().unwrap_or("<none>"),
                ast.as_list().map(|l| l.len()).unwrap_or(0)
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("parse: {}", e);
            ExitCode::FAILURE
        }
    }
}
fn cmd_svg(args: &[String]) -> ExitCode {
    let Some(path) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("svg: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let Some(out) = arg_value(args, "-o") else {
        eprintln!("svg: missing -o <out.svg>");
        return ExitCode::from(2);
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("svg: cannot read {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    };
    let b = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("svg: parse failed: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let scale = arg_value(args, "--scale").and_then(|s| s.parse::<f64>().ok()).unwrap_or(10.0);
    let layer = match arg_value(args, "--layer").as_deref() {
        Some("B") | Some("b") | Some("back") => Some(3),
        Some("F") | Some("f") | Some("front") => Some(0),
        Some("In1") | Some("in1") => Some(1),
        Some("In2") | Some("in2") => Some(2),
        _ => None,
    };
    if let Err(e) = write_out(&out, viz::to_svg_layer(&b, scale, layer)) {
        eprintln!("svg: cannot write {}: {}", out, e);
        return ExitCode::FAILURE;
    }
    println!("wrote {}", out);
    ExitCode::SUCCESS
}

fn cmd_lib(args: &[String]) -> ExitCode {
    // Several netlists are allowed: the library holds the union, which is what
    // a verify run needs when its cases use different footprints.
    let out_at = args.iter().position(|a| a == "-o").map(|p| p + 1);
    let inputs: Vec<&String> = args
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(i, a)| !a.starts_with('-') && Some(*i) != out_at)
        .map(|(_, a)| a)
        .collect();
    if inputs.is_empty() {
        eprintln!("lib: missing <netlist.nl>");
        return ExitCode::from(2);
    }
    let Some(dir) = arg_value(args, "-o") else {
        eprintln!("lib: missing -o <dir>");
        return ExitCode::from(2);
    };
    let mut specs: Vec<&footprint::FootprintSpec> = Vec::new();
    let mut netlists = Vec::new();
    for input in &inputs {
        let src = match fs::read_to_string(input) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("lib: cannot read {}: {}", input, e);
                return ExitCode::FAILURE;
            }
        };
        match model::parse_netlist(&src) {
            Ok(n) => netlists.push(n),
            Err(e) => {
                eprintln!("lib: netlist error: {}", e);
                return ExitCode::FAILURE;
            }
        }
    }
    for nl in &netlists {
        specs.extend(nl.parts.iter().map(|p| &p.spec));
    }
    let pretty = format!("{}/pcbk.pretty", dir);
    if let Err(e) = fs::create_dir_all(&pretty) {
        eprintln!("lib: cannot create {}: {}", pretty, e);
        return ExitCode::FAILURE;
    }
    let files = lib_export::collect(&specs);
    for (name, text) in &files {
        let path = format!("{}/{}.kicad_mod", pretty, name);
        if let Err(e) = write_out(&path, text) {
            eprintln!("lib: cannot write {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    }
    let table = lib_export::fp_lib_table("pcbk", "pcbk.pretty");
    let table_path = format!("{}/fp-lib-table", dir);
    if let Err(e) = write_out(&table_path, &table) {
        eprintln!("lib: cannot write {}: {}", table_path, e);
        return ExitCode::FAILURE;
    }
    println!("wrote {} footprints to {}", files.len(), pretty);
    println!("wrote {}", table_path);
    if args.iter().any(|a| a == "--install") {
        match install_global_lib_table(&pretty, "fp-lib-table", "fp_lib_table", "pcbk generated footprints") {
            Ok(path) => println!("lib: registered in {}", path),
            Err(e) => {
                eprintln!("lib: --install failed: {}", e);
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

fn cmd_gerber(args: &[String]) -> ExitCode {
    let Some(path) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("gerber: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let Some(dir) = arg_value(args, "-o") else {
        eprintln!("gerber: missing -o <dir>");
        return ExitCode::from(2);
    };
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("gerber: cannot read {}: {}", path, e);
            return ExitCode::FAILURE;
        }
    };
    let b = match board::parse_board(&src) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("gerber: parse failed: {}", e);
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = fs::create_dir_all(&dir) {
        eprintln!("gerber: cannot create {}: {}", dir, e);
        return ExitCode::FAILURE;
    }
    let stem = std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("board");

    let mut opts = gerber::Opts::default();
    if let Some(v) = arg_value(args, "--mask-expand").and_then(|s| s.parse::<f64>().ok()) {
        opts.mask_expand = v;
    }
    let mut layers = vec![
        gerber::Layer::FCu,
        gerber::Layer::BCu,
        gerber::Layer::FMask,
        gerber::Layer::BMask,
        gerber::Layer::FPaste,
        gerber::Layer::Silk,
        gerber::Layer::Edge,
    ];
    if b.board.layers >= 4 {
        // Four-layer boards also need the two inner copper films, inserted
        // between top and bottom so the set reads in stack order.
        layers.insert(1, gerber::Layer::In1Cu);
        layers.insert(2, gerber::Layer::In2Cu);
    }
    let n_layers = layers.len();
    let mut total = 0usize;
    for l in layers {
        let text = gerber::layer_file_with(&b, l, &opts);
        let out = format!("{}/{}-{}", dir, stem, l.file_suffix());
        if let Err(e) = write_out(&out, &text) {
            eprintln!("gerber: cannot write {}: {}", out, e);
            return ExitCode::FAILURE;
        }
        total += text.len();
    }
    let drl = gerber::drill(&b);
    let out = format!("{}/{}.drl", dir, stem);
    if let Err(e) = write_out(&out, &drl) {
        eprintln!("gerber: cannot write {}: {}", out, e);
        return ExitCode::FAILURE;
    }
    total += drl.len();
    println!(
        "exported {} gerber layers + drill to {}  ({} bytes)",
        n_layers, dir, total
    );
    ExitCode::SUCCESS
}

fn load_board(path: &str) -> Result<board::PlacedBoard, String> {
    let src = fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    board::parse_board(&src).map_err(|e| format!("parse failed: {e}"))
}

fn cmd_bom(args: &[String]) -> ExitCode {
    let Some(input) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("bom: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let Some(out) = arg_value(args, "-o") else {
        eprintln!("bom: missing -o <bom.csv>");
        return ExitCode::from(2);
    };
    let b = match load_board(input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("bom: {e}");
            return ExitCode::FAILURE;
        }
    };
    let csv = manufacturing::bom_csv(&b);
    if let Err(e) = write_out(&out, &csv) {
        eprintln!("bom: cannot write {}: {}", out, e);
        return ExitCode::FAILURE;
    }
    println!("bom: {} lines -> {}", csv.lines().count() - 1, out);
    ExitCode::SUCCESS
}

fn cmd_pos(args: &[String]) -> ExitCode {
    let Some(input) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("pos: missing <file.kicad_pcb>");
        return ExitCode::from(2);
    };
    let Some(out) = arg_value(args, "-o") else {
        eprintln!("pos: missing -o <positions.csv>");
        return ExitCode::from(2);
    };
    let b = match load_board(input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("pos: {e}");
            return ExitCode::FAILURE;
        }
    };
    let csv = manufacturing::position_csv(&b);
    if let Err(e) = write_out(&out, &csv) {
        eprintln!("pos: cannot write {}: {}", out, e);
        return ExitCode::FAILURE;
    }
    println!("pos: {} placements -> {}", csv.lines().count() - 1, out);
    ExitCode::SUCCESS
}

fn cmd_symlib(args: &[String]) -> ExitCode {
    // the netlist argument is optional: the library is the full symbol set, so
    // installing it does not depend on any one design
    let input = args.get(1).filter(|a| !a.starts_with('-')).cloned();
    let Some(dir) = arg_value(args, "-o") else {
        eprintln!("symlib: missing -o <dir>");
        return ExitCode::from(2);
    };
    let mut designed: Option<model::Netlist> = None;
    if let Some(input) = &input {
        let src = match fs::read_to_string(input) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("symlib: cannot read {}: {}", input, e);
                return ExitCode::FAILURE;
            }
        };
        match model::parse_netlist(&src) {
            Ok(nl) => designed = Some(nl),
            Err(e) => {
                eprintln!("symlib: netlist error: {}", e);
                return ExitCode::FAILURE;
            }
        }
    }
    if let Err(e) = fs::create_dir_all(&dir) {
        eprintln!("symlib: cannot create {}: {}", dir, e);
        return ExitCode::FAILURE;
    }
    let lib = format!("{}/pcbk.kicad_sym", dir);
    // A netlist argument means "this design's library": same symbols, same pin
    // names, so ERC sees no drift. Without one, emit the generic set.
    let text = match &designed {
        Some(nl) => schematic::to_kicad_sym_for(nl),
        None => schematic::to_kicad_sym_full(),
    };
    if let Err(e) = write_out(&lib, &text) {
        eprintln!("symlib: cannot write {}: {}", lib, e);
        return ExitCode::FAILURE;
    }
    let table = schematic::sym_lib_table("${KIPRJMOD}/pcbk.kicad_sym");
    if let Err(e) = write_out(format!("{}/sym-lib-table", dir), &table) {
        eprintln!("symlib: cannot write sym-lib-table: {}", e);
        return ExitCode::FAILURE;
    }
    if args.iter().any(|a| a == "--install") {
        match install_global_sym_table(&lib) {
            Ok(path) => println!("symlib: registered in {}", path),
            Err(e) => {
                eprintln!("symlib: --install failed: {}", e);
                return ExitCode::FAILURE;
            }
        }
    }
    let count = text.matches("\n    (symbol \"").count();
    println!("symlib: {} symbols -> {}/pcbk.kicad_sym  ({} bytes)", count, dir, text.len());
    ExitCode::SUCCESS
}

/// Point KiCad's *global* symbol table at a generated library.
///
/// A project-level `sym-lib-table` is only read when the schematic sits next to
/// a `.kicad_pro`, and `kicad-cli` never reads it at all — same trap as the
/// footprint side, so the fix is the same: edit the user-global table.
fn install_global_sym_table(lib_abs: &str) -> Result<String, String> {
    install_global_lib_table(lib_abs, "sym-lib-table", "sym_lib_table", "pcbk generated symbols")
}

/// Register a library in KiCad's user-global table.
///
/// `file_name` is `sym-lib-table` or `fp-lib-table`; the two files differ only
/// in the root tag and the description text.
fn install_global_lib_table(
    lib_abs: &str,
    file_name: &str,
    root_tag: &str,
    descr: &str,
) -> Result<String, String> {
    // KiCad resolves a relative uri against its own cwd, not ours: always
    // record an absolute path or the library silently fails to load.
    let lib_abs = fs::canonicalize(lib_abs)
        .map_err(|e| format!("{}: {}", lib_abs, e))?
        .to_string_lossy()
        .to_string();
    let lib_abs = lib_abs.as_str();
    let home = std::env::var("HOME").map_err(|_| "HOME is not set".to_string())?;
    let root = std::path::PathBuf::from(&home).join(".config/kicad");
    // newest versioned config dir that KiCad actually created
    let mut versions: Vec<_> = fs::read_dir(&root)
        .map_err(|e| format!("{}: {}", root.display(), e))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    let dir = versions
        .pop()
        .ok_or_else(|| format!("no KiCad config directory under {}", root.display()))?;
    let path = dir.join(file_name);
    let entry = format!(
        "  (lib (name \"pcbk\")(type \"KiCad\")(uri \"{}\")(options \"\")(descr \"{}\"))\n",
        lib_abs, descr
    );
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let body = if existing.trim().is_empty() {
        format!("({root_tag}\n{entry})\n")
    } else if existing.contains("(name \"pcbk\")") {
        // replace our own stale line, keep everything else
        let mut out = String::new();
        for line in existing.lines() {
            if line.contains("(name \"pcbk\")") {
                out.push_str(&entry);
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
        out
    } else if let Some(pos) = existing.rfind(')') {
        format!("{}{}{}", &existing[..pos], entry, &existing[pos..])
    } else {
        format!("({root_tag}\n{entry})\n")
    };
    write_out(&path, body).map_err(|e| format!("{}: {}", path.display(), e))?;
    Ok(path.display().to_string())
}

fn cmd_sch(args: &[String]) -> ExitCode {
    let Some(input) = args.get(1).filter(|a| !a.starts_with('-')) else {
        eprintln!("sch: missing <netlist.nl>");
        return ExitCode::from(2);
    };
    let Some(out) = arg_value(args, "-o") else {
        eprintln!("sch: missing -o <out.kicad_sch>");
        return ExitCode::from(2);
    };
    let src = match fs::read_to_string(input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("sch: cannot read {}: {}", input, e);
            return ExitCode::FAILURE;
        }
    };
    let nl = match model::parse_netlist(&src) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("sch: netlist error: {}", e);
            return ExitCode::FAILURE;
        }
    };
    // `--pages N` turns the drawing into a hierarchy: N parts per page, each
    // page its own file, the file given by -o becomes the top sheet.
    // `--pages auto` (or 0) fills each sheet until it overflows; a number means
    // a fixed count per page
    let pages: Option<usize> = match arg_value(args, "--pages") {
        None => None,
        Some(v) if v.eq_ignore_ascii_case("auto") => Some(0),
        Some(v) => match v.parse::<usize>() {
            Ok(n) => Some(n),
            Err(_) => {
                // Silently falling back to `auto` turned a typo into "why is my
                // sheet not split the way I asked".
                eprintln!(
                    "sch: --pages expects `auto` or a parts-per-page number, got `{}`",
                    v
                );
                return ExitCode::FAILURE;
            }
        },
    };
    if let Some(n) = pages {
        let stem = std::path::Path::new(&out)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "sheet".into());
        let dir = std::path::Path::new(&out).parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let h = schematic::to_hierarchy(&nl, n, &stem);
        if let Err(e) = write_out(&out, &h.top) {
            eprintln!("sch: cannot write {}: {}", out, e);
            return ExitCode::FAILURE;
        }
        for (i, page) in h.pages.iter().enumerate() {
            let p = dir.join(format!("{stem}_p{}.kicad_sch", i + 1));
            if let Err(e) = write_out(&p, page) {
                eprintln!("sch: cannot write {}: {}", p.display(), e);
                return ExitCode::FAILURE;
            }
        }
        println!(
            "sch: {} parts / {} nets -> {} {} under {}",
            nl.parts.len(),
            nl.nets.len(),
            h.pages.len(),
            if h.pages.len() == 1 { "page" } else { "pages" },
            out
        );
        return ExitCode::SUCCESS;
    }
    let text = schematic::to_kicad_sch(&nl);
    if let Err(e) = write_out(&out, &text) {
        eprintln!("sch: cannot write {}: {}", out, e);
        return ExitCode::FAILURE;
    }
    println!(
        "sch: {} parts / {} nets -> {}  ({} bytes)",
        nl.parts.len(),
        nl.nets.len(),
        out,
        text.len()
    );
    ExitCode::SUCCESS
}
