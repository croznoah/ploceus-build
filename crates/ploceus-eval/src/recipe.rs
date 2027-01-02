//! `assembly { body; make wings "Wings" { slide, wing }; wings; check "Turn the crank." }`: how a
//! person puts the design together, as its author says it. Here the names are looked up; the
//! steps are made in `guide`, which also finds out whether all of it can go in that way.
//!
//! What a step names is a part, all that a `for` makes of one (`peg` for `peg1`, `peg2` …, or one
//! of them, `peg[2]`), what a `make` above puts together, what an `include … as` brings in (which
//! goes in as one where that file has an `assembly` of its own), or a `group`.
//!
//! Nothing here changes a part, so what is wrong with it is only ever a warning.

use crate::files::{Child, Plan};
use crate::groups::Group;
use ploceus_lang::ast::{Going, Ident, Item};
use ploceus_lang::diag::suggest;
use ploceus_lang::{Diag, Span};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Recipe {
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Step { goes: Vec<Goes>, notes: Vec<String>, span: Span },
    /// Put together by itself, before the line that has it go in.
    Make { name: String, title: Option<String>, lines: Vec<Line>, span: Span },
    /// What to try after the step above.
    Check(String),
}

/// What goes in in a step.
#[derive(Clone, Debug, PartialEq)]
pub enum Goes {
    Part(String),
    Made(String),
}

impl Recipe {
    /// Every part it names.
    pub fn parts(&self) -> Vec<&str> {
        fn look<'a>(of: &'a [Line], out: &mut Vec<&'a str>) {
            for l in of {
                match l {
                    Line::Step { goes, .. } => out.extend(goes.iter().filter_map(|g| if let Goes::Part(p) = g { Some(p.as_str()) } else { None })),
                    Line::Make { lines, .. } => look(lines, out),
                    Line::Check(_) => {}
                }
            }
        }
        let mut out = vec![];
        look(&self.lines, &mut out);
        out
    }
}

/// How an unknown name could be meant.
const LEFT_OUT: &str = "name parts, and what a `make` above puts together: screws, nuts and inserts of `hardware` lines go in by themselves";

/// The design's own recipe, and what is wrong with it. `whole`: every part is known.
pub(crate) fn read(plan: &Plan, groups: &[Group], whole: bool) -> (Option<Recipe>, Vec<Diag>) {
    let mut r = Reading { plan, groups, whole, used: HashSet::new(), said: vec![] };
    let lines = r.unit(0);
    (lines.filter(|l| !l.is_empty()).map(|lines| Recipe { lines }), r.said)
}

struct Reading<'a> {
    plan: &'a Plan,
    groups: &'a [Group],
    whole: bool,
    /// The parts that have gone in somewhere.
    used: HashSet<String>,
    said: Vec<Diag>,
}

/// `peg[2]`, `peg_2` and `peg2` are one name.
fn plain(name: &str) -> String {
    let mut out = String::new();
    let mut c = name.replace("][", "_").replace(['[', ']'], "").chars().collect::<Vec<_>>().into_iter().peekable();
    while let Some(x) = c.next() {
        // (Not between two numbers: `hole1_2` is not `hole12`.)
        if x == '_' && c.peek().is_some_and(char::is_ascii_digit) && !out.ends_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        out.push(x);
    }
    out
}

/// `part` is `name` with the number a `for` gives it.
fn one_of(part: &str, name: &str) -> bool {
    part.strip_prefix(name).map(|r| r.trim_start_matches('_')).is_some_and(|r| !r.is_empty() && r.split('_').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
}

impl Reading<'_> {
    /// The recipe of one file (none: it has none).
    fn unit(&mut self, u: usize) -> Option<Vec<Line>> {
        let plan = self.plan;
        let blocks: Vec<&[Going]> = plan.units[u].ast.items.iter().filter_map(|i| if let Item::Assembly { lines, .. } = i { Some(lines.as_slice()) } else { None }).collect();
        if blocks.is_empty() {
            return None;
        }
        let all = parts(plan, u);
        Some(self.lines(u, &blocks.concat(), &all, &[]))
    }

    fn lines(&mut self, u: usize, of: &[Going], all: &[String], outer: &[String]) -> Vec<Line> {
        let mut out: Vec<Line> = vec![];
        let mut made: Vec<(String, Span, bool)> = vec![];
        for l in of {
            match l {
                Going::Check { text, span } => {
                    if out.iter().any(|l| matches!(l, Line::Step { .. })) {
                        out.push(Line::Check(text.clone()));
                    } else {
                        self.said.push(Diag::warning("W0691", "there is nothing to try before the first step", *span).fix("put the `check` line after the step that makes it work"));
                    }
                }
                Going::Make { name, title, lines, span } => {
                    if made.iter().any(|m| m.0 == name.name) {
                        self.said.push(Diag::warning("W0691", format!("`{}` is made twice", name.name), name.span).fix("give one of them another name"));
                        continue;
                    }
                    let known: Vec<String> = outer.iter().cloned().chain(made.iter().map(|m| m.0.clone())).collect();
                    let lines = self.lines(u, lines, all, &known);
                    if !lines.iter().any(|l| matches!(l, Line::Step { .. })) {
                        self.said.push(Diag::warning("W0691", format!("nothing is put together in `make {}`", name.name), *span).fix("name the parts of it, the one the rest goes on first, or take it out"));
                        continue;
                    }
                    made.push((name.name.clone(), name.span, false));
                    out.push(Line::Make { name: name.name.clone(), title: title.clone(), lines, span: *span });
                }
                Going::Step { goes, notes, span } => {
                    let mut g: Vec<Goes> = vec![];
                    for n in goes {
                        if let Some(m) = made.iter_mut().find(|m| m.0 == n.name) {
                            if std::mem::replace(&mut m.2, true) {
                                self.twice(n);
                            } else {
                                g.push(Goes::Made(n.name.clone()));
                            }
                            continue;
                        }
                        g.extend(self.find(u, n, all, of, &mut out));
                    }
                    if !g.is_empty() {
                        out.push(Line::Step { goes: g, notes: notes.clone(), span: *span });
                    }
                }
            }
        }
        // (Said to be made, it goes in, last if nothing says when.)
        for (name, span, _) in made.into_iter().filter(|m| !m.2) {
            self.said.push(Diag::warning("W0691", format!("`{name}` is put together, and nothing says when it goes in"), span).fix(format!("add a line `{name}` where it goes in")));
            out.push(Line::Step { goes: vec![Goes::Made(name)], notes: vec![], span });
        }
        out
    }

    fn twice(&mut self, n: &Ident) {
        self.said.push(Diag::warning("W0691", format!("`{}` goes in twice", n.name), n.span).fix("name it once, in the step where it goes in: in a `make`, or outside it"));
    }

    fn find(&mut self, u: usize, n: &Ident, all: &[String], of: &[Going], out: &mut Vec<Line>) -> Vec<Goes> {
        let plan = self.plan;
        let name = plain(&n.name);
        let exact = all.iter().find(|p| **p == n.name).or_else(|| all.iter().find(|p| plain(p) == name));
        let mut found: Vec<String> = exact.cloned().into_iter().collect();
        if found.is_empty() {
            found = all.iter().filter(|p| one_of(p, &n.name)).cloned().collect();
        }
        if found.is_empty() {
            // What a file brings in, as one where it says how that is put together.
            let brought = plan.units[u].ast.items.iter().find_map(|i| match i {
                Item::Include { name: Some(a), span, .. } if a.name == n.name => if let Some(Child::Unit(c)) = plan.units[u].children.get(&span.start) { Some(*c) } else { None },
                _ => None,
            });
            if let Some(c) = brought {
                if !parts(plan, c).iter().any(|p| self.used.contains(p))
                    && let Some(lines) = self.unit(c)
                {
                    out.push(Line::Make { name: n.name.clone(), title: None, lines, span: n.span });
                    return vec![Goes::Made(n.name.clone())];
                }
                found = parts(plan, c);
            }
        }
        if found.is_empty() {
            let inside = |g: &Group| std::iter::successors(Some(g), |g| self.groups.iter().find(|o| Some(&o.name) == g.inside.as_ref())).any(|g| g.name == n.name);
            found = self.groups.iter().filter(|g| inside(g)).flat_map(|g| g.parts.iter().cloned()).collect();
        }
        if found.is_empty() {
            if self.whole {
                let later = of.iter().any(|l| matches!(l, Going::Make { name, .. } if name.name == n.name));
                let fix = if later { format!("it is made further down: put `make {}` above the step it goes in", n.name) } else { suggest(&n.name, all.iter().map(String::as_str)).map_or(LEFT_OUT.into(), |s| format!("did you mean `{s}`?")) };
                self.said.push(Diag::warning("W0691", format!("`{}` goes in in a step, and there is no such part", n.name), n.span).fix(fix));
            }
            return vec![];
        }
        // (Those of several that have their own step are left out here.)
        let new: Vec<Goes> = found.into_iter().filter(|p| self.used.insert(p.clone())).map(Goes::Part).collect();
        if new.is_empty() {
            self.twice(n);
        }
        new
    }
}

/// The parts of a file and of those it includes.
fn parts(plan: &Plan, u: usize) -> Vec<String> {
    let mut out = vec![];
    plan.order_into(u, &mut out);
    out.into_iter().map(|x| x.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_numbers() {
        assert_eq!(plain("peg[2]"), "peg2");
        assert_eq!(plain("peg_2"), "peg2");
        assert_eq!(plain("hole[1][2]"), "hole1_2");
        assert_eq!(plain("leg_front_2"), "leg_front2");
        assert!(one_of("peg3", "peg") && one_of("peg_3", "peg") && one_of("peg1_2", "peg") && !one_of("pegs", "peg") && !one_of("peg_a", "peg"));
    }
}
