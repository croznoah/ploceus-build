//! What a part is made of and how it is made, for everything that asks: its weight, its strength,
//! what it takes of heat, what of it can be made. The numbers are the one table's
//! ([`ploceus_sim::material`]) or the design's own (`material walnut { … }`, `material my_alloy
//! from al6061 { yield: 310 MPa }`, read by [`read`]).
//!
//! A part says how it is made (`made: machined`); one that does not is made the way its material
//! usually is, and one of a plastic that is also sold as filament is printed when the design has a
//! `printer` block. A printed part is weaker across its layers; the same plastic moulded or
//! machined is not.

use crate::PartModel;
use crate::value::Value;
use crate::{Ev, Fail};
use ploceus_lang::ast::{Expr, File, Ident, Item, Part};
use ploceus_lang::diag::{Diag, Span, suggest};
use ploceus_lang::units::{Dim, ZERO_C};
pub use ploceus_sim::material::{Class, Grain, Made, Material, SnCurve};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// The material a name stands for: one the design gives itself, else one of the table.
pub fn lookup(name: &str) -> Option<&'static Material> {
    crate::printer::own_material(name).or_else(|| ploceus_sim::material::lookup(name))
}

/// Every material of the table, the printed plastics first.
pub fn all() -> impl Iterator<Item = &'static Material> {
    ploceus_sim::material::all()
}

/// What a part is made of, worked out where the design is read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Of {
    /// Its numbers, as it is made: weaker across the layers when printed.
    pub row: &'static Material,
    pub made: Made,
    /// Something the design only refers to (a phone, a desk) and does not say the material of.
    pub assumed: bool,
}

/// The one copy of a material that is not in the table, for as long as the program runs: parts
/// are read on other threads and after their build. (Two builds that give the same get the same.)
fn kept(m: Material) -> &'static Material {
    static KEPT: LazyLock<Mutex<HashMap<String, &'static Material>>> = LazyLock::new(Default::default);
    let key = format!("{m:?}");
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    kept.entry(key).or_insert_with(|| Box::leak(Box::new(m)))
}

/// The numbers of `row` when it is made so.
fn as_made(row: &'static Material, made: Made) -> &'static Material {
    let layers = row.grain == Grain::Layers;
    match made {
        Made::Printed if !layers && row.grain == Grain::Even && row.class == Class::Plastic => kept(row.layered()),
        Made::Printed => row,
        _ if layers => row.solid.and_then(ploceus_sim::material::lookup).unwrap_or_else(|| kept(row.evened())),
        _ => row,
    }
}

/// A part of the material called `name`, made as the part says (`made`), or the usual way.
pub(crate) fn settle(name: &str, made: Option<Made>, printed_side: bool) -> Option<Of> {
    let row = lookup(name)?;
    let made = made.unwrap_or_else(|| if printed_side || row.prints && crate::printer::written() { Made::Printed } else { row.made });
    Some(Of { row: as_made(row, made), made, assumed: false })
}

/// What a part's first line says of how it is made, and which way its grain runs.
pub(crate) fn said(p: &Part) -> (Option<Made>, Option<char>) {
    let value = |w: &str| p.modifiers.iter().find(|(k, _)| k.name == w).and_then(|(_, v)| v.as_ref()).map(|v| v.name.as_str());
    let made = value("made").and_then(Made::named).or_else(|| value("print").map(|_| Made::Printed));
    (made, value("grain").and_then(|g| g.chars().next()))
}

/// What a part is made of: its own material, else the printer's. `None`: it has neither, or a
/// name Ploceus does not know (both errors of the design). What a design only refers to need not
/// say: it counts as PLA (`assumed`).
pub fn of(pm: &PartModel) -> Option<Of> {
    if pm.of.is_some() || pm.material.is_some() {
        return pm.of;
    }
    match crate::printer::material() {
        Some(name) => settle(&name, pm.made, true),
        None if pm.given || pm.fixed => settle("PLA", pm.made, true).map(|o| Of { assumed: true, ..o }),
        None => None,
    }
}

/// Why there is no telling what a part is made of ([`of`] gave nothing), for a check that asks.
pub(crate) fn untold(pm: &PartModel) -> String {
    match &pm.material {
        Some(m) => format!("`{}` is made of `{m}`, which Ploceus does not know: name a material it does (`ploceus docs materials`), or give your own: `material {m} {{ density: …, E: …, yield: … }}`", pm.name),
        None => format!("`{0}` has no material: say what it is made of, `part {0} material al6061`", pm.name),
    }
}

/// E0622: every made part is of a material, its own or the printer's, and one Ploceus knows.
/// W0622: something bought or only there for reference names one Ploceus does not know.
pub(crate) fn demand(ev: &mut Ev, file: &File) {
    let mut none: Vec<&Ident> = Vec::new();
    let mut diags = Vec::new();
    for it in &file.items {
        let Item::Part(q) = it else { continue };
        if let Some(m) = q.modifiers.iter().find(|(k, _)| k.name == "material").and_then(|(_, v)| v.as_ref()) {
            if lookup(&m.name).is_none() {
                // (A mug that is only there for reference may be of anything.)
                let only_there = q.modifiers.iter().any(|(k, _)| matches!(k.name.as_str(), "reference" | "bought" | "fixed"));
                let mut d = unknown(&m.name, m.span, if only_there { "W0622" } else { "E0622" });
                if only_there {
                    d.severity = ploceus_lang::Severity::Warning;
                }
                diags.push(d);
            }
        } else if ev.parts.iter().any(|p| p.name == q.name.name && !p.given && !p.fixed && p.material.is_none()) {
            none.push(&q.name);
        }
    }
    if let [first, rest @ ..] = none.as_slice() {
        // (One error for them all: one line in the `printer` block may be what is missing.)
        let mut names: Vec<String> = none.iter().take(6).map(|n| format!("`{}`", n.name)).collect();
        if none.len() > 6 {
            names.push(format!("{} more", none.len() - 6));
        }
        let last = names.pop().unwrap_or_default();
        let (names, have) = if rest.is_empty() { (last, "has") } else { (format!("{} and {last}", names.join(", ")), "have") };
        diags.push(Diag::error("E0622", format!("{names} {have} no material"), first.span).fix(format!(
            "say what {} made of, `part {} material al6061` (or steel, abs, oak, …: `ploceus docs materials`); for a design that is all printed, `printer {{ material: PETG }}` does for every part",
            if rest.is_empty() { "it is" } else { "each is" },
            first.name
        )));
    }
    ev.diags.extend(diags);
}

/// Whether a part is printed in layers: the notes and warnings about printing are for these.
pub fn is_printed(pm: &PartModel) -> bool {
    of(pm).map(|o| o.made).or(pm.made).is_none_or(|m| m == Made::Printed)
}

/// What something the design only refers to weighs as, when it does not say.
pub const ASSUMED: &str = "PLA (assumed)";

/// Mass of a part in grams, from its body's exact volume, and the material's plain name.
/// `None` for a part with no material, or one we do not know, or that did not build. (One that
/// says what the real thing weighs weighs that.)
pub fn mass_of(part: &PartModel) -> Option<(f64, &'static str)> {
    let volume = part.mass_props()?.volume; // mm³
    if let Some(g) = part.weighs {
        return Some((g, of(part).filter(|o| !o.assumed).map_or("weight as given", |o| o.row.name)));
    }
    let o = of(part)?;
    Some((volume * o.row.density / 1000.0, if o.assumed { ASSUMED } else { o.row.name }))
}

/// What a part weighs, as the simulations take it.
#[derive(Clone, Copy, Debug)]
pub struct Weight {
    pub grams: f64,
    /// Its centre of mass, in the world: a printed part's walls weigh more than its infill.
    pub at: ploceus_geom::Vec3,
    pub material: &'static str,
}

/// The weight of a part standing in the design: a printed one with the walls and infill the
/// printer gives, anything else ([`mass_of`]) solid.
pub fn weight_of(part: &PartModel) -> Option<Weight> {
    let (grams, material) = mass_of(part)?;
    let at = part.mass_props()?.centroid;
    let solid = Weight { grams, at, material };
    if part.weighs.is_none()
        && let Some(c) = crate::infill::core_of(part)
        && let Some(v) = part.mass_props().map(|m| m.volume)
    {
        return Some(Weight { grams: grams * (1.0 - c.void_volume / v.max(1e-9)).clamp(0.0, 1.0), at, material });
    }
    if part.given || part.weighs.is_some() || !is_printed(part) {
        return Some(solid);
    }
    Some(crate::printing::shell_of(part).map_or(solid, |s| Weight { grams: grams * s.share, at: s.at, material }))
}

/// What a design may give of a material of its own: its name there, what it is, and an example.
const KEYS: &[(&str, &str)] = &[
    ("density", "2.7 g/cm3"),
    ("E", "69 GPa"),
    ("yield", "276 MPa"),
    ("strength", "310 MPa"),
    ("fatigue", "97 MPa"),
    ("shear", "207 MPa"),
    ("poisson", "0.33"),
    ("elongation", "0.12"),
    ("E_across", "0.9 GPa"),
    ("strength_across", "5 MPa"),
    ("softening", "80 degC"),
    ("service", "150 degC"),
    ("expansion", "23.6e-6"),
    ("conductivity", "167 W/m/K"),
    ("specific_heat", "896 J/kg/K"),
    ("emissivity", "0.85"),
    ("finish", "anodised"),
    ("friction", "0.4"),
    ("bend", "1.5"),
    ("k_factor", "0.42"),
    ("kind", "aluminium"),
    ("made", "machined"),
    ("from", "al6061"),
];

/// Finishes, and how well each radiates against a black surface (textbook tables; it is the coat
/// that radiates, whatever is under it).
const FINISHES: &[(&[&str], f64)] = &[
    (&["anodised", "anodized"], 0.85),
    (&["painted", "powder_coated", "coated", "enamelled"], 0.9),
    (&["blackened", "black_oxide", "blued"], 0.8),
    (&["rusty", "oxidised", "oxidized"], 0.7),
    (&["galvanised", "galvanized"], 0.25),
    (&["plated", "chromed"], 0.1),
    (&["polished"], 0.05),
];

fn class_named(w: &str) -> Option<Class> {
    Some(match w {
        "plastic" => Class::Plastic,
        "aluminium" | "aluminum" => Class::Aluminium,
        "steel" => Class::Steel,
        "stainless" => Class::Stainless,
        "metal" => Class::Metal,
        "wood" => Class::Wood,
        "composite" => Class::Composite,
        "rubber" => Class::Rubber,
        "ceramic" | "glass" => Class::Ceramic,
        _ => return None,
    })
}

/// How a material of a kind is usually made into parts.
fn usual(c: Class) -> Made {
    match c {
        Class::Plastic | Class::Rubber | Class::Ceramic => Made::Moulded,
        Class::Wood | Class::Composite => Made::Cut,
        _ => Made::Machined,
    }
}

/// The materials a file gives itself, in its order. One may start from another above it.
pub(crate) fn read(ev: &Ev, files: &[&File]) -> (Vec<&'static Material>, Vec<Diag>) {
    let mut own: Vec<&'static Material> = Vec::new();
    let mut diags = Vec::new();
    for (k, file) in files.iter().enumerate() {
        for it in &file.items {
            let Item::Settings { kind, name: Some(name), fields, .. } = it else { continue };
            if kind.name != "material" {
                continue;
            }
            let mut said = Vec::new();
            let made = one(ev, &own, name, fields, &mut said);
            // (Another file's own problems are told where that file is read.)
            if k == 0 {
                diags.append(&mut said);
            }
            if let Some(m) = made {
                if let Some(at) = own.iter().position(|o| ploceus_sim::material::same_name(o.name, m.name)) {
                    if k == 0 {
                        diags.push(Diag::error("E0623", format!("the material `{}` is given twice", name.name), name.span).fix("keep one of them, or give it another name"));
                    }
                    own.remove(at);
                }
                own.push(kept(m));
            }
        }
    }
    (own, diags)
}

fn one(ev: &Ev, own: &[&'static Material], name: &Ident, fields: &[(Ident, Expr)], diags: &mut Vec<Diag>) -> Option<Material> {
    let err = |msg: String, at: Span, fix: String| Diag::error("E0623", msg, at).fix(fix);
    let word = |e: &Expr| match ev.eval(e, None, true) {
        Ok(Value::Words(w)) => Some(w.join(" ")),
        Ok(Value::Str(s)) => Some(s),
        _ => None,
    };
    let mut base = None;
    if let Some((_, e)) = fields.iter().find(|(k, _)| k.name == "from") {
        // (A name as written: a word may also be a value's.)
        let n = match &e.kind {
            ploceus_lang::ast::ExprKind::Name(n) => n.clone(),
            _ => word(e).unwrap_or_default(),
        };
        match own.iter().copied().find(|m| ploceus_sim::material::same_name(m.name, &n)).or_else(|| ploceus_sim::material::lookup(&n)) {
            Some(m) => base = Some(m),
            None => {
                diags.push(unknown(&n, e.span, "E0623"));
                return None;
            }
        }
    }
    let kind = fields.iter().find(|(k, _)| k.name == "kind").map(|(_, e)| (word(e).as_deref().and_then(class_named), e.span));
    if let Some((None, at)) = kind {
        diags.push(err("that is not a kind of material".into(), at, "one of plastic, aluminium, steel, stainless, metal, wood, composite, rubber, ceramic, glass".into()));
    }
    let kind = kind.and_then(|k| k.0);
    let made_of = base.map_or(kind.unwrap_or(Class::Metal), |b| kind.unwrap_or(b.class));
    let nan = f64::NAN;
    let mut m = match base {
        Some(b) => b.clone(),
        None => Material {
            e_xy: nan,
            density: nan,
            yield_xy: nan,
            tensile_xy: nan,
            thermal_conductivity: nan,
            specific_heat: nan,
            cte: nan,
            made: usual(made_of),
            ..ploceus_sim::stock::blank(made_of)
        },
    };
    m.name = Box::leak(name.name.clone().into_boxed_str());
    m.aliases = &[];
    m.class = made_of;
    m.solid = None;
    m.sources = "given in the design";
    let mut given: HashMap<&str, f64> = HashMap::new();
    for (key, e) in fields {
        let Some(&(k, ex)) = KEYS.iter().find(|(k, _)| *k == key.name) else {
            let names = KEYS.iter().map(|k| k.0);
            let d = Diag::error("E0623", format!("a material has no `{}`", key.name), key.span);
            diags.push(match suggest(&key.name, names.clone()) {
                Some(s) => d.fix(format!("did you mean `{s}:`?")),
                None => d.fix(format!("a material takes {}", names.collect::<Vec<_>>().join(", "))),
            });
            continue;
        };
        match k {
            "from" | "kind" => continue,
            "made" => {
                match word(e).as_deref().and_then(Made::named) {
                    Some(w) => m.made = w,
                    None => diags.push(err("that is not a way to make a part".into(), e.span, "one of machined, sheet, cut, moulded, cast, printed".into())),
                }
                continue;
            }
            "finish" => {
                match word(e).as_deref().and_then(|w| FINISHES.iter().find(|f| f.0.contains(&w))) {
                    Some(f) => m.emissivity = Some(f.1),
                    None => diags.push(err("that is not a finish Ploceus knows".into(), e.span, format!("one of {}, or how well it radiates: `emissivity: 0.85`", FINISHES.iter().map(|f| f.0[0]).collect::<Vec<_>>().join(", ")))),
                }
                continue;
            }
            _ => {}
        }
        let v = match ev.eval(e, None, true) {
            Ok(v) => v,
            Err(Fail::D(d)) => {
                diags.push(d);
                continue;
            }
            Err(Fail::Cascade(_)) => continue,
        };
        let (dim, what) = match k {
            "density" => (Dim::DENSITY, "a density"),
            "E" | "E_across" | "yield" | "strength" | "strength_across" | "fatigue" | "shear" => (Dim::PRESSURE, "a stress"),
            "softening" | "service" => (Dim::TEMPERATURE, "a temperature"),
            "expansion" => (Dim::PER_KELVIN, "growth per degree"),
            "conductivity" => (Dim::CONDUCTIVITY, "a conductivity"),
            "specific_heat" => (Dim::SPECIFIC_HEAT, "heat per mass and degree"),
            _ => (Dim::NONE, "a plain number"),
        };
        let x = match v {
            Value::Num(x, Some(d)) if d == dim => x,
            Value::Num(x, None) if dim == Dim::NONE || dim == Dim::PER_KELVIN => x,
            other => {
                diags.push(err(format!("`{k}` is {what}, got {}", other.describe()), e.span, format!("e.g. `{k}: {ex}`")));
                continue;
            }
        };
        let x = match k {
            "density" => x * 1e9,
            "softening" | "service" => x - ZERO_C,
            "specific_heat" => x * 1e-6,
            _ => x,
        };
        let fits = match k {
            "poisson" => (0.0..0.5).contains(&x),
            "elongation" => x > 0.0 && x < 20.0,
            "softening" | "service" => x > -50.0,
            "expansion" | "bend" => x >= 0.0,
            "friction" => (0.0..3.0).contains(&x),
            "k_factor" => (0.0..=0.5).contains(&x),
            "emissivity" => x > 0.0 && x <= 1.0,
            _ => x > 0.0,
        };
        if !fits {
            diags.push(err(format!("`{k}` cannot be that"), e.span, format!("e.g. `{k}: {ex}`")));
            continue;
        }
        given.insert(k, x);
    }
    let get = |k: &str| given.get(k).copied();
    let set = |to: &mut f64, k: &str| {
        if let Some(x) = given.get(k) {
            *to = *x;
        }
    };
    set(&mut m.density, "density");
    set(&mut m.poisson, "poisson");
    set(&mut m.cte, "expansion");
    set(&mut m.thermal_conductivity, "conductivity");
    set(&mut m.specific_heat, "specific_heat");
    set(&mut m.friction, "friction");
    m.emissivity = get("emissivity").or(m.emissivity);
    if let Some(b) = get("bend") {
        m.bend = Some(b);
    }
    m.neutral = get("k_factor").or(m.neutral);
    // Along and across: a base with a grain keeps the share it had across, unless it is given.
    let old = (m.e_xy, m.tensile_xy, m.yield_xy);
    let across = |m: &Material| m.grain == Grain::Along;
    let strong = if across(&m) { (m.e_z, m.tensile_z) } else { (m.e_xy, m.tensile_xy) };
    let grown = |new: Option<f64>, was: f64| new.map_or(1.0, |n| if was.is_finite() && was > 0.0 { n / was } else { f64::NAN });
    let e = get("E");
    let (y, s) = (get("yield"), get("strength"));
    if base.is_none() {
        m.e_xy = e.unwrap_or(nan);
        m.yield_xy = y.or(s).unwrap_or(nan);
        m.tensile_xy = s.or(y).unwrap_or(nan);
        (m.e_z, m.tensile_z) = (m.e_xy, m.tensile_xy);
        // Weaker (or, for wood, stronger along) one way.
        if get("E_across").is_some() || get("strength_across").is_some() {
            m.grain = if m.class == Class::Wood { Grain::Along } else { Grain::Sheet };
            let (e2, s2) = (get("E_across").unwrap_or(m.e_xy), get("strength_across").unwrap_or(m.tensile_xy));
            if m.grain == Grain::Along {
                (m.e_xy, m.tensile_xy) = (e2, s2);
                m.yield_xy = s2;
            } else {
                (m.e_z, m.tensile_z) = (e2, s2);
            }
        }
        m.brittle = y.is_none();
        for (k, has) in [("density", m.density.is_finite()), ("E", m.e_xy.is_finite()), ("yield", m.yield_xy.is_finite())] {
            if !has {
                diags.push(err(format!("`{}` has no `{k}`", name.name), name.span, format!("add `{k}: {}`, or start from one Ploceus knows: `material {} from al6061 {{ … }}`", KEYS.iter().find(|x| x.0 == k).map_or("", |x| x.1), name.name)));
                return None;
            }
        }
        m.elongation_xy = get("elongation").unwrap_or(if m.class.is_metal() { 0.05 } else { 0.02 });
        m.elongation_z = m.elongation_xy;
    } else {
        let (fe, fs) = (grown(e, strong.0), grown(s, strong.1));
        m.e_xy *= fe;
        m.e_z *= fe;
        m.tensile_xy *= fs;
        m.tensile_z *= fs;
        m.yield_xy = y.unwrap_or(if m.brittle { old.2 * fs } else { old.2 });
        // A yield given over the strength it had carries the strength up with it.
        if m.yield_xy > m.tensile_xy {
            let f = m.yield_xy / m.tensile_xy;
            m.tensile_xy *= f;
            m.tensile_z *= f;
        }
        if s.is_some() && y.is_none() {
            m.yield_xy = m.yield_xy.min(m.tensile_xy);
        }
        // A strength given: what it takes over and over goes with it.
        let f = m.tensile_xy / old.1;
        if f != 1.0 {
            m.fatigue = m.fatigue.map(|c| SnCurve { sf: c.sf * f, ..c });
        }
        if let Some(x) = get("elongation") {
            m.elongation_z *= x / m.elongation_xy;
            m.elongation_xy = x;
        }
        if m.grain != Grain::Even {
            if let Some(x) = get("E_across") {
                if across(&m) { m.e_xy = x } else { m.e_z = x }
            }
            if let Some(x) = get("strength_across") {
                if across(&m) {
                    m.fatigue = m.fatigue.map(|c| SnCurve { sf: c.sf * x / m.tensile_xy, ..c });
                    (m.tensile_xy, m.yield_xy) = (x, x);
                } else {
                    m.tensile_z = x;
                }
            }
        }
        m.shear_z = m.shear_z.map(|x| x * f);
        (m.g_plane, m.shear_plane) = (m.g_plane.map(|x| x * fe), m.shear_plane.map(|x| x * f));
    }
    if let Some(x) = get("shear") {
        m.shear_z = Some(x);
    }
    if let Some(x) = get("fatigue") {
        // As data sheets give it: at a million cycles for a steel, which keeps it, and at 5e8 for
        // what always loses more.
        let steel = matches!(m.class, Class::Steel | Class::Stainless);
        let (n, knee) = if steel { (1e6, Some(1e6)) } else if m.class.is_metal() { (5e8, None) } else { (1e6, None) };
        let top = m.tensile_xy.max(m.tensile_z);
        if x >= 0.9 * top {
            diags.push(err("a fatigue strength is well under the strength".into(), name.span, format!("under {} MPa here", ploceus_lang::units::trim((0.9 * top).round()))));
        } else {
            // (Kept as a share of what it takes along `xy`: wood is given along its grain, `z`.)
            // (An aluminium's is of a bar bent as it turns: pulled, it bears three quarters of that.)
            let c = SnCurve::through(top, if m.class == Class::Aluminium { 0.75 * x } else { x }, n, knee);
            m.fatigue = Some(SnCurve { sf: c.sf * m.tensile_xy / top, ..c });
        }
    }
    if let Some(t) = get("softening") {
        (m.hdt, m.softening, m.warm) = (t, t, (t, t));
    }
    if let Some(t) = get("service") {
        m.warm = (t, t);
    }
    ploceus_sim::stock::finish(&mut m, base.is_none() || e.is_some() || y.is_some() || s.is_some() || get("fatigue").is_some());
    Some(m)
}

/// A name no material has.
pub(crate) fn unknown(name: &str, at: Span, code: &'static str) -> Diag {
    let mut names: Vec<&str> = all().flat_map(|m| std::iter::once(m.name).chain(m.aliases.iter().copied())).collect();
    names.extend(crate::printer::own_names());
    let d = Diag::error(code, format!("`{name}` is not a material Ploceus knows"), at);
    match suggest(name, names.iter().copied()) {
        Some(s) => d.fix(format!("did you mean `{s}`?")),
        None => d.fix(format!("`ploceus docs materials` lists them; or give your own: `material {} {{ density: 2.7 g/cm3, E: 69 GPa, yield: 276 MPa }}` with its own figures (these are aluminium's)", if name.chars().all(|c| c.is_alphanumeric() || c == '_') && !name.is_empty() { name } else { "mine" })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_a_pla_cube() {
        assert_eq!(lookup("petg").unwrap().name, "PETG");
        assert_eq!(lookup("Aluminum").unwrap().name, "Aluminium 6061-T6");
        assert_eq!(lookup("PLA+").unwrap().name, "PLA");
        assert!(lookup("unobtainium").is_none());
        let m = crate::evaluate("part cube material PLA {\n  b = box(10, 10, h: 10)\n}\n");
        let (g, name) = mass_of(&m.parts[0]).unwrap();
        assert!((g - 1.24).abs() < 1e-9, "{g}");
        assert_eq!(name, "PLA");
        let m = crate::evaluate("part cube reference {\n  b = box(10, 10, h: 10)\n}\n");
        assert_eq!(mass_of(&m.parts[0]).unwrap().1, ASSUMED);
        let m = crate::evaluate("part cube {\n  b = box(10, 10, h: 10)\n}\n");
        assert!(mass_of(&m.parts[0]).is_none());
        assert!(m.diags.iter().any(|d| d.code == "E0622" && d.message == "`cube` has no material"), "{:?}", m.diags);
        let m = crate::evaluate("part cube material unobtainium {\n  b = box(10, 10, h: 10)\n}\n");
        assert!(mass_of(&m.parts[0]).is_none());
    }
}
