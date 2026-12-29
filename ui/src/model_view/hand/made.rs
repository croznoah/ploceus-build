//! What a part is made of and how: menus on its card, each pick a word of the part's first line, or
//! of the printer's, which is one for the whole design.

use ploceus_eval::material::{self, Class, Made};

use super::numbers;
use crate::american::american;
use crate::model_view::menu::made_title;
use crate::real::{Build, Part};
use crate::widgets::{MenuItem, sub_pick};

/// Which of the two is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Of {
    /// Its material, how it is made and the side it lies on. (Its color: `paint.rs`.)
    Part,
    /// How full it is, and how it is printed.
    Print,
}

/// Something to say in the design.
#[derive(Clone, PartialEq, Debug)]
pub enum Say {
    /// Of the part: the word, and what it is (none: no longer said).
    Part(&'static str, Option<String>),
    Printer(&'static str, String),
}

/// A menu, and what each of its picks says.
#[derive(Default)]
pub struct Choices {
    pub items: Vec<MenuItem>,
    says: Vec<(Option<Say>, Vec<Say>)>,
}

impl Choices {
    fn one(&mut self, label: impl Into<String>, on: bool, say: Say) {
        self.items.push(MenuItem::plain(label).checked(on));
        self.says.push((Some(say), vec![]));
    }

    fn line(&mut self) {
        self.items.push(MenuItem::Sep);
        self.says.push((None, vec![]));
    }

    fn many(&mut self, label: &str, now: Option<String>, all: Vec<(String, bool, Say)>) {
        let on = all.iter().any(|a| a.1);
        let sub = all.iter().map(|a| MenuItem::plain(a.0.clone()).checked(a.1)).collect();
        let item = MenuItem::plain(label).checked(on && now.is_none()).sub(sub);
        self.items.push(if let Some(n) = now { item.note(n) } else { item });
        self.says.push((None, all.into_iter().map(|a| a.2).collect()));
    }

    /// What the pick `i` of its menu says.
    pub fn says(&self, i: usize) -> Option<Say> {
        let (i, j) = sub_pick(i);
        let (one, more) = self.says.get(i)?;
        match j {
            Some(j) => more.get(j).cloned(),
            None => one.clone(),
        }
    }
}

const KINDS: [(Class, &str); 9] = [
    (Class::Plastic, "Plastic"),
    (Class::Aluminium, "Aluminum"),
    (Class::Steel, "Steel"),
    (Class::Stainless, "Stainless steel"),
    (Class::Metal, "Other metals"),
    (Class::Wood, "Wood"),
    (Class::Composite, "Composite"),
    (Class::Rubber, "Rubber"),
    (Class::Ceramic, "Glass and ceramic"),
];

const MADE: [(Made, &str); 6] = [(Made::Printed, "printed"), (Made::Machined, "machined"), (Made::Sheet, "sheet"), (Made::Cut, "cut"), (Made::Moulded, "moulded"), (Made::Cast, "cast")];

const SIDES: [(&str, Option<&str>); 8] = [
    ("As modeled", None),
    ("Pick the best one", Some("auto")),
    ("On its top", Some("+z")),
    ("On its front", Some("-y")),
    ("On its back", Some("+y")),
    ("On its left", Some("-x")),
    ("On its right", Some("+x")),
    ("On its bottom", Some("-z")),
];

/// How a design writes a material: a word that means it and no other.
fn word(m: &'static material::Material) -> Option<String> {
    let plain = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).collect::<String>();
    [m.name].into_iter().chain(m.aliases.iter().copied()).map(plain).find(|w| w.starts_with(|c: char| c.is_ascii_alphabetic()) && material::lookup(w).is_some_and(|x| x.name == m.name))
}

pub fn choices(of: Of, b: &Build, part: &Part, src: &str) -> Choices {
    let mut c = Choices::default();
    if of == Of::Print {
        let m = &b.machine;
        let full = (m.infill * 1000.0).round() / 10.0;
        for v in [5.0, 10.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0, 75.0, 100.0] {
            c.one(if v == 100.0 { "Solid".into() } else { format!("{v}% full") }, (full - v).abs() < 0.05, Say::Printer("infill", format!("{v}")));
        }
        c.line();
        let list = |all: &[f64], now: f64, unit: &str, word: &'static str| all.iter().map(|v| (format!("{v}{unit}"), (now - v).abs() < 1e-6, Say::Printer(word, if unit.is_empty() { format!("{v}") } else { format!("{v} mm") }))).collect::<Vec<_>>();
        c.many("Walls", Some(format!("{}", m.walls)), list(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0], m.walls, "", "walls"));
        c.many("Layer height", Some(format!("{} mm", m.layer)), list(&[0.08, 0.12, 0.16, 0.2, 0.24, 0.28, 0.32], m.layer, " mm", "layer"));
        c.many("Nozzle", Some(format!("{} mm", m.nozzle)), list(&[0.2, 0.4, 0.6, 0.8], m.nozzle, " mm", "nozzle"));
        c.line();
        // (There is one printer to a design.)
        c.items.push(MenuItem::plain("For every printed part").disabled(true));
        c.says.push((None, vec![]));
        return c;
    }
    let is = part.of.as_ref().map(|o| o.row.name);
    let all: Vec<&'static material::Material> = material::all().collect();
    let list = |fits: &dyn Fn(&material::Material) -> bool| {
        all.iter().filter(|m| fits(m)).filter_map(|m| {
            let name = american(m.name);
            let name = name.split(" (").next().unwrap_or(&name).to_string();
            Some((name, is == Some(m.name), Say::Part("material", Some(word(m)?))))
        }).collect::<Vec<_>>()
    };
    c.many("3D printing", None, list(&|m| m.made == Made::Printed));
    for (class, name) in KINDS {
        let of = list(&|m| m.class == class && m.made != Made::Printed);
        if !of.is_empty() {
            c.many(name, None, of);
        }
    }
    c.line();
    let said = |w: &str| numbers::said(src, part.name, w);
    let made = said("made");
    let mut ways = vec![("The usual way".to_string(), made.is_none(), Say::Part("made", None))];
    ways.extend(MADE.map(|(m, w)| (made_title(m).to_string(), made.as_deref() == Some(w), Say::Part("made", Some(w.into())))));
    let how = part.made.or(part.of.as_ref().map(|o| o.made));
    c.many("How it's made", how.map(|m| made_title(m).into()), ways);
    if how.is_none_or(|m| m == Made::Printed) {
        let lies = said("print");
        let sides = SIDES.map(|(n, w)| (n.to_string(), lies.as_deref() == w, Say::Part("print", w.map(str::to_string)))).to_vec();
        let now = SIDES.iter().find(|s| s.1 == lies.as_deref()).map_or("On its top", |s| s.0);
        c.many("Lies on the bed", Some(now.into()), sides);
    }
    c
}

/// The design with it said, and what to call that.
pub fn put(src: &str, part: &str, say: &Say) -> Option<(String, String)> {
    let of = super::pretty(part);
    Some(match say {
        Say::Part(word, to) => {
            let what = match *word {
                "material" => "material",
                "made" => "making",
                _ => "print side",
            };
            (numbers::say(src, part, word, to.as_deref())?, format!("{of}: {what} changed"))
        }
        Say::Printer(word, to) => (
            numbers::printer(src, word, to),
            match *word {
                "infill" => format!("Infill {to}%"),
                "walls" => format!("{to} walls"),
                "layer" => format!("Layers {to} high"),
                _ => format!("Nozzle {to}"),
            },
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::real::sketch;

    const SRC: &str = "design t \"T\"\n\npart a material PLA {\n  body = box(40, 30, h: 20)\n}\n";

    #[test]
    fn everything_there_is_to_pick_for_a_part_builds() {
        let b = sketch(SRC, None);
        let part = b.part("a").unwrap();
        for of in [Of::Part, Of::Print] {
            let c = choices(of, &b, part, SRC);
            assert_eq!(c.items.len(), c.says.len());
            for say in c.says.iter().flat_map(|s| s.0.iter().chain(&s.1)) {
                let (to, _) = put(SRC, "a", say).unwrap();
                let b = sketch(&to, None);
                assert_eq!(b.errors, 0, "{say:?}: {to}: {:?}", b.diags.iter().filter(|d| d.error).map(|d| &d.message).collect::<Vec<_>>());
                match say {
                    Say::Part("material", Some(w)) => assert_eq!(b.part("a").unwrap().of.as_ref().map(|o| o.row.name), material::lookup(w).map(|m| m.name)),
                    Say::Printer("infill", v) => assert!((b.machine.infill * 100.0 - v.parse::<f64>().unwrap()).abs() < 1e-6),
                    _ => {}
                }
            }
        }
        // (What there is now is the one that is marked.)
        assert!(choices(Of::Part, &b, part, SRC).says.iter().map(|s| s.1.len()).sum::<usize>() > 60);
    }
}
