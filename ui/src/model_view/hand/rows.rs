//! What is done to a feature as a whole, from its row in the parts menu: called something else,
//! made once more, or deleted, with what stands on it.

use egui::{Align2, Id, Key, Pos2, Rect, Sense, Ui, pos2, vec2};
use ploceus_eval::edit::{self, Op};

use super::{Act, Hand, Place, Stage, plain, pretty, write};
use crate::real::Doc;
use crate::theme::sans;
use crate::widgets::{self, Pill, galley, put};

/// Something to do to a feature of the part that is selected.
#[derive(Clone, PartialEq, Debug)]
pub enum Todo {
    Rename(String, String),
    Copy(String),
    /// Cut out what was added, or the other way round.
    Flip(String),
    /// Change its numbers.
    Adjust(String),
    /// Say something of the part, or of the printer.
    Say(super::made::Say),
    /// (Asked about first where more would go: here.)
    Delete(String, Option<Pos2>),
}

/// More goes than was pointed at.
pub(crate) struct Asking {
    title: String,
    more: String,
    go: String,
    /// The design without it all, and what to say of it.
    src: String,
    said: String,
    at: Option<Pos2>,
    since: f64,
}

/// "the posts": more than one of something.
fn many(name: &str) -> bool {
    name.ends_with('s') && !name.ends_with("ss")
}

/// What is asked before `feature` goes with what stands on it: a question, why, and the button.
/// Nothing where it is all that goes.
fn question(part: &str, feature: &str, gone: &edit::Cleared, whole: bool) -> Option<(String, String, String)> {
    let word = |n: &str| n.rsplit('.').next().unwrap_or(n).replace('_', " ");
    if whole {
        return Some((format!("Delete the {}?", word(part)), format!("All of it is made from the {}.", word(feature)), "Delete part".into()));
    }
    let title = format!("Delete the {}?", word(feature));
    let it = if many(feature) { "them" } else { "it" };
    let names: Vec<String> = gone.with.iter().map(|n| word(n)).collect();
    let checks = match gone.lines {
        0 => String::new(),
        1 => "One check or screw goes".into(),
        n => format!("{n} checks and screws go"),
    };
    let are = |s: bool| if s { "are" } else { "is" };
    let (more, go) = match names.as_slice() {
        [] if gone.lines == 0 => return None,
        [] => (format!("{checks} with {it}."), "Delete".into()),
        [a] => (format!("The {a} {} on {it}, so {} too.", are(many(a)), if many(a) { "they go" } else { "it goes" }), "Delete both".into()),
        all if all.len() > 4 => (format!("{} others stand on {it}, so they go too.", all.len()), format!("Delete all {}", all.len() + 1)),
        [all @ .., last] => (format!("The {} and {last} are on {it}, so they go too.", all.join(", ")), format!("Delete all {}", all.len() + 2)),
    };
    Some((title, more, go))
}

/// What is typed as a name, as the design has them.
fn named(text: &str) -> String {
    let s: String = text.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let s = s.split('_').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_");
    if s.starts_with(|c: char| c.is_ascii_digit()) { format!("n{s}") } else { s }
}

impl Hand {
    /// See to what was asked for, and ask back where more would go than was meant.
    pub(super) fn rows(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc) {
        if s.keys && !self.adjust.out() && self.asking.is_none() && !self.busy() && ui.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace))
            && let Some(f) = s.at.feature.clone().filter(|_| self.offer.as_ref().is_some_and(|o| o.2.part))
        {
            self.todo = Some(Todo::Delete(f, None));
        }
        if let (Some(todo), Some(part)) = (self.todo.take_if(|_| self.land.is_none()), s.at.part) {
            self.note = None;
            self.asking = None;
            match todo {
                Todo::Rename(f, to) => {
                    let to = named(&to);
                    if !to.is_empty() && to != f {
                        match edit::apply(&doc.text, &[Op::Rename { target: format!("{part}.{f}"), to: to.clone() }], doc.path.parent()) {
                            Ok(a) => {
                                doc.hold(a.src, s.now);
                                self.renamed = Some((part, f.clone(), to.clone()));
                                self.landed(&format!("{} renamed", pretty(&f)), Some(part), Some(to), None, doc, s.now);
                            }
                            Err(e) => self.wrong(plain(&e), s.now),
                        }
                    }
                }
                Todo::Copy(f) => {
                    // (Beside what it is of, by a little more than its own width.)
                    let wide = s.real.and_then(|b| b.part(part)).map_or(10.0, |p| {
                        let of = super::super::faces_of(p, &f);
                        let own = p.tris.iter().zip(&p.tri_face).filter(|(_, x)| of.contains(x)).flat_map(|(t, _)| t.iter());
                        let (lo, hi) = own.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v.x), b.max(v.x)));
                        if lo < hi { hi - lo + 2.0 } else { 10.0 }
                    });
                    match write::copy(&doc.text, part, &f, wide.round().max(1.0) as f64) {
                        Some((text, name)) => {
                            doc.hold(text, s.now);
                            self.landed(&format!("{} copied", pretty(&f)), Some(part), Some(name), None, doc, s.now);
                        }
                        None => self.wrong("That cannot be copied: it stands on nothing", s.now),
                    }
                }
                Todo::Say(say) => {
                    if let Some((text, said)) = super::made::put(&doc.text, part, &say) {
                        doc.hold(text, s.now);
                        self.landed(&said, Some(part), None, None, doc, s.now);
                    }
                }
                Todo::Adjust(f) => self.adjust(doc, part, f, s.now),
                Todo::Flip(f) => {
                    if let Some((text, name, cuts)) = write::flip(&doc.text, part, &f) {
                        doc.hold(text, s.now);
                        self.landed(&format!("{} {}", pretty(&f), if cuts { "cut out" } else { "made solid" }), Some(part), Some(name), None, doc, s.now);
                    }
                }
                Todo::Delete(f, at) => match edit::clear(&doc.text, &format!("{part}.{f}")) {
                    Ok(gone) => {
                        let left = |src: &str| {
                            let (file, _) = ploceus_lang::parser::parse(src);
                            write::part_of(&file, part).is_some_and(|p| !write::features(p).is_empty())
                        };
                        let whole = !left(&gone.src);
                        let gone = if whole { edit::clear(&doc.text, part) } else { Ok(gone) };
                        match gone {
                            Ok(gone) => match question(part, &f, &gone, whole) {
                                Some((title, more, go)) => {
                                    let said = format!("{} deleted", pretty(if whole { part } else { &f }));
                                    self.asking = Some(Asking { title, more, go, src: gone.src, said, at, since: s.now });
                                }
                                None => self.delete(doc, gone.src, format!("{} deleted", pretty(&f)), part, s.now),
                            },
                            Err(e) => self.wrong(plain(&e), s.now),
                        }
                    }
                    Err(e) => self.wrong(plain(&e), s.now),
                },
            }
            ui.ctx().request_repaint();
        }
        self.asks_back(ui, s, doc);
    }

    fn delete(&mut self, doc: &mut Doc, src: String, said: String, part: &'static str, now: f64) {
        doc.hold(src, now);
        self.landed(&said, Some(part), None, None, doc, now);
        self.go.push(Act::Go(Place::part(part)));
    }

    fn asks_back(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc) {
        let ctx = ui.ctx().clone();
        let Some(a) = &self.asking else { return };
        let (t, id) = (s.t, Id::NULL.with("hand-asking"));
        let k = widgets::play(&ctx, a.since, 0.0, 0.24, widgets::ease);
        let title = galley(ui, &*a.title, sans(15.0, 650), t.text);
        let most = (s.free.width() - 90.0).clamp(180.0, 400.0);
        let more = ui.painter().layout(a.more.clone(), sans(13.0, 450), t.text2, most);
        let (go, no) = (Pill::new(&a.go).primary().height(34.0), Pill::new("Cancel").height(34.0));
        let (gw, nw) = (go.width(ui), no.width(ui));
        let size = vec2((title.size().x.max(more.size().x).max(gw + nw + 10.0) + 44.0).max(300.0), 62.0 + more.size().y + 58.0);
        let room = s.free.shrink(14.0).with_max_y(s.foot - 12.0);
        // (Beside the row it was asked from, else in the middle.)
        let c = a.at.map_or(room.center(), |p| pos2(room.left() + size.x / 2.0 + 8.0, p.y));
        let inside = |v: f32, lo: f32, hi: f32| v.clamp(lo, hi.max(lo));
        let c = pos2(inside(c.x, room.left() + size.x / 2.0, room.right() - size.x / 2.0), inside(c.y, room.top() + size.y / 2.0, room.bottom() - size.y / 2.0));
        let r = Rect::from_center_size(c, size);
        let from = a.at.map_or(c, |p| pos2(r.left(), p.y));
        let (mut yes, mut never) = (false, false);
        // (A click beside it is a no.)
        never |= ui.interact(s.ws, id.with("beside"), Sense::click()).clicked();
        ui.scope(|ui| {
            ui.multiply_opacity(k);
            widgets::scaled(ui, from, 0.95 + 0.05 * k, |ui| {
                let _ = ui.interact(r, id.with("cover"), Sense::click_and_drag());
                let p = ui.painter().clone();
                widgets::card_blur(&p, r, 18.0, t.raised, Some(t.line), &t.shadow(), 14.0);
                put(&p, r.min + vec2(22.0, 31.0), Align2::LEFT_CENTER, title);
                p.galley(r.min + vec2(22.0, 50.0), more, t.text2);
                let y = r.bottom() - 34.0;
                yes = go.show_at(ui, pos2(r.right() - 20.0, y), Align2::RIGHT_CENTER).clicked();
                never |= no.show_at(ui, pos2(r.right() - 30.0 - gw, y), Align2::RIGHT_CENTER).clicked();
            });
        });
        let keys = |k: Key| s.keys && ui.input(|i| i.key_pressed(k));
        yes |= keys(Key::Enter);
        never |= keys(Key::Escape);
        if yes || never {
            ctx.request_repaint();
            let Some(a) = self.asking.take().filter(|_| yes) else { return };
            if let Some(part) = s.at.part {
                self.delete(doc, a.src, a.said, part, s.now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_along_is_asked_about() {
        let src = "part base material PLA {\n  body = box(40, 40, h: 5)\n  posts = add cylinder(d: 8, h: 6) on body.top at corners(20, 20)\n  pilots = cut hole(d: 2, depth: 4) on posts.top\n  slot = cut slot(10, 3, depth: 2) on body.top\n}\ncheck mass(base) < 90 g\n";
        let ask = |f: &str| question("base", f, &edit::clear(src, &format!("base.{f}")).unwrap(), false);
        assert_eq!(ask("posts"), Some(("Delete the posts?".into(), "The pilots are on them, so they go too.".into(), "Delete both".into())));
        assert_eq!(ask("slot"), None);
        assert_eq!(ask("body").unwrap().2, "Delete all 4");
        assert_eq!(question("base", "body", &edit::clear(src, "base").unwrap(), true).unwrap().0, "Delete the base?");
    }

    #[test]
    fn a_name_is_made_one_the_design_can_have() {
        assert_eq!((named(" Cable slot "), named("2 holes"), named("Fuß-Teil"), named("  ")), ("cable_slot".into(), "n2_holes".into(), "fu_teil".into(), String::new()));
    }
}
