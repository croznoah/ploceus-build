//! The research browser, in the chat whose agent first needs it: whether to install it, then how
//! that goes. The agent ends its turn to ask, and goes on with the answer
//! (`ChatState::browser_answered`).
//!
//! The card is as small as a running simulation's: what it is, and the answers beside it; then how
//! far the download is.

use super::*;
use crate::browser_setup::{self, Card};

/// Round what is on it, the picture at the left, and where the words start.
const PAD: f32 = 13.0;
const TILE: f32 = 31.0;
const INDENT: f32 = TILE + 10.0;
/// The bar of the download, with the gap above it.
const BAR: f32 = 16.0;
const BUTTON: f32 = 32.0;
const WHAT: &str = "Chromium, an open-source browser, and two lists for blocking ads. They stay in Ploceus’s own folder, apart from your browser. You can remove them in Settings.";

/// The card between frames: what it turned from, and when, so that every change can move.
#[derive(Clone)]
struct Stage {
    card: Card,
    old: Option<Card>,
    /// When it turned into `card`.
    since: f64,
    /// When it was done with; it shrinks away.
    gone: Option<f64>,
}

/// How long the card takes to go.
const LEAVE: f32 = 0.3;

/// Where the card is in its life, or None when there is nothing to show.
fn stage(ui: &Ui, chat: &str, now: f64) -> Option<Stage> {
    let id = gid(("install-stage", chat));
    let was: Option<Stage> = ui.data(|d| d.get_temp(id)).flatten();
    let is = match (browser_setup::card(chat), was) {
        (Some(card), Some(was)) if was.gone.is_none() => {
            let turned = std::mem::discriminant(&card) != std::mem::discriminant(&was.card);
            Some(if turned { Stage { card, old: Some(was.card), since: now, gone: None } } else { Stage { card, ..was } })
        }
        (Some(card), _) => Some(Stage { card, old: None, since: now, gone: None }),
        (None, was) => was.map(|w| Stage { gone: w.gone.or(Some(now)), ..w }).filter(|w| widgets::elapsed(ui.ctx(), w.gone.unwrap_or(now)) < LEAVE),
    };
    ui.data_mut(|d| d.insert_temp(id, is.clone()));
    is
}

/// What one state of the card says, laid out.
struct Face {
    title: &'static str,
    under: String,
    /// What went wrong, where that is more than goes beside the buttons.
    wrong: Option<Arc<Galley>>,
    /// How far the download is, in words.
    far: String,
    /// The button that says yes.
    yes: Option<&'static str>,
    tall: f32,
}

fn face(ui: &Ui, t: &Theme, card: &Card, w: f32) -> Face {
    let mb = |b: u64| (b as f64 / 1e6).round() as u64;
    let name = "Research browser";
    let mut f = match card {
        Card::Ask => Face { title: name, under: browser_setup::download_mb().map_or("One-time download".into(), |mb| format!("{mb} MB download")), wrong: None, far: String::new(), yes: Some("Install"), tall: 0.0 },
        Card::Installing { done, total } => {
            let far = if *total == 0 { String::new() } else { format!("{} of {} MB", mb(*done), mb(*total)) };
            Face { title: "Installing the browser", under: name.into(), wrong: None, far, yes: None, tall: BAR }
        }
        Card::Failed(e) => Face { title: name, under: "Didn’t install".into(), wrong: Some(widgets::galley_lh(ui, e, sans(13.0, 450), t.text2, w - 2.0 * PAD - INDENT, 18.0, 4)), far: String::new(), yes: Some("Try again"), tall: 0.0 },
    };
    f.tall += 2.0 * PAD + 36.0 + f.wrong.as_ref().map_or(0.0, |g| 6.0 + g.size().y);
    f
}

/// The state's name.
fn state(card: &Card) -> &'static str {
    match card {
        Card::Ask => "ask",
        Card::Installing { .. } => "installing",
        Card::Failed(_) => "failed",
    }
}

/// The card under what the agent did: how tall it is, and how much of it is there as it goes. None
/// when there is nothing to show.
pub(super) fn row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, chat: &str, pos: Pos2, w: f32) -> Option<(f32, f32)> {
    use crate::files::motion;
    let stage = stage(ui, chat, ctx.now);
    let born = appear(&mut st.seen, format!("install-{chat}"), stage.is_some(), ctx.now);
    let (Some(Stage { card, old, since, gone }), Some(born)) = (stage, born) else { return None };
    let t = &ctx.t;
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.4, 10.0, ("install", chat));
    let ui = &mut rui;
    let left = gone.map_or(0.0, |at| widgets::play(ui.ctx(), at, 0.0, LEAVE, widgets::ease));
    ui.multiply_opacity((1.0 - 1.5 * left).max(0.0));
    // The state before gives way to this one.
    let (come, go) = match old {
        Some(_) => (widgets::play(ui.ctx(), since, 0.06, 0.3, widgets::ease), 1.0 - widgets::play(ui.ctx(), since, 0.0, 0.16, widgets::ease)),
        None => (1.0, 0.0),
    };
    let new = face(ui, t, &card, w);
    let h = motion::value(ui.ctx(), gid(("install-tall", chat)), new.tall, 0.32, motion::EASE);
    if gone.is_some() {
        // What comes after moves up under it as it goes.
        let kept = Rect::from_min_max(pos2(f32::NEG_INFINITY, f32::NEG_INFINITY), pos2(f32::INFINITY, pos.y + h * (1.0 - left)));
        ui.set_clip_rect(ui.clip_rect().intersect(kept));
    }
    let p = ui.painter().clone();
    let r = Rect::from_min_size(pos, vec2(w, h));
    p.rect(r, cr(around::ROUND), t.bg, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    let tile = Rect::from_min_size(r.min + vec2(PAD, PAD + 2.5), vec2(TILE, TILE));
    p.rect_filled(tile, 9.0, t.bg2);
    paint(&p, icons::GLOBE, tile.center(), 16.0, t.text);

    let before = old.as_ref().filter(|_| go > 0.0).map(|c| (face(ui, t, c, w), c));
    let faces = before.iter().map(|(f, c)| (f, *c, go, 0.0)).chain([(&new, &card, come, 6.0 * (1.0 - come))]);
    for (f, c, op, dy) in faces {
        let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("install-face", chat, state(c))));
        fui.set_clip_rect(r.intersect(ui.clip_rect()));
        fui.multiply_opacity(op);
        // Only what is there to stay takes clicks.
        let live = gone.is_none() && op > 0.5 && std::ptr::eq(f, &new);
        if let Some(yes) = draw(f, c, &mut fui, t, r.translate(vec2(0.0, dy)), (ctx.now - since) as f32, chat, live) {
            browser_setup::decide(chat, yes);
        }
    }
    Some((h, 1.0 - left))
}

/// One state's words and buttons, `age` seconds into it. The answer, when a button gave one.
#[allow(clippy::too_many_arguments)]
fn draw(f: &Face, card: &Card, ui: &mut Ui, t: &Theme, r: Rect, age: f32, chat: &str, live: bool) -> Option<bool> {
    let p = ui.painter().clone();
    let (x, mid) = (r.left() + PAD + INDENT, r.top() + PAD + 18.0);
    let mut end = r.right() - PAD;
    let mut answer = None;
    if let Some(yes) = f.yes {
        let b = Rect::from_min_max(pos2(end - widgets::text_width(ui, yes, sans(13.5, 560)) - 30.0, mid - BUTTON / 2.0), pos2(end, mid + BUTTON / 2.0));
        if widgets::Pill::new(yes).primary().show_in(ui, b).clicked() {
            answer = Some(true);
        }
        let no = galley(ui, "Not now", sans(13.5, 560), Color32::PLACEHOLDER);
        let n = Rect::from_min_max(pos2(b.left() - no.size().x - 22.0, b.top()), pos2(b.left() - 2.0, b.bottom()));
        let resp = widgets::click_area(ui, n, ("install-no", chat));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Not now"));
        let ink = lerp_color(t.muted, t.text, widgets::hover_css(ui, &resp));
        p.galley(pos2(n.center().x - no.size().x / 2.0, mid - no.size().y / 2.0), no, ink);
        widgets::ring(&p, &resp, n, BUTTON / 2.0, t.accent);
        if resp.clicked() {
            answer = Some(false);
        }
        end = n.left() - 4.0;
    }
    if !f.far.is_empty() {
        end = put(&p, pos2(end, mid - 8.5), Align2::RIGHT_CENTER, galley(ui, f.far.as_str(), sans(12.5, 500), t.text2)).left() - 10.0;
    }
    let runs = matches!(card, Card::Installing { .. });
    let font = sans(14.0, 600);
    let title = if runs { shimmer(ui, f.title, font, age, end - x) } else { galley_elide(ui, f.title, font, t.text, end - x) };
    put(&p, pos2(x, mid - 9.0), Align2::LEFT_CENTER, title);
    let under = if matches!(card, Card::Failed(_)) { t.bad } else { t.text2 };
    put(&p, pos2(x, mid + 9.0), Align2::LEFT_CENTER, galley_elide(ui, &f.under, sans(13.0, 450), under, end - x));
    if *card == Card::Ask {
        // (What that is, for who wants to know.)
        ui.interact(Rect::from_min_max(pos2(r.left() + PAD, mid - 18.0), pos2(end, mid + 18.0)), gid(("install-what", chat)), Sense::hover()).on_hover_text(WHAT);
    }
    if let Some(g) = &f.wrong {
        p.galley(pos2(x, mid + 24.0), g.clone(), t.text2);
    }
    if let Card::Installing { done, total } = card {
        let bar = Rect::from_min_max(pos2(r.left() + PAD, mid + 18.0 + BAR - 5.0), pos2(r.right() - PAD, mid + 18.0 + BAR));
        p.rect_filled(bar, 2.5, t.bg3);
        if *total == 0 {
            build::bar(&p, bar, t.accent, age);
            ui.ctx().request_repaint();
        } else {
            let k = crate::files::motion::value(ui.ctx(), gid(("install-bar", chat)), (*done as f32 / *total as f32).clamp(0.0, 1.0), 0.3, crate::files::motion::EASE);
            p.rect_filled(bar.with_max_x(bar.left() + (bar.width() * k).max(5.0)), 2.5, t.accent);
        }
    }
    answer.filter(|_| live)
}

/// The scene `editor-chat-browser`: an agent that ended its turn to ask for the browser (with
/// `PLOCEUS_BROWSER_SETUP_FAKE`).
pub(super) fn scene(st: &mut ChatState, design: u32, now: f64) {
    st.design(design).current = None;
    st.send(design, "Make a bracket for a 608 bearing.".into(), now, None);
    let Some(r) = &mut st.run else { return };
    r.live = true;
    let key = (design, r.thread);
    st.live.insert(key, Default::default());
    st.apply(key, serde_json::json!({"type": "tool_use", "id": "b", "name": "mcp__app__web_search", "input": {"query": "608 bearing dimensions"}}), now);
    st.apply(key, serde_json::json!({"type": "tool_result", "id": "b", "text": "The browser is not installed."}), now);
    if let Some(th) = st.thread_mut(key) {
        th.items.push(Item::Assistant { id: u64::MAX, text: "I need to look up the bearing's dimensions.".into() });
    }
    st.end_run(key, now, None);
}
