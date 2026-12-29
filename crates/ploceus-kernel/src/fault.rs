//! What went wrong in a kernel operation, as data: the structured record every
//! [`crate::KernelError`] carries beside its sentence.
//!
//! The sentence (`KernelError::message`) is for people; callers never read it to decide what
//! to do. They read the [`Fault`]: the operation that failed ([`Op`]), the stage of it that
//! found the failure ([`Stage`]), what kind of failure it is ([`Kind`]), the faces and edges
//! involved with their surface types ([`Entity`]), the numbers that decided it (gaps,
//! tolerances, widths, sizes), the consequence (what would have been wrong with the result)
//! and the place. The record is made where the failure is detected and kept through every
//! layer above it; an outer operation adds itself to [`Fault::within`] and never rewrites the
//! rest.
//!
//! [`Fault::signature`] (op, stage, kind and the kinds of the entities) is what stays the same
//! when a failure is reproduced on a smaller design: `ploceus reduce` keeps it, and a replayed
//! fixture compares against it. [`Fault::to_json`] is `failure.json` in a failure snapshot.

use crate::topo::{Body, EdgeId, FaceId, Tag};
use ploceus_geom::{Surface, Vec2, Vec3};

/// The kernel operation a failure belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Op {
    #[default]
    Unknown,
    Union,
    Subtract,
    Intersect,
    Imprint,
    Fillet,
    Chamfer,
    FullRound,
    Shell,
    Offset,
    Draft,
    Extrude,
    Revolve,
    Sweep,
    Loft,
    Deform,
    Import,
    Polyhedron,
    Text,
    Gear,
}

impl Op {
    pub fn name(self) -> &'static str {
        match self {
            Op::Unknown => "unknown",
            Op::Union => "union",
            Op::Subtract => "subtract",
            Op::Intersect => "intersect",
            Op::Imprint => "imprint",
            Op::Fillet => "fillet",
            Op::Chamfer => "chamfer",
            Op::FullRound => "full-round",
            Op::Shell => "shell",
            Op::Offset => "offset",
            Op::Draft => "draft",
            Op::Extrude => "extrude",
            Op::Revolve => "revolve",
            Op::Sweep => "sweep",
            Op::Loft => "loft",
            Op::Deform => "deform",
            Op::Import => "import",
            Op::Polyhedron => "polyhedron",
            Op::Text => "text",
            Op::Gear => "gear",
        }
    }
    pub fn from_name(s: &str) -> Op {
        ALL_OPS.iter().copied().find(|o| o.name() == s).unwrap_or(Op::Unknown)
    }
    pub fn of_bool(op: crate::BoolOp) -> Op {
        match op {
            crate::BoolOp::Union => Op::Union,
            crate::BoolOp::Subtract => Op::Subtract,
            crate::BoolOp::Intersect => Op::Intersect,
        }
    }
    pub fn of_blend(k: crate::BlendKind) -> Op {
        match k {
            crate::BlendKind::Fillet => Op::Fillet,
            crate::BlendKind::Chamfer => Op::Chamfer,
        }
    }
}

const ALL_OPS: [Op; 20] = [
    Op::Unknown,
    Op::Union,
    Op::Subtract,
    Op::Intersect,
    Op::Imprint,
    Op::Fillet,
    Op::Chamfer,
    Op::FullRound,
    Op::Shell,
    Op::Offset,
    Op::Draft,
    Op::Extrude,
    Op::Revolve,
    Op::Sweep,
    Op::Loft,
    Op::Deform,
    Op::Import,
    Op::Polyhedron,
    Op::Text,
    Op::Gear,
];

/// The stage of an operation that found the failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Stage {
    #[default]
    Unknown,
    /// Checking the arguments before any geometry is made.
    Setup,
    /// Boolean: intersecting pairs of faces (marching section curves).
    Intersect,
    /// Boolean: splitting edges where section curves cross them.
    SplitEdges,
    /// Boolean: tracing each face's sub-faces from its edges and sections in UV.
    BuildSubfaces,
    /// Boolean: deciding whether each sub-face is inside, outside or on the other body.
    ClassifySubface,
    /// Boolean: refusing a result whose solids touch along a line or at a point.
    ZeroThickness,
    /// Boolean: merging coplanar faces and collinear edges.
    Merge,
    /// Boolean: sewing the kept sub-faces into shells.
    Sew,
    /// Checking the finished body (closed, manifold, oriented).
    Validate,
    /// Faces a hair apart (the result depends on a gap under the kernel's resolution).
    NearTouch,
    /// Blend: checking the size fits the faces beside the edge.
    BlendSize,
    /// Blend: rolling the ball (or the chamfer line) along the edges.
    BlendTrace,
    /// Blend: ending the blend where its edges stop.
    BlendTerminate,
    /// Blend: combining the blend tools with the body.
    BlendCombine,
    /// Blend: the result checked for steps and holes left by the tools.
    JunctionCheck,
    /// Shell or offset: moving a face.
    OffsetFace,
    /// Shell or offset: fitting the moved faces' edges.
    OffsetFit,
    /// A time or step budget ran out.
    Budget,
    /// An outline, profile or path before it becomes a solid.
    Profile,
    /// Reading a file.
    Read,
}

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Stage::Unknown => "unknown",
            Stage::Setup => "setup",
            Stage::Intersect => "intersect",
            Stage::SplitEdges => "split-edges",
            Stage::BuildSubfaces => "build-subfaces",
            Stage::ClassifySubface => "classify-subface",
            Stage::ZeroThickness => "zero-thickness",
            Stage::Merge => "merge",
            Stage::Sew => "sew",
            Stage::Validate => "validate",
            Stage::NearTouch => "near-touch",
            Stage::BlendSize => "blend-size",
            Stage::BlendTrace => "blend-trace",
            Stage::BlendTerminate => "blend-terminate",
            Stage::BlendCombine => "blend-combine",
            Stage::JunctionCheck => "junction-check",
            Stage::OffsetFace => "offset-face",
            Stage::OffsetFit => "offset-fit",
            Stage::Budget => "budget",
            Stage::Profile => "profile",
            Stage::Read => "read",
        }
    }
}

/// What kind of failure it is: what callers decide on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Kind {
    /// Not classified yet (a plain refusal in words).
    #[default]
    Other,
    /// Nothing is left (a cut that removes the whole body, shapes that do not overlap).
    Empty,
    /// A case the kernel does not build yet.
    NotBuilt,
    /// The result would be zero thick somewhere (solids touching along a line or at a point,
    /// blends on both sides of a thin wall meeting).
    ZeroThickness,
    /// A face's loops could not be traced from its edges and sections.
    RebuildFace,
    /// Edges of a face cross without a shared vertex.
    CrossingEdges,
    /// The finished body failed the validity check.
    InvalidBody,
    /// Two faces' intersection could not be found.
    CannotIntersect,
    /// The size does not fit: the face beside the edge is narrower than it.
    FaceTooNarrow,
    /// The size does not fit: the edge turns tighter than it.
    TooTight,
    /// The size does not fit an outline (offset in by it, the outline crosses itself).
    OutlineTooSmall,
    /// The blend would reach past the edge of a face beside it.
    ReachesPast,
    /// The line between the faces beside a blend leans away from its edge.
    LeansAway,
    /// An outline turns a sharp corner between curved side faces.
    SharpCurvedCorner,
    /// The shape folds over itself (a deformation, a shell law, an offset).
    Folds,
    /// A time or step budget ran out.
    Budget,
    /// Faces a hair apart: the shapes nearly touch.
    NearTouch,
    /// The shapes touch tangentially where the failure is.
    Tangent,
    /// The result would be inside out.
    InsideOut,
    /// A round face whose axis does not run along a shell law.
    LawOffAxis,
    /// A file that cannot be read.
    Unreadable,
    /// A file with an entity the reader does not take yet.
    Unsupported,
    /// A file with no solids in it.
    NoSolids,
    /// A blend not tried (the evaluator's round budget).
    NotTried,
    /// A size or argument out of range.
    BadArgument,
    /// Picked edges where two faces touch tangent back to back: no size fits.
    Cusp,
    /// A blend's result would leave a step where a round's edge stops short (a tool's side
    /// face left in the result).
    ToolStep,
    /// A blend's result would reach outside the part.
    ReachesOutside,
    /// A blend's result would come apart into pieces or hollows.
    ComesApart,
    /// A blend's result would have new holes through it.
    NewHoles,
    /// A blend's result would not be a closed solid.
    NotClosed,
    /// A sub-face with no interior to probe (a sliver).
    Sliver,
    /// No probe could decide whether a sub-face is inside the other body.
    Unclassified,
    /// A blend's result is closed and valid but leaves a wall far thinner than prints (a fin
    /// or slit where its end runs out on a curved face beside a notch): found by the caller's
    /// wall check, not by the blend itself.
    LeavesFin,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Other => "other",
            Kind::Empty => "empty",
            Kind::NotBuilt => "not-built",
            Kind::ZeroThickness => "zero-thickness",
            Kind::RebuildFace => "rebuild-face",
            Kind::CrossingEdges => "crossing-edges",
            Kind::InvalidBody => "invalid-body",
            Kind::CannotIntersect => "cannot-intersect",
            Kind::FaceTooNarrow => "face-too-narrow",
            Kind::TooTight => "too-tight",
            Kind::OutlineTooSmall => "outline-too-small",
            Kind::ReachesPast => "reaches-past",
            Kind::LeansAway => "leans-away",
            Kind::SharpCurvedCorner => "sharp-curved-corner",
            Kind::Folds => "folds",
            Kind::Budget => "budget",
            Kind::NearTouch => "near-touch",
            Kind::Tangent => "tangent",
            Kind::InsideOut => "inside-out",
            Kind::LawOffAxis => "law-off-axis",
            Kind::Unreadable => "unreadable",
            Kind::Unsupported => "unsupported",
            Kind::NoSolids => "no-solids",
            Kind::NotTried => "not-tried",
            Kind::BadArgument => "bad-argument",
            Kind::Cusp => "cusp",
            Kind::ToolStep => "tool-step",
            Kind::ReachesOutside => "reaches-outside",
            Kind::ComesApart => "comes-apart",
            Kind::NewHoles => "new-holes",
            Kind::NotClosed => "not-closed",
            Kind::Sliver => "sliver",
            Kind::Unclassified => "unclassified",
            Kind::LeavesFin => "leaves-fin",
        }
    }

    /// The boolean lost track of the topology (a face it could not rebuild, an invalid result,
    /// a sliver, a face it could not classify): what faces a hair apart cause, so it is
    /// checked for a near touch and retried snapped. Not a surface intersection that failed
    /// (`CannotIntersect`: a geometric limit, which snapping does not change), a refusal in
    /// plain words, or a budget running out.
    pub fn is_topology(self) -> bool {
        matches!(self, Kind::RebuildFace | Kind::CrossingEdges | Kind::InvalidBody | Kind::Sliver | Kind::Unclassified)
    }

    /// A failure a placement (faces touching awkwardly) can cause and a small move can clear:
    /// the topology lost, but not a sliver face (a refusal of its own).
    pub fn is_placement(self) -> bool {
        self.is_topology() && self != Kind::Sliver
    }

    /// A case not built yet, however it is described (a corner kind, a leaning line).
    pub fn is_not_built(self) -> bool {
        matches!(self, Kind::NotBuilt | Kind::LeansAway | Kind::SharpCurvedCorner | Kind::ToolStep | Kind::ReachesOutside | Kind::ComesApart | Kind::NewHoles | Kind::NotClosed)
    }

    /// A size that does not fit (a smaller one would).
    pub fn is_no_room(self) -> bool {
        matches!(self, Kind::FaceTooNarrow | Kind::TooTight | Kind::OutlineTooSmall | Kind::ZeroThickness | Kind::ReachesPast)
    }
}

/// A face or edge a failure involves.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Entity {
    /// What it is to the failure: "a" and "b" (a boolean's two faces), "face" (the face that
    /// failed), "narrow" (the face with no room), "eaten", "edge", "corner", ...
    pub role: String,
    /// Which operand body (0 the first, 1 the second), when it matters.
    pub body: Option<u8>,
    pub face: Option<FaceId>,
    pub edge: Option<EdgeId>,
    pub tag: Option<Tag>,
    /// The surface type ("plane", "cylinder", "cone", "sphere", "torus", "spline"), or the
    /// curve type for an edge.
    pub surface: Option<&'static str>,
    /// The entity's own tolerance (an edge's or the largest of a face's edges), when it has one
    /// wider than the kernel's resolution.
    pub tol: Option<f64>,
}

impl Entity {
    /// "a.top (plane)", or "edge 12 (line)".
    pub fn describe(&self) -> String {
        let mut s = match (&self.tag, self.face, self.edge) {
            (Some(t), _, _) => t.to_string(),
            (None, Some(f), _) => format!("face {}", f.0),
            (None, None, Some(e)) => format!("edge {}", e.0),
            _ => self.role.clone(),
        };
        if let Some(k) = self.surface {
            s.push_str(&format!(" ({k})"));
        }
        s
    }
    /// What kind of entity, for a signature: "face:plane", "edge:line".
    pub fn kind(&self) -> String {
        let what = if self.face.is_some() || self.tag.is_some() && self.edge.is_none() { "face" } else if self.edge.is_some() { "edge" } else { "place" };
        match self.surface {
            Some(k) => format!("{what}:{k}"),
            None => what.to_string(),
        }
    }
}

/// The type name of a surface.
pub fn surface_kind(s: &Surface) -> &'static str {
    match s {
        Surface::Plane { .. } => "plane",
        Surface::Cylinder { .. } => "cylinder",
        Surface::Cone { .. } => "cone",
        Surface::Sphere { .. } => "sphere",
        Surface::Torus { .. } => "torus",
        Surface::Spline(_) => "spline",
    }
}

/// The type name of a curve.
pub fn curve_kind(c: &ploceus_geom::Curve) -> &'static str {
    use ploceus_geom::Curve;
    match c {
        Curve::Line { .. } => "line",
        Curve::Circle { .. } => "circle",
        Curve::Section(_) => "section",
        Curve::Spline(_) => "spline",
    }
}

/// Geometry kept from the stage that failed, for a failure snapshot (only made while
/// snapshots are on: [`detail_on`]).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Detail {
    /// The surface of the face whose loops are drawn, and its type.
    pub face: Option<String>,
    /// Marched section curves near the failure, as 3D polylines.
    pub curves: Vec<Vec<Vec3>>,
    /// The face's boundary and section pieces in its (u, v) parameters, each a polyline.
    pub uv: Vec<Vec<Vec2>>,
    /// Points the failing stage singled out in (u, v) (an open node, a crossing).
    pub uv_marks: Vec<Vec2>,
}

impl Detail {
    /// The UV pieces as an SVG drawing (pieces in blue, marks in red), framed to fit.
    pub fn svg(&self) -> String {
        let pts: Vec<Vec2> = self.uv.iter().flatten().chain(&self.uv_marks).copied().collect();
        if pts.is_empty() {
            return "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>\n".into();
        }
        let (mut lo, mut hi) = (pts[0], pts[0]);
        for p in &pts {
            lo = Vec2 { x: lo.x.min(p.x), y: lo.y.min(p.y) };
            hi = Vec2 { x: hi.x.max(p.x), y: hi.y.max(p.y) };
        }
        let span = (hi.x - lo.x).max(hi.y - lo.y).max(1e-12);
        let size = 800.0;
        let m = 20.0;
        let at = |p: Vec2| ((p.x - lo.x) / span * size + m, size - (p.y - lo.y) / span * size + m);
        let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{w}\" viewBox=\"0 0 {w} {w}\">\n", w = size + 2.0 * m);
        out.push_str(&format!("<!-- {} ; u {}..{}, v {}..{} -->\n", self.face.as_deref().unwrap_or("face"), lo.x, hi.x, lo.y, hi.y));
        for (i, l) in self.uv.iter().enumerate() {
            let d: Vec<String> = l.iter().map(|&p| {
                let (x, y) = at(p);
                format!("{x:.2},{y:.2}")
            }).collect();
            out.push_str(&format!("<polyline fill=\"none\" stroke=\"hsl({}, 70%, 40%)\" stroke-width=\"1.5\" points=\"{}\"><title>piece {i}</title></polyline>\n", (i * 47) % 360, d.join(" ")));
            if let Some(&p) = l.first() {
                let (x, y) = at(p);
                out.push_str(&format!("<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"2.5\" fill=\"black\"/>\n"));
            }
        }
        for &p in &self.uv_marks {
            let (x, y) = at(p);
            out.push_str(&format!("<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"6\" fill=\"none\" stroke=\"red\" stroke-width=\"2\"/>\n"));
        }
        out.push_str("</svg>\n");
        out
    }
}

/// The structured record of a failure.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Fault {
    pub op: Op,
    pub stage: Stage,
    pub kind: Kind,
    pub entities: Vec<Entity>,
    /// The numbers that decided it, named: "gap", "tol", "width", "size", "largest", "radius",
    /// "candidates", "distance".
    pub numbers: Vec<(&'static str, f64)>,
    /// What would have been wrong with the result ("4 open edges", "a wall of zero thickness").
    pub consequence: Option<String>,
    /// Where it happened.
    pub at: Option<Vec3>,
    /// The other places it happened, where the stage found more than one.
    pub also: Vec<Vec3>,
    /// The operations it was found inside, innermost first (a boolean inside a fillet).
    pub within: Vec<Op>,
    /// Geometry from the failing stage, for a snapshot.
    pub detail: Option<Box<Detail>>,
}

impl Fault {
    /// The number named `name`, if recorded.
    pub fn number(&self, name: &str) -> Option<f64> {
        self.numbers.iter().find(|(n, _)| *n == name).map(|x| x.1)
    }

    /// The entity with role `role`.
    pub fn entity(&self, role: &str) -> Option<&Entity> {
        self.entities.iter().find(|e| e.role == role)
    }

    /// The tags of its entities, in order.
    pub fn tags(&self) -> impl Iterator<Item = &Tag> {
        self.entities.iter().filter_map(|e| e.tag.as_ref())
    }

    /// The operation the failure is reported against: the outermost one it was found inside,
    /// else its own.
    pub fn outer_op(&self) -> Op {
        self.within.last().copied().unwrap_or(self.op)
    }

    /// What stays the same when the failure is reproduced elsewhere: op, stage, kind and the
    /// kinds of its entities (sorted), as `subtract/classify-subface/rebuild-face[face:cylinder,face:plane]`.
    pub fn signature(&self) -> String {
        let mut kinds: Vec<String> = self.entities.iter().map(Entity::kind).collect();
        kinds.sort();
        kinds.dedup();
        format!("{}/{}/{}[{}]", self.op.name(), self.stage.name(), self.kind.name(), kinds.join(","))
    }

    /// One line for the digest: `subtract, build-subfaces: a.top (plane), b.side (cylinder); gap 3e-5 mm; leaves 4 open edges`.
    pub fn summary(&self) -> String {
        let mut s = self.op.name().to_string();
        for w in &self.within {
            if *w != self.op {
                s.push_str(&format!(" in {}", w.name()));
            }
        }
        s.push_str(&format!(", {}", self.stage.name()));
        if self.kind != Kind::Other {
            s.push_str(&format!(" ({})", self.kind.name()));
        }
        let ents: Vec<String> = self.entities.iter().map(Entity::describe).collect();
        if !ents.is_empty() {
            s.push_str(&format!(": {}", ents.join(", ")));
        }
        for (n, v) in &self.numbers {
            s.push_str(&format!("; {n} {}", num(*v)));
        }
        if let Some(c) = &self.consequence {
            s.push_str(&format!("; {c}"));
        }
        if let Some(p) = self.at {
            s.push_str(&format!("; at ({}, {}, {})", round3(p.x), round3(p.y), round3(p.z)));
        }
        s
    }

    /// `failure.json`: the record as JSON.
    pub fn to_json(&self, message: &str, hint: Option<&str>) -> String {
        let mut o = String::from("{\n");
        let mut field = |k: &str, v: String| o.push_str(&format!("  {}: {v},\n", json_str(k)));
        field("signature", json_str(&self.signature()));
        field("op", json_str(self.op.name()));
        field("stage", json_str(self.stage.name()));
        field("kind", json_str(self.kind.name()));
        field("within", format!("[{}]", self.within.iter().map(|w| json_str(w.name())).collect::<Vec<_>>().join(", ")));
        let ents: Vec<String> = self
            .entities
            .iter()
            .map(|e| {
                let mut f = vec![format!("\"role\": {}", json_str(&e.role))];
                if let Some(b) = e.body {
                    f.push(format!("\"body\": {b}"));
                }
                if let Some(x) = e.face {
                    f.push(format!("\"face\": {}", x.0));
                }
                if let Some(x) = e.edge {
                    f.push(format!("\"edge\": {}", x.0));
                }
                if let Some(t) = &e.tag {
                    f.push(format!("\"tag\": {}", json_str(&t.to_string())));
                }
                if let Some(k) = e.surface {
                    f.push(format!("\"surface\": {}", json_str(k)));
                }
                if let Some(t) = e.tol {
                    f.push(format!("\"tol\": {}", json_num(t)));
                }
                format!("{{{}}}", f.join(", "))
            })
            .collect();
        field("entities", format!("[{}]", ents.join(", ")));
        field("numbers", format!("{{{}}}", self.numbers.iter().map(|(n, v)| format!("{}: {}", json_str(n), json_num(*v))).collect::<Vec<_>>().join(", ")));
        field("consequence", self.consequence.as_deref().map_or("null".into(), json_str));
        field("at", self.at.map_or("null".into(), |p| format!("[{}, {}, {}]", json_num(p.x), json_num(p.y), json_num(p.z))));
        field("hint", hint.map_or("null".into(), json_str));
        o.push_str(&format!("  \"message\": {}\n}}\n", json_str(message)));
        o
    }

    /// The `"signature"` field of a `failure.json` (what [`Fault::to_json`] wrote).
    pub fn signature_in_json(json: &str) -> Option<String> {
        let i = json.find("\"signature\": \"")? + "\"signature\": \"".len();
        let j = json[i..].find('"')? + i;
        Some(json[i..j].to_string())
    }
}

fn json_num(v: f64) -> String {
    if v.is_finite() { format!("{v:?}") } else { "null".into() }
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn round3(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    let r = if r == 0.0 { 0.0 } else { r };
    format!("{r}")
}

/// A number as the digest shows it: plain for 0.001..10000, else with an exponent.
pub fn num(v: f64) -> String {
    if v == 0.0 || (v.abs() >= 1e-3 && v.abs() < 1e4) {
        let r = (v * 1e4).round() / 1e4;
        format!("{r}")
    } else {
        format!("{v:.1e}")
    }
}

/// The face entity `f` of `b`, with role `role`: its tag, surface type and the widest tolerance
/// of its edges (when wider than the kernel's resolution).
pub fn face_entity(b: &Body, f: FaceId, role: &str) -> Entity {
    let face = &b.faces[f.ix()];
    let mut tol: f64 = 0.0;
    for &l in &face.loops {
        for &c in &b.loops[l.ix()].coedges {
            tol = tol.max(b.edges[b.coedges[c.ix()].edge.ix()].tol);
        }
    }
    Entity {
        role: role.to_string(),
        body: None,
        face: Some(f),
        edge: None,
        tag: Some(face.tag.clone()),
        surface: Some(surface_kind(b.surface_of(f))),
        tol: (tol > ploceus_geom::tol::LINEAR).then_some(tol),
    }
}

/// The edge entity `e` of `b`, with role `role`.
pub fn edge_entity(b: &Body, e: EdgeId, role: &str) -> Entity {
    let ed = &b.edges[e.ix()];
    Entity {
        role: role.to_string(),
        body: None,
        face: None,
        edge: Some(e),
        tag: None,
        surface: Some(curve_kind(&ed.curve)),
        tol: (ed.tol > ploceus_geom::tol::LINEAR).then_some(ed.tol),
    }
}

/// A face named by its tag alone (in a body the caller does not have), with its surface type.
pub fn tag_entity(tag: &Tag, surface: Option<&Surface>, role: &str) -> Entity {
    Entity { role: role.to_string(), tag: Some(tag.clone()), surface: surface.map(surface_kind), ..Entity::default() }
}

/// Whether failures keep geometry for a snapshot ([`Detail`]): while `PLOCEUS_DUMP_FAIL` is set
/// or failures are being captured (`ploceus explain`).
pub fn detail_on() -> bool {
    crate::capture::on() || dump_dir().is_some()
}

/// The folder failure snapshots go to (`PLOCEUS_DUMP_FAIL=<dir>`), read once.
pub fn dump_dir() -> Option<&'static std::path::Path> {
    static DIR: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| std::env::var_os("PLOCEUS_DUMP_FAIL").filter(|s| !s.is_empty()).map(std::path::PathBuf::from)).as_deref()
}
