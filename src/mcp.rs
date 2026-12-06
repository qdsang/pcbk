//! L4: MCP tool surface.
//!
//! Design constraint borrowed from the Forma playbook: keep the schema small
//! enough that an agent pays well under 1k tokens to learn the whole toolset.
//! Four verbs cover the loop: build -> check -> read back -> export.

use serde_json::{json, Value};

pub fn tools() -> Value {
    json!([
        {
            "name": "pcb_build",
            "description": "Compile a declarative netlist into a KiCad .kicad_pcb board file. Deterministic: identical netlist produces byte-identical output.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "netlist": {
                        "type": "string",
                        "description": "Netlist text. Lines: `board <w> <h> [thickness]`, `part <ref> <value> <footprint> [@ x y [rot]]`, `net <name> <ref>.<pin> ...`. Footprints: 0402/0603/0805/1206, soic:<pins>:p<pitch>:w<span>:l<leadw>, qfp:<pins>:p<pitch>:w<leadw>:bx<bodyx>:by<bodyy>, hdr:<rows>x<cols>."
                    },
                    "output_path": { "type": "string", "description": "Where to write the .kicad_pcb file." },
                    "schematic_path": { "type": "string", "description": "Optional. Also write a .kicad_sch schematic for human review; KiCad opens it and its exported netlist matches this input." }
                },
                "required": ["netlist", "output_path"]
            }
        },
        {
            "name": "pcb_drc",
            "description": "Run geometric design-rule checks on a .kicad_pcb file: copper clearance, board-edge clearance, pad outside outline, annular ring, minimum drill. Returns structured violations. Does NOT verify electrical correctness.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to a .kicad_pcb file." },
                    "clearance": { "type": "number", "description": "Minimum copper clearance in mm. Default 0.15." }
                },
                "required": ["path"]
            }
        },
        {
            "name": "pcb_inspect",
            "description": "Read a .kicad_pcb file and return its structure: board size, parts, pads per part, nets. Use to verify a build or to understand a board you did not generate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to a .kicad_pcb file." }
                },
                "required": ["path"]
            }
        },
        {
            "name": "pcb_export",
            "description": "Export manufacturing outputs. `gerber` writes 7 layers plus drill; `drill` writes only the Excellon file; `bom` and `position` write assembly CSV. The position file matches `kicad-cli pcb export pos` byte for byte.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to a .kicad_pcb file." },
                    "format": { "type": "string", "enum": ["kicad_pcb", "gerber", "drill", "bom", "position"], "description": "gerber = 7 layers + drill; bom/position = assembly CSV." },
                    "output_dir": { "type": "string", "description": "Directory for the output files. Defaults to the board's directory." }
                },
                "required": ["path", "format"]
            }
        }
    ])
}

pub fn tools_json() -> String {
    serde_json::to_string_pretty(&tools()).unwrap()
}
// ---------------------------------------------------------------------------
// stdio server
//
// The schema above is what an agent reads; this is what actually answers. It
// speaks JSON-RPC 2.0 over stdin/stdout, one JSON object per line, which is the
// MCP stdio transport in its simplest form.
// ---------------------------------------------------------------------------

use crate::{board, drc, gerber, model};
use std::io::{self, BufRead, Write};

const PROTOCOL: &str = "2024-11-05";

pub fn serve() -> i32 {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(&line) else {
            // parse error per JSON-RPC; keep serving, one bad line is not fatal
            let _ = writeln!(
                stdout,
                "{}",
                json!({"jsonrpc":"2.0","id":Value::Null,"error":{"code":-32700,"message":"parse error"}})
            );
            let _ = stdout.flush();
            continue;
        };
        if let Some(resp) = handle(&req) {
            let _ = writeln!(stdout, "{}", resp);
            let _ = stdout.flush();
        }
    }
    0
}

fn handle(req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    // notifications carry no id and get no reply
    let is_notification = id.is_none();

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "pcbk", "version": env!("CARGO_PKG_VERSION") }
        })),
        "notifications/initialized" | "initialized" => return None,
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => {
            let name = req.pointer("/params/name").and_then(|v| v.as_str()).unwrap_or("");
            let args = req.pointer("/params/arguments").cloned().unwrap_or(json!({}));
            Ok(call_tool(name, &args))
        }
        other => Err((-32601, format!("method not found: {other}"))),
    };

    if is_notification {
        return None;
    }
    Some(match result {
        Ok(r) => json!({"jsonrpc":"2.0","id":id.unwrap_or(Value::Null),"result":r}),
        Err((code, msg)) => json!({
            "jsonrpc":"2.0","id":id.unwrap_or(Value::Null),
            "error":{"code":code,"message":msg}
        }),
    })
}

fn text_result(text: String, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

fn call_tool(name: &str, args: &Value) -> Value {
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    match name {
        "pcb_build" => {
            let (src, out) = (s("netlist"), s("output_path"));
            if src.is_empty() || out.is_empty() {
                return text_result("pcb_build needs `netlist` and `output_path`".into(), true);
            }
            let nl = match model::parse_netlist(&src) {
                Ok(n) => n,
                Err(e) => return text_result(format!("netlist error: {e}"), true),
            };
            let placed = board::from_netlist(&nl);
            let text = board::to_kicad_pcb(&placed);
            if let Err(e) = std::fs::write(&out, &text) {
                return text_result(format!("cannot write {out}: {e}"), true);
            }
            let mut sch_path: Option<String> = None;
            if let Some(p) = args.get("schematic_path").and_then(|v| v.as_str()) {
                if !p.is_empty() {
                    let sch = crate::schematic::to_kicad_sch(&nl);
                    if let Err(e) = std::fs::write(p, sch) {
                        return text_result(format!("cannot write {p}: {e}"), true);
                    }
                    sch_path = Some(p.to_string());
                }
            }
            let report = drc::run(&placed, &drc::Rules::default());
            let body = json!({
                "path": out,
                "bytes": text.len(),
                "parts": placed.footprints.len(),
                "pads": placed.pad_count(),
                "nets": placed.nets.len().saturating_sub(1),
                "drc_errors": report.errors(),
                "ok": report.ok(),
                "schematic": sch_path,
            });
            text_result(serde_json::to_string_pretty(&body).unwrap(), false)
        }
        "pcb_drc" => {
            let path = s("path");
            let src = match std::fs::read_to_string(&path) {
                Ok(v) => v,
                Err(e) => return text_result(format!("cannot read {path}: {e}"), true),
            };
            let b = match board::parse_board(&src) {
                Ok(b) => b,
                Err(e) => return text_result(format!("parse failed: {e}"), true),
            };
            let mut rules = drc::Rules::default();
            if let Some(c) = args.get("clearance").and_then(|v| v.as_f64()) {
                rules.clearance = c;
            }
            let report = drc::run(&b, &rules);
            let body = json!({
                "errors": report.errors(),
                "warnings": report.warnings(),
                "violations": report.violations.iter().map(|v| json!({
                    "rule": v.rule, "severity": v.severity.as_str(),
                    "at": v.where_, "measured": v.measured, "required": v.required,
                })).collect::<Vec<_>>(),
            });
            text_result(serde_json::to_string_pretty(&body).unwrap(), false)
        }
        "pcb_inspect" => {
            let path = s("path");
            let src = match std::fs::read_to_string(&path) {
                Ok(v) => v,
                Err(e) => return text_result(format!("cannot read {path}: {e}"), true),
            };
            let b = match board::parse_board(&src) {
                Ok(b) => b,
                Err(e) => return text_result(format!("parse failed: {e}"), true),
            };
            let body = json!({
                "board": {"width": b.board.width, "height": b.board.height,
                          "thickness": b.board.thickness, "corner_r": b.board.corner_r},
                "parts": b.footprints.len(),
                "pads": b.pad_count(),
                "nets": b.nets.len().saturating_sub(1),
                "footprints": b.footprints.iter().map(|f| json!({
                    "ref": f.reference, "value": f.value, "lib": f.lib_name,
                    "at": [f.x, f.y, f.rot], "pads": f.pads.len(),
                })).collect::<Vec<_>>(),
            });
            text_result(serde_json::to_string_pretty(&body).unwrap(), false)
        }
        "pcb_export" => {
            let (path, fmt) = (s("path"), s("format"));
            let src = match std::fs::read_to_string(&path) {
                Ok(v) => v,
                Err(e) => return text_result(format!("cannot read {path}: {e}"), true),
            };
            let b = match board::parse_board(&src) {
                Ok(b) => b,
                Err(e) => return text_result(format!("parse failed: {e}"), true),
            };
            let dir = args
                .get("output_dir")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    std::path::Path::new(&path)
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|| ".".into())
                });
            let stem = std::path::Path::new(&path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "board".into());

            match fmt.as_str() {
                "kicad_pcb" => text_result(
                    serde_json::to_string_pretty(&json!({
                        "path": path, "format": "kicad_pcb", "note": "already in this format"
                    })).unwrap(),
                    false,
                ),
                "gerber" | "drill" => {
                    if let Err(e) = std::fs::create_dir_all(&dir) {
                        return text_result(format!("cannot create {dir}: {e}"), true);
                    }
                    let opts = gerber::Opts::default();
                    let mut files = Vec::new();
                    if fmt == "gerber" {
                        for l in [
                            gerber::Layer::FCu, gerber::Layer::BCu, gerber::Layer::FMask,
                            gerber::Layer::BMask, gerber::Layer::FPaste, gerber::Layer::Silk,
                            gerber::Layer::Edge,
                        ] {
                            let f = format!("{dir}/{stem}-{}", l.file_suffix());
                            let body = gerber::layer_file_with(&b, l, &opts);
                            if let Err(e) = std::fs::write(&f, body) {
                                return text_result(format!("cannot write {f}: {e}"), true);
                            }
                            files.push(f);
                        }
                    }
                    let drl = format!("{dir}/{stem}.drl");
                    if let Err(e) = std::fs::write(&drl, gerber::drill(&b)) {
                        return text_result(format!("cannot write {drl}: {e}"), true);
                    }
                    files.push(drl);
                    text_result(
                        serde_json::to_string_pretty(&json!({
                            "format": fmt, "dir": dir, "files": files,
                            "mask_expand": opts.mask_expand,
                        })).unwrap(),
                        false,
                    )
                }
                "bom" | "position" => {
                    if let Err(e) = std::fs::create_dir_all(&dir) {
                        return text_result(format!("cannot create {dir}: {e}"), true);
                    }
                    let (name, body) = if fmt == "bom" {
                        (format!("{dir}/{stem}-bom.csv"), crate::manufacturing::bom_csv(&b))
                    } else {
                        (format!("{dir}/{stem}-pos.csv"), crate::manufacturing::position_csv(&b))
                    };
                    if let Err(e) = std::fs::write(&name, &body) {
                        return text_result(format!("cannot write {name}: {e}"), true);
                    }
                    text_result(
                        serde_json::to_string_pretty(&json!({
                            "format": fmt, "file": name, "rows": body.lines().count() - 1,
                        })).unwrap(),
                        false,
                    )
                }
                other => text_result(
                    format!("format `{other}` is not implemented; gerber, drill, bom, position and kicad_pcb are"),
                    true,
                ),
            }
        }
        other => text_result(format!("unknown tool: {other}"), true),
    }
}
