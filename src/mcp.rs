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
                    "output_path": { "type": "string", "description": "Where to write the .kicad_pcb file." }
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
            "description": "Export manufacturing outputs (gerber, drill, bom, position). Status: only `kicad_pcb` is implemented today; gerber/drill return NOT_IMPLEMENTED rather than a fake success.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to a .kicad_pcb file." },
                    "format": { "type": "string", "enum": ["kicad_pcb", "gerber", "drill", "bom", "position"] }
                },
                "required": ["path", "format"]
            }
        }
    ])
}

pub fn tools_json() -> String {
    serde_json::to_string_pretty(&tools()).unwrap()
}