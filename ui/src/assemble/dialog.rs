//! What opens over the page: a part looked at closely, one that is made with its drawing and its
//! files, one that is bought with its sizes and where it goes (from the parts menu, too); and over
//! the Assembly tab, what an export writes.

use egui::emath::TSTransform;
use egui::{Align2, Color32, Context, CursorIcon, Id, LayerId, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use glam::Vec3;

use super::plan::{self, Lot, Plan, Way};
use super::sheet::{self, Large, Sheets};
use super::{Cx, beds, files, side};
use crate::app::App;
use crate::cells::{self, Cell};
use crate::data::ModelKind;
use crate::hardware::{Row, detail};
use crate::icons;
use crate::model_view::menu::grade;
use crate::model_view::{ORANGE, PEACH, UNITS, glide_at};
use crate::real::Build;
use crate::theme::{Theme, alpha, sans};
use crate::viewer::{Camera, RenderOpts, Renderer, View};
use crate::widgets::{self, IconBtn, MenuItem, Pill, SegOpt, ease, galley, galley_elide, galley_lh, galley_ls, put};

#[derive(Clone, Copy, PartialEq)]
pub enum What {
    /// Everything, or a group.
    Export(Option<Way>),
    /// A lot of a group.
    Part(Way, &'static str),
    /// Something bought, by its `Row::key`.
    Bought(&'static str),
}

pub struct Dialog {
    what: What,
    opened: f64,
    closing: Option<f64>,
    /// The part in 3D, and which it was last aimed at.
    view: View,
    aimed: Option<&'static str>,
    /// It was turned about: nobody needs telling that it can be.
    turned: bool,
    /// On its way back to how it was first seen: since when, and from where.
    back: Option<(f64, Camera)>,
    /// What the design buys, and the build that is of; and the one shown, in 3D.
    rows: (Option<ModelKind>, Vec<Row>),
    thing: Option<detail::Solid>,
    /// Its drawing, and what that is of.
    sheets: Option<(ModelKind, &'static str, Sheets)>,
    large: Option<Large>,
    /// In a narrow window: the drawing rather than the part.
    drawing: bool,
    /// The menu of files is up, or was when the button went down that closed it.
    menu: bool,
    held: bool,
    /// Asked for before there was anything to do it on (screenshot scenes).
    asked: Vec<(String, f32)>,
}

impl Dialog {
    pub fn new(what: What) -> Self {
        Self { what, opened: f64::NAN, closing: None, view: View::aimed(false), aimed: None, turned: false, back: None, rows: (None, vec![]), thing: None, sheets: None, large: None, drawing: false, menu: false, held: false, asked: vec![] }
    }

    /// `assembly:sheet=3` (the drawing opened up, that near), `assembly:page=2`, `assembly:drawing`,
    /// `assembly:turn=60`, `assembly:formats`.
    pub fn act(&mut self, what: &str, n: f32) {
        self.asked.push((what.to_string(), n));
    }
}

/// The menu of what a part can be exported as.
const FILES: &str = "part-files";
/// The menu of units, the Model tab's own by another name: that one may not be up to take the pick.
const UNIT_MENU: &str = "part-unit";

const WIDTH: f32 = 400.0;
const HEAD: f32 = 58.0;
const FOOT: f32 = 62.0;
const LINE: f32 = 45.0;
/// Under what a part's window shows, over its buttons.
const GAP: f32 = 16.0;

/// What an export is of, and what each comes as.
fn lines(plan: &Plan, of: Option<Way>, beds: usize, stl: bool) -> Vec<(&'static str, String)> {
    let mut out = vec![];
    for g in plan.groups.iter().filter(|g| of.is_none_or(|w| w == g.way)) {
        out.push((
            g.way.title(),
            match g.way {
                Way::Printed => format!("{beds} bed{} · {}", if beds == 1 { "" } else { "s" }, if stl { "STL" } else { "3MF" }),
                w => w.files().to_string(),
            },
        ));
    }
    if of.is_none() && plan.groups.iter().any(|g| g.way != Way::Hardware) {
        out.extend([("Whole assembly", "STEP".into()), ("Drawings", "PDF".into())]);
    }
    if of != Some(Way::Hardware) {
        out.push(if of.is_none() { ("Parts & hardware", "CSV".into()) } else { ("Parts list", "CSV".into()) });
    }
    out
}

/// What there is to say of a part; `sized`: its drawing does not.
fn about(b: &Build, w: Way, l: &Lot, sized: bool) -> Vec<Cell> {
    let (material, grade) = grade(&l.material);
    let of = [grade, l.thick.as_deref().unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let mut out = vec![
        Cell::new(material).icon(icons::LAYERS).sub(if of.is_empty() { "Material".into() } else { of }).tip(format!("Material: {}", l.stock())),
        Cell::new(w.title()).icon(w.icon()).sub("Process"),
        Cell::new(format!("{} {}", l.qty, if l.qty == 1 { "piece" } else { "pieces" })).icon(icons::BOXES).sub("Quantity"),
    ];
    if let Some(g) = weight(b, l.parts[0]) {
        let all = if l.qty > 1 { format!("Each, {} in all", ploceus_drawing::mass_text(g * l.qty as f64)) } else { "Weight".into() };
        out.push(Cell::new(ploceus_drawing::mass_text(g)).icon(icons::WEIGHT).sub(all).tip("Weight"));
    }
    if sized {
        out.push(Cell::new(files::size_text(l.size)).unit("mm").icon(icons::RULER).sub("Size"));
    }
    out
}

/// Grams; of a printed part, as it is printed.
fn weight(b: &Build, part: &str) -> Option<f64> {
    b.prints.iter().find(|p| p.part == part).and_then(|p| p.estimate.as_ref().map(|e| e.printed)).or_else(|| b.part(part)?.grams())
}

/// Something that makes a part hard to make: in a few words, what is wrong, and what to do.
struct Trouble {
    /// The design does not build for it.
    error: bool,
    title: String,
    says: String,
    fix: String,
}

/// What is wrong with a lot, once each, and the faces of its first part that are.
fn troubles(b: &Build, l: &Lot) -> (Vec<Trouble>, Vec<u32>) {
    let mut out: Vec<Trouble> = vec![];
    let mut faces = vec![];
    for m in b.makings.iter().filter(|m| l.parts.contains(&m.part.as_str())) {
        for f in &m.found {
            if m.part == l.parts[0] {
                faces.extend(crate::simulation::unmade_spot(b, m, f).into_iter().flat_map(|s| s.1.1));
            }
            // (Those that are the same have the same wrong with them.)
            if !out.iter().any(|t| t.title == f.title) {
                out.push(Trouble { error: false, title: f.title.into(), says: crate::simulation::spoken(&f.says), fix: crate::simulation::spoken(&f.fix) });
            }
        }
    }
    if let Some(p) = b.prints.iter().find(|p| p.part == l.parts[0] && p.analysis.support > 0.5) {
        let most = p.analysis.issues.iter().max_by(|x, y| x.area.total_cmp(&y.area)).map(|i| i.face.split(['.', '[']).next().unwrap_or_default().replace('_', " "));
        let mm2 = p.analysis.support;
        let mm2 = if mm2 < 10.0 { plan::num(mm2) } else { format!("{mm2:.0}") };
        out.push(Trouble { error: false, title: "Needs support to print".into(), says: format!("{mm2} mm²{}", most.map(|m| format!(", most of it under the {m}")).unwrap_or_default()), fix: String::new() });
    }
    (out, faces)
}

pub fn show(app: &mut App, ctx: &Context) {
    let picked = app.take_pick(FILES);
    let Some(mut d) = app.assemble.take() else { return };
    // The press that puts the menu away does nothing to the window under it.
    let was = std::mem::replace(&mut d.menu, app.menu.is_some());
    if ctx.input(|i| i.pointer.any_pressed()) || was {
        d.held = was;
    }
    if let What::Bought(key) = d.what {
        if bought(app, ctx, &mut d, key) {
            app.assemble = Some(d);
        } else {
            gone(app, d);
        }
        return;
    }
    let mut st = std::mem::take(&mut app.editor.assemble);
    let mut pictures = std::mem::take(&mut st.pictures);
    let mut order = None;
    let mut menu = None;
    let mut keep = true;
    if let (Some(s), Some(rs), Some(renderer)) = (&st.shown, app.rs.clone(), app.renderer.as_mut())
        && app.editor.tab == "assembly"
    {
        let one = st.one();
        let mut cx = Cx { t: widgets::theme(ctx), rs: rs.clone(), renderer, hardware: &mut app.editor.hardware, pictures: &mut pictures, s, one };
        let done = match d.what {
            What::Part(w, id) => match s.plan.group(w).and_then(|g| Some((g, g.lots.iter().position(|l| l.id() == id)?))) {
                Some((g, i)) => {
                    let formats = files::formats(&s.build, w, &g.lots[i].parts);
                    if let Some(f) = picked.and_then(|k| formats.get(k)) {
                        order = Some(files::Order::new(files::Want::Part(id, *f), s, &st.kept));
                    }
                    let done = made(ctx, &mut d, &mut cx, w, &g.lots, i);
                    if let Done::Files(at) = done {
                        menu = Some((at, formats));
                    }
                    done
                }
                // The design changed, and it is not there any more.
                None => Done::Gone,
            },
            What::Bought(_) => Done::Gone,
            What::Export(w) => {
                let beds = crate::assemble::plan::beds(&s.build, &s.plan, beds::size_of(s, &st.kept), one.is_some()).len();
                window(ctx, &mut d, &cx.t, &lines(&s.plan, w, beds, st.kept.stl))
            }
        };
        match done {
            Done::Open | Done::Files(_) | Done::Go(_) | Done::Units(_) | Done::Locate => {}
            Done::Gone => keep = false,
            Done::Export(w) => order = Some(files::Order::new(w.map_or(files::Want::All, files::Want::Group), s, &st.kept)),
        }
    } else {
        keep = false;
    }
    st.pictures = pictures;
    app.editor.assemble = st;
    if let Some((at, formats)) = menu {
        let items = formats.iter().map(|f| { let (name, icon, note) = f.about(); MenuItem::new(icon, name).note(note) }).collect();
        // (Over the button when there is no room under it.)
        let items: Vec<MenuItem> = items;
        let h = widgets::menu_height(&items);
        let y = if at.bottom() + 6.0 + h > ctx.content_rect().bottom() - 8.0 { at.top() - 6.0 - h } else { at.bottom() + 6.0 };
        app.open_custom_menu(ctx, FILES, items, pos2(at.right(), y), true);
    }
    if keep {
        app.assemble = Some(d);
    } else {
        gone(app, d);
    }
    if order.is_some() {
        super::run(app, ctx, order);
    }
}

/// Let go of what a window had on the GPU.
fn gone(app: &mut App, d: Dialog) {
    if let (Some(rs), Some(target)) = (&app.rs, &d.view.target) {
        super::free(rs, target);
    }
    if let Some(x) = d.thing {
        x.forget(app);
    }
}

enum Done {
    Open,
    Gone,
    Export(Option<Way>),
    /// Show the menu of files by this button.
    Files(Rect),
    /// Another of those it goes through.
    Go(usize),
    /// Show the menu of units here.
    Units(Pos2),
    /// Show where it goes on the model.
    Locate,
}

/// A window over the page, `size` big, that comes and goes as the rename dialog does. None once it
/// is gone; else what `add` says, and whether the page behind was clicked.
fn stage<R>(ctx: &Context, d: &mut Dialog, t: &Theme, size: Vec2, add: impl FnOnce(&mut Ui, Rect, &mut Dialog) -> R) -> Option<(R, bool)> {
    let now = ctx.input(|i| i.time);
    let first = d.opened.is_nan();
    if first {
        d.opened = now;
    }
    let (op, scale, dy) = match d.closing {
        Some(at) => {
            let k = widgets::play(ctx, at, 0.0, 0.16, ease);
            if k >= 1.0 {
                return None;
            }
            (1.0 - k, 1.0 - 0.02 * k, 0.0)
        }
        None => {
            let k = widgets::play(ctx, d.opened, 0.0, 0.26, ease);
            (k, 0.97 + 0.03 * k, 8.0 * (1.0 - k))
        }
    };
    let screen = ctx.content_rect();
    let mut behind = false;
    egui::Area::new(Id::NULL.with("assembly-backdrop")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
        crate::backdrop::modal_backdrop(ui.painter(), screen, t.scrim);
        behind |= r.clicked();
    });
    let rect = Rect::from_center_size(screen.center(), size);
    let layer = LayerId::new(Order::Foreground, Id::NULL.with("assembly-dialog"));
    let c = rect.center().to_vec2();
    ctx.set_transform_layer(layer, TSTransform::new(c - c * scale + vec2(0.0, dy), scale));
    if !d.menu && d.large.is_none() {
        ctx.move_to_top(layer);
    }
    let out = egui::Area::new(Id::NULL.with("assembly-dialog")).order(Order::Foreground).fixed_pos(rect.min).show(ctx, |ui: &mut Ui| {
        ui.set_opacity(op);
        ui.allocate_exact_size(rect.size(), Sense::click());
        widgets::card(ui.painter(), rect, 24.0, t.bg1, Some(t.line2), &t.shadow_lg());
        add(ui, rect, d)
    });
    Some((out.inner, behind))
}

/// Its title and its way out. Returns where the title's row is, and whether the way out was taken.
fn head(ui: &mut Ui, rect: Rect, title: &str, room: f32, t: &Theme) -> (f32, bool) {
    let y = rect.top() + 1.0 + HEAD / 2.0 + 1.0;
    let l = rect.left() + 24.0;
    let mut g = galley_ls(ui, title, sans(18.0, 680), t.text, -0.3 / 18.0);
    let most = rect.width() - 24.0 - 58.0 - room;
    if g.size().x > most {
        g = galley_elide(ui, title, sans(18.0, 680), t.text, most);
    }
    put(ui.painter(), pos2(l, y), Align2::LEFT_CENTER, g);
    let x = IconBtn::new(icons::X).icon_size(17.0).show(ui, pos2(rect.right() - 17.0 - 17.0, y), "assembly-close").on_hover_text("Close");
    (y, x.clicked())
}

/// Rows of what is what from `y` down. Returns where they end.
fn rows(ui: &Ui, l: f32, r: f32, mut y: f32, lines: &[(&str, String)], t: &Theme) -> f32 {
    let p = ui.painter();
    for (i, (name, what)) in lines.iter().enumerate() {
        if i > 0 {
            widgets::hline(p, l, r, y + 0.5, t.line);
        }
        let n = put(p, pos2(l, y + LINE / 2.0), Align2::LEFT_CENTER, galley(ui, *name, sans(13.0, 500), t.text2));
        put(p, pos2(r, y + LINE / 2.0), Align2::RIGHT_CENTER, galley_elide(ui, what, sans(13.0, 580), t.text, r - n.right() - 16.0));
        y += LINE;
    }
    y
}

fn window(ctx: &Context, d: &mut Dialog, t: &Theme, lines: &[(&str, String)]) -> Done {
    let screen = ctx.content_rect();
    let size = vec2(WIDTH.min(screen.width() - 32.0), HEAD + lines.len() as f32 * LINE + 10.0 + FOOT);
    let drawn = stage(ctx, d, t, size, |ui, rect, d| {
        let What::Export(w) = d.what else { return (Done::Open, false) };
        let title = match w {
            Some(Way::Printed) => "Export 3D printed parts".into(),
            Some(Way::Hardware) => "Export hardware".into(),
            Some(w) => format!("Export {} parts", w.title().to_lowercase()),
            None => "Export assembly".into(),
        };
        let (_, mut close) = head(ui, rect, &title, 0.0, t);
        rows(ui, rect.left() + 24.0, rect.right() - 24.0, rect.top() + HEAD, lines, t);
        let y = rect.bottom() - FOOT;
        widgets::hline(ui.painter(), rect.left(), rect.right(), y + 0.5, t.line);
        let y = y + FOOT / 2.0;
        let mut out = Done::Open;
        let ok = Pill::new(if w == Some(Way::Hardware) { "Export CSV" } else { "Export ZIP" }).icon(icons::DOWNLOAD).primary().show_at(ui, pos2(rect.right() - 24.0, y), Align2::RIGHT_CENTER);
        if ok.clicked() && d.closing.is_none() {
            out = Done::Export(w);
            close = true;
        }
        close |= Pill::new("Cancel").ghost().show_at(ui, pos2(ok.rect.left() - 8.0, y), Align2::RIGHT_CENTER).clicked();
        (out, close)
    });
    let Some(((out, close), behind)) = drawn else { return Done::Gone };
    leave(ctx, d, close || behind);
    out
}

/// Close it, or on `Esc`.
fn leave(ctx: &Context, d: &mut Dialog, close: bool) {
    let esc = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if (close || esc) && !d.held && d.closing.is_none() {
        d.closing = Some(ctx.input(|i| i.time));
        ctx.request_repaint();
    }
}

/// What a part's window shows, of one that is made or one that is bought.
struct Part {
    id: &'static str,
    name: String,
    /// Which it is, of how many to go through.
    at: usize,
    of: usize,
    facts: Vec<Cell>,
    wrong: Vec<Trouble>,
    /// It can be turned about in 3D.
    solid: bool,
    /// Sizes from a catalogue, and where those are from: what a bought part has for a drawing.
    sizes: Vec<Cell>,
    from: Option<(Cell, Option<String>)>,
    unit: usize,
    main: Main,
}

/// The button beside Done.
#[derive(PartialEq)]
enum Main {
    None,
    Files,
    Locate,
}

/// One of a group's lots.
fn made(ctx: &Context, d: &mut Dialog, cx: &mut Cx, w: Way, lots: &[Lot], i: usize) -> Done {
    let t = cx.t.clone();
    let lot = &lots[i];
    let id = lot.id();
    let b = cx.s.build.clone();
    if d.sheets.as_ref().is_none_or(|s| (s.0, s.1) != (cx.s.of, id)) {
        let page = d.sheets.take().filter(|s| s.1 == id).map_or(0, |s| s.2.page);
        let mut s = Sheets::start(ctx, &b, &lot.name, &lot.parts);
        s.page = page;
        d.sheets = Some((cx.s.of, id, s));
    }
    let mut sheets = d.sheets.take().expect("just made");
    sheets.2.poll(ctx.input(|i| i.time));
    let (wrong, faces) = troubles(&b, lot);
    let main = if files::formats(&b, w, &lot.parts).is_empty() { Main::None } else { Main::Files };
    let part = Part {
        id,
        name: lot.name.clone(),
        at: i,
        of: lots.len(),
        facts: about(&b, w, lot, sheets.2.none()),
        wrong,
        solid: true,
        sizes: vec![],
        from: None,
        unit: 0,
        main,
    };
    let done = part_window(ctx, d, &t, part, Some(&mut sheets.2), &mut |ui, d, r| {
        let Some(p) = cx.s.kit.build.part(lot.parts[0]) else { return };
        let lit = |c: Color32, k: f32| if faces.is_empty() { vec![] } else { vec![(p.name, faces.clone(), c, k)] };
        let o = RenderOpts {
            hidden: cx.s.kit.build.parts.iter().map(|p| p.name).filter(|n| *n != p.name).collect(),
            tints: cx.one_of(w).map(|c| (p.name, c, 1.0)).into_iter().collect(),
            glows: lit(PEACH, 0.7),
            outlines: lit(ORANGE, 0.9),
            ..Default::default()
        };
        solid(ui, d, (&cx.rs, cx.renderer), r, id, (cx.s.kit.kind, cx.s.theme, p, side(p)), o, &t);
    });
    d.sheets = Some(sheets);
    if let Done::Go(k) = done {
        d.what = What::Part(w, lots[k].id());
        ctx.request_repaint();
    }
    done
}

/// Something bought, by its `Row::key`. False once its window is gone.
fn bought(app: &mut App, ctx: &Context, d: &mut Dialog, key: &str) -> bool {
    let t = widgets::theme(ctx);
    let now = ctx.input(|i| i.time);
    if let Some(i) = app.take_pick(UNIT_MENU) {
        app.editor.model.unit = i;
    }
    // (While the design is built again, as it was.)
    let kind = app.current().map(|p| p.model);
    if d.rows.0 != kind
        && let Some(b) = kind.and_then(crate::real::get)
    {
        d.rows = (kind, crate::hardware::bought(&b));
    }
    let Some(i) = d.rows.1.iter().position(|r| r.key == key) else { return false };
    let row = d.rows.1[i].clone();
    if d.thing.as_ref().is_none_or(|x| x.key != row.key) {
        if let Some(x) = d.thing.take() {
            x.forget(app);
        }
        d.thing = Some(detail::Solid::start(ctx, &row));
    }
    let mut thing = d.thing.take().expect("just made");
    thing.poll(now);
    let unit = app.editor.model.unit;
    let part = Part {
        id: row.key,
        name: detail::title(&row),
        at: i,
        of: d.rows.1.len(),
        facts: detail::facts(&row),
        wrong: detail::problems(&row).into_iter().map(|(error, title, fix)| Trouble { error, title, says: String::new(), fix }).collect(),
        solid: thing.any(),
        sizes: detail::sizes(&row, unit),
        from: detail::from(&row),
        unit,
        main: if row.placed { Main::Locate } else { Main::None },
    };
    let (rs, renderer) = (app.rs.clone(), &mut app.renderer);
    let done = part_window(ctx, d, &t, part, None, &mut |ui, d, r| {
        ui.painter().rect_filled(r, crate::widgets::cr(ROUND), t.tile);
        let k = match (&thing.made, &rs, renderer.as_mut()) {
            (Some((kind, b)), Some(rs), Some(renderer)) => {
                let k = widgets::play(ctx, thing.since, 0.0, 0.2, ease);
                let mut c = widgets::child(ui, r, "bought");
                c.multiply_opacity(k);
                let p = &b.parts[0];
                solid(&mut c, d, (rs, renderer), r, row.key, (*kind, crate::models::DEFAULT_COLOR, p, detail::side(p)), Default::default(), &t);
                k
            }
            _ => 0.0,
        };
        if k == 0.0 {
            corners(ui, r, &t);
            // (Most are there before it would be seen.)
            if now - thing.since > 0.25 {
                widgets::spinner(ui, r.center(), 20.0, t.muted);
            }
            ctx.request_repaint();
        }
    });
    d.thing = Some(thing);
    match done {
        Done::Gone => return false,
        Done::Go(k) => {
            d.what = What::Bought(d.rows.1[k].key);
            ctx.request_repaint();
        }
        Done::Units(at) => {
            let items = UNITS.iter().enumerate().map(|(i, u)| MenuItem::plain(format!("{} ({})", u.1, u.0)).checked(i == unit)).collect();
            app.open_custom_menu(ctx, UNIT_MENU, items, at, true);
        }
        Done::Locate => {
            let b = d.rows.0.and_then(crate::real::get);
            let placed = |i: &usize| b.as_ref().and_then(|b| b.hardware.get(*i)).is_some_and(|h| !h.line.placed.is_empty());
            crate::hardware::locate(app, row.lines.iter().copied().find(placed).unwrap_or(row.line));
        }
        _ => {}
    }
    true
}

/// What a list of sizes takes, laid out.
struct Listed {
    sizes: cells::Laid,
    from: Option<cells::Laid>,
    height: f32,
}

/// The window's own column: the part, and what there is to know of it. And the one beside it: its
/// drawing, or a bought one's sizes.
const SIDE: f32 = 316.0;
const SIZES: f32 = 360.0;
/// Over a list of sizes, and over where they are from.
const TITLE: f32 = 28.0;

/// A part turned about in 3D, what there is to know of it, and beside that its drawing or its
/// sizes. `solid` draws it where it goes.
fn part_window(ctx: &Context, d: &mut Dialog, t: &Theme, x: Part, mut sheets: Option<&mut Sheets>, solid: &mut dyn FnMut(&mut Ui, &mut Dialog, Rect)) -> Done {
    let now = ctx.input(|i| i.time);
    let bare = sheets.as_ref().is_none_or(|s| s.none());
    let listed = !x.sizes.is_empty() || x.from.is_some();

    // Beside its drawing or its sizes, or in a narrow window the one or the other, or one over
    // the other.
    let screen = ctx.content_rect();
    let room = screen.size() - vec2(40.0, 40.0);
    let both = 48.0 + SIDE + 24.0 + SIZES;
    let wide = if bare { listed && room.x >= both } else { screen.width() >= 860.0 };
    let width = match (wide, bare) {
        (true, true) => both,
        (true, false) => room.x.min(1140.0),
        (false, true) => room.x.min(if listed { 540.0 } else { WIDTH }),
        (false, false) => room.x.min(540.0),
    };
    let tabs = if wide || bare { 0.0 } else { 46.0 };
    let side_w = if wide { SIDE } else { width - 48.0 };
    let sheet_w = if !wide { side_w } else if bare { SIZES } else { width - 48.0 - side_w - 20.0 };
    let (laid, list, cards) = {
        let w = side_w - 24.0;
        let lay = |ui: &Ui| {
            let list = listed.then(|| {
                let sizes = cells::lay(ui, sheet_w, &x.sizes);
                let from = x.from.as_ref().map(|f| cells::lay(ui, sheet_w - LINK, std::slice::from_ref(&f.0)));
                let height = if x.sizes.is_empty() { 0.0 } else { TITLE + sizes.height } + from.as_ref().map_or(0.0, |f| 16.0 + TITLE + f.height);
                Listed { sizes, from, height }
            });
            let cards = x.wrong.iter().map(|x| {
                // (All of it, where there is nothing under it to say the rest.)
                let title = galley_lh(ui, &x.title, sans(13.0, 620), t.text, w - 22.0, 17.0, if x.says.is_empty() { usize::MAX } else { 2 });
                let says = (!x.says.is_empty()).then(|| galley_lh(ui, &x.says, sans(12.5, 450), t.text2, w, 17.0, 8));
                let fix = (!x.fix.is_empty()).then(|| galley_lh(ui, &x.fix, sans(12.5, 560), t.text, w, 17.0, 6));
                let under = |g: &Option<std::sync::Arc<egui::Galley>>, gap: f32| g.as_ref().map_or(0.0, |g| g.size().y + gap);
                let h = 12.0 + title.size().y + under(&says, 5.0) + under(&fix, 6.0) + 12.0;
                (x.error, title, says, fix, h)
            }).collect::<Vec<_>>();
            (cells::lay(ui, side_w, &x.facts), list, cards)
        };
        egui::Area::new(Id::NULL.with("assembly-measure")).order(Order::Background).interactable(false).fixed_pos(screen.min).show(ctx, |ui| lay(ui)).inner
    };
    let below = list.as_ref().filter(|_| !wide).map_or(0.0, |l| 16.0 + l.height);
    let told = laid.height + cards.iter().map(|c| c.4 + 10.0).sum::<f32>() + below;
    let tall = room.y - HEAD - tabs - FOOT - GAP;
    let (body, picture) = if !x.solid {
        let body = told.max(list.as_ref().filter(|_| wide).map_or(0.0, |l| l.height.min(LONG)));
        (body.min(tall), 0.0)
    } else if wide {
        let whole = match &list {
            Some(l) => l.height.min(LONG).max(told + 206.0),
            None => sheet_w / sheet::aspect(),
        };
        let body = whole.max(laid.height + 230.0).min(tall);
        (body, (body - told - 6.0).max((body * 0.45).min(170.0)))
    } else {
        let p = if bare { 224.0 } else { sheet_w / sheet::aspect() }.min(tall * 0.6);
        ((p + 6.0 + told).min(tall), p)
    };
    let ready = sheets.as_ref().is_some_and(|s| !s.working());
    for (what, n) in std::mem::take(&mut d.asked) {
        match (what.as_str(), &mut sheets) {
            ("drawing", _) => d.drawing = true,
            ("turn", _) if d.aimed == Some(x.id) => {
                d.view.cam.yaw += n.to_radians();
                d.turned = true;
            }
            ("page", Some(s)) if ready => s.page = (n as usize).max(1) - 1,
            ("sheet", Some(_)) if ready => {
                let mut l = Large::new();
                l.go(n.max(1.0), if n > 1.0 { vec2(-40.0, -10.0) } else { Vec2::ZERO });
                d.large = Some(l);
            }
            ("turn", _) | ("page" | "sheet" | "formats", Some(_)) => d.asked.push((what, n)),
            _ => {}
        }
    }

    let mut go = None;
    let mut at_sheet = None;
    let drawn = stage(ctx, d, t, vec2(width, HEAD + tabs + body + GAP + FOOT), |ui, rect, d| {
        let mut out = Done::Open;
        let (l, r) = (rect.left() + 24.0, rect.right() - 24.0);
        let (y, mut close) = head(ui, rect, &x.name, if x.of > 1 { 90.0 } else { 0.0 }, t);
        if x.of > 1 {
            // Through the group, in the order it is listed.
            let at = rect.right() - 34.0 - 46.0;
            if IconBtn::new(icons::ARROW_RIGHT).icon_size(17.0).enabled(x.at + 1 < x.of).show(ui, pos2(at, y), "part-next").on_hover_text("Next part").clicked() {
                go = Some(x.at + 1);
            }
            if IconBtn::new(icons::ARROW_LEFT).icon_size(17.0).enabled(x.at > 0).show(ui, pos2(at - 36.0, y), "part-back").on_hover_text("Previous part").clicked() {
                go = Some(x.at - 1);
            }
        }
        let mut top = rect.top() + HEAD;
        if tabs > 0.0 {
            let mut sel = d.drawing as usize;
            widgets::segmented(ui, pos2(rect.center().x, top + 2.0), Align2::CENTER_TOP, "part-shown", &[SegOpt::both(icons::BOX, "Model"), SegOpt::both(icons::RULER, "Drawing")], &mut sel, true);
            d.drawing = sel == 1;
            top += tabs;
        }
        let tile = Rect::from_min_size(pos2(l, top), vec2(side_w, picture));
        let pane = if wide { Rect::from_min_max(pos2(r - sheet_w, top), pos2(r, top + body)) } else { tile };
        if x.solid && (wide || !d.drawing || bare) {
            solid(ui, d, tile);
        }
        if let Some(sheets) = sheets.as_mut().filter(|_| !bare && (wide || d.drawing)) {
            at_sheet = Some(pane);
            if sheet::small(ui, pane, sheets, t) && d.closing.is_none() {
                d.large = Some(Large::new());
            }
        }
        // ---- what there is to know
        let scroll = |ui: &mut Ui, area: Rect, key: &str, h: f32, add: &mut dyn FnMut(&mut Ui, Pos2)| {
            let mut c = widgets::child(ui, area.with_max_x(area.right() + 10.0), key);
            c.style_mut().spacing.item_spacing = Vec2::ZERO;
            egui::ScrollArea::vertical().id_salt((key, x.id)).auto_shrink([false, false]).show(&mut c, |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(area.width(), h), Sense::hover());
                add(ui, r.min);
            });
        };
        let mut units = None;
        let under = if x.solid { tile.bottom() + 6.0 } else { top };
        scroll(ui, Rect::from_min_max(pos2(l, under), pos2(l + side_w, top + body)), "part-about", told, &mut |ui, at| {
            // (What is wrong first: it is not to be scrolled to.)
            let mut y = at.y;
            for (error, title, says, fix, h) in &cards {
                let card = Rect::from_min_size(pos2(at.x, y + 5.0), vec2(side_w, *h));
                let p = ui.painter();
                p.rect(card, 12.0, alpha(t.bg2, 0.6), Stroke::new(1.0, t.line), StrokeKind::Inside);
                let (icon, ink) = if *error { (icons::CIRCLE_X, t.bad) } else { (icons::TRIANGLE_ALERT, t.warn) };
                icons::paint(p, icon, card.min + vec2(19.0, 20.5), 14.0, ink);
                let mut at = card.min + vec2(12.0, 12.0);
                at.y = put(p, at + vec2(22.0, 0.0), Align2::LEFT_TOP, title.clone()).bottom();
                if let Some(s) = says {
                    at.y = put(p, at + vec2(0.0, 5.0), Align2::LEFT_TOP, s.clone()).bottom();
                }
                if let Some(f) = fix {
                    put(p, at + vec2(0.0, 6.0), Align2::LEFT_TOP, f.clone());
                }
                y += h + 10.0;
            }
            cells::paint(ui, pos2(at.x, y), side_w, &x.facts, &laid, t);
            y += laid.height;
            if let Some(s) = list.as_ref().filter(|_| !wide) {
                widgets::hline(ui.painter(), at.x, at.x + side_w, y, t.line);
                units = sizes(ui, pos2(at.x, y + 16.0), side_w, &x, s, t);
            }
        });
        if let Some(s) = list.as_ref().filter(|_| wide) {
            scroll(ui, pane, "part-sizes", s.height, &mut |ui, at| units = sizes(ui, at, sheet_w, &x, s, t));
        }
        if let Some(at) = units.filter(|_| !d.held) {
            out = Done::Units(at);
        }
        // ---- its files or its place, and done
        let y = rect.bottom() - FOOT;
        widgets::hline(ui.painter(), rect.left(), rect.right(), y + 0.5, t.line);
        let y = y + FOOT / 2.0;
        // (With neither there is only the one button.)
        let (mut done, mut right) = (Pill::new("Done").primary(), r);
        match x.main {
            Main::None => {}
            Main::Files => {
                done = Pill::new("Done").ghost();
                let mut ex = Pill::new("Export").icon(icons::DOWNLOAD).icon_right(icons::CHEVRON_DOWN).primary();
                // (Its arrow turns over while the menu is up.)
                ex.icon_right_rot = std::f32::consts::PI * widgets::anim(ui, Id::NULL.with("part-files-arrow"), d.menu, 0.2);
                let ex = ex.show_at(ui, pos2(r, y), Align2::RIGHT_CENTER);
                right = ex.rect.left() - 8.0;
                let asked = d.asked.iter().position(|a| a.0 == "formats").filter(|_| now > d.opened + 0.4).map(|k| d.asked.remove(k)).is_some();
                if ex.clicked() && !d.held || asked {
                    out = Done::Files(ex.rect);
                }
            }
            Main::Locate => {
                done = Pill::new("Done").ghost();
                let show = Pill::new("Show on model").icon(icons::BOX).primary().show_at(ui, pos2(r, y), Align2::RIGHT_CENTER);
                right = show.rect.left() - 8.0;
                if show.clicked() && !d.held && d.closing.is_none() {
                    out = Done::Locate;
                    close = true;
                }
            }
        }
        close |= done.show_at(ui, pos2(right, y), Align2::RIGHT_CENTER).clicked();
        (out, close)
    });
    let Some(((out, close), behind)) = drawn else { return Done::Gone };
    if let Some((mut large, sheets)) = sheets.and_then(|s| Some((d.large.take()?, s))) {
        let from = at_sheet.unwrap_or(Rect::from_center_size(screen.center(), vec2(300.0, 210.0)));
        if sheets.working() || large.show(ctx, sheets, &x.name, from, t) {
            d.large = Some(large);
        }
    } else if !d.menu {
        if !d.held {
            for (key, to) in [(egui::Key::ArrowLeft, x.at.checked_sub(1)), (egui::Key::ArrowRight, Some(x.at + 1).filter(|k| *k < x.of))] {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                    go = go.or(to);
                }
            }
        }
        leave(ctx, d, close || behind);
    }
    go.map_or(out, Done::Go)
}

/// Room at the end of a link for its arrow.
const LINK: f32 = 26.0;
/// A list of sizes is no taller than this before it scrolls.
const LONG: f32 = 470.0;

/// A bought part's sizes and where they are from. Where to open the menu of units, when asked to.
fn sizes(ui: &mut Ui, at: Pos2, w: f32, x: &Part, laid: &Listed, t: &Theme) -> Option<Pos2> {
    let title = |ui: &Ui, y: f32, text: &str| put(ui.painter(), pos2(at.x, y + 9.0), Align2::LEFT_CENTER, galley(ui, text, sans(13.0, 620), t.text));
    let mut y = at.y;
    let mut out = None;
    if !x.sizes.is_empty() {
        title(ui, y, "Dimensions");
        let g = galley(ui, UNITS[x.unit].0, sans(12.5, 560), t.text2);
        let b = Rect::from_min_max(pos2(at.x + w - g.size().x - 30.0, y - 2.0), pos2(at.x + w, y + 22.0));
        let resp = widgets::click_area(ui, b, "unit").on_hover_text("Units");
        let hv = widgets::hover_css(ui, &resp);
        ui.painter().rect_filled(b, 8.0, alpha(t.accent_bg, hv));
        put(ui.painter(), pos2(b.left() + 8.0, y + 9.0), Align2::LEFT_CENTER, g);
        icons::paint(ui.painter(), icons::CHEVRON_DOWN, pos2(b.right() - 13.0, y + 9.0), 12.0, t.muted);
        if resp.clicked() {
            out = Some(pos2(b.right(), b.bottom() + 6.0));
        }
        cells::paint(ui, pos2(at.x, y + TITLE), w, &x.sizes, &laid.sizes, t);
        y += TITLE + laid.sizes.height;
    }
    if let (Some((cell, url)), Some(laid)) = (&x.from, &laid.from) {
        if !x.sizes.is_empty() {
            widgets::hline(ui.painter(), at.x, at.x + w, y, t.line);
        }
        y += 16.0;
        title(ui, y, "Sizes from");
        let card = cells::paint(ui, pos2(at.x, y + TITLE), w - LINK, std::slice::from_ref(cell), laid, t)[0].with_max_x(at.x + w);
        if let Some(u) = url {
            icons::paint(ui.painter(), icons::ARROW_UP_RIGHT, pos2(card.right() - 8.0, card.center().y), 14.0, t.muted);
            if widgets::click_area(ui, card, "source").on_hover_text(u).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(u));
            }
        }
    }
    out
}

/// A part by itself in `r`, to turn about: its model, that one's colour, the part and where it is
/// first seen from.
#[allow(clippy::too_many_arguments)]
fn solid(ui: &mut Ui, d: &mut Dialog, (rs, renderer): (&egui_wgpu::RenderState, &mut Renderer), r: Rect, id: &'static str, (kind, theme, p, from): (ModelKind, Color32, &crate::real::Part, Vec3), o: RenderOpts, t: &Theme) {
    let ctx = ui.ctx().clone();
    let resp = ui.interact(r, ui.scope_id().with("part-solid"), Sense::click_and_drag());
    let over = widgets::child(ui, r, "part-solid-over");
    let mut aim = Camera::from_dir(from);
    // (Over the line that says it turns.)
    let free = Rect::from_min_max(pos2(26.0, 24.0), pos2(r.width() - 26.0, r.height() - 48.0));
    aim.frame_near(&plan::extremes(p, aim.dir()), r.size(), free, 20.0);
    if d.aimed != Some(id) {
        d.aimed = Some(id);
        d.view.stop_tween();
        d.view.cam = aim;
        d.back = None;
    }
    // Back to how it was, not at a jump.
    if let Some((since, was)) = d.back {
        let k = widgets::play(&ctx, since, 0.0, 0.3, |k| k);
        d.view.cam = glide_at(&was, &aim, k);
        if k >= 1.0 || resp.drag_started() {
            d.back = None;
        }
    }
    let o = RenderOpts { background: Some(t.tile), dark: t.dark, pixels: ctx.pixels_per_point(), ..o };
    d.view.show(ui, renderer, rs, r, &resp, kind, theme, o);
    corners(ui, r, t);
    if resp.dragged() || resp.is_pointer_button_down_on() {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::Grab);
    }
    d.turned |= resp.dragged();
    // What can be done here, until it is; and from then on the way back.
    let mut over = over;
    if let Some(k) = widgets::transition(&ctx, ui.scope_id().with("turn-hint"), !d.turned, 0.2, widgets::cubic_out) {
        let mut c = widgets::child(&mut over, r, "turn-hint");
        c.multiply_opacity(k);
        let g = galley(&c, "Drag to rotate", sans(12.0, 540), t.text2);
        let b = Rect::from_center_size(pos2(r.center().x, r.bottom() - 25.0), vec2(g.size().x + 43.0, 28.0));
        let p = c.painter();
        p.rect(b, 14.0, t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
        icons::paint(p, icons::ROTATE3D, pos2(b.left() + 18.0, b.center().y), 14.0, t.text2);
        put(p, pos2(b.left() + 30.0, b.center().y), Align2::LEFT_CENTER, g);
    }
    let cam = d.view.cam;
    let away = d.back.is_none() && ((cam.yaw - aim.yaw).abs() > 1e-3 || (cam.pitch - aim.pitch).abs() > 1e-3 || (cam.dist / aim.dist - 1.0).abs() > 1e-3 || cam.target.distance(aim.target) > 1e-3 * aim.dist);
    if let Some(k) = widgets::transition(&ctx, ui.scope_id().with("turn-back"), away, 0.2, widgets::cubic_out) {
        let mut c = widgets::child(&mut over, r, "turn-back");
        c.multiply_opacity(k);
        let at = pos2(r.right() - 24.0, r.top() + 24.0);
        let hit = IconBtn::new(icons::ROTATE_CCW).icon_size(14.0).bg(t.surface).hover_bg(t.bg2).show(&mut c, at, "part-reset").on_hover_text("Reset view").clicked();
        if away && (hit || resp.double_clicked()) {
            d.view.stop_tween();
            d.back = Some((ctx.input(|i| i.time), cam));
        }
    }
}

/// How round the picture's corners are.
const ROUND: f32 = 16.0;

/// Round off the picture in `r`: its corners in the window's colour, and a line round it.
fn corners(ui: &Ui, r: Rect, t: &Theme) {
    let p = ui.painter();
    for (corner, sx, sy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.right_bottom(), -1.0, -1.0), (r.left_bottom(), 1.0, -1.0)] {
        let c = corner + vec2(sx, sy) * ROUND;
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(corner - vec2(sx, sy), t.bg1);
        for i in 0..=12 {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / 12.0;
            mesh.colored_vertex(c - vec2(sx * a.cos(), sy * a.sin()) * (ROUND + 0.4), t.bg1);
            if i > 0 {
                mesh.add_triangle(0, i, i + 1);
            }
        }
        p.add(mesh);
    }
    p.rect_stroke(r, ROUND, Stroke::new(1.0, t.line), StrokeKind::Inside);
}
