//! The first-run tour: a welcome, and ten stops, each with what it is about said large under the way through
//! them, over a design of its own open in one of the app's own views ([`desk`]). The last signs in
//! to the agents.

mod art;
mod desk;

use egui::{Align2, Color32, Context, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::App;
pub(crate) use desk::{features, with_param};
use desk::{INSET, MARK_ROOM, PANEL};
use crate::icons;
use crate::theme::{Theme, sans};
use crate::widgets::{self, Pill, cr, ease, galley, put, theme, tween};

#[derive(Clone, PartialEq, Debug)]
pub enum TutorialOutcome {
    None,
    Closed,
}

/// The stops, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stop {
    Welcome,
    Describe,
    Share,
    Adjust,
    Parts,
    Motion,
    Strength,
    Heat,
    Shake,
    Make,
    Yours,
}

const STOPS: [Stop; 11] = [Stop::Welcome, Stop::Describe, Stop::Share, Stop::Adjust, Stop::Parts, Stop::Motion, Stop::Strength, Stop::Heat, Stop::Shake, Stop::Make, Stop::Yours];

impl Stop {
    fn title(self) -> &'static str {
        match self {
            Stop::Welcome => "Welcome to Ploceus Build",
            Stop::Describe => "Describe what you need",
            Stop::Share => "Built for collaboration",
            Stop::Adjust => "Built from the ground up for LLMs",
            Stop::Parts => "Design around real parts",
            Stop::Motion => "See it move",
            Stop::Strength => "Break it here first",
            Stop::Heat => "Watch it warm up",
            Stop::Shake => "Find what makes it shake",
            Stop::Make => "Then go make it",
            Stop::Yours => "Connect your existing subscriptions",
        }
    }

    fn text(self) -> &'static str {
        match self {
            Stop::Welcome => "Design real parts by describing them.",
            Stop::Describe => "Say it in your own words. Your agent writes the design, and Ploceus builds it.",
            Stop::Share => "Every change is a Git version. Push yours to GitHub, and pull in what others made.",
            Stop::Adjust => "Ploceus’s own language tells agents what’s wrong and how to fix it, and builds fast.",
            Stop::Parts => "Switches, screws and bearings come at their true sizes, with the holes they need.",
            Stop::Motion => "Hinges, gears and linkages move as they really will, and you’re told what collides.",
            Stop::Strength => "Stand hard on one pedal and this crank arm bends for good. Have your agent fix it.",
            Stop::Heat => "A 12 W LED sits under this heat sink. See how hot it gets, and how soon.",
            Stop::Shake => "Everything has speeds it rings at. These tines are cut for 440 Hz, an A.",
            Stop::Make => "Get files for a 3D printer or a shop, what to buy, and a guide to put it together.",
            Stop::Yours => "Sign in with the plan you already pay for. There’s no API key to set up.",
        }
    }
}

pub struct TutorialState {
    step: usize,
    /// When this stop came up, on the clock of `Context::input`.
    changed_at: f64,
    opened: f64,
    closing: f64,
    result: TutorialOutcome,
    /// An agent is there to use, as of when all of them had been heard from.
    signed_in: bool,
    asked: bool,
    desk: desk::Desk,
    /// The design that was open when the tour began, to go back to.
    pub behind: Option<u32>,
}

impl Default for TutorialState {
    fn default() -> Self {
        Self { step: 0, changed_at: f64::NAN, opened: f64::NAN, closing: f64::NAN, result: TutorialOutcome::None, signed_in: false, asked: false, desk: Default::default(), behind: None }
    }
}

impl TutorialState {
    /// `tutorial[-<stop, from 0>]`.
    pub fn for_scene(scene: &str) -> Option<Self> {
        let step = scene.strip_prefix("tutorial")?.trim_start_matches('-').parse().unwrap_or(0);
        Some(Self { step: step.min(STOPS.len() - 1), ..Self::default() })
    }

    /// The app is closing.
    pub fn leave(&mut self) {
        self.desk.leave();
    }

    fn go(&mut self, step: usize, now: f64) {
        if step != self.step && step < STOPS.len() {
            self.step = step;
            self.changed_at = now;
        }
    }
}

/// The tour over everything. An outcome comes once it has faded out.
pub fn show(ctx: &Context, st: &mut TutorialState, app: &mut App) -> TutorialOutcome {
    let t = theme(ctx);
    let screen = ctx.content_rect();
    let now = ctx.input(|i| i.time);
    if st.opened.is_nan() {
        (st.opened, st.changed_at) = (now, now);
    }
    // Enter 0.26s from opacity 0, scale 0.97 and 8px down; exit 0.16s to opacity 0 and
    // scale 0.98 (Settings' dialog motion). The dim backdrop fades with it.
    let closing = !st.closing.is_nan();
    let (op, scale, dy) = if closing {
        let k = widgets::play(ctx, st.closing, 0.0, 0.16, ease);
        if k >= 1.0 && widgets::freeze().is_none() {
            st.desk.clear(app);
            return st.result.clone();
        }
        (1.0 - k, 1.0 - 0.02 * k, 0.0)
    } else {
        let k = widgets::play(ctx, st.opened, 0.0, 0.26, ease);
        (k, 0.97 + 0.03 * k, 8.0 * (1.0 - k))
    };
    // Asked for from the start, so the answer is there by the last stop. (Signing in to one there
    // leaves the others to sign in to.)
    app.editor.chat.providers.want();
    let providers = &app.editor.chat.providers;
    if st.step + 1 < STOPS.len() || !st.asked {
        st.signed_in = providers.any_ready();
        st.asked = st.signed_in || !providers.list.iter().any(|p| p.state == crate::providers::State::Checking);
    }
    let mut out = TutorialOutcome::None;
    // (The keys are its own, but for what is open or typed in on it.)
    if !closing && !st.desk.busy() && ctx.memory(|m| m.focused().is_none()) {
        let key = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        if key(egui::Key::Escape) {
            out = TutorialOutcome::Closed;
        } else if key(egui::Key::ArrowRight) {
            st.go(st.step + 1, now);
        } else if key(egui::Key::ArrowLeft) && st.step > 0 {
            st.go(st.step - 1, now);
        }
    }
    egui::Area::new(Id::NULL.with("tutorial-modal")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        // A plain shadow behind the tour (no blur): it dims the page and swallows clicks.
        ui.allocate_exact_size(screen.size(), Sense::click());
        let dim = if t.dark { 0.6 } else { 0.38 };
        ui.painter().rect_filled(screen, cr(widgets::page_radius(ui.ctx())), Color32::from_rgba_unmultiplied(8, 10, 14, (dim * op.clamp(0.0, 1.0) * 255.0) as u8));
        let c = screen.center().to_vec2();
        let tf = egui::emath::TSTransform::new(c * (1.0 - scale) + vec2(0.0, dy * scale), scale);
        ui.with_visual_transform(tf, |ui| {
            ui.set_opacity(op.clamp(0.0, 1.0));
            let picked = card(ui, st, app, &t, screen);
            if out == TutorialOutcome::None {
                out = picked;
            }
        });
    });
    // Clicks during the exit change nothing; otherwise a result starts the exit.
    if !closing && out != TutorialOutcome::None {
        st.result = out;
        st.closing = now;
        ctx.request_repaint();
    }
    TutorialOutcome::None
}

/// The card: the way through at its top, what this stop is about, its view, and the
/// buttons under that.
const WIDTH: f32 = 1160.0;
const NAV: f32 = 60.0;
const WORDS: f32 = 94.0;
const TRAY: f32 = 590.0;
const FOOT: f32 = 64.0;
/// From the card's edge to the words and buttons, and to the view's own card.
const PAD: f32 = 24.0;
const EDGE: f32 = 10.0;

/// How the tour opens: Ploceus's mark, its name, and whether to take the tour.
fn welcome(ui: &mut Ui, st: &mut TutorialState, app: &mut App, t: &Theme, rect: Rect) -> TutorialOutcome {
    let now = ui.input(|i| i.time);
    let k = widgets::play(ui.ctx(), st.changed_at, 0.0, 0.3, ease);
    let mut ui = widgets::child(ui, rect, "tour-welcome");
    ui.multiply_opacity(k);
    // All of it in the middle; the mark's parts come down from the top of the card.
    let x = rect.center().x;
    let top = rect.center().y - 236.0;
    let over = Rect::from_min_max(pos2(rect.left() + EDGE, rect.top() + EDGE), pos2(rect.right() - EDGE, top + MARK_ROOM));
    st.desk.show(&mut ui, over, Stop::Welcome, app, t);
    let y = top + MARK_ROOM + 14.0;
    put(ui.painter(), pos2(x, y), Align2::CENTER_TOP, galley(&ui, Stop::Welcome.title(), sans(46.0, 720), t.text));
    put(ui.painter(), pos2(x, y + 66.0), Align2::CENTER_TOP, galley(&ui, Stop::Welcome.text(), sans(18.0, 450), t.text2));
    let y = y + 154.0;
    if Pill::new("Take the tour").primary().icon_right(icons::ARROW_RIGHT).height(46.0).pad(24.0).font(sans(15.5, 600)).show_at(&mut ui, pos2(x, y), Align2::CENTER_CENTER).clicked() {
        st.go(1, now);
    }
    if Pill::new("Skip").ghost().height(40.0).font(sans(15.0, 560)).show_at(&mut ui, pos2(x, y + 48.0), Align2::CENTER_CENTER).clicked() {
        if st.signed_in {
            return TutorialOutcome::Closed;
        }
        st.go(STOPS.len() - 1, now);
    }
    TutorialOutcome::None
}

fn card(ui: &mut Ui, st: &mut TutorialState, app: &mut App, t: &Theme, screen: Rect) -> TutorialOutcome {
    let mut out = TutorialOutcome::None;
    let now = ui.input(|i| i.time);
    let size = vec2(WIDTH.min(screen.width() - 32.0), (NAV + WORDS + TRAY + FOOT).min(screen.height() - 32.0));
    let rect = Rect::from_center_size(screen.center(), size);
    let p = ui.painter().clone();
    ui.interact(rect, Id::NULL.with("tutorial-dialog"), Sense::click());
    widgets::card(&p, rect, 24.0, t.bg, Some(t.line), &t.shadow_lg());

    let stop = STOPS[st.step];
    if stop == Stop::Welcome {
        return welcome(ui, st, app, t, rect);
    }
    let last = st.step + 1 == STOPS.len();
    let k = widgets::play(ui.ctx(), st.changed_at, 0.0, 0.3, ease);

    // ---- the way through
    let y = rect.top() + 32.0;
    let mut to = places(ui, pos2(rect.center().x, y), st.step, t);
    if widgets::IconBtn::new(icons::X).size(32.0).icon_size(17.0).color(t.text2).show(ui, pos2(rect.right() - PAD - 9.0, y), "tour-close").on_hover_text("Close").clicked() {
        out = TutorialOutcome::Closed;
    }

    // ---- what it is about
    let mut wui = widgets::child(ui, Rect::from_min_size(rect.min + vec2(0.0, NAV), vec2(rect.width(), WORDS)), "tour-words");
    wui.multiply_opacity(k);
    let at = rect.min + vec2(PAD, NAV);
    put(wui.painter(), at, Align2::LEFT_TOP, galley(&wui, stop.title(), sans(34.0, 700), t.text));
    let text = if stop == Stop::Strength && st.desk.fixed() {
        "Deeper where it bends most, it holds. In your own designs, your agent does this."
    } else {
        stop.text()
    };
    let line = at.y + 58.0;
    put(wui.painter(), pos2(at.x, line), Align2::LEFT_CENTER, galley(&wui, text, sans(17.0, 450), t.text2));
    if !last {
        // What is under it can be used.
        let g = galley(&wui, "Interactive preview", sans(13.0, 560), t.text2);
        let r = Rect::from_min_max(pos2(rect.right() - PAD - g.size().x - 40.0, line - 13.0), pos2(rect.right() - PAD, line + 13.0));
        let p = wui.painter();
        p.rect_filled(r, cr(13.0), t.bg2);
        icons::paint(p, icons::POINTER, pos2(r.left() + 17.0, line), 14.0, t.text2);
        put(p, pos2(r.left() + 29.0, line), Align2::LEFT_CENTER, g);
    }

    // ---- the view, on a card of its own: the ground models stand on, drawn round as a tab is
    let tray = Rect::from_min_max(rect.min + vec2(EDGE, NAV + WORDS), rect.max - vec2(EDGE, FOOT));
    widgets::card(&p, tray, PANEL + INSET, t.viewer, Some(t.line), &t.shadow_sm());
    let mut sui = widgets::child(ui, tray, "tour-views");
    sui.multiply_opacity(k);
    st.desk.show(&mut sui, tray, stop, app, t);
    // (A view's ground is square, and goes over the card's corners and line.)
    crate::editor::round_corners(&p, tray, PANEL + INSET, t.bg);
    p.rect_stroke(tray, cr(PANEL + INSET), Stroke::new(1.0, t.line), StrokeKind::Inside);
    if last {
        // The agents to sign in to, beside a picture.
        let r = tray.shrink(INSET);
        let side = r.with_min_x(r.right() - (r.width() * 0.44).clamp(404.0, 500.0));
        art::show(&mut sui, r.with_max_x(side.left() - INSET), t);
        sui.painter().rect(side, cr(PANEL), t.bg, Stroke::new(1.0, t.line), StrokeKind::Inside);
        let providers = &mut app.editor.chat.providers;
        let h = crate::providers::height(providers);
        let rows = Rect::from_min_size(pos2(side.left() + 20.0, (side.center().y - h / 2.0).max(side.top() + 8.0)), vec2(side.width() - 40.0, h));
        crate::providers::rows(&mut sui, rows, providers, t);
    }

    // ---- the buttons
    let y = rect.bottom() - FOOT / 2.0;
    // (With no agent yet, by way of signing in to one.)
    if !last && Pill::new("Skip tour").ghost().show_at(ui, pos2(rect.left() + PAD - 2.0, y), Align2::LEFT_CENTER).clicked() {
        if st.signed_in { out = TutorialOutcome::Closed } else { to = Some(STOPS.len() - 1) }
    }
    let main = if !last {
        Pill::new("Next").primary().icon_right(icons::ARROW_RIGHT)
    } else if app.editor.chat.providers.any_ready() {
        Pill::new("Start building").primary()
    } else {
        Pill::new("Set up later")
    };
    let resp = main.show_at(ui, pos2(rect.right() - PAD, y), Align2::RIGHT_CENTER);
    if resp.clicked() {
        if last { out = TutorialOutcome::Closed } else { to = Some(st.step + 1) }
    }
    if st.step > 0 && Pill::new("Back").show_at(ui, pos2(resp.rect.left() - 8.0, y), Align2::RIGHT_CENTER).clicked() {
        to = Some(st.step - 1);
    }

    if let Some(i) = to {
        st.go(i, now);
    }
    out
}

/// Where in the tour this is: a bar for each stop, to go to, `mid` in the middle of them.
fn places(ui: &mut Ui, mid: egui::Pos2, step: usize, t: &Theme) -> Option<usize> {
    const BAR: egui::Vec2 = vec2(41.0, 6.0);
    const GAP: f32 = 5.0;
    let mut to = None;
    let left = mid.x - (STOPS.len() as f32 * (BAR.x + GAP) - GAP) / 2.0;
    for (i, s) in STOPS.iter().enumerate() {
        let on = tween(ui.ctx(), Id::NULL.with(("tour-place-on", i)), if i == step { 1.0 } else { 0.0 }, 0.25, ease);
        let r = Rect::from_min_size(pos2(left + i as f32 * (BAR.x + GAP), mid.y - BAR.y / 2.0), BAR);
        let resp = ui.interact(r.expand2(vec2(GAP / 2.0, 10.0)), Id::NULL.with(("tour-place", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, i == step, s.title()));
        let rest = widgets::lerp_color(t.bg3, t.muted, widgets::hover(ui, &resp));
        ui.painter().rect_filled(r, cr(3.0), widgets::lerp_color(rest, t.text, on));
        if resp.on_hover_text(s.title()).clicked() {
            to = Some(i);
        }
    }
    to
}
