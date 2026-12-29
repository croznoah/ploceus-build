//! The Assembly stage tab: what the design takes to make, and how it goes together. Setup has the
//! parts by how each is made and what is bought (`setup`), the printed ones laid out on their beds
//! (`beds`), and their files (`files`); Build guide goes through the assembly step by step in 3D
//! (`guide`). What it shows is worked out off the UI thread for each build (`plan`).

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, mpsc};

use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use glam::Vec3;

use crate::app::App;
use crate::data::ModelKind;
use crate::hardware::HardwareState;
use crate::icons;
use crate::theme::{Theme, alpha, sans};
use crate::viewer::{Camera, RenderOpts, Renderer, Target, thumb_rect};
use crate::model_view::deck;
use crate::widgets::{self, Pill, SegOpt, cr, galley, galley_elide, lerp_color, put, theme};

pub(crate) mod beds;
pub mod dialog;
pub mod files;
mod guide;
pub mod kept;
pub mod plan;
mod setup;
pub(crate) mod sheet;

use kept::Kept;
use plan::{Kit, Lot, Plan, Way};

/// Everything the tab shows of a build.
pub struct Shown {
    /// The build it is of.
    of: ModelKind,
    build: Arc<crate::real::Build>,
    plan: Plan,
    kit: Kit,
    /// The app's colour of the design, for parts without one.
    theme: Color32,
    /// What the design is called.
    title: String,
}

type Ready = (ModelKind, Arc<crate::real::Build>, Option<Plan>);

#[derive(Default)]
pub struct AssembleState {
    shown: Option<Shown>,
    /// The build being worked out.
    job: Option<(ModelKind, mpsc::Receiver<Ready>)>,
    /// A build there is nothing to make of.
    empty: Option<ModelKind>,
    pictures: Pictures,
    /// The pictures are of the dark theme.
    dark: bool,
    kept: Kept,
    /// Build guide rather than Setup.
    guiding: bool,
    /// The group whose page is open.
    group: Option<Way>,
    /// The card at the side is folded.
    folded: Folded,
    beds: beds::Beds,
    guide: guide::GuideState,
    /// Asked for before there was anything to show (screenshot scenes).
    asked: Vec<(String, String)>,
}

/// Whether the card at the side is folded. In a narrow window, where it is over what it is beside
/// in a wide one, it is until it is opened.
#[derive(Default, Clone, Copy)]
pub(crate) struct Folded {
    pub wide: bool,
    pub narrow_open: bool,
    /// How far the Build guide has it: there only its top line is left.
    pub guide: f32,
    /// The card as it was last drawn, how far open, and whether its top line was clicked.
    pub card: Option<Rect>,
    pub open: f32,
    pub tapped: bool,
}

impl Folded {
    pub fn on(&self, slim: bool) -> bool {
        if slim { self.narrow_open } else { !self.wide }
    }

    pub fn flip(&mut self, slim: bool) {
        if slim { self.narrow_open = !self.narrow_open } else { self.wide = !self.wide }
    }
}

/// Whether the stage has no room for the card beside its page.
pub(crate) fn narrow(ws: Rect) -> bool {
    ws.width() - CARD - 3.0 * EDGE < 232.0
}

/// A picture of a lot: what it is of, how big, and the one colour it is in.
type PictureKey = (&'static str, u16, Option<u32>);

/// Pictures of parts, drawn when first seen and kept while the build is.
#[derive(Default)]
struct Pictures {
    made: HashMap<PictureKey, (Target, Vec2)>,
}

impl Pictures {
    fn clear(&mut self, rs: &egui_wgpu::RenderState) {
        for (_, (t, _)) in self.made.drain() {
            free(rs, &t);
        }
    }
}

pub(crate) fn free(rs: &egui_wgpu::RenderState, t: &Target) {
    if let Some(tex) = t.tex {
        rs.renderer.write().free_texture(&tex);
    }
}

/// What drawing a page of the tab needs.
struct Cx<'a> {
    t: Theme,
    rs: egui_wgpu::RenderState,
    renderer: &'a mut Renderer,
    hardware: &'a mut HardwareState,
    pictures: &'a mut Pictures,
    s: &'a Shown,
    /// The one colour the printed parts are in, or the made ones in the guide.
    one: Option<Color32>,
}

impl Cx<'_> {
    /// A lot's picture in the middle of `r`; `card`: a big one, with its shadow.
    fn picture(&mut self, ui: &Ui, l: &Lot, r: Rect, card: bool, one: Option<Color32>) {
        if let Some(row) = &l.row {
            // (These are drawn to be seen on a 16:9 card: as tall as the others in the same room.)
            let r = Rect::from_center_size(r.center(), vec2(r.width().max(r.height() * 16.0 / 9.0), r.height()));
            let pic = self.hardware.picture(ui.ctx(), row, r.size(), if card { 1.0 } else { 0.2 }, Color32::TRANSPARENT);
            crate::hardware::paint_picture(ui, pic, r, &self.t);
            return;
        }
        // (Drawn at a few sizes only, near the one shown.)
        let want = r.width().max(r.height());
        let size = [48u16, 110, 220, 440].into_iter().find(|s| *s as f32 >= want * 0.75).unwrap_or(440);
        let name = l.parts[0];
        let key = (name, size, one.map(|c| u32::from_be_bytes(c.to_array())));
        if !self.pictures.made.contains_key(&key) {
            let Some(p) = self.s.kit.build.part(name) else { return };
            let cam = Camera::from_dir(side(p));
            let points = plan::pictured(p, cam.dir());
            let o = RenderOpts {
                hidden: self.s.kit.build.parts.iter().map(|p| p.name).filter(|n| *n != name).collect(),
                tints: one.map(|c| (name, c, 1.0)).into_iter().collect(),
                dark: self.t.dark,
                ..Default::default()
            };
            let ppp = ui.ctx().pixels_per_point().max(1.0);
            let made = self.renderer.thumbnail_from(&self.rs, self.s.kit.kind, self.s.theme, &points, cam, size as f32, ppp, if size > 48 { 1.0 } else { 0.3 }, o);
            self.pictures.made.insert(key, made);
        }
        let (target, size) = &self.pictures.made[&key];
        if let Some(tex) = target.tex {
            // The longest way across is as long for a round part as for a thin one.
            ui.painter().image(tex, thumb_rect(*size, r), WHOLE, Color32::WHITE);
        }
    }

    /// The one colour lots of a group are printed in.
    fn one_of(&self, w: Way) -> Option<Color32> {
        self.one.filter(|_| w == Way::Printed)
    }
}

const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

/// The side to picture a part from: on to its broad face when it is flat, a little turned; else
/// the usual corner.
pub(crate) fn side(p: &crate::real::Part) -> Vec3 {
    let d = p.hi - p.lo;
    let thin = d.min_element();
    if thin * 2.5 > d.max_element() {
        return Camera::iso().dir();
    }
    let mid = d.x + d.y + d.z - thin - d.max_element();
    if thin * 2.0 > mid {
        // A pin: across it.
        return Camera::iso().dir();
    }
    if d.y == thin {
        glam::vec3(-0.45, -1.0, 0.5)
    } else if d.x == thin {
        glam::vec3(1.0, -0.45, 0.5)
    } else {
        glam::vec3(-0.35, -0.6, 1.0)
    }
}

// ---------------------------------------------------------------- the tab

/// What a page asks of the app.
enum Ask {
    Group(Option<Way>),
    Guide,
    Dialog(dialog::What),
    /// Something of the open window's, by name (screenshot scenes).
    Act(String, f32),
    Export(files::Want),
}

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    ui.painter().rect_filled(rect, 0.0, t.viewer);
    let Some(project) = app.current().cloned() else { return };
    let path = app.docs.get(&project.id).map(|d| d.path.clone());
    let mut st = std::mem::take(&mut app.editor.assemble);
    if let Some(p) = &path {
        st.kept.load(p);
    }
    let up = app.menu.is_some() || app.assemble.is_some() || app.settings.is_some() || app.rename.is_some();
    let edges = app.editor.edges;
    let mut asks = vec![];
    if let (Some(rs), Some(renderer)) = (app.rs.clone(), app.renderer.as_mut()) {
        st.keep_up(ui.ctx(), &rs, renderer, project.model, project.theme, &project.title, t.dark);
        if let Some(s) = st.shown.take() {
            st.take_asked(ui.ctx(), &s, &mut asks);
            // (One part by itself is not put together.)
            let guided = s.plan.guided();
            st.guiding &= guided;
            st.folded.guide = widgets::tween(ui.ctx(), ui.scope_id().with("guide-k"), if st.guiding { 1.0 } else { 0.0 }, 0.26, widgets::ease);
            let one = st.one();
            let mut pictures = std::mem::take(&mut st.pictures);
            let mut cx = Cx { t: t.clone(), rs, renderer, hardware: &mut app.editor.hardware, pictures: &mut pictures, s: &s, one };
            if st.guiding {
                guide::show(ui, &mut cx, &mut st, rect, edges, !up);
            } else {
                setup::show(ui, &mut cx, &mut st, rect, &mut asks);
            }
            st.pictures = pictures;
            st.shown = Some(s);
            top(ui, &t, &mut st, rect, guided);
        } else if st.job.is_some() || app.docs.get(&project.id).is_some_and(|d| d.building().is_some()) {
            widgets::spinner(ui, rect.center(), 22.0, t.muted);
        } else {
            widgets::text(ui, ui.painter(), rect.center(), Align2::CENTER_CENTER, "There is nothing to make yet.", sans(13.5, 500), t.muted);
        }
    }
    if let Some(p) = &path {
        st.kept.save(p);
    }
    for a in asks {
        match a {
            Ask::Group(g) => {
                st.group = g;
                st.beds.open = None;
            }
            Ask::Guide => st.guiding = true,
            Ask::Dialog(what) => app.assemble = Some(dialog::Dialog::new(what)),
            Ask::Act(what, n) => {
                if let Some(d) = &mut app.assemble {
                    d.act(&what, n);
                }
            }
            Ask::Export(want) => {
                let job = st.shown.as_ref().map(|s| files::Order::new(want, s, &st.kept));
                run(app, ui.ctx(), job);
            }
        }
        ui.ctx().request_repaint();
    }
    app.editor.assemble = st;
}

/// Start an export, unless one runs or the design has no file to put it beside.
fn run(app: &mut App, ctx: &egui::Context, order: Option<files::Order>) {
    let path = app.active.and_then(|id| Some((id, app.docs.get(&id)?.path.clone())));
    match (order, path) {
        _ if app.editor.export.is_some() => app.notify("An export is still running".into()),
        (Some(order), Some((id, path))) => {
            app.notify(format!("Exporting {}…", order.says()));
            app.editor.export = Some(crate::export::Job::start(ctx, id, move || order.write(&path)));
        }
        _ => app.notify("Nothing to export yet: this design has no file.".into()),
    }
}

const MODES: [SegOpt; 2] = [SegOpt::label("Setup"), SegOpt::label("Build guide")];

/// How wide the card is folded: its switch, or its name for one part that is not put together.
fn pill(ui: &Ui, guided: bool) -> f32 {
    deck::FOLD + if guided { widgets::segmented_width(ui, &MODES, true) } else { widgets::text_width(ui, PLAN, sans(14.0, 650)) + 28.0 }
}

const PLAN: &str = "Assembly plan";

/// The top line of the card at the side: Setup or Build guide, and the chevron that folds it. The
/// guide says what to do at the foot of the view: there the card folds into this line.
fn top(ui: &mut Ui, t: &Theme, st: &mut AssembleState, rect: Rect, guided: bool) {
    let f = &mut st.folded;
    let own = Rect::from_min_size(rect.min + vec2(EDGE, EDGE), vec2(widgets::segmented_width(ui, &MODES, true), widgets::SWITCH));
    let (card, open) = if st.guiding {
        let r = f.card.unwrap_or(own).lerp_towards(&own, f.guide);
        let open = f.open * (1.0 - f.guide);
        deck::ground(ui, t, open, r);
        (r, open)
    } else {
        let Some(r) = f.card else { return };
        (r, f.open)
    };
    let head = card.with_max_y(card.top() + deck::head_height(open));
    let at = deck::top_at(head, open);
    let after = if guided {
        let mut sel = st.guiding as usize;
        let was = sel;
        let r = widgets::segmented_with(ui, at, Align2::LEFT_TOP, "assembly-mode", &MODES, &mut sel, true, true);
        // (Setup again: all of the plan, or the card back open.)
        if widgets::segment_clicked(ui, "assembly-mode", was) && !st.guiding {
            let slim = narrow(rect);
            if f.on(slim) {
                (st.group, st.beds.open) = (None, None);
            } else {
                f.flip(slim);
            }
            ui.ctx().request_repaint();
        }
        if sel != was {
            st.guiding = sel == 1;
            ui.ctx().request_repaint();
        }
        r.right()
    } else {
        let g = galley(ui, PLAN, sans(14.0, 650), t.text);
        put(ui.painter(), pos2(at.x + 14.0, head.center().y), Align2::LEFT_CENTER, g).right() + 14.0
    };
    if st.guiding {
        return;
    }
    let slim = narrow(rect);
    let f = &mut st.folded;
    if deck::fold(ui, t, head, after, open, f.on(slim)) || std::mem::take(&mut f.tapped) {
        f.flip(slim);
        ui.ctx().request_repaint();
    }
}

/// The room between the stage's edge and what is over it.
pub(crate) const EDGE: f32 = 16.0;

/// A card over a view takes the pointer.
pub(crate) fn cover(ui: &Ui, r: Rect, salt: &str) {
    let _ = ui.interact(r, ui.scope_id().with(("cover", salt)), Sense::click_and_drag());
}

/// `PLOCEUS_ACT`: `assembly:guide`, `assembly:setup`, `assembly:machined` (a group),
/// `assembly:step=6`, `assembly:bed=1`, `assembly:export`, ….
pub fn act(app: &mut App, ctx: &egui::Context, arg: &str) {
    app.editor.tab = "assembly";
    let (a, b) = arg.split_once('=').unwrap_or((arg, ""));
    app.editor.assemble.asked.push((a.to_string(), b.to_string()));
    ctx.request_repaint();
}

impl AssembleState {
    /// The build guide from its first step (the tour).
    pub(crate) fn start_guide(&mut self) {
        self.guiding = true;
        self.guide.restart();
    }

    /// It goes on to the next step by itself, until all of it is together.
    pub(crate) fn run_guide(&mut self, now: f64) {
        if let Some(s) = self.shown.as_ref().filter(|_| self.guiding) {
            self.guide.run(&s.plan.guide.stages, now);
        }
    }

    fn take_asked(&mut self, ctx: &egui::Context, s: &Shown, asks: &mut Vec<Ask>) {
        if self.asked.is_empty() || s.kit.waiting {
            return;
        }
        let now = ctx.input(|i| i.time);
        for (a, b) in std::mem::take(&mut self.asked) {
            let n: usize = b.parse().unwrap_or(1);
            match a.as_str() {
                "setup" => (self.guiding, self.group) = (false, None),
                "guide" => self.guiding = true,
                "fold" => self.folded = Folded { wide: !self.folded.wide, narrow_open: !self.folded.narrow_open, ..self.folded },
                "color" => self.kept.color = b.parse().ok(),
                "stl" => self.kept.stl = true,
                "size" => self.kept.bed = plan::BEDS.get(n).copied(),
                "bed" => (self.group, self.beds.open) = (Some(Way::Printed), Some(n.max(1) - 1)),
                "top" => self.beds.top = !self.beds.top,
                "glide" => self.beds.hold(b.parse().unwrap_or(1.0)),
                "ready" => {
                    let lots = s.plan.group(Way::Hardware).map_or(&[][..], |g| &g.lots[..]);
                    self.kept.ready.extend(lots.iter().take(n).map(setup::tick));
                }
                "export" => asks.push(Ask::Export(self.group.map_or(files::Want::All, files::Want::Group))),
                "part" => {
                    if let Some(l) = self.group.and_then(|g| s.plan.group(g)).and_then(|g| g.lots.get(n.max(1) - 1)) {
                        asks.push(Ask::Dialog(setup::look(self.group.unwrap(), l)));
                    }
                }
                "sheet" | "page" | "drawing" | "turn" | "formats" => asks.push(Ask::Act(a, b.parse().unwrap_or(1.0))),
                "write" => asks.push(Ask::Export(self.group.map_or(files::Want::All, files::Want::Group))),
                _ => match Way::named(&a) {
                    Some(w) => (self.guiding, self.group) = (false, Some(w)),
                    None => {
                        self.guiding = true;
                        self.guide.act(&a, &b, now);
                    }
                },
            }
        }
    }

    /// Work out a new build, and put what is ready up.
    fn keep_up(&mut self, ctx: &egui::Context, rs: &egui_wgpu::RenderState, renderer: &mut Renderer, kind: ModelKind, theme: Color32, title: &str, dark: bool) {
        if let Some((_, rx)) = &self.job {
            match rx.try_recv() {
                Ok((of, build, Some(plan))) if !plan.groups.is_empty() => {
                    let kit = plan::kit(ctx, &build);
                    self.drop_kit(rs, renderer);
                    self.guide.rebuilt(&plan);
                    self.shown = Some(Shown { of, build, plan, kit, theme, title: title.to_string() });
                    self.job = None;
                }
                Ok((of, ..)) => {
                    self.drop_kit(rs, renderer);
                    self.empty = Some(of);
                    self.job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.empty = self.job.take().map(|j| j.0);
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let have = self.shown.as_ref().map(|s| s.of) == Some(kind) || self.empty == Some(kind) || self.job.as_ref().is_some_and(|j| j.0 == kind);
        // (Shapes alone do not say how they are made: what is there stays until the build is done.)
        if !have && let Some(b) = crate::real::get(kind).filter(|b| !b.partial) {
            self.empty = None;
            let (tx, rx) = mpsc::channel();
            let c = ctx.clone();
            // (On a thread of its own: the pictures of what is bought, all wanted at once, would keep
            // it waiting in the shelf's queue.)
            let _ = std::thread::Builder::new().name("ploceus-assembly".into()).spawn(move || {
                let plan = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plan::make(&b))).ok().flatten();
                let _ = tx.send((kind, b, plan));
                c.request_repaint();
            });
            self.job = Some((kind, rx));
        }
        // Pictures have the lines of one theme, light or dark. Bought things come in when they are built, and a new colour of the design's own shows.
        if let Some(s) = &mut self.shown {
            if s.kit.waiting {
                let kit = plan::kit(ctx, &s.build);
                if kit.waiting && kit.build.parts.len() == s.kit.build.parts.len() {
                    crate::real::Doc::forget(kit.kind);
                } else {
                    renderer.forget(s.kit.kind);
                    crate::real::Doc::forget(s.kit.kind);
                    s.kit = kit;
                    self.guide.redraw(rs);
                    self.guide.reframe();
                }
            }
            if s.title != title {
                s.title = title.to_string();
            }
            if s.theme != theme || self.dark != dark {
                s.theme = theme;
                self.pictures.clear(rs);
                self.guide.redraw(rs);
            }
        }
        self.dark = dark;
    }

    /// Let go of what is shown, and of what it has on the GPU.
    fn drop_kit(&mut self, rs: &egui_wgpu::RenderState, renderer: &mut Renderer) {
        self.pictures.clear(rs);
        self.guide.redraw(rs);
        self.beds.clear(rs, renderer);
        if let Some(s) = self.shown.take() {
            renderer.forget(s.kit.kind);
            crate::real::Doc::forget(s.kit.kind);
        }
    }

    /// What the design at `path` keeps of the tab.
    pub(crate) fn kept(&mut self, path: &std::path::Path) -> &mut Kept {
        self.kept.load(path);
        &mut self.kept
    }

    /// The one colour it is printed in.
    fn one(&self) -> Option<Color32> {
        self.kept.color.and_then(|k| plan::SPOOLS.get(k)).map(|s| crate::theme::hex(s.1))
    }

}

// ---------------------------------------------------------------- the card at the side

/// "41 parts".
pub fn parts_word(n: u32) -> String {
    format!("{n} part{}", if n == 1 { "" } else { "s" })
}

/// The line under the card's top one, on a page within Setup: the way back, and what it is.
pub(crate) struct CardHead<'a> {
    pub back: &'static str,
    pub title: &'a str,
    pub count: String,
    /// Which it is of several, from 0, to step through them in place of the count.
    pub of: Option<(usize, usize)>,
}

/// What was pressed on a card.
#[derive(PartialEq, Clone, Copy, Debug)]
pub(crate) enum Press {
    Back,
    /// To another one of several.
    To(usize),
    Left,
    Right,
}

pub(crate) const GAP: f32 = 12.0;
const CARD_FOOT: f32 = 66.0;
/// How high the pill is that steps through several of a thing.
const PAGER: f32 = 28.0;

/// The card at the top left, under its top line (`top`): the way back, what `body` draws (scrolled
/// when there is more than fits), and one or two buttons under it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn side_card(ui: &mut Ui, t: &Theme, ws: Rect, key: &str, fold_state: &mut Folded, pill: f32, head: Option<CardHead>, buttons: &[(&str, Option<&'static str>, Option<&'static str>)], body: impl FnOnce(&mut Ui)) -> Option<Press> {
    let mut pressed = None;
    let id = ui.scope_id().with(("side-card", key));
    let ctx = ui.ctx().clone();
    // As wide as the page, and over it, when there is no room beside that.
    let slim = narrow(ws);
    let w = if slim { ws.width() - 2.0 * EDGE } else { CARD };
    let over = if head.is_some() { deck::BACK } else { 0.0 };
    let foot = if buttons.is_empty() { 0.0 } else { CARD_FOOT };
    // The body is as tall as it was last drawn; a new one is laid out unseen first.
    let known = ctx.data(|d| d.get_temp::<f32>(id));
    let full = known.unwrap_or(200.0);
    let open = widgets::tween(&ctx, id.with(("open", slim)), if fold_state.on(slim) { 1.0 } else { 0.0 }, 0.28, widgets::ease) * (1.0 - fold_state.guide);
    let room = (ws.height() - 2.0 * EDGE - deck::HEAD - over - foot).max(60.0);
    let shown = full.min(room);
    let r = Rect::from_min_size(pos2(ws.left() + EDGE, ws.top() + EDGE), vec2(pill + (w - pill) * open, deck::head_height(open) + (over + shown + foot + 2.0) * open));
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("side-card", key)));
    let ui = &mut ui;
    if known.is_none() && open > 0.0 {
        ui.set_opacity(0.0);
        ctx.request_repaint();
    }
    if slim {
        // Over the page, which is not to show through.
        ui.painter().rect_filled(r, cr(17.0 + open), t.surface);
    }
    fold_state.tapped = deck::ground(ui, t, open, r);
    (fold_state.card, fold_state.open) = (Some(r), open);
    if open <= 0.0 {
        return pressed;
    }
    // ---- the rest of it
    let y = r.top() + deck::head_height(open);
    let clip = r.shrink(1.0).with_min_y(y - 1.0);
    let mut inner = widgets::child(ui, clip, "inner");
    let ui = &mut inner;
    ui.multiply_opacity(open);
    widgets::hline(ui.painter(), r.left(), r.right(), y - 0.5, t.line);
    if let Some(h) = head {
        let line = Rect::from_min_size(pos2(r.left(), y), vec2(w, over));
        if deck::back(ui, t, line, h.title, None, h.back, false, true) {
            pressed = Some(Press::Back);
        }
        match h.of {
            Some((k, n)) => {
                let corner = pos2(line.right() - 16.0, line.center().y - PAGER / 2.0);
                if let Some(to) = sheet::pager(ui, corner, k, n, PAGER, t.bg2, ("Previous", "Next"), t) {
                    pressed = Some(Press::To(to));
                }
            }
            None => {
                put(ui.painter(), pos2(line.right() - 18.0, line.center().y + 1.0), Align2::RIGHT_CENTER, galley(ui, h.count, sans(12.5, 500), t.muted));
            }
        }
    }
    let area = Rect::from_min_size(pos2(r.left() + 1.0, y + over), vec2(w - 2.0, shown));
    let mut c = widgets::child(ui, area, "body");
    c.style_mut().spacing.item_spacing = Vec2::ZERO;
    c.style_mut().spacing.scroll.bar_outer_margin = 2.0;
    let out = egui::ScrollArea::vertical().id_salt(("card-scroll", key)).auto_shrink([false, false]).show(&mut c, |ui| {
        let top = ui.cursor().top();
        body(ui);
        ui.min_rect().bottom() - top
    });
    if (out.inner - full).abs() > 0.5 || known.is_none() {
        ctx.data_mut(|d| d.insert_temp(id, out.inner));
        ctx.request_repaint();
    }
    // ---- its buttons
    if !buttons.is_empty() {
        let y = area.bottom();
        widgets::hline(ui.painter(), r.left(), r.right(), y + 0.5, t.line);
        let row = Rect::from_min_size(pos2(r.left() + 16.0, y + 15.0), vec2(w - 32.0, 36.0));
        let bw = if buttons.len() == 1 { row.width() } else { (row.width() - 9.0) / 2.0 };
        for (i, (label, icon, after)) in buttons.iter().enumerate() {
            let mut b = Pill::new(label).height(36.0);
            if let Some(i) = icon {
                b = b.icon(*i);
            }
            if let Some(i) = after {
                b = b.icon_right(*i);
            }
            let last = i + 1 == buttons.len();
            if last {
                b = b.primary();
            }
            let at = Rect::from_min_size(pos2(row.left() + i as f32 * (bw + 9.0), row.top()), vec2(bw, 36.0));
            if b.show_in(ui, at).clicked() {
                pressed = Some(if last { Press::Right } else { Press::Left });
            }
        }
    }
    pressed
}

/// The card's width in Setup.
pub(crate) const CARD: f32 = 342.0;

// ---------------------------------------------------------------- rows

/// Room for a row of a card, `h` tall, inside its sides.
pub(crate) fn row(ui: &mut Ui, h: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    r.shrink2(vec2(15.0, 0.0))
}

pub(crate) fn rule(ui: &mut Ui, t: &Theme) {
    let r = row(ui, 1.0);
    widgets::hline(ui.painter(), r.left(), r.right(), r.center().y, t.line);
}

/// A name on the left, what it is on the right.
fn said(ui: &mut Ui, t: &Theme, h: f32, name: &str, what: &str) -> Rect {
    let r = row(ui, h);
    let g = galley(ui, name, sans(12.5, 500), t.text2);
    let left = put(ui.painter(), r.left_center(), Align2::LEFT_CENTER, g).right();
    put(ui.painter(), r.right_center(), Align2::RIGHT_CENTER, galley_elide(ui, what, sans(12.5, 560), t.text, r.right() - left - 12.0));
    r
}

/// What the pointer does over a row that can be pressed.
pub(crate) fn pressable(ui: &mut Ui, r: Rect, salt: impl std::hash::Hash + std::fmt::Debug, t: &Theme) -> egui::Response {
    let id: Id = ui.scope_id().with(salt);
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let h = widgets::hover_css(ui, &resp);
    ui.painter().rect_filled(r, cr(10.0), alpha(t.bg2, h));
    resp
}

fn chevron(ui: &Ui, t: &Theme, r: Rect) {
    icons::paint(ui.painter(), icons::CHEVRON_RIGHT, pos2(r.right() - 12.0, r.center().y), 14.0, t.muted);
}

/// A lot in a card: its picture, name and how many. True when pressed.
fn lot_row(ui: &mut Ui, cx: &mut Cx, l: &Lot, one: Option<Color32>, press: bool) -> bool {
    let t = cx.t.clone();
    let r = row(ui, 46.0);
    let hit = press && pressable(ui, r.expand2(vec2(5.0, -2.0)), ("lot", l.id()), &t).clicked();
    cx.picture(ui, l, Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), vec2(32.0, 30.0)), false, one);
    let mut right = r.right();
    if press {
        chevron(ui, &t, r.translate(vec2(3.0, 0.0)));
        right -= 27.0;
    }
    let n = put(ui.painter(), pos2(right, r.center().y), Align2::RIGHT_CENTER, galley(ui, format!("×{}", l.qty), sans(12.5, 500), t.text2));
    put(ui.painter(), pos2(r.left() + 46.0, r.center().y), Align2::LEFT_CENTER, galley_elide(ui, &l.name, sans(13.5, 560), t.text, n.left() - r.left() - 54.0));
    hit
}

/// The lots of a group under the material (and thickness) each is out of.
fn by_stock(lots: &[Lot]) -> Vec<(String, Vec<&Lot>)> {
    let mut out: Vec<(String, Vec<&Lot>)> = vec![];
    for l in lots {
        let s = l.stock();
        match out.iter_mut().find(|o| o.0 == s) {
            Some(o) => o.1.push(l),
            None => out.push((s, vec![l])),
        }
    }
    out
}

/// Sections of a card: each material, with its lots. The lot pressed.
fn sections<'l>(ui: &mut Ui, cx: &mut Cx, lots: &'l [Lot], one: Option<Color32>) -> Option<&'l Lot> {
    let t = cx.t.clone();
    let mut hit = None;
    for (stock, of) in by_stock(lots) {
        rule(ui, &t);
        ui.add_space(4.0);
        let r = row(ui, 34.0);
        let n: u32 = of.iter().map(|l| l.qty).sum();
        let g = put(ui.painter(), r.right_center(), Align2::RIGHT_CENTER, galley(ui, format!("×{n}"), sans(12.5, 500), t.muted));
        put(ui.painter(), r.left_center(), Align2::LEFT_CENTER, galley_elide(ui, &stock, sans(12.5, 560), t.text2, g.left() - r.left() - 10.0));
        for l in of {
            if lot_row(ui, cx, l, one, true) {
                hit = Some(l);
            }
        }
        ui.add_space(8.0);
    }
    hit
}

/// A round button on a card or in the view.
fn round_button(ui: &mut Ui, t: &Theme, c: egui::Pos2, icon: &'static str, tip: &str, salt: impl std::hash::Hash + std::fmt::Debug) -> bool {
    let r = Rect::from_center_size(c, vec2(30.0, 30.0));
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    let h = widgets::hover_css(ui, &resp);
    ui.painter().rect(r, cr(15.0), lerp_color(t.surface, t.bg2, h), Stroke::new(1.0, t.line2), StrokeKind::Inside);
    icons::paint(ui.painter(), icon, c, 14.0, t.text);
    widgets::ring(ui.painter(), &resp, r, 15.0, t.accent);
    resp.clicked()
}

/// Ticked things to buy, by name.
type Ticks = BTreeSet<String>;
