//! What the agent showed on the canvas (`crate::shows`), in its reply: a joint or the section as its
//! card, drawn by what draws it at the top left of the model (`Lent`) and moving the same model; a
//! check in short (`Brief`), with the way to all of it. Of any other view the reply only says that
//! the canvas went there. A card is there once, where that was last shown; before that it says the same.

use super::*;
use crate::assembly::{self, Joint, Lent};
use crate::model_view::Pulled;
use crate::model_view::deck::HEAD;
use crate::model_view::hand::sizes::Size;
use crate::model_view::lent::Sliders;
use crate::shows::{Show, View, same};
use crate::simulation::Brief;

/// Something shown, still to be opened: the chat it is in, and since when.
pub(super) struct Due {
    key: (u32, u64),
    show: Show,
    at: f64,
}

/// A call of the tool `show` came in.
pub(super) fn due(key: (u32, u64), show: Show, at: f64) -> Due {
    Due { key, show, at }
}

/// How long something shown waits for the design to be built, and how long after a file was written
/// its build may not have begun.
const WAITS: f64 = 120.0;
const SEEN: f64 = 0.9;
/// All the joints there are have a card when they are this few.
const FEW: usize = 3;
const WENT: f32 = 46.0;

impl ChatState {
    /// The composer has the keyboard.
    pub fn typing(&self) -> bool {
        self.had_focus
    }

    pub fn has_shows(&self) -> bool {
        !self.shows.is_empty()
    }

    /// Chat `thread` is the one `design` is on, seen or not.
    pub fn is_on(&self, design: u32, thread: u64) -> bool {
        self.designs.get(&design).is_some_and(|d| d.current == Some(thread))
    }

    /// What can be opened now, each with its chat and when the user last asked for something.
    pub fn to_show(&mut self, now: f64, built: impl Fn(u32) -> bool) -> Vec<((u32, u64), f64, Show)> {
        let (asked, wrote) = (self.asked, self.wrote);
        let (ready, rest): (Vec<Due>, Vec<Due>) = std::mem::take(&mut self.shows).into_iter().partition(|d| now - wrote >= SEEN && built(d.key.0));
        let (rest, late): (Vec<Due>, Vec<Due>) = rest.into_iter().partition(|d| now - d.at < WAITS);
        self.shows = rest;
        for d in late {
            self.hold(d.key, &d.show);
        }
        ready.into_iter().map(|d| (d.key, asked, d.show)).collect()
    }

    /// The user went there from the chat.
    pub fn went(&mut self, show: &Show) {
        for i in self.designs.values_mut().flat_map(|d| &mut d.threads).flat_map(|t| &mut t.items) {
            if let Item::Shown { show: s, .. } = i && s == show {
                s.held = false;
            }
        }
    }

    /// The canvas does not go there, and the chat says so.
    pub fn hold(&mut self, key: (u32, u64), show: &Show) {
        let items = self.thread_mut(key).into_iter().flat_map(|t| t.items.iter_mut().rev());
        if let Some(s) = items.filter_map(|i| if let Item::Shown { show: s, .. } = i { Some(s) } else { None }).find(|s| *s == show) {
            s.held = true;
        }
    }
}

impl ChatState {
    /// `PLOCEUS_ACT=chat:shows`: a reply that shows the open design's joints and more of it, for
    /// screenshots, with `checks` by name, or `parts:lid`, `sizes:wall:lid_t`, `exploded`. (What is shown last opens.)
    pub fn shows_scene(&mut self, design: u32, checks: &[&str], joints: &[(&'static str, f32)], now: f64) {
        let calls = checks.iter().map(|c| match c.split(':').collect::<Vec<_>>()[..] {
            ["parts", part] => serde_json::json!({"view": "parts", "part": part}),
            ["sizes", ref all @ ..] => serde_json::json!({"view": "sizes", "numbers": all.iter().map(|n| serde_json::json!({"name": n, "unit": "mm"})).collect::<Vec<_>>()}),
            ["exploded"] => serde_json::json!({"view": "exploded"}),
            _ => serde_json::json!({"view": "checks", "check": c}),
        });
        let calls = calls.chain([serde_json::json!({"view": "section", "axis": "y"})]).chain(joints.iter().map(|(j, v)| serde_json::json!({"view": "motion", "joint": j, "value": v})));
        let thread = self.id();
        let mut items = vec![
            Item::User { id: self.id(), text: "How does it open, and what is inside?".into(), attachments: vec![].into(), steer: None },
            Item::Assistant { id: self.id(), text: "It opens on the hinge at the back. Here it is cut through the middle, and part of the way open.".into() },
        ];
        for show in calls.filter_map(|c| Show::read(&c).ok()) {
            items.push(Item::Shown { id: self.id(), show: show.clone() });
            self.shows.push(due((design, thread), show, now));
        }
        items.push(Item::Turn { id: self.id(), seconds: 9, time: "10:24".into(), model: "Sonnet", cost: None, others: String::new(), stopped: false });
        let d = self.design(design);
        d.threads.push(Thread { id: thread, title: "How it opens".into(), items, ..Default::default() });
        d.current = Some(thread);
        (self.list, self.asked) = (false, now);
        self.seen.clear();
    }
}

/// What the chat that is open has to show.
fn all_shown(st: &ChatState, design: u32) -> impl Iterator<Item = (u64, &Show)> {
    let d = st.designs.get(&design);
    let th = d.and_then(|d| d.threads.iter().find(|t| Some(t.id) == d.current));
    th.into_iter().flat_map(|t| &t.items).filter_map(|i| if let Item::Shown { id, show } = i { Some((*id, show)) } else { None })
}

/// Before the chat is drawn: what of the model it has cards of is its to move.
pub(super) fn lend(app: &mut App, ctx: &egui::Context) {
    let Some(design) = app.active else { return };
    let shows: Vec<(u64, Show)> = all_shown(&app.editor.chat, design).map(|(id, s)| (id, s.clone())).collect();
    if !shows.iter().any(|(_, s)| matches!(s.view, View::Motion | View::Section | View::Exploded | View::Checks | View::Sizes) || s.view == View::Parts && s.part.is_some()) {
        return;
    }
    let parts: Vec<&str> = shows.iter().filter(|(_, s)| s.view == View::Parts).filter_map(|(_, s)| s.part.as_deref()).collect();
    let numbers = shows.iter().any(|(_, s)| s.view == View::Sizes);
    app.editor.chat.lent = Lent::take(app, &parts, numbers, now(ctx));
}

/// And after it: the model has them back. Moved here, they are to be seen there.
pub(super) fn give_back(app: &mut App, ctx: &egui::Context, now: f64) {
    if let Some(lent) = app.editor.chat.lent.take()
        && lent.give_back(app, ctx, now)
    {
        app.editor.touched = now;
    }
}

/// The joints it has a card for, by their place among all of them.
fn joints_of(s: &Show, all: &[Joint]) -> Vec<usize> {
    match &s.joint {
        _ if s.view != View::Motion => vec![],
        Some(asked) => assembly::joint_named(all, asked).and_then(|j| all.iter().position(|o| o.name == j.name)).into_iter().collect(),
        None if all.len() <= FEW => (0..all.len()).collect(),
        None => vec![],
    }
}

/// All of `mine` is shown again further on.
fn again(items: &[Item], i: usize, mine: &[usize], all: &[Joint]) -> bool {
    items[i + 1..].iter().any(|o| {
        let Item::Shown { show, .. } = o else { return false };
        let theirs = joints_of(show, all);
        mine.iter().all(|m| theirs.contains(m))
    })
}

/// The same of what is no joint: the section is one, as the exploded view is, and so is each part,
/// each thing asked of a check, and any number.
fn shown_again(items: &[Item], i: usize, s: &Show) -> bool {
    let like = |a: &Option<String>, b: &Option<String>| match (a, b) {
        (Some(a), Some(b)) => same(a, b),
        (a, b) => a.is_none() && b.is_none(),
    };
    let one = |o: &Show| match s.view {
        View::Section | View::Exploded => true,
        View::Sizes => s.numbers.iter().all(|n| o.numbers.iter().any(|m| same(&m.name, &n.name))),
        _ => like(&o.check, &s.check) && like(&o.part, &s.part) && like(&o.about, &s.about),
    };
    items[i + 1..].iter().any(|o| matches!(o, Item::Shown { show: o, .. } if o.view == s.view && one(o)))
}

/// A view's icon, its name, and what of it.
fn words(s: &Show, all: &[Joint]) -> (&'static str, String, String) {
    let pretty = |s: &String| crate::model_view::pretty(s);
    let (icon, name, about) = match s.view {
        View::Parts => (icons::BOX, s.part.as_ref().map_or("Parts".into(), pretty), s.feature.as_ref().map(pretty)),
        View::Sizes => {
            let all: Vec<String> = s.numbers.iter().map(|n| n.label.clone().unwrap_or_else(|| pretty(&n.name))).collect();
            (icons::RULER, all.join(", "), None)
        }
        View::Motion => {
            let j = s.joint.as_ref().and_then(|a| assembly::joint_named(all, a));
            let name = j.map(|j| j.label.clone()).or(s.joint.as_ref().map(pretty)).unwrap_or("Motion".into());
            (icons::COG, name, j.zip(s.value).map(|(j, v)| assembly::place_text(j, assembly::within(j, v))))
        }
        View::Checks => match s.check.as_deref().and_then(crate::shows::group) {
            Some(g) => (g.icon(), g.name().into(), s.part.as_ref().map(pretty)),
            None => (icons::LIST_CHECKS, "Checks".into(), None),
        },
        View::Section => (icons::SECTION, "Section".into(), s.cut()),
        View::Exploded => (icons::EXPLODED, "Exploded view".into(), s.axis.map(|a| format!("along {}", ["X", "Y", "Z"][a]))),
        View::Assembly => (icons::LAYERS, "Assembly".into(), s.step.map(|n| format!("step {n}"))),
        View::Files => (icons::FOLDER, s.file.clone().unwrap_or("Design file".into()), s.line.map(|n| format!("line {n}"))),
        View::History => (icons::HISTORY, "History".into(), None),
    };
    (icon, name, about.unwrap_or_default())
}

pub(super) fn row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], i: usize, pos: Pos2, w: f32) -> f32 {
    let Item::Shown { id, show } = &items[i] else { return 0.0 };
    let born = appear(&mut st.seen, format!("v-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.35, 6.0, ("shown", id));
    // (Lent for as long as the chat is drawn; taken out for the chat's own state to be at hand.)
    let mut lent = st.lent.take();
    let all = lent.as_ref().map_or(&[][..], |l| &l.joints);
    let mine = joints_of(show, all);
    let high = match &mut lent {
        Some(l) if !mine.is_empty() && !again(items, i, &mine, all_of(l)) => card(st, &mut rui, ctx, *id, show, l, &mine, pos, w),
        Some(l) if show.view == View::Section && !shown_again(items, i, show) => cut_card(st, &mut rui, ctx, *id, show, l, pos, w),
        Some(l) if show.view == View::Exploded && !shown_again(items, i, show) => apart_card(st, &mut rui, ctx, *id, show, l, pos, w),
        Some(l) if show.view == View::Parts && !shown_again(items, i, show) && let Some(part) = show.part.as_deref().and_then(|p| l.pages.as_ref()?.named(p)) => part_card(st, &mut rui, ctx, *id, show, l, part, pos, w),
        Some(Lent { sliders: Some(s), .. }) if show.view == View::Sizes && !shown_again(items, i, show) && let all = s.read(&show.numbers, st.sizes.entry(*id).or_default()) && !all.is_empty() => sizes_card(&mut rui, ctx, s, &all, pos, w),
        Some(l) if show.view == View::Checks && show.check.is_some() && !shown_again(items, i, show) && let Some(b) = crate::real::get(l.kind) => check_card(st, &mut rui, ctx, *id, show, b, pos, w),
        _ => {
            let (icon, name, about) = words(show, lent.as_ref().map_or(&[], |l| all_of(l)));
            let verb = if st.shows.iter().any(|d| d.show == *show) { "Opening" } else if show.held { "Open" } else { "Navigated to" };
            if went(&rui, ctx, *id, (icon, verb, &name, &about), pos, w) {
                st.open_show = Some(show.clone());
            }
            WENT
        }
    };
    st.lent = lent;
    high
}

fn all_of(l: &Lent) -> &[Joint] {
    &l.joints
}

/// That the canvas went there, or is to. True when clicked, to go there again.
fn went(ui: &Ui, ctx: &Ctx, id: u64, (icon, verb, name, about): (&'static str, &str, &str, &str), pos: Pos2, w: f32) -> bool {
    let t = &ctx.t;
    let p = ui.painter();
    let r = Rect::from_min_size(pos, vec2(w, WENT));
    let resp = ui.interact(r, gid(("show-went", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{verb} {name}")));
    let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
    p.rect(r, cr(around::ROUND), lerp_color(t.bg, t.bg1, h), Stroke::new(1.0, t.line2), StrokeKind::Inside);
    let (cy, font) = (r.center().y, PROSE - 0.5);
    paint(p, icon, pos2(r.left() + 23.0, cy), 16.0, t.text2);
    let right = r.right() - 46.0;
    let v = put(p, pos2(r.left() + 40.0, cy), Align2::LEFT_CENTER, galley(ui, verb, sans(font, 450), t.text2));
    let n = put(p, pos2(v.right() + 5.0, cy), Align2::LEFT_CENTER, galley_elide(ui, name, sans(font, 600), t.text, right - v.right() - 5.0));
    if !about.is_empty() && right - n.right() > 37.0 {
        put(p, pos2(n.right() + 7.0, cy), Align2::LEFT_CENTER, galley_elide(ui, about, sans(13.5, 450), t.text2, right - n.right() - 7.0));
    }
    paint(p, icons::ARROW_UP_RIGHT, pos2(r.right() - 25.0 + h, cy - h), 15.0, lerp_color(t.text2, t.text, h));
    widgets::ring(p, &resp, r, 16.0, t.accent);
    resp.clicked()
}

/// The joints at `mine`, as on the model's own card. Away from where the agent had it, there is a way
/// back to that.
#[allow(clippy::too_many_arguments)]
fn card(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, id: u64, show: &Show, l: &mut Lent, mine: &[usize], pos: Pos2, w: f32) -> f32 {
    const APART: f32 = 9.0;
    let t = &ctx.t;
    let p = ui.painter().clone();
    let ground = Ground::new(&p);
    let (left, right) = (pos.x + PAD, pos.x + w - PAD);
    let mut y = pos.y + PAD;
    let asked = show.value.filter(|_| mine.len() == 1).map(|v| assembly::within(&l.joints[mine[0]], v));
    for (k, &n) in mine.iter().enumerate() {
        if k > 0 {
            widgets::hline(&p, left + 7.0, right - 7.0, y + APART / 2.0, t.line);
            y += APART;
        }
        let (end, back) = l.joint(ui, gid(("joint-card", id)), n, (left, right), y, asked, ctx.now);
        y = end;
        if back {
            st.open_show = Some(show.clone());
        }
    }
    ground.close(&p, t, pos, w, y + PAD)
}

/// From a card's edge to what is on it.
const PAD: f32 = 4.0;

/// What a card stands on, once it is known how tall it is.
struct Ground(egui::layers::ShapeIdx, egui::layers::ShapeIdx);

impl Ground {
    fn new(p: &Painter) -> Ground {
        Ground(p.add(egui::Shape::Noop), p.add(egui::Shape::Noop))
    }

    /// It ends at `bottom`. How tall that is.
    fn close(self, p: &Painter, t: &Theme, pos: Pos2, w: f32, bottom: f32) -> f32 {
        let r = Rect::from_min_max(pos, pos2(pos.x + w, bottom));
        p.set(self.0, egui::epaint::RectShape::filled(r, cr(around::ROUND), t.bg));
        p.set(self.1, egui::epaint::RectShape::stroke(r, cr(around::ROUND), Stroke::new(1.0, t.line2), StrokeKind::Inside));
        r.height()
    }
}

/// A card's top line: what it is of. With `goes` it is the way there, and true when clicked.
fn head(ui: &mut Ui, ctx: &Ctx, id: u64, (icon, name, about): (&'static str, &str, &str), pos: Pos2, w: f32, goes: bool) -> bool {
    let t = &ctx.t;
    let r = Rect::from_min_size(pos, vec2(w, HEAD));
    let sense = if goes { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(r, gid(("show-head", id)), sense);
    let h = if goes { tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE) } else { 0.0 };
    let p = ui.painter();
    let cy = r.center().y;
    widgets::hline(p, r.left() + 1.0, r.right() - 1.0, r.bottom() - 0.5, t.line);
    if !icon.is_empty() {
        paint(p, icon, pos2(r.left() + 23.0, cy), 16.0, t.text2);
    }
    // (A picture goes there, a little wider.)
    let x = if icon.is_empty() { 52.0 } else { 40.0 };
    let room = w - x - 44.0;
    let n = put(p, pos2(r.left() + x, cy), Align2::LEFT_CENTER, galley_elide(ui, name, sans(PROSE - 0.5, 600), t.text, room));
    let left = room - n.width() - 7.0;
    if !about.is_empty() && left > 30.0 {
        put(p, pos2(n.right() + 7.0, cy), Align2::LEFT_CENTER, galley_elide(ui, about, sans(13.5, 450), t.text2, left));
    }
    if !goes {
        return false;
    }
    let c = pos2(r.right() - 25.0, cy);
    p.rect_filled(Rect::from_center_size(c, vec2(28.0, 28.0)), cr(9.0), alpha(t.bg2, h));
    paint(p, icons::ARROW_UP_RIGHT, c + vec2(h, -h), 15.0, lerp_color(t.text2, t.text, h));
    widgets::ring(p, &resp, r.shrink(3.0), 13.0, t.accent);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Show {name}")));
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// The section, with the controls of the model's own card.
#[allow(clippy::too_many_arguments)]
fn cut_card(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, id: u64, show: &Show, l: &mut Lent, pos: Pos2, w: f32) -> f32 {
    let p = ui.painter().clone();
    let ground = Ground::new(&p);
    head(ui, ctx, id, (icons::SECTION, "Section", ""), pos, w, false);
    let asked = l.cut.asked(show.axis, show.at);
    // (About to be opened, it is not away from there.)
    let comes = st.shows.iter().any(|d| d.show.view == View::Section);
    let (end, back) = l.cut.controls(ui, &ctx.t, Rect::from_min_size(pos, vec2(w, 0.0)), asked, comes);
    if back {
        st.open_show = Some(show.clone());
    }
    ground.close(&p, &ctx.t, pos, w, end)
}

/// The exploded view, the same.
#[allow(clippy::too_many_arguments)]
fn apart_card(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, id: u64, show: &Show, l: &mut Lent, pos: Pos2, w: f32) -> f32 {
    let p = ui.painter().clone();
    let ground = Ground::new(&p);
    head(ui, ctx, id, (icons::EXPLODED, "Exploded view", ""), pos, w, false);
    let asked = Pulled::asked(show.axis);
    let comes = st.shows.iter().any(|d| d.show.view == View::Exploded);
    let (end, back) = l.apart.controls(ui, &ctx.t, Rect::from_min_size(pos, vec2(w, 0.0)), asked, comes);
    if back {
        st.open_show = Some(show.clone());
    }
    ground.close(&p, &ctx.t, pos, w, end)
}

/// A part: the top of its page, and the way to the rest of it.
#[allow(clippy::too_many_arguments)]
fn part_card(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, id: u64, show: &Show, l: &mut Lent, part: &'static str, pos: Pos2, w: f32) -> f32 {
    let p = ui.painter().clone();
    let ground = Ground::new(&p);
    let (_, name, about) = words(show, &[]);
    // (What was bought has its picture on its page.)
    let ours = crate::real::get(l.kind).is_some_and(|b| b.part(part).is_some_and(|p| p.ours));
    let pic = l.preview(part).filter(|_| ours);
    if head(ui, ctx, id, (if pic.is_some() { "" } else { icons::BOX }, &name, &about), pos, w, true) {
        st.open_show = Some(show.clone());
    }
    if let Some((tex, size)) = pic {
        let r = Rect::from_center_size(pos + vec2(28.0, HEAD / 2.0), vec2(34.0, 30.0));
        p.image(tex, crate::viewer::thumb_rect(size, r), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    let mut inside = widgets::child(ui, Rect::from_min_size(pos, vec2(w, 4000.0)), ("part-card", id));
    let tall = HEAD + l.page(&mut inside, &ctx.t, part, pos + vec2(0.0, HEAD), w);
    // (The line under the last of it is the card's own edge.)
    ground.close(&p, &ctx.t, pos, w, pos.y + tall)
}

/// Numbers of the design, each with its slider.
fn sizes_card(ui: &mut Ui, ctx: &Ctx, s: &mut Sliders, all: &[Size], pos: Pos2, w: f32) -> f32 {
    let p = ui.painter().clone();
    let ground = Ground::new(&p);
    let end = s.show(ui, &ctx.t, all, pos + vec2(0.0, 2.0), w);
    ground.close(&p, &ctx.t, pos, w, end + 2.0)
}

/// What a check found of what was asked about, and the way to all of it.
#[allow(clippy::too_many_arguments)]
fn check_card(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, id: u64, show: &Show, b: Arc<crate::real::Build>, pos: Pos2, w: f32) -> f32 {
    let p = ui.painter().clone();
    let ground = Ground::new(&p);
    let (icon, name, about) = words(show, &[]);
    if head(ui, ctx, id, (icon, &name, &about), pos, w, true) {
        st.open_show = Some(show.clone());
    }
    if st.briefs.get(&id).is_none_or(|k| !Arc::ptr_eq(&k.0, &b))
        && let Some(g) = show.check.as_deref().and_then(crate::shows::group)
    {
        let brief = Brief::of(&b, g, show.part.as_deref(), show.about.as_deref());
        st.briefs.insert(id, (b, brief));
    }
    let Some((_, brief)) = st.briefs.get(&id) else { return ground.close(&p, &ctx.t, pos, w, pos.y + HEAD) };
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos + vec2(0.0, HEAD), vec2(w, 4000.0))).id_salt(("check-card", id)));
    let end = brief.show(&mut inside, &ctx.t, "brief");
    ground.close(&p, &ctx.t, pos, w, end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn joint(name: &'static str) -> Joint {
        Joint { name, label: format!("The {name}"), about: None, kind: ploceus_eval::motion::JointKind::Hinge, range: (0.0, 110.0), endless: false, rest: 0.0, moves: vec![format!("{name}_pin")], stopped_by: None, clashes: vec![], snap: None }
    }

    fn shown(id: u64, a: serde_json::Value) -> Item {
        Item::Shown { id, show: Show::read(&a).unwrap() }
    }

    fn chat() -> ChatState {
        let mut st = ChatState::default();
        let asked = Item::User { id: 1, text: "Will the lid clear it?".into(), attachments: vec![].into(), steer: None };
        st.design(1).threads.push(Thread { id: 5, items: vec![asked], ..Default::default() });
        st.design(1).current = Some(5);
        st.live.insert((1, 5), Default::default());
        st.run = Some(Run { design: 1, thread: 5, started: 0.0, stage: 0, live: true });
        st
    }

    #[test]
    fn a_joint_has_one_card_where_it_was_last_shown() {
        let all = [joint("lid"), joint("door"), joint("latch"), joint("tray")];
        let items = [
            shown(1, json!({"view": "motion", "joint": "lid", "value": 90})),
            shown(2, json!({"view": "motion", "joint": "Door"})),
            shown(3, json!({"view": "motion", "joint": "lid_pin"})),
            shown(4, json!({"view": "motion"})),
        ];
        let of = |i: usize, all: &[Joint]| if let Item::Shown { show, .. } = &items[i] { joints_of(show, all) } else { vec![] };
        // By its part, in any case, or by one it moves; all of them only where they are few.
        assert_eq!((0..4).map(|i| of(i, &all)).collect::<Vec<_>>(), [vec![0], vec![1], vec![0], vec![]]);
        assert_eq!(of(3, &all[..2]), [0, 1]);
        assert!(again(&items, 0, &[0], &all) && !again(&items, 1, &[1], &all) && !again(&items, 2, &[0], &all));
        assert!(again(&items, 2, &[0], &all[..2]), "the card of all of them has it");
        // A link says where the joint is to be, as its card would: no further than it goes.
        let far = Show::read(&json!({"view": "motion", "joint": "lid", "value": 400})).unwrap();
        assert_eq!(words(&far, &all), (icons::COG, "The lid".into(), "110°".into()));
    }

    #[test]
    fn a_section_and_each_thing_asked_of_a_check_have_one_card() {
        let items = [
            shown(1, json!({"view": "section", "axis": "x"})),
            shown(2, json!({"view": "checks", "check": "strength", "about": "heavy pull"})),
            shown(3, json!({"view": "checks", "check": "strength"})),
            shown(4, json!({"view": "section", "axis": "y", "at": 4})),
            shown(5, json!({"view": "checks", "check": "Strength", "about": "Heavy_pull"})),
            shown(6, json!({"view": "sizes", "numbers": ["wall"]})),
            shown(7, json!({"view": "sizes", "numbers": ["lid_t", "Wall"]})),
            shown(8, json!({"view": "parts", "part": "lid"})),
            shown(9, json!({"view": "parts", "part": "box"})),
        ];
        let again = |i: usize| if let Item::Shown { show, .. } = &items[i] { shown_again(&items, i, show) } else { false };
        assert_eq!((0..9).map(again).collect::<Vec<_>>(), [true, true, false, false, false, true, false, false, false]);
    }

    #[test]
    fn what_is_shown_is_in_the_reply_and_kept_with_the_chat() {
        let mut st = chat();
        let call = json!({"type": "tool_use", "id": "t1", "name": "mcp__app__show", "input": {"view": "motion", "joint": "lid"}});
        st.apply((1, 5), json!({"type": "text", "text": "It clears the box."}), 1.0);
        st.apply((1, 5), json!({"type": "tool_use", "id": "t1", "name": "mcp__app__show", "input": {"view": "mo"}, "partial": true}), 1.0);
        st.apply((1, 5), call.clone(), 1.0);
        st.apply((1, 5), call, 1.0);
        st.apply((1, 5), json!({"type": "tool_result", "id": "t1", "text": "ok"}), 1.1);
        st.apply((1, 5), json!({"type": "tool_use", "id": "t2", "name": "mcp__app__show", "input": {"view": "kitchen"}}), 1.2);
        st.apply((1, 5), json!({"type": "text", "text": "There is 2 mm to spare."}), 1.3);
        st.apply((1, 5), json!({"type": "result", "idle": true}), 2.0);
        let items = st.thread_mut((1, 5)).unwrap().items.clone();
        assert!(matches!(&items[..], [Item::User { .. }, Item::Assistant { .. }, Item::Shown { .. }, Item::Assistant { .. }, Item::Turn { .. }]));
        // Both halves of the reply and the card between them stay in view: none of it is work.
        assert!(segments(&items).iter().all(|s| matches!(s, Seg::Item(_))));
        // So do the words before it where it was thought about in between, or the design saved; what
        // was said on the way to that does not.
        let thought = || Item::Thinking { id: 90, text: "I'll show the lid.".into(), seconds: 1, streaming: false, started: 0.0 };
        let said = |id, text: &str| Item::Assistant { id, text: text.into() };
        let items = [items[0].clone(), said(91, "I'll look."), thought(), said(92, "It clears the box."), thought(), items[2].clone(), thought(), said(93, "Which board is it?"), items[4].clone()];
        let in_view: Vec<u64> = segments(&items).iter().filter_map(|s| if let Seg::Item(i) = s { Some(item_id(&items[*i])) } else { None }).collect();
        assert!(in_view.contains(&92) && in_view.contains(&93) && !in_view.contains(&91), "{in_view:?}");
        // Shown before the work went on, it is still with the reply, under the line of that work.
        let call = Item::Tool { id: 94, name: "mcp__ploceus__shell", label: String::new(), detail: String::new(), status: Status::Done, writing: false, args: None, output: None, error: false, built: None, pictures: vec![] };
        let items = [items[0].clone(), items[5].clone(), call, items[7].clone(), items[8].clone()];
        let order: Vec<Option<u64>> = segments(&items).iter().map(|s| if let Seg::Item(i) = s { Some(item_id(&items[*i])) } else { None }).collect();
        assert_eq!(order[..4], [Some(1), None, Some(item_id(&items[1])), Some(93)]);
        let mut th = st.thread_mut((1, 5)).unwrap().clone();
        th.used = Some(1);
        let again = load_json(&save_json(&[th]));
        assert!(matches!(&again[0].items[2], Item::Shown { show, .. } if show.joint.as_deref() == Some("lid")));
    }

    #[test]
    fn a_view_opens_once_the_design_is_built() {
        let mut st = chat();
        st.apply((1, 5), json!({"type": "built", "file": "/x/design.weave"}), 10.0);
        st.apply((1, 5), json!({"type": "tool_use", "id": "t1", "name": "mcp__app__show", "input": {"view": "exploded"}}), 10.1);
        assert!(st.to_show(10.5, |_| true).is_empty(), "its build may not have begun");
        assert!(st.to_show(11.5, |_| false).is_empty() && st.has_shows(), "it builds");
        let ready = st.to_show(12.0, |_| true);
        assert_eq!(ready.iter().map(|r| (r.0, r.2.view)).collect::<Vec<_>>(), [((1, 5), View::Exploded)]);
        assert!(!st.has_shows());
        // One whose design never builds is not opened out of the blue.
        st.apply((1, 5), json!({"type": "tool_use", "id": "t2", "name": "mcp__app__show", "input": {"view": "exploded"}}), 20.0);
        assert!(st.to_show(150.0, |_| false).is_empty() && !st.has_shows());
    }
}
