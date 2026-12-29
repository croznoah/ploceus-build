//! The right end of the bar over a design, on every tab: the branch it is on and how that stands
//! with its remote, and the one thing to do: save it, with how many changes that is, or, once it is
//! saved, push or pull.

use std::time::Duration;

use egui::{Align2, CursorIcon, FontId, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::app::App;
use crate::theme::{alpha, sans};
use crate::widgets::{self, Pill, cr, galley, galley_elide, put, theme};
use crate::{changes, chrome, history, icons};

const H: f32 = 34.0;
/// The button inside it.
const IN: f32 = 26.0;
/// The circle on it.
const ROUND: f32 = 17.0;
/// How long after a save it says so before Push takes the place of Save: a second click there was
/// not meant for it.
const AFTER: Duration = Duration::from_millis(1500);

/// What is said beside the button.
struct Says {
    icon: Option<&'static str>,
    text: String,
    tip: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Do {
    Save,
    Push,
    Pull,
}

/// Draw it, right-aligned at `at` and at most as wide as the first of `rooms`, or as the other where
/// it can't be: first what it says gets shorter and goes, then the branch's name. Returns its left edge.
pub fn show(app: &mut App, ui: &mut Ui, at: egui::Pos2, rooms: [f32; 2]) -> f32 {
    let t = theme(ui.ctx());
    let ctx = ui.ctx().clone();
    let doc = app.active.filter(|id| !app.editor.tour && app.docs.contains_key(id));
    let stand = history::stand(app);
    let name_font = sans(13.0, 560);
    let small: FontId = sans(12.5, 480);

    let (mut says, mut button) = (None, None);
    // How many changes are not saved, in a circle on Save.
    let (mut many, mut list) = (0, String::new());
    if let Some(id) = doc {
        let (unsaved, nowhere) = (app.unsaved(id), app.is_nowhere(id));
        let all = app.changes(id);
        list = all.iter().take(8).map(|c| format!("\n{}  {}", c.name, c.says())).collect::<String>();
        let fresh = app.saved_at.filter(|s| s.0 == id).map(|s| s.1.elapsed()).filter(|e| *e < AFTER);
        if let Some(e) = fresh {
            ctx.request_repaint_after(AFTER - e);
        }
        let busy = app.editor.chat.working_on(id);
        let sync = stand.as_ref().and_then(|s| s.syncing);
        many = changes::count(&all);
        says = if unsaved || nowhere {
            None
        } else if let Some(doing) = sync {
            Some(Says { icon: None, text: doing.into(), tip: String::new() })
        } else {
            let place = app.docs[&id].path.parent().map(crate::home::short_path).unwrap_or_default();
            Some(Says { icon: Some(icons::CHECK), text: "Saved".into(), tip: format!("Everything is saved in {place}") })
        };
        button = if unsaved || nowhere {
            let what = if nowhere { "Choose where to save this design" } else { "Save your changes" };
            Some((Do::Save, unsaved, format!("{what} ({}){list}", chrome::keys("S"))))
        } else if let Some(s) = stand.as_ref().filter(|s| fresh.is_none() && sync.is_none() && s.shared) {
            // (Not under an agent's hands: it would find other files than it left.)
            if s.down > 0 {
                Some((Do::Pull, !busy, format!("Bring {} here from the remote", history::commits(s.down)))).filter(|_| !busy)
            } else if s.up != Some(0) {
                Some((Do::Push, false, s.up.map_or("Send this branch to the remote".into(), |n| format!("Send {} to the remote", history::commits(n)))))
            } else {
                None
            }
        } else {
            None
        };
    }
    if stand.is_none() && says.is_none() && button.is_none() {
        return at.x;
    }

    // ---- how wide each part is
    let word = |ui: &Ui, s: &str, f: &FontId| widgets::text_width(ui, s, f.clone());
    let apart: Vec<(&'static str, String)> = stand.as_ref().map_or(vec![], |s| [(icons::ARROW_DOWN, s.down), (icons::ARROW_UP, s.up.unwrap_or(0))].into_iter().filter(|a| a.1 > 0).map(|a| (a.0, a.1.to_string())).collect());
    let apart_w: f32 = apart.iter().map(|a| 6.0 + 11.0 + 2.0 + word(ui, &a.1, &small)).sum();
    let name = stand.as_ref().map(|s| s.branch.clone().unwrap_or_else(|| "No branch".into()));
    let name_w = name.as_ref().map_or(0.0, |n| word(ui, n, &name_font).min(160.0));
    let bare = 12.0 + 14.0 + 6.0 + 12.0 + 10.0 + apart_w;
    let number = if many > 99 { "99+".to_string() } else { many.to_string() };
    let number_font = sans(11.0, 680);
    let circle = (word(ui, &number, &number_font) + 9.0).max(ROUND);
    let pill = |d: Do, main: bool| {
        let p = Pill::new(match d { Do::Save => "Save", Do::Push => "Push", Do::Pull => "Pull" }).height(IN).pad(13.0).font(sans(12.5, 620)).icon_size(12.0).gap(5.0);
        let p = match d { Do::Save if many > 0 => p.icon_right("").icon_size(circle).gap(3.0).pad(11.0), Do::Save => p, Do::Push => p.icon(icons::ARROW_UP), Do::Pull => p.icon(icons::ARROW_DOWN) };
        if main { p.primary() } else { p }
    };
    let button_w = button.as_ref().map_or(0.0, |b| pill(b.0, b.1).width(ui) + 4.0);
    let says_w = says.as_ref().map_or(0.0, |s| 12.0 + s.icon.map_or(0.0, |_| 19.0) + word(ui, &s.text, &small) + if button.is_some() { 10.0 } else { 14.0 });
    let mark_w = says.as_ref().filter(|s| s.icon.is_some()).map(|_| 12.0 + 14.0 + if button.is_some() { 10.0 } else { 12.0 });
    // In its order of what to do without: how wide what it says is (its words, its mark or nothing),
    // and whether the branch has its name.
    let mut forms = vec![(says_w, true)];
    forms.extend(mark_w.map(|w| (w, true)));
    if stand.is_some() || button.is_some() {
        forms.extend([(0.0, true), (0.0, false)]);
    }
    let wide = |f: &(f32, bool)| button_w + f.0 + if button.is_some() && f.0 == 0.0 { 4.0 } else { 0.0 } + if stand.is_some() { bare + if f.1 { 6.0 + name_w } else { 0.0 } } else { 0.0 };
    let form = rooms.iter().find_map(|room| forms.iter().find(|f| wide(f) <= *room)).unwrap_or(&forms[forms.len() - 1]);
    let (says_wide, with_name) = *form;
    let full = wide(form);
    let says = says.filter(|_| says_wide > 0.0);

    // ---- drawn
    let r = Align2::RIGHT_CENTER.anchor_size(at, vec2(full, H));
    let p = ui.painter().clone();
    p.rect(r, cr(H / 2.0), t.surface, Stroke::new(1.0, t.line2), egui::StrokeKind::Inside);
    let cy = r.center().y;
    let mut x = r.left();
    if let (Some(s), Some(name)) = (&stand, &name) {
        let only = says.is_none() && button.is_none();
        let part = Rect::from_min_size(r.min, vec2(bare + if with_name { 6.0 + name_w } else { 0.0 }, H));
        let resp = ui.interact(part, ui.scope_id().with("save-bar-branch"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Branch {name}")));
        let lit = widgets::hover_css(ui, &resp);
        let mut round = cr(H / 2.0 - 1.0);
        if !only {
            (round.ne, round.se) = (0, 0);
        }
        p.rect_filled(part.shrink(1.0), round, alpha(t.bg2, lit));
        let ink = widgets::lerp_color(t.text2, t.text, lit);
        icons::paint(&p, icons::GIT_BRANCH, pos2(x + 12.0 + 7.0, cy), 14.0, ink);
        let mut tx = x + 12.0 + 14.0;
        if with_name {
            put(&p, pos2(tx + 6.0, cy), Align2::LEFT_CENTER, galley_elide(ui, name, name_font.clone(), t.text, name_w + 0.5));
            tx += 6.0 + name_w;
        }
        for (icon, n) in &apart {
            icons::paint(&p, *icon, pos2(tx + 6.0 + 5.5, cy), 11.0, t.text2);
            tx = put(&p, pos2(tx + 6.0 + 13.0, cy), Align2::LEFT_CENTER, galley(ui, n, small.clone(), t.text2)).right();
        }
        icons::paint(&p, icons::CHEVRON_DOWN, pos2(part.right() - 10.0 - 6.0, cy), 12.0, ink);
        if !only {
            p.vline(part.right(), r.y_range().shrink(9.0), Stroke::new(1.0, t.line2));
        }
        let resp = resp.on_hover_text(s.tip(name));
        if resp.clicked() {
            history::branch_menu(app, &ctx, part.left_bottom() + vec2(0.0, 6.0));
        }
        x = part.right();
    }
    if let Some(s) = says {
        let part = Rect::from_min_size(pos2(x, r.top()), vec2(says_wide, H));
        let resp = ui.interact(part, ui.scope_id().with("save-bar-says"), Sense::hover());
        let mut tx = x + 12.0;
        if let Some(icon) = s.icon {
            icons::paint(&p, icon, pos2(tx + 7.0, cy), 14.0, t.ok);
            tx += 19.0;
        }
        if says_wide == says_w {
            put(&p, pos2(tx, cy), Align2::LEFT_CENTER, galley(ui, s.text, small, t.text2));
        }
        if !s.tip.is_empty() {
            resp.on_hover_text(s.tip);
        }
    }
    if let (Some((what, main, tip)), Some(id)) = (button, doc) {
        let b = pill(what, main).show_at(ui, pos2(r.right() - 4.0, cy), Align2::RIGHT_CENTER).on_hover_text(tip);
        if what == Do::Save && many > 0 {
            // (A click on the number shows them.)
            let c = Rect::from_min_size(pos2(b.rect.right() - 5.0 - circle, cy - ROUND / 2.0), vec2(circle, ROUND));
            let opens = !app.editor.hidden.contains("files");
            let resp = ui.interact(c.expand(2.0), ui.scope_id().with("save-bar-number"), if opens { Sense::click() } else { Sense::hover() });
            let lit = if opens { widgets::hover_css(ui, &resp) } else { 0.0 };
            ui.painter().rect_filled(c.expand(1.5 * lit), cr(ROUND / 2.0 + 1.5 * lit), t.on_accent);
            put(ui.painter(), c.center(), Align2::CENTER_CENTER, galley(ui, number, number_font, t.accent));
            if opens {
                let clicked = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("See what changed{}", list)).clicked();
                if clicked {
                    let own = app.docs[&id].path.clone();
                    let first = app.changes(id).first().map(|c| c.path.clone()).filter(|p| *p != own);
                    app.editor.explorer.show_change(first);
                    app.editor.tab = "files";
                    return r.left() - 8.0;
                }
            }
        }
        if b.clicked() {
            match what {
                Do::Save => {
                    app.save_design(id);
                }
                Do::Push => history::sync(app, &ctx, true),
                Do::Pull => history::sync(app, &ctx, false),
            }
        }
    }
    r.left() - 8.0
}
