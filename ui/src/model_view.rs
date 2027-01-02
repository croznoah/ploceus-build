//! The Model tab (`ModelView.svelte` + `ViewCube.svelte`): the 3D viewport with
//! its floating toolbar, view cube, what is edited on it by hand (`hand.rs`), and the switch between
//! the design's parts (`menu.rs`), what moves (`assembly.rs`) and its checks (`simulation.rs`),
//! each in the same card (`deck.rs`). The camera, the section and the parts hidden are the same
//! in all three; what each has open is as it was left. Clicking a part opens its page in the menu, with the other parts out of
//! the way; clicking one of its features there, or a side of it here, measures that. The
//! exploded view, the section and the ruler (`tools.rs`, `ruler.rs`) each have a card of their own
//! in the place of theirs, and what a measurement is of is turned to (`peek.rs`).

pub(crate) mod deck;
pub(crate) mod figure;
pub(crate) mod fit;
pub(crate) mod measure;
pub(crate) mod menu;
pub(crate) mod hand;
pub(crate) mod lent;
mod peek;
mod reveal;
mod ruler;
mod solids;
mod tools;
mod traced;

use std::collections::{HashMap, HashSet};

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use glam::{Vec3, vec3};

use crate::app::App;
use crate::data::{self, ModelKind};
use crate::icons;
use crate::theme::{Theme, alpha, hex, mix, sans};
pub(crate) use deck::Mode;
pub(crate) use deck::EDGE;
use deck::{Deck, GAP, Slot, TOOLS};
use fit::{Fit, Framer};
use crate::viewer::{self, Camera, RenderOpts};
use crate::widgets::{self, MenuItem, anim, cr, galley, galley_elide, lerp_color, put, theme};
use measure::{MeasureKey, Measurement, draw_measure, measure, measure_feature};
use menu::{Ask, Menu, Place};
pub(crate) use menu::pretty;
use reveal::{Look, Target};
pub(crate) use tools::{Aid, Apart, Opened, Pulled};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Section {
    /// 0 x, 1 y, 2 z
    pub axis: usize,
    pub at: f32,
    pub flip: bool,
}

impl Default for Section {
    fn default() -> Self {
        Self { axis: 2, at: f32::NAN, flip: false }
    }
}

/// Length units: symbol, label, mm per unit, decimals.
pub(crate) const UNITS: [(&str, &str, f32, usize); 5] = [
    ("mm", "Millimeters", 1.0, 2),
    ("cm", "Centimeters", 10.0, 3),
    ("m", "Meters", 1000.0, 5),
    ("in", "Inches", 25.4, 3),
    ("ft", "Feet", 304.8, 4),
];

/// What the parts menu is on: its dimensions and the edges round it, and the faces themselves.
pub(crate) const ORANGE: Color32 = hex(0xf0802e);
/// A bought part's picture in the parts menu: the thing itself is in the middle of it.
const THUMB: egui::Vec2 = vec2(53.0, 30.0);
pub(crate) const PEACH: Color32 = hex(0xffb88a);

/// What is measured, by what it is called, whichever build it is in: its part, the side and the
/// feature.
type Named = (Option<&'static str>, Option<(String, String, u32)>, Option<(&'static str, String)>);

#[derive(Default)]
pub struct ModelState {
    /// 0 assembled, 1 exploded
    pub layout: usize,
    /// How it is exploded, and how it was as the view was last framed for that.
    apart: Apart,
    pulled: Apart,
    /// The tools with a card of their own.
    pub(crate) kit: tools::Kit,
    cutter: tools::Cutter,
    /// The view is turned to what is pointed at, and what may be in front of it.
    peek: peek::Peek,
    solids: peek::Solids,
    pub section: Option<Section>,
    /// Motion does without the ways its parts go.
    pub no_paths: bool,
    /// Parts, Motion or Checks, and the card of the one picked.
    pub deck: Deck,
    /// Its joints or its exploded parts are on their way somewhere.
    moving: bool,
    /// The view as it was left exploded, for when the parts come apart again.
    kept: Option<Camera>,
    /// Motion has the view, and where it was before.
    in_motion: bool,
    before_motion: Option<Camera>,
    /// What each design's view was last fitted to.
    fits: HashMap<u32, Vec<Fit>>,
    /// Checks has the view, and what it last said of it: the room its scale takes, what a section
    /// there cuts, and whether the mesh shows. The tools pressed for it to act on.
    checking: bool,
    checks_k: f32,
    legend: f32,
    low: f32,
    cut: Option<(Vec3, Vec3)>,
    mesh: bool,
    /// Since when it solves what it shows.
    solving: Option<f64>,
    press: (bool, bool),
    /// A screenshot was asked for.
    pub shoot: bool,
    pub assembly: crate::assembly::AssemblyState,
    menu: Menu,
    /// What is being changed by hand, and the tools for that.
    pub(crate) hand: hand::Hand,
    ruler: ruler::Ruler,
    hidden: HashMap<u32, HashSet<&'static str>>,
    /// What the menu's feature or face measures, and what it was worked out for.
    measure_cache: Option<(MeasureKey, Measurement)>,
    /// What the sizes on the model were last drawn for, and of which build; and what they come from,
    /// with that part of it now changed, since when.
    sized: Option<(Named, ModelKind, Measurement)>,
    sized_from: Option<(Measurement, f64)>,
    /// The part and face under the pointer.
    hovered: Option<(&'static str, u32)>,
    /// The hardware line whose thing is, where that is nearer.
    hovered_line: Option<usize>,
    /// The parts shown alone (none: all of them), and the camera's target and distance to go
    /// back to.
    alone: Vec<&'static str>,
    home: Option<(Vec3, f32)>,
    /// What the design will take once it is all there, for the view not to go after it as it is
    /// made (the tour).
    pub grows: Option<(Vec3, Vec3)>,
    /// Designs framed with their parts in view (a file's first build refits).
    pub(crate) framed_parts: HashSet<u32>,
    pub(crate) unit: usize,
    pub(crate) views: HashMap<u32, viewer::View>,
    pub(crate) framed_for: HashMap<u32, usize>,
    pub(crate) previews: HashMap<(ModelKind, u32, &'static str), (egui::TextureId, egui::Vec2)>,
    preview_targets: Vec<((ModelKind, u32, &'static str), viewer::Target)>,
    pick_cache: HashMap<ModelKind, Vec<PickPart>>,
    /// The camera glide (`viewOrbit`): from, to, start.
    glide: HashMap<u32, (Camera, Camera, f64)>,
    /// How many parts of a design being written were there at the last look.
    came: usize,
    /// Each part's opacity: eases down for one to see through (`reveal::plan`), and back.
    faint: HashMap<&'static str, f32>,
    /// What the pointer is on in the parts menu.
    pub listed: Option<Target>,
    /// The same by hand, for screenshots (`PLOCEUS_ACT=hover:part.feature`).
    held: Option<Target>,
    /// What is being made visible, and the parts seen through for it.
    revealed: Option<(RevealKey, Vec<&'static str>)>,
    /// What to make visible next, and since when: passing over a row changes nothing.
    reveal_next: (Option<RevealKey>, f64),
    /// What is lit, and how much: what the menu is on, what is under the pointer, and those
    /// fading after them.
    lit: Vec<(Target, f32)>,
    /// Bought parts, drawn where they go.
    bought: crate::hardware::Bought,
    /// The parts that are the same, for the list: worked out once for a build.
    lots: Option<(ModelKind, Vec<(String, Vec<&'static str>)>)>,
    /// The design's groups of parts.
    groups: Option<(ModelKind, std::rc::Rc<Vec<GroupRow>>)>,
    /// A `hardware` line shown by itself, the parts round it faint (and still to be framed).
    spot: Option<(usize, bool)>,
}

/// What a reveal depends on: another build, layout, set of shown parts or side seen needs another.
#[derive(Clone, PartialEq)]
struct RevealKey {
    target: Target,
    kind: ModelKind,
    layout: usize,
    hidden: Vec<&'static str>,
    look: Look,
}

/// A part is in the way once it hides this share of what the menu is on.
const HIDES: f32 = 0.05;

/// The faces a feature made, and those it was merged into.
fn faces_of(part: &crate::real::Part, feature: &str) -> Vec<u32> {
    let own = |n: &str| n.split('.').next() == Some(feature);
    let made: Vec<u32> = part.faces.iter().enumerate().filter(|(_, f)| f.feature == feature).map(|(i, _)| i as u32).collect();
    // (One with no face left of its own: where it went.)
    if made.is_empty() { part.faces.iter().enumerate().filter(|(_, f)| f.merged.iter().any(|m| own(m))).map(|(i, _)| i as u32).collect() } else { made }
}

impl ModelState {
    /// Take a tool out, or put it away if it is. Another that is out goes first; each starts anew.
    fn tool(&mut self, a: Aid, now: f64) {
        let was = self.kit.out;
        self.put_away();
        if was == Some(a) {
            return;
        }
        self.kit.out = Some(a);
        // (The parts come apart on Parts only, and are cut there; and the colours of Checks are of a
        // shape that is bent: the ruler has the design as it is.)
        let mode = self.deck.mode;
        if a != Aid::Ruler && mode != Mode::Parts || a == Aid::Ruler && mode == Mode::Checks {
            self.kit.back = Some(mode);
            self.deck.mode = Mode::Parts;
        }
        match a {
            Aid::Explode => {
                (self.layout, self.apart) = (1, Apart::default());
                self.menu.go(Place::default(), now);
            }
            Aid::Section => self.section = Some(Section::default()),
            Aid::Ruler => {}
        }
        self.ruler.turn(a == Aid::Ruler, self.menu.at.clone());
    }

    /// The tool that is out goes, back to the page it was taken out over.
    fn put_away(&mut self) {
        self.deck.mode = self.kit.back.unwrap_or(self.deck.mode);
        self.to_page();
    }

    /// The page that is on has its card again, and the model is as it was without the tool.
    fn to_page(&mut self) {
        match self.kit.out {
            Some(Aid::Explode) => self.layout = 0,
            Some(Aid::Section) => self.section = None,
            _ => {}
        }
        (self.kit.out, self.kit.back) = (None, None);
        self.ruler.turn(false, Place::default());
        self.cutter.cards.clear();
    }

    /// The view of `design`, once its camera has stopped moving.
    pub fn at_rest(&self, design: u32) -> Option<&crate::viewer::View> {
        self.views.get(&design).filter(|v| v.still() && !self.travels(design))
    }

    /// Fold the card, or unfold it (screenshots).
    pub fn fold_card(&mut self) {
        self.deck.flip();
    }

    /// Its parts or its camera are on their way somewhere.
    pub fn travels(&self, design: u32) -> bool {
        self.moving || self.glide.contains_key(&design)
    }

    /// Show where a `hardware` line's things are (none: back to all of it).
    pub fn spot(&mut self, line: Option<usize>) {
        self.spot = line.map(|l| (l, true));
        if line.is_some() {
            self.deck.mode = Mode::Parts;
            self.layout = 0;
            self.menu.at = Place::default();
        }
    }

    /// Go to a part's page, from wherever the card is. (Where that is kept to, it stays.)
    pub fn open_part(&mut self, ws: Rect, part: &'static str, now: f64) {
        if self.deck.locked {
            return;
        }
        self.to_page();
        self.deck.mode = Mode::Parts;
        self.deck.set_open(ws, true);
        self.menu.go(Place::part(part), now);
    }

    /// The page of something bought, as a click on its row.
    pub fn open_bought(&mut self, row: &crate::hardware::Row, now: f64) {
        self.to_page();
        self.deck.mode = Mode::Parts;
        self.deck.unfold();
        self.menu.go(Place::bought(row), now);
    }

    /// Go to what the agent shows of the parts: one of them, a feature of it measured, all of them cut
    /// open or apart.
    pub(crate) fn open_show(&mut self, kind: ModelKind, show: &crate::shows::Show, design: u32, now: f64) {
        use crate::shows::{View, same};
        if show.view == View::Section {
            let c = self.lend_cut(design, kind, true);
            return self.cut_at(c.asked(show.axis, show.at), design, now);
        }
        self.to_page();
        (self.deck.mode, self.layout, self.section, self.spot) = (Mode::Parts, 0, None, None);
        match show.view {
            View::Exploded => self.pull_apart(Pulled::asked(show.axis), now),
            _ => {
                let b = crate::real::get(kind);
                let part = show.part.as_deref().and_then(|p| b.as_ref()?.parts.iter().find(|x| same(x.name, p)));
                let feature = show.feature.as_deref().and_then(|f| part?.features.iter().find(|x| same(&x.name, f))).map(|f| f.name.clone());
                self.deck.unfold();
                self.menu.go(Place { part: part.map(|p| p.name), feature, ..Default::default() }, now);
            }
        }
    }

    /// The section, for the chat's card of it. `seen`: the model is what the stage shows.
    pub(crate) fn lend_cut(&self, design: u32, kind: ModelKind, seen: bool) -> Opened {
        let on = seen && self.kit.out == Some(Aid::Section) && self.deck.mode == Mode::Parts;
        // (It is cut as it is put together, however its joints are now.)
        let span = crate::real::get(kind).and_then(|b| b.parts.iter().map(|p| (p.lo, p.hi)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))).unwrap_or_default();
        Opened { open: self.section.filter(|_| on), span, unit: self.unit, from: self.looks_from(design).dir(), moved: false }
    }

    /// The exploded view, the same.
    pub(crate) fn lend_apart(&self, seen: bool) -> Pulled {
        let on = seen && self.kit.out == Some(Aid::Explode) && self.deck.mode == Mode::Parts;
        Pulled { open: on.then_some(self.apart), moved: false }
    }

    /// The parts go apart like that, with the tool for it out.
    pub(crate) fn pull_apart(&mut self, a: Apart, now: f64) {
        if self.kit.out != Some(Aid::Explode) || self.deck.mode != Mode::Parts {
            self.to_page();
            (self.deck.mode, self.section, self.spot) = (Mode::Parts, None, None);
            self.tool(Aid::Explode, now);
        }
        self.apart = a;
    }

    /// The view of `design`, or where it is going.
    fn looks_from(&self, design: u32) -> Camera {
        self.glide.get(&design).map(|g| g.1).or_else(|| self.views.get(&design).map(|v| v.cam)).unwrap_or(Camera::iso())
    }

    /// Cut the model open there, with the tool for it out. What is seen edge on is turned to.
    pub(crate) fn cut_at(&mut self, s: Section, design: u32, now: f64) {
        if self.kit.out != Some(Aid::Section) || self.deck.mode != Mode::Parts {
            self.to_page();
            (self.deck.mode, self.layout, self.spot) = (Mode::Parts, 0, None);
            self.tool(Aid::Section, now);
            let (to, iso) = (self.looks_from(design), Camera::iso());
            if to.dir()[s.axis].abs() < 0.2 && let Some(v) = self.views.get(&design) {
                self.glide.insert(design, (v.cam, Camera { yaw: iso.yaw, pitch: iso.pitch, ..to }, now));
            }
        }
        self.section = Some(s);
    }

    /// A file was rebuilt: the menu stays where it is as far as the new build has the same
    /// part, feature and faces.
    pub fn rebuilt(&mut self, old: ModelKind, new: ModelKind) {
        self.measure_cache = None;
        self.spot = None;
        match crate::real::get(new) {
            Some(b) => self.ruler.rebuilt(&b),
            None => self.ruler = Default::default(),
        }
        let (Some(a), Some(b)) = (crate::real::get(old), crate::real::get(new)) else {
            self.menu.at = Place::default();
            return;
        };
        // (The picture of a part that is as it was does for the new build too.)
        let as_was = |name: &str| a.part(name).zip(b.part(name)).is_some_and(|(p, q)| p.color == q.color && p.look == q.look && p.reference == q.reference && p.tris == q.tris && p.edges == q.edges);
        let kept: HashSet<&'static str> = b.parts.iter().map(|p| p.name).filter(|n| as_was(n)).collect();
        let moves: Vec<_> = self.previews.keys().filter(|k| k.0 == old && kept.contains(k.2)).copied().collect();
        for k in moves {
            if let Some(x) = self.previews.remove(&k) {
                self.previews.insert((new, k.1, k.2), x);
            }
        }
        self.preview_targets.iter_mut().filter(|(k, _)| k.0 == old && kept.contains(k.2)).for_each(|(k, _)| k.0 = new);
        let map = |part: &'static str, face: u32| -> Option<u32> {
            let f = a.part(part)?.faces.get(face as usize)?;
            let np = b.part(part)?;
            np.faces.iter().position(|g| g.feature == f.feature && g.role == f.role && g.instance == f.instance).map(|i| i as u32)
        };
        // (What was just called something else is still the same.)
        if let Some((part, from, to)) = self.hand.renamed.take_if(|(part, from, to)| b.part(part).is_some_and(|p| p.feature(to).is_some() && p.feature(from).is_none())) {
            let of = self.lit.iter_mut().map(|l| (l.0.part, &mut l.0.feature)).chain(self.menu.at.part.map(|p| (p, &mut self.menu.at.feature)));
            of.filter(|(p, f)| *p == part && f.as_ref() == Some(&from)).for_each(|(_, f)| *f = Some(to.clone()));
        }
        // (A side has another number each time: what is lit, and what is pointed at, stay so.)
        self.lit.retain_mut(|(what, _)| match what.face {
            Some(face) => {
                what.face = map(what.part, face);
                what.face.is_some()
            }
            None => true,
        });
        let at = &mut self.menu.at;
        at.face = at.part.zip(at.face).and_then(|(part, face)| map(part, face));
        match at.part.and_then(|p| b.part(p)) {
            Some(p) => at.feature = at.feature.take().filter(|f| p.feature(f).is_some()),
            // (A group stays open, if there still is one.)
            None => *at = Place { groups: std::mem::take(&mut at.groups), item: at.item, ..Default::default() },
        }
        self.hovered = self.hovered.and_then(|(part, face)| Some((part, map(part, face)?)));
    }

    /// The part of a design under a point of a view of it.
    pub(crate) fn part_at(&mut self, kind: ModelKind, cam: &Camera, at: egui::Pos2, size: egui::Vec2) -> Option<&'static str> {
        let parts = self.pick_cache.entry(kind).or_insert_with(|| pick_parts(kind));
        let (o, d) = cam.ray(at, size);
        pick(parts, &[], &[], |_| true, |_| false, None, o, d).map(|p| p.0)
    }

    /// Free the previews and pick data of a model no longer shown.
    pub fn forget(&mut self, kind: ModelKind, rs: &egui_wgpu::RenderState) {
        self.pick_cache.remove(&kind);
        self.previews.retain(|k, _| k.0 != kind);
        let mut r = rs.renderer.write();
        self.preview_targets.retain(|(k, t)| {
            if k.0 == kind {
                if let Some(id) = t.tex {
                    r.free_texture(&id);
                }
                false
            } else {
                true
            }
        });
    }
}

/// `viewOrbit`: 480ms, smoothstep; both angles the short way round, distance
/// and target linearly.
pub(crate) const GLIDE: f32 = 0.48;

pub(crate) fn glide_at(from: &Camera, to: &Camera, k: f32) -> Camera {
    let e = widgets::smoothstep(k);
    let mut c = *to;
    c.target = from.target.lerp(to.target, e);
    c.dist = from.dist + (to.dist - from.dist) * e;
    c.pitch = viewer::half_turn(from.pitch + viewer::half_turn(to.pitch - from.pitch) * e);
    let dy = (to.yaw - from.yaw).sin().atan2((to.yaw - from.yaw).cos());
    c.yaw = from.yaw + dy * e;
    c
}

/// `PLOCEUS_ACT` actions in the model view.
pub fn act(app: &mut App, ctx: &egui::Context, name: &str, arg: &str) {
    let now = ctx.input(|i| i.time);
    let id = app.active.unwrap_or(0);
    let st = &mut app.editor.model;
    match name {
        // `part:lid`, `part:lid.screws`: that part's page, with a feature measured.
        // `face:lid.3`: what that face measures.
        "part" => {
            let (part, feature) = arg.split_once('.').map_or((arg, None), |(p, f)| (p, Some(f.to_string())));
            st.menu.go(Place { feature, ..Place::part(crate::real::intern(part)) }, now);
        }
        // `group:drivetrain`: that group's page.
        "group" => st.menu.go(Place::group(&[crate::real::intern(arg)]), now),
        "face" => {
            let face = arg.rsplit_once('.').and_then(|(p, f)| Some((crate::real::intern(p), f.parse().ok()?)));
            let kind = app.projects.iter().find(|p| p.id == id).map(|p| p.model);
            if let (Some((part, face)), Some(b)) = (face, kind.and_then(crate::real::get)) {
                st.menu.go(Place::face(&b, part, face), now);
            }
        }
        // `ruler`: take it out, or put it away. `point:0.4x0.3`: a click with it that far across the
        // view and down it, `aim:0.4x0.3`: the pointer there; `edges`: it picks edges, or points
        // again. `figure:Angle`: as clicking that card, `figure:@end`: down to the last.
        "ruler" => st.kit.press = Some(Aid::Ruler),
        "shoot" => st.shoot = true,
        // `swap:0.4`: a tool's card that far on its way there, and no further.
        "swap" => st.kit.still = arg.parse().ok(),
        // `apart:1.5.2`: exploded that far, and which way. `cut:0.12`: the section along X, and where.
        "apart" => {
            let (far, way) = arg.rsplit_once('.').unwrap_or((arg, "0"));
            st.apart = Apart { far: far.parse().unwrap_or(1.0), way: way.parse().unwrap_or(0) };
        }
        "cut" => {
            let (axis, at) = arg.split_once('.').unwrap_or((arg, ""));
            st.section = Some(Section { axis: axis.parse().unwrap_or(2), at: at.parse().unwrap_or(f32::NAN), flip: false });
        }
        "edges" => st.ruler.edges = !st.ruler.edges,
        "point" | "aim" => {
            let at = arg.split_once('x').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)));
            if name == "aim" { st.ruler.held = at } else { st.ruler.clicks.extend(at) }
        }
        "undo" => st.ruler.undo(),
        "redo" => st.ruler.redo(),
        "figure" if st.kit.out == Some(Aid::Section) => st.cutter.wants = Some(arg.to_string()),
        "figure" => st.ruler.wants = Some(arg.to_string()),
        "back" => st.menu.escape(now),
        "made" => st.menu.open_made(),
        "part-more" => st.menu.open_details(),
        "sides" => st.ruler.sides = !st.ruler.sides,
        "search" => st.menu.search = Some(arg.to_string()),
        "section" => st.kit.press = Some(Aid::Section),
        "parts" => st.deck.unfold(),
        "layout" => st.layout = 1 - st.layout,
        // `hover:lid`, `hover:box.cavity`: as pointing at that row of the parts menu.
        "hover" => {
            let (part, feature) = arg.split_once('.').map_or((arg, None), |(p, f)| (p, Some(f.to_string())));
            st.held = (!part.is_empty()).then(|| Target { feature, ..Target::part(crate::real::intern(part)) });
        }
        // `joint:lid=60`: open Motion with a joint moved.
        "joint" => {
            (app.editor.tab, st.deck.mode) = ("model", Mode::Motion);
            if let Some((j, v)) = arg.split_once('=') {
                st.assembly.values.insert(j.to_string(), v.parse().unwrap_or(0.0));
            }
        }
        // `hit:door`: what its warning there says, in Checks.
        "hit" => st.assembly.wants_hit = Some(arg.into()),
        // `moves:axle`: with the parts it moves folded out.
        "moves" => {
            (app.editor.tab, st.deck.mode) = ("model", Mode::Motion);
            st.assembly.unfolded = Some(arg.to_string());
        }
        // `play:axle`: open Motion with a joint turning by itself.
        "play" => {
            (app.editor.tab, st.deck.mode) = ("model", Mode::Motion);
            st.assembly.playing.insert(arg.to_string(), true);
        }
        "explode" => st.kit.press = Some(Aid::Explode),
        "cube" => {
            if let Some(v) = st.views.get(&id) {
                let mut to = v.cam;
                let (yaw, pitch) = match arg {
                    "top" => (-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2),
                    "front" => (-std::f32::consts::FRAC_PI_2, 0.0),
                    "right" => (0.0, 0.0),
                    _ => (std::f32::consts::FRAC_PI_2, 0.0),
                };
                to.yaw = yaw;
                to.pitch = pitch;
                st.glide.insert(id, (v.cam, to, now));
            }
        }
        _ => {}
    }
}

/// A part as the model view lists it.
struct PartRow {
    name: &'static str,
    label: String,
    reference: bool,
    bought: bool,
    lo: Vec3,
    hi: Vec3,
    dims: [f32; 3],
    /// The part's features, by name.
    features: Vec<String>,
    /// What the list calls those that are the same as this, and all of them (none: another's row
    /// stands for it).
    lot: String,
    same: Vec<&'static str>,
    /// The group of the design it is in.
    group: Option<&'static str>,
}

/// A group of the design (`group drivetrain "Drive train" { … }`) as the parts menu has it.
struct GroupRow {
    name: &'static str,
    label: String,
    /// What its row and its picture go by, which no part is called.
    key: &'static str,
    /// The groups it is in, from the outermost, and then it.
    path: Vec<&'static str>,
    /// Its parts, and those of the groups inside it.
    parts: Vec<&'static str>,
}

impl GroupRow {
    /// The group it is inside.
    fn inside(&self) -> Option<&'static str> {
        self.path.iter().rev().nth(1).copied()
    }
}

/// The design's groups, those with a part that is there, each after the one it is inside.
fn groups(b: &crate::real::Build) -> Vec<GroupRow> {
    let mut out: Vec<GroupRow> = vec![];
    for g in b.model.iter().flat_map(|m| &m.groups) {
        let name = crate::real::intern(&g.name);
        let parts: Vec<&'static str> = g.parts.iter().filter_map(|p| Some(b.part(p)?.name)).collect();
        let mut path = g.inside.as_deref().and_then(|i| out.iter().find(|o| o.name == i)).map_or(vec![], |o| o.path.clone());
        out.iter_mut().filter(|o| path.contains(&o.name)).for_each(|o| o.parts.extend(&parts));
        path.push(name);
        out.push(GroupRow { name, label: g.title.clone().unwrap_or_else(|| pretty(&g.name)), key: crate::real::intern(&format!("group {}", g.name)), path, parts });
    }
    out.retain(|g| !g.parts.is_empty());
    out
}

/// `fmt` in ModelView: one decimal below 100.
fn fmt(v: f32) -> String {
    if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }
}

/// Millimetres: two decimals below 100, one above.
fn mm(v: f32) -> String {
    if v.abs() >= 100.0 { format!("{v:.1}") } else { format!("{v:.2}") }
}

pub(crate) fn length_text(d: f32, unit: usize) -> String {
    let (sym, _, scale, dec) = UNITS[unit];
    let s = trimmed(if sym == "mm" { mm(d) } else { format!("{:.*}", dec, d / scale) });
    if s == "-0" { "0".into() } else { s }
}

/// Without the zeros at its end: "7.20" → "7.2", "11.00" → "11".
pub(crate) fn trimmed(s: String) -> String {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let now = ui.input(|i| i.time);
    let kind = project.model;

    let ws = rect;
    ui.painter().rect_filled(ws, 0.0, t.viewer);
    let mounted = app.editor.mounted_at;
    let ctx = ui.ctx().clone();
    let edges = app.editor.edges;
    // A design opened from a file: its build on screen and the newest one.
    let real = crate::real::get(kind);
    let built = app.docs.get(&project.id).is_some_and(|d| d.builds_done > 0);
    // (One the agent is still writing builds as it comes.)
    let draft = app.drafts.get(&project.id).filter(|d| d.shown.is_some());
    let came = draft.map(|d| d.came.clone()).unwrap_or_default();
    let written = draft.map(|d| d.since);
    let doc_status = app.docs.get(&project.id).map(|d| DocStatus { building: d.building().or(written), conflict: d.conflict }).or(written.map(|at| DocStatus { building: Some(at), conflict: false }));
    let menu_up = app.menu.is_some() || app.assemble.is_some() || app.editor.chat.capturing();
    // (With no part of it there is no card to say that nothing moves.)
    if app.editor.model.deck.mode == Mode::Motion && real.as_ref().is_some_and(|b| !b.partial && b.parts.is_empty()) {
        app.editor.model.deck.mode = Mode::Parts;
    }
    let motion = app.editor.model.deck.mode == Mode::Motion;
    crate::assembly::step(app, &ctx, motion);
    let (Some(rs), Some(renderer)) = (app.rs.clone(), app.renderer.as_mut()) else { return };
    let st = &mut app.editor.model;
    // (Of one still being written, or in its first build, there is only this to see.)
    st.deck.locked = app.editor.tour || !built;
    // What was changed by hand is written once it builds. (On another design now: what was held of
    // the last goes.)
    if let Some(d) = st.hand.on(project.id).and_then(|was| app.docs.get_mut(&was)) {
        d.drop_held(now);
    }
    let at_work = app.editor.chat.at_work(project.id);
    if let Some(doc) = app.docs.get_mut(&project.id) {
        // (On Parts only, without a card's tool, and not while Ploceus writes the same file.)
        if st.hand.holds_place() && (st.kit.press.is_some() || st.deck.mode != Mode::Parts || st.kit.out.is_some() || at_work) {
            st.hand.put_away(doc, now);
        }
        st.hand.settle(&ctx, doc, now);
    }
    if let Some(a) = st.kit.press.take().filter(|_| !st.deck.locked) {
        st.tool(a, now);
    }
    // (Another page was opened over it, or the design is built anew from nothing.)
    if match st.kit.out {
        None => false,
        Some(_) if st.deck.locked => true,
        Some(Aid::Ruler) => st.deck.mode == Mode::Checks,
        Some(Aid::Explode) => st.deck.mode != Mode::Parts || st.layout == 0,
        Some(Aid::Section) => st.deck.mode != Mode::Parts || st.section.is_none(),
    } {
        st.to_page();
    }
    // (A tool may have gone to another page just now.)
    let motion = st.deck.mode == Mode::Motion;
    let aiding = st.kit.out.is_some();
    let ruling = st.kit.out == Some(Aid::Ruler);
    // Its cards of a side are of what is picked there, else it is what the parts menu is on.
    let siding = ruling && st.ruler.sides;
    if aiding {
        // (The card is not there to point at anything.)
        (st.listed, st.menu.line) = (None, None);
    }
    let (was, mode) = (st.deck.was, st.deck.mode);
    st.deck.step(&ctx, now);
    let (parts_on, checks_on) = (mode == Mode::Parts, mode == Mode::Checks);
    // Checks is drawn over the model as the others show it: the one goes into the other.
    let fresh = st.checks_k <= 0.0;
    let checks_k = widgets::tween(&ctx, ui.scope_id().with("checks-k"), if checks_on { 1.0 } else { 0.0 }, 0.3, widgets::ease);
    st.checks_k = checks_k;
    let infos = renderer.parts_info(&rs.device, kind, project.theme);
    let bought_rows: Vec<(crate::hardware::Row, crate::hardware::Picture)> = real
        .as_ref()
        .map(|b| crate::hardware::bought(b))
        .unwrap_or_default()
        .into_iter()
        .map(|mut r| {
            // (A part that did not build has no page: what is bought has its own then.)
            r.parts.retain(|p| infos.is_empty() || infos.iter().any(|i| i.0 == *p));
            let pic = app.editor.hardware.picture(&ctx, &r, THUMB, 0.2, Color32::TRANSPARENT);
            (r, pic)
        })
        .collect();

    let listed = data::parts(kind);
    if st.lots.as_ref().is_none_or(|l| l.0 != kind) {
        st.lots = real.as_ref().and_then(|b| Some((kind, crate::assemble::plan::lots(b.model.as_ref()?))));
    }
    let lots = st.lots.as_ref().map(|l| l.1.as_slice()).unwrap_or_default();
    if st.groups.as_ref().is_none_or(|g| g.0 != kind) {
        st.groups = real.as_ref().map(|b| {
            let mut all = groups(b);
            all.iter_mut().for_each(|g| g.label = crate::import::readable(ui.ctx(), &g.label, g.name));
            (kind, std::rc::Rc::new(all))
        });
    }
    let groups = st.groups.as_ref().map(|g| g.1.clone()).unwrap_or_default();
    // (Of one inside another, the part is in that.)
    let in_group: HashMap<&'static str, &'static str> = groups.iter().flat_map(|g| g.parts.iter().map(|p| (*p, g.name))).collect();
    let rows: Vec<PartRow> = infos
        .iter()
        .map(|(name, reference, lo, hi)| {
            let d = listed.iter().find(|p| p.name == *name);
            let features = real.as_ref().and_then(|b| b.part(name)).map(|p| p.features.iter().map(|f| f.name.clone()).collect()).unwrap_or_default();
            // (Those of one group: the same in another is there by itself.)
            let group = in_group.get(name).copied();
            let lot = lots.iter().find(|l| l.1.contains(name)).map(|l| (&l.0, l.1.iter().filter(|p| in_group.get(*p).copied() == group).copied().collect::<Vec<_>>()));
            // (One whose first is not on screen speaks for itself.)
            let (lot, same) = match lot.filter(|l| infos.iter().any(|i| i.0 == l.1[0])) {
                Some((what, all)) if all[0] == *name => (if all.len() > 1 { what.clone() } else { pretty(name) }, all),
                Some(_) => (String::new(), vec![]),
                None => (pretty(name), vec![*name]),
            };
            PartRow {
                name,
                lot,
                same,
                group,
                label: pretty(name),
                reference: *reference,
                bought: real.as_ref().and_then(|b| b.part(name)).is_some_and(|p| p.bought),
                lo: *lo,
                hi: *hi,
                dims: d.map(|d| d.dims).unwrap_or((*hi - *lo).to_array()),
                features,
            }
        })
        .collect();
    let has_parts = !rows.is_empty();
    let printed = rows.iter().filter(|r| !r.reference).count();
    if has_parts && st.menu.at.part.is_some_and(|p| !rows.iter().any(|r| r.name == p)) {
        st.menu.at = Place::group(&st.menu.at.groups);
    }
    // (A group may have gone, or be inside another now.)
    while has_parts && let Some(g) = st.menu.at.here() {
        if let Some(row) = groups.iter().find(|x| x.name == g) {
            if st.menu.at.groups != row.path {
                st.menu.at.groups.clone_from(&row.path);
            }
            break;
        }
        st.menu.at.groups.pop();
    }
    if has_parts && st.menu.at.item.is_some_and(|k| !bought_rows.iter().any(|r| r.0.key == k)) {
        st.menu.at.item = None;
    }
    // Parts to pull apart in the exploded view.
    let can_explode = printed > 1;
    // (Once the parts are in: a file's first build lands after the view opens.)
    if has_parts && !can_explode {
        st.layout = 0;
    }

    // ------------------------------------------------ keys
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    let key = |k: egui::Key| !typing && has_parts && !menu_up && ui.input(|i| i.key_pressed(k) && !i.modifiers.any());
    if aiding && !ruling {
        if key(egui::Key::Escape) {
            st.put_away();
            ctx.request_repaint();
        }
    } else if ruling {
        let esc = key(egui::Key::Escape);
        if esc || key(egui::Key::Backspace) || key(egui::Key::Delete) {
            if !st.ruler.less() && esc {
                st.put_away();
            }
            ctx.request_repaint();
        }
        let (undo, redo) = ui.input(|i| {
            let (z, y) = (i.key_pressed(egui::Key::Z), i.key_pressed(egui::Key::Y));
            (i.modifiers.command && z && !i.modifiers.shift, i.modifiers.command && (z && i.modifiers.shift || y))
        });
        if (undo || redo) && !typing && has_parts && !menu_up {
            if undo { st.ruler.undo() } else { st.ruler.redo() }
            ctx.request_repaint();
        }
    } else if parts_on && !st.hand.busy() && key(egui::Key::Escape) {
        st.menu.escape(now);
    }

    // ------------------------------------------------ what is over it
    // The card is at the top left, the tools at the foot of the view: the model is in the middle
    // of what the card leaves, over the scale of Checks.
    let moves = widgets::anim(ui, ui.scope_id().with("deck-moves"), has_parts, 0.28);
    let slot = st.deck.slot(ui, ws, moves, !has_parts && !checks_on);
    // The page's card turns into the tool's, and back: its shape flows from the one to the other
    // while what is on it changes over, all of it from the first frame.
    st.kit.step(ui);
    let (turned, swapped) = (st.kit.turned, st.kit.there());
    let shift = -32.0 * turned;
    st.deck.swap = ((turned > 0.0 || st.kit.shape != 0.0) && !swapped).then(|| deck::Swap { shape: st.kit.shape, fade: turned, to: st.kit.at(&slot), shift, on: aiding });
    let rk = widgets::tween(&ctx, ui.scope_id().with("ruler-out"), if ruling { 1.0 } else { 0.0 }, 0.3, widgets::ease);
    let (free, settled) = (st.deck.free(ws, &slot, slot.open.max(st.kit.k)), st.deck.free(ws, &slot, if slot.on || aiding { 1.0 } else { 0.0 }));
    // (The tour's checks are without the tools: what is over them goes down to the foot.)
    let bare = app.editor.tour && checks_on;
    let under = EDGE + if bare { 0.0 } else { TOOLS + GAP };
    let low_to = if checks_on { st.low.max(under) } else { under };
    let low = widgets::tween(&ctx, ui.scope_id().with("deck-low"), low_to, 0.34, widgets::ease);
    // The room the model is in the middle of, and the one it will have.
    let room = deck::room(free, low).translate(-ws.min.to_vec2());
    let room_to = deck::room(settled, low_to).translate(-ws.min.to_vec2());

    // ------------------------------------------------ scene
    let hidden = st.hidden.entry(project.id).or_default().clone();
    // `motionWeight`: the joints are posed only in Motion (the others show the design at
    // rest), easing in and out.
    let weight = widgets::tween(&ctx, ui.scope_id().with("motion-weight"), if motion { 1.0 } else { 0.0 }, 0.42, widgets::cubic_in_out);
    // The exploded view: the printed parts glide apart from the middle and back
    // (650ms, ease in and out), the camera gliding to frame where they end up. They are apart on
    // Parts only: they come back together for the others, and are as they were left after.
    let layout = if parts_on { st.layout } else { 0 };
    let ek = widgets::tween(&ctx, ui.scope_id().with(("explode", project.id)), if layout == 1 { 1.0 } else { 0.0 }, 0.65, widgets::cubic_in_out);
    let far = widgets::tween(&ctx, ui.scope_id().with("explode-far"), st.apart.far, 0.12, widgets::ease);
    let ways = std::array::from_fn(|i| widgets::tween(&ctx, ui.scope_id().with(("explode-way", i)), if st.apart.way == i { 1.0 } else { 0.0 }, 0.45, widgets::cubic_in_out));
    let explode_now = explode_offsets(&rows, ek * far, ways);
    st.moving = [(weight, motion), (ek, layout == 1), (checks_k, checks_on)].iter().any(|(k, on)| *k != if *on { 1.0 } else { 0.0 });
    // Joint poses from the motion card: a rotation per moved part, its translation added to the offset.
    let poses = crate::assembly::poses(&st.assembly, kind, weight);
    let add_poses = |mut offs: Vec<(&'static str, Vec3)>| {
        for (n, _, tr) in &poses {
            match offs.iter_mut().find(|o| o.0 == *n) {
                Some(o) => o.1 += *tr,
                None => offs.push((*n, *tr)),
            }
        }
        offs
    };
    let offsets = add_poses(explode_now.clone());
    // Where the parts are headed, for framing, the section's span and the view cube.
    let target_offsets = add_poses(explode_offsets(&rows, if layout == 1 { st.apart.far } else { 0.0 }, std::array::from_fn(|i| if st.apart.way == i { 1.0 } else { 0.0 })));
    // Measurements are of the design as assembled (posed, not pulled apart).
    let pose_offsets = add_poses(vec![]);
    let rotations: Vec<(&'static str, glam::Quat)> = poses.iter().map(|(n, q, _)| (*n, *q)).collect();
    // The part the menu is on is shown alone: the rest fade out. So are
    // those of a group, on its page.
    let item = st.menu.at.item.and_then(|k| bought_rows.iter().map(|r| &r.0).find(|r| r.key == k));
    let alone: Vec<&'static str> = match &st.menu.at {
        _ if !parts_on => vec![],
        // (What is bought is shown by itself too, where the design has it in place.)
        Place { item: Some(_), .. } => item.map(menu::things).unwrap_or_default(),
        _ if rows.len() < 2 => vec![],
        Place { part: Some(part), .. } => vec![part],
        at => at.here().and_then(|name| groups.iter().find(|g| g.name == name)).map(|g| g.parts.clone()).unwrap_or_default(),
    };
    // (Hidden, there is nothing to show of it.)
    let alone = if alone.iter().all(|p| hidden.contains(p)) { vec![] } else { alone };
    let item = item.filter(|_| !alone.is_empty());
    let shown = |r: &PartRow| !hidden.contains(r.name) && (alone.is_empty() || alone.contains(&r.name));
    let (clo, chi) = content_box(&rows, &target_offsets, |_| true);
    let framer = Framer { build: real.as_deref(), rows: &rows, rotations: &rotations, offsets: &target_offsets, size: ws.size(), room: room_to, moving: motion.then(|| (st.assembly.values.clone(), kind)), grows: st.grows, bought: item.filter(|r| r.placed).zip(real.as_deref()).and_then(|(r, b)| crate::hardware::bounds(b, &r.lines)) };

    let fits = st.fits.entry(project.id).or_default();
    let view = st.views.entry(project.id).or_default();
    // A file's first build lands after the (empty) view was framed: frame its parts.
    if has_parts && view.fitted && !st.framed_parts.contains(&project.id) && matches!(kind, ModelKind::File { .. }) {
        view.fitted = false;
    }
    if has_parts {
        st.framed_parts.insert(project.id);
    }
    if !view.fitted {
        view.cam = if has_parts { fit::add(fits, framer.all(&Camera::iso())) } else { view.framed(renderer, kind, project.theme, Camera::iso().dir()) };
        view.fitted = true;
        st.framed_for.insert(project.id, layout);
    }
    let switched = was.is_some_and(|w| w != mode);
    // Checks gives back the view a page of it had turned.
    let checking = checks_on && has_parts;
    if st.checking && !checking {
        let at = st.glide.get(&project.id).map_or(view.cam, |g| g.1);
        if let Some(to) = app.editor.simulation.leave(project.id, at) {
            st.glide.insert(project.id, (view.cam, to, now));
        }
    }
    if has_parts && st.framed_for.get(&project.id).is_some_and(|l| *l != layout) {
        // Switching layouts frames the new layout from the iso direction, gliding there. Going
        // to another mode and back, the view stays on the side it is on, and is as it was left.
        let at = st.glide.get(&project.id).map_or(view.cam, |g| g.1);
        let to = match (switched, layout, st.kept.take()) {
            (true, 1, Some(kept)) => kept,
            (true, 0, _) => {
                st.kept = Some(at);
                fit::add(fits, framer.all(&view.cam))
            }
            _ if alone.is_empty() => fit::add(fits, framer.all(&Camera::iso())),
            _ => fit::add(fits, framer.parts(&alone, &view.cam)),
        };
        st.glide.insert(project.id, (view.cam, to, now));
        st.framed_for.insert(project.id, layout);
        st.home = None;
    }
    // Pulled further apart, or another way, they are kept in view if they were.
    if st.pulled != st.apart {
        let other = st.pulled.way != st.apart.way;
        st.pulled = st.apart;
        let at = st.glide.get(&project.id).map_or(view.cam, |g| g.1);
        if has_parts && layout == 1 && alone.is_empty() && let Some(to) = fit::follow(fits, &at, framer.all(&at)) {
            match st.glide.get_mut(&project.id) {
                Some(g) => g.1 = to,
                None if other => _ = st.glide.insert(project.id, (view.cam, to, now)),
                None => view.cam = to,
            }
        }
    }
    // A part shown alone is framed too, from the side it is seen from; going back to all of
    // them, so is what was in view before.
    if st.alone != alone && has_parts {
        let to = if alone.is_empty() {
            let (target, dist) = st.home.take().unwrap_or_else(|| {
                let all = fit::add(fits, framer.all(&view.cam));
                (all.target, all.dist)
            });
            Camera { target, dist, ..view.cam }
        } else {
            if st.alone.is_empty() {
                let c = st.glide.get(&project.id).map_or(view.cam, |g| g.1);
                st.home = Some((c.target, c.dist));
            }
            let at = st.glide.get(&project.id).map_or(view.cam, |g| g.1);
            fit::add(fits, framer.parts(&alone, &at))
        };
        st.glide.insert(project.id, (view.cam, to, now));
        st.alone = alone.clone();
        // (Back on a part of the exploded view, that is not what all of them are framed by.)
        if switched && layout == 1 {
            st.home = None;
        }
    }
    // On Motion all that the parts pass through is in view, and after it what was before (but a
    // view turned or zoomed by hand is left alone).
    if has_parts && st.in_motion != motion {
        st.in_motion = motion;
        let at = st.glide.get(&project.id).map_or(view.cam, |g| g.1);
        let to = match st.before_motion.take() {
            None if motion && fit::fitted(fits, &at) => {
                st.before_motion = Some(at);
                Some(fit::add(fits, framer.all(&at)))
            }
            // (Exploded it was framed for that just now.)
            Some(before) if !motion && layout == 0 && fits.iter().any(|f| f.reach && f.shows(&at)) => Some(before),
            _ => None,
        };
        if let Some(to) = to {
            st.glide.insert(project.id, (view.cam, to, now));
        }
    }
    if checking && !st.checking {
        let at = st.glide.get(&project.id).map_or(view.cam, |g| g.1);
        if let Some(to) = app.editor.simulation.enter(project.id, at) {
            st.glide.insert(project.id, (view.cam, to, now));
        }
    }
    st.checking = checking;
    // More parts of a design that is being written: all of them in view, unless it was turned by hand.
    if came.len() != st.came {
        let more = came.len() > st.came && st.came > 0;
        st.came = came.len();
        let at = st.glide.get(&project.id).map_or(view.cam, |g| g.1);
        if more && fit::fitted(fits, &at) {
            st.glide.insert(project.id, (view.cam, fit::add(fits, framer.all(&at)), now));
        }
    }
    // The camera glide (`viewOrbit`); dragging or zooming stops it.
    if let Some((from, to, start)) = st.glide.get_mut(&project.id).map(|g| {
        fit::keep(fits, &mut g.1, ws.size(), room_to);
        *g
    }) {
        let k = (widgets::elapsed(&ctx, start) / if st.peek.brisk(start) { peek::BRISK } else { GLIDE }).clamp(0.0, 1.0);
        view.stop_tween();
        view.cam = glide_at(&from, &to, k);
        if k >= 1.0 {
            st.glide.remove(&project.id);
        } else {
            ctx.request_repaint();
        }
    } else if has_parts {
        fit::keep(fits, &mut view.cam, ws.size(), room);
    }

    view.cam.shift = Camera::shift_to(ws.size(), room);

    // (On Checks, what is cut is what is shown there.)
    let span = st.cut.filter(|_| checks_on).unwrap_or((clo, chi));
    let section_span = st.section.map(|s| (span.0[s.axis], span.1[s.axis]));
    if let (Some(s), Some((lo, hi))) = (st.section.as_mut(), section_span) {
        // (Or it is of another shape than this.)
        if !(lo..=hi).contains(&s.at) && lo < hi {
            s.at = if s.at.is_nan() { ((lo + hi) / 2.0 * 100.0).round() / 100.0 } else { s.at.clamp(lo, hi) };
        }
        st.cutter.last = Some(*s);
    }
    let clip = st.section.map(|s| {
        let mut n = Vec3::ZERO;
        n[s.axis] = 1.0;
        if s.flip { (-n, -s.at) } else { (n, s.at) }
    });
    // (What is made inside a part is seen by the near half of it going out of the way.)
    let looks = parts_on && !aiding && !at_work && clip.is_none();
    let clip = clip.or(st.hand.opened(&ctx, real.as_deref().filter(|_| looks), &st.menu.at, &view.cam));
    let mut hidden_list: Vec<&'static str> = rows.iter().filter(|r| !shown(r)).map(|r| r.name).collect();
    hidden_list.sort();

    // ------------------------------------------------ what the parts menu points at
    st.pick_cache.entry(kind).or_insert_with(|| pick_parts(kind));
    let pointed = st.held.clone().or_else(|| st.listed.clone()).filter(|p| rows.iter().any(|r| r.name == p.part && shown(r)));
    let over = st.hovered.filter(|(p, _)| rows.iter().any(|r| r.name == *p && shown(r)));
    let place = if siding { st.ruler.side() } else if parts_on && !aiding { st.menu.at.clone() } else { Place::default() };
    // (Where there is only one part, its sides are what one points at from the first.)
    let one = rows.len() == 1;
    let depth = if siding { 1 } else { place.depth() };
    // What the menu is on stays in sight while the pointer is elsewhere. (Its own part turns
    // see-through only if it hides it whole: the edges of a hole show where it is.)
    let on: Vec<Target> = match &place {
        Place { part: Some(part), face: Some(face), .. } => vec![Target { face: Some(*face), ..Target::part(part) }],
        Place { part: Some(part), feature: Some(f), .. } => vec![Target { feature: Some(f.clone()), ..Target::part(part) }],
        _ => vec![],
    };
    // (Only on a part's page: among all the parts nothing gives way, they just light up.)
    let (in_list, look) = (pointed.is_some(), |own| Look { cam: view.cam, clip, share: HIDES, own });
    let mut next = pointed
        .clone()
        .map(|t| (t, look(0.15)))
        .or(on.first().map(|t| (t.clone(), look(0.03))))
        .filter(|_| depth > 0)
        .map(|(target, look)| RevealKey { target, kind, layout, hidden: hidden_list.clone(), look });
    // Turning the view keeps what is in sight in sight.
    if ui.input(|i| i.pointer.any_down()) {
        next = st.revealed.as_ref().map(|r| r.0.clone());
    }
    if st.reveal_next.0 != next {
        st.reveal_next = (next.clone(), now);
    }
    if st.revealed.as_ref().map(|r| &r.0) != next.as_ref() {
        // A moment's rest first, and a longer one before all goes back: the way from one row to
        // the next is not a reason to.
        let wait = st.reveal_next.1 + if next.is_none() { 0.2 } else if in_list { 0.09 } else { 0.4 } - now;
        if wait > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        } else {
            st.revealed = next.map(|key| {
                let picks = &st.pick_cache[&kind];
                let bodies: Vec<reveal::Body> = rows
                    .iter()
                    .filter(|r| shown(r))
                    .filter_map(|r| {
                        let p = picks.iter().find(|p| p.name == r.name)?;
                        let find = |l: &[(&'static str, Vec3)]| l.iter().find(|o| o.0 == r.name).map_or(Vec3::ZERO, |o| o.1);
                        let rot = rotations.iter().find(|o| o.0 == r.name).map_or(glam::Quat::IDENTITY, |o| o.1);
                        Some(reveal::Body { name: r.name, reference: r.reference || (!alone.is_empty() && !alone.contains(&r.name)), tris: &p.tris, lo: r.lo, hi: r.hi, rot, off: find(&target_offsets) })
                    })
                    .collect();
                let of: Option<HashSet<usize>> = lit_faces(real.as_deref(), &key.target).and_then(|faces| {
                    let faces: HashSet<u32> = faces.into_iter().collect();
                    let p = picks.iter().find(|p| p.name == key.target.part)?;
                    Some(p.face.iter().enumerate().filter(|(_, f)| faces.contains(f)).map(|(i, _)| i).collect())
                });
                let faint = reveal::plan(key.target.part, of.as_ref(), &bodies, &key.look);
                (key, faint)
            });
        }
    }
    // Easing 22% of the way per 60th of a second, snapping within 0.005: how much of a part to
    // see through shows, and what is lit.
    let step = 1.0 - 0.78f32.powf(ui.input(|i| i.stable_dt).clamp(0.0, 0.1) * 60.0);
    let ease = |v: &mut f32, target: f32| {
        if *v != target {
            let next = *v + (target - *v) * step;
            *v = if (next - target).abs() < 0.005 { target } else { next };
            ctx.request_repaint();
        }
    };
    // What goes along with what is dragged: lit, over where it was. (A part
    // that is not shown comes in for that.)
    let along = st.hand.others(&ctx, &rs.device, real.as_ref(), kind, now);
    let mut opacity: Vec<(&'static str, f32)> = vec![];
    for r in &rows {
        let through = st.revealed.as_ref().is_some_and(|(_, faint)| faint.contains(&r.name));
        let v = st.faint.entry(r.name).or_insert(1.0);
        ease(v, if through { 0.2 } else { 1.0 });
        // The parts not shown alone go, and come back, with the camera's glide.
        let aside = !alone.is_empty() && !alone.contains(&r.name);
        let there: f32 = match along.lit.iter().any(|l| l.0 == r.name) {
            _ if !aside => 1.0,
            true if along.on => 0.4,
            _ => 0.0,
        };
        let there = if st.spot.is_some() { there.min(0.16) } else { there };
        let v = *v * widgets::tween(&ctx, ui.scope_id().with(("aside", project.id, r.name)), there, 0.36, widgets::cubic_in_out);
        // (One the agent has just written comes in.)
        let v = v * came.iter().find(|c| c.0 == r.name).map_or(1.0, |c| widgets::ease((widgets::elapsed(&ctx, c.1) / 0.5).clamp(0.0, 1.0)));
        if v < 1.0 {
            opacity.push((r.name, v));
        }
    }
    // Lit: what the menu is on, and what is pointed at, in it or in the view: a part among the
    // others, a face on a page further in.
    let over = over.map(|(part, face)| {
        let feature = real.as_ref().and_then(|b| b.part(part)?.faces.get(face as usize)).map(|f| f.feature.clone()).filter(|f| !f.is_empty());
        if depth == 0 && !one { Target::part(part) } else { Target { part, feature, face: Some(face) } }
    });
    let mut light: Vec<(Target, f32)> = vec![];
    // (A face of the measured feature stands out from the rest of it.)
    let within = pointed.as_ref().or(over.as_ref()).is_some_and(|p| p.face.is_some());
    // (With a tool out it is what the tool does that is to be seen.)
    let on = on.into_iter().filter(|_| !st.hand.takes());
    light.extend(on.map(|t| {
        let k = if within && t.face.is_none() { 0.45 } else { 1.0 };
        (t, k)
    }));
    // (Stronger from the menu, where the eye still has to find it.)
    // (A row of the list is of every part that is the same, or of a group.)
    let over_group = st.menu.over.filter(|_| st.held.is_none()).and_then(|g| groups.iter().find(|x| x.name == g));
    let alike = pointed.as_ref().filter(|t| depth == 0 && t.feature.is_none()).map_or(&[][..], |t| {
        if let Some(g) = over_group.filter(|g| g.parts.contains(&t.part)) {
            return &g.parts;
        }
        rows.iter().map(|r| &r.same).chain(bought_rows.iter().map(|b| &b.0.parts)).find(|s| s.contains(&t.part)).map_or(&[][..], |s| s.as_slice())
    });
    light.extend(alike.iter().filter(|p| Some(**p) != pointed.as_ref().map(|t| t.part)).map(|p| (Target::part(p), 1.0)));
    if let Some((t, k)) = pointed.clone().map(|t| (t, 1.0)).or(over.clone().map(|t| (t, 0.65)))
        && !light.iter().any(|l| l.0.part == t.part && l.0.face == t.face && (t.face.is_some() || l.0.feature == t.feature))
    {
        light.push((t, k));
    }
    for (l, _) in &light {
        if !st.lit.iter().any(|x| x.0 == *l) {
            st.lit.push((l.clone(), 0.0));
        }
    }
    for (what, k) in &mut st.lit {
        ease(k, light.iter().find(|l| l.0 == *what).map_or(0.0, |l| l.1));
    }
    st.lit.retain(|(what, k)| *k > 0.0 || light.iter().any(|l| l.0 == *what));
    let (mut tints, mut glows, mut outlines) = (vec![], vec![], vec![]);
    // The card of a measurement that is on: the surface stands back for it, and an area comes over it.
    let shows = st.ruler.figures.at(now);
    let shows_k = |id: &str, on: bool| widgets::tween(&ctx, ui.scope_id().with(id), if on && depth == 1 { 1.0 } else { 0.0 }, 0.18, widgets::ease);
    let area = shows_k("area-lit", shows.0 == Some(traced::Show::Area));
    let aside = shows_k("area-aside", shows.0.is_some());
    // (The edge that is traced is all of it that counts: not round the holes in it.)
    let edge = shows_k("edge-traced", shows.0 == Some(traced::Show::Perimeter));
    // Each is drawn on; one left half way goes from there.
    let (is, was, since, held) = shows;
    let drawn_on = (is.map_or(1.0, |_| widgets::play(&ctx, since, 0.0, DRAWN, widgets::cubic_in_out)), widgets::cubic_in_out((held as f32 / DRAWN).min(1.0)));
    let sweep = (area > 0.0).then(|| {
        let run = if is == Some(traced::Show::Area) {
            drawn_on.0
        } else if was == Some(traced::Show::Area) {
            drawn_on.1
        } else {
            1.0
        };
        // From the lower left of the view to its upper right.
        let way = (view.cam.right() + view.cam.up() * 0.6).normalize();
        let at = if run < 1.0 { st.pick_cache.get(&kind).and_then(|p| reach(p, &st.lit, real.as_deref(), &offsets, &rotations, way)).map_or(FAR, |(lo, hi)| lo + (hi - lo) * run) } else { FAR };
        (lerp_color(PEACH, ORANGE, 0.7), area, way, at)
    });
    // (Faces over the features they are in. The newest last: there is room for a few at once.)
    let mut order: Vec<&(Target, f32)> = st.lit.iter().collect();
    order.sort_by_key(|(what, _)| what.face.is_some());
    let whole = order.iter().filter(|l| l.0.face.is_none() && l.0.feature.is_none()).count();
    for (what, k) in order.into_iter().rev().take(8.max(whole)).rev() {
        match lit_faces(real.as_deref(), what) {
            // (There is nothing of it to be seen, or no longer.)
            Some(faces) if faces.is_empty() => {}
            None => {
                tints.push((what.part, PEACH, 0.75 * k));
                // (A reference is too pale for a tint alone to show.)
                if rows.iter().any(|r| r.name == what.part && r.reference)
                    && let Some(p) = real.as_ref().and_then(|b| b.part(what.part))
                {
                    glows.push((what.part, (0..p.faces.len() as u32).collect(), PEACH, 0.75 * k));
                }
            }
            Some(faces) => {
                outlines.push((what.part, faces.clone(), ORANGE, k * (1.0 - 0.6 * aside * (1.0 - area)) * (1.0 - edge)));
                glows.push((what.part, faces, PEACH, 0.85 * (1.0 - 0.65 * aside) * k));
            }
        }
    }
    for (part, faces) in along.lit.iter().take(16) {
        glows.push((*part, faces.clone(), PEACH, 0.7 * along.k));
    }
    let has_bought = real.as_deref().is_some_and(crate::hardware::has_placed);
    // Every line that buys the same as this one.
    let buys = |line: usize| bought_rows.iter().find(|(r, _)| !r.nut && r.lines.contains(&line)).map_or(&[][..], |(r, _)| r.lines.as_slice());
    // (One that is a part of the design goes with it. And with one shown alone the others go.)
    let gone = |i: usize| match (&real, item) {
        (_, Some(r)) => !r.lines.contains(&i),
        (Some(b), _) => b.hardware[i].line.part.as_deref().is_some_and(|p| hidden.contains(p)) || bought_rows.iter().any(|(r, _)| !r.nut && hidden.contains(r.key) && r.lines.contains(&i)),
        _ => false,
    };
    let bought = match &real {
        Some(b) if has_bought => {
            let lit = st.spot.map(|s| s.0).or(st.menu.line.or(st.hovered_line).filter(|_| depth == 0 && parts_on && item.is_none()));
            st.bought.surfaces(&rs.device, &ctx, kind, b, (lit.map_or(&[], |l| buys(l)), ORANGE), &gone)
        }
        _ => vec![],
    };
    if let (Some((line, true)), Some(b)) = (st.spot, &real) {
        if let Some((lo, hi)) = crate::hardware::bounds(b, buys(line)) {
            let to = fit::add(fits, framer.span(lo, hi, &view.cam));
            st.glide.insert(project.id, (view.cam, to, now));
        }
        st.spot = Some((line, false));
    }
    // (What is seen through, or not there, hides nothing.)
    let clear: Vec<&'static str> = opacity.iter().filter(|o| o.1 < 0.6).map(|o| o.0).chain(hidden.iter().copied()).collect();
    let o = RenderOpts {
        bought,
        bought_alone: item.is_some(),
        background: Some(t.viewer),
        dark: t.dark,
        edges,
        // (Those set aside for one shown alone fade instead.)
        hidden: rows.iter().filter(|r| hidden.contains(r.name)).map(|r| r.name).collect(),
        clip,
        offsets: offsets.clone(),
        rotations: rotations.clone(),
        opacity,
        tints,
        glows,
        sweep,
        outlines,
        ghosts: (along.ghosts, along.k),
        pixels: ctx.pixels_per_point(),
        ..Default::default()
    };
    // (On Checks the view over it takes the pointer.)
    let resp = ui.interact(ws, ui.scope_id().with("viewport"), if checks_on { Sense::hover() } else { Sense::click_and_drag() });
    view.in_hand = st.hand.in_hand();
    view.under = !checks_on && st.hand.over(&ctx);
    view.nudge = st.hand.ahead(real.as_deref(), app.docs.get(&project.id));
    if !checks_on && (resp.dragged() || ((resp.hovered() || view.under) && ui.input(crate::viewer::gesturing))) {
        st.glide.remove(&project.id);
    }
    if resp.clicked() || (st.spot.is_some() && !menu_up && ui.input(|i| i.key_pressed(egui::Key::Escape))) {
        st.spot = None;
    }
    view.backdrop = !checks_on;
    let base = (checks_k > 0.0).then(|| o.clone());
    if checks_k < 1.0 || !built {
        view.show(ui, renderer, &rs, ws, &resp, kind, project.theme, o);
    }
    let cam = view.cam;
    // `.canvas { animation: fade 0.5s var(--ease) }` as the editor mounts: the
    // picture fades in from the card's background.
    let fade = widgets::play(&ctx, mounted, 0.0, 0.5, widgets::ease);
    if fade < 1.0 {
        ui.painter().rect_filled(ws, 0.0, t.bg.gamma_multiply(1.0 - fade));
    }

    // Parts' 34×32 previews, rendered once per design colour.
    for r in &rows {
        let key = (kind, u32::from_be_bytes(project.theme.to_array()), r.name);
        if !st.previews.contains_key(&key) {
            let (target, size) = renderer.thumbnail_of(&rs, kind, project.theme, 96.0, ui.ctx().pixels_per_point().max(1.0), &[r.name]);
            st.previews.insert(key, (target.tex.unwrap(), size));
            st.preview_targets.push((key, target));
        }
    }

    for g in groups.iter() {
        let key = (kind, u32::from_be_bytes(project.theme.to_array()), g.key);
        if !st.previews.contains_key(&key) {
            let (target, size) = renderer.thumbnail_of(&rs, kind, project.theme, 96.0, ui.ctx().pixels_per_point().max(1.0), &g.parts);
            st.previews.insert(key, (target.tex.unwrap(), size));
            st.preview_targets.push((key, target));
        }
    }

    // ------------------------------------------------ picking and measuring
    // What is under the pointer (not while orbiting).
    let picks = &st.pick_cache[&kind];
    let there = |n: &str| rows.iter().any(|r| r.name == n && shown(r));
    let beneath = |pos: egui::Pos2| {
        let (o, d) = cam.ray(pos - ws.min.to_vec2(), ws.size());
        pick(picks, &offsets, &rotations, there, |_| false, clip, o, d)
    };
    // (A screw is a thing of its own among the parts, and not on the page of one.)
    let screw = |pos: egui::Pos2, past: Option<f32>| {
        let b = real.as_deref().filter(|_| depth == 0 && item.is_none() && !aiding && !siding && parts_on)?;
        let turned = |n: &str| rotations.iter().find(|x| x.0 == n).map_or(glam::Quat::IDENTITY, |x| x.1);
        let moved = |n: &str| offsets.iter().find(|x| x.0 == n).map_or(Vec3::ZERO, |x| x.1);
        st.bought.hit(b, |n| there(n).then(|| (turned(n), moved(n))), gone, clip, cam.ray(pos - ws.min.to_vec2(), ws.size())).filter(|h| past.is_none_or(|p| h.1 <= p)).map(|h| h.0)
    };
    let hit = resp.hover_pos().filter(|_| !resp.dragged() && parts_on && (!ruling || siding) && st.hand.points());
    let (at, hit) = (hit, hit.and_then(beneath));
    let line = at.and_then(|at| screw(at, hit.map(|h| h.2)));
    let hit = hit.filter(|_| line.is_none()).map(|(part, face, _)| (part, face));
    // (On an edge it is the side that would move with it.)
    let aim = st.hand.aims().filter(|_| parts_on);
    let hit = aim.flatten().or(hit);
    let lit = aim.unwrap_or(hit);
    if st.hovered != lit || st.hovered_line != line {
        (st.hovered, st.hovered_line) = (lit, line);
        ctx.request_repaint();
    }
    // A click opens the part, then measures its sides; on nothing, it goes back.
    let mut opened = false;
    if ui.input(|i| i.pointer.any_pressed()) {
        st.hand.pressed();
    }
    // (It is on what is under it, whatever is over the view there: an edge that can be pulled, a
    // handle. And just beside the model it is still on that.)
    let clicked = resp.interact_pointer_pos().filter(|_| resp.clicked() && parts_on).and_then(|at| {
        let near = [0.0, 4.0, 8.0].into_iter().flat_map(|far| (0..8).map(move |i| at + far * egui::Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4)));
        near.into_iter().find_map(|at| {
            let part = beneath(at);
            match screw(at, part.map(|h| h.2)) {
                Some(line) => Some(Err(line)),
                None => part.map(|(part, face, _)| Ok((part, face))),
            }
        })
    });
    let screwed = clicked.and_then(Result::err).and_then(|l| bought_rows.iter().map(|r| &r.0).find(|r| !r.nut && r.lines.contains(&l)));
    let clicked = clicked.and_then(Result::ok);
    if resp.clicked() && siding {
        st.ruler.pick(real.as_deref().zip(clicked).map(|(b, (part, face))| Place::face(b, part, face)));
    } else if resp.clicked()
        && parts_on
        && !ruling
        && !st.hand.takes()
        // (On nothing, to be done with what was typed: that is all it is for.)
        && !(clicked.is_none() && screwed.is_none() && st.hand.closes())
        && let Some(b) = real.as_deref()
    {
        let to = match clicked {
            _ if let Some(r) = screwed => Place { groups: st.menu.at.groups.clone(), ..Place::bought(r) },
            Some((part, face)) if one => Place::face(b, part, face),
            _ => st.menu.at.clicked(b, clicked),
        };
        // (From a tool's card to the page of what was clicked.)
        if clicked.is_some() {
            opened = aiding;
            st.deck.set_open(ws, true);
        }
        if clicked.is_some() || !aiding {
            st.menu.go(to, now);
        }
    }
    let mut measurement = None;
    let at = if siding { st.ruler.side() } else { st.menu.at.clone() };
    // The whole feature, when none of its faces is picked, or one that is only as large as that.
    let as_whole = at.part.zip(at.face).filter(|_| !aiding).and_then(|(p, f)| Some((p, real.as_ref()?.part(p)?.sized_as(f)?.to_string())));
    let face = at.part.zip(at.face).filter(|_| as_whole.is_none());
    let feature = as_whole.or(at.part.zip(at.feature.clone()).filter(|_| at.face.is_none()));
    if parts_on && (!aiding || siding) && (face.is_some() || feature.is_some()) {
        let key = MeasureKey::new(kind, face, feature.clone(), &rotations, &pose_offsets);
        if st.measure_cache.as_ref().is_none_or(|(k, _)| *k != key) {
            let m = match (face, &feature) {
                (Some(face), _) => measure(picks, real.as_deref(), face, &rotations, &pose_offsets),
                (_, Some((part, f))) => real.as_deref().and_then(|b| measure_feature(picks, b, part, &faces_of(b.part(part)?, f), &rotations, &pose_offsets)).unwrap_or_default(),
                _ => Measurement::default(),
            };
            st.measure_cache = Some((key, m));
        }
        measurement = st.measure_cache.as_ref().map(|c| c.1.clone());
    }
    // Its dimensions fade in on the model with each new measurement, and out with the last.
    // (Not where the part itself is hidden.)
    let drawn = measurement.is_some() && !at.part.is_some_and(|p| hidden.contains(p)) && !st.hand.takes();
    // (The same side of a new build is the same: they stay as it is changed.)
    let named = face.and_then(|(p, f)| real.as_ref()?.part(p)?.faces.get(f as usize)).map(|f| (f.feature.clone(), f.role.clone(), f.instance));
    // (And go with it from the one size to the other.)
    let sized: Named = (at.part, named.clone(), feature.clone());
    let mut seen = measurement.clone();
    if let Some(m) = measurement.as_ref().filter(|_| drawn) {
        if let Some((_, _, was)) = st.sized.take_if(|(what, of, _)| *what == sized && *of != kind) {
            st.sized_from = Some((was, now));
        } else if st.sized.as_ref().is_none_or(|s| s.0 != sized) {
            st.sized_from = None;
        }
        let takes = if st.hand.in_hand() { crate::viewer::morph::SOON } else { crate::viewer::morph::TAKES };
        if let Some((was, since)) = &st.sized_from {
            let k = widgets::cubic_out(((now - since) as f32 / takes).min(1.0));
            if k >= 1.0 {
                st.sized_from = None;
            } else {
                seen = Some(was.toward(m, k));
                ctx.request_repaint();
            }
        }
        st.sized = seen.clone().map(|m| (sized, kind, m));
    } else {
        (st.sized, st.sized_from) = (None, None);
    }
    let dims_at = widgets::appeared(&ctx, ui.scope_id().with(("dims", at.part, &named, &feature)), drawn);
    let dims = widgets::transition(&ctx, ui.scope_id().with("dims"), drawn, 0.18, widgets::cubic_out);
    let marks = if aiding || !drawn { Default::default() } else { st.hand.marks(&ctx, measurement.as_ref(), seen.as_ref(), st.unit) };
    let mut tags = vec![];
    // (Not all the time: for what the pointer is on, and while they are of use.)
    let on_it = hit.is_some_and(|(part, f)| at.part == Some(part) && (at.face == Some(f) || at.face.is_none() && feature.as_ref().is_some_and(|w| real.as_ref().and_then(|b| b.part(part)?.faces.get(f as usize).map(|f| f.feature == w.1)).unwrap_or(false))));
    let seen_k = if aiding { 1.0 } else { st.hand.sizes_seen(&ctx, &at, on_it, now) };
    if seen_k > 0.0 && let (Some(k), Some(m)) = (dims, seen.as_ref().or(st.measure_cache.as_ref().map(|c| &c.1))) {
        let sight = |v: Vec3| pick(picks, &offsets, &rotations, there, |_| false, clip, cam.eye(), (v - cam.eye()).normalize_or(Vec3::Z)).map_or(f32::MAX, |h| h.2);
        let explode_of = |n: &str| explode_now.iter().find(|o| o.0 == n).map_or(Vec3::ZERO, |o| o.1);
        let k = k * seen_k * dims_at.map_or(1.0, |at| widgets::play(&ctx, at, 0.0, 0.2, widgets::ease));
        let turn = widgets::play(&ctx, since, 0.0, 0.18, widgets::ease);
        if turn < 1.0 {
            draw_measure(ui, &t, ws, &cam, m, &explode_of, st.unit, k * (1.0 - turn), was, if was.is_some() { drawn_on.1 } else { 1.0 }, &Default::default(), &sight);
        }
        tags = draw_measure(ui, &t, ws, &cam, m, &explode_of, st.unit, k * turn, is, drawn_on.0, &marks, &sight);
    }

    // Changing it by hand: its sizes, the handles on it, and what the tools do.
    let mut acts = vec![];
    if parts_on && !aiding && !st.deck.locked && !at_work && let Some(doc) = app.docs.get_mut(&project.id) {
        let stage = hand::Stage {
            t: &t,
            ws,
            free,
            foot: ws.bottom() - EDGE - TOOLS,
            now,
            cam: &cam,
            kind,
            real: real.as_deref(),
            picks,
            offsets: &offsets,
            rotations: &rotations,
            shown: &there,
            clip,
            unit: st.unit,
            resp: &resp,
            at: &st.menu.at,
            measured: measurement.as_ref().filter(|_| drawn),
            keys: !typing && !menu_up,
        };
        acts = st.hand.show(ui, &stage, doc, tags);
    }

    // The ruler: where its next point would go, the points it has, and what is between them.
    let place = |n: &str| {
        let of = |l: &[(&'static str, Vec3)]| l.iter().find(|o| o.0 == n).map_or(Vec3::ZERO, |o| o.1);
        (rotations.iter().find(|r| r.0 == n).map_or(glam::Quat::IDENTITY, |r| r.1), of(&pose_offsets), of(&offsets))
    };
    if ruling && !siding {
        let solids = st.ruler.solids(kind, picks);
        let sight = ruler::Sight { picks, cam: &cam, size: ws.size(), offsets: &offsets, rotations: &rotations, clip, shown: &there, solids: &solids };
        st.ruler.aim(kind, real.as_deref(), &sight, resp.hover_pos().filter(|_| !resp.dragged()).map(|p| p - ws.min.to_vec2()));
        if resp.clicked() {
            st.ruler.add(&sight);
        }
    }
    let trail = if rk > 0.0 { st.ruler.trail(real.as_deref(), &place) } else { Default::default() };
    if rk > 0.0 {
        // (What is seen through hides nothing.)
        let solids = st.ruler.solids(kind, picks);
        let stand = solids::Stand { place: &|n| { let (q, _, off) = place(n); (q, off) }, there: &|n| there(n) && !clear.contains(&n), clip };
        let eye = cam.eye();
        let hides = |v: Vec3| solids.hide(&stand, eye, v, 0.1 + eye.distance(v) * 1e-3);
        st.ruler.draw(ui, &t, ws, &cam, &trail, &place, &hides, st.unit, rk, now);
    }

    // The section: what it lays open. (Checks has its own shape of things.)
    let there_now: Vec<(&PickPart, glam::Quat, Vec3)> = picks.iter().filter(|p| there(p.name)).map(|p| { let (q, _, off) = place(p.name); (p, q, off) }).collect();
    if let Some(s) = st.section.filter(|_| st.kit.out == Some(Aid::Section) && !checks_on) {
        let made: Vec<_> = there_now.iter().filter(|p| !p.0.reference).copied().collect();
        st.cutter.work(kind, s, &made);
        st.cutter.draw(ui, &t, ws, &cam, st.unit, now);
    } else if st.kit.come(Aid::Section) <= 0.0 || checks_on {
        st.cutter.none();
    }
    // What is pointed at is turned to.
    let mut sight: Option<(u64, peek::Sight)> = {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        let named = |of: &dyn Fn(&BuildHasherDefault<DefaultHasher>) -> u64| of(&BuildHasherDefault::default());
        match st.kit.out {
            Some(Aid::Ruler) if !siding => st.ruler.cards.at(now).0.and_then(|w| Some((named(&|h| h.hash_one((0, w))), trail.sight(w)?))),
            Some(Aid::Section) => st.cutter.cards.at(now).0.and_then(|_| Some((1, st.cutter.sight()?))),
            Some(Aid::Ruler) if drawn => is.zip(measurement.as_ref()).and_then(|(w, m)| {
                let off = |n: &str| target_offsets.iter().find(|o| o.0 == n).map_or(Vec3::ZERO, |o| o.1) - pose_offsets.iter().find(|o| o.0 == n).map_or(Vec3::ZERO, |o| o.1);
                Some((named(&|h| h.hash_one((2, w, &at.part, &feature, face))), m.sight(w, &off)?))
            }),
            _ => None,
        }
    };

    if opened {
        st.to_page();
    }

    // Where its parts go in Motion, and where they run into each other.
    if weight > 0.0 && let Some(b) = &real {
        let k = widgets::tween(&ctx, ui.scope_id().with("paths"), if st.no_paths { 0.0 } else { 1.0 }, 0.2, widgets::ease);
        let on = |v: Vec3| cam.project(v, ws.size()).map(|q| q + ws.min.to_vec2()).filter(|_| clip.is_none_or(|(n, d)| n.dot(v) <= d));
        let mut p = ui.painter().with_clip_rect(ws.intersect(ui.clip_rect()));
        p.multiply_opacity(weight);
        let solid = |p: &crate::real::Part| !p.reference && !clear.contains(&p.name);
        crate::assembly::draw(&p, &t, &on, b, &st.assembly, (cam.eye(), clip, &solid), k);
    }

    // ------------------------------------------------ cursor
    // `viewer.js`: OrbitControls' `cursorStyle = "grab"` shows grab over the view
    // and grabbing while it orbits or pans. A part shows the pointer: it opens. The cards
    // and tools drawn over the view below set their own cursors after this one.
    if resp.dragged() || resp.is_pointer_button_down_on() {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    } else if checks_on {
    } else if resp.hovered() && parts_on && st.hand.takes() {
        // (The tool has said which.)
    } else if resp.hovered() && ruling && !siding && st.ruler.aims() {
        ctx.set_cursor_icon(CursorIcon::Crosshair);
    } else if resp.hovered() && (hit.is_some() || line.is_some()) {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    } else if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::Grab);
    }

    // ------------------------------------------------ over it
    let st = &mut app.editor.model;
    let shoot = (!app.editor.tour).then_some(!at_work);
    let doc = app.docs.get(&project.id).filter(|_| !app.editor.tour && !aiding && !checks_on);
    let hands = doc.map(|d| Hands {
        offers: if parts_on && !at_work && !st.deck.locked { st.hand.offers(kind, real.as_deref(), &d.text, &st.menu.at) } else { Default::default() },
        undo: d.can_undo().map(String::from).filter(|_| !at_work),
        redo: d.can_redo().map(String::from).filter(|_| !at_work),
    });
    let o = Over {
        t: &t,
        ws,
        now,
        mounted,
        gone: swapped,
        shift,
        project: &project,
        real: real.as_deref(),
        rows: &rows,
        groups: &groups,
        bought: &bought_rows,
        status: doc_status.as_ref(),
        built,
        can_explode,
        shoot,
        bare,
        mode,
        slot,
        free,
        framer: &framer,
        lit: over.as_ref(),
        lit_line: st.hovered_line,
        hands,
    };
    let leaving = st.deck.leaving().filter(|_| has_parts);
    if let Some(base) = base.filter(|_| built) {
        let mut cam = cam;
        let mut glide = st.glide.remove(&project.id);
        let mut fits = std::mem::take(st.fits.entry(project.id).or_default());
        let (press_mesh, press_fit) = std::mem::take(&mut st.press);
        let mut stage = crate::simulation::Stage {
            slot,
            free,
            settled,
            foot: ws.bottom() - under,
            base,
            cam: &mut cam,
            fits: &mut fits,
            glide: &mut glide,
            live: checks_on,
            fresh,
            k: checks_k,
            apart: ek.max(weight),
            shift,
            aside: aiding,
            gone: swapped,
            look: None,
            low,
            legend: st.legend,
            cut: None,
            mesh: st.mesh,
            solving: false,
            press_mesh: press_mesh && checks_on,
            press_fit: press_fit && checks_on,
        };
        crate::simulation::show(app, ui, ws, &mut stage, &mut |app, ui| {
            let y = over_view(app, ui, &o);
            if !checks_on && has_parts {
                card(app, ui, &o, mode);
            }
            y
        });
        let (legend, takes, cut, mesh, solving) = (stage.legend, stage.takes(), stage.cut, stage.mesh, stage.solving && checks_on);
        if let Some((way, lo, hi)) = stage.look.filter(|_| !aiding) {
            let mut n = Vec3::ZERO;
            n[way] = 1.0;
            sight = Some((3 + way as u64, peek::Sight::span(lo, hi, peek::From::Across(n))));
        }
        let st = &mut app.editor.model;
        // (The tools say so from the next frame on.)
        if solving != st.solving.is_some() {
            st.solving = solving.then_some(now);
            ctx.request_repaint();
        }
        if checks_on {
            (st.legend, st.low, st.cut, st.mesh) = (legend, takes, cut, mesh);
            if let Some(v) = st.views.get_mut(&project.id) {
                v.cam = cam;
            }
        }
        st.fits.entry(project.id).or_default().splice(0..0, fits);
        // (The tools drawn meanwhile may have turned the view as well.)
        if let Some(g) = glide {
            st.glide.entry(project.id).or_insert(g);
        }
    } else {
        over_view(app, ui, &o);
        if has_parts {
            card(app, ui, &o, mode);
        }
    }
    // (What goes is drawn over the card of what comes.)
    if let Some(gone) = leaving.filter(|m| *m != Mode::Checks) {
        card(app, ui, &o, gone);
    }
    if (built || has_parts) && !o.gone {
        let (mut cui, tf) = o.layer(ui, "deck-top", 0.24);
        let tf = o.aside(ui, &mut cui, tf);
        if aiding {
            inert(&mut cui);
        }
        let deck = &mut app.editor.model.deck;
        let covered = if parts_on { app.editor.model.menu.searching * slot.open } else { 0.0 };
        cui.with_visual_transform(tf, |ui| deck.top(ui, &t, ws, &slot, moves, !has_parts && !checks_on, covered));
    }
    if turned > 0.0 && has_parts {
        let (mut cui, tf) = o.layer(ui, "tool-card", 0.24);
        let st = &mut app.editor.model;
        let side = measurement.as_ref().filter(|_| siding).map(|m| (m, menu::title(real.as_deref(), &at)));
        let (mut out, mut menu) = (false, None);
        cui.with_visual_transform(tf, |ui| {
            let (r, clip) = tools::ground(ui, &t, &st.kit, &slot, st.deck.shown);
            for a in Aid::ALL {
                let come = st.kit.come(a);
                if come <= 0.0 {
                    continue;
                }
                let v = tools::Shown { t: &t, unit: st.unit, live: st.kit.out == Some(a), come, r, clip, most: slot.most(), home: None };
                let did = match a {
                    Aid::Explode => st.apart.card(ui, &v),
                    Aid::Section => {
                        // (Put away, it goes as it was.)
                        let mut s = st.section.or(st.cutter.last).unwrap_or_default();
                        let did = st.cutter.card(ui, &v, &mut s, span);
                        if v.live {
                            st.section = Some(s);
                        }
                        did
                    }
                    Aid::Ruler => st.ruler.card(ui, &v, &trail, side.clone()),
                };
                if v.live {
                    (out, menu) = (did.out, did.units);
                    if st.kit.wants[a as usize] != did.tall {
                        st.kit.wants[a as usize] = did.tall;
                        ctx.request_repaint();
                    }
                }
            }
        });
        if out {
            st.put_away();
            ctx.request_repaint();
        }
        if let Some(pos) = menu {
            units(app, &ctx, pos);
        }
    }
    // The view goes to what is pointed at, and back.
    if !acts.is_empty() {
        by_hand(app, &ctx, &project, acts, (ws.size(), room_to), now);
    }
    let st = &mut app.editor.model;
    let cam = st.views.get(&project.id).map_or(cam, |v| v.cam);
    st.solids.ready(kind);
    let glide = st.glide.get(&project.id).copied();
    let key = sight.as_ref().map(|s| s.0);
    let solids = &mut st.solids;
    let to = st.peek.step(&ctx, now, key, &cam, glide, |cam, home| {
        let s = &sight.as_ref()?.1;
        let picks = st.pick_cache.get(&kind)?;
        let parts: Vec<(&PickPart, glam::Quat, Vec3)> = picks.iter().filter(|p| !clear.contains(&p.name) && rows.iter().any(|r| r.name == p.name && !r.reference && shown(r))).map(|p| {
            let off = target_offsets.iter().find(|o| o.0 == p.name).map_or(Vec3::ZERO, |o| o.1);
            (p, rotations.iter().find(|o| o.0 == p.name).map_or(glam::Quat::IDENTITY, |o| o.1), off)
        }).collect();
        let dir = s.best(cam.dir(), home.dist, |at, eye| solids.cover(&parts, clip, at, eye));
        let side = Camera::from_dir(dir);
        let side = Camera { yaw: side.yaw, pitch: side.pitch, ..*home };
        Some(Fit::new(s.pts.clone(), &side, ws.size(), room_to, 0.15, peek::nearest(home)).cam)
    });
    if let Some(g) = to {
        st.glide.insert(project.id, g);
    }
    let st = &mut app.editor.model;
    if deck::narrow(ws) && checks_on && st.deck.is_open(ws) && !typing && !menu_up && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        st.deck.set_open(ws, false);
    }
    if let Some(i) = app.take_pick("length-unit") {
        app.editor.model.unit = i;
    }
    if let Some(i) = app.take_pick("made-from") {
        let st = &mut app.editor.model;
        if let Some((f, at)) = st.menu.of.take() {
            match i {
                0 => st.hand.todo = Some(hand::Todo::Adjust(f)),
                1 => st.menu.renaming = Some((f.clone(), pretty(&f), true)),
                2 => st.hand.todo = Some(hand::Todo::Copy(f)),
                3 if flips(app.docs.get(&project.id), st.menu.at.part, &f).is_some() => st.hand.todo = Some(hand::Todo::Flip(f)),
                _ => st.hand.todo = Some(hand::Todo::Delete(f, Some(at))),
            }
        }
        ctx.request_repaint();
    }
    if let Some(i) = app.take_pick("part-made") {
        let st = &mut app.editor.model;
        st.hand.todo = st.menu.made.take().and_then(|c| c.says(i)).map(hand::Todo::Say);
        ctx.request_repaint();
    }
    if let Some(i) = app.take_pick("hand") {
        app.editor.model.hand.picked = Some(i);
        ctx.request_repaint();
    }
}

/// Do what was asked for on the model.
fn by_hand(app: &mut App, ctx: &egui::Context, project: &data::Project, acts: Vec<hand::Act>, (size, room): (egui::Vec2, Rect), now: f64) {
    ctx.request_repaint();
    for a in acts {
        let st = &mut app.editor.model;
        let cam = st.views.get(&project.id).map_or(Camera::iso(), |v| v.cam);
        match a {
            hand::Act::Go(to) => st.menu.go(to, now),
            // (Only where it has grown out of it: else it stays as one has it.)
            hand::Act::Whole => {
                let Some(b) = crate::real::get(project.model).filter(|_| st.layout == 0 && !st.glide.contains_key(&project.id)) else { continue };
                // (By what there is of it: the corners of its box may be out of view with all of it in.)
                let ends = |p: &crate::real::Part| -> Vec<Vec3> { if p.edges.is_empty() { fit::corners(p.lo, p.hi).to_vec() } else { p.edges.iter().flatten().copied().collect() } };
                let points: Vec<Vec3> = b.parts.iter().filter(|p| st.alone.is_empty() || st.alone.contains(&p.name)).flat_map(ends).collect();
                // (Zoomed in on some of it, one sees less than all from the first.)
                let out = |p: &Vec3| cam.project(*p, size).is_none_or(|q| !room.expand(6.0).contains(q));
                let n = points.iter().filter(|p| out(p)).count();
                if n > 0 && n * 2 <= points.len() {
                    let to = fit::add(st.fits.entry(project.id).or_default(), Fit::new(points, &cam, size, room, 0.04, 5.0));
                    st.glide.insert(project.id, (cam, to, now));
                }
            }
            hand::Act::Menu(items, pos) => app.open_menu_over(ctx, "hand", items, pos),
        }
    }
}

/// What is over the view is drawn from.
struct Over<'a> {
    t: &'a Theme,
    ws: Rect,
    now: f64,
    /// When the editor came up: the tools rise with it.
    mounted: f64,
    /// The page's card has gone, for a tool's.
    gone: bool,
    /// How far what is on it has gone aside, for what is on a tool's.
    shift: f32,
    project: &'a crate::data::Project,
    real: Option<&'a crate::real::Build>,
    rows: &'a [PartRow],
    groups: &'a [GroupRow],
    bought: &'a [(crate::hardware::Row, crate::hardware::Picture)],
    status: Option<&'a DocStatus>,
    built: bool,
    can_explode: bool,
    /// There are no tools.
    bare: bool,
    /// Whether a screenshot can be taken: not in the tour, and not (`false`) while Ploceus works.
    shoot: Option<bool>,
    mode: Mode,
    slot: Slot,
    free: Rect,
    framer: &'a Framer<'a>,
    lit: Option<&'a Target>,
    lit_line: Option<usize>,
    /// What can be done to the design by hand.
    hands: Option<Hands>,
}

/// What can be done by hand: which tools fit what is selected, and what Undo and Redo would bring
/// back.
struct Hands {
    offers: hand::Offers,
    undo: Option<String>,
    redo: Option<String>,
}

impl Over<'_> {
    /// A layer over the view that rises as the editor mounts.
    fn layer(&self, ui: &mut Ui, salt: &str, dur: f32) -> (Ui, egui::emath::TSTransform) {
        let k = widgets::play(ui.ctx(), self.mounted, 0.0, dur, widgets::ease);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(self.ws).id_salt(salt));
        c.multiply_opacity(k);
        (c, egui::emath::TSTransform::from_translation(vec2(0.0, 8.0 * (1.0 - k))))
    }

    /// A layer of the page's card, as far aside as what is on it goes.
    fn aside(&self, ui: &Ui, c: &mut Ui, tf: egui::emath::TSTransform) -> egui::emath::TSTransform {
        let to = tf.translation + vec2(self.shift, 0.0);
        if self.shift != 0.0 {
            c.set_clip_rect(self.ws.intersect(ui.clip_rect()).translate(-to));
        }
        egui::emath::TSTransform::from_translation(to)
    }
}

/// The view cube, the tools and the notes: the same on Parts, Motion and Checks.
/// Where the next line at the top of the view goes comes back.
fn over_view(app: &mut App, ui: &mut Ui, o: &Over) -> f32 {
    let (t, ws) = (o.t, o.ws);
    let slim = deck::narrow(ws);
    let mut y = ws.top() + EDGE;
    let has_parts = !o.rows.is_empty();
    let id = o.project.id;
    let (mut hui, tf) = o.layer(ui, "canvas-pill", 0.5);
    let in_place = hui.with_visual_transform(tf, |ui| canvas_pill(ui, o, has_parts)).inner;
    // (In a narrow view the folded card is there.)
    if slim && o.built {
        y += widgets::SWITCH + GAP;
    }
    if has_parts {
        let (mut cui, tf) = o.layer(ui, "deck-cube", 0.4);
        // Under the folded card where that reaches it.
        let drop = if slim && o.slot.card(0.0).right() + GAP > ws.right() - EDGE - CUBE { widgets::SWITCH + GAP } else { 0.0 };
        let st = &mut app.editor.model;
        let turned = cui.with_visual_transform(tf, |ui| view_cube(ui, t, ws.with_min_y(ws.top() + drop), st.views.get_mut(&id).unwrap())).inner;
        match turned {
            Cube::Turn(dir) => {
                let from = st.views[&id].cam;
                // (Checks stays on what it shows; the others show all of the design.)
                let to = if o.mode == Mode::Checks {
                    let side = Camera::from_dir(dir);
                    Camera { yaw: side.yaw, pitch: side.pitch, ..from }
                } else {
                    fit::add(st.fits.entry(id).or_default(), o.framer.all(&Camera::from_dir(dir)))
                };
                st.glide.insert(id, (from, to, o.now));
                ui.ctx().request_repaint();
            }
            Cube::Dragged => {
                st.glide.remove(&id);
            }
            Cube::Idle => {}
        }
        let (mut bui, tf) = o.layer(ui, "toolbar", 0.4);
        bui.multiply_opacity(1.0 - in_place);
        if !o.bare {
            bui.with_visual_transform(tf, |ui| toolbar(ui, o, st));
        }
    }
    // What changed on disk, beside the card and the cube.
    if o.status.is_some_and(|d| d.conflict) {
        let mut cui = widgets::child(ui, ws, "cards");
        let left = if slim { 0.0 } else { (o.free.left() - ws.left()).max(0.0) };
        let place = match between(ws, left, if has_parts && !slim { EDGE + CUBE } else { 0.0 }, 396.0).or_else(|| {
            // (Under it where there is no room beside.)
            y += if has_parts && !slim { CUBE } else { 0.0 };
            between(ws, left, 0.0, 396.0)
        }) {
            Some(x) => Rect::from_center_size(pos2(x, ws.center().y), vec2(396.0 + 28.0, ws.height())),
            None if ws.width() - left > 300.0 => ws.with_min_x(ws.left() + left),
            None => ws,
        };
        let (h, code) = conflict_card(&mut cui, t, place, y);
        y += h + 8.0;
        if code {
            app.editor.explorer.show_own();
            app.editor.tab = "files";
        }
    }
    y
}

/// It takes no pointer, and looks as it did.
pub(crate) fn inert(ui: &mut Ui) {
    let was = ui.opacity();
    ui.disable();
    ui.set_opacity(was);
}

/// The card on Parts or on Motion (Checks draws its own).
fn card(app: &mut App, ui: &mut Ui, o: &Over, mode: Mode) {
    let live = mode == o.mode && app.editor.model.kit.out.is_none();
    if o.gone {
        return;
    }
    let (mut cui, tf) = o.layer(ui, "deck-card", 0.24);
    let tf = o.aside(ui, &mut cui, tf);
    let (mut on, mut asks) = (None, vec![]);
    match mode {
        Mode::Parts => {
            let none = HashSet::new();
            let chat = &app.editor.chat;
            let attach = (o.shoot.is_some() && !app.editor.model.deck.locked).then(|| {
                let can = if !crate::chat::part::can(o.project.model) {
                    Err("Attach it once the design is built")
                } else if chat.at_work(o.project.id) {
                    Err("Attach it after this turn")
                } else {
                    Ok(())
                };
                (can, o.rows.iter().map(|r| r.name).filter(|n| chat.holds_part(o.project.id, n)).collect())
            });
            let st = &mut app.editor.model;
            let shown = menu::Shown {
                chat: attach,
                t: o.t,
                project: o.project,
                rows: o.rows,
                groups: o.groups,
                hardware: o.bought,
                build: o.real,
                previews: &st.previews,
                hidden: st.hidden.get(&o.project.id).unwrap_or(&none),
                lit: o.lit,
                lit_line: o.lit_line,
                edits: o.hands.as_ref().is_some_and(|h| h.offers.any),
                paint: st.menu.at.part.and_then(|p| st.hand.painting(p)),
                sizes: st.menu.at.part.zip(o.real).map_or([None; 3], |(p, b)| st.hand.card_sizes(b, p)),
                full: st.hand.filling(),
                unit: st.unit,
            };
            if !live {
                inert(&mut cui);
            }
            (on, asks) = cui.with_visual_transform(tf, |ui| menu::show(ui, &shown, &o.slot, &mut st.deck, &mut st.menu)).inner;
        }
        Mode::Motion => {
            if !live {
                inert(&mut cui);
            }
            // A part pointed at lights up, as in the parts menu.
            on = cui.with_visual_transform(tf, |ui| crate::assembly::show(app, ui, &o.slot)).inner.map(Target::part);
        }
        Mode::Checks => {}
    }
    if !live {
        return;
    }
    let st = &mut app.editor.model;
    if on != st.listed {
        st.listed = on;
        ui.ctx().request_repaint();
    }
    let (design, real) = (o.project.id, o.real);
    for a in asks {
        ui.ctx().request_repaint();
        if matches!(a, Ask::Open) {
            app.editor.model.deck.set_open(o.ws, true);
            continue;
        }
        asked(app, ui.ctx(), (design, real), a, o.now);
    }
}

/// Do what the parts menu has to do, or the chat's card of a part, on the page that is open.
fn asked(app: &mut App, ctx: &egui::Context, (design, real): (u32, Option<&crate::real::Build>), a: Ask, now: f64) {
    ctx.request_repaint();
    let st = &mut app.editor.model;
    let part = st.menu.at.part;
    match a {
        Ask::Go(to) => {
            // (Opening a hidden part from the list shows it, and so does a group that is all hidden.)
            let hidden = st.hidden.entry(design).or_default();
            if st.menu.at.depth() == 0
                && let Some(p) = to.part
            {
                hidden.remove(p);
            } else if let (Some(key), Some(b)) = (to.item, real) {
                crate::hardware::bought(b).iter().filter(|r| r.key == key).flat_map(menu::things).for_each(|p| _ = hidden.remove(p));
            } else if to.part.is_none()
                && st.menu.at.part.is_none()
                && to.groups.len() > st.menu.at.groups.len()
                && let Some(g) = st.groups.as_ref().and_then(|g| g.1.iter().find(|x| Some(x.name) == to.here()))
                && g.parts.iter().all(|p| hidden.contains(p))
            {
                g.parts.iter().for_each(|p| _ = hidden.remove(p));
            }
            st.menu.go(to, now);
        }
        Ask::Eye(parts) => {
            let hidden = st.hidden.entry(design).or_default();
            if parts.iter().all(|p| hidden.contains(p)) {
                parts.iter().for_each(|p| _ = hidden.remove(p));
            } else {
                hidden.extend(parts);
            }
        }
        Ask::Row(feature, pos) => {
            let mut items = vec![MenuItem::new(icons::RULER, "Change numbers"), MenuItem::new(icons::PENCIL, "Rename"), MenuItem::new(icons::COPY, "Copy")];
            if let Some(cuts) = flips(app.docs.get(&design), part, &feature) {
                items.push(if cuts { MenuItem::new(icons::BOX, "Make it solid") } else { MenuItem::new(icons::SCISSORS, "Cut it out") });
            }
            items.extend([MenuItem::Sep, MenuItem::new(icons::TRASH2, "Delete").danger()]);
            st.menu.of = Some((feature, pos));
            app.open_custom_menu(ctx, "made-from", items, pos, false);
        }
        Ask::Made(of, pos) => {
            if let (Some(b), Some(d)) = (real, app.docs.get(&design))
                && let Some(p) = part.and_then(|p| b.part(p))
            {
                let c = hand::made::choices(of, b, p, &d.text);
                let items = c.items.clone();
                st.menu.made = Some(c);
                app.open_custom_menu(ctx, "part-made", items, pos, false);
            }
        }
        Ask::Paint(at) => {
            if let (Some(b), Some(d)) = (real, app.docs.get_mut(&design))
                && let Some(p) = part.and_then(|p| b.part(p))
            {
                st.hand.paints(d, p, at, now);
            }
        }
        Ask::Size(axis, how) => {
            if let Some(p) = part {
                st.hand.sized_on_card(p, axis, how);
            }
        }
        Ask::Full(x) => {
            if let (Some(b), Some(d)) = (real, app.docs.get_mut(&design)) {
                st.hand.fills(d, b, x, now);
            }
        }
        Ask::Rename(feature, to) => st.hand.todo = Some(hand::Todo::Rename(feature, to)),
        Ask::Attach(part) => app.editor.chat.toggle_part(design, part, now),
        // (The card's own to do.)
        Ask::Open => {}
    }
}

/// Whether a feature is cut out, where it could be added as well (and the other way round).
fn flips(doc: Option<&crate::real::Doc>, part: Option<&str>, feature: &str) -> Option<bool> {
    hand::write::flips(&doc?.text, part?, feature)
}

/// The menu of the units lengths can be in, at `pos`.
fn units(app: &mut App, ctx: &egui::Context, pos: Pos2) {
    let unit = app.editor.model.unit;
    let items = UNITS.iter().enumerate().map(|(i, u)| MenuItem::plain(format!("{} ({})", u.1, u.0)).checked(i == unit)).collect();
    app.open_custom_menu(ctx, "length-unit", items, pos, false);
}

/// How far apart the exploded view pulls the parts, as a share of the
/// assembly's diagonal.
const EXPLODE: f32 = 0.27;
/// How much further the first and last go when all of them are in one line.
const LINED: f32 = 1.8;

/// The exploded view, `k` of the way there (0 assembled, 1 exploded): each part of it moves out
/// from the middle of the assembly, along the line from the middle to its own centre; or along X, Y
/// or Z, one after another as they are along that. `ways` is how much of each of the four.
/// References stay where they are.
fn explode_offsets(rows: &[PartRow], k: f32, ways: [f32; 4]) -> Vec<(&'static str, Vec3)> {
    let printed: Vec<&PartRow> = rows.iter().filter(|r| !r.reference).collect();
    if printed.len() < 2 || k <= 0.0 {
        return vec![];
    }
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for r in &printed {
        lo = lo.min(r.lo);
        hi = hi.max(r.hi);
    }
    let center = (lo + hi) / 2.0;
    let diag = (hi - lo).length();
    // Where each stands along X, Y or Z, of all the places there are: -1 to 1.
    let lined = |axis: usize| -> Vec<f32> {
        let at = |r: &PartRow| (r.lo[axis] + r.hi[axis]) / 2.0;
        let mut all: Vec<f32> = printed.iter().map(|r| at(r)).collect();
        all.sort_by(f32::total_cmp);
        // (Side by side they stay so.)
        all.dedup_by(|a, b| *a - *b < 0.01 * diag);
        let last = (all.len() - 1).max(1) as f32;
        let one = all.len() == 1;
        printed.iter().map(|r| if one { 0.0 } else { (all.partition_point(|v| *v <= at(r) + 1e-3).max(1) - 1) as f32 / last * 2.0 - 1.0 }).collect()
    };
    let along: [Vec<f32>; 3] = std::array::from_fn(|i| if ways[i + 1] > 0.0 { lined(i) } else { vec![0.0; printed.len()] });
    printed
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let c = (r.lo + r.hi) / 2.0;
            let d = c - center;
            // A part sitting in the middle goes up out of the others.
            let d = if d.length() < 1.0 { Vec3::Z } else { d.normalize() };
            let d = d * ways[0] + vec3(along[0][i] * ways[1], along[1][i] * ways[2], along[2][i] * ways[3]) * LINED;
            (r.name, d * k * diag * EXPLODE)
        })
        .collect()
}

fn content_box(rows: &[PartRow], offsets: &[(&'static str, Vec3)], include: impl Fn(&PartRow) -> bool) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for r in rows.iter().filter(|r| include(r)) {
        let off = offsets.iter().find(|o| o.0 == r.name).map(|o| o.1).unwrap_or(Vec3::ZERO);
        lo = lo.min(r.lo + off);
        hi = hi.max(r.hi + off);
    }
    if lo.x > hi.x {
        return (vec3(-110.0, -110.0, 0.0), vec3(110.0, 110.0, 250.0));
    }
    (lo, hi)
}

/// The faces to light for `what`; none for a whole part.
fn lit_faces(build: Option<&crate::real::Build>, what: &Target) -> Option<Vec<u32>> {
    match (what.face, &what.feature) {
        (Some(f), _) => Some(vec![f]),
        (None, Some(f)) => Some(faces_of(build?.part(what.part)?, f)),
        (None, None) => None,
    }
}

/// How long a measurement takes to be drawn on.
const DRAWN: f32 = 0.6;
/// Past everything.
const FAR: f32 = 1e9;

/// How far the lit faces reach along `way`, from and to.
fn reach(picks: &[PickPart], lit: &[(Target, f32)], build: Option<&crate::real::Build>, offsets: &[(&'static str, Vec3)], rotations: &[(&'static str, glam::Quat)], way: Vec3) -> Option<(f32, f32)> {
    let mut to: Option<(f32, f32)> = None;
    for (what, _) in lit {
        let (Some(p), Some(faces)) = (picks.iter().find(|p| p.name == what.part), lit_faces(build, what)) else { continue };
        let rot = rotations.iter().find(|r| r.0 == p.name).map_or(glam::Quat::IDENTITY, |r| r.1);
        let off = offsets.iter().find(|o| o.0 == p.name).map_or(0.0, |o| o.1.dot(way));
        let along = rot.inverse() * way;
        for v in p.tris.iter().zip(&p.face).filter(|(_, f)| faces.contains(f)).flat_map(|(t, _)| t) {
            let d = v.dot(along) + off;
            to = Some(to.map_or((d, d), |(lo, hi)| (lo.min(d), hi.max(d))));
        }
    }
    to
}

/// A part's triangles for picking and measuring, each mapped to its B-rep face.
pub(crate) struct PickPart {
    pub name: &'static str,
    pub reference: bool,
    pub tris: Vec<[Vec3; 3]>,
    pub face: Vec<u32>,
    /// The walls inside it, where it is foam or lattice.
    pub core: Vec<[Vec3; 3]>,
}

fn pick_parts(kind: ModelKind) -> Vec<PickPart> {
    let Some(b) = crate::real::get(kind) else { return vec![] };
    b.parts.iter().map(|p| PickPart { name: p.name, reference: p.reference, tris: p.tris.clone(), face: p.tri_face.clone(), core: p.core.tris.clone() }).collect()
}

/// A file's build state, for the status card over the view.
struct DocStatus {
    building: Option<f64>,
    conflict: bool,
}

/// Closest hit of a ray with the shown parts' triangles (section-clipped): the part, the face and
/// how far off. Those `behind` are only hit where no other is.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pick(parts: &[PickPart], offsets: &[(&'static str, Vec3)], rotations: &[(&'static str, glam::Quat)], shown: impl Fn(&str) -> bool, behind: impl Fn(&str) -> bool, clip: Option<(Vec3, f32)>, o: Vec3, d: Vec3) -> Option<(&'static str, u32, f32)> {
    let mut best: Option<((bool, bool, f32), (&'static str, u32))> = None;
    for pp in parts.iter().filter(|p| shown(p.name)) {
        let name = &pp.name;
        let off = offsets.iter().find(|x| x.0 == *name).map(|x| x.1).unwrap_or(Vec3::ZERO);
        let rot = rotations.iter().find(|x| x.0 == *name).map(|x| x.1).unwrap_or(glam::Quat::IDENTITY);
        for (ti, tri) in pp.tris.iter().enumerate() {
            let (a, b, c) = (rot * tri[0] + off, rot * tri[1] + off, rot * tri[2] + off);
            let e1 = b - a;
            let e2 = c - a;
            let p = d.cross(e2);
            let det = e1.dot(p);
            if det.abs() < 1e-9 {
                continue;
            }
            let inv = 1.0 / det;
            let s = o - a;
            let u = s.dot(p) * inv;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = s.cross(e1);
            let v = d.dot(q) * inv;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let dist = e2.dot(q) * inv;
            // Reference parts are see-through: a click goes through them to the
            // printed parts, and picks a reference only where nothing else is.
            let rank = (behind(name), pp.reference, dist);
            if dist <= 0.0 || best.as_ref().is_some_and(|b| b.0 <= rank) {
                continue;
            }
            let hit = o + d * dist;
            if let Some((n, k)) = clip {
                if hit.dot(n) > k {
                    continue;
                }
            }
            best = Some((rank, (pp.name, pp.face[ti])));
        }
    }
    best.map(|((.., dist), (part, face))| (part, face, dist))
}

// ---------------------------------------------------------------- toolbar

/// The middle of something `w` wide in the view: the view's own middle, or as near to it as clears
/// what takes `left` and `right` of its sides. None if it does not fit between them.
fn between(ws: Rect, left: f32, right: f32, w: f32) -> Option<f32> {
    const GAP: f32 = 6.0;
    let (lo, hi) = (ws.left() + left + GAP + w / 2.0, ws.right() - right - GAP - w / 2.0);
    (lo <= hi).then(|| ws.center().x.clamp(lo, hi))
}

/// A tool of the view: its icon, whether it is on, what it does, whether there is anything for it to do, and how much of it shows.
struct Tool<'a> {
    icon: &'static str,
    on: bool,
    off: bool,
    tip: &'a str,
    k: f32,
    /// What it is called, on it.
    word: &'static str,
}

/// How large a tool is, and from one to the next.
const TOOL: f32 = 36.0;
const STEP: f32 = TOOL + 4.0;
/// The room of the line before the last two.
const RULE: f32 = 13.0;

/// One pill at the foot of the view: the ruler, and after a line a screenshot for the chat and all
/// of it in view, always in the same place. What is only on one page comes at their left: the
/// exploded view and the section on Parts, the paths on Motion and the mesh on Checks. Left of
/// those are the tools that change what is selected, and undo and redo once there is what to undo.
fn toolbar(ui: &mut Ui, o: &Over, st: &mut ModelState) {
    let t = o.t;
    let ctx = ui.ctx().clone();
    let show = |salt: &str, on: bool| widgets::tween(&ctx, egui::Id::NULL.with(("deck-tool", salt)), if on { 1.0 } else { 0.0 }, 0.3, widgets::ease);
    let (parts, checks) = (o.mode == Mode::Parts, o.mode == Mode::Checks);
    let out = |a: Aid| st.kit.out == Some(a);
    // (Where the card is not to change, they do what they do by themselves.)
    let bare = st.deck.locked;
    let (cut, apart) = (st.section.is_some(), parts && st.layout == 1);
    let one = Tool { icon: "", on: false, off: false, tip: "", k: 1.0, word: "" };
    // What changes it: only what fits what is selected.
    let (undo, redo) = o.hands.as_ref().map_or((None, None), |h| (h.undo.as_ref(), h.redo.as_ref()));
    let offers = o.hands.as_ref().map_or(Default::default(), |h| h.offers);
    let own = o.hands.is_some() && !bare;
    let steps = show("steps", own && (undo.is_some() || redo.is_some()));
    let (undo_tip, redo_tip) = (
        undo.map_or("Nothing to undo".into(), |u| format!("Undo: {} ({})", u, crate::chrome::keys("Z"))),
        redo.map_or("Nothing to redo".into(), |r| format!("Redo: {} ({})", r, if crate::chrome::is_mac() { "⇧⌘Z" } else { "Ctrl+Shift+Z" })),
    );
    let tools = [
        Tool { icon: icons::UNDO2, off: undo.is_none(), tip: &undo_tip, k: steps, ..one },
        Tool { icon: icons::REDO2, off: redo.is_none(), tip: &redo_tip, k: steps, ..one },
        Tool { icon: icons::MAGNET, tip: "Step: how far dragging and the arrow keys go at a time", k: show("step", own && (offers.part || st.hand.numbers())), word: hand::step::now(st.unit).1, ..one },
        Tool { icon: icons::GRID3_X3, on: checks && st.mesh, tip: if st.mesh { "Hide mesh" } else { "Show mesh" }, k: show("mesh", checks), ..one },
        Tool { icon: icons::PATH, on: !st.no_paths, tip: if st.no_paths { "Show paths" } else { "Hide paths" }, k: show("paths", o.mode == Mode::Motion && crate::assembly::moves(o.project.model)), ..one },
        Tool { icon: icons::EXPLODED, on: out(Aid::Explode) || bare && apart, off: !o.can_explode, tip: if !o.can_explode { "There is only one part" } else if out(Aid::Explode) || bare && apart { "Put back together" } else { "Explode" }, k: show("explode", parts), ..one },
        Tool { icon: icons::SECTION, on: out(Aid::Section) || bare && cut, tip: if out(Aid::Section) || bare && cut { "Remove section" } else { "Section" }, k: show("section", parts), ..one },
        Tool { icon: icons::RULER, on: out(Aid::Ruler), tip: if out(Aid::Ruler) { "Put the ruler away" } else { "Measure" }, k: show("ruler", !bare), ..one },
        Tool { icon: icons::SCREENSHOT, off: o.shoot == Some(false), tip: if o.shoot == Some(false) { "Take a screenshot after this turn" } else { "Screenshot for the chat" }, k: show("shoot", o.shoot.is_some()), ..one },
        Tool { icon: icons::FIT, tip: "Fit in view", ..one },
    ];
    // (The first three are to change it; the four after them are of a page: one of the first two, or
    // both of the others, on Parts.)
    const HANDS: usize = 3;
    const OWN: usize = HANDS + 4;
    let after = tools.len() - 2;
    // A line goes before each of these, as far as what is left of it is there.
    let edits = tools[2..HANDS].iter().map(|x| x.k).fold(0.0, f32::max);
    let rules = [(2, steps), (HANDS, edits), (after, 1.0)];
    let words: [f32; HANDS] = std::array::from_fn(|i| if tools[i].word.is_empty() { 0.0 } else { widgets::text_width(ui, tools[i].word, sans(13.0, 560)) + 6.0 });
    let hands = |say: f32| tools[..HANDS].iter().zip(words).map(|(x, w)| (STEP + w * say) * x.k).sum::<f32>() + rules[..2].iter().map(|r| RULE * r.1).sum::<f32>();
    let rest = 4.0 + RULE + tools[HANDS..].iter().map(|x| STEP * x.k).sum::<f32>();
    // (They go without their names where there is not the room for those.)
    let room = o.ws.right() - EDGE - o.free.left().max(o.ws.left() + EDGE);
    let say = widgets::tween(&ctx, egui::Id::NULL.with("deck-tool-words"), if rest + hands(1.0) <= room { 1.0 } else { 0.0 }, 0.3, widgets::ease);
    let more = hands(say);
    let w = rest + more;
    let y = o.ws.bottom() - EDGE - TOOLS;
    // Its right end stays where it is from page to page: the widest of them is in the middle. What
    // changes the design makes it wider both ways.
    let most = rest - tools[HANDS..OWN].iter().map(|x| STEP * x.k).sum::<f32>() + 2.0 * STEP;
    let x = (o.free.center().x + (most + more) / 2.0).min(o.ws.right() - EDGE) - w;
    let x = x.max(o.ws.left() + EDGE);
    // While what is there builds again, or a check of it is solved, the pill grows at its left to say
    // so, before a line, and the tools stay where they are. (What is quick goes by without one, and
    // what is changed by hand is seen as it changes.)
    const WAIT: f64 = 0.25;
    let wait = if st.hand.busy() { 1.2 } else { WAIT };
    let began = o.status.and_then(|d| d.building).map(|at| (at, 0.0)).or(st.solving.filter(|_| checks).map(|at| (at, 1.0)));
    let since = began.map(|(at, _)| ui.input(|i| i.time) - at);
    if let Some(s) = since.filter(|s| *s <= wait) {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait + 0.01 - s));
    }
    let id = egui::Id::NULL.with(("tools-building", o.project.id));
    let b = widgets::tween(&ctx, id, if since.is_some_and(|s| s > wait) { 1.0 } else { 0.0 }, 0.3, widgets::ease);
    // (Which of the two it is: from the one to the other in place, and as it goes, what it was.)
    let which = began.map_or_else(|| ctx.data(|d| d.get_temp(id)).unwrap_or(0.0), |x| x.1);
    ctx.data_mut(|d| d.insert_temp(id, which));
    let solves = if b > 0.0 {
        widgets::tween(&ctx, id.with("which"), which, 0.24, widgets::ease)
    } else {
        widgets::tween_set(&ctx, id.with("which"), which);
        which
    };
    let grown = egui::lerp(busy_width(ui, BUILDING)..=busy_width(ui, SOLVING), solves);
    let x = x.max(o.ws.left() + EDGE + grown * b);
    let pill = Rect::from_min_size(pos2(x, y), vec2(w, TOOLS));
    let whole = pill.with_min_x(x - grown * b);
    let p = ui.painter().clone();
    cover(ui, whole, "tools");
    widgets::tools_ground(&p, t, whole);
    if b > 0.0 {
        // (It comes out from behind the tools' own end.)
        let bui = menu::within(ui, whole, "building", 1.0);
        let come = (2.0 * b - 1.0).clamp(0.0, 1.0);
        says_busy(&bui, t, pill.left() - grown * b, pill.center().y, come, solves);
        let line = pill.left() - 0.5;
        let cy = pill.center().y;
        bui.painter().line_segment([pos2(line, cy - 10.0), pos2(line, cy + 10.0)], Stroke::new(1.0, alpha(t.line2, come)));
    }
    let mut x = pill.left() + 4.0;
    let cy = pill.center().y;
    let mut clicked = None;
    let mut step_at = pill.left_top();
    for (i, tool) in tools.iter().enumerate() {
        if let Some((_, k)) = rules.iter().find(|r| r.0 == i && r.1 > 0.0) {
            let at = x + (RULE * k - 4.0) / 2.0;
            p.line_segment([pos2(at, cy - 10.0 * k), pos2(at, cy + 10.0 * k)], Stroke::new(1.0, alpha(t.line2, *k)));
            x += RULE * k;
        }
        if tool.k <= 0.0 {
            continue;
        }
        let word = words.get(i).map_or(0.0, |w| w * say);
        let wide = TOOL + word;
        let r = Rect::from_min_size(pos2(x + wide * (tool.k - 1.0) / 2.0, cy - TOOL / 2.0), vec2(wide, TOOL));
        let id = ui.scope_id().with(("tool", i));
        let can = tool.k >= 1.0 && !tool.off;
        let resp = ui.interact(r, id, if can { Sense::click() } else { Sense::hover() }).on_hover_text(tool.tip);
        let resp = if can { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !tool.off, if tool.word.is_empty() { tool.tip } else { tool.word }));
        // `.tool { transition: color 150ms, background-color 150ms, scale 160ms var(--ease) }`,
        // `:active { scale: .9 }`.
        let lit = resp.hovered() && !tool.off;
        let bg = if tool.on { t.accent } else if lit { t.bg2 } else { alpha(t.bg2, 0.0) };
        let bg = widgets::tween_color(ui.ctx(), id.with("bg"), bg, 0.15, widgets::css_ease);
        let fg = if tool.on { t.on_accent } else if tool.off { alpha(t.text2, 0.35) } else if lit { t.text } else { t.text2 };
        let fg = widgets::tween_color(ui.ctx(), id.with("fg"), fg, 0.15, widgets::css_ease);
        let press = anim(ui, id.with("press"), resp.is_pointer_button_down_on(), 0.16);
        widgets::scaled(ui, r.center(), (1.0 - 0.1 * press) * (0.6 + 0.4 * tool.k), |ui| {
            ui.painter().rect_filled(r, cr(TOOL / 2.0), alpha(bg, tool.k));
            // (Once there is room for them: they come from nothing wide.)
            let there = ((tool.k - 0.45) / 0.55).clamp(0.0, 1.0);
            let ink = alpha(fg, there * there);
            icons::paint(ui.painter(), tool.icon, pos2(r.left() + TOOL / 2.0 + 1.0 * say * f32::from(!tool.word.is_empty()), r.center().y), 18.0 - 2.0 * say * f32::from(!tool.word.is_empty()), ink);
            if !tool.word.is_empty() && say > 0.0 {
                put(ui.painter(), pos2(r.left() + TOOL - 6.0, r.center().y), Align2::LEFT_CENTER, galley(ui, tool.word, sans(13.0, 560), alpha(ink, say * say)));
            }
        });
        widgets::scaled(ui, r.center(), 0.6 + 0.4 * tool.k, |ui| widgets::ring(ui.painter(), &resp, r, TOOL / 2.0, t.accent));
        if resp.clicked() {
            clicked = Some(i);
            step_at = pos2(r.left(), pill.top() - 8.0);
        }
        x += (STEP + word) * tool.k;
    }
    if let Some(i) = clicked {
        ctx.request_repaint();
        if i < 2 {
            st.hand.step_back = Some(i == 1);
        } else if i == HANDS - 1 {
            st.hand.steps(st.unit, step_at);
        }
    }
    match clicked.and_then(|i| i.checked_sub(HANDS)) {
        Some(0) => st.press.0 = true,
        Some(1) => st.no_paths = !st.no_paths,
        Some(2) if bare => st.layout = 1 - st.layout,
        Some(3) if bare => st.section = if cut { None } else { Some(Section::default()) },
        Some(i @ 2..=4) => st.kit.press = Some(Aid::ALL[i - 2]),
        Some(5) => st.shoot = true,
        Some(_) if checks => st.press.1 = true,
        Some(_) => {
            let id = o.project.id;
            let from = st.views[&id].cam;
            let to = fit::add(st.fits.entry(id).or_default(), o.framer.parts(&st.alone, &from));
            st.glide.insert(id, (from, to, o.now));
        }
        None => {}
    }
}

// ---------------------------------------------------------------- view cube

/// How much of the view's top right corner it takes.
const CUBE: f32 = 118.0;

/// Where it is in a view.
pub(crate) fn cube_at(ws: Rect) -> Rect {
    Rect::from_min_size(pos2(ws.right() - EDGE - CUBE, ws.top() + EDGE), vec2(CUBE, 108.0))
}

/// The orbiting cube at the top right (`ViewCube.svelte`): CSS 3D faces,
/// projected orthographically, labels drawn on each face.
enum Cube {
    Idle,
    Dragged,
    /// A face was clicked: look from there.
    Turn(Vec3),
}

fn view_cube(ui: &mut Ui, t: &Theme, ws: Rect, view: &mut viewer::View) -> Cube {
    let widget = cube_at(ws);
    let c = widget.center();
    let cam = view.cam;
    // Cube rotation: rotateX(-pitch) rotateY(-(yaw + 90°)), CSS axes (y down, z to the viewer).
    let rx = -cam.pitch;
    let ry = -(cam.yaw + std::f32::consts::FRAC_PI_2);
    let rot_x = |a: f32, v: Vec3| vec3(v.x, v.y * a.cos() - v.z * a.sin(), v.y * a.sin() + v.z * a.cos());
    let rot_y = |a: f32, v: Vec3| vec3(v.x * a.cos() + v.z * a.sin(), v.y, -v.x * a.sin() + v.z * a.cos());
    let d90 = std::f32::consts::FRAC_PI_2;
    // (label, face rotation axis and angle), in CSS child order.
    let faces: [(&str, char, f32); 6] = [("Front", 'y', 0.0), ("Right", 'y', d90), ("Back", 'y', 2.0 * d90), ("Left", 'y', -d90), ("Top", 'x', d90), ("Bottom", 'x', -d90)];
    let xf = |axis: char, a: f32, v: Vec3| {
        let v = if axis == 'y' { rot_y(a, v) } else { rot_x(a, v) };
        rot_x(rx, rot_y(ry, v))
    };
    let mut drawn: Vec<(f32, usize, [Vec3; 4])> = vec![];
    for (i, (_, axis, a)) in faces.iter().enumerate() {
        let corners = [vec3(-30.0, -30.0, 30.0), vec3(30.0, -30.0, 30.0), vec3(30.0, 30.0, 30.0), vec3(-30.0, 30.0, 30.0)].map(|v| xf(*axis, *a, v));
        let n = xf(*axis, *a, vec3(0.0, 0.0, 1.0));
        if n.z > 0.01 {
            let zc = corners.iter().map(|v| v.z).sum::<f32>() / 4.0;
            drawn.push((zc, i, corners));
        }
    }
    drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
    let to2 = |v: Vec3| c + vec2(v.x, v.y) * crate::simulation::CUBE;
    let p = ui.painter().clone();
    // drop-shadow(0 4px 5px rgb(0 0 0 / .1)) of the silhouette, approximated by grown copies.
    for (_, _, corners) in &drawn {
        let pts: Vec<Pos2> = corners.iter().map(|v| to2(*v) + vec2(0.0, 4.0)).collect();
        let cc = pts.iter().fold(vec2(0.0, 0.0), |s, q| s + q.to_vec2()) / 4.0;
        for k in 0..3 {
            let grow = 1.0 + (k as f32 * 2.0) / 30.0;
            let ps: Vec<Pos2> = pts.iter().map(|q| (cc + (q.to_vec2() - cc) * grow).to_pos2()).collect();
            p.add(Shape::convex_polygon(ps, Color32::from_black_alpha(8), Stroke::NONE));
        }
    }
    let id = ui.scope_id().with("viewcube");
    let resp = ui.interact(Rect::from_center_size(c, vec2(100.0, 100.0)), id, Sense::click_and_drag());
    let mut hovered_face = None;
    if let Some(pp) = resp.hover_pos() {
        for (_, i, corners) in drawn.iter().rev() {
            let pts: Vec<Pos2> = corners.iter().map(|v| to2(*v)).collect();
            if point_in_quad(pp, &pts) {
                hovered_face = Some(*i);
                break;
            }
        }
    }
    // `.face { cursor: grab }`, `:active` grabbing; around the faces the canvas
    // shows through, which is grab too.
    if resp.hovered() || resp.dragged() {
        let held = resp.dragged() || resp.is_pointer_button_down_on();
        ui.ctx().set_cursor_icon(if held { CursorIcon::Grabbing } else { CursorIcon::Grab });
    }
    if let Some(i) = hovered_face {
        resp.clone().on_hover_text(format!("{} view · Drag to orbit", faces[i].0));
    }
    let border = mix(t.surface, 0.79, t.text);
    let font = sans(14.0, 650);
    let atlas = ui.ctx().fonts(|f| f.font_image_resolution());
    let dir = vec2(145f32.to_radians().sin(), -(145f32.to_radians().cos()));
    let local = [vec2(-30.0, -30.0), vec2(30.0, -30.0), vec2(30.0, 30.0), vec2(-30.0, 30.0)];
    for (_, i, corners) in &drawn {
        let label = faces[*i].0;
        let pts: Vec<Pos2> = corners.iter().map(|v| to2(*v)).collect();
        // `.face { transition: background 120ms }` (CSS `ease`). Only the colour
        // interpolates: the gradient image goes at once, so a face's hover colour
        // fades in from transparent over what is behind it, and on leave the
        // gradient is back on top at once. The Top face is a plain colour, so it
        // eases both ways. The label colour switches at once.
        let lit = hovered_face == Some(*i);
        let hv = widgets::anim_with(ui, id.with(("face", *i)), lit, 0.12, widgets::css_ease);
        // linear-gradient(145deg, a, b) per face; Top is plain surface.
        let (ga, gb) = match i {
            4 => (t.surface, t.surface),
            1 | 3 | 5 => (t.bg2, t.bg3),
            _ => (t.surface, t.bg2),
        };
        let hover_c = mix(t.surface, 0.8, hex(0x609aff));
        let mut mesh = egui::Mesh::default();
        for (k, q) in pts.iter().enumerate() {
            let tt = (local[k].dot(dir) / (30.0 * (dir.x.abs() + dir.y.abs())) * 0.5 + 0.5).clamp(0.0, 1.0);
            let c = if *i == 4 {
                lerp_color(t.surface, hover_c, hv)
            } else if lit {
                hover_c.gamma_multiply(hv)
            } else {
                lerp_color(ga, gb, tt)
            };
            mesh.colored_vertex(*q, c);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(mesh);
        let mut outline = pts.clone();
        outline.push(pts[0]);
        p.add(Shape::line(outline, Stroke::new(1.0, border)));
        // The label, mapped onto the face's plane.
        let fg = if lit { t.text } else { t.text2 };
        let g = widgets::galley_ls(ui, label, font.clone(), fg, -0.01);
        let o = to2(corners[0]);
        let ex = (to2(corners[1]) - o) / 60.0;
        let ey = (to2(corners[3]) - o) / 60.0;
        let gs = g.size();
        let start = vec2(30.0 - gs.x / 2.0, 30.0 - gs.y / 2.0);
        let mut tm = egui::Mesh::default();
        for row in &g.rows {
            let base = tm.vertices.len() as u32;
            for v in &row.visuals.mesh.vertices {
                let lp = start + row.pos.to_vec2() + v.pos.to_vec2();
                let sp = o + ex * lp.x + ey * lp.y;
                tm.vertices.push(egui::epaint::Vertex { pos: sp, uv: pos2(v.uv.x / atlas[0] as f32, v.uv.y / atlas[1] as f32), color: fg });
            }
            for ix in &row.visuals.mesh.indices {
                tm.indices.push(base + ix);
            }
        }
        p.add(tm);
    }
    // Drag orbits (0.018 rad/px); a click turns to the face.
    if resp.dragged() {
        if resp.drag_started() {
            view.take_cube();
        }
        view.turn(resp.drag_delta(), 0.018);
        return Cube::Dragged;
    }
    if resp.clicked() {
        if let Some(i) = hovered_face {
            let dir = match faces[i].0 {
                "Front" => vec3(0.0, -1.0, 0.0),
                "Back" => vec3(0.0, 1.0, 0.0),
                "Left" => vec3(-1.0, 0.0, 0.0),
                "Right" => vec3(1.0, 0.0, 0.0),
                "Top" => vec3(0.0, -0.001, 1.0),
                _ => vec3(0.0, -0.001, -1.0),
            };
            return Cube::Turn(dir);
        }
    }
    Cube::Idle
}

fn point_in_quad(p: Pos2, q: &[Pos2]) -> bool {
    let mut sign = 0.0f32;
    for i in 0..q.len() {
        let a = q[i];
        let b = q[(i + 1) % q.len()];
        let cross = (b - a).x * (p - a).y - (b - a).y * (p - a).x;
        if cross.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------- cards

/// A card or tool over the view takes the pointer, as one over the canvas does
/// in the DOM: its padding shows the default cursor rather than the view's grab.
/// It senses drags so egui's hit test picks it over the view (a click-only
/// widget on top of a drag widget leaves both hovered).
fn cover(ui: &Ui, r: Rect, salt: &str) {
    let _ = ui.interact(r, ui.scope_id().with(("cover", salt)), Sense::click_and_drag());
}

fn done_pill(ui: &mut Ui, t: &Theme, right: f32, cy: f32, label: &str, salt: &str) -> bool {
    let g = galley(ui, label, sans(12.5, 600), t.on_accent);
    let r = Rect::from_min_size(pos2(right - g.size().x - 28.0, cy - 15.0), vec2(g.size().x + 28.0, 30.0));
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let h = widgets::hover_css(ui, &resp);
    ui.painter().rect_filled(r, cr(15.0), lerp_color(t.accent, t.accent_hover, h));
    put(ui.painter(), r.center(), Align2::CENTER_CENTER, g);
    widgets::ring(ui.painter(), &resp, r, 15.0, t.accent);
    resp.clicked()
}

// ---------------------------------------------------------------- real files

/// Thousands separators for areas and volumes.
fn thousands(v: f64, dec: usize) -> String {
    let s = format!("{:.*}", dec, v.abs());
    let (int, frac) = s.split_once('.').map(|(a, b)| (a.to_string(), format!(".{b}"))).unwrap_or((s.clone(), String::new()));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{out}{frac}", if v < 0.0 { "-" } else { "" })
}

const BUILDING: &str = "Building…";
const SOLVING: &str = "Solving…";
/// The type of these, and how far in they stand, after the spinner.
fn busy_font() -> egui::FontId {
    sans(15.0, 540)
}
const BUSY_X: f32 = 40.0;

/// How much room `says_busy` takes with this word.
fn busy_width(ui: &Ui, word: &str) -> f32 {
    BUSY_X + widgets::text_width(ui, word, busy_font()) + 16.0
}

/// "Building…" and a spinner, from `left` on, `come` of the way there: it comes up into its place.
/// (In an empty view, and beside the tools of one that is not.) `solves` of the way it is "Solving…".
fn says_busy(ui: &Ui, t: &Theme, left: f32, cy: f32, come: f32, solves: f32) {
    if come > 0.0 {
        let ink = alpha(t.text2, come);
        widgets::spinner(ui, pos2(left + 22.0, cy), 17.0 * (0.6 + 0.4 * come), ink);
        // (The one is gone before the other comes.)
        for (word, k) in [(BUILDING, 1.0 - 2.0 * solves), (SOLVING, 2.0 * solves - 1.0)] {
            if k > 0.0 {
                put(ui.painter(), pos2(left + BUSY_X, cy + 7.0 * (1.0 - come * k)), Align2::LEFT_CENTER, galley(ui, word, busy_font(), alpha(ink, k)));
            }
        }
    }
}

/// The pill in the foot of an empty view: "Blank canvas" until there is something in it, and
/// "Building…" while that builds, the one turning into the other. It stands where the tools will,
/// which take over from it (and show themselves when it builds again). How much of it there is
/// comes back.
fn canvas_pill(ui: &mut Ui, o: &Over, parts: bool) -> f32 {
    let (t, ctx) = (o.t, ui.ctx().clone());
    let building = o.status.is_some_and(|d| d.building.is_some() || !o.built);
    let want = (!parts && (building || !o.built)).then_some(building);
    let id = egui::Id::NULL.with(("canvas-pill", o.project.id));
    let k = widgets::tween(&ctx, id.with("show"), if want.is_some() { 1.0 } else { 0.0 }, 0.24, widgets::ease);
    // As it leaves, it says what it did.
    let Some(busy) = want.or_else(|| ctx.data(|d| d.get_temp(id))) else { return 0.0 };
    ctx.data_mut(|d| {
        d.insert_temp(id, busy);
    });
    let on = if busy { 1.0 } else { 0.0 };
    if k <= 0.0 {
        widgets::tween_set(&ctx, id.with("busy"), on);
        return 0.0;
    }
    let b = widgets::tween(&ctx, id.with("busy"), on, 0.3, widgets::ease);
    let x = widgets::tween(&ctx, id.with("side"), if parts { 1.0 } else { 0.0 }, 0.24, widgets::ease);

    // (The one is gone before the other comes, for them not to be read through each other.)
    let (out, come) = ((1.0 - 2.0 * b).clamp(0.0, 1.0), (2.0 * b - 1.0).clamp(0.0, 1.0));
    let blank = galley(ui, "Blank canvas", sans(12.5, 500), alpha(t.muted, out));
    let w = egui::lerp(blank.size().x + 32.0..=busy_width(ui, BUILDING), b);
    let at = pos2(egui::lerp(o.ws.center().x..=o.free.center().x, x), o.ws.bottom() - EDGE - TOOLS / 2.0);
    let r = Rect::from_center_size(at, vec2(w, TOOLS));
    ui.multiply_opacity(k);
    cover(ui, r, "canvas-pill");
    widgets::scaled(ui, r.center(), 0.94 + 0.06 * k, |ui| {
        let p = ui.painter().with_clip_rect(r.expand(20.0).intersect(ui.clip_rect()));
        widgets::tools_ground(&p, t, r);
        // The one goes up and out as the other comes up into its place.
        put(&p, pos2(r.center().x, r.center().y - 7.0 * (1.0 - out)), Align2::CENTER_CENTER, blank);
        says_busy(ui, t, r.right() - busy_width(ui, BUILDING), r.center().y, come, 0.0);
    });
    k
}

/// Over the view when the file changed on disk under unsaved edits. (That it builds is on the pill
/// in the foot; what is wrong with a build is on Checks and the Files tab.) Returns its height, and
/// whether its button was pressed.
fn conflict_card(ui: &mut Ui, t: &Theme, ws: Rect, top: f32) -> (f32, bool) {
    const H: f32 = 54.0;
    let w = 396f32.min(ws.width() - 28.0);
    let r = Rect::from_min_size(pos2(ws.center().x - w / 2.0, top), vec2(w, H));
    let p = ui.painter().clone();
    widgets::card_blur(&p, r, 14.0, t.raised, Some(t.line), &t.shadow(), 14.0);
    cover(ui, r, "build-status");
    icons::paint(&p, icons::TRIANGLE_ALERT, pos2(r.left() + 22.0, r.top() + 20.0), 15.0, t.warn);
    let text_w = w - 14.0 - 26.0 - 84.0;
    for (y, text, weight, color) in [(20.0, "File changed on disk", 650, t.text), (38.0, "Your unsaved edits are kept.", 400, t.text2)] {
        put(&p, pos2(r.left() + 38.0, r.top() + y), Align2::LEFT_CENTER, galley_elide(ui, text, sans(12.5, weight), color, text_w));
    }
    (H, done_pill(ui, t, r.right() - 12.0, r.center().y, "Files", "status-code"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lit_faces_reach_as_far_as_they_are_moved_and_turned() {
        // Of a part's two faces, the one that is lit, on its side and set apart from the rest.
        let tri = |x: f32| [Vec3::new(x, 0.0, 0.0), Vec3::new(x + 4.0, 0.0, 0.0), Vec3::new(x, 3.0, 0.0)];
        let picks = [PickPart { core: vec![], name: "plate", reference: false, tris: vec![tri(0.0), tri(50.0)], face: vec![0, 1] }];
        let lit = [(Target { face: Some(0), ..Target::part("plate") }, 1.0)];
        let up = [("plate", Vec3::new(0.0, 0.0, 10.0))];
        let turned = [("plate", glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))];
        assert_eq!(reach(&picks, &lit, None, &[], &[], Vec3::X), Some((0.0, 4.0)));
        let (lo, hi) = reach(&picks, &lit, None, &up, &turned, Vec3::Z).unwrap();
        assert!((lo - 10.0).abs() < 1e-4 && (hi - 13.0).abs() < 1e-4, "{lo} {hi}");
        assert_eq!(reach(&picks, &[], None, &[], &[], Vec3::X), None);
    }

    #[test]
    fn the_toolbar_clears_what_is_beside_it() {
        let view = |w: f32| Rect::from_min_size(pos2(100.0, 50.0), vec2(w, 800.0));
        // In the middle where there is room, against the menu where there is less, else not there.
        assert_eq!(between(view(1000.0), 314.0, 132.0, 220.0), Some(600.0));
        assert_eq!(between(view(700.0), 314.0, 132.0, 220.0), Some(100.0 + 314.0 + 6.0 + 110.0));
        assert_eq!(between(view(600.0), 314.0, 132.0, 220.0), None);
    }
}
