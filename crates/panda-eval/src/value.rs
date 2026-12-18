//! Runtime values of a Panda program.

use panda_geom::{Vec2, Vec3};
use panda_kernel::Profile;
use panda_lang::units::{Dim, trim};

#[derive(Clone, Debug)]
pub enum Value {
    /// A number; `None` dimension means a bare literal that takes the unit its use expects.
    Num(f64, Option<Dim>),
    Bool(bool),
    Str(String),
    /// A phrase of option words: `M3 clearance`, `pointed`.
    Words(Vec<String>),
    /// An axis direction: "+x", "-z".
    Dir(String),
    /// Lengths: size(70, 50) or size(220, 220, 250).
    Size(Vec<f64>),
    Point(Vec3),
    Points(Vec<Vec3>),
    /// Offsets in the placement face's own (x, y).
    LocalPoints(Vec<Vec2>),
    Record(Vec<(String, Value)>),
    List(Vec<Value>),
    Feature(PartRef, String),
    /// Faces of a feature: (part, feature, roles).
    Faces(PartRef, String, Vec<String>),
    Part(usize),
    Shape(Box<Shape>),
    /// Edges of the current part, chosen by the faces they bound.
    Edges(Vec<EdgeSel>),
}

/// Faces of one feature: all of them, or those with the given roles.
#[derive(Clone, Debug, PartialEq)]
pub struct FaceSel {
    pub feature: String,
    pub roles: Option<Vec<String>>,
}

impl FaceSel {
    pub fn show(&self) -> String {
        match &self.roles {
            None => self.feature.clone(),
            Some(r) => format!("{}.{}", self.feature, r.join(",")),
        }
    }
}

/// Edges on a face of `a` (and, with `b`, where it meets a face of `b`), optionally only
/// straight ones along an axis.
#[derive(Clone, Debug)]
pub struct EdgeSel {
    pub a: Vec<FaceSel>,
    pub b: Option<Vec<FaceSel>>,
    pub along: Option<String>,
    /// Planes the edges must lie in (filled when a selector names a face that is not part
    /// of the body, like a cut's `opening`: its rim on the face the cut was made in).
    pub planes: Vec<(panda_geom::Vec3, panda_geom::Vec3)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartRef {
    Current,
    Other(usize),
}

#[derive(Clone, Debug)]
pub struct Shape {
    pub kind: ShapeKind,
    /// Height for solids, depth for cutters, if given.
    pub h: Option<f64>,
    /// Short description for the digest: "box 20x10x5".
    pub desc: String,
}

#[derive(Clone, Debug)]
pub enum ShapeKind {
    Prism(Profile),
    /// Inset copy of the face it is placed on.
    Pocket { inset: f64, r: f64 },
    /// A round shape about the placement normal, from its radius at the face (`r0`) to its
    /// radius at the far end (`r1`): a cone or frustum.
    Cone { r0: f64, r1: f64 },
    /// A drilled hole with a countersunk or counterbored head.
    Hole { r: f64, head: Head },
    /// A profile turned about the placement normal: x is the distance from the axis, y the
    /// height (into the part for cuts).
    Revolve { profile: Profile, angle: f64, start: f64 },
    /// A ball centred on the placement point (a first feature stands on z = 0).
    Ball { r: f64 },
    /// A spherical cap: base circle of radius `a` on the face, `h` high (or deep).
    Dome { a: f64, h: f64 },
    /// A user's `component`, with its arguments: built in its own frame (z = 0 on the face
    /// it stands on, +z out of it), then placed like any shape.
    Component { name: String, args: Vec<(String, Value)> },
    /// Another part grown by a clearance, where it is: `cut fit(phone, 0.3)` makes the
    /// cavity it fits in.
    Fit { part: usize, clearance: f64 },
    /// A sweep, loft or thread (or a path, which only `sweep` uses): built in its own frame
    /// like a component.
    Freeform(std::sync::Arc<crate::freeform::Spec>),
}

#[derive(Clone, Copy, Debug)]
pub enum Head {
    /// 90-degree countersink to this radius at the face.
    Csk { r: f64 },
    /// Counterbore of this radius and depth.
    Cbore { r: f64, depth: f64 },
}

impl Value {
    pub fn describe(&self) -> String {
        match self {
            Value::Num(_, None) => "a number".into(),
            Value::Num(_, Some(d)) => d.to_string(),
            Value::Bool(_) => "true/false".into(),
            Value::Str(_) => "text".into(),
            Value::Words(w) => format!("the words `{}`", w.join(" ")),
            Value::Dir(_) => "a direction".into(),
            Value::Size(_) => "a size".into(),
            Value::Point(_) => "a point".into(),
            Value::Points(_) | Value::LocalPoints(_) => "points".into(),
            Value::Record(_) => "coordinates".into(),
            Value::List(_) => "a list".into(),
            Value::Feature(_, n) => format!("feature `{n}`"),
            Value::Faces(_, n, r) => format!("face `{n}.{}`", r.join(",")),
            Value::Part(_) => "a part".into(),
            Value::Shape(_) => "a shape".into(),
            Value::Edges(_) => "edges".into(),
        }
    }

    pub fn show(&self) -> String {
        match self {
            Value::Num(v, None) => trim(*v),
            Value::Num(v, Some(d)) => panda_lang::units::show(*v, *d),
            Value::Bool(b) => b.to_string(),
            Value::Size(v) => format!("{} mm", v.iter().map(|x| trim(*x)).collect::<Vec<_>>().join(" x ")),
            Value::Str(s) => format!("\"{s}\""),
            other => other.describe(),
        }
    }
}
