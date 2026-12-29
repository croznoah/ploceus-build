//! Moving something: a handle in the middle of it, which goes wherever the pointer does on the side
//! it stands on. With the pointer near it has an arrow for each way there is, as an edge has, and
//! by one of those it goes that way and no other: across its side, up it, or out of it.

use std::sync::{Arc, mpsc};

use egui::{Align2, CursorIcon, Id, Pos2, Rect, Response, Sense, Ui, vec2};
use glam::{Vec2, Vec3};

use super::super::measure::Dims;
use super::flat::{Flat, Spot};
use super::{Hand, Rail, Stage, dark_tag, edge, length_text, mover, off_line, pretty, step, write};
use crate::real::{Build, Doc};
use crate::widgets;

/// How near the pointer comes for the arrows to show, and how far one is from the middle.
const NEAR: f32 = 24.0;
const FROM: f32 = 7.0;

/// A handle with its arrows.
#[derive(Default)]
pub(super) struct Compass {
    /// Its arrows are out, and the one that is pointed at.
    open: bool,
    hot: Option<usize>,
    /// What it was taken by: an arrow, or its middle.
    by: Option<usize>,
}

impl Compass {
    /// The pointer is on it, and on nothing under it.
    pub fn near(&self) -> bool {
        self.open
    }

    /// The handle at `at`, `k` of it there, and an arrow for each of `ways` that is seen from here.
    /// What is dragged, and the way it is held to (none: any).
    pub fn show(&mut self, ui: &mut Ui, s: &Stage, id: Id, at: Vec3, ways: &[Vec3], k: f32) -> Option<(Response, Option<usize>)> {
        let ctx = ui.ctx().clone();
        let c = s.to(at)?;
        // (What goes towards the eye goes nowhere on screen.)
        let dirs: Vec<Option<egui::Vec2>> = ways
            .iter()
            .map(|w| {
                let ahead = s.to(at + *w * (s.cam.dist * 0.01))?;
                ((at - s.cam.eye()).normalize_or_zero().dot(*w).abs() < 0.96).then(|| (ahead - c).normalized())
            })
            .collect();
        let held = ctx.is_being_dragged(id);
        let over = (s.resp.contains_pointer() || ctx.read_response(id).is_some_and(|r| r.hovered())) && !ui.input(|i| i.pointer.any_down());
        let pointer = ui.input(|i| i.pointer.hover_pos());
        if !held {
            let by = |i: usize| pointer.zip(dirs[i]).map_or(f32::MAX, |(p, d)| off_line(p, [c + d * (FROM + edge::ARROW[0]), c + d * (FROM + edge::ARROW[1] + 5.0)]));
            let was = self.open;
            let mid = pointer.is_some_and(|p| p.distance(c) < 13.0);
            let on = |i: &usize| was && over && !mid && by(*i) < edge::BESIDE;
            if !ui.input(|i| i.pointer.any_down()) {
                self.hot = (0..dirs.len()).filter(on).min_by(|a, b| by(*a).total_cmp(&by(*b)));
                let far = if was { FROM + edge::ARROW[1] } else { NEAR };
                self.open = over && (self.hot.is_some() || pointer.is_some_and(|p| p.distance(c) < far));
            }
        }
        let show = widgets::tween(&ctx, id.with("open"), if self.open || held { 1.0 } else { 0.0 }, 0.16, widgets::ease) * k;
        let hot = if held { self.by } else { self.hot };
        // (By its middle it goes any way: none of them is before another.)
        let p = s.painter(ui);
        for (i, d) in dirs.iter().enumerate() {
            let Some(d) = d else { continue };
            let lit = widgets::tween(&ctx, id.with(("lit", i)), hot.map_or(0.0, |h| if h == i { 1.0 } else { -1.0 }), 0.14, widgets::css_ease);
            edge::arrow(&p, c + *d * FROM, *d, show, lit);
        }
        // (An arrow is taken wherever the pointer is on it; a click goes through to what is under it.)
        let r = match (held, self.hot, pointer) {
            (false, Some(_), Some(p)) => Rect::from_center_size(p, vec2(30.0, 30.0)),
            _ => Rect::from_center_size(c, vec2(26.0, 26.0)),
        };
        let resp = ui.interact(r, id, Sense::drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Move it"));
        let icon = match hot.and_then(|h| dirs[h]) {
            Some(d) => edge::across(d),
            None if held => CursorIcon::Grabbing,
            None => CursorIcon::Grab,
        };
        let resp = resp.on_hover_cursor(icon);
        if resp.drag_started() {
            self.by = self.hot;
        }
        mover(ui, s.t, c, k, &resp, hot.is_none());
        Some((resp, self.by))
    }

    /// It is let go of.
    pub fn leave(&mut self) {
        *self = Self::default();
    }
}

/// Where something is put, as far as that can be changed by moving it.
#[derive(Clone)]
enum Stands {
    /// On a flat side, at a place of it.
    On(Flat, write::Stood, Vec2),
    /// By itself in its part. The ways it goes, as the part has them.
    Free(write::Free, [Vec3; 3]),
}

/// Something that can be moved: its middle and the ways it goes, as it is drawn.
struct Mine {
    part: &'static str,
    feature: String,
    stands: Stands,
    mid: Vec3,
    ways: Vec<Vec3>,
}

/// It in mid move.
pub(super) struct Shift {
    part: &'static str,
    feature: String,
    stands: Stands,
    /// Its middle as it was, where it is taken by, and how far it has gone since.
    mid: Vec3,
    ways: Vec<Vec3>,
    by: Option<usize>,
    grip: Vec3,
    went: Vec3,
    spot: Option<Spot>,
    text: String,
    before: Option<Arc<Build>>,
}

/// The same thing without the side it is on, for it to be lifted off that: worked out on a thread of
/// its own, as it has to be built to know that it is the same.
#[derive(Default)]
pub(super) struct Lift {
    of: Option<(String, &'static str, String)>,
    run: Option<mpsc::Receiver<Option<String>>>,
    got: Option<String>,
}

impl Lift {
    fn ask(&mut self, ctx: &egui::Context, doc: &Doc, part: &'static str, feature: &str, to: impl FnOnce() -> Option<String>) -> Option<&String> {
        let of = (doc.text.clone(), part, feature.to_string());
        if self.of.as_ref() != Some(&of) {
            (self.run, self.got) = (None, None);
            if let Some(lifted) = to() {
                let (tx, rx) = mpsc::channel();
                let (ctx, folder) = (ctx.clone(), doc.path.parent().map(std::path::Path::to_path_buf));
                let (src, _, feature) = of.clone();
                self.run = Some(rx);
                let work = move || {
                    let good = std::panic::catch_unwind(|| same(&src, &lifted, folder.as_deref(), part, &feature)).unwrap_or(false);
                    let _ = tx.send(good.then_some(lifted));
                    ctx.request_repaint();
                };
                let _ = std::thread::Builder::new().name("ploceus-lift".into()).spawn(work);
            }
            self.of = Some(of);
        }
        if let Some(got) = self.run.as_ref().and_then(|r| r.try_recv().ok()) {
            (self.got, self.run) = (got, None);
        }
        self.got.as_ref()
    }
}

/// `feature` comes out the same in both.
fn same(a: &str, b: &str, folder: Option<&std::path::Path>, part: &str, feature: &str) -> bool {
    let (a, b) = (crate::real::sketch(a, folder), crate::real::sketch(b, folder));
    let (Some(p), Some(q)) = (a.part(part), b.part(part)) else { return false };
    let near = |a: Vec3, b: Vec3| (a - b).abs().max_element() < 0.02;
    let faces = |p: &crate::real::Part| p.faces.iter().filter(|f| f.feature == feature).map(|f| (f.surface, f.plane, f.area)).collect::<Vec<_>>();
    let (f, g) = (faces(p), faces(q));
    let alike = |x: &(&str, Option<(Vec3, Vec3)>, f64)| g.iter().any(|y| x.0 == y.0 && (x.2 - y.2).abs() < 0.02 * x.2.max(1.0) && x.1.zip(y.1).is_none_or(|(a, b)| near(a.0, b.0) && near(a.1, b.1)));
    b.errors <= a.errors && near(p.lo, q.lo) && near(p.hi, q.hi) && (p.volume - q.volume).abs() < 0.001 * p.volume.max(1.0) && f.len() == g.len() && f.iter().all(alike)
}

impl Hand {
    /// What is selected, if it can be put elsewhere.
    fn moving(&mut self, ctx: &egui::Context, s: &Stage, doc: &Doc) -> Option<Mine> {
        let (part, feature) = (s.at.part?, s.at.feature.clone()?);
        let p = s.real?.part(part)?;
        let pp = s.picks.iter().find(|x| x.name == part)?;
        let of = super::super::faces_of(p, &feature);
        let first = p.faces.get(*of.first()? as usize)?.instance;
        if of.iter().any(|f| p.faces[*f as usize].instance != first) {
            return None;
        }
        let (q, off) = s.place(part);
        let pts = || pp.tris.iter().zip(&pp.face).filter(|(_, f)| of.contains(f)).flat_map(|(t, _)| t.map(|v| q * v + off));
        if let Some(stood) = write::stood(&doc.text, part, &feature) {
            let on = &stood.on;
            let face = p.faces.iter().position(|f| f.feature == on.0 && f.instance == on.1 && f.role == on.2)?;
            let flat = s.flat(part, face as u32)?;
            // Its middle, over that side.
            let (lo, hi) = pts().map(|v| flat.flat_of(v)).fold((Vec2::MAX, Vec2::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
            let mid = (lo + hi) / 2.0;
            // (What is not the same all round has its place where the design says, not in its middle.)
            let at = stood.place(&doc.text).map_or(mid, |at| {
                let mut p = flat.own(flat.mid());
                (0..3).for_each(|i| p[i] = at[i].map_or(p[i], |v| v as f32));
                flat.flat_own(p)
            });
            let mut ways = vec![flat.turn(flat.x), flat.turn(flat.y)];
            let lifted = || write::lifted(&doc.text, part, &feature, flat.own(at), flat.n);
            if self.lift.ask(ctx, doc, part, &feature, lifted).is_some() {
                ways.push(flat.normal());
            }
            return Some(Mine { part, feature, mid: flat.world(mid, 0.0), stands: Stands::On(flat, stood, at), ways });
        }
        // (The first of a design that is only that is nowhere to begin with; and what is put on
        // another part is where that is.)
        let free = write::free(&doc.text, part, &feature).filter(|f| !f.first || s.real.is_some_and(|b| b.parts.len() > 1) && !f.mated)?;
        let (lo, hi) = pts().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let turn = q * p.stands.0;
        Some(Mine { part, feature, stands: Stands::Free(free, Vec3::AXES), mid: (lo + hi) / 2.0, ways: Vec3::AXES.map(|a| turn * a).to_vec() })
    }

    /// The handle in the middle of what is selected, to put it elsewhere.
    pub(super) fn shifts(&mut self, ui: &mut Ui, s: &Stage, doc: &mut Doc, free: bool) {
        let ctx = ui.ctx().clone();
        let id = Id::NULL.with("hand-shift");
        let can = free && self.pull.is_none() && self.typing.is_none() && self.shift.is_none() && doc.shows_text() && !doc.holding();
        let own = if can { self.moving(&ctx, s, doc) } else { None };
        let shown = own.is_some() || self.shift.is_some();
        let k = widgets::tween(&ctx, id.with("k"), if shown { 1.0 } else { 0.0 }, 0.26, if shown { widgets::spring } else { widgets::cubic_out });
        let (at, ways) = match (&self.shift, &own) {
            (Some(m), _) => (m.mid + m.went, m.ways.clone()),
            (_, Some(o)) => (o.mid, o.ways.clone()),
            _ => {
                self.compass.leave();
                return;
            }
        };
        // (Seen from behind it is not there to be taken hold of.)
        let facing = match own.as_ref().map(|o| &o.stands) {
            Some(Stands::On(f, ..)) => f.normal().dot(s.cam.eye() - at) > 0.0,
            _ => true,
        };
        if !facing {
            self.compass.leave();
            return;
        }
        let Some((resp, by)) = self.compass.show(ui, s, id, at, &ways, k) else { return };
        self.held |= resp.hovered();
        if resp.drag_started()
            && let Some(o) = own
            && let Some(grip) = ui.input(|i| i.pointer.press_origin()).and_then(|p| o.reach(s, p, by))
        {
            self.note = None;
            let mut m = Shift { part: o.part, feature: o.feature, stands: o.stands, mid: o.mid, ways: o.ways, by, grip, went: Vec3::ZERO, spot: None, text: doc.text.clone(), before: crate::real::get(s.kind) };
            // (Out of its side it is on that no more.)
            if by == Some(2)
                && matches!(m.stands, Stands::On(..))
                && let Some(lifted) = self.lift.got.clone()
                && let Some(f) = write::free(&lifted, m.part, &m.feature)
            {
                let own = match &m.stands {
                    Stands::On(f, ..) => [f.x, f.y, f.n],
                    Stands::Free(_, own) => *own,
                };
                (m.text, m.stands) = (lifted, Stands::Free(f, own));
            }
            self.shift = Some(m);
        }
        let step = s.step(ui);
        let Some(m) = &mut self.shift else { return };
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        if let Some(p) = resp.interact_pointer_pos() {
            m.follow(s, p, step, doc);
        }
        let ended = if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            Some(false)
        } else if resp.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
            Some(m.went != Vec3::ZERO)
        } else {
            None
        };
        m.draw(ui, s, at);
        if let Some((why, p)) = doc.failing().map(super::refusal).zip(resp.interact_pointer_pos()) {
            super::red_tag(ui, s, p + vec2(20.0, 8.0), &why);
        }
        if let Some(kept) = ended
            && let Some(m) = self.shift.take()
        {
            self.compass.leave();
            if kept {
                self.before = m.before;
                self.landed(&format!("{} moved", pretty(&m.feature)), s.at.part, None, None, doc, s.now);
            } else {
                doc.drop_held(s.now);
            }
        }
        ctx.request_repaint();
    }
}

/// Where the pointer at `p` is on the way `by`, or on what it goes over by its middle, through `mid`.
fn reach(s: &Stage, p: Pos2, stands: &Stands, mid: Vec3, ways: &[Vec3], by: Option<usize>) -> Option<Vec3> {
    if let Some(w) = by {
        let way = *ways.get(w)?;
        return Some(mid + way * Rail::Way { from: mid, way }.reach(s, p)?);
    }
    // (By itself it goes over the ground.)
    let n = match stands {
        Stands::On(f, ..) => f.normal(),
        Stands::Free(..) => ways[2],
    };
    let (o, d) = s.ray(p);
    let k = (mid - o).dot(n) / d.dot(n);
    (d.dot(n).abs() > 0.02 && k > 0.0).then(|| o + d * k)
}

impl Mine {
    fn reach(&self, s: &Stage, p: Pos2, by: Option<usize>) -> Option<Vec3> {
        reach(s, p, &self.stands, self.mid, &self.ways, by)
    }
}

impl Shift {
    /// It goes to where the pointer is, by whole steps.
    fn follow(&mut self, s: &Stage, p: Pos2, step: f64, doc: &mut Doc) {
        let Some(at) = reach(s, p, &self.stands, self.mid, &self.ways, self.by) else { return };
        let d = at - self.grip;
        let (went, text) = match &self.stands {
            Stands::On(f, stood, was) => {
                let mut spot = f.snap(*was + vec2_of(f, d), step as f32, f.scale(s));
                if let Some(w) = self.by {
                    // (The other way it is where it was.)
                    let j = 1 - w.min(1);
                    (spot.at[j], spot.mid[j]) = (was[j], (was[j] - f.mid()[j]).abs() < 0.005);
                }
                if self.spot == Some(spot) {
                    return;
                }
                self.spot = Some(spot);
                (f.world(spot.at, 0.0) - f.world(*was, 0.0), stood.put(&self.text, f.said(&spot).as_deref()))
            }
            Stands::Free(free, own) => {
                // (By its middle over the ground, by an arrow along that.)
                let far = [0, 1, 2].map(|i| if self.by.map_or(i < 2, |w| w == i) { step::snap(0.0, self.ways[i].dot(d) as f64, step) as f32 } else { 0.0 });
                let sum = |w: &[Vec3]| w.iter().zip(far).map(|(w, d)| *w * d).sum::<Vec3>();
                (sum(&self.ways), free.put(&self.text, sum(own)))
            }
        };
        if (went - self.went).length() > 1e-4 || self.spot.is_some() {
            self.went = if went.length() < 1e-3 { Vec3::ZERO } else { went };
            doc.hold(text, s.now);
        }
    }

    /// Where it is on its side, or how far it has gone.
    fn draw(&self, ui: &Ui, s: &Stage, at: Vec3) {
        let p = s.painter(ui);
        let Some(c) = s.to(at) else { return };
        if let (Stands::On(f, ..), Some(spot)) = (&self.stands, &self.spot) {
            let dims = Dims::new(ui, s.t, &p, 1.0).quiet();
            dims.keep_clear(Rect::from_center_size(c, vec2(34.0, 34.0)));
            f.rule(s, &p, &dims, spot);
            return;
        }
        let far: Vec<String> = (0..3)
            .filter(|i| self.by.map_or(*i < 2, |w| w == *i))
            .map(|i| self.ways[i].dot(self.went))
            .map(|d| format!("{}{}", if d >= 0.0 { "+" } else { "" }, length_text(d, s.unit)))
            .collect();
        let text = format!("{} {}", far.join(", "), super::UNITS[s.unit].0);
        dark_tag(ui, &p, c + vec2(26.0, 24.0), &text, Align2::LEFT_CENTER);
    }
}

/// How far `d` of the view goes on a side.
fn vec2_of(f: &Flat, d: Vec3) -> Vec2 {
    Vec2::new(d.dot(f.turn(f.x)), d.dot(f.turn(f.y)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::real::sketch;

    const SRC: &str = "part a material PLA {\n  body = box(40, 30, h: 20)\n  peg = add box(6, 4, h: 5) on body.top at {x: 3}\n  tab = add box(6, 4, h: 5) on body.side(+x) at {y: 2, z: 9} spin 20\n  hole = cut hole(d: 5, depth: 6) on body.side(-y)\n  slot = cut slot(12, 4) on body.top at {y: 9} through\n}\n";

    #[test]
    fn what_is_lifted_off_its_side_is_the_same_until_it_is_moved() {
        let b = sketch(SRC, None);
        let p = b.part("a").unwrap();
        let picks = [super::super::PickPart { core: vec![], name: p.name, reference: false, tris: p.tris.clone(), face: p.tri_face.clone() }];
        for (feature, words) in [("peg", "peg = add box(6, 4, h: 5) at {x: 3, y: 0, z: 20}\n"), ("tab", "tab = add box(6, 4, h: 5) at {x: 20, y: 2, z: 9} along +x spin 20\n"), ("hole", "hole = cut hole(d: 5, depth: 6) at {x: 0, y: -15, z: 10} along +y\n")] {
            let stood = write::stood(SRC, "a", feature).unwrap();
            let face = p.faces.iter().position(|f| f.feature == stood.on.0 && f.role == stood.on.2).unwrap();
            let flat = Flat::of(&b, &picks, "a", face as u32, (glam::Quat::IDENTITY, Vec3::ZERO)).unwrap();
            let said = stood.place(SRC).unwrap_or_default();
            let mut at = flat.own(flat.mid());
            (0..3).for_each(|i| at[i] = said[i].map_or(at[i], |v| v as f32));
            let to = write::lifted(SRC, "a", feature, at, flat.n).unwrap();
            assert!(to.contains(words), "{to}");
            assert!(same(SRC, &to, None, "a", feature), "{to}");
            // And from there it goes on, three millimetres out of it.
            let on = write::free(&to, "a", feature).unwrap().put(&to, flat.n * 3.0);
            assert!(!same(SRC, &on, None, "a", feature));
            assert_eq!(sketch(&on, None).errors, 0, "{on}");
        }
        // (What goes all through a side has none to go through without it.)
        assert_eq!(write::lifted(SRC, "a", "slot", Vec3::ZERO, Vec3::Z), None);
    }

    #[test]
    fn a_part_by_itself_goes_all_three_ways() {
        let f = write::free(SRC, "a", "body").unwrap();
        assert!(f.first && !f.mated);
        let to = f.put(SRC, Vec3::new(5.0, 0.0, -2.0));
        assert!(to.contains("body = box(40, 30, h: 20) at {x: 5, z: -2}"), "{to}");
        let f = write::free(&to, "a", "body").unwrap();
        assert!(f.put(&to, Vec3::new(0.0, 1.0, 2.0)).contains("at {x: 5, y: 1, z: 0}"));
        assert_eq!(write::free(SRC, "a", "peg"), None);
    }
}
