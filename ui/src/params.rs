//! The parameters panel docked at the model view's right (`ParamsPanel.svelte`).
//!
//! Built to stay calm with hundreds of values: sections fold (the first stays
//! open), calculated values hide until asked for, search flattens everything,
//! and a part filter narrows it to the values that shape one part. Drag a name to
//! scrub a value; type a number or a sum (56+4). Everything runs on dummy data:
//! the parameters are parsed from `params.py` sources embedded below, rebuilds
//! and the range check are timed fakes.

use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;

use egui::{Align2, Color32, CursorIcon, Id, Key, LayerId, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
use crate::data::{self, ModelKind};
use crate::icons;
use crate::theme::{Theme, alpha, mix, mono, sans};
use crate::widgets::{self, cr, galley, galley_elide, galley_lh, lerp_color, put, theme};

// ---------------------------------------------------------------- dummy data

/// The sensor box's `params.py` (the old app's design 1).
const SENSOR_BOX: &str = r#"
# == Main ==
INNER_L = 71.0  # [mm] Cavity length (40..150) user
INNER_W = 23.8  # [mm] Cavity width (16..50) user
INNER_H = 11.0  # [mm] Cavity height (6..30) user
WALL = 4.0  # [mm] Side and end wall thickness (2.5..8) user
LID_THICK = 2.75  # [mm] Sliding door top thickness (1.6..6) user
TUBE_D = 31.8  # [mm] Downtube diameter (25..50) user
STRAP_W = 20.0  # [mm] Strap slot width (10..30) user

# == Mounting & Straps ==
CRADLE_DEPTH = 4.5  # [mm] Downtube cradle wrap depth (2..7) assumed
BASE_UNDER_SLOT = 2.0  # [mm] Wall below strap slots (1.6..5) assumed
STRAP_H = 3.0  # [mm] Strap slot height (1.8..6) assumed
FLOOR_THICK = 3.0  # [mm] Cavity floor thickness (1.6..6) assumed
STRAP_OFFSET_X = 19.0  # [mm] Strap slot center offset from mid (13..25) assumed

# == Sliding Door Fit ==
RAIL_DEPTH = 1.6  # [mm] Dovetail groove undercut depth (1.0..2.2) assumed
RAIL_FLAT_Z = 2.0  # [mm] Dovetail groove bottom flat height (1.8..3.0) assumed
RAIL_BEVEL_Z = 1.8  # [mm] Dovetail 42-deg bevel height (1.6..3.0) assumed
RAIL_LIP_Z = 1.7  # [mm] Dovetail top lip height (1.6..3.0) assumed
RUNNER_NECK_W = 2.0  # [mm] Lid runner neck width (1.6..3.5) assumed
SLIDE_GAP = 0.3  # [mm] Sliding dovetail clearance (0.22..0.5) assumed
LID_RIM_GAP = 0.2  # [mm] Top plate clearance above rim (0.15..0.5) assumed
GRIP_COUNT = 3  # [count] Thumb grip ribs on lid (0..6) assumed
GRIP_PITCH = 3.2  # [mm] Thumb grip groove pitch (2.6..5) assumed
GRIP_W = 1.2  # [mm] Thumb grip groove width (0.8..2) assumed
GRIP_DEPTH = 0.6  # [mm] Thumb grip groove depth (0.3..1.0) assumed
GRIP_WIDTH_RATIO = 0.65  # [ratio] Thumb grip width fraction of cavity (0.4..0.8) assumed
GRIP_END_OFFSET = 8.0  # [mm] Thumb grip offset from rear edge (5..15) assumed

# == Details ==
EDGE_FILLET = 1.0  # [mm] External corner fillet (0.4..2) assumed
SLOT_FILLET = 0.8  # [mm] Strap slot corner radius (0.3..1.2) assumed
TUBE_LEN = 120.0  # [mm] Reference downtube length (90..180) assumed

# == Interfaces ==
BOX_L = INNER_L + 2 * WALL  # [mm] Outer box length
BOX_W = INNER_W + 2 * WALL  # [mm] Outer box width
TUBE_R = TUBE_D / 2.0  # [mm] Downtube radius
TUBE_CENTER_Z = CRADLE_DEPTH - TUBE_R  # [mm] Downtube centerline Z
SLOT_BOT_Z = CRADLE_DEPTH + BASE_UNDER_SLOT  # [mm] Strap slot bottom Z
SLOT_MID_Z = SLOT_BOT_Z + STRAP_H / 2.0  # [mm] Strap slot center Z
CAVITY_BOT_Z = SLOT_BOT_Z + STRAP_H + FLOOR_THICK  # [mm] Cavity floor Z
CAVITY_TOP_Z = CAVITY_BOT_Z + INNER_H  # [mm] Cavity top and rail base Z
RAIL_H = RAIL_FLAT_Z + RAIL_BEVEL_Z + RAIL_LIP_Z  # [mm] Total dovetail rail height
BOX_H = CAVITY_TOP_Z + RAIL_H  # [mm] Box total height
LID_BOT_Z = BOX_H + LID_RIM_GAP  # [mm] Lid top plate underside Z
LID_TOP_Z = LID_BOT_Z + LID_THICK  # [mm] Lid top surface Z
GROOVE_OPEN_Y = INNER_W / 2.0  # [mm] Dovetail groove inner opening Y
GROOVE_ROOT_Y = GROOVE_OPEN_Y + RAIL_DEPTH  # [mm] Dovetail groove deepest Y
RUNNER_OUTER_Y = GROOVE_ROOT_Y - SLIDE_GAP  # [mm] Lid runner outer Y
RUNNER_INNER_Y = GROOVE_OPEN_Y - SLIDE_GAP  # [mm] Lid runner inner neck outer Y
RUNNER_BACK_Y = RUNNER_INNER_Y - RUNNER_NECK_W  # [mm] Lid runner inner wall Y
RUNNER_LEN = INNER_L + WALL - SLIDE_GAP  # [mm] Lid runner X length
STOP_LIP_LEN = WALL - SLIDE_GAP  # [mm] Rear closure lip X length
SLIDE_TRAVEL = BOX_L - WALL  # [mm] Sliding door travel range
"#;

/// The gearbox's `params.py` (design 2, "Gearbox (live test)").
const GEARBOX: &str = r#"
# == Main ==
CASE_L = 140.0  # [mm] Case length (110..200)
CASE_W = 90.0  # [mm] Case width (76..140)
CASE_H = 80.0  # [mm] Case height (70..120)
WALL = 4.0  # [mm] Wall thickness (3..6) casting
CENTER_DIST = 60.0  # [mm] Shaft centre distance (50..80)
SHAFT_Z = 45.0  # [mm] Shaft height (40..55)

# == Body ==
CORNER_R = 10.0  # [mm] Outer corner radius (6..14)
FLOOR_T = 6.0  # [mm] Floor thickness (4..8)
INNER_R = 2.0  # [mm] Inside floor fillet (1..3)

# == Flange ==
FLANGE_W = 10.0  # [mm] Flange width (8..14)
FLANGE_T = 8.0  # [mm] Flange thickness (6..12)
BOLT_TAP_D = 3.3  # [mm] Flange tap drill (M4) (2.5..5)
BOLT_D = 4.5  # [mm] Cover bolt clearance (M4) (3.4..6.6)

# == Bearings ==
BEARING_OD = 35.0  # [mm] Bearing bore (6202 outer diameter) (30..40) ISO 15
BEARING_W = 11.0  # [mm] Bearing width (6202) ISO 15
BOSS_D = 46.0  # [mm] Bearing boss diameter (44..52)
BOSS_L = 8.0  # [mm] Boss beyond the wall (7..14)
BOSS_R = 3.0  # [mm] Boss seam fillet (1..3)
BORE_CHAMFER = 0.8  # [mm] Bore chamfer (0.5..1.2)

# == Ribs and feet ==
RIB_N = 3  # [count] Ribs per end wall (2..5)
RIB_T = 4.0  # [mm] Rib thickness (3..6)
RIB_DEPTH = 8.0  # [mm] Rib depth (5..12)
FOOT_L = 20.0  # [mm] Foot size (16..28)
FOOT_T = 8.0  # [mm] Foot thickness (6..12)
FOOT_HOLE_D = 9.0  # [mm] Foot bolt clearance (M8) (6.6..11)
FOOT_R = 2.0  # [mm] Foot seam fillet (1..3)

# == Drain ==
DRAIN_BOSS_D = 16.0  # [mm] Drain boss diameter (14..20)
DRAIN_BOSS_L = 6.0  # [mm] Drain boss beyond the wall (4..10)
DRAIN_D = 10.0  # [mm] Drain hole (G1/8 tap) (8..12)
DRAIN_Z = 14.0  # [mm] Drain height (13..16)

# == Cover ==
COVER_T = 6.0  # [mm] Cover thickness (4..10)
COVER_LIP_H = 4.0  # [mm] Cover lip depth (2..8)
COVER_GAP = 0.3  # [mm] Lip clearance per side (0.2..0.6)
COVER_EDGE_R = 2.0  # [mm] Cover top edge round (1..3)
FILLER_D = 24.0  # [mm] Filler boss diameter (20..30)
FILLER_H = 8.0  # [mm] Filler boss height (5..12)
FILLER_HOLE_D = 14.0  # [mm] Filler hole (M14) (12..18)

# == Interfaces ==
FLANGE_L = CASE_L + 2 * FLANGE_W  # [mm] Flange outer length
FLANGE_WY = CASE_W + 2 * FLANGE_W  # [mm] Flange outer width
FLANGE_R = CORNER_R + FLANGE_W  # [mm] Flange corner radius
INNER_L = CASE_L - 2 * WALL  # [mm] Cavity length
INNER_W = CASE_W - 2 * WALL  # [mm] Cavity width
INNER_CR = CORNER_R - WALL  # [mm] Cavity corner radius
BOLT_RING = CORNER_R + FLANGE_W / 2  # [mm] Corner bolt distance from corner centre
CORNER_CX = CASE_L / 2 - CORNER_R  # [mm] Corner centre X
CORNER_CY = CASE_W / 2 - CORNER_R  # [mm] Corner centre Y
"#;

/// What the fake range check finds for one parameter.
struct Finding {
    name: &'static str,
    safe: (f64, f64),
    below: Option<&'static str>,
    above: Option<&'static str>,
}

struct Design {
    source: &'static str,
    /// Exported part -> whether a parameter shapes it.
    shapes: Vec<(&'static str, fn(&str) -> bool)>,
    findings: Vec<Finding>,
    /// Requirements checked after a rebuild (the first fails past a finding's limit).
    checks: Vec<&'static str>,
}

fn design(kind: ModelKind) -> Option<Design> {
    match kind {
        ModelKind::SensorBox => Some(Design {
            source: SENSOR_BOX,
            shapes: vec![
                ("box", |n| !(n == "LID_THICK" || n.starts_with("GRIP_") || n == "TUBE_LEN")),
                ("lid", |n| {
                    matches!(n, "INNER_L" | "INNER_W" | "WALL" | "LID_THICK" | "RUNNER_NECK_W" | "SLIDE_GAP" | "LID_RIM_GAP" | "EDGE_FILLET")
                        || n.starts_with("RAIL_")
                        || n.starts_with("GRIP_")
                }),
            ],
            findings: vec![Finding { name: "STRAP_W", safe: (10.0, 26.0), below: None, above: Some("the strap slots break into the cavity floor") }],
            checks: vec![
                "Strap slots clear the cavity floor",
                "Sensor cavity fits 70 × 23 × 10 mm",
                "Door slides with 0.2 mm clearance",
                "Walls at least 2 mm",
                "Prints without supports",
                "Fits a 31.8 mm downtube",
            ],
        }),
        ModelKind::Gearbox => Some(Design {
            source: GEARBOX,
            shapes: vec![
                ("housing", |n| !(n.starts_with("COVER_") || n.starts_with("FILLER_"))),
                ("cover", |n| {
                    n.starts_with("COVER_") || n.starts_with("FILLER_") || matches!(n, "CASE_L" | "CASE_W" | "CORNER_R" | "FLANGE_W" | "BOLT_D")
                }),
            ],
            findings: vec![Finding { name: "BOSS_R", safe: (1.0, 2.6), below: None, above: Some("the boss fillet runs into the bearing bore") }],
            checks: vec![
                "Boss fillet clears the bearing seat",
                "Bearing bores concentric within 0.02 mm",
                "Walls at least 3 mm",
                "Cover bolts clear the bearing bosses",
                "Drain below the lowest gear",
                "Shaft centre distance 60 mm",
                "Feet sit flat",
                "Cover lip clearance 0.2–0.6 mm",
                "Filler hole reachable",
            ],
        }),
        _ => None,
    }
}

#[derive(Clone, Debug)]
struct Param {
    name: String,
    label: String,
    group: String,
    description: String,
    value: f64,
    min: Option<f64>,
    max: Option<f64>,
    unit: String,
    integer: bool,
    /// The expression of a calculated value (not editable).
    expr: Option<String>,
}

impl Param {
    fn editable(&self) -> bool {
        self.expr.is_none()
    }
}

/// Parse `NAME = value  # [unit] Label (lo..hi) note` lines under `# == Group ==` headings.
fn parse(src: &str) -> Vec<Param> {
    let mut out = vec![];
    let mut group = String::from("Parameters");
    for line in src.lines() {
        let line = line.trim();
        if let Some(g) = line.strip_prefix("# ==") {
            group = g.trim_end_matches('=').trim().to_string();
            continue;
        }
        let Some((lhs, rest)) = line.split_once('=') else { continue };
        let name = lhs.trim().to_string();
        let (rhs, comment) = rest.split_once('#').unwrap_or((rest, ""));
        let rhs = rhs.trim();
        let mut comment = comment.trim();
        let mut unit = String::new();
        if comment.starts_with('[') {
            if let Some(end) = comment.find(']') {
                unit = comment[1..end].to_string();
                comment = comment[end + 1..].trim();
            }
        }
        // The range is the parenthesised `lo..hi`; other brackets belong to the label.
        let (mut label, mut note, mut min, mut max) = (comment.to_string(), String::new(), None, None);
        let mut from = 0;
        while let Some(o) = comment[from..].find('(') {
            let o = from + o;
            let Some(c) = comment[o..].find(')') else { break };
            let inner = &comment[o + 1..o + c];
            if let Some((a, b)) = inner.split_once("..") {
                if let (Ok(a), Ok(b)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                    label = comment[..o].trim().to_string();
                    note = comment[o + c + 1..].trim().to_string();
                    min = Some(a);
                    max = Some(b);
                    break;
                }
            }
            from = o + c;
        }
        let integer = unit == "count";
        if unit == "count" || unit == "ratio" {
            unit.clear();
        }
        let (value, expr) = match rhs.parse::<f64>() {
            Ok(v) => (v, None),
            Err(_) => (0.0, Some(rhs.to_string())),
        };
        let description = if note.is_empty() || note == "user" || note == "assumed" { label.clone() } else { format!("{label} ({note})") };
        out.push(Param { name, label, group: group.clone(), description, value, min, max, unit, integer, expr });
    }
    recompute(&mut out);
    out
}

/// Work out every calculated value from the ones above it.
fn recompute(list: &mut [Param]) {
    let mut vals: HashMap<String, f64> = HashMap::new();
    for p in list.iter_mut() {
        if let Some(e) = &p.expr {
            let v = evaluate(e, &|n| vals.get(n).copied());
            p.value = if v.is_nan() { 0.0 } else { v };
        }
        vals.insert(p.name.clone(), p.value);
    }
}

// ---------------------------------------------------------------- values

fn round(v: f64, p: &Param) -> f64 {
    if p.integer { v.round() } else { (v * 1e4).round() / 1e4 }
}

/// JS `String(+Number(v).toFixed(d))`.
fn fixed(v: f64, d: usize) -> String {
    let s = format!("{v:.d$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

fn fmt(v: f64, p: &Param) -> String {
    if p.integer {
        return format!("{}", v.round());
    }
    let a = v.abs();
    let d = if a >= 1000.0 {
        0
    } else if a >= 100.0 {
        1
    } else if a >= 1.0 {
        2
    } else {
        3
    };
    fixed(v, d)
}

fn nice_step(x: f64) -> f64 {
    let x = if x == 0.0 { 1.0 } else { x };
    let e = 10f64.powf(x.log10().floor());
    [1.0, 2.0, 5.0, 10.0].iter().map(|k| k * e).find(|s| *s >= x).unwrap_or(e)
}

/// A step that suits the number: 0.1 mm for 56 mm, 1 for 340, 0.01 for 0.6.
fn step_of(p: &Param) -> f64 {
    if p.integer {
        return 1.0;
    }
    if let (Some(lo), Some(hi)) = (p.min, p.max) {
        return nice_step((hi - lo) / 100.0);
    }
    let a = if p.value == 0.0 { 1.0 } else { p.value.abs() };
    if a >= 100.0 {
        1.0
    } else if a >= 10.0 {
        0.1
    } else if a >= 1.0 {
        0.05
    } else {
        0.01
    }
}

fn clamp(v: f64, p: &Param) -> f64 {
    v.max(p.min.unwrap_or(f64::NEG_INFINITY)).min(p.max.unwrap_or(f64::INFINITY))
}

/// "56", "56+4", "=2*28", "(80-4)/2", and names of other values: plain arithmetic.
fn evaluate(text: &str, lookup: &dyn Fn(&str) -> Option<f64>) -> f64 {
    let src = text.trim().trim_start_matches('=').replace(',', ".");
    let mut tokens: Vec<String> = vec![];
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let s = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    i = j;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            tokens.push(chars[s..i].iter().collect());
        } else if c.is_alphabetic() || c == '_' {
            let s = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            tokens.push(chars[s..i].iter().collect());
        } else {
            tokens.push(c.to_string());
            i += 1;
        }
    }
    if tokens.is_empty() {
        return f64::NAN;
    }
    struct P<'a> {
        t: &'a [String],
        i: usize,
        lookup: &'a dyn Fn(&str) -> Option<f64>,
    }
    impl P<'_> {
        fn peek(&self) -> Option<&str> {
            self.t.get(self.i).map(|s| s.as_str())
        }
        fn next(&mut self) -> Option<String> {
            let t = self.t.get(self.i).cloned();
            self.i += 1;
            t
        }
        fn factor(&mut self) -> f64 {
            let Some(t) = self.next() else { return f64::NAN };
            match t.as_str() {
                "-" => -self.factor(),
                "+" => self.factor(),
                "(" => {
                    let v = self.sum();
                    if self.next().as_deref() != Some(")") {
                        return f64::NAN;
                    }
                    v
                }
                s => {
                    if let Ok(v) = s.parse::<f64>() {
                        v
                    } else if s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') {
                        (self.lookup)(s).unwrap_or(f64::NAN)
                    } else {
                        f64::NAN
                    }
                }
            }
        }
        fn product(&mut self) -> f64 {
            let mut v = self.factor();
            while matches!(self.peek(), Some("*") | Some("/")) {
                if self.next().as_deref() == Some("*") {
                    v *= self.factor();
                } else {
                    v /= self.factor();
                }
            }
            v
        }
        fn sum(&mut self) -> f64 {
            let mut v = self.product();
            while matches!(self.peek(), Some("+") | Some("-")) {
                if self.next().as_deref() == Some("+") {
                    v += self.product();
                } else {
                    v -= self.product();
                }
            }
            v
        }
    }
    let mut p = P { t: &tokens, i: 0, lookup };
    let v = p.sum();
    if p.i == tokens.len() && v.is_finite() { v } else { f64::NAN }
}

fn num(text: &str) -> f64 {
    evaluate(text, &|_| None)
}

// ---------------------------------------------------------------- state

#[derive(Clone)]
struct Check {
    /// The working range when an end failed; None when the whole range holds.
    safe: Option<(f64, f64)>,
    below: Option<String>,
    above: Option<String>,
}

struct Busy {
    names: Vec<String>,
    parts: Vec<&'static str>,
    until: f64,
}

struct Outcome {
    rebuilt: Vec<&'static str>,
    seconds: f32,
    failing: Vec<String>,
    total_checks: usize,
}

struct Scrub {
    name: String,
    start: f64,
    moved: bool,
}

#[derive(Default)]
pub struct ParamsState {
    project: Option<u32>,
    kind: Option<ModelKind>,
    params: Vec<Param>,
    /// Printed parts some parameter shapes: (name, label).
    filter_parts: Vec<(&'static str, &'static str)>,
    /// Parameter -> the parts it shapes.
    shapes: HashMap<String, Vec<&'static str>>,
    /// The parts the hovered parameter shapes (`onfocus`): the model view fades
    /// the others. Set as a row is entered, cleared as the pointer leaves the list.
    pub focus: Option<Vec<&'static str>>,
    in_list: bool,
    checks_list: Vec<&'static str>,
    query: String,
    open: HashSet<String>,
    derived_shown: HashSet<String>,
    /// name -> text being typed or scrubbed
    drafts: HashMap<String, String>,
    busy: Option<Busy>,
    result: Option<Outcome>,
    undo: Vec<(String, f64, f64)>,
    /// name -> value when the panel first saw it, for edited dots and resets
    edited: HashMap<String, f64>,
    /// When the range check started (None once it reported).
    sweep_from: Option<f64>,
    sweep: Option<HashMap<String, Check>>,
    narrowing_until: Option<f64>,
    /// The selected part, or None for the whole assembly.
    pub scope: Option<&'static str>,
    scrub: Option<Scrub>,
    /// The fly-in/out progress last drawn (0 hidden, 1 open).
    vis: f32,
    /// The eased workspace right edge from `workspace()`, and its pass.
    ws: Option<(f32, u64)>,
    /// The last "Fails above…" text per parameter, kept while it slides out.
    why_cache: HashMap<String, String>,
}

impl ParamsState {
    /// As if the pointer entered this parameter's row (`PANDA_ACT=focus:<NAME>`).
    pub fn hover_param(&mut self, name: &str) {
        self.focus = self.shapes.get(name).filter(|v| !v.is_empty()).cloned();
    }

    fn load(&mut self, id: u32, kind: ModelKind, now: f64) {
        *self = ParamsState { vis: self.vis, ws: self.ws, ..Default::default() };
        self.project = Some(id);
        self.kind = Some(kind);
        let Some(d) = design(kind) else { return };
        self.params = parse(d.source);
        let parts = data::parts(kind);
        for (part, f) in &d.shapes {
            let label = parts.iter().find(|p| p.name == *part).map(|p| p.label).unwrap_or(part);
            self.filter_parts.push((part, label));
            for p in self.params.iter().filter(|p| p.editable() && f(&p.name)) {
                self.shapes.entry(p.name.clone()).or_default().push(part);
            }
        }
        self.checks_list = d.checks;
        if let Some(first) = self.params.first() {
            self.open.insert(first.group.clone());
        }
        self.sweep_from = Some(now);
    }

    /// Drawn: open, or still flying out after `params_open` turned false.
    #[allow(dead_code)]
    #[allow(dead_code)]
    pub fn shown(&self) -> bool {
        self.vis > 0.0
    }

    fn by_name(&self, n: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.name == n)
    }

    fn current(&self, p: &Param) -> f64 {
        match self.drafts.get(&p.name).map(|d| d.trim().parse::<f64>()) {
            Some(Ok(v)) => v,
            _ => p.value,
        }
    }

    fn checked(&self, p: &Param) -> Option<&Check> {
        self.sweep.as_ref()?.get(&p.name)
    }

    /// Where a value stops working: (side, at, why).
    fn limit_for(&self, p: &Param, v: f64) -> Option<(&'static str, f64, String)> {
        let r = self.checked(p)?;
        let (lo, hi) = r.safe?;
        if v > hi + 1e-9 {
            if let Some(w) = &r.above {
                return Some(("above", hi, w.clone()));
            }
        }
        if v < lo - 1e-9 {
            if let Some(w) = &r.below {
                return Some(("below", lo, w.clone()));
            }
        }
        None
    }

    /// The parts of the track the range check found broken, as fractions.
    fn bad_zones(&self, p: &Param) -> Vec<(f32, f32)> {
        let (Some(r), Some(lo), Some(hi)) = (self.checked(p), p.min, p.max) else { return vec![] };
        let Some((a, b)) = r.safe else { return vec![] };
        if hi <= lo {
            return vec![];
        }
        let pct = |v: f64| ((v - lo) / (hi - lo)) as f32;
        let mut z = vec![];
        if r.below.is_some() {
            z.push((0.0, pct(a)));
        }
        if r.above.is_some() {
            z.push((pct(b), 1.0));
        }
        z
    }

    fn in_scope(&self, p: &Param) -> bool {
        match self.scope {
            None => true,
            Some(part) => self.shapes.get(&p.name).is_some_and(|v| v.contains(&part)),
        }
    }

    fn is_edited(&self, p: &Param) -> bool {
        self.edited.get(&p.name).is_some_and(|w| round(*w, p) != round(p.value, p))
    }

    /// Apply new values and start a (fake) rebuild of the parts they shape.
    fn commit(&mut self, list: Vec<(String, f64)>, record: bool, locked: bool, now: f64) {
        let list: Vec<(String, f64)> = list
            .into_iter()
            .filter(|(n, v)| self.by_name(n).is_some_and(|p| p.editable() && v.is_finite() && round(*v, p) != round(p.value, p)))
            .collect();
        if list.is_empty() || locked {
            return;
        }
        let mut targets: Vec<&'static str> = vec![];
        for (n, v) in &list {
            let i = self.params.iter().position(|p| &p.name == n).unwrap();
            let old = self.params[i].value;
            self.edited.entry(n.clone()).or_insert(old);
            if record {
                if self.undo.len() >= 50 {
                    self.undo.remove(0);
                }
                self.undo.push((n.clone(), old, *v));
            }
            let p = &mut self.params[i];
            p.value = round(*v, p);
            self.drafts.remove(n);
            for t in self.shapes.get(n).cloned().unwrap_or_default() {
                if !targets.contains(&t) {
                    targets.push(t);
                }
            }
        }
        recompute(&mut self.params);
        let dur = 0.7 + 0.25 * targets.len() as f64;
        self.busy = Some(Busy { names: list.iter().map(|(n, _)| n.clone()).collect(), parts: targets, until: now + dur });
        self.result = None;
    }

    fn finish_busy(&mut self, now: f64) {
        if self.busy.as_ref().is_none_or(|b| now < b.until) {
            return;
        }
        let b = self.busy.take().unwrap();
        // A value past what the range check found working fails the design's first check.
        let failing: Vec<String> = if self.params.iter().any(|p| p.editable() && self.limit_for(p, p.value).is_some()) {
            vec![self.checks_list.first().copied().unwrap_or("Builds").to_string()]
        } else {
            vec![]
        };
        let seconds = 0.9 + 0.5 * b.parts.len() as f32;
        self.result = Some(Outcome { rebuilt: b.parts, seconds, failing, total_checks: self.checks_list.len() });
    }

    fn undo_last(&mut self, locked: bool, now: f64) {
        if let Some((n, from, _)) = self.undo.pop() {
            self.commit(vec![(n, from)], false, locked, now);
        }
    }

    fn part_names(&self, list: &[&'static str]) -> String {
        list.iter().map(|n| self.filter_parts.iter().find(|(k, _)| k == n).map(|(_, l)| *l).unwrap_or(n)).collect::<Vec<_>>().join(", ")
    }
}

// ---------------------------------------------------------------- motion
//
// Tweens that follow the old app's timing exactly: CSS transitions (a timing
// function from the current value to the new one) and Svelte transitions
// (`p = from + (to - from) * easing(elapsed / duration)`, both directions).
// A tween not drawn on the previous pass snaps, as a freshly mounted element
// does not transition. Repaints are requested only while one is running.
//
// Testing aids: `PANDA_ANIM_SLOW=10` stretches every duration; with
// `PANDA_ANIM_FREEZE=0.5` every tween started after pass `PANDA_ANIM_FREEZE_AFTER`
// (default 0) holds at that fraction of its run, for mid-animation screenshots.

/// Timing functions used by the old CSS and Svelte.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Ease {
    Linear,
    /// CSS `ease`: cubic-bezier(0.25, 0.1, 0.25, 1), the default of a `transition`.
    Css,
    /// `--ease`: cubic-bezier(0.22, 1, 0.36, 1).
    Var,
    /// svelte/easing `cubicOut`: (t - 1)³ + 1.
    CubicOut,
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` at progress `x` (Newton, then bisection).
pub(crate) fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let (x1, y1, x2, y2) = (x1 as f64, y1 as f64, x2 as f64, y2 as f64);
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let sx = |t: f64| ((ax * t + bx) * t + cx) * t;
    let dx = |t: f64| (3.0 * ax * t + 2.0 * bx) * t + cx;
    let xf = x as f64;
    let mut t = xf;
    let mut solved = false;
    for _ in 0..8 {
        let e = sx(t) - xf;
        if e.abs() < 1e-7 {
            solved = true;
            break;
        }
        let d = dx(t);
        if d.abs() < 1e-6 {
            break;
        }
        t -= e / d;
    }
    if !solved || !(0.0..=1.0).contains(&t) {
        let (mut lo, mut hi) = (0.0, 1.0);
        t = xf;
        for _ in 0..40 {
            let v = sx(t);
            if (v - xf).abs() < 1e-7 {
                break;
            }
            if v < xf {
                lo = t;
            } else {
                hi = t;
            }
            t = (lo + hi) / 2.0;
        }
    }
    (((ay * t + by) * t + cy) * t) as f32
}

pub(crate) fn ease_at(e: Ease, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match e {
        Ease::Linear => t,
        Ease::Css => bezier(0.25, 0.1, 0.25, 1.0, t),
        Ease::Var => bezier(0.22, 1.0, 0.36, 1.0, t),
        Ease::CubicOut => {
            let f = t - 1.0;
            f * f * f + 1.0
        }
    }
}

fn env_f32(key: &str) -> Option<f32> {
    std::env::var(key).ok().and_then(|v| v.parse().ok())
}

pub(crate) fn slow() -> f32 {
    static S: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *S.get_or_init(|| env_f32("PANDA_ANIM_SLOW").unwrap_or(1.0).max(0.01))
}

fn freeze() -> Option<(f32, u64)> {
    static F: std::sync::OnceLock<Option<(f32, u64)>> = std::sync::OnceLock::new();
    *F.get_or_init(|| env_f32("PANDA_ANIM_FREEZE").map(|f| (f.clamp(0.0, 1.0), env_f32("PANDA_ANIM_FREEZE_AFTER").unwrap_or(0.0) as u64)))
}

#[derive(Clone, Copy, Debug)]
struct Tw {
    from: f32,
    to: f32,
    start: f64,
    dur: f32,
    ease: Ease,
    started_pass: u64,
    seen_pass: u64,
}

impl Tw {
    fn progress(&self, now: f64) -> f32 {
        if self.from == self.to {
            return 1.0;
        }
        if let Some((f, after)) = freeze() {
            if self.started_pass >= after {
                return f;
            }
        }
        if self.dur <= 0.0 { 1.0 } else { ((now - self.start) as f32 / self.dur).clamp(0.0, 1.0) }
    }
    fn value(&self, now: f64) -> f32 {
        self.from + (self.to - self.from) * ease_at(self.ease, self.progress(now))
    }
}

/// Tween towards `target`. `mount`: the value a newly drawn element starts from
/// (None: start at the target, no transition, as CSS does on mount).
pub(crate) fn tween_mount(ctx: &egui::Context, id: Id, target: f32, secs: f32, ease: Ease, mount: Option<f32>) -> f32 {
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let fresh = |from: f32| Tw { from, to: target, start: now, dur: secs * slow(), ease, started_pass: pass, seen_pass: pass };
    let mut tw = match ctx.data(|d| d.get_temp::<Tw>(id)) {
        Some(tw) if tw.seen_pass + 1 >= pass => tw,
        _ => fresh(mount.unwrap_or(target)),
    };
    if tw.to != target {
        tw = fresh(tw.value(now));
    }
    tw.seen_pass = pass;
    ctx.data_mut(|d| d.insert_temp(id, tw));
    if tw.progress(now) < 1.0 {
        ctx.request_repaint();
    }
    tw.value(now)
}

pub(crate) fn tween(ctx: &egui::Context, id: Id, target: f32, secs: f32, ease: Ease) -> f32 {
    tween_mount(ctx, id, target, secs, ease, None)
}

/// 0→1 as `on` turns true, 1→0 as it turns false.
pub(crate) fn tween_on(ui: &Ui, id: Id, on: bool, secs: f32, ease: Ease) -> f32 {
    tween(ui.ctx(), id, if on { 1.0 } else { 0.0 }, secs, ease)
}

/// Jump to `v` with no transition (e.g. `.row:active .fill { transition: none }`).
pub(crate) fn snap(ctx: &egui::Context, id: Id, v: f32) {
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(id, Tw { from: v, to: v, start: now, dur: 0.0, ease: Ease::Linear, started_pass: pass, seen_pass: pass }));
}

/// The rate-limited repaint a timer (fake rebuild, range check) needs.
fn wake_at(ctx: &egui::Context, now: f64, at: f64) {
    ctx.request_repaint_after(std::time::Duration::from_secs_f64((at - now).max(0.0)));
}

// ---------------------------------------------------------------- drawing helpers

fn sid(salt: impl std::hash::Hash + std::fmt::Debug) -> Id {
    Id::NULL.with(salt)
}

struct Ctx {
    t: Theme,
    /// `--control-bg`: bg-2, or accent-bg in dark mode (the raised panel and bg-2 are nearly identical there).
    control_bg: Color32,
    focus_border: Color32,
}

/// `.icon` (26px, radius 8) header button.
fn icon_btn(ui: &mut Ui, c: &Ctx, center: Pos2, icon: &'static str, size: f32, enabled: bool, id: Id) -> egui::Response {
    let r = Rect::from_center_size(center, vec2(26.0, 26.0));
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    // `button { transition: background-color 150ms, color 150ms, opacity 150ms }`; `:disabled { opacity: .35 }`
    let h = tween_on(ui, id.with("h"), enabled && resp.hovered(), 0.15, Ease::Css);
    let en = tween_on(ui, id.with("en"), enabled, 0.15, Ease::Css);
    let p = ui.painter();
    if h > 0.0 {
        p.rect_filled(r, cr(8.0), alpha(c.control_bg, h * (0.35 + 0.65 * en)));
    }
    let fg = lerp_color(c.t.muted, c.t.text, h);
    icons::paint(p, icon, center, size, alpha(fg, 0.35 + 0.65 * en));
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// Paint the stage's viewer gradient (`--viewer-bg` on `.model`) over `area`,
/// computed for the whole `model` rect: radial at 50% 30%, `viewer_a` → `viewer_b` at 80%.
fn viewer_bg(p: &egui::Painter, t: &Theme, model: Rect, area: Rect) {
    let c = model.min + vec2(model.width() * 0.5, model.height() * 0.3);
    let r = vec2((c.x - model.left()).max(model.right() - c.x), (c.y - model.top()).max(model.bottom() - c.y)).length();
    let col = |q: Pos2| mix(t.viewer_b, ((q - c).length() / (r * 0.8)).clamp(0.0, 1.0), t.viewer_a);
    let (nx, ny) = (((area.width() / 24.0).ceil() as usize).max(1), ((area.height() / 24.0).ceil() as usize).max(1));
    let mut mesh = egui::Mesh::default();
    for j in 0..=ny {
        for i in 0..=nx {
            let q = pos2(area.left() + area.width() * i as f32 / nx as f32, area.top() + area.height() * j as f32 / ny as f32);
            mesh.colored_vertex(q, col(q));
        }
    }
    let w = (nx + 1) as u32;
    for j in 0..ny as u32 {
        for i in 0..nx as u32 {
            let a = j * w + i;
            mesh.add_triangle(a, a + 1, a + w);
            mesh.add_triangle(a + 1, a + w + 1, a + w);
        }
    }
    p.add(mesh);
}

/// Svelte's `slide` also fades: `opacity: min(t * 20, 1)`.
fn slide_opacity(t: f32) -> f32 {
    (t * 20.0).min(1.0)
}

fn faded(list: Vec<egui::Shadow>, a: f32) -> Vec<egui::Shadow> {
    list.into_iter()
        .map(|mut s| {
            s.color = alpha(s.color, a);
            s
        })
        .collect()
}

// ---------------------------------------------------------------- the panel

/// The model workspace beside the panel and the panel's rect. The workspace
/// eases its right edge over 240ms (`.workspace { transition: right 240ms var(--ease) }`);
/// the panel rect is given while the panel is open or still flying out.
#[allow(dead_code)] // for model_view: see the doc comment
#[allow(dead_code)] // for model_view: see the doc comment
pub fn workspace(app: &mut App, ui: &Ui, rect: Rect) -> (Rect, Option<Rect>) {
    let open = app.editor.model.params_open;
    let pw = (rect.width() * 0.48).min(330.0);
    let k = tween_on(ui, sid("params-ws"), open, 0.24, Ease::Var);
    let mut ws = rect;
    ws.max.x -= (pw + 14.0) * k;
    let st = &mut app.editor.model.params;
    st.ws = Some((ws.right(), ui.ctx().cumulative_pass_nr()));
    let panel = Rect::from_min_max(pos2(rect.right() - pw, rect.top()), rect.max);
    (ws, (open || st.shown()).then_some(panel))
}

/// The panel, filling `rect` (the model view gives it its right side). When
/// `params_open` is false it plays the fly-out, as long as it is still called.
pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let now = ui.input(|i| i.time);
    let ctx = ui.ctx().clone();
    let open = app.editor.model.params_open;
    let mut st = std::mem::take(&mut app.editor.model.params);
    let kind = project.model;
    if st.project != Some(project.id) || st.kind != Some(kind) {
        st.load(project.id, kind, now);
    }
    let locked = project.working;
    // Screenshot scenes hold the range check at "Checking ranges…", as the reference shows.
    let frozen = app.editor.scene.is_some();

    // `transition:fly={{ x: 14, duration: 220, easing: cubicOut }}`, in and out:
    // translateX((1 - t) * 14px) and opacity t.
    let k = tween_mount(&ctx, sid("params-fly"), if open { 1.0 } else { 0.0 }, 0.22, Ease::CubicOut, Some(0.0));
    st.vis = k;
    if k <= 0.0 && !open {
        app.editor.model.params = st;
        return;
    }

    // The model's background shows around the panel (`.model { background: var(--viewer-bg) }`),
    // right of the workspace (which `workspace()` eases).
    let pass = ctx.cumulative_pass_nr();
    let model = ui.max_rect();
    let ws_right = st.ws.filter(|w| w.1 + 1 >= pass).map(|w| w.0).unwrap_or(rect.left() - 14.0);
    let strip = Rect::from_min_max(pos2(ws_right, rect.top()), rect.max);
    if strip.width() > 0.0 {
        viewer_bg(ui.painter(), &t, model, strip.intersect(model));
    }

    // `.params`: top/right/bottom 14px, `--panel-width` wide.
    let panel = Rect::from_min_max(pos2(rect.left() - 14.0, rect.top() + 14.0), pos2(rect.right() - 14.0, rect.bottom() - 14.0))
        .translate(vec2(14.0 * (1.0 - k), 0.0));
    let c = Ctx { t, control_bg: if t.dark { t.accent_bg } else { t.bg2 }, focus_border: if t.dark { t.muted } else { t.line2 } };

    // `--shadow`; the part spilling over the 3D view goes on a layer above it.
    let sh = faded(t.shadow(), ui.opacity() * k);
    // CSS draws no shadow under the (translucent) box itself: paint it in strips around it.
    let clip = ui.clip_rect();
    let spill = Rect::from_min_max(model.min, pos2(panel.left(), model.bottom())).intersect(clip);
    let over = ctx.layer_painter(LayerId::new(Order::Middle, sid("params-shadow"))).with_clip_rect(spill);
    widgets::shadows(&over, panel, cr(18.0), &sh);
    for strip in [
        Rect::from_min_max(pos2(panel.right(), model.top()), model.max),
        Rect::from_min_max(pos2(panel.left(), model.top()), pos2(panel.right(), panel.top())),
        Rect::from_min_max(pos2(panel.left(), panel.bottom()), pos2(panel.right(), model.bottom())),
    ] {
        widgets::shadows(&ui.painter().with_clip_rect(strip.intersect(clip)), panel, cr(18.0), &sh);
    }

    let mut pui = ui.new_child(egui::UiBuilder::new().max_rect(panel).id_salt("params-panel"));
    pui.set_clip_rect(panel.intersect(ui.clip_rect()));
    pui.set_opacity(k);
    // Swallow clicks and drags on the panel so they don't reach the viewport
    // (nor its grab cursor) while it slides over it.
    pui.interact(panel, sid("params-bg"), Sense::click_and_drag());
    let close = body(app, &mut pui, &mut st, &c, panel, now, locked, frozen);
    pui.painter().rect_stroke(panel, cr(18.0), Stroke::new(1.0, t.line), StrokeKind::Inside);

    app.editor.model.params = st;
    if close && open {
        app.editor.model.params_open = false;
    }
}

/// Advance the fake rebuild, range check and range narrowing.
fn tick(ui: &Ui, st: &mut ParamsState, now: f64, frozen: bool) {
    st.finish_busy(now);
    if let Some(b) = &st.busy {
        wake_at(ui.ctx(), now, b.until);
    }
    if let Some(from) = st.sweep_from {
        if !frozen {
            wake_at(ui.ctx(), now, from + 6.0);
        }
        if !frozen && now - from > 6.0 {
            st.sweep_from = None;
            let mut m = HashMap::new();
            for p in st.params.iter().filter(|p| p.editable() && p.min.is_some() && p.max.is_some()) {
                m.insert(p.name.clone(), Check { safe: None, below: None, above: None });
            }
            for f in st.kind.and_then(design).map(|d| d.findings).unwrap_or_default() {
                m.insert(f.name.into(), Check { safe: Some(f.safe), below: f.below.map(String::from), above: f.above.map(String::from) });
            }
            st.sweep = Some(m);
        }
    }
    if let Some(until) = st.narrowing_until {
        if now >= until {
            // "Limit ranges": rewrite each failing range to what was shown to work.
            st.narrowing_until = None;
            let names: Vec<String> = st.sweep.iter().flat_map(|m| m.iter().filter(|(_, c)| c.safe.is_some()).map(|(n, _)| n.clone())).collect();
            for n in names {
                let ch = st.sweep.as_mut().unwrap().get_mut(&n).unwrap();
                let (lo, hi) = ch.safe.unwrap();
                *ch = Check { safe: None, below: None, above: None };
                if let Some(p) = st.params.iter_mut().find(|p| p.name == n) {
                    p.min = Some(lo);
                    p.max = Some(hi);
                    p.value = clamp(p.value, p);
                }
            }
            recompute(&mut st.params);
        } else {
            wake_at(ui.ctx(), now, until);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn body(app: &mut App, ui: &mut Ui, st: &mut ParamsState, c: &Ctx, panel: Rect, now: f64, locked: bool, frozen: bool) -> bool {
    let t = c.t;
    let p = ui.painter().clone();
    // `--raised` (the old panel also blurred what lies under it: the near-uniform viewer background).
    p.rect_filled(panel, cr(18.0), t.raised);
    let mut close = false;
    tick(ui, st, now, frozen);

    let l = panel.left() + 1.0;
    let r = panel.right() - 1.0;
    // ---- header: padding 12 10 8 14, 26px tall
    let hy = panel.top() + 1.0 + 12.0 + 13.0;
    icons::paint(&p, icons::SLIDERS_HORIZONTAL, pos2(l + 14.0 + 7.0, hy), 14.0, t.text);
    let title = put(&p, pos2(l + 14.0 + 14.0 + 7.0, hy), Align2::LEFT_CENTER, galley(ui, "Parameters", sans(13.0, 650), t.text));
    let editable_count = st.params.iter().filter(|p| p.editable()).count();
    if editable_count > 0 {
        put(&p, pos2(title.right() + 7.0, hy - 1.0), Align2::LEFT_CENTER, galley(ui, editable_count.to_string(), sans(11.0, 400), t.muted));
    }
    let xc = r - 10.0 - 13.0;
    if icon_btn(ui, c, pos2(xc, hy), icons::X, 14.0, true, sid("params-close")).clicked() {
        close = true;
    }
    let can_undo = !st.undo.is_empty() && !locked && st.busy.is_none();
    if icon_btn(ui, c, pos2(xc - 26.0 - 7.0, hy), icons::UNDO2, 14.0, can_undo, sid("params-undo")).clicked() {
        st.undo_last(locked, now);
    }
    let mut y = panel.top() + 1.0 + 12.0 + 26.0 + 8.0;

    // ---- locked: `transition:slide={{ duration: 180, easing: cubicOut }}`, in and out
    let lk = tween_on(ui, sid("params-locked"), locked, 0.18, Ease::CubicOut);
    if lk > 0.0 {
        let h = 27.0;
        let br = Rect::from_min_size(pos2(l + 10.0, y), vec2(r - l - 20.0, h));
        let mut bp = p.with_clip_rect(Rect::from_min_max(br.min, pos2(br.right(), br.top() + h * lk)).intersect(ui.clip_rect()));
        bp.multiply_opacity(slide_opacity(lk));
        bp.rect_filled(br, cr(10.0), c.control_bg);
        icons::paint(&bp, icons::LOCK, pos2(br.left() + 10.0 + 6.0, br.center().y), 12.0, t.muted);
        put(&bp, pos2(br.left() + 10.0 + 12.0 + 6.0, br.center().y), Align2::LEFT_CENTER, galley(ui, "Editing resumes when Panda finishes.", sans(11.5, 400), t.muted));
        y += (h + 6.0) * lk;
    }

    if !st.params.is_empty() {
        // ---- filters: search + part select (`max-width: 46%`, sized to its widest option)
        let fl = l + 12.0;
        let fr = r - 12.0;
        let sel_w = if st.filter_parts.len() > 1 {
            let widest = std::iter::once("All parts")
                .chain(st.filter_parts.iter().map(|(_, l)| *l))
                .map(|s| widgets::text_width(ui, s, sans(12.0, 400)))
                .fold(0.0, f32::max);
            (widest + 33.0).min((fr - fl) * 0.46)
        } else {
            0.0
        };
        let search = Rect::from_min_max(pos2(fl, y), pos2(if sel_w > 0.0 { fr - sel_w - 8.0 } else { fr }, y + 32.0));
        search_box(ui, st, c, search, &mut close);
        if sel_w > 0.0 {
            let sr = Rect::from_min_max(pos2(fr - sel_w, y), pos2(fr, y + 32.0));
            let resp = ui.interact(sr, sid("params-scope"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            p.rect(sr, cr(9.0), t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
            let label = st.scope.and_then(|s| st.filter_parts.iter().find(|(k, _)| *k == s)).map(|(_, l)| *l).unwrap_or("All parts");
            put(&p, pos2(sr.left() + 11.0, sr.center().y), Align2::LEFT_CENTER, galley_elide(ui, label, sans(12.0, 400), t.text, sr.width() - 34.0));
            icons::paint(&p, icons::icon(icons::CHEVRON_DOWN).stroke(2.8), pos2(sr.right() - 10.5, sr.center().y + 0.5), 13.0, t.text);
            if resp.clicked() {
                let mut items = vec![widgets::MenuItem::plain("All parts").checked(st.scope.is_none())];
                for (k, lbl) in &st.filter_parts {
                    items.push(widgets::MenuItem::plain(*lbl).checked(st.scope == Some(*k)));
                }
                app.open_custom_menu(ui.ctx(), "params-scope", items, pos2(sr.right(), sr.bottom() + 4.0), true);
            }
            if let Some(i) = app.take_pick("params-scope") {
                st.scope = if i == 0 { None } else { st.filter_parts.get(i - 1).map(|(k, _)| *k) };
            }
        }
        y += 32.0;

        // ---- range check bar
        let sweeping = st.sweep_from.is_some();
        let broken = st.params.iter().filter(|p| p.editable() && st.checked(p).is_some_and(|c| c.safe.is_some())).count();
        let ranges_checked = st.params.iter().filter(|p| p.editable() && st.checked(p).is_some()).count();
        // `transition:slide={{ duration: 180, easing: cubicOut }}` (margin-top 10 included).
        let rk = tween_on(ui, sid("params-ranges"), sweeping || st.sweep.is_some(), 0.18, Ease::CubicOut);
        if rk > 0.0 {
            let bad = broken > 0 && !sweeping;
            let h = if bad { 34.0 } else { 28.0 };
            let br = Rect::from_min_max(pos2(l + 12.0, y + 10.0 * rk), pos2(r - 12.0, y + 10.0 * rk + h));
            let mut p = p.with_clip_rect(Rect::from_min_max(br.min, pos2(br.right(), br.top() + h * rk)).intersect(ui.clip_rect()));
            p.multiply_opacity(slide_opacity(rk));
            // `.ranges.bad`: background and colour over 150ms (`ease`).
            let badk = tween_on(ui, sid("params-ranges-bad"), bad, 0.15, Ease::Css);
            p.rect_filled(br, cr(10.0), lerp_color(c.control_bg, t.warn_bg, badk));
            let fg = lerp_color(t.muted, t.warn, badk);
            let cy = br.center().y;
            let ix = br.left() + 10.0 + 6.0;
            let tx = ix + 6.0 + 6.0;
            let font = sans(11.5, 400);
            if sweeping {
                widgets::spinner(ui, pos2(ix, cy), 12.0, fg);
                put(&p, pos2(tx, cy), Align2::LEFT_CENTER, galley(ui, "Checking ranges…", font, t.text));
            } else if bad {
                icons::paint(&p, icons::TRIANGLE_ALERT, pos2(ix, cy), 12.0, fg);
                let label = format!("{broken} {}", if broken == 1 { "range failed" } else { "ranges failed" });
                put(&p, pos2(tx, cy), Align2::LEFT_CENTER, galley(ui, label, font, t.text));
                // "Limit ranges" then "Fix with Panda", right-aligned.
                let mut bx = br.right() - 6.0;
                for (i, label) in ["Fix with Panda", "Limit ranges"].iter().enumerate() {
                    let w = widgets::text_width(ui, label, sans(11.0, 600)) + 16.0;
                    let rr = Rect::from_min_max(pos2(bx - w, cy - 11.0), pos2(bx, cy + 11.0));
                    let enabled = !locked && (i == 0 || st.narrowing_until.is_none());
                    let id = sid(("params-rbtn", i));
                    let resp = ui.interact(rr, id, if enabled { Sense::click() } else { Sense::hover() });
                    // box-shadow on hover and `:disabled { opacity: .5 }`, both over 150ms.
                    let h = tween_on(ui, id.with("h"), enabled && resp.hovered(), 0.15, Ease::Css);
                    let a = 0.5 + 0.5 * tween_on(ui, id.with("en"), enabled, 0.15, Ease::Css);
                    if h > 0.0 {
                        widgets::shadows(&p, rr, cr(11.0), &faded(t.shadow_sm(), h * a));
                    }
                    p.rect_filled(rr, cr(11.0), alpha(t.surface, a));
                    put(&p, rr.center(), Align2::CENTER_CENTER, galley(ui, *label, sans(11.0, 600), alpha(t.text, a)));
                    if enabled && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        if i == 0 {
                            app.notify("Asked Panda to make the design work across its stated ranges.".into());
                        } else {
                            st.narrowing_until = Some(now + 1.2);
                        }
                    }
                    bx -= w + 6.0;
                }
            } else if ranges_checked > 0 {
                icons::paint(&p, icons::SHIELD_CHECK, pos2(ix, cy), 12.0, fg);
                let label = format!("{ranges_checked} range{} passed", if ranges_checked == 1 { "" } else { "s" });
                put(&p, pos2(tx, cy), Align2::LEFT_CENTER, galley(ui, label, font, t.text));
            }
            y = br.top() + h * rk;
        }
    }

    // ---- footer: the rebuild's progress and outcome, `transition:slide={{ duration: 180 }}`
    let foot_on = st.busy.is_some() || st.result.is_some();
    let fk = tween_on(ui, sid("params-foot"), foot_on, 0.18, Ease::CubicOut);
    let list_bottom = panel.bottom() - 1.0 - 34.0 * fk;
    if fk > 0.0 {
        let mut fp = p.with_clip_rect(Rect::from_min_max(pos2(l, list_bottom), pos2(r, panel.bottom())).intersect(ui.clip_rect()));
        fp.multiply_opacity(slide_opacity(fk));
        widgets::hline(&fp, l, r, list_bottom + 0.5, t.line);
        let cy = list_bottom + 17.0;
        let ix = l + 12.0 + 6.5;
        let tx = ix + 6.5 + 7.0;
        let font = sans(11.5, 400);
        if let Some(b) = &st.busy {
            widgets::spinner(ui, pos2(ix, cy), 13.0, t.ok);
            let parts = if b.parts.is_empty() { String::new() } else { format!(" {}", st.part_names(&b.parts)) };
            put(&fp, pos2(tx, cy), Align2::LEFT_CENTER, galley_elide(ui, &format!("Rebuilding{parts}…"), font, t.text, r - 12.0 - tx));
        } else if let Some(o) = &st.result {
            let bad = !o.failing.is_empty();
            // `footer.bad` turns the icon's colour over 150ms.
            let bk = tween_on(ui, sid("params-foot-bad"), bad, 0.15, Ease::Css);
            icons::paint(&fp, if bad { icons::CIRCLE_ALERT } else { icons::CIRCLE_CHECK }, pos2(ix, cy), 13.0, lerp_color(t.ok, t.warn, bk));
            let mut msg = if o.rebuilt.is_empty() { "Rebuilt".to_string() } else { format!("Rebuilt {}", st.part_names(&o.rebuilt)) };
            msg += &format!(" in {:.1} s", o.seconds);
            if o.total_checks > 0 {
                if bad {
                    let n = o.failing.len();
                    msg += &format!(" · {n} check{} fail: {}", if n == 1 { "" } else { "s" }, o.failing[0]);
                } else {
                    msg += &format!(" · all {} checks pass", o.total_checks);
                }
            }
            put(&fp, pos2(tx, cy), Align2::LEFT_CENTER, galley_elide(ui, &msg, font, t.text, r - 12.0 - tx));
        }
    }

    // ---- the list
    let list = Rect::from_min_max(pos2(l, y), pos2(r, list_bottom));
    // `.list { onpointerleave: hover(null) }`.
    let inside = ui.rect_contains_pointer(list);
    if st.in_list && !inside {
        st.focus = None;
    }
    st.in_list = inside;
    let mut lui = widgets::child(ui, list, "params-list");
    egui::ScrollArea::vertical().id_salt("params-scroll").auto_shrink([false, false]).show(&mut lui, |ui| {
        list_contents(app, ui, st, c, list, now, locked);
    });

    // Ctrl+Z undoes the last change when no field is being typed in.
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    if !typing && can_undo && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)) {
        st.undo_last(locked, now);
    }
    close
}

fn search_box(ui: &mut Ui, st: &mut ParamsState, c: &Ctx, rect: Rect, close: &mut bool) {
    let t = c.t;
    let p = ui.painter().clone();
    let id = sid("params-search");
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    p.rect_filled(rect, cr(10.0), c.control_bg);
    let fk = tween_on(ui, id.with("f"), focused, 0.15, Ease::Css);
    if fk > 0.0 {
        // `.search:focus-within { box-shadow: 0 0 0 1px var(--focus-border) }`, 150ms
        p.rect_stroke(rect.expand(1.0), cr(11.0), Stroke::new(1.0, alpha(c.focus_border, fk)), StrokeKind::Inside);
    }
    icons::paint(&p, icons::SEARCH, pos2(rect.left() + 10.0 + 7.0, rect.center().y), 14.0, t.muted);
    let clear_w = if st.query.is_empty() { 0.0 } else { 12.0 + 7.0 };
    let ir = Rect::from_min_max(pos2(rect.left() + 10.0 + 14.0 + 7.0, rect.top()), pos2(rect.right() - 8.0 - clear_w, rect.bottom()));
    let esc = focused && ui.input(|i| i.key_pressed(Key::Escape));
    let edit = egui::TextEdit::singleline(&mut st.query)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(sans(12.5, 400))
        .text_color(t.text)
        .hint_text(egui::RichText::new("Search").font(sans(12.5, 400)).color(t.muted))
        .align(Align2::LEFT_CENTER)
        .margin(egui::Margin::ZERO);
    ui.put(ir, edit);
    if esc {
        if st.query.is_empty() {
            *close = true;
        } else {
            st.query.clear();
        }
    }
    if !st.query.is_empty() {
        let cc = pos2(rect.right() - 8.0 - 6.0, rect.center().y);
        let resp = ui.interact(Rect::from_center_size(cc, vec2(16.0, 16.0)), id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        icons::paint(&p, icons::X, cc, 12.0, t.muted);
        if resp.clicked() {
            st.query.clear();
        }
    }
}

/// Lay out and draw the groups inside the scroll area.
fn list_contents(app: &mut App, ui: &mut Ui, st: &mut ParamsState, c: &Ctx, list: Rect, now: f64, locked: bool) {
    let t = c.t;
    let top = ui.max_rect().top();
    // `.list { padding: 6px 6px 10px }`
    let left = list.left() + 6.0;
    let right = list.right() - 6.0;
    let mut y = top + 6.0;
    let p = ui.painter().clone();

    if st.params.is_empty() {
        let x = left + 12.0;
        y += 18.0;
        let g = galley(ui, "This design has no adjustable dimensions yet.", sans(12.5, 400), t.muted);
        let h = g.size().y;
        put(&p, pos2(x, y), Align2::LEFT_TOP, g);
        y += h + 10.0;
        let label = "Ask Panda to add them";
        let w = 12.0 + 13.0 + 6.0 + widgets::text_width(ui, label, sans(12.0, 600)) + 12.0;
        let br = Rect::from_min_size(pos2(x, y), vec2(w, 30.0));
        let resp = ui.interact(br, sid("params-ask"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        // `.ask` has no hover style.
        p.rect_filled(br, cr(15.0), t.accent);
        icons::paint(&p, icons::SPARKLES, pos2(br.left() + 12.0 + 6.5, br.center().y), 13.0, t.on_accent);
        put(&p, pos2(br.left() + 12.0 + 13.0 + 6.0, br.center().y), Align2::LEFT_CENTER, galley(ui, label, sans(12.0, 600), t.on_accent));
        if resp.clicked() {
            app.notify("Asked Panda to move the key dimensions into params.py.".into());
        }
        ui.allocate_rect(Rect::from_min_max(pos2(left, top), pos2(right, br.bottom() + 18.0)), Sense::hover());
        return;
    }

    let words: Vec<String> = st.query.trim().to_lowercase().split_whitespace().map(String::from).collect();
    let matches = |p: &Param| {
        let hay = format!("{} {} {} {}", p.label, p.name, p.description, p.group).to_lowercase();
        words.iter().all(|w| hay.contains(w.as_str()))
    };
    let visible: Vec<Param> = st.params.iter().filter(|p| st.in_scope(p) && (words.is_empty() || matches(p))).cloned().collect();
    if visible.is_empty() {
        let g = galley(ui, format!("No parameters match “{}”.", st.query), sans(12.5, 400), t.muted);
        put(&p, pos2(left + 12.0, y + 18.0), Align2::LEFT_TOP, g);
        ui.allocate_rect(Rect::from_min_max(pos2(left, top), pos2(right, y + 60.0)), Sense::hover());
        return;
    }
    let mut groups: Vec<(String, Vec<Param>)> = vec![];
    for p in visible {
        match groups.iter_mut().find(|(g, _)| *g == p.group) {
            Some((_, v)) => v.push(p),
            None => groups.push((p.group.clone(), vec![p])),
        }
    }
    let flat = !words.is_empty();
    let ng = groups.len();
    let mut pending: Vec<(String, f64)> = vec![];
    let mut focus_next: Option<String> = None;

    for (gi, (gname, gparams)) in groups.iter().enumerate() {
        if gi > 0 {
            // `.group + .group { border-top: 1px solid var(--line) }`
            widgets::hline(&p, left, right, y + 0.5, t.line);
            y += 1.0;
        }
        let is_open = flat || st.open.contains(gname) || ng == 1;
        let editable: Vec<&Param> = gparams.iter().filter(|p| p.editable()).collect();
        let derived: Vec<&Param> = gparams.iter().filter(|p| !p.editable()).collect();
        let changed = editable.iter().filter(|p| st.is_edited(p)).count();
        // ---- `.ghead`
        if ng > 1 || flat {
            let h = if flat { 24.0 } else { 40.0 };
            let hr = Rect::from_min_max(pos2(left, y), pos2(right, y + h));
            let id = sid(("params-ghead", gname));
            let resp = ui.interact(hr, id, if flat { Sense::hover() } else { Sense::click() });
            // `.ghead:hover:not(:disabled)`: background over 150ms (`ease`).
            let hk = tween_on(ui, id.with("h"), !flat && resp.hovered(), 0.15, Ease::Css);
            if hk > 0.0 {
                p.rect_filled(hr, cr(9.0), alpha(c.control_bg, hk));
            }
            let cy = hr.center().y;
            let mut x = hr.left() + if flat { 8.0 } else { 6.0 };
            if !flat {
                // `.chev { transition: transform 0.18s var(--ease) }`, rotate(90deg) when open.
                let ok = tween_on(ui, id.with("chev"), is_open, 0.18, Ease::Var);
                icons::paint_rotated(&p, icons::CHEVRON_RIGHT, pos2(x + 6.5, cy), 13.0, t.muted, ok * FRAC_PI_2);
                x += 13.0 + 4.0;
            }
            // `.gmeta`: "• 2 changed · 7"
            let meta_font = sans(11.0, 500);
            let mut mx = hr.right() - 10.0;
            let mg = galley(ui, editable.len().to_string(), meta_font.clone(), t.muted);
            mx -= mg.size().x;
            put(&p, pos2(mx, cy), Align2::LEFT_CENTER, mg);
            if changed > 0 {
                let cg = galley(ui, format!("{changed} changed · "), meta_font, t.muted);
                mx -= cg.size().x;
                put(&p, pos2(mx, cy), Align2::LEFT_CENTER, cg);
                mx -= 4.0 + 3.0;
                p.circle_filled(pos2(mx, cy), 3.0, t.accent);
                mx -= 3.0;
            }
            let (font, color) = if flat { (sans(11.0, 500), t.muted) } else { (sans(12.0, 600), t.text) };
            put(&p, pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, gname, font, color, (mx - 4.0 - x).max(10.0)));
            if !flat && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !st.open.remove(gname) {
                st.open.insert(gname.clone());
            }
            y += h;
        }
        // ---- `.rows`: `transition:slide={{ duration: 200, easing: cubicOut }}`, in and out
        // (also when a search opens a folded section).
        let ok = tween_on(ui, sid(("params-gopen", gname)), is_open, 0.2, Ease::CubicOut);
        if ok <= 0.0 {
            continue;
        }
        let rows_top = y;
        let full = rows_height(ui, st, &editable, &derived, gname, flat, right - left);
        let vis = Rect::from_min_max(pos2(list.left(), rows_top), pos2(list.right(), rows_top + full * ok));
        let mut rui = widgets::child(ui, vis, ("params-rows", gname));
        rui.multiply_opacity(slide_opacity(ok));
        let mut ry = rows_top + 2.0;
        for prm in &editable {
            ry = editable_row(&mut rui, st, c, prm, left, right, ry, locked, &mut pending, &mut focus_next);
        }
        if !derived.is_empty() {
            let shown = st.derived_shown.contains(gname) || flat;
            // `transition:slide={{ duration: 200, easing: cubicOut }}`
            let dk = tween_on(ui, sid(("params-derived", gname)), shown, 0.2, Ease::CubicOut);
            if dk > 0.0 {
                let dh = derived.len() as f32 * 38.0;
                let dclip = Rect::from_min_max(pos2(list.left(), ry), pos2(list.right(), ry + dh * dk)).intersect(rui.clip_rect());
                let mut dp = rui.painter().with_clip_rect(dclip);
                dp.multiply_opacity(slide_opacity(dk));
                for prm in &derived {
                    if rui.ctx().pointer_hover_pos().is_some_and(|q| dclip.contains(q) && q.y >= ry && q.y < ry + 38.0) {
                        st.focus = st.shapes.get(&prm.name).filter(|v| !v.is_empty()).cloned();
                    }
                    derived_row(&rui, &dp, c, prm, left, right, ry, dclip);
                    ry += 38.0;
                }
                ry -= dh * (1.0 - dk);
            }
            if !flat {
                // `.more`: "Show 3 calculated values"
                let n = derived.len();
                let label = format!("{} {n} calculated value{}", if shown { "Hide" } else { "Show" }, if n == 1 { "" } else { "s" });
                let g = galley(&rui, &label, sans(11.5, 400), t.muted);
                let mr = Rect::from_min_size(pos2(left + 10.0, ry + 2.0), g.size());
                let resp = rui.interact(mr, sid(("params-more", gname)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                let col = lerp_color(t.muted, t.text, tween_on(&rui, sid(("params-more-h", gname)), resp.hovered(), 0.15, Ease::Css));
                put(rui.painter(), mr.min, Align2::LEFT_TOP, galley(&rui, &label, sans(11.5, 400), col));
                if resp.hovered() {
                    rui.painter().hline(mr.x_range(), mr.bottom() - 1.5, Stroke::new(1.0, col));
                }
                if resp.clicked() && !st.derived_shown.remove(gname) {
                    st.derived_shown.insert(gname.clone());
                }
            }
        }
        y = rows_top + full * ok;
    }
    y += 10.0;
    ui.allocate_rect(Rect::from_min_max(pos2(left, top), pos2(right, y)), Sense::hover());

    if !pending.is_empty() {
        st.commit(pending, true, locked, now);
    }
    if let Some(n) = focus_next {
        ui.ctx().memory_mut(|m| m.request_focus(sid(("param-field", n))));
    }
}

/// `.safe`: "Tested range 10–26 mm" under a value the range check found limits for.
fn safe_line(st: &ParamsState, p: &Param) -> Option<String> {
    let (a, b) = st.checked(p)?.safe?;
    if st.limit_for(p, st.current(p)).is_some() {
        return None;
    }
    Some(format!("Tested range {}–{} {}", fmt(a, p), fmt(b, p), p.unit))
}

/// `.why`: where the current value stops working.
fn why_line(st: &ParamsState, p: &Param) -> Option<String> {
    let (side, at, why) = st.limit_for(p, st.current(p))?;
    let unit = if p.unit.is_empty() { String::new() } else { format!(" {}", p.unit) };
    Some(format!("Fails {side} {}{unit}: {why}", fmt(at, p)))
}

/// The `.why` line's `transition:slide={{ duration: 160 }}` (cubicOut) and its
/// text, kept from the last frame it showed while it slides out.
fn why_slide(ui: &Ui, st: &ParamsState, p: &Param) -> (f32, Option<String>) {
    let now = why_line(st, p);
    let k = tween_on(ui, sid(("param-why", &p.name)), now.is_some(), 0.16, Ease::CubicOut);
    (k, now.or_else(|| st.why_cache.get(&p.name).cloned()))
}

fn rows_height(ui: &Ui, st: &ParamsState, editable: &[&Param], derived: &[&Param], gname: &str, flat: bool, w: f32) -> f32 {
    let mut h = 2.0;
    for p in editable {
        h += 38.0;
        if let Some(s) = safe_line(st, p) {
            h += galley(ui, s, sans(11.5, 400), Color32::WHITE).size().y + 6.0;
        }
        let (wk, why) = why_slide(ui, st, p);
        if let Some(s) = why.filter(|_| wk > 0.0) {
            h += (galley_lh(ui, &s, sans(11.0, 400), Color32::WHITE, w - 20.0, 14.85, usize::MAX).size().y + 2.0) * wk;
        }
    }
    if !derived.is_empty() {
        let shown = st.derived_shown.contains(gname) || flat;
        let dk = tween_on(ui, sid(("params-derived", gname)), shown, 0.2, Ease::CubicOut);
        h += derived.len() as f32 * 38.0 * dk;
        if !flat {
            h += 2.0 + galley(ui, "Show", sans(11.5, 400), Color32::WHITE).size().y + 2.0;
        }
    }
    h + 4.0
}

#[allow(clippy::too_many_arguments)]
fn editable_row(
    ui: &mut Ui,
    st: &mut ParamsState,
    c: &Ctx,
    prm: &Param,
    left: f32,
    right: f32,
    y: f32,
    locked: bool,
    pending: &mut Vec<(String, f64)>,
    focus_next: &mut Option<String>,
) -> f32 {
    let t = c.t;
    let p = ui.painter().clone();
    let row = Rect::from_min_max(pos2(left, y), pos2(right, y + 38.0));
    let name = prm.name.clone();
    let rid = sid(("param-row", &name));
    let fid = sid(("param-field", &name));
    let field_focused = ui.ctx().memory(|m| m.has_focus(fid));
    let hovered_row = ui.rect_contains_pointer(row);
    if hovered_row {
        // `onpointerenter={() => hover(p)}`: fade the parts it doesn't shape.
        st.focus = st.shapes.get(&name).filter(|v| !v.is_empty()).cloned();
    }
    // `.row:hover { background: var(--accent-bg) }`, 150ms `ease`
    let hk = tween_on(ui, rid.with("h"), hovered_row, 0.15, Ease::Css);
    if hk > 0.0 {
        p.rect_filled(row, cr(9.0), alpha(t.accent_bg, hk));
    }
    // grid: minmax(0, 1fr) 36% 22px, gap 6, padding 0 4 0 10
    let inner_l = row.left() + 10.0;
    let inner_r = row.right() - 4.0;
    let field_w = (inner_r - inner_l) * 0.36;
    let reset_l = inner_r - 22.0;
    let cy = row.center().y;
    let field = Rect::from_min_max(pos2(reset_l - 6.0 - field_w, cy - 14.5), pos2(reset_l - 6.0, cy + 14.5));
    let name_r = Rect::from_min_max(pos2(inner_l, row.top()), pos2(field.left() - 6.0, row.bottom()));
    let is_edited = st.is_edited(prm);
    let working = st.busy.as_ref().is_some_and(|b| b.names.contains(&name));
    let check = st.checked(prm).cloned();
    let limit = st.limit_for(prm, st.current(prm));

    // ---- `.name`: drag sideways to scrub, click to type
    let sresp = ui.interact(name_r, rid.with("scrub"), Sense::click_and_drag());
    if !locked {
        if sresp.hovered() || sresp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if sresp.drag_started() {
            st.scrub = Some(Scrub { name: name.clone(), start: prm.value, moved: false });
        }
        if sresp.dragged() {
            if let Some(s) = st.scrub.as_mut().filter(|s| s.name == name) {
                let dx = sresp.total_drag_delta().map(|d| d.x as f64).unwrap_or(0.0);
                if s.moved || dx.abs() >= 3.0 {
                    s.moved = true;
                    let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
                    let step = step_of(prm);
                    let per = if shift { 10.0 } else if alt { 0.1 } else { 1.0 } * step / if prm.integer { 8.0 } else { 4.0 };
                    let v = clamp(s.start + ((dx * per) / step).round() * step, prm);
                    st.drafts.insert(name.clone(), fmt(v, prm));
                }
            }
        }
        if sresp.drag_stopped() {
            if let Some(s) = st.scrub.take() {
                if s.moved {
                    if let Some(v) = st.drafts.get(&name).map(|d| num(d)) {
                        pending.push((name.clone(), v));
                    }
                } else {
                    *focus_next = Some(name.clone());
                }
            }
        }
        if sresp.clicked() {
            *focus_next = Some(name.clone());
        }
    }
    let mut x = inner_l;
    if is_edited {
        p.circle_filled(pos2(x + 3.0, cy), 3.0, t.accent);
        x += 6.0 + 6.0;
    }
    let warn_w = if check.as_ref().is_some_and(|c| c.safe.is_some()) { 11.0 + 6.0 } else { 0.0 };
    let lg = galley_elide(ui, &prm.label, sans(12.5, 400), t.text, (name_r.right() - x - warn_w).max(10.0));
    let lw = lg.size().x;
    put(&p, pos2(x, cy), Align2::LEFT_CENTER, lg);
    if warn_w > 0.0 {
        icons::paint(&p, icons::TRIANGLE_ALERT, pos2(x + lw + 6.0 + 5.5, cy), 11.0, t.warn);
    }

    // ---- `.field`
    let draft = st.drafts.get(&name).cloned();
    let invalid = draft.as_ref().is_some_and(|d| num(d).is_nan());
    // `.field { transition: border-color 0.15s, background 0.15s }` across focus,
    // `.invalid`, `.row.risky` and `.row.working` (which win over focus, as in the CSS).
    let fk = tween_on(ui, fid.with("f"), field_focused, 0.15, Ease::Css);
    let wk = tween_on(ui, fid.with("working"), working, 0.15, Ease::Css);
    let rk = tween_on(ui, fid.with("risky"), limit.is_some(), 0.15, Ease::Css);
    let ik = tween_on(ui, fid.with("invalid"), invalid, 0.15, Ease::Css);
    let bg = lerp_color(lerp_color(c.control_bg, t.surface, fk), t.bg3, wk);
    let border = lerp_color(lerp_color(alpha(c.focus_border, fk), mix(t.warn, 0.6, Color32::TRANSPARENT), rk), t.warn, ik);
    p.rect(field, cr(8.0), bg, Stroke::new(1.0, border), StrokeKind::Inside);
    let mut fx = field.right() - 1.0 - 8.0;
    if working {
        widgets::spinner(ui, pos2(fx - 6.0, cy), 12.0, t.text);
        fx -= 12.0 + 4.0;
    }
    if !prm.unit.is_empty() {
        let ug = galley(ui, &prm.unit, sans(11.0, 400), t.muted);
        let uw = ug.size().x;
        put(&p, pos2(fx, cy + 0.5), Align2::RIGHT_CENTER, ug);
        fx -= uw + 4.0;
    }
    let ir = Rect::from_min_max(pos2(field.left() + 1.0 + 8.0, field.top() + 1.0), pos2(fx, field.bottom() - 1.0));
    let mut text = draft.unwrap_or_else(|| fmt(prm.value, prm));
    // While typing: Escape drops the draft, arrows step (Shift ×10, Alt ×0.1).
    let (esc, up, down, shift, alt) = if field_focused {
        ui.input_mut(|i| {
            let mut key = |k: Key| {
                [egui::Modifiers::NONE, egui::Modifiers::SHIFT, egui::Modifiers::ALT].iter().any(|m| i.consume_key(*m, k))
            };
            let up = key(Key::ArrowUp);
            let down = key(Key::ArrowDown);
            (i.key_pressed(Key::Escape), up, down, i.modifiers.shift, i.modifiers.alt)
        })
    } else {
        (false, false, false, false, false)
    };
    if up || down {
        let k = if shift { 10.0 } else if alt { 0.1 } else { 1.0 } * step_of(prm) * if up { 1.0 } else { -1.0 };
        let base = num(&text);
        let v = clamp(if base.is_nan() { prm.value } else { base } + k, prm);
        text = fmt(v, prm);
        st.drafts.insert(name.clone(), text.clone());
    }
    let edit = egui::TextEdit::singleline(&mut text)
        .id(fid)
        .frame(egui::Frame::NONE)
        .font(mono(12.0, 400))
        .text_color(if locked { t.muted } else { t.text })
        .align(Align2::RIGHT_CENTER)
        .interactive(!locked)
        .margin(egui::Margin::ZERO);
    let resp = ui.put(ir, edit);
    if resp.gained_focus() {
        // `onfocus: select()`
        if let Some(mut s) = egui::text_edit::TextEditState::load(ui.ctx(), fid) {
            let n = text.chars().count();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
            s.store(ui.ctx(), fid);
        }
    }
    if resp.changed() {
        st.drafts.insert(name.clone(), text.clone());
    }
    if resp.lost_focus() {
        if esc {
            st.drafts.remove(&name);
        } else if let Some(d) = st.drafts.get(&name).cloned() {
            let v = num(&d);
            if v.is_nan() {
                st.drafts.remove(&name);
            } else {
                pending.push((name.clone(), clamp(v, prm)));
            }
        }
    }

    // ---- `.reset`
    if is_edited && !locked {
        let rc = pos2(reset_l + 11.0, cy);
        let rr = Rect::from_center_size(rc, vec2(22.0, 22.0));
        let resp = ui.interact(rr, rid.with("reset"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let h = tween_on(ui, rid.with("reset-h"), resp.hovered(), 0.15, Ease::Css);
        if h > 0.0 {
            p.rect_filled(rr, cr(7.0), alpha(c.control_bg, h));
        }
        // `.reset svg { animation: state-in 160ms var(--ease) }`: from opacity 0, 3px lower.
        let born = tween_mount(ui.ctx(), rid.with("reset-in"), 1.0, 0.16, Ease::Var, Some(0.0));
        icons::paint(&p, icons::ROTATE_CCW, rc + vec2(0.0, 3.0 * (1.0 - born)), 11.0, alpha(lerp_color(t.muted, t.text, h), born));
        if resp.clicked() {
            if let Some(w) = st.edited.get(&name) {
                pending.push((name.clone(), *w));
            }
        }
    }

    // ---- `.track`: on hover/focus, or always once the range check found a limit
    if let (Some(lo), Some(hi)) = (prm.min, prm.max) {
        if hi > lo {
            // `.track { opacity: 0; transition: opacity 0.15s }`, 1 on row hover/focus or `.shown`.
            let shown = check.as_ref().is_some_and(|c| c.safe.is_some());
            let tk = tween_on(ui, rid.with("track"), shown || hovered_row || field_focused, 0.15, Ease::Css);
            // `.fill { transition: width 100ms linear }`, none while the row is pressed (scrubbing).
            let target = ((clamp(st.current(prm), prm) - lo) / (hi - lo)) as f32;
            let active = ui.input(|i| i.pointer.primary_down() && i.pointer.press_origin().is_some_and(|o| row.contains(o)));
            if active {
                snap(ui.ctx(), rid.with("fill"), target);
            }
            let f = tween(ui.ctx(), rid.with("fill"), target, 0.1, Ease::Linear);
            if tk > 0.0 {
                let tr = Rect::from_min_max(pos2(row.left() + 10.0, row.bottom() - 4.0), pos2(row.right() - 32.0, row.bottom() - 2.0));
                p.rect_filled(tr, cr(1.0), alpha(t.line, tk));
                for (a, b) in st.bad_zones(prm) {
                    let zr = Rect::from_min_max(pos2(tr.left() + tr.width() * a, tr.top()), pos2(tr.left() + tr.width() * b, tr.bottom()));
                    p.rect_filled(zr, cr(1.0), alpha(t.warn, 0.55 * tk));
                }
                if f > 0.0 {
                    let fr = Rect::from_min_max(tr.min, pos2(tr.left() + tr.width() * f, tr.bottom()));
                    p.rect_filled(fr, cr(1.0), alpha(t.muted, tk));
                }
            }
        }
    }
    let mut y = row.bottom();
    if let Some(s) = safe_line(st, prm) {
        let g = galley(ui, s, sans(11.5, 400), t.text2);
        let h = g.size().y;
        put(&p, pos2(row.left() + 10.0, y), Align2::LEFT_TOP, g);
        y += h + 6.0;
    }
    let (wk, why) = why_slide(ui, st, prm);
    if let Some(s) = why_line(st, prm) {
        st.why_cache.insert(name.clone(), s);
    }
    if let Some(s) = why.filter(|_| wk > 0.0) {
        let g = galley_lh(ui, &s, sans(11.0, 400), t.warn, right - left - 20.0, 14.85, usize::MAX);
        let h = g.size().y + 2.0;
        // Slides with its margins (-2px top, 4px bottom), clipped, fading in its first 5%.
        let mut wp = p.with_clip_rect(Rect::from_min_max(pos2(row.left(), y), pos2(row.right(), y + h * wk)).intersect(ui.clip_rect()));
        wp.multiply_opacity(slide_opacity(wk));
        put(&wp, pos2(row.left() + 10.0, y - 2.0 * wk), Align2::LEFT_TOP, g);
        y += h * wk;
    }
    y
}

/// `.row.derived`: a calculated value, muted, no field background.
#[allow(clippy::too_many_arguments)]
fn derived_row(ui: &Ui, p: &egui::Painter, c: &Ctx, prm: &Param, left: f32, right: f32, y: f32, clip: Rect) {
    let t = c.t;
    let row = Rect::from_min_max(pos2(left, y), pos2(right, y + 38.0));
    let hovered = ui.ctx().pointer_hover_pos().is_some_and(|q| row.contains(q) && clip.contains(q));
    let hk = tween_on(ui, sid(("param-drow", &prm.name)), hovered, 0.15, Ease::Css);
    if hk > 0.0 {
        p.rect_filled(row, cr(9.0), alpha(t.accent_bg, hk));
    }
    let inner_l = row.left() + 10.0;
    let inner_r = row.right() - 4.0;
    let field_w = (inner_r - inner_l) * 0.36;
    let field_r = inner_r - 22.0 - 6.0;
    let cy = row.center().y;
    let mut fx = field_r - 1.0 - 8.0;
    if !prm.unit.is_empty() {
        let ug = galley(ui, &prm.unit, sans(11.0, 400), t.muted);
        let uw = ug.size().x;
        put(p, pos2(fx, cy + 0.5), Align2::RIGHT_CENTER, ug);
        fx -= uw + 4.0;
    }
    put(p, pos2(fx, cy), Align2::RIGHT_CENTER, galley(ui, fmt(prm.value, prm), mono(12.0, 400), t.muted));
    let name_w = field_r - field_w - 6.0 - inner_l;
    put(p, pos2(inner_l, cy), Align2::LEFT_CENTER, galley_elide(ui, &prm.label, sans(12.5, 400), t.muted, name_w));
}
