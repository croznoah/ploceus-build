//! `group drivetrain "Drive train" { axle, group gears { mid_gear, axle_gear } }`: parts that belong
//! together, for finding one's way in a design of many. Nothing about the parts changes, so what is
//! wrong with a group is only ever a warning.
//!
//! A name in one stands for that part, for all that a `for` makes of it (`peg` for `peg1`, `peg2` …),
//! for another group, which is then inside it, or for all an `include … as` brings in. That is a
//! group by itself, with the file's own groups inside it; the design's own say more, where both have
//! a part.

use crate::files::{Child, Plan};
use ploceus_lang::Diag;
use ploceus_lang::ast::{self, Ident, Item};
use ploceus_lang::diag::suggest;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// No other group has it.
    pub name: String,
    /// What to call it, where its name does not do.
    pub title: Option<String>,
    /// Its parts, in the order it names them, without those of the groups inside it. No part is in
    /// two groups.
    pub parts: Vec<String>,
    /// The group it is in, which is before it.
    pub inside: Option<String>,
}

/// A group with those inside it.
struct Tree {
    name: String,
    title: Option<String>,
    parts: Vec<String>,
    groups: Vec<Tree>,
    /// Nobody wrote it: it is what an `include … as` brings in.
    brought: bool,
}

impl Tree {
    fn count(&self) -> usize {
        self.parts.len() + self.groups.iter().map(Tree::count).sum::<usize>()
    }

    /// Without what is no help: a group of nothing, and one nobody wrote that has one part, or only
    /// another such group.
    fn tidy(&mut self) {
        for mut g in std::mem::take(&mut self.groups) {
            g.tidy();
            match g.count() {
                0 => {}
                1 if g.brought => self.parts.extend(g.parts.into_iter().chain(g.groups.into_iter().flat_map(|g| g.parts))),
                _ => self.groups.push(g),
            }
        }
        if self.parts.is_empty() && self.groups.len() == 1 && self.groups[0].brought {
            let g = self.groups.remove(0);
            (self.parts, self.groups) = (g.parts, g.groups);
        }
    }

    fn flat(self, inside: Option<&str>, taken: &mut HashSet<String>, out: &mut Vec<Group>) {
        // (Two groups may each have a `gears` inside.)
        let mut name = self.name.clone();
        if let Some(i) = inside.filter(|_| taken.contains(&name)) {
            name = format!("{i}_{name}");
        }
        let (stem, mut n) = (name.clone(), 2);
        while !taken.insert(name.clone()) {
            name = format!("{stem}_{n}");
            n += 1;
        }
        out.push(Group { name: name.clone(), title: self.title, parts: self.parts, inside: inside.map(String::from) });
        for g in self.groups {
            g.flat(Some(&name), taken, out);
        }
    }
}

/// The numbers a `for` puts after a name: `3`, `1_2`.
fn numbered(rest: &str) -> bool {
    !rest.is_empty() && rest.split('_').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The design's groups, and what is wrong with them. `whole`: every part is known, so a name that is
/// none is a mistake.
pub(crate) fn read(plan: &Plan, whole: bool) -> (Vec<Group>, Vec<Diag>) {
    let mut r = Reading { plan, whole, had: HashSet::new(), said: vec![] };
    let groups = r.unit(0, "");
    let mut all = Tree { name: String::new(), title: None, parts: vec![], groups, brought: false };
    all.tidy();
    // (All of it in one group is no group.)
    if let [one] = all.groups.as_slice()
        && one.brought
        && one.count() == parts(plan, 0).len()
    {
        all.groups = all.groups.remove(0).groups;
    }
    let (mut out, mut taken) = (Vec::new(), HashSet::new());
    all.groups.into_iter().for_each(|g| g.flat(None, &mut taken, &mut out));
    (out, r.said)
}

/// Where a design says which parts belong together: those it says nothing of.
pub(crate) fn note(plan: &Plan, groups: &[Group]) -> Option<crate::Note> {
    const MOST: usize = 12;
    if !plan.units[0].ast.items.iter().any(|i| matches!(i, Item::Group(_))) {
        return None;
    }
    let had: HashSet<&str> = groups.iter().flat_map(|g| &g.parts).map(String::as_str).collect();
    // (What is there only to show what the design goes on is none of its parts.)
    let given: HashSet<&str> = plan.units.iter().flat_map(|u| &u.ast.items).filter_map(|i| if let Item::Part(p) = i { Some(p) } else { None }).filter(|p| p.modifiers.iter().any(|(m, _)| m.name == "reference")).map(|p| p.name.name.as_str()).collect();
    let all = parts(plan, 0);
    let left: Vec<String> = all.iter().filter(|p| !had.contains(p.as_str()) && !given.contains(p.as_str())).map(|p| format!("`{p}`")).collect();
    let more = left.len().saturating_sub(MOST);
    let names = format!("{}{}", left[..left.len() - more].join(", "), if more > 0 { format!(" and {more} more") } else { String::new() });
    let (is, it) = if left.len() == 1 { ("is", "it") } else { ("are", "each") };
    (!left.is_empty()).then(|| crate::Note::new("N0690", format!("groups: {names} {is} in no group: put {it} in the `group` it belongs to, unless it stands by itself (a frame, a base)")))
}

/// The parts of a unit and of the files it includes, in the order they are built.
fn parts(plan: &Plan, u: usize) -> Vec<String> {
    let mut out = Vec::new();
    plan.order_into(u, &mut out);
    out.into_iter().map(|x| x.0).collect()
}

/// A `group` of a unit as it is read.
struct Written<'a> {
    of: &'a ast::Group,
    /// The one it is inside.
    up: Option<usize>,
    parts: Vec<String>,
    /// Groups inside it that are not this unit's own.
    groups: Vec<Tree>,
}

fn written<'a>(g: &'a ast::Group, up: Option<usize>, out: &mut Vec<Written<'a>>, said: &mut Vec<Diag>) {
    if out.iter().any(|o| o.up == up && o.of.name.name == g.name.name) {
        said.push(Diag::warning("W0690", format!("there are two groups `{}`", g.name.name), g.name.span).fix("put their parts in one, or call one of them something else"));
        return;
    }
    let me = out.len();
    out.push(Written { of: g, up, parts: vec![], groups: vec![] });
    g.groups.iter().for_each(|i| written(i, Some(me), out, said));
}

/// `a` is `b`, or `b` is somewhere inside it.
fn holds(all: &[Written], a: usize, b: usize) -> bool {
    std::iter::successors(Some(b), |i| all[*i].up).any(|i| i == a)
}

struct Reading<'a> {
    plan: &'a Plan,
    whole: bool,
    /// The parts that are in a group.
    had: HashSet<String>,
    said: Vec<Diag>,
}

impl Reading<'_> {
    fn twice(&mut self, what: &str, (first, second): (&str, &str), at: &Ident) {
        self.said.push(Diag::warning("W0690", format!("`{what}` is in two groups, `{first}` and `{second}`: it is shown in the first"), at.span).fix("it is in one group: take it out of the other"));
    }

    /// The groups of a unit, whose names all begin with `under`.
    fn unit(&mut self, u: usize, under: &str) -> Vec<Tree> {
        let plan = self.plan;
        let unit = &plan.units[u];
        let all = parts(plan, u);
        let mut own: Vec<Written> = vec![];
        for it in &unit.ast.items {
            if let Item::Group(g) = it {
                written(g, None, &mut own, &mut self.said);
            }
        }
        let includes: Vec<(Option<&str>, usize)> = unit.ast.items.iter().filter_map(|it| if let Item::Include { name, span, .. } = it { Some((name.as_ref().map(|n| n.name.as_str()), span)) } else { None }).filter_map(|(n, s)| if let Some(Child::Unit(c)) = unit.children.get(&s.start) { Some((n, *c)) } else { None }).collect();

        // The parts they name, and what else they do.
        let (mut mine, mut order): (HashMap<String, usize>, Vec<String>) = Default::default();
        let mut others: Vec<(usize, &Ident)> = vec![];
        for i in 0..own.len() {
            let of = own[i].of;
            for n in &of.parts {
                let found: Vec<&String> = if all.contains(&n.name) {
                    vec![&n.name]
                } else if includes.iter().any(|x| x.0 == Some(n.name.as_str())) || own.iter().enumerate().any(|(j, o)| j != i && o.of.name.name == n.name) {
                    vec![]
                } else {
                    all.iter().filter(|p| p.strip_prefix(n.name.as_str()).is_some_and(numbered)).collect()
                };
                if found.is_empty() {
                    others.push((i, n));
                }
                for p in found {
                    match mine.get(p).copied() {
                        None => {
                            mine.insert(p.clone(), i);
                            order.push(p.clone());
                        }
                        // (Named by a group and by one inside it, it is in that.)
                        Some(g) if holds(&own, g, i) => _ = mine.insert(p.clone(), i),
                        Some(g) if holds(&own, i, g) => {}
                        Some(g) => self.twice(p, (&own[g].of.name.name, &of.name.name), n),
                    }
                }
            }
        }
        for p in order {
            if self.had.insert(p.clone()) {
                own[mine[&p]].parts.push(p);
            }
        }

        // What the files it includes bring.
        let (mut brought, mut loose): (Vec<(&str, Option<Tree>)>, Vec<Tree>) = Default::default();
        for (name, c) in includes {
            let Some(name) = name else {
                loose.extend(self.unit(c, under));
                continue;
            };
            let groups = self.unit(c, &format!("{under}{name}_"));
            let parts = parts(plan, c).into_iter().filter(|p| self.had.insert(p.clone())).collect();
            brought.push((name, Some(Tree { name: format!("{under}{name}"), title: None, parts, groups, brought: true })));
        }
        let mut put: HashMap<&str, usize> = HashMap::new();
        for (i, n) in others {
            let of = own[i].of;
            let tree = match brought.iter_mut().find(|b| b.0 == n.name) {
                Some(b) => b.1.take(),
                None => match own.iter().position(|o| o.of.name.name == n.name && o.up.is_none()).or_else(|| own.iter().position(|o| o.of.name.name == n.name)) {
                    Some(j) if holds(&own, j, i) => {
                        self.said.push(Diag::warning("W0690", format!("group `{}` is inside itself", n.name), n.span).fix(format!("take `{}` out of `{}`", n.name, of.name.name)));
                        continue;
                    }
                    Some(j) => {
                        match own[j].up {
                            Some(g) if g != i => self.twice(&n.name, (&own[g].of.name.name, &of.name.name), n),
                            _ => own[j].up = Some(i),
                        }
                        continue;
                    }
                    None => loose.iter().position(|t| t.name == format!("{under}{}", n.name)).map(|k| loose.remove(k)),
                },
            };
            match (tree, put.get(n.name.as_str())) {
                // (`group left_leg "Left leg" { left }`: what is brought in, by another name.)
                (Some(t), _) if t.brought && (of.parts.len() == 1 && of.groups.is_empty() || n.name == of.name.name) => {
                    own[i].parts.extend(t.parts);
                    own[i].groups.extend(t.groups);
                }
                (Some(t), _) => own[i].groups.push(t),
                (None, Some(g)) if *g == i => continue,
                (None, Some(g)) => self.twice(&n.name, (&own[*g].of.name.name, &of.name.name), n),
                (None, None) if self.whole => {
                    let near = suggest(&n.name, all.iter().map(String::as_str).chain(own.iter().map(|o| o.of.name.name.as_str()).filter(|o| *o != of.name.name))).map_or("name parts of the design, or take it out".to_string(), |s| format!("did you mean `{s}`?"));
                    self.said.push(Diag::warning("W0690", format!("group `{}` names `{}`, and there is no such part", of.name.name, n.name), n.span).fix(near));
                    continue;
                }
                (None, None) => continue,
            }
            put.insert(&n.name, i);
        }

        // Each into the one it is inside, and the rest is the unit's.
        let up: Vec<Option<usize>> = own.iter().map(|o| o.up).collect();
        let mut made: Vec<Option<Tree>> = own.into_iter().map(|o| Some(Tree { name: format!("{under}{}", o.of.name.name), title: o.of.title.clone(), parts: o.parts, groups: o.groups, brought: false })).collect();
        let mut out: Vec<Tree> = (0..made.len()).filter(|i| up[*i].is_none()).filter_map(|i| gather(i, &up, &mut made)).collect();
        out.extend(brought.into_iter().filter_map(|b| b.1));
        out.extend(loose);
        out
    }
}

/// A group with those that are inside it, in the order they are written.
fn gather(i: usize, up: &[Option<usize>], made: &mut [Option<Tree>]) -> Option<Tree> {
    let mut t = made[i].take()?;
    let within: Vec<Tree> = (0..up.len()).filter(|k| up[*k] == Some(i)).filter_map(|k| gather(k, up, made)).collect();
    t.groups.splice(0..0, within);
    Some(t)
}
