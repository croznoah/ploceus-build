//! What opens over the Assembly tab: a part's details, and what an export writes.

use egui::emath::TSTransform;
use egui::{Align2, Context, Id, LayerId, Order, Rect, Sense, Ui, pos2, vec2};

use super::plan::{Lot, Plan, Way};
use super::{Cx, beds, files};
use crate::app::App;
use crate::icons;
use crate::theme::sans;
use crate::widgets::{self, IconBtn, Pill, cr, ease, galley, galley_elide, galley_ls, put};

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
}

impl Dialog {
    pub fn new(what: What) -> Self {
        Self { what, opened: f64::NAN, closing: None }
    }
}

const WIDTH: f32 = 400.0;
const HEAD: f32 = 58.0;
const FOOT: f32 = 62.0;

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

/// "42.47 × 42.47 × 6 mm".
fn about(w: Way, l: &Lot) -> Vec<(&'static str, String)> {
    vec![("Group", w.title().into()), ("Material", l.stock()), ("Quantity", l.qty.to_string()), ("Size", format!("{} mm", files::size_text(l.size))), ("Files", w.files().into())]
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut d) = app.assemble.take() else { return };
    let mut st = std::mem::take(&mut app.editor.assemble);
    let mut pictures = std::mem::take(&mut st.pictures);
    let mut order = None;
    let mut keep = true;
    if let (Some(s), Some(rs), Some(renderer)) = (&st.shown, app.rs.clone(), app.renderer.as_mut())
        && app.editor.tab == "assembly"
    {
        let one = st.one();
        let mut cx = Cx { t: widgets::theme(ctx), rs: rs.clone(), renderer, hardware: &mut app.editor.hardware, pictures: &mut pictures, s, one };
        let lot = match d.what {
            What::Part(w, id) => match s.plan.group(w).and_then(|g| g.lots.iter().find(|l| l.id() == id)) {
                Some(l) => Some((w, l)),
                None => {
                    // The design changed, and it is not there any more.
                    keep = false;
                    None
                }
            },
            What::Export(_) => None,
        };
        if keep {
            let lines = match (d.what, lot) {
                (What::Export(w), _) => lines(&s.plan, w, crate::assemble::plan::beds(&s.build, &s.plan, beds::size_of(s, &st.kept), one.is_some()).len(), st.kept.stl),
                (_, Some((w, l))) => about(w, l),
                _ => vec![],
            };
            match window(ctx, &mut d, &mut cx, lot, &lines) {
                Done::Open => {}
                Done::Gone => keep = false,
                Done::Export(w) => order = Some(files::Order::new(w.map_or(files::Want::All, files::Want::Group), s, &st.kept)),
            }
        }
    } else {
        keep = false;
    }
    st.pictures = pictures;
    app.editor.assemble = st;
    if keep {
        app.assemble = Some(d);
    }
    if order.is_some() {
        super::run(app, ctx, order);
    }
}

enum Done {
    Open,
    Gone,
    Export(Option<Way>),
}

fn window(ctx: &Context, d: &mut Dialog, cx: &mut Cx, lot: Option<(Way, &Lot)>, lines: &[(&str, String)]) -> Done {
    let t = cx.t.clone();
    let now = ctx.input(|i| i.time);
    if d.opened.is_nan() {
        d.opened = now;
    }
    // It comes and goes as the rename dialog does.
    let (op, scale, dy) = match d.closing {
        Some(at) => {
            let k = widgets::play(ctx, at, 0.0, 0.16, ease);
            if k >= 1.0 {
                return Done::Gone;
            }
            (1.0 - k, 1.0 - 0.02 * k, 0.0)
        }
        None => {
            let k = widgets::play(ctx, d.opened, 0.0, 0.26, ease);
            (k, 0.97 + 0.03 * k, 8.0 * (1.0 - k))
        }
    };
    let screen = ctx.content_rect();
    let mut close = false;
    egui::Area::new(Id::NULL.with("assembly-backdrop")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
        crate::backdrop::modal_backdrop(ui.painter(), screen, t.scrim);
        close |= r.clicked();
    });
    let picture = if lot.is_some() { 224.0f32.min(screen.height() * 0.3) } else { 0.0 };
    let line = 45.0;
    let size = vec2(WIDTH.min(screen.width() - 32.0), HEAD + picture + lines.len() as f32 * line + 10.0 + FOOT);
    let rect = Rect::from_center_size(screen.center(), size);
    let layer = LayerId::new(Order::Foreground, Id::NULL.with("assembly-dialog"));
    let c = rect.center().to_vec2();
    ctx.set_transform_layer(layer, TSTransform::new(c - c * scale + vec2(0.0, dy), scale));
    ctx.move_to_top(layer);
    let mut out = Done::Open;
    egui::Area::new(Id::NULL.with("assembly-dialog")).order(Order::Foreground).fixed_pos(rect.min).show(ctx, |ui: &mut Ui| {
        ui.set_opacity(op);
        ui.allocate_exact_size(rect.size(), Sense::click());
        let p = ui.painter().clone();
        widgets::card(&p, rect, 24.0, t.bg1, Some(t.line2), &t.shadow_lg());
        let (l, r) = (rect.left() + 24.0, rect.right() - 24.0);
        let title = match (d.what, lot) {
            (_, Some((_, l))) => l.name.clone(),
            (What::Export(Some(w)), _) => match w {
                Way::Printed => "Export 3D printed parts".into(),
                Way::Hardware => "Export hardware".into(),
                w => format!("Export {} parts", w.title().to_lowercase()),
            },
            _ => "Export assembly".into(),
        };
        let y = rect.top() + 1.0 + HEAD / 2.0 + 1.0;
        put(&p, pos2(l, y), Align2::LEFT_CENTER, galley_ls(ui, &title, sans(18.0, 680), t.text, -0.3 / 18.0));
        if IconBtn::new(icons::X).icon_size(17.0).show(ui, pos2(rect.right() - 17.0 - 17.0, y), "assembly-close").on_hover_text("Close").clicked() {
            close = true;
        }
        let mut y = rect.top() + HEAD;
        if let Some((w, lot)) = lot {
            let tile = Rect::from_min_max(pos2(l, y + 2.0), pos2(r, y + picture - 8.0));
            p.rect_filled(tile, cr(16.0), t.tile);
            cx.picture(ui, lot, Rect::from_center_size(tile.center(), vec2(240.0, tile.height() - 34.0)), true, cx.one_of(w));
            y += picture;
        }
        for (i, (name, what)) in lines.iter().enumerate() {
            if i > 0 {
                widgets::hline(&p, l, r, y + 0.5, t.line);
            }
            let n = put(&p, pos2(l, y + line / 2.0), Align2::LEFT_CENTER, galley(ui, *name, sans(13.0, 500), t.text2));
            put(&p, pos2(r, y + line / 2.0), Align2::RIGHT_CENTER, galley_elide(ui, what, sans(13.0, 580), t.text, r - n.right() - 16.0));
            y += line;
        }
        let y = rect.bottom() - FOOT;
        widgets::hline(&p, rect.left(), rect.right(), y + 0.5, t.line);
        let y = y + FOOT / 2.0;
        match d.what {
            What::Part(..) => {
                if Pill::new("Done").primary().show_at(ui, pos2(rect.right() - 18.0, y), Align2::RIGHT_CENTER).clicked() {
                    close = true;
                }
            }
            What::Export(w) => {
                let ok = Pill::new(if w == Some(Way::Hardware) { "Export CSV" } else { "Download ZIP" }).icon(icons::DOWNLOAD).primary().show_at(ui, pos2(rect.right() - 18.0, y), Align2::RIGHT_CENTER);
                if ok.clicked() && d.closing.is_none() {
                    out = Done::Export(w);
                    close = true;
                }
                if Pill::new("Cancel").ghost().show_at(ui, pos2(ok.rect.left() - 8.0, y), Align2::RIGHT_CENTER).clicked() {
                    close = true;
                }
            }
        }
    });
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        close = true;
    }
    if close && d.closing.is_none() {
        d.closing = Some(now);
        ctx.request_repaint();
    }
    out
}
