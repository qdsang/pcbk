//! L1: netlist model + deterministic placement.
//!
//! The input format is intentionally tiny — a few lines an LLM can emit
//! reliably, and a human can diff:
//!
//! ```text
//! board 80 60
//! part U1 STM32G071 soic:8:p1.27:w5.4:l0.5
//! part R1 10k 0402
//! part R1 10k 0402 @ 12 8 90      # explicit x y rot(deg)
//! net GND U1.4 R1.2 C1.2
//! ```

use crate::footprint::{parse_spec, FootprintSpec, Layer, Pad, PadShape};

/// Upper bound on board size, in mm. The pour fills a 0.2 mm grid, so area
/// turns directly into memory: 1200 mm square is ~3.6e7 cells per layer. Past
/// that, a typo in the netlist looks like a hang or an out-of-memory kill
/// rather than an error.
pub const MAX_BOARD_MM: f64 = 1200.0;

#[derive(Debug, Clone)]
pub struct BoardSpec {
    pub width: f64,
    pub height: f64,
    pub thickness: f64,
    pub corner_r: f64,
    /// Copper layers: 2 or 4. Four layers route on the inner pair as well.
    pub layers: u8,
    /// Finished via outer diameter / drill, mm. Boards that need a smaller
    /// annulus (0.45/0.25 on a 0.4 mm-pitch QFN) say so in the netlist.
    pub via_size: f64,
    pub via_drill: f64,
    /// Inner planes: `(layer, net)` with layer 1 = In1, 2 = In2. Empty means
    /// the default four-layer split: In1 pours GND, In2 routes signals.
    pub planes: Vec<(u8, String)>,
}

impl Default for BoardSpec {
    fn default() -> Self {
        BoardSpec {
            width: 80.0, height: 60.0, thickness: 1.6, corner_r: 0.0, layers: 2,
            via_size: 0.6, via_drill: 0.3, planes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Part {
    pub reference: String,
    pub value: String,
    pub spec: FootprintSpec,
    pub x: f64,
    pub y: f64,
    pub rot: f64,
    pub layer: Layer,
    pub placed: bool,
}

#[derive(Debug, Clone)]
pub struct Net {
    pub name: String,
    /// (reference, pin number)
    pub pins: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct TitleBlock {
    pub title: String,
    pub date: String,
    pub rev: String,
    pub company: String,
}

#[derive(Debug, Clone)]
/// A non-plated hole: mounting pillar, alignment pin, strain relief.
/// Kept out of `parts` on purpose — it has no reference, no value, and must
/// never show up in a BOM or a pick-and-place file.
pub struct Hole {
    pub x: f64,
    pub y: f64,
    pub d: f64,
}

/// A rectangular patch of the board that a named group of parts must stay
/// inside — a "fence region" in the placement literature, a "room" in Altium.
///
/// Wirelength cannot express this. A buck converter and its inductor belong
/// together away from the USB PHY, a radio section belongs behind its shield
/// can, and an antenna keep-out is a rule about where parts may *not* go. None
/// of those is a shorter net; they are statements about geography. Left to a
/// wirelength objective the optimiser trades them away for a millimetre, which
/// is why an auto-placed board reads as foreign to anyone who designs them.
#[derive(Debug, Clone)]
pub struct Region {
    pub name: String,
    /// Board coordinates in mm, Y down, like `part @ x y`.
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

#[derive(Debug, Clone)]
pub struct Netlist {
    pub board: BoardSpec,
    pub parts: Vec<Part>,
    pub nets: Vec<Net>,
    /// `region <name> <x0> <y0> <x1> <y1>` — a fenced rectangle.
    pub regions: Vec<Region>,
    /// `group <name> <ref>...` — parts that must live in the region of that
    /// name. A part belongs to at most one group.
    pub groups: Vec<(String, Vec<String>)>,
    /// `pour <net> [top|bottom|both]` — one ground pour, optional.
    pub pour: Option<PourRequest>,
    /// `pin <ref>.<n> <name>` — optional pin names, schematic only.
    pub pin_names: std::collections::BTreeMap<(String, String), String>,
    pub title: TitleBlock,
    /// `hole <x> <y> <d>` — NPTH, one entry per hole.
    pub holes: Vec<Hole>,
    /// `swap <ref> <pin>...` — pins of one footprint whose nets may be
    /// reassigned among them. Two connectors wired in opposite pin order force
    /// every trace to cross once; this is what lets the board untangle that.
    pub swap: Vec<(String, Vec<usize>)>,
}

/// Raw pour request, resolved to a net index later (the net table is only
/// complete once every `net` line has been read).
#[derive(Debug, Clone, PartialEq)]
pub struct PourRequest {
    pub net: String,
    pub top: bool,
    pub bottom: bool,
}

impl Netlist {
#[allow(dead_code)]
    pub fn part(&self, reference: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.reference == reference)
    }

    /// Resolve a pin's net name. Empty string means unconnected (KiCad net 0).
    pub fn net_of(&self, reference: &str, pin: &str) -> Option<&str> {
        self.nets
            .iter()
            .find(|n| n.pins.iter().any(|(r, p)| r == reference && p == pin))
            .map(|n| n.name.as_str())
    }

    pub fn stats(&self) -> Stats {
        let pad_count: usize = self.parts.iter().map(|p| p.spec.pads().len()).sum();
        Stats {
            parts: self.parts.len(),
            nets: self.nets.len(),
            pads: pad_count,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Stats {
    pub parts: usize,
    pub nets: usize,
    pub pads: usize,
}

pub fn parse_netlist(src: &str) -> Result<Netlist, String> {
    let mut board = BoardSpec::default();
    let mut parts: Vec<Part> = Vec::new();
    let mut nets: Vec<Net> = Vec::new();
    let mut pour: Option<PourRequest> = None;
    let mut pin_names: std::collections::BTreeMap<(String, String), String> =
        std::collections::BTreeMap::new();
    let mut title = TitleBlock::default();
    let mut holes: Vec<Hole> = Vec::new();
    let mut swap: Vec<(String, Vec<usize>)> = Vec::new();
    let mut regions: Vec<Region> = Vec::new();
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    // `fp <name> ...` builds a footprint pad by pad, for parts no parametric
    // generator can express (module land patterns, card-edge fingers, ...).
    let mut fpd: std::collections::HashMap<String, Vec<Pad>> =
        std::collections::HashMap::new();
    // (ref, pin) -> net name, to catch a pad claimed by two nets
    let mut pin_owner: std::collections::HashMap<(String, String), String> =
        std::collections::HashMap::new();

    for (lineno, raw) in src.lines().enumerate() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        let toks: Vec<&str> = line.split_whitespace().collect();
        let err = |m: &str| format!("line {}: {}", lineno + 1, m);
        match toks[0] {
            "board" => {
                if toks.len() < 3 {
                    return Err(err("board needs `<width> <height>`"));
                }
                board.width = toks[1].parse().map_err(|_| err("bad board width"))?;
                board.height = toks[2].parse().map_err(|_| err("bad board height"))?;
                for t in &toks[3..] {
                    if let Some(rad) = t.strip_prefix('r') {
                        board.corner_r = rad.parse().map_err(|_| err("bad corner radius"))?;
                    } else {
                        board.thickness = t.parse().map_err(|_| err("bad thickness"))?;
                    }
                }
                // A non-positive size has no outline, so every downstream check
                // would report "no Edge.Cuts" and blame the geometry instead of
                // the input. Reject it here, where the line number is known.
                for (what, v) in [("width", board.width), ("height", board.height)] {
                    if !(v > 0.0 && v <= MAX_BOARD_MM) {
                        return Err(err(&format!(
                            "board {} must be 0 < {} <= {} mm, got {}",
                            what, what, MAX_BOARD_MM, v
                        )));
                    }
                }
                const MAX_THICK: f64 = 6.0;
                if !(board.thickness >= 0.4 && board.thickness <= MAX_THICK) {
                    return Err(err(&format!(
                        "thickness must be 0.4 ..= {} mm, got {}",
                        MAX_THICK, board.thickness
                    )));
                }
                let half_min = board.width.min(board.height) / 2.0;
                if board.corner_r < 0.0 || board.corner_r > half_min {
                    return Err(err(&format!(
                        "corner radius must be 0 ..= {} mm, got {}",
                        half_min, board.corner_r
                    )));
                }
            }
            "stackup" => {
                let n: u8 = toks.get(1).ok_or_else(|| err("stackup needs `2` or `4`"))?
                    .parse().map_err(|_| err("bad stackup: expected 2 or 4"))?;
                if n != 2 && n != 4 {
                    return Err(err(&format!("stackup must be 2 or 4, got {n}")));
                }
                board.layers = n;
            }
            // `via 0.45 0.25` — the annulus the router is allowed to drill.
            "via" => {
                let size: f64 = toks.get(1).ok_or_else(|| err("via needs `<size> <drill>`"))?
                    .parse().map_err(|_| err("bad via size"))?;
                let drill: f64 = toks.get(2).ok_or_else(|| err("via needs `<size> <drill>`"))?
                    .parse().map_err(|_| err("bad via drill"))?;
                if !(0.2..=3.0).contains(&size) || !(0.1..=2.0).contains(&drill) {
                    return Err(err(&format!("via {} / {} mm out of range", size, drill)));
                }
                // A drill that big leaves no ring: the fab needs an annulus of
                // at least 0.1 mm all round.
                if size - drill < 0.2 {
                    return Err(err(&format!(
                        "via {} mm with {} mm drill leaves no annulus (need >= 0.2 mm)",
                        size, drill
                    )));
                }
                board.via_size = size;
                board.via_drill = drill;
            }
            // `plane In1 GND` / `plane 2 3V3` — a full copper layer carrying one
            // net. Only meaningful on a four-layer stack.
            "plane" => {
                let which = toks.get(1).ok_or_else(|| err("plane needs `<In1|In2> <net>`"))?;
                let layer = match which.trim_start_matches("In") {
                    "1" | "In1" => 1u8,
                    "2" | "In2" => 2u8,
                    other => return Err(err(&format!("plane layer must be In1 or In2, got {other}"))),
                };
                let net = toks.get(2).ok_or_else(|| err("plane needs a net name"))?.to_string();
                board.planes.retain(|(l, _)| *l != layer);
                board.planes.push((layer, net));
            }
            "pour" => {
                if toks.len() < 2 {
                    return Err(err("pour needs `<net> [top|bottom|both]`"));
                }
                let which = toks.get(2).copied().unwrap_or("both");
                let (top, bottom) = match which {
                    "top" => (true, false),
                    "bottom" => (false, true),
                    "both" => (true, true),
                    other => return Err(err(&format!("pour side must be top/bottom/both, got {other}"))),
                };
                pour = Some(PourRequest { net: toks[1].to_string(), top, bottom });
            }
            "title" | "date" | "rev" | "company" => {
                let v = line[toks[0].len()..].trim().trim_matches('"').to_string();
                match toks[0] {
                    "title" => title.title = v,
                    "date" => title.date = v,
                    "rev" => title.rev = v,
                    _ => title.company = v,
                }
            }
            "pin" => {
                if toks.len() < 3 {
                    return Err(err("pin needs `<ref>.<pin> <name>`"));
                }
                let (r, p) = toks[1]
                    .split_once('.')
                    .ok_or_else(|| err("pin target must be `<ref>.<pin>`"))?;
                if !parts.iter().any(|x| x.reference == r) {
                    return Err(err(&format!("pin name for unknown part `{}`", r)));
                }
                pin_names.insert((r.to_string(), p.to_string()), toks[2..].join(" "));
            }
            "fp" => {
                // fp <name> <x> <y> <w> <h> [round]
                // Pads are numbered 1..n in the order they appear, so the
                // definition reads top-left to bottom-right like a datasheet.
                if toks.len() < 6 {
                    return Err(err("fp needs `<name> <x> <y> <w> <h> [round]`"));
                }
                let name = toks[1].to_string();
                let num = |t: &str, what: &str| -> Result<f64, String> {
                    t.parse::<f64>()
                        .map_err(|_| err(&format!("bad pad {} `{}`", what, t)))
                        .and_then(|v| {
                            if v.is_finite() && v > 0.0 {
                                Ok(v)
                            } else {
                                Err(err(&format!("pad {} must be > 0, got {}", what, v)))
                            }
                        })
                };
                let x = toks[2].parse::<f64>().map_err(|_| err("bad pad x"))?;
                let y = toks[3].parse::<f64>().map_err(|_| err("bad pad y"))?;
                let w = num(toks[4], "width")?;
                let h = num(toks[5], "height")?;
                let shape = if toks.get(6).copied() == Some("round") {
                    PadShape::Circle
                } else {
                    PadShape::RoundRect
                };
                let entry = fpd.entry(name).or_default();
                if entry.len() >= 256 {
                    return Err(err("a custom footprint cannot exceed 256 pads"));
                }
                entry.push(Pad {
                    number: format!("{}", entry.len() + 1),
                    x,
                    y,
                    w,
                    h,
                    shape,
                    drill: None,
                });
            }
            "hole" => {
                if toks.len() < 4 {
                    return Err(err("hole needs `<x> <y> <diameter>`"));
                }
                let x = toks[1].parse().map_err(|_| err("bad hole x"))?;
                let y = toks[2].parse().map_err(|_| err("bad hole y"))?;
                let d: f64 = toks[3].parse().map_err(|_| err("bad hole diameter"))?;
                if !(d >= 0.5 && d <= 12.0) {
                    return Err(err(&format!("hole diameter must be 0.5 ..= 12 mm, got {}", d)));
                }
                holes.push(Hole { x, y, d });
            }
            "part" => {
                if toks.len() < 4 {
                    return Err(err("part needs `<ref> <value> <footprint>`"));
                }
                let spec = match toks[3].strip_prefix("fp:") {
                    Some(name) => {
                        let pads = fpd.get(name).ok_or_else(|| {
                            err(&format!("unknown custom footprint `{}` (no `fp {}` line)", name, name))
                        })?;
                        FootprintSpec::Custom { name: name.to_string(), pads: pads.clone() }
                    }
                    None => parse_spec(toks[3]).map_err(|e| err(&e))?,
                };
                let (mut x, mut y, mut rot, mut placed) = (0.0, 0.0, 0.0, false);
                if let Some(at) = toks.iter().position(|t| *t == "@") {
                    if toks.len() < at + 3 {
                        return Err(err("`@` needs `<x> <y> [rot]`"));
                    }
                    x = toks[at + 1].parse().map_err(|_| err("bad x"))?;
                    y = toks[at + 2].parse().map_err(|_| err("bad y"))?;
                    if let Some(r) = toks.get(at + 3) {
                        rot = r.parse().map_err(|_| err("bad rotation"))?;
                    }
                    placed = true;
                }
                if parts.iter().any(|p| p.reference == toks[1]) {
                    return Err(err(&format!("duplicate reference `{}`", toks[1])));
                }
                // `back` puts the part on the solder side. Real boards put the
                // decouplers under the module for exactly this reason: the
                // front is out of room at reference dimensions.
                let layer = if toks.iter().any(|t| t.eq_ignore_ascii_case("back")) {
                    Layer::Back
                } else {
                    Layer::Front
                };
                parts.push(Part {
                    reference: toks[1].to_string(),
                    value: toks[2].to_string(),
                    spec,
                    x,
                    y,
                    rot,
                    layer,
                    placed,
                });
            }
            "region" => {
                if toks.len() < 6 {
                    return Err(err("region needs `<name> <x0> <y0> <x1> <y1>`"));
                }
                let name = toks[1].to_string();
                if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                    return Err(err(&format!(
                        "region name `{}` must be letters, digits, `_` or `-`",
                        name
                    )));
                }
                if regions.iter().any(|r| r.name == name) {
                    return Err(err(&format!("duplicate region `{}`", name)));
                }
                let mut v = [0.0f64; 4];
                for (k, t) in toks[2..6].iter().enumerate() {
                    v[k] = t
                        .parse::<f64>()
                        .map_err(|_| err(&format!("bad region coordinate `{}`", t)))?;
                }
                // A zero-area fence is always a typo, and it would silently
                // become "no constraint" once the packer divides by its size.
                if v[0] >= v[2] || v[1] >= v[3] {
                    return Err(err(&format!(
                        "region `{}` needs x0 < x1 and y0 < y1, got {} {} {} {}",
                        name, v[0], v[1], v[2], v[3]
                    )));
                }
                regions.push(Region { name, x0: v[0], y0: v[1], x1: v[2], y1: v[3] });
            }
            "group" => {
                if toks.len() < 3 {
                    return Err(err("group needs `<region> <ref>...`"));
                }
                groups.push((
                    toks[1].to_string(),
                    toks[2..].iter().map(|s| s.to_string()).collect(),
                ));
            }
            "swap" => {
                if toks.len() < 3 {
                    return Err(err("swap needs `<ref> <pin> <pin>...`"));
                }
                let mut pins = Vec::new();
                for t in &toks[2..] {
                    let n: usize = t
                        .parse()
                        .map_err(|_| err(&format!("swap pin `{}` is not a number", t)))?;
                    if !pins.contains(&n) {
                        pins.push(n);
                    }
                }
                swap.push((toks[1].to_string(), pins));
            }
            "net" => {
                if toks.len() < 2 {
                    return Err(err("net needs a name"));
                }
                let name = toks[1].to_string();
                if nets.iter().any(|n| n.name == name) {
                    return Err(err(&format!("duplicate net `{}`", name)));
                }
                let mut pins = Vec::new();
                for t in &toks[2..] {
                    let (r, p) = t
                        .split_once('.')
                        .ok_or_else(|| err(&format!("pin `{}` must be `<ref>.<pin>`", t)))?;
                    let part = parts
                        .iter()
                        .find(|x| x.reference == r)
                        .ok_or_else(|| err(&format!("net `{}` references unknown part `{}`", name, r)))?;
                    let n_pads = part.spec.pads().len();
                    let pin_no: usize = p
                        .parse()
                        .map_err(|_| err(&format!("pin `{}` is not a number", t)))?;
                    if pin_no == 0 || pin_no > n_pads {
                        return Err(err(&format!(
                            "pin `{}` out of range: {} has {} pads",
                            t, r, n_pads
                        )));
                    }
                    // a pad may belong to exactly one net, across all nets
                    if let Some(prev) = pin_owner.get(&(r.to_string(), p.to_string())) {
                        if prev != &name {
                            return Err(err(&format!(
                                "pin `{}` is on net `{}` and also on net `{}`",
                                t, prev, name
                            )));
                        }
                    }
                    if pins.iter().any(|(rr, pp)| rr == r && pp == p) {
                        return Err(err(&format!("pin `{}` listed twice in the same net", t)));
                    }
                    pin_owner.insert((r.to_string(), p.to_string()), name.clone());
                    pins.push((r.to_string(), p.to_string()));
                }
                // `net GND` with no pins used to produce an empty net that
                // counted in the build summary but never reached the board
                // file, so the numbers disagreed with what was written.
                if pins.is_empty() {
                    return Err(err(&format!("net `{}` has no pins", name)));
                }
                nets.push(Net { name, pins });
            }
            other => return Err(err(&format!("unknown directive `{}`", other))),
        }
    }

    if parts.is_empty() {
        return Err("netlist has no parts".into());
    }
    // A pour on a net that does not exist fills nothing and says nothing, so the
    // board comes out with no copper plane at all and the run looks clean.
    if let Some(p) = &pour {
        if !nets.iter().any(|n| n.name == p.net) {
            return Err(format!(
                "pour net `{}` is not defined; add a `net {} ...` line",
                p.net, p.net
            ));
        }
    }
    // A fence region nobody is in, or a part assigned to a region that was
    // never defined, both turn into "the layout ignored my instruction" with no
    // diagnostic at all, so they are rejected here.
    {
        let mut seen: std::collections::HashMap<&str, &str> = Default::default();
        for (r, refs) in &groups {
            if !regions.iter().any(|x| &x.name == r) {
                return Err(format!("group `{}` has no matching `region {} ...` line", r, r));
            }
            for rf in refs {
                if !parts.iter().any(|p| &p.reference == rf) {
                    return Err(format!("group `{}` names unknown part `{}`", r, rf));
                }
                if let Some(prev) = seen.insert(rf.as_str(), r.as_str()) {
                    if prev != r.as_str() {
                        return Err(format!(
                            "part `{}` is in group `{}` and also `{}`",
                            rf, prev, r
                        ));
                    }
                }
            }
        }
        for reg in &regions {
            if reg.x1 > board.width || reg.y1 > board.height || reg.x0 < 0.0 || reg.y0 < 0.0 {
                return Err(format!(
                    "region `{}` ({},{})-({},{}) lies outside the {:.0}x{:.0} board",
                    reg.name, reg.x0, reg.y0, reg.x1, reg.y1, board.width, board.height
                ));
            }
        }
    }

    Ok(Netlist { board, parts, nets, regions, groups, pour, pin_names, title, holes, swap })
}

fn strip_comment(line: &str) -> &str {
    match line.find('#') {
        Some(i) => &line[..i],
        None => line,
    }
}

