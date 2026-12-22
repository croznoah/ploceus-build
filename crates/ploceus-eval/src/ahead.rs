//! Work done ahead of the build on the other cores.
//!
//! A build runs its lines one after another, and what each says comes out in that order. The
//! order is kept: here the parts, checks and later phases that can be worked out from what is
//! there already are run first, all at once, each on a copy of the evaluator ([`Ev::copy`])
//! whose output is thrown away. What stays is what they put in the rebuild cache. The build
//! then goes through its lines as it always does and takes each result from there, if
//! everything the work looked up still gives what it gave (`reads`); one guessed wrong is
//! worked out again in its place. So nothing here can change what a build says, only how soon.
//!
//! With one thread, or with the cache off, nothing is done ahead.

use crate::reads::{Dep, Key, Reads};
use crate::{Ev, PartModel};
use ploceus_lang::Diag;
use ploceus_lang::ast::{File, Item, Part};
use std::collections::{HashMap, HashSet};

/// Lines whose answer depends on how much gets done in a stretch of wall-clock time: they are
/// left to run on their own, as they would otherwise share the cores.
const TIMED: [&str; 5] = ["outside", "assembles", "assembly_order", "plugs_in", "installs_over"];

/// A part a worker built that the rebuild cache does not keep (a line of it ran out of time):
/// not to be built, and waited for, twice.
pub(crate) struct Late {
    read: Vec<(Dep, Key)>,
    pm: PartModel,
    diags: Vec<Diag>,
}

/// What has been done ahead in one unit.
#[derive(Default)]
pub(crate) struct Ahead {
    /// Items looked at already (by place).
    done: HashSet<usize>,
    /// Parts built (not all taken from the cache) by a worker.
    built: HashSet<usize>,
    late: HashMap<usize, Late>,
}

/// Whether anything is worth doing ahead on this thread.
fn on() -> bool {
    ploceus_kernel::par::threads() > 1 && crate::cache::on()
}

/// Runs `f` on every item at once, each on a thread set up as this one: the same printer and
/// loads. The threads share the cores (a long one gets them all once the others are done).
fn each<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let (printer, loads, all) = (crate::printer::current(), crate::printing::loads(), ploceus_kernel::par::threads());
    let limit = ploceus_kernel::budget::feature_limit();
    ploceus_kernel::par::map(items, |x| {
        crate::printer::set(printer.clone());
        crate::printing::set_loads(loads.clone());
        crate::validate::reset();
        ploceus_kernel::budget::with_feature_limit(limit, || ploceus_kernel::par::with_threads(all, || f(x)))
    })
}

impl Ev {
    /// A copy to work on another thread with: all that is built and named so far, its own notes,
    /// and no problems.
    fn copy(&self) -> Ev {
        let reads = Reads::new();
        Ev {
            vars: self.vars.with(&reads),
            parts: self.parts.with(&reads),
            part_index: self.part_index.with(&reads),
            diags: Vec::new(),
            components: self.components.with(&reads),
            comp_cache: self.comp_cache.clone(),
            building: self.building.clone(),
            base_dir: self.base_dir.clone(),
            comp_origin: self.comp_origin.clone(),
            around: self.around,
            text_key: self.text_key,
            sources: self.sources.clone(),
            scopes: self.scopes.iter().map(|v| v.with(&reads)).collect(),
            part_unit: self.part_unit.clone(),
            unit_built: self.unit_built.clone(),
            sim_checks: Vec::new(),
            sim_variant: self.sim_variant,
            endless: self.endless.clone(),
            held_loads: self.held_loads.clone(),
            screwed: self.screwed.clone(),
            reads,
        }
    }
}

/// The names in a piece of design text.
fn words(text: &str) -> HashSet<&str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).collect()
}

/// Whether `text` can be worked out now: every part it names is built, no value it names comes
/// from a line still to run, and nothing in it is timed.
fn ready(ev: &Ev, text: &str, later: &HashSet<&str>) -> bool {
    words(text).iter().all(|w| !TIMED.contains(w) && !later.contains(w) && ev.part_index.get(w).is_none_or(|&i| ev.parts.built(i)))
}

/// The names lines from `items[at..]` give values to.
fn values_after(items: &[Item], at: usize) -> HashSet<&str> {
    items[at..]
        .iter()
        .filter_map(|i| match i {
            Item::Let { name, .. } | Item::Sketch { name, .. } => Some(name.name.as_str()),
            Item::Param(p) => Some(p.name.name.as_str()),
            _ => None,
        })
        .collect()
}

impl Ahead {
    /// Before the part at `items[at]` is built: builds it and every later part that needs none
    /// still to be built, all at once.
    pub fn parts(&mut self, ev: &Ev, items: &[Item], at: usize, text: (&str, u32)) {
        if !on() || self.done.contains(&at) {
            return;
        }
        let later = values_after(items, at);
        let written = |sp: ploceus_lang::Span| text.0.get(sp.start.saturating_sub(text.1) as usize..sp.end.saturating_sub(text.1) as usize).unwrap_or(text.0);
        let todo: Vec<(usize, &Part)> = items
            .iter()
            .enumerate()
            .skip(at)
            .filter(|(i, _)| !self.done.contains(i))
            .filter_map(|(i, x)| if let Item::Part(p) = x { Some((i, p)) } else { None })
            // (Its own name is not built yet.)
            .filter(|(_, p)| p.features.iter().all(|f| ready(ev, &written(f.span).replace(&format!("{}.", p.name.name), " "), &later)))
            .collect();
        if todo.len() < 2 || todo[0].0 != at {
            return;
        }
        let made = each(&todo, |(_, p)| {
            let mut ev = ev.copy();
            ev.reads.begin();
            let (pm, _, built) = ev.part_kept(p, text);
            let read = ev.reads.end();
            let late = crate::validate::timed_out().then(|| Late { read: read.into_iter().map(|d| (ev.now(&d), d)).map(|(k, d)| (d, k)).collect(), pm, diags: std::mem::take(&mut ev.diags) });
            (built, late)
        });
        for ((i, _), (built, late)) in todo.iter().zip(made) {
            self.done.insert(*i);
            if built {
                self.built.insert(*i);
            }
            if let Some(l) = late {
                self.late.insert(*i, l);
            }
        }
    }

    /// Whether a worker built part `at` just now (the cache has it only since then).
    pub fn built(&self, at: usize) -> bool {
        self.built.contains(&at)
    }

    /// Part `at` as a worker left it, when it ran out of time and would be built the same now.
    pub fn late(&mut self, ev: &mut Ev, at: usize) -> Option<PartModel> {
        let l = self.late.remove(&at)?;
        if !l.read.iter().all(|(d, was)| ev.now(d) == *was) {
            return None;
        }
        crate::validate::set_timed_out();
        ev.diags.extend(l.diags);
        Some(l.pm)
    }

    /// Before the check at `items[at]` is made: makes it and the later ones that need nothing
    /// still to come, all at once.
    pub fn checks(&mut self, ev: &Ev, items: &[Item], at: usize, text: (&str, u32)) {
        if !on() || self.done.contains(&at) {
            return;
        }
        let later = values_after(items, at);
        let written = |sp: ploceus_lang::Span| text.0.get(sp.start.saturating_sub(text.1) as usize..sp.end.saturating_sub(text.1) as usize).unwrap_or(text.0);
        let todo: Vec<(usize, &ploceus_lang::ast::Expr)> = items
            .iter()
            .enumerate()
            .skip(at)
            .filter(|(i, _)| !self.done.contains(i))
            .filter_map(|(i, x)| if let Item::Check { expr, .. } | Item::Require { expr, .. } = x { Some((i, expr)) } else { None })
            .filter(|(_, e)| ready(ev, written(e.span), &later))
            .collect();
        self.done.extend(todo.iter().map(|t| t.0));
        // (Those the cache has are quickly said; threads are for the rest.)
        let todo: Vec<&ploceus_lang::ast::Expr> = todo.into_iter().map(|t| t.1).filter(|e| !ev.check_known(e, written(e.span))).collect();
        if todo.len() < 2 {
            return;
        }
        each(&todo, |e| {
            ev.copy().check_kept(e, written(e.span));
        });
    }
}

/// Before the phases that look at the finished parts: runs those that read nothing but the
/// parts and the file, all at once, for what they remember about each body and pair.
pub(crate) fn phases(ev: &Ev, file: &File) {
    if !on() {
        return;
    }
    type Job<'a> = Box<dyn Fn(&mut Ev) + Sync + 'a>;
    let jobs: Vec<Job> = vec![
        Box::new(|ev| crate::validate::parts(ev, file)),
        Box::new(|ev| crate::checks::thin_walls(ev, file)),
        Box::new(|ev| {
            crate::overlaps(ev, file);
        }),
        Box::new(|ev| {
            crate::gaps(ev);
        }),
        // The mesh of the one is the other's.
        Box::new(|ev| {
            let (_, meshes) = crate::checks::use_notes(ev);
            for (i, m) in meshes.iter().enumerate().filter(|(i, _)| !ev.parts[*i].reference && !ev.parts[*i].fixed) {
                crate::printing::part_print(&ev.parts[i], &[], m.as_ref());
            }
        }),
    ];
    each(&jobs, |job| job(&mut ev.copy()));
}
