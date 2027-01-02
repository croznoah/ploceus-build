//! The Ploceus program as written. Every node keeps its span for diagnostics and for
//! feature-addressed edits.

use crate::diag::Span;

#[derive(Clone, Debug, PartialEq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Design { name: Ident, title: Option<String>, span: Span },
    Param(Param),
    Let { name: Ident, value: Expr, span: Span },
    Part(Part),
    Component(Component),
    /// `motion { lid hinge -x at {…} range [0, 110] }`: how parts move, and mates.
    Motion { lines: Vec<Statement>, span: Span },
    /// `assembly { body; make wings { slide, wing }; wings; check "Turn the wheel" }`: how a person
    /// puts the design together.
    Assembly { lines: Vec<Going>, span: Span },
    Check { expr: Expr, source: Option<String>, span: Span },
    Require { expr: Expr, source: Option<String>, span: Span },
    /// `hardware M3x14 countersunk x4 at lid.screws nut: box.nuts "note"`
    /// (`custom`: named in quotes, so not one of the catalogue's.)
    /// (`x{n}`: `count` is 0, and a clause `count` says it.)
    /// `hardware "Air shock 190x45" x1 as [body, shaft] @"https://…"`: the parts that are the
    /// bought thing, and where it is sold.
    /// `specs {voltage: "12 V"}`: what else is known of it.
    Hardware { words: Vec<String>, custom: bool, count: u32, clauses: Vec<Clause>, note: Option<String>, source: Option<String>, specs: Vec<Spec>, span: Span },
    /// `weld arm to base fillet 4 mm`, `weld a to b butt checked`: how two parts that touch are
    /// joined (`size`: a fillet's leg), all round where they meet or only by the faces `on` names.
    Weld { a: Expr, b: Expr, kind: Ident, size: Option<Expr>, checked: bool, on: Option<Expr>, span: Span },
    /// `glue shelf to wall with epoxy 15 MPa`: two parts that touch, held where they do, by what, and
    /// what that takes (off its data sheet; without it how strong the joint is stays open).
    Glue { a: Expr, b: Expr, with: Option<Adhesive>, takes: Option<Expr>, span: Span },
    /// How exact a part is made: `datum A arm.base.bottom` (`word`: A), `tolerance arm.bore H7`,
    /// `tolerance arm.top flatness 0.05`, `tolerance arm.bore position 0.1 to A, B`, `finish arm.top Ra 1.6`.
    Precise { kind: Ident, of: Expr, word: Option<Ident>, value: Option<Expr>, to: Vec<Ident>, span: Span },
    /// `use "params.weave"`: the components, params, lets and sketches of another file.
    Use { path: String, span: Span },
    /// `include "parts/gear.weave" (teeth: 24) as gear_a at {x: 30}`: the parts of another
    /// design file, built here with these params, named and placed.
    /// `include "robot.step" material al6061` (`modifiers`): what is said of each of its parts
    /// that does not say it itself.
    Include { path: String, args: Vec<Arg>, name: Option<Ident>, modifiers: Vec<(Ident, Option<Ident>)>, clauses: Vec<Clause>, span: Span },
    /// `sketch name { a = point(0, 0) … horizontal(a, b) … outline(a, b, c) }`: points
    /// placed by constraints, solved into an outline.
    Sketch { name: Ident, lines: Vec<(Option<Ident>, Expr)>, span: Span },
    /// Named values in braces: `printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256,
    /// 256), material: PETG }` (`kind` printer, no name) and `variant small { width: 40 }`
    /// (`kind` variant, named).
    Settings { kind: Ident, name: Option<Ident>, fields: Vec<(Ident, Expr)>, span: Span },
    /// Loads and supports for the simulations: one line at the top level (in every load case),
    /// or the lines of `loadcase name { … }`.
    Loads { case: Option<Ident>, lines: Vec<LoadLine>, span: Span },
    /// `accept W0752 platform.track "pin slides here; print with supports"`: a warning the
    /// designer has weighed and keeps, with why. `path` (a part or `part.feature`) narrows it.
    Accept { code: Ident, path: Option<Ident>, reason: String, span: Span },
    Group(Group),
}

/// `group drivetrain "Drive train" { axle, group gears { mid_gear, axle_gear } }`: parts that belong
/// together, to find them by. It changes nothing about them.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: Ident,
    pub title: Option<String>,
    pub parts: Vec<Ident>,
    /// Those written inside it.
    pub groups: Vec<Group>,
    pub span: Span,
}

impl Group {
    /// It and all that are written inside it, each after the one it is in.
    pub fn all(&self) -> Vec<&Group> {
        std::iter::once(self).chain(self.groups.iter().flat_map(Group::all)).collect()
    }

    /// Call `f` with the name of each part it has, those of the groups inside it too.
    pub fn names_mut(&mut self, f: &mut impl FnMut(&mut String)) {
        self.parts.iter_mut().for_each(|p| f(&mut p.name));
        self.groups.iter_mut().for_each(|g| g.names_mut(f));
    }
}

/// `load 20 N at hook.tip toward -z`, `pressure 0.2 MPa on tank.inside`, `torque 2 N*m on
/// shaft.end around +z`, `fixed wall.back`, `gravity`.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadLine {
    /// load, pressure, torque, fixed or gravity.
    pub kind: Ident,
    /// How much (none for `fixed` and plain `gravity`).
    pub value: Option<Expr>,
    /// `at`, `on`, `toward`, `around`; `fixed a, b` is `on [a, b]`.
    pub clauses: Vec<Clause>,
    pub label: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: Ident,
    pub value: Expr,
    pub range: Option<(Expr, Expr)>,
    /// `in [9, 15]`: the only values it may have.
    pub choices: Vec<Expr>,
    /// Where the number came from: `@user`, `@"ISO 4032"`.
    pub source: Option<String>,
    pub doc: Option<String>,
    pub span: Span,
}

/// One thing known of something bought: "holding torque", "0.4 N m".
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub name: String,
    pub value: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: Ident,
    /// `reference`, `material PLA`, `print: flipped`
    pub modifiers: Vec<(Ident, Option<Ident>)>,
    /// `specs {voltage: "12 V", load: 40 kg}`: of something bought, what else is known of it.
    pub specs: Vec<Spec>,
    pub features: Vec<Feature>,
    pub span: Span,
}

/// `component boss(d, h: 10) { … }`: a user-defined feature.
#[derive(Clone, Debug, PartialEq)]
pub struct Component {
    pub name: Ident,
    pub params: Vec<(Ident, Option<Expr>)>,
    pub features: Vec<Feature>,
    pub span: Span,
    /// Written as a `catalog`: what it is, its size table and how it is mounted.
    pub catalog: Option<Box<Catalog>>,
}

/// What a `catalog` adds to a component: bought things that come in sizes.
///
/// ```text
/// catalog ball_bearing "Deep groove ball bearing" @"SKF product pages" {
///   kind:  bearing
///   words: ["bearing"]
///   hole:  od; depth: w; fit: press
///   sizes: [bore, od, w]
///   "608": [8, 22, 7]
///   ring = tube(od: od, id: bore, h: w)
/// }
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Catalog {
    pub title: String,
    /// Where the sizes come from (a row's own source goes before it).
    pub source: Option<String>,
    /// `kind:`, `words:`, `hole:`, `depth:`, … in the order written.
    pub fields: Vec<(Ident, Expr)>,
    /// The names of a row's values.
    pub columns: Vec<Ident>,
    pub rows: Vec<CatalogRow>,
}

/// `"608": [8, 22, 7] @"https://…"`
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogRow {
    pub size: String,
    pub values: Vec<Expr>,
    pub source: Option<String>,
    pub span: Span,
}

/// One line inside a part: `name = [add|cut|intersect] shape clauses…` or `name = fillet edges size`.
#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub name: Ident,
    pub op: FeatureOp,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The first feature of a part: creates the body.
    Base,
    Add,
    Cut,
    Intersect,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FeatureOp {
    Shape { mode: Mode, shape: Expr, clauses: Vec<Clause> },
    /// `fillet <edges> <size>` / `chamfer <edges> <size>`
    Dress { kind: Ident, edges: Expr, size: Expr, clauses: Vec<Clause> },
}

/// `on <face>`, `at <where>`, `through [wall]`, `up_to <face>`, `repeat <pattern>`, …
#[derive(Clone, Debug, PartialEq)]
pub struct Clause {
    pub kw: Ident,
    pub value: Option<Expr>,
}

/// A line of an `assembly` block.
#[derive(Clone, Debug, PartialEq)]
pub enum Going {
    /// `mane, tail "From the side."`: one step, of what goes in in it, in that order.
    Step { goes: Vec<Ident>, notes: Vec<String>, span: Span },
    /// `make wings "Wings" { slide, wing_front }`: put together by itself, to go in later as one.
    Make { name: Ident, title: Option<String>, lines: Vec<Going>, span: Span },
    /// `check "Roll a wheel: the wings flap."`: what to try, now that the step before is done.
    Check { text: String, span: Span },
}

impl Going {
    pub fn span(&self) -> Span {
        match self {
            Going::Step { span, .. } | Going::Make { span, .. } | Going::Check { span, .. } => *span,
        }
    }

    /// Call `f` with each name of what goes in.
    pub fn names_mut(&mut self, f: &mut impl FnMut(&mut String)) {
        match self {
            Going::Step { goes, .. } => goes.iter_mut().for_each(|g| f(&mut g.name)),
            Going::Make { lines, .. } => lines.iter_mut().for_each(|l| l.names_mut(f)),
            Going::Check { .. } => {}
        }
    }
}

/// `with superglue`, `with "Titebond III" @"https://…"`: what holds two parts.
#[derive(Clone, Debug, PartialEq)]
pub struct Adhesive {
    pub name: String,
    /// By its name in quotes: a product, not a kind.
    pub quoted: bool,
    pub source: Option<String>,
    pub span: Span,
}

/// A line of a `motion` block: `pcb on box.posts.top align pcb.mount to box.pilots`.
#[derive(Clone, Debug, PartialEq)]
pub struct Statement {
    pub subject: Ident,
    pub clauses: Vec<Clause>,
    pub label: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    /// What is left over: `7 % 3` is 1, and `-1 % 3` is 2.
    Rem,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Num { value: f64, unit: Option<String> },
    Str(String),
    Bool(bool),
    Name(String),
    /// `a.b`
    Field { base: Box<Expr>, field: Ident },
    /// `f(a, key: b)`
    Call { callee: Box<Expr>, args: Vec<Arg> },
    /// `a[i]`
    Index { base: Box<Expr>, index: Box<Expr> },
    Binary { op: BinOp, lhs: Box<Expr>, rhs: Box<Expr> },
    Neg(Box<Expr>),
    /// `a..b`
    Range { lo: Box<Expr>, hi: Box<Expr> },
    /// `{x: 3, z: 12}`: named coordinates.
    Record(Vec<(Ident, Expr)>),
    /// `[a, b, c]`
    List(Vec<Expr>),
    /// `for i in 0..8: [i * 5, 0]`, only as an item of a list: the items it stands for, one per
    /// whole number from `lo` to `hi`, both included. No `hi` (`for p in pts: p`): one for each
    /// item of the list `lo`.
    For { var: Ident, lo: Box<Expr>, hi: Option<Box<Expr>>, body: Box<Expr> },
    /// Words of a specification phrase: `M3 countersunk clearance`.
    Words(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Arg {
    pub name: Option<Ident>,
    pub value: Expr,
}

impl Item {
    pub fn span(&self) -> Span {
        match self {
            Item::Design { span, .. }
            | Item::Let { span, .. }
            | Item::Motion { span, .. }
            | Item::Assembly { span, .. }
            | Item::Check { span, .. }
            | Item::Require { span, .. }
            | Item::Hardware { span, .. }
            | Item::Weld { span, .. }
            | Item::Glue { span, .. }
            | Item::Precise { span, .. }
            | Item::Use { span, .. }
            | Item::Include { span, .. }
            | Item::Sketch { span, .. }
            | Item::Settings { span, .. }
            | Item::Loads { span, .. }
            | Item::Accept { span, .. } => *span,
            Item::Group(g) => g.span,
            Item::Param(p) => p.span,
            Item::Part(p) => p.span,
            Item::Component(c) => c.span,
        }
    }
}
