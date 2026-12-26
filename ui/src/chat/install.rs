//! The research browser, in the chat whose agent first needs it: whether to install it, then how
//! that goes. The agent ends its turn to ask, and goes on with the answer
//! (`ChatState::browser_answered`).
//!
//! The card is a small browser window: what the agent wants to look up is in its address bar, and
//! the install runs along under that, as a page's loading does.

use super::*;
use crate::browser_setup::{self, Card};
use egui::CornerRadius;

const GAP: f32 = 16.0;
const PAD: f32 = 16.0;
const ROUND: f32 = 20.0;
/// The window's bar, with the address in it: around a line of it, and that line.
const BAR_PAD: f32 = 9.0;
const LINE: f32 = 28.0;
const TILE: f32 = 48.0;
/// The black and the yellow of the logo.
const BLACK: Color32 = Color32::from_rgb(0x17, 0x18, 0x1a);
const YELLOW: Color32 = Color32::from_rgb(0xfe, 0xca, 0x21);
const WHAT: &str = "Chromium, an open-source browser, and two lists for blocking ads. They stay in Ploceus’s own folder, apart from your browser. You can remove them in Settings.";
const BUTTONS: f32 = 36.0;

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
    note: Arc<Galley>,
    what: Option<Arc<Galley>>,
    /// The words' own height, and that of all beside and under the picture (without what
    /// "What gets installed?" opens).
    words: f32,
    head: f32,
    /// The buttons: the one that says yes.
    yes: Option<&'static str>,
}

const INDENT: f32 = TILE + 15.0;

fn face(ui: &Ui, t: &Theme, card: &Card, w: f32) -> Face {
    let mb = |b: u64| (b as f64 / 1e6).round() as u64;
    let (title, note, yes) = match card {
        Card::Ask => {
            let size = browser_setup::download_mb().map(|mb| format!(" ({mb} MB)")).unwrap_or_default();
            ("Enable Research Browser", format!("One-time download{size} so I can browse specs and datasheets for you."), Some("Install"))
        }
        Card::Installing { total: 0, .. } => ("Setting up Research Browser", "Starting the download".into(), None),
        Card::Installing { done, total } => ("Setting up Research Browser", format!("{} of {} MB", mb(*done), mb(*total)), None),
        Card::Failed(e) => ("Research Browser didn't install", e.clone(), Some("Try again")),
    };
    let width = w - 2.0 * PAD - INDENT;
    let note = widgets::galley_lh(ui, &note, sans(13.0, 450), t.text2, width, 18.0, 4);
    let what = (*card == Card::Ask).then(|| widgets::galley_lh(ui, WHAT, sans(12.5, 450), t.text2, width, 18.0, 8));
    let words = 20.0 + 3.0 + note.size().y;
    let head = (words + if what.is_some() { 10.0 + 20.0 } else { 0.0 }).max(TILE);
    Face { title, note, what, words, head, yes }
}

/// The state's name in the bar.
fn state(card: &Card) -> &'static str {
    match card {
        Card::Ask => "Waiting",
        Card::Installing { .. } => "Installing",
        Card::Failed(_) => "Failed",
    }
}

/// The card under what the agent did, with the gap above it. 0 when there is nothing to show.
pub(super) fn row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, chat: &str, pos: Pos2, w: f32) -> f32 {
    use crate::files::motion;
    let stage = stage(ui, chat, ctx.now);
    let born = appear(&mut st.seen, format!("install-{chat}"), stage.is_some(), ctx.now);
    let (Some(Stage { card, old, since, gone }), Some(born)) = (stage, born) else { return 0.0 };
    let t = &ctx.t;
    let (mut rui, pos, _) = row_ui(ui, pos + vec2(0.0, GAP), w, born, 0.4, 10.0, ("install", chat));
    let ui = &mut rui;
    let left = gone.map_or(0.0, |at| widgets::play(ui.ctx(), at, 0.0, LEAVE, widgets::ease));
    ui.multiply_opacity((1.0 - 1.5 * left).max(0.0));
    // The state before gives way to this one.
    let (come, go) = match old {
        Some(_) => (widgets::play(ui.ctx(), since, 0.06, 0.3, widgets::ease), 1.0 - widgets::play(ui.ctx(), since, 0.0, 0.16, widgets::ease)),
        None => (1.0, 0.0),
    };
    let smooth = |ui: &Ui, what: &str, to: f32| motion::value(ui.ctx(), gid((what, chat)), to, 0.32, motion::EASE);

    let new = face(ui, t, &card, w);
    let key = format!("install-what-{chat}");
    let open = widgets::anim(ui, gid(("install-what", chat)), st.open.contains(&key), 0.22);
    let opened = new.what.as_ref().map_or(0.0, |g| open * (6.0 + g.size().y));
    let label = |ui: &Ui, c: &Card| galley(ui, state(c), sans(12.0, 560), t.text2);
    let pill_to = 11.0 + 18.0 + label(ui, &card).size().x + 12.0;
    // All of what the agent wants to look up, over as many lines as it takes.
    let wanted = browser_setup::wanted(chat);
    let wanted = wanted.trim_start_matches("https://").trim_start_matches("http://");
    let wanted = widgets::galley_lh(ui, wanted, sans(12.5, 480), t.text, w - 10.0 - pill_to - 8.0 - 10.0 - 28.0 - 13.0, 18.0, 40);
    let address_h = smooth(ui, "install-address", (wanted.size().y + 10.0).max(LINE));
    let bar_h = address_h + 2.0 * BAR_PAD;
    let body = PAD + new.head + if new.yes.is_some() { 16.0 + BUTTONS } else { 0.0 } + PAD;
    let h = bar_h + smooth(ui, "install-body", body) + opened;

    if gone.is_some() {
        // What comes after moves up under it as it goes.
        let kept = Rect::from_min_max(pos2(f32::NEG_INFINITY, f32::NEG_INFINITY), pos2(f32::INFINITY, pos.y + h * (1.0 - left)));
        ui.set_clip_rect(ui.clip_rect().intersect(kept));
    }

    // The window, on the same surface as the user's messages.
    let p = ui.painter().clone();
    let r = Rect::from_min_size(pos, vec2(w, h));
    widgets::shadows(&p, r, cr(ROUND), &t.shadow_sm());
    p.rect_filled(r, cr(ROUND), t.bg);
    let bar = Rect::from_min_size(r.min, vec2(w, bar_h));
    let round = ROUND as u8;
    p.rect_filled(bar, CornerRadius { nw: round, ne: round, sw: 0, se: 0 }, t.bg1);
    // How it stands: the agent waits for the answer, or for the install.
    let pill = Rect::from_min_size(bar.min + vec2(10.0, BAR_PAD), vec2(smooth(ui, "install-pill", pill_to), LINE));
    let fill = if matches!(card, Card::Failed(_)) { t.warn_bg } else if t.dark { t.bg3 } else { t.bg2 };
    p.rect(pill, cr(14.0), widgets::tween_color(ui.ctx(), gid(("install-fill", chat)), fill, 0.3, widgets::ease), Stroke::new(1.0, t.line), StrokeKind::Inside);
    for (c, op) in [(old.as_ref(), go), (Some(&card), come)] {
        let Some(c) = c.filter(|_| op > 0.0) else { continue };
        let mut p = p.with_clip_rect(pill.intersect(p.clip_rect()));
        p.multiply_opacity(op);
        let mark = pos2(pill.left() + 11.0 + 6.0, pill.center().y);
        // Each comes in its own way: the hand waves, the triangle lands and shakes.
        let k = widgets::play(ui.ctx(), since.max(born), 0.15, 1.1, |x| x);
        let swing = (k * TAU * 3.0).sin() * (1.0 - k);
        match c {
            Card::Ask => paint_rot(&p, icons::HAND, mark, 13.0, t.text2, 0.35 * swing),
            Card::Installing { .. } => {
                paint_rot(&p, icons::LOADER_CIRCLE, mark, 12.0, t.text2, (ctx.now / 0.9).fract() as f32 * TAU);
                ui.ctx().request_repaint();
            }
            Card::Failed(_) => {
                let land = widgets::play(ui.ctx(), since.max(born), 0.06, 0.4, widgets::spring);
                paint_rot(&p, icons::TRIANGLE_ALERT, mark, 13.0 * (0.4 + 0.6 * land), t.warn, 0.2 * swing);
            }
        }
        put(&p, pos2(pill.left() + 11.0 + 18.0, pill.center().y), Align2::LEFT_CENTER, label(ui, c));
    }
    let address = Rect::from_min_max(pos2(pill.right() + 8.0, pill.top()), pos2(bar.right() - 10.0, pill.top() + address_h));
    p.rect(address, cr(14.0), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
    icons::paint(&p, icon(icons::SEARCH), pos2(address.left() + 16.0, pill.center().y), 13.0, t.muted);
    let first = pill.center().y - 9.0;
    p.with_clip_rect(address.intersect(p.clip_rect())).galley(pos2(address.left() + 28.0, first), wanted, t.text);
    widgets::hline(&p, r.left() + 1.0, r.right() - 1.0, bar.bottom(), t.line);
    for (c, op) in [(old.as_ref(), go), (Some(&card), come)] {
        if let Some(&Card::Installing { done, total }) = c.filter(|_| op > 0.0) {
            let k = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
            let k = motion::value(ui.ctx(), gid(("install-bar", chat)), k, 0.3, motion::EASE);
            p.rect_filled(Rect::from_min_size(pos2(r.left() + 1.0, bar.bottom() - 1.5), vec2((w - 2.0) * k, 3.0)), CornerRadius { nw: 0, sw: 0, ne: 2, se: 2 }, alpha(t.accent, op));
        }
    }
    p.rect_stroke(r, cr(ROUND), Stroke::new(1.0, t.line), StrokeKind::Inside);

    let at = pos2(r.left() + PAD, bar.bottom() + PAD);
    let tile = Rect::from_min_size(at, vec2(TILE, TILE));
    p.rect(tile, cr(14.0), BLACK, Stroke::new(1.0, if t.dark { t.line2 } else { BLACK }), StrokeKind::Inside);
    // The needle swings to its place.
    let needle = widgets::play(ui.ctx(), born, 0.1, 0.8, widgets::spring);
    icons::paint_rotated(&p, icon(icons::COMPASS).stroke(1.8), tile.center(), 23.0, Color32::WHITE, (needle - 1.0) * 1.6);
    // The agent's pointer lands on its corner.
    let land = widgets::play(ui.ctx(), born, 0.3, 0.45, widgets::spring).max(0.0);
    let badge = tile.right_top() + vec2(-4.0, 4.0) + vec2(8.0, 8.0) * (1.0 - land);
    p.circle_filled(badge, 11.0 * land, t.bg);
    p.circle_filled(badge, 9.0 * land, YELLOW);
    if land > 0.05 {
        icons::paint(&p, icon(icons::MOUSE_POINTER2).filled(), badge + vec2(0.5, 0.5), 9.5 * land, BLACK);
    }

    let before = old.as_ref().filter(|_| go > 0.0).map(|c| (face(ui, t, c, w), c));
    let faces = before.iter().map(|(f, c)| (f, *c, go, 0.0)).chain([(&new, &card, come, 6.0 * (1.0 - come))]);
    for (f, c, op, dy) in faces {
        let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("install-face", chat, state(c))));
        fui.set_clip_rect(r.intersect(ui.clip_rect()));
        fui.multiply_opacity(op);
        // Only what is there to stay takes clicks.
        let live = gone.is_none() && op > 0.5 && std::ptr::eq(f, &new);
        if let Some(yes) = draw(f, &mut fui, t, at + vec2(0.0, dy), w, open, chat, st, &key, live) {
            browser_setup::decide(chat, yes);
        }
    }
    (GAP + h) * (1.0 - left)
}

/// One state's words and buttons. The answer, when a button gave one.
#[allow(clippy::too_many_arguments)]
fn draw(f: &Face, ui: &mut Ui, t: &Theme, at: Pos2, w: f32, open: f32, chat: &str, st: &mut ChatState, key: &str, live: bool) -> Option<bool> {
    let p = ui.painter().clone();
    let x = at.x + INDENT;
    let y = if f.what.is_some() { at.y } else { at.y + (f.head - f.words) / 2.0 };
    put(&p, pos2(x, y + 10.0), Align2::LEFT_CENTER, galley(ui, f.title, sans(15.0, 640), t.text));
    p.galley(pos2(x, y + 23.0), f.note.clone(), t.text2);
    let mut opened = 0.0;
    if let Some(what) = &f.what {
        let y = y + f.words + 10.0;
        let words = |c: Color32| galley(ui, "What gets installed?", sans(13.0, 540), c);
        let line = Rect::from_min_size(pos2(x, y), vec2(words(t.text2).size().x + 22.0, 20.0));
        let resp = widgets::click_area(&mut widgets::child(ui, ui.clip_rect(), "install-what"), line, ("install-what", chat));
        let color = widgets::lerp_color(t.text2, t.text, widgets::hover(ui, &resp));
        put(&p, pos2(x, line.center().y), Align2::LEFT_CENTER, galley(ui, "What gets installed?", sans(13.0, 540), color));
        paint_rot(&p, icons::CHEVRON_DOWN, pos2(line.right() - 7.0, line.center().y + 0.5), 14.0, color, open * std::f32::consts::PI);
        if live && resp.clicked() && !st.open.remove(key) {
            st.open.insert(key.to_string());
        }
        opened = open * (6.0 + what.size().y);
        if open > 0.0 {
            let shown = Rect::from_min_size(pos2(x, line.bottom()), vec2(w - PAD - INDENT, opened));
            p.with_clip_rect(shown.intersect(p.clip_rect())).galley(pos2(x, line.bottom() + 6.0), what.clone(), alpha(t.text2, open));
        }
    }
    let yes = f.yes?;
    let half = (w - 2.0 * PAD - 8.0) / 2.0;
    let button = |x: f32| Rect::from_min_size(pos2(x, at.y + f.head + opened + 16.0), vec2(half, BUTTONS));
    let no = widgets::Pill::new("Not now").show_in(ui, button(at.x)).clicked();
    let yes = widgets::Pill::new(yes).primary().show_in(ui, button(at.x + half + 8.0)).clicked();
    (live && (yes || no)).then_some(yes)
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
