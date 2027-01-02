//! The Assembly stage tab: what the design takes to make, and how it goes together, a page for
//! each. Make has the printed parts laid out on their beds (`beds`) and the rest by how it is made,
//! with their files (`files`); Buy is a shopping list (`buy`); Build goes through the assembly step
//! by step in 3D (`guide`). What it shows is worked out off the UI thread for each build (`plan`).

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
use crate::widgets::{self, SegOpt, cr, lerp_color, theme};

pub(crate) mod beds;
mod buy;
pub mod dialog;
pub mod files;
mod guide;
pub mod kept;
mod make;
mod marks;
pub mod plan;
pub(crate) mod sheet;
mod sites;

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

/// The pages of the tab.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Page {
    #[default]
    Make,
    Buy,
    Build,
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
    page: Page,
    beds: beds::Beds,
    buy: buy::Buy,
    guide: guide::GuideState,
    /// A drive to copy to is plugged in, and whether files for it are made just now.
    usb: Option<bool>,
    /// Asked for before there was anything to show (screenshot scenes).
    asked: Vec<(String, String)>,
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
    Dialog(dialog::What),
    /// A page on the web, beside the list.
    Open(String),
    /// The page is that of a thing to buy, by its lot.
    Link(&'static str, String),
    /// Something of the open window's, by name (screenshot scenes).
    Act(String, f32),
    Export(files::Want),
    /// Export it, and copy it to a drive.
    Usb(files::Want),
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
    let mut beside = None;
    if st.page == Page::Make {
        let ex = &mut app.editor.exports;
        ex.watch_drives(ui.ctx());
        st.usb = (ex.plugged() || ex.to_usb).then_some(ex.to_usb);
    }
    if let (Some(rs), Some(renderer)) = (app.rs.clone(), app.renderer.as_mut()) {
        st.keep_up(ui.ctx(), &rs, renderer, project.model, project.theme, &project.title, t.dark);
        if let Some(s) = st.shown.take() {
            st.take_asked(ui.ctx(), &s, &mut asks);
            let pages = pages(&s.plan);
            if !pages.iter().any(|p| p.0 == st.page) {
                st.page = pages[0].0;
            }
            let one = st.one();
            let mut pictures = std::mem::take(&mut st.pictures);
            let mut cx = Cx { t: t.clone(), rs, renderer, hardware: &mut app.editor.hardware, pictures: &mut pictures, s: &s, one };
            match st.page {
                Page::Make => make::show(ui, &mut cx, &mut st, rect, &mut asks),
                Page::Buy => beside = buy::show(ui, &mut cx, &mut st, rect, &mut asks),
                Page::Build => guide::show(ui, &mut cx, &mut st, rect, edges, !up, &mut asks),
            }
            st.pictures = pictures;
            let mut sel = pages.iter().position(|p| p.0 == st.page).unwrap_or(0);
            widgets::switch(ui, rect.min + vec2(EDGE, EDGE), Align2::LEFT_TOP, "assembly-page", &options(&pages), &mut sel);
            if pages[sel].0 != st.page {
                st.page = pages[sel].0;
                ui.ctx().request_repaint();
            } else if st.page == Page::Make && widgets::segment_clicked(ui, "assembly-page", sel) {
                // (Make again: all of the beds.)
                st.beds.open = None;
            }
            st.shown = Some(s);
        } else if st.job.is_some() || app.docs.get(&project.id).is_some_and(|d| d.building().is_some()) {
            widgets::spinner(ui, rect.center(), 22.0, t.muted);
        } else {
            widgets::text(ui, ui.painter(), rect.center(), Align2::CENTER_CENTER, "There is nothing to make yet.", sans(13.5, 500), t.muted);
        }
    }
    if let Some((r, side)) = beside {
        asks.extend(st.buy.browse(app, ui, r, side));
    }
    if let Some(p) = &path {
        st.kept.save(p);
    }
    for a in asks {
        match a {
            Ask::Dialog(what) => app.assemble = Some(dialog::Dialog::new(what)),
            Ask::Open(url) => {
                if let Err(e) = crate::browser_engine::engine().open(&url) {
                    eprintln!("[assembly] {url}: {e}");
                }
            }
            Ask::Link(lot, url) => {
                let said = st.shown.as_ref().map_or(Err(String::new()), |s| link(app, project.id, s, lot, &url, widgets::now(ui)));
                match said {
                    Ok(()) => {
                        st.buy.linked(&url);
                        app.notify("Link saved in the design".into());
                    }
                    Err(e) => app.notify(e),
                }
            }
            Ask::Act(what, n) => {
                if let Some(d) = &mut app.assemble {
                    d.act(&what, n);
                }
            }
            Ask::Export(want) => {
                let job = st.shown.as_ref().map(|s| files::Order::new(want, s, &st.kept));
                run(app, ui.ctx(), job);
            }
            Ask::Usb(want) => {
                let job = st.shown.as_ref().map(|s| files::Order::new(want, s, &st.kept));
                app.editor.exports.to_usb |= run(app, ui.ctx(), job);
            }
        }
        ui.ctx().request_repaint();
    }
    if st.page == Page::Make {
        let mut ex = std::mem::take(&mut app.editor.exports);
        crate::exports::copying(app, ui, &t, &mut ex, rect);
        app.editor.exports = ex;
    }
    app.editor.assemble = st;
}

/// Start an export, unless one runs or the design has no file to put it beside. True when it began.
fn run(app: &mut App, ctx: &egui::Context, order: Option<files::Order>) -> bool {
    let path = app.active.and_then(|id| Some((id, app.docs.get(&id)?.path.clone())));
    match (order, path) {
        _ if app.editor.export.is_some() => app.notify("An export is still running".into()),
        (Some(order), Some((id, path))) => {
            app.notify(format!("Exporting {}…", order.says()));
            app.editor.export = Some(crate::export::Job::start(ctx, id, move || order.write(&path)));
            return true;
        }
        _ => app.notify("Nothing to export yet: this design has no file.".into()),
    }
    false
}

/// Put the page of a thing to buy in the design, where the thing is.
fn link(app: &mut App, id: u32, s: &Shown, lot: &str, url: &str, now: f64) -> Result<(), String> {
    use ploceus_eval::page;
    let row = s.plan.group(Way::Hardware).and_then(|g| g.lots.iter().find(|l| l.id() == lot)).and_then(|l| l.row.as_ref());
    let (Some(row), Some(doc)) = (row, app.docs.get_mut(&id)) else { return Err("That is not in the design any more".into()) };
    let (Some(line), Some(model)) = (s.build.hardware.get(row.line).map(|h| &h.line), s.build.model.as_ref()) else { return Err("That is not in the design any more".into()) };
    let edit = |src: &str, span| if row.nut { page::put_nuts(src, span, &row.words, row.qty, url) } else { page::put(src, span, &row.short, url) };
    const CHANGED: &str = "The design has changed since. Try again once it is built";
    if let Some(f) = model.sources.file_of(line.span) {
        // (In a file of its own, beside the design's.)
        let text = std::fs::read_to_string(&f.full).ok().filter(|t| *t == f.text).ok_or(CHANGED)?;
        let at = ploceus_lang::diag::Span { start: line.span.start - f.base, end: line.span.end - f.base };
        let (r, new) = edit(&text, at).ok_or(CHANGED)?;
        let mut text = text;
        text.replace_range(r, &new);
        return std::fs::write(&f.full, text).map_err(|e| format!("Could not save the link: {e}"));
    }
    if doc.text != s.build.text {
        return Err(CHANGED.into());
    }
    let (r, new) = edit(&doc.text, line.span).ok_or(CHANGED)?;
    doc.apply_edit(r, &new, now).map_err(|e| format!("Could not save the link: {e}"))
}

/// The pages there is something on, each with how much.
fn pages(plan: &Plan) -> Vec<(Page, String)> {
    let (made, bought) = plan.counts();
    let steps = plan.guide.stages.len();
    let all = [(Page::Make, made > 0, made.to_string()), (Page::Buy, bought > 0, bought.to_string()), (Page::Build, plan.guided(), format!("{steps} step{}", if steps == 1 { "" } else { "s" }))];
    all.into_iter().filter(|p| p.1).map(|(p, _, n)| (p, n)).collect()
}

fn options(pages: &[(Page, String)]) -> Vec<SegOpt<'_>> {
    pages.iter().map(|(p, n)| SegOpt { note: n, ..SegOpt::label(match p { Page::Make => "Make", Page::Buy => "Buy", Page::Build => "Build" }) }).collect()
}

/// How wide the switch of a design's pages is.
fn switch_width(ui: &Ui, plan: &Plan) -> f32 {
    widgets::segmented_width(ui, &options(&pages(plan)), true)
}

/// The room between the stage's edge and what is over it.
pub(crate) const EDGE: f32 = 16.0;

/// A card over a view takes the pointer.
pub(crate) fn cover(ui: &Ui, r: Rect, salt: &str) {
    let _ = ui.interact(r, ui.scope_id().with(("cover", salt)), Sense::click_and_drag());
}

/// `PLOCEUS_ACT`: `assembly:make`, `assembly:buy`, `assembly:build`, `assembly:step=6`,
/// `assembly:bed=1`, `assembly:open=2` (the page of the second thing to buy), `assembly:export`, ….
pub fn act(app: &mut App, ctx: &egui::Context, arg: &str) {
    app.editor.tab = "assembly";
    let (a, b) = arg.split_once('=').unwrap_or((arg, ""));
    app.editor.assemble.asked.push((a.to_string(), b.to_string()));
    ctx.request_repaint();
}

impl AssembleState {
    /// The steps from the first one (the tour).
    pub(crate) fn start_guide(&mut self) {
        self.page = Page::Build;
        self.guide.restart();
    }

    /// It goes on to the next step by itself, until all of it is together.
    pub(crate) fn run_guide(&mut self, now: f64) {
        if let Some(s) = self.shown.as_ref().filter(|_| self.page == Page::Build) {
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
                "make" => (self.page, self.beds.open) = (Page::Make, None),
                "buy" => self.page = Page::Buy,
                "build" => self.page = Page::Build,
                "color" => self.kept.color = b.parse().ok(),
                "stl" => self.kept.stl = true,
                "size" => self.kept.bed = plan::BEDS.get(n).copied(),
                "bed" => (self.page, self.beds.open) = (Page::Make, Some(n.max(1) - 1)),
                "glide" => self.beds.hold(b.parse().unwrap_or(1.0)),
                "ready" => {
                    let lots = s.plan.group(Way::Hardware).map_or(&[][..], |g| &g.lots[..]);
                    self.kept.ready.extend(lots.iter().take(n).map(buy::tick));
                }
                "open" | "find" => {
                    self.page = Page::Buy;
                    if let Some(l) = s.plan.group(Way::Hardware).and_then(|g| g.lots.get(n.max(1) - 1)) {
                        asks.push(self.buy.go(l));
                    }
                }
                // (As "Use this page" is pressed on that page.)
                "use" => asks.extend(self.buy.on().map(|l| Ask::Link(l, b))),
                "usb" => asks.push(Ask::Usb(self.beds.open.map_or(files::Want::All, files::Want::Bed))),
                "export" | "write" => asks.push(Ask::Export(if self.page == Page::Buy { files::Want::Group(Way::Hardware) } else { files::Want::All })),
                "part" => {
                    let w = if self.page == Page::Buy { Way::Hardware } else { s.plan.groups[0].way };
                    if let Some(l) = s.plan.group(w).and_then(|g| g.lots.get(n.max(1) - 1)) {
                        asks.push(Ask::Dialog(look(w, l)));
                    }
                }
                "sheet" | "page" | "drawing" | "turn" | "formats" => asks.push(Ask::Act(a, b.parse().unwrap_or(1.0))),
                _ => {
                    self.page = Page::Build;
                    self.guide.act(&a, &b, now);
                }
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

/// "41 parts".
pub fn parts_word(n: u32) -> String {
    format!("{n} part{}", if n == 1 { "" } else { "s" })
}

pub(crate) const GAP: f32 = 12.0;

/// The window to look at a lot closely in.
fn look(w: Way, l: &Lot) -> dialog::What {
    if l.row.is_some() { dialog::What::Bought(l.id()) } else { dialog::What::Part(w, l.id()) }
}

// ---------------------------------------------------------------- rows

/// Room for a row of a card, `h` tall, inside its sides.
pub(crate) fn row(ui: &mut Ui, h: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    r.shrink2(vec2(15.0, 0.0))
}

/// What the pointer does over a row that can be pressed.
pub(crate) fn pressable(ui: &mut Ui, r: Rect, salt: impl std::hash::Hash + std::fmt::Debug, t: &Theme) -> egui::Response {
    let id: Id = ui.scope_id().with(salt);
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let h = widgets::hover_css(ui, &resp);
    ui.painter().rect_filled(r, cr(10.0), alpha(t.bg2, h));
    resp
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
