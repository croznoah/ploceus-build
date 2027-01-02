//! The tools that have a card of their own: the exploded view, the section and the ruler. One at a
//! time is out, and its card is where that of the page was, which turns into it and back.

use egui::{Align2, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, epaint, pos2, vec2};
use glam::{Quat, Vec3};

use super::deck::{self, HEAD, Mode, Slot};
use super::figure::{self, Figure, Shows};
use super::measure::{Dims, area_text};
use super::menu::{unit, within};
use super::peek::{From, Sight};
use super::{DRAWN, ORANGE, PEACH, PickPart, Section, UNITS, length_text, traced};
use crate::data::ModelKind;
use crate::icons;
use crate::slider::{self, Home};
use crate::theme::{Theme, alpha, mix, sans};
use crate::viewer::Camera;
use crate::widgets::{self, SegOpt, cr, galley, lerp_color, put};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Aid {
    Explode,
    Section,
    Ruler,
}

impl Aid {
    pub const ALL: [Aid; 3] = [Aid::Explode, Aid::Section, Aid::Ruler];
}

/// How long a card takes to turn into another.
const TURN: f32 = 0.46;

/// Which of them is out, and how far its card is there.
#[derive(Default)]
pub(crate) struct Kit {
    pub out: Option<Aid>,
    /// Asked for: to be taken out, or put away.
    pub press: Option<Aid>,
    /// The page to go back to, where the tool is not for it.
    pub back: Option<Mode>,
    /// How tall each card is to be, as it was last drawn.
    pub wants: [f32; 3],
    tall: f32,
    come: [f32; 3],
    /// How far the page's card has turned into theirs: in time, in shape, and what is on it.
    pub k: f32,
    pub shape: f32,
    pub turned: f32,
    /// It stays that far, for screenshots.
    pub still: Option<f32>,
}

impl Kit {
    /// Where all of it is this frame.
    pub fn step(&mut self, ui: &Ui) {
        let ctx = ui.ctx();
        let id = ui.scope_id().with("tool-out");
        let to = |on: bool| if on { 1.0 } else { 0.0 };
        let on = self.out.is_some();
        let flow = |x: f32| 0.7 * widgets::ease(x) + 0.3 * widgets::spring(x);
        let was = self.k;
        self.k = widgets::tween(ctx, id.with("k"), to(on), TURN, widgets::linear);
        self.shape = widgets::tween(ctx, id.with("shape"), to(on), TURN, flow);
        self.turned = widgets::tween(ctx, id.with("fade"), to(on), TURN, widgets::ease);
        if let Some(k) = self.still {
            (self.k, self.shape, self.turned) = (k, flow(k), widgets::ease(k));
        }
        for a in Aid::ALL {
            let k = widgets::tween(ctx, id.with(("come", a as usize)), to(self.out == Some(a)), TURN, widgets::ease);
            // (One that another takes over from is gone before that is there.)
            self.come[a as usize] = match self.out {
                Some(o) if o == a && self.still.is_some() => self.turned,
                Some(o) if o != a => (2.0 * k - 1.0).max(0.0),
                _ => k,
            };
        }
        if let Some(a) = self.out {
            // (Not drawn yet, as tall as each mostly is.)
            let want = match self.wants[a as usize] {
                0.0 => HEAD + [SET, SET + 167.0, 204.0][a as usize],
                h => h,
            };
            // (From the page's card it is this tall from the start.)
            if was <= 0.0 {
                widgets::tween_set(ctx, id.with("tall"), want);
            }
            self.tall = widgets::tween(ctx, id.with("tall"), want, 0.3, widgets::ease);
        }
    }

    /// It is all theirs.
    pub fn there(&self) -> bool {
        self.turned >= 1.0 && (self.shape - 1.0).abs() < 2e-3
    }

    pub fn come(&self, a: Aid) -> f32 {
        self.come[a as usize]
    }

    /// Where the card goes.
    pub fn at(&self, slot: &Slot) -> Rect {
        Rect::from_min_size(slot.at, vec2(slot.width, self.tall))
    }
}

/// What a card is drawn from.
pub(super) struct Shown<'a> {
    pub t: &'a Theme,
    pub unit: usize,
    /// It takes the pointer.
    pub live: bool,
    /// How far what is on it has come, as the page's card turns into it.
    pub come: f32,
    /// Where it goes, and its ground till then.
    pub r: Rect,
    pub clip: Rect,
    /// The most it may be high under its top line.
    pub most: f32,
    /// In the chat: where the agent had it.
    pub home: Option<&'a Home>,
}

impl Shown<'_> {
    /// What is on it comes one after another down the card, as the page under it clears.
    pub fn k(&self, i: usize) -> f32 {
        ((self.come - 0.25 - 0.05 * i.min(6) as f32) / 0.45).clamp(0.0, 1.0)
    }

    pub fn head(&self) -> Rect {
        self.r.with_max_y(self.r.top() + HEAD)
    }

    /// The top line's name, with the way out: true when that is clicked. And the line under it.
    pub fn title(&self, ui: &mut Ui, name: &str, tip: &str) -> bool {
        let (t, r, head) = (self.t, self.r, self.head());
        widgets::hline(ui.painter(), r.left() + 1.0, r.right() - 1.0, head.bottom() - 0.5, alpha(t.line, self.k(0)));
        come(ui, head, "title", self.k(0), vec2(32.0, 0.0), |ui| deck::back(ui, t, head, name, None, tip, false, self.live))
    }

    /// A button on the top line, the `i`th from the right.
    pub fn button(&self, ui: &mut Ui, i: usize, name: &str, icon: &'static str, can: bool, tip: &str) -> bool {
        let id = ui.scope_id().with(("tool-button", name));
        let c = pos2(self.r.right() - 25.0 - 30.0 * i as f32, self.head().center().y);
        let mut b = within(ui, Rect::from_center_size(c, vec2(28.0, 28.0)), name, 0.35 + 0.65 * widgets::anim(ui, id.with("can"), can, 0.15));
        figure::button(&mut b, self.t, c, id, icon, 15.0, self.live && can, tip)
    }

    /// The units, left of `i` buttons. Where their menu goes comes back, once that is asked for.
    pub fn units(&self, ui: &mut Ui, i: usize) -> Option<Pos2> {
        let id = ui.scope_id().with("tool-unit");
        unit(ui, self.t, id, self.unit, self.r.right() - 12.0 - 30.0 * i as f32, self.head().center().y, self.live)
    }

    /// What can be picked, at the left of the first line.
    fn choice(&self, ui: &mut Ui, opts: &[&str], sel: &mut usize) {
        let opts: Vec<SegOpt> = opts.iter().map(|l| SegOpt { off: !self.live, ..SegOpt::label(l) }).collect();
        let at = Rect::from_min_size(pos2(self.r.left() + 14.0, self.head().bottom() + FIRST - 17.0), vec2(widgets::segmented_width(ui, &opts, true), 34.0));
        track(ui, self.t, at);
        widgets::segmented_with(ui, at.min, Align2::LEFT_TOP, "tool-choice", &opts, sel, true, true);
    }

    /// How much of it: the value at the right of that line, and under both the slider. True when it
    /// was moved.
    fn amount(&self, ui: &mut Ui, value: &str, at: &mut f32) -> bool {
        let (t, top) = (self.t, self.head().bottom());
        let said = put(ui.painter(), pos2(self.r.right() - 16.0, top + FIRST), Align2::RIGHT_CENTER, galley(ui, value, sans(13.0, 600), t.text));
        if let Some(h) = self.home {
            let id = ui.scope_id().with("tool-home");
            h.button(ui, pos2(said.left() - 10.0, top + FIRST), id);
        }
        self.slide(ui, top + SECOND, at)
    }

    /// The slider, with its middle at `cy`.
    fn slide(&self, ui: &mut Ui, cy: f32, at: &mut f32) -> bool {
        let r = Rect::from_center_size(pos2(self.r.center().x, cy), vec2(self.r.width() - 28.0, 20.0));
        let id = ui.scope_id().with("tool-amount");
        let was = *at;
        let moved = slider::show(ui, r, id, at, &Default::default()).changed() && self.live;
        if !moved {
            *at = was;
        }
        if let Some((h, home)) = self.home.and_then(|h| Some((h, h.at?))) {
            h.on_slider(ui, r, (home, *at), id);
        }
        moved
    }
}

/// What a switch on one of the cards slides in.
pub(super) fn track(ui: &Ui, t: &Theme, at: Rect) {
    ui.painter().rect(at, cr(at.height() / 2.0), mix(t.track(), 0.35, t.surface), Stroke::new(1.0, t.line), StrokeKind::Inside);
}

/// Draw with `add` what is `k` of the way there from `by`.
pub(super) fn come<R>(ui: &mut Ui, clip: Rect, salt: &str, k: f32, by: egui::Vec2, add: impl FnOnce(&mut Ui) -> R) -> R {
    let to = by * (1.0 - k);
    let mut c = within(ui, clip.translate(-to), salt, k);
    c.with_visual_transform(egui::emath::TSTransform::from_translation(to), add).inner
}

/// The ground they are all on, once it is no longer the page's.
pub(super) fn ground(ui: &Ui, t: &Theme, kit: &Kit, slot: &Slot, shown: Option<Rect>) -> (Rect, Rect) {
    let r = kit.at(slot);
    if kit.there() {
        deck::ground(ui, t, 1.0, r);
    }
    let clip = shown.filter(|_| !kit.there()).unwrap_or(r);
    ui.interact(clip, ui.scope_id().with("tool-cover"), Sense::click_and_drag());
    (r, clip)
}

/// What a card has to be told of what was done with it.
#[derive(Default)]
pub(super) struct Done {
    /// It is to be put away.
    pub out: bool,
    /// The menu of the units goes here.
    pub units: Option<Pos2>,
    /// How tall it is to be.
    pub tall: f32,
}

const UP: egui::Vec2 = vec2(0.0, 16.0);
/// From the top line to the middle of the first line of what is set, and of the slider under it.
const FIRST: f32 = 33.0;
const SECOND: f32 = 71.0;
/// And to the end of it.
const SET: f32 = 95.0;

// ---------------------------------------------------------------- the exploded view

/// How the parts go apart: how far (0: together, to 1), and which way (0: out from
/// the middle; or only along X, Y or Z).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Apart {
    pub far: f32,
    pub way: usize,
}

impl Default for Apart {
    fn default() -> Self {
        Self { far: 1.0, way: 0 }
    }
}

impl Apart {
    /// As far as they go.
    const MOST: f32 = 1.0;

    pub(super) fn card(&mut self, ui: &mut Ui, v: &Shown) -> Done {
        let mut ui = within(ui, v.clip, "explode-on", 1.0);
        let ui = &mut ui;
        let out = v.title(ui, "Explode", "Put it back together");
        self.controls(ui, v);
        Done { out, units: None, tall: HEAD + SET }
    }

    /// The way back to how it comes, which way they go, and how far: on the model's card and on the
    /// chat's.
    fn controls(&mut self, ui: &mut Ui, v: &Shown) {
        // (In the chat the way back is to where the agent had it.)
        if v.home.is_none() && come(ui, v.head(), "tools", v.k(1), vec2(32.0, 0.0), |ui| v.button(ui, 0, "reset", icons::ROTATE_CW, *self != Self::default(), "Reset")) {
            *self = Self::default();
        }
        come(ui, v.r, "way", v.k(2), UP, |ui| v.choice(ui, &["Outward", "X", "Y", "Z"], &mut self.way));
        let mut at = self.far / Self::MOST;
        let said = format!("{:.0}%", at * 100.0);
        if come(ui, v.r, "far", v.k(3), UP, |ui| v.amount(ui, &said, &mut at)) {
            self.far = (at * 100.0).round() / 100.0 * Self::MOST;
        }
    }
}

/// The exploded view while the chat is drawn, as [`Opened`] is of the section.
pub(crate) struct Pulled {
    /// How the parts are apart on the model (none: they are together).
    pub open: Option<Apart>,
    pub moved: bool,
}

impl Pulled {
    /// The one the agent has to show: along an axis, or out from the middle.
    pub fn asked(axis: Option<usize>) -> Apart {
        Apart { way: axis.map_or(0, |a| a + 1), ..Apart::default() }
    }

    /// The way back to what the agent had. `comes`: it is about to be there.
    fn home(&self, asked: Apart, comes: bool) -> Home {
        let now = self.open.unwrap_or(asked);
        let far = format!("{:.0}%", asked.far / Apart::MOST * 100.0);
        let word = match asked.way {
            w if w == now.way => far,
            0 => "Outward".into(),
            w => format!("{} {far}", ["X", "Y", "Z"][w - 1]),
        };
        let home = Home::new((now.way == asked.way).then_some(asked.far / Apart::MOST), now != asked, word);
        if self.open.is_none() && !comes { home.hidden() } else { home }
    }

    /// Its controls with their top line in `r`, as on the model's card. Where they end, and whether
    /// the way back was taken.
    pub fn controls(&mut self, ui: &mut Ui, t: &Theme, r: Rect, asked: Apart, comes: bool) -> (f32, bool) {
        let r = r.with_max_y(r.top() + HEAD + SET);
        let was = self.open.unwrap_or(asked);
        let mut a = was;
        let home = self.home(asked, comes);
        a.controls(ui, &Shown { home: Some(&home), ..in_chat(t, 0, r) });
        if home.back.get() {
            return (r.bottom(), true);
        }
        if a != was {
            (self.open, self.moved) = (Some(a), true);
        }
        (r.bottom(), false)
    }
}

/// One of the cards' controls, in the chat: all there from the start.
fn in_chat(t: &Theme, unit: usize, r: Rect) -> Shown<'_> {
    Shown { t, unit, live: true, come: 1.0, r, clip: r, most: r.height(), home: None }
}

/// How tall a number with its slider is, one under the other.
pub(super) const DIAL: f32 = 68.0;

/// A number by its name, with the slider of a tool's card under it: how far along it is. True when
/// it was moved.
pub(super) fn dial(ui: &mut Ui, t: &Theme, r: Rect, live: bool, (name, value): (&str, &str), at: &mut f32) -> bool {
    let room = r.width() - 32.0 - widgets::text_width(ui, value, sans(13.0, 600)) - 12.0;
    let cy = r.top() + 21.0;
    put(ui.painter(), pos2(r.left() + 16.0, cy), Align2::LEFT_CENTER, widgets::galley_elide(ui, name, sans(13.5, 560), t.text, room));
    put(ui.painter(), pos2(r.right() - 16.0, cy), Align2::RIGHT_CENTER, galley(ui, value, sans(13.0, 600), t.text));
    Shown { live, ..in_chat(t, 0, r) }.slide(ui, r.top() + 46.0, at)
}

// ---------------------------------------------------------------- the section

/// What a card of the section says: the surface it lays open, or how far that goes along X, Y or Z.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Of {
    Area,
    Side(usize),
}

/// What the cut goes through is worked out for.
#[derive(Clone, PartialEq)]
struct Key {
    kind: ModelKind,
    at: Section,
    shown: Vec<&'static str>,
    places: Vec<(Quat, Vec3)>,
}

/// Where the parts are cut: the edges of what is laid open, part by part.
#[derive(Default)]
struct Cut {
    edges: Vec<Vec<[Vec3; 2]>>,
    area: f32,
    lo: Vec3,
    hi: Vec3,
    /// The same filled in, once that is to be drawn.
    fill: Option<Vec<[Vec3; 4]>>,
}

/// The cut through closed parts at `n`·p = `d`.
fn cut<'a>(parts: impl Iterator<Item = Box<dyn Iterator<Item = [Vec3; 3]> + 'a>>, n: Vec3, d: f32) -> Cut {
    let mut out = Cut { lo: Vec3::MAX, hi: Vec3::MIN, ..Cut::default() };
    let o = n * d;
    for tris in parts {
        let mut edges = vec![];
        for t in tris {
            let Some([a, b]) = traced::cut(&t, (n, d)) else { continue };
            // (Round to the left, seen from where it looks: what is in it is on that side.)
            let on = n.cross((t[1] - t[0]).cross(t[2] - t[0]));
            let e = if (b - a).dot(on) < 0.0 { [b, a] } else { [a, b] };
            out.area += (e[0] - o).cross(e[1] - o).dot(n) / 2.0;
            (out.lo, out.hi) = (out.lo.min(a).min(b), out.hi.max(a).max(b));
            edges.push(e);
        }
        if !edges.is_empty() {
            out.edges.push(edges);
        }
    }
    out
}

/// The section's card, and what it knows of the cut.
#[derive(Default)]
pub(super) struct Cutter {
    /// The section as it was last, for its card as it goes.
    pub last: Option<Section>,
    cut: Option<(Key, Cut)>,
    pub cards: Shows<Of>,
    /// A card to pick by its name, for screenshots.
    pub wants: Option<String>,
}

impl Cutter {
    /// Work out what is cut of `parts`, each turned and moved.
    pub fn work(&mut self, kind: ModelKind, at: Section, parts: &[(&PickPart, Quat, Vec3)]) {
        let key = Key { kind, at, shown: parts.iter().map(|p| p.0.name).collect(), places: parts.iter().map(|p| (p.1, p.2)).collect() };
        if at.at.is_finite() && self.cut.as_ref().is_none_or(|c| c.0 != key) {
            let of = parts.iter().map(|&(p, q, off)| Box::new(p.tris.iter().chain(&p.core).map(move |t| t.map(|v| q * v + off))) as Box<dyn Iterator<Item = [Vec3; 3]>>);
            let mut n = Vec3::ZERO;
            n[at.axis] = 1.0;
            self.cut = Some((key, cut(of, n, at.at)));
        }
    }

    /// There is nothing to say of it here.
    pub fn none(&mut self) {
        self.cut = None;
    }

    fn facts(&self, unit: usize) -> Vec<(Of, &'static str, String, &'static str)> {
        let Some((key, c)) = self.cut.as_ref().filter(|c| c.1.area > 1e-3) else { return vec![] };
        let sides = [("Width", icons::MOVE_HORIZONTAL), ("Depth", icons::MOVE_DIAGONAL), ("Height", icons::MOVE_VERTICAL)];
        let of = sides.into_iter().enumerate().filter(|(i, _)| *i != key.at.axis).map(|(i, (name, icon))| (Of::Side(i), name, format!("{} {}", length_text(c.hi[i] - c.lo[i], unit), UNITS[unit].0), icon));
        std::iter::once((Of::Area, "Cut area", area_text(c.area, unit), icons::AREA)).chain(of).collect()
    }

    /// What there is to see of its cards: the cut is looked at, from where it is open.
    pub fn sight(&self) -> Option<Sight> {
        let (key, c) = self.cut.as_ref().filter(|c| c.1.area > 1e-3)?;
        let mut n = Vec3::ZERO;
        n[key.at.axis] = if key.at.flip { -1.0 } else { 1.0 };
        Some(Sight::span(c.lo, c.hi, From::Front(n)))
    }

    /// What the card that is on says, drawn on the model.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, ui: &Ui, t: &Theme, ws: Rect, cam: &Camera, unit: usize, now: f64) {
        let all = self.facts(unit);
        if let Some(name) = self.wants.take() {
            self.cards.picked = all.iter().find(|f| f.1.starts_with(&name)).map(|f| f.0);
        }
        let (is, was, since, held) = self.cards.at(now);
        let Some((key, c)) = &mut self.cut else { return };
        let p = ui.painter().with_clip_rect(ws.intersect(ui.clip_rect()));
        let to = |v: Vec3| cam.project(v, ws.size()).map(|q| q + ws.min.to_vec2());
        let turn = widgets::play(ui.ctx(), since, 0.0, 0.18, widgets::ease);
        let run = is.map_or(1.0, |_| widgets::play(ui.ctx(), since, 0.0, DRAWN, widgets::cubic_in_out));
        for (what, k, run) in [(was, 1.0 - turn, widgets::cubic_in_out((held as f32 / DRAWN).min(1.0))), (is, turn, run)] {
            let Some((what, value)) = what.filter(|_| k > 0.0).and_then(|w| all.iter().find(|f| f.0 == w)).map(|f| (f.0, &f.2)) else { continue };
            let mut p = p.clone();
            p.multiply_opacity(k);
            let dims = Dims::new(ui, t, &p, run);
            match what {
                Of::Side(i) => dims.side(cam, &to, c.lo, c.hi, i, value, 8.0),
                Of::Area => {
                    let (u, w) = ((key.at.axis + 1) % 3, (key.at.axis + 2) % 3);
                    let at = key.at;
                    let fill = c.fill.get_or_insert_with(|| {
                        c.edges
                            .iter()
                            .flat_map(|e| traced::held(&e.iter().map(|e| e.map(|v| glam::vec2(v[u], v[w]))).collect::<Vec<_>>()))
                            .map(|q| {
                                q.map(|v| {
                                    let mut out = Vec3::ZERO;
                                    (out[u], out[w], out[at.axis]) = (v.x, v.y, at.at);
                                    out
                                })
                            })
                            .collect()
                    });
                    // (From one side of it to the other.)
                    let end = c.lo[u] + (c.hi[u] - c.lo[u]) * run;
                    let mut mesh = egui::Mesh::default();
                    let ink = alpha(lerp_color(ORANGE, PEACH, 0.5), 0.55);
                    for q in fill.iter().filter(|q| q[0][u] <= end || run >= 1.0) {
                        let on: Vec<Pos2> = q.iter().filter_map(|v| { let mut v = *v; if run < 1.0 { v[u] = v[u].min(end); } to(v) }).collect();
                        if on.len() == 4 {
                            let i = mesh.vertices.len() as u32;
                            mesh.vertices.extend(on.into_iter().map(|pos| epaint::Vertex { pos, uv: epaint::WHITE_UV, color: ink }));
                            mesh.add_triangle(i, i + 1, i + 2);
                            mesh.add_triangle(i, i + 2, i + 3);
                        }
                    }
                    p.add(mesh);
                    for [a, b] in c.edges.iter().flatten().filter(|e| e[0][u] <= end || run >= 1.0) {
                        if let (Some(a), Some(b)) = (to(*a), to(*b)) {
                            p.line_segment([a, b], Stroke::new(1.5, ORANGE));
                        }
                    }
                    if let Some(q) = to((c.lo + c.hi) / 2.0) {
                        dims.tag(q, value);
                    }
                }
            }
        }
    }

    /// `span`: from where to where it can cut.
    pub fn card(&mut self, ui: &mut Ui, v: &Shown, s: &mut Section, span: (Vec3, Vec3)) -> Done {
        let mut ui = within(ui, v.clip, "section-on", 1.0);
        let ui = &mut ui;
        let (t, ctx) = (v.t, ui.ctx().clone());
        let id = ui.scope_id().with("section");
        let now = ui.input(|i| i.time);
        let (top, left) = (v.head().bottom(), v.r.left() + 14.0);
        let out = v.title(ui, "Section", "Remove the section");
        let middle = middle(span, s.axis);
        let as_new = s.axis == Section::default().axis && !s.flip && (s.at.is_nan() || s.at == middle);
        let (reset, units) = come(ui, v.head(), "tools", v.k(1), vec2(32.0, 0.0), |ui| (v.button(ui, 0, "reset", icons::ROTATE_CW, !as_new, "Reset"), v.units(ui, 2)));
        if reset {
            *s = Section::default();
        }
        controls(ui, v, s, span, 1);

        // What it lays open.
        let all = self.facts(v.unit);
        let there = widgets::anim(ui, id.with("facts"), !all.is_empty(), 0.2);
        let mut tall = SET;
        if !all.is_empty() {
            let wide = v.r.width() - 28.0;
            let mut fui = within(ui, v.r, "facts", there);
            let ui = &mut fui;
            let laid = figure::laid(all.iter().map(|f| f.0 == Of::Area || figure::fitted(ui, t, &f.2, wide).1), wide);
            for (i, ((what, name, text, icon), r)) in all.iter().zip(&laid).enumerate() {
                let card = Figure { name, icon: Some(icon), text, value: figure::fitted(ui, t, text, wide).0, number: true, shows: true, picked: self.cards.picked == Some(*what), live: v.live, pad: 12.0, fresh: 1.0 };
                let did = come(ui, v.r, name, v.k(4 + i / 2), UP, |ui| figure::figure(ui, t, r.translate(vec2(left, top + SET)), id.with(("card", *what)), &card));
                if v.live {
                    self.cards.did(&ctx, *what, did, now);
                }
            }
            tall += laid.last().map_or(0.0, |r| r.bottom()) + 38.0;
            put(ui.painter(), pos2(v.r.center().x, top + tall - 19.0), Align2::CENTER_CENTER, galley(ui, "Hover a card to see it on the model", sans(12.5, 500), alpha(t.muted, v.k(6))));
        }
        Done { out, units, tall: HEAD + tall }
    }
}

/// Where it is cut when nobody says where.
fn middle(span: (Vec3, Vec3), axis: usize) -> f32 {
    ((span.0[axis] + span.1[axis]) / 2.0 * 100.0).round() / 100.0
}

/// Which side stays (the `flip`th button from the right), which way it is cut, and where: on the
/// model's card and on the chat's.
fn controls(ui: &mut Ui, v: &Shown, s: &mut Section, span: (Vec3, Vec3), flip: usize) {
    s.flip ^= come(ui, v.head(), "flip", v.k(1), vec2(32.0, 0.0), |ui| v.button(ui, flip, "flip", icons::FLIP_VERTICAL2, true, "Keep the other side"));
    let (lo, hi) = (span.0[s.axis], span.1[s.axis]);
    let was = s.axis;
    let now_at = if s.at.is_nan() { middle(span, s.axis) } else { s.at };
    come(ui, v.r, "axis", v.k(2), UP, |ui| v.choice(ui, &["X", "Y", "Z"], &mut s.axis));
    if s.axis != was {
        s.at = f32::NAN;
    }
    let mut at = if hi > lo { ((now_at - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.5 };
    let said = format!("{} {}", length_text(now_at, v.unit), UNITS[v.unit].0);
    if come(ui, v.r, "at", v.k(3), UP, |ui| v.amount(ui, &said, &mut at)) && s.axis == was {
        let step = 0.05f32.max((hi - lo) / 400.0);
        s.at = ((lo + at * (hi - lo)) / step).round() * step;
    }
}

/// The section while the chat is drawn, which may have a card of it: what is moved in the one is
/// moved in the other.
pub(crate) struct Opened {
    /// The one that is open on the model.
    pub open: Option<Section>,
    pub span: (Vec3, Vec3),
    pub unit: usize,
    /// Where the model is looked at from.
    pub from: Vec3,
    pub moved: bool,
}

impl Opened {
    /// The one the agent has to show: open to where the model is looked at from.
    pub fn asked(&self, axis: Option<usize>, at: Option<f32>) -> Section {
        let axis = axis.unwrap_or(Section::default().axis);
        let (lo, hi) = (self.span.0[axis], self.span.1[axis]);
        let at = at.map_or_else(|| middle(self.span, axis), |v| v.clamp(lo.min(hi), hi.max(lo)));
        Section { axis, at, flip: self.from[axis] < 0.0 }
    }

    /// The model is cut there.
    pub fn is(&self, asked: &Section) -> bool {
        self.open.is_some_and(|s| s.axis == asked.axis && ((if s.at.is_nan() { middle(self.span, s.axis) } else { s.at }) - asked.at).abs() < 0.03)
    }

    /// The way back to what the agent had: "12.5 mm", or "X 12.5 mm" from another axis. `comes`: it
    /// is about to be there.
    fn home(&self, asked: &Section, comes: bool) -> Home {
        let same = self.open.is_none_or(|s| s.axis == asked.axis);
        let (lo, hi) = (self.span.0[asked.axis], self.span.1[asked.axis]);
        let at = format!("{} {}", length_text(asked.at, self.unit), UNITS[self.unit].0);
        let word = if same { at } else { format!("{} {at}", ["X", "Y", "Z"][asked.axis]) };
        let home = Home::new((same && hi > lo).then(|| (asked.at - lo) / (hi - lo)), self.open.is_some() && !self.is(asked), word);
        if self.open.is_none() && !comes { home.hidden() } else { home }
    }

    /// Its controls with their top line in `r`, as on the model's card: what is cut there, or would
    /// be. Where they end, and whether the way back was taken.
    pub fn controls(&mut self, ui: &mut Ui, t: &Theme, r: Rect, asked: Section, comes: bool) -> (f32, bool) {
        let r = r.with_max_y(r.top() + HEAD + SET);
        let mut s = self.open.unwrap_or(asked);
        let was = s;
        let home = self.home(&asked, comes);
        controls(ui, &Shown { home: Some(&home), ..in_chat(t, self.unit, r) }, &mut s, self.span, 0);
        if home.back.get() {
            return (r.bottom(), true);
        }
        if s.axis != was.axis {
            s.flip = self.from[s.axis] < 0.0;
        }
        // (What is in the middle of it is at no number.)
        if s.axis != was.axis || s.flip != was.flip || s.at.to_bits() != was.at.to_bits() {
            (self.open, self.moved) = (Some(s), true);
        }
        (r.bottom(), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    #[test]
    fn a_cut_that_is_shown_is_open_to_who_looks() {
        let mut c = Opened { open: None, span: (vec3(-10.0, -20.0, 0.0), vec3(10.0, 20.0, 31.0)), unit: 0, from: vec3(1.0, -1.0, 0.8), moved: false };
        assert_eq!(c.asked(Some(1), None), Section { axis: 1, at: 0.0, flip: true });
        // No further than the design goes, and across Z where nothing is said.
        assert_eq!(c.asked(Some(0), Some(50.0)), Section { axis: 0, at: 10.0, flip: false });
        let s = c.asked(None, None);
        assert_eq!(s, Section { axis: 2, at: 15.5, flip: false });
        // Not open it is to be shown, unless it comes; moved, or cut another way, there is a way back.
        let way = |c: &Opened, comes: bool| { let h = c.home(&s, comes); (h.away, h.word, h.at) };
        assert_eq!((c.is(&s), way(&c, false)), (false, (true, "Show".into(), Some(0.5))));
        assert!(!way(&c, true).0);
        c.open = Some(Section::default());
        assert!(c.is(&s) && !c.is(&c.asked(Some(2), Some(4.0))) && !way(&c, false).0);
        c.open = Some(Section { axis: 2, at: 4.0, flip: false });
        assert_eq!(way(&c, false), (true, "15.5 mm".into(), Some(0.5)));
        c.open = Some(Section { axis: 0, at: f32::NAN, flip: false });
        assert_eq!(way(&c, false), (true, "Z 15.5 mm".into(), None));
    }

    #[test]
    fn what_is_pulled_apart_goes_back_to_how_it_was_shown() {
        let way = |open: Option<Apart>, axis| { let h = Pulled { open, moved: false }.home(Pulled::asked(axis), false); (h.away, h.word) };
        assert_eq!(way(None, None), (true, "Show".into()));
        assert!(!way(Some(Apart::default()), None).0);
        assert_eq!(way(Some(Apart { far: 0.4, way: 0 }), None), (true, "100%".into()));
        assert_eq!(way(Some(Apart::default()), Some(0)), (true, "X 100%".into()));
        assert_eq!(way(Some(Apart { far: 1.0, way: 2 }), None), (true, "Outward".into()));
    }

    /// A box's twelve triangles, looking out of it.
    fn block(lo: Vec3, hi: Vec3) -> Vec<[Vec3; 3]> {
        let mut out = vec![];
        for i in 0..3 {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            for high in [false, true] {
                let at = |a: bool, b: bool| {
                    let mut p = Vec3::ZERO;
                    p[i] = if high { hi[i] } else { lo[i] };
                    p[j] = if a { hi[j] } else { lo[j] };
                    p[k] = if b { hi[k] } else { lo[k] };
                    p
                };
                let q = [at(false, false), at(true, false), at(true, true), at(false, true)];
                let q = if high { q } else { [q[3], q[2], q[1], q[0]] };
                out.extend([[q[0], q[1], q[2]], [q[0], q[2], q[3]]]);
            }
        }
        out
    }

    #[test]
    fn a_cut_has_the_area_it_lays_open() {
        let b = block(vec3(0.0, 0.0, 0.0), vec3(10.0, 20.0, 30.0));
        // One with a hole in it: the same, the other way round.
        let hole = block(vec3(2.0, 2.0, -1.0), vec3(4.0, 6.0, 31.0)).into_iter().map(|[a, b, c]| [c, b, a]);
        let of = |tris: Vec<[Vec3; 3]>, n: Vec3, d: f32| cut(std::iter::once(Box::new(tris.into_iter()) as Box<dyn Iterator<Item = _>>), n, d);
        for (n, d, area) in [(Vec3::Z, 12.0, 200.0), (Vec3::X, 5.0, 600.0), (Vec3::Y, 5.0, 300.0)] {
            assert!((of(b.clone(), n, d).area - area).abs() < 1e-2);
        }
        let c = of(b.iter().copied().chain(hole).collect(), Vec3::Z, 12.0);
        assert!((c.area - 192.0).abs() < 1e-2, "{}", c.area);
        assert_eq!(((c.hi - c.lo).x, (c.hi - c.lo).y), (10.0, 20.0));
        assert_eq!(of(b, Vec3::Z, 40.0).area, 0.0);
    }
}
