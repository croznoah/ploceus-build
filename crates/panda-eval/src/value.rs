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
