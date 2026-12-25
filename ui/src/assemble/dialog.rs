//! What opens over the Assembly tab: a part looked at closely, with its drawing and its files, and
//! what an export writes.

use egui::emath::TSTransform;
use egui::{Align2, Color32, Context, CursorIcon, Id, LayerId, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::plan::{self, Lot, Plan, Way};
use super::sheet::{self, Large, Sheets};
use super::{Cx, beds, files, side};
use crate::app::App;
use crate::cells::{self, Cell};
use crate::data::ModelKind;
use crate::icons;
use crate::model_view::menu::grade;
use crate::model_view::{ORANGE, PEACH};
use crate::real::Build;
use crate::theme::{Theme, alpha, sans};
use crate::viewer::{Camera, RenderOpts, View};
use crate::widgets::{self, IconBtn, MenuItem, Pill, SegOpt, ease, galley, galley_elide, galley_lh, galley_ls, put};

#[derive(Clone, Copy, PartialEq)]
pub enum What {
    /// Everything, or a group.
    Export(Option<Way>),
    /// A lot of a group.
    Part(Way, &'static str),
}

pub struct Dialog {
    what: What,
    opened: f64,
    closing: Option<f64>,
    /// The part in 3D, and which it was last aimed at.
    view: View,
    aimed: Option<&'static str>,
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
        Self { what, opened: f64::NAN, closing: None, view: View::aimed(false), aimed: None, sheets: None, large: None, drawing: false, menu: false, held: false, asked: vec![] }
    }

    /// `assembly:sheet=3` (the drawing opened up, that near), `assembly:page=2`, `assembly:drawing`,
    /// `assembly:turn=60`, `assembly:formats`.
    pub fn act(&mut self, what: &str, n: f32) {
        self.asked.push((what.to_string(), n));
    }
}

/// The menu of what a part can be exported as.
const FILES: &str = "part-files";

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
                out.push(Trouble { title: f.title.into(), says: crate::simulation::spoken(&f.says), fix: crate::simulation::spoken(&f.fix) });
            }
        }
    }
    if let Some(p) = b.prints.iter().find(|p| p.part == l.parts[0] && p.analysis.support > 0.5) {
        let most = p.analysis.issues.iter().max_by(|x, y| x.area.total_cmp(&y.area)).map(|i| i.face.split(['.', '[']).next().unwrap_or_default().replace('_', " "));
        let mm2 = p.analysis.support;
        let mm2 = if mm2 < 10.0 { plan::num(mm2) } else { format!("{mm2:.0}") };
        out.push(Trouble { title: "Needs support to print".into(), says: format!("{mm2} mm²{}", most.map(|m| format!(", most of it under the {m}")).unwrap_or_default()), fix: String::new() });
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
                    let done = part_window(ctx, &mut d, &mut cx, w, &g.lots, i);
                    if let Done::Files(at) = done {
                        menu = Some((at, formats));
                    }
                    done
                }
                // The design changed, and it is not there any more.
                None => Done::Gone,
            },
            What::Export(w) => {
                let beds = crate::assemble::plan::beds(&s.build, &s.plan, beds::size_of(s, &st.kept), one.is_some()).len();
                window(ctx, &mut d, &cx.t, &lines(&s.plan, w, beds, st.kept.stl))
            }
        };
        match done {
            Done::Open | Done::Files(_) => {}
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
    } else if let (Some(rs), Some(target)) = (&app.rs, &d.view.target) {
        super::free(rs, target);
    }
    if order.is_some() {
        super::run(app, ctx, order);
    }
}

enum Done {
    Open,
    Gone,
    Export(Option<Way>),
    /// Show the menu of files by this button.
    Files(Rect),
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

/// One of a group's lots: turned about in 3D, its drawing beside it, what there is to know of it,
/// and its files.
fn part_window(ctx: &Context, d: &mut Dialog, cx: &mut Cx, w: Way, lots: &[Lot], i: usize) -> Done {
    let t = cx.t.clone();
    let lot = &lots[i];
    let id = lot.id();
    let b = cx.s.build.clone();
    let now = ctx.input(|i| i.time);
    if d.sheets.as_ref().is_none_or(|s| (s.0, s.1) != (cx.s.of, id)) {
        let page = d.sheets.take().filter(|s| s.1 == id).map_or(0, |s| s.2.page);
        let mut s = Sheets::start(ctx, &b, &lot.name, &lot.parts);
        s.page = page;
        d.sheets = Some((cx.s.of, id, s));
    }
    let mut sheets = d.sheets.take().expect("just made");
    sheets.2.poll(now);
    let bare = sheets.2.none();
    let (wrong, faces) = troubles(&b, lot);
    let facts = about(&b, w, lot, bare);

    // Beside its drawing, or in a narrow window one or the other.
    let screen = ctx.content_rect();
    let room = screen.size() - vec2(40.0, 40.0);
    let wide = !bare && screen.width() >= 860.0;
    let width = if wide { room.x.min(1140.0) } else { room.x.min(if bare { WIDTH } else { 540.0 }) };
    let tabs = if wide || bare { 0.0 } else { 46.0 };
    let side_w = if wide { 316.0 } else { width - 48.0 };
    let sheet_w = if wide { width - 48.0 - side_w - 20.0 } else { side_w };
    let (laid, cards) = {
        let w = side_w - 24.0;
        let lay = |ui: &Ui| (cells::lay(ui, side_w, &facts), wrong.iter().map(|x| {
            let title = galley_lh(ui, &x.title, sans(13.0, 620), t.text, w - 22.0, 17.0, 2);
            let says = galley_lh(ui, &x.says, sans(12.5, 450), t.text2, w, 17.0, 8);
            let fix = (!x.fix.is_empty()).then(|| galley_lh(ui, &x.fix, sans(12.5, 560), t.text, w, 17.0, 6));
            let h = 12.0 + title.size().y + 5.0 + says.size().y + fix.as_ref().map_or(0.0, |f| f.size().y + 6.0) + 12.0;
            (title, says, fix, h)
        }).collect::<Vec<_>>());
        egui::Area::new(Id::NULL.with("assembly-measure")).order(Order::Background).interactable(false).fixed_pos(screen.min).show(ctx, |ui| lay(ui)).inner
    };
    let told = laid.height + cards.iter().map(|c| c.3 + 10.0).sum::<f32>();
    let tall = room.y - HEAD - tabs - FOOT - GAP;
    let (body, picture) = if wide {
        let body = (sheet_w / sheet::aspect()).max(laid.height + 230.0).min(tall);
        (body, (body - told - 6.0).max((body * 0.45).min(170.0)))
    } else {
        let p = if bare { 224.0 } else { sheet_w / sheet::aspect() }.min(tall * 0.6);
        ((p + 6.0 + told).min(tall), p)
    };
    let formats = files::formats(&b, w, &lot.parts);
    for (what, n) in std::mem::take(&mut d.asked) {
        match what.as_str() {
            "drawing" => d.drawing = true,
            "turn" if d.aimed.is_some() => d.view.cam.yaw += n.to_radians(),
            "page" if !sheets.2.working() => sheets.2.page = (n as usize).max(1) - 1,
            "sheet" if !sheets.2.working() => {
                let mut l = Large::new();
                l.go(n.max(1.0), if n > 1.0 { vec2(-40.0, -10.0) } else { Vec2::ZERO });
                d.large = Some(l);
            }
            "turn" | "page" | "sheet" | "formats" => d.asked.push((what, n)),
            _ => {}
        }
    }

    let mut go = None;
    let mut at_sheet = None;
    let drawn = stage(ctx, d, &t, vec2(width, HEAD + tabs + body + GAP + FOOT), |ui, rect, d| {
        let mut out = Done::Open;
        let (l, r) = (rect.left() + 24.0, rect.right() - 24.0);
        let (y, mut close) = head(ui, rect, &lot.name, if lots.len() > 1 { 90.0 } else { 0.0 }, &t);
        if lots.len() > 1 {
            // Through the group, in the order it is listed.
            let x = rect.right() - 34.0 - 46.0;
            if IconBtn::new(icons::ARROW_RIGHT).icon_size(17.0).enabled(i + 1 < lots.len()).show(ui, pos2(x, y), "part-next").on_hover_text("Next part").clicked() {
                go = Some(i + 1);
            }
            if IconBtn::new(icons::ARROW_LEFT).icon_size(17.0).enabled(i > 0).show(ui, pos2(x - 36.0, y), "part-back").on_hover_text("Previous part").clicked() {
                go = Some(i - 1);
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
        let pane = if wide { Rect::from_min_size(pos2(l + side_w + 20.0, top), vec2(sheet_w, body)) } else { tile };
        if wide || !d.drawing || bare {
            solid(ui, d, cx, lot, w, tile, &faces);
        }
        if !bare && (wide || d.drawing) {
            at_sheet = Some(pane);
            if sheet::small(ui, pane, &mut sheets.2, &t) && d.closing.is_none() {
                d.large = Some(Large::new());
            }
        }
        // ---- what there is to know
        let area = Rect::from_min_max(pos2(l, tile.bottom() + 6.0), pos2(l + side_w, top + body));
        let mut c = widgets::child(ui, area.with_max_x(area.right() + 10.0), "about");
        c.style_mut().spacing.item_spacing = Vec2::ZERO;
        egui::ScrollArea::vertical().id_salt(("part-about", id)).auto_shrink([false, false]).show(&mut c, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(side_w, told), Sense::hover());
            cells::paint(ui, r.min, side_w, &facts, &laid, &t);
            let mut y = r.top() + laid.height;
            for (title, says, fix, h) in cards {
                let card = Rect::from_min_size(pos2(r.left(), y + 5.0), vec2(side_w, h));
                let p = ui.painter();
                p.rect(card, 12.0, alpha(t.bg2, 0.6), Stroke::new(1.0, t.line), StrokeKind::Inside);
                icons::paint(p, icons::TRIANGLE_ALERT, card.min + vec2(19.0, 20.5), 14.0, t.warn);
                let mut at = card.min + vec2(12.0, 12.0);
                at.y = put(p, at + vec2(22.0, 0.0), Align2::LEFT_TOP, title).bottom() + 5.0;
                at.y = put(p, at, Align2::LEFT_TOP, says).bottom() + 6.0;
                if let Some(f) = fix {
                    put(p, at, Align2::LEFT_TOP, f);
                }
                y += h + 10.0;
            }
        });
        // ---- its files, and done
        let y = rect.bottom() - FOOT;
        widgets::hline(ui.painter(), rect.left(), rect.right(), y + 0.5, t.line);
        let y = y + FOOT / 2.0;
        // (Without files there is only the one button.)
        let mut done = Pill::new("Done").primary();
        let mut x = r;
        if !formats.is_empty() {
            done = Pill::new("Done").ghost();
            let mut ex = Pill::new("Export").icon(icons::DOWNLOAD).icon_right(icons::CHEVRON_DOWN).primary();
            // (Its arrow turns over while the menu is up.)
            ex.icon_right_rot = std::f32::consts::PI * widgets::anim(ui, Id::NULL.with("part-files-arrow"), d.menu, 0.2);
            let ex = ex.show_at(ui, pos2(r, y), Align2::RIGHT_CENTER);
            x = ex.rect.left() - 8.0;
            let asked = d.asked.iter().position(|a| a.0 == "formats").filter(|_| now > d.opened + 0.4).map(|k| d.asked.remove(k)).is_some();
            if ex.clicked() && !d.held || asked {
                out = Done::Files(ex.rect);
            }
        }
        close |= done.show_at(ui, pos2(x, y), Align2::RIGHT_CENTER).clicked();
        (out, close)
    });
    let gone = drawn.is_none();
    let ((out, close), behind) = drawn.unwrap_or(((Done::Gone, false), false));
    if !gone {
        if let Some(mut large) = d.large.take() {
            let from = at_sheet.unwrap_or(Rect::from_center_size(screen.center(), vec2(300.0, 210.0)));
            if sheets.2.working() || large.show(ctx, &mut sheets.2, &lot.name, from, &t) {
                d.large = Some(large);
            }
        } else if !d.menu {
            if !d.held {
                for (key, to) in [(egui::Key::ArrowLeft, i.checked_sub(1)), (egui::Key::ArrowRight, Some(i + 1))] {
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                        go = go.or(to);
                    }
                }
            }
            leave(ctx, d, close || behind);
        }
    }
    d.sheets = Some(sheets);
    if let Some(l) = go.and_then(|k| lots.get(k)) {
        d.what = What::Part(w, l.id());
        ctx.request_repaint();
    }
    out
}

/// The part by itself in `r`, to turn about, with what is wrong on it lit.
fn solid(ui: &mut Ui, d: &mut Dialog, cx: &mut Cx, lot: &Lot, w: Way, r: Rect, wrong: &[u32]) {
    let t = cx.t.clone();
    let Some(p) = cx.s.kit.build.part(lot.parts[0]) else { return };
    let resp = ui.interact(r, ui.scope_id().with("part-solid"), Sense::click_and_drag());
    if d.aimed != Some(p.name) || resp.double_clicked() {
        d.aimed = Some(p.name);
        d.view.stop_tween();
        let mut cam = Camera::from_dir(side(p));
        cam.frame(&plan::extremes(p, cam.dir()), r.size(), Rect::from_min_size(Pos2::ZERO, r.size()).shrink(26.0));
        d.view.cam = cam;
    }
    let faces = wrong.to_vec();
    let lit = |c: Color32, k: f32| if faces.is_empty() { vec![] } else { vec![(p.name, faces.clone(), c, k)] };
    let o = RenderOpts {
        background: Some(t.tile),
        hidden: cx.s.kit.build.parts.iter().map(|p| p.name).filter(|n| *n != p.name).collect(),
        tints: cx.one_of(w).map(|c| (p.name, c, 1.0)).into_iter().collect(),
        dark: t.dark,
        glows: lit(PEACH, 0.7),
        outlines: lit(ORANGE, 0.9),
        pixels: ui.ctx().pixels_per_point(),
        ..Default::default()
    };
    d.view.show(ui, cx.renderer, &cx.rs, r, &resp, cx.s.kit.kind, cx.s.theme, o);
    crate::hardware::detail::corners(ui, r, &t);
    if resp.dragged() || resp.is_pointer_button_down_on() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }
}
