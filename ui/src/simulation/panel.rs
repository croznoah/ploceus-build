//! What the Model tab's card (`model_view/deck.rs`) holds on Checks: the list of questions, and pages
//! for each check and its parts that slide in over it (`parts.rs`). Its buttons stay at
//! the foot; what is between scrolls when it has to. Edits are queued
//! until the borrowed build has been drawn.
use super::answers::{self, Answer, Group, Spot, Status};
use super::tested;
use super::*;
use crate::american::american;
use crate::cells;
use crate::model_view::deck::{BACK, Deck, Mode, Slot as Room};
use crate::theme::alpha;
use egui::StrokeKind;

const FOOT: f32 = 66.;
/// From the card's edge to what is in it.
pub(super) const PAD: f32 = 19.;
/// How long a page takes to slide in, and how far it comes.
const SLIDE: f32 = 0.34;
const TRAVEL: f32 = 36.;

/// Where the card goes in the view.
pub(super) struct Place {
    pub card: Rect,
    slot: Room,
    /// How far the page has slid in, eased.
    slide: f32,
}

pub(super) fn place(ui: &Ui, slot: Room, sim: &mut Sim) -> Place {
    let slide = sim.leaving.map_or(1., |(_, at)| widgets::play(ui.ctx(), at, 0., SLIDE, widgets::ease));
    if slide >= 1. {
        sim.leaving = None;
    }
    let tall = |p: &Page| sim.heights.get(p).copied().unwrap_or(260.) + p.over();
    let body = sim.leaving.map_or(tall(&sim.page), |(p, _)| tall(&p) + (tall(&sim.page) - tall(&p)) * slide);
    let low = foot(sim);
    let room = (slot.most() - low).max(60.);
    let card = slot.card(body.min(room) + low);
    Place { card, slot, slide }
}

/// What the buttons take at the card's foot: nothing, with nothing built to report on.
fn foot(sim: &Sim) -> f32 {
    if sim.nothing { 0. } else { FOOT }
}

impl Page {
    /// What the way back takes, over a page of its own.
    fn over(self) -> f32 {
        if self == Page::List { 0. } else { BACK }
    }
}

/// The card.
#[allow(clippy::too_many_arguments)]
pub(super) fn show(ui: &mut Ui, at: &Place, deck: &mut Deck, sim: &mut Sim, t: &Theme, frame: &Frame<'_>, actions: &mut Actions) {
    // (Its tab picked again: back to the list.)
    let first = deck.mode == Mode::Checks && std::mem::take(&mut deck.first);
    let (card, open) = (at.card, at.slot.open);
    let sid = ui.scope_id().with(("checks-card", frame.project.id));
    let face = deck.face(ui, t, Mode::Checks, &at.slot, card);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(card).id_salt(("checks-card", frame.project.id)));
    ui.set_clip_rect(face.clip.shrink(1.).intersect(ui.clip_rect()));
    ui.multiply_opacity(face.opacity);
    if !face.live {
        ui.disable();
    }
    let ui = &mut ui;
    if open <= 0. {
        return;
    }
    let mut home = (first && sim.page != Page::List).then_some(Page::List);
    if frame.building {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    let top = card.top() + at.slot.head();
    // (The buttons stay at the card's foot while it grows out of another, or shrinks.)
    let (bottom, low) = (face.clip.bottom(), foot(sim));
    let foot = Rect::from_min_max(pos2(card.left(), (bottom - low).max(top)), pos2(card.right(), bottom));
    let body = Rect::from_min_max(pos2(card.left(), top), pos2(card.right(), (card.bottom() - low).max(top)));
    let seen = body.with_max_y(body.bottom().min(foot.top()));
    let edge = |ui: &Ui, y: f32| widgets::hline(ui.painter(), card.left() + 1., card.right() - 1., y, alpha(t.line, open));
    edge(ui, top - 0.5);

    // The page left goes as the one opened comes: on the way back, the other way.
    let way = if sim.leaving.is_some_and(|(p, _)| p.depth() > sim.page.depth()) || sim.page == Page::List { -1. } else { 1. };
    let mut pages = vec![(sim.page, TRAVEL * way * (1. - at.slide), ((at.slide - 0.15) / 0.85).clamp(0., 1.))];
    if let Some((was, _)) = sim.leaving {
        pages.insert(0, (was, -TRAVEL * way * at.slide, (1. - at.slide * 1.8).max(0.)));
    }
    for (page, dx, op) in pages {
        if op <= 0. {
            continue;
        }
        let gone = page != sim.page;
        if let Some(g) = page.group() {
            // (A check of one part goes by its own name: there was nothing to pick from.)
            let up = page.part().and_then(|p| Some((p, frame.found.iter().find(|f| f.group == g).filter(|f| f.parts.len() > 1)?)));
            let name = up.map_or(g.name().into(), |(p, _)| tested::title(p));
            let line = body.with_max_y(top + BACK).translate(vec2(dx, 0.));
            let mut c = widgets::child(ui, line, "back");
            c.set_clip_rect(face.clip.intersect(ui.clip_rect()));
            c.multiply_opacity(op * open);
            if deck.locked {
                let at = pos2(line.left() + PAD, line.center().y);
                widgets::text(&c, c.painter(), at, egui::Align2::LEFT_CENTER, &name, crate::theme::sans(13., 500), t.text2);
            } else {
                if deck::back(&mut c, t, line, &name, up.map_or("All checks", |_| g.name()), true, !gone) {
                    home = Some(up.map_or(Page::List, |_| Page::Group(g)));
                }
            }
        }
        let (body, seen) = (body.with_min_y((top + page.over()).min(body.bottom())), seen.with_min_y((top + page.over()).min(seen.bottom())));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(body.translate(vec2(dx, 0.))).id_salt("body"));
        c.set_clip_rect(seen.intersect(ui.clip_rect()));
        c.multiply_opacity(op * open);
        c.spacing_mut().item_spacing = vec2(8., 0.);
        let out = egui::ScrollArea::vertical().id_salt(("checks-scroll", page)).auto_shrink([false, false]).show(&mut c, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(PAD as i8, 0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                // (A missing material has a row of its own, on the list. While it builds, the parts
                // made so far are shown, which is no failure.)
                if !frame.valid && !frame.building && (page != Page::List || frame.build.diags.iter().any(|d| d.error && d.code != "E0622")) {
                    broken(ui, t, frame, actions);
                }
                match page {
                    // (Of nothing there is nothing to say.)
                    Page::List if sim.nothing => ui.add_space(4.),
                    Page::List => parts::list(ui, t, sim, frame, actions),
                    Page::Group(g) => parts::grid(ui, t, sim, frame, g, actions),
                    Page::Part(g, p) => parts::part(ui, t, sim, frame, g, p, actions),
                }
            });
        });
        let tall = out.content_size.y;
        if sim.heights.get(&page).is_none_or(|h| (h - tall).abs() > 0.25) {
            sim.heights.insert(page, tall);
            ui.ctx().request_repaint();
        }
        // More below the fold: what is there fades out over the foot's rule.
        let below = tall - out.state.clamped_offset().y - body.height();
        if below > 1. {
            deck::fade(ui, seen, (below / 24.).min(1.) * op * open, t);
        }
        if sim.nothing {
            continue;
        }
        let mut c = widgets::child(ui, foot.translate(vec2(dx * 0.5, 0.)), ("foot", page));
        c.set_clip_rect(foot.intersect(ui.clip_rect()));
        c.multiply_opacity(op * open);
        buttons(&mut c, t, sim, frame, page, foot.translate(vec2(dx * 0.5, 0.)), actions);
        if gone {
            ui.interact(card.with_min_y(top), sid.with("gone"), Sense::click_and_drag());
        }
    }
    if !sim.nothing {
        edge(ui, foot.top() + 0.5);
    }
    if let Some(to) = home {
        sim.go(to, widgets::now(ui));
    }
}

/// The buttons at the card's foot.
fn buttons(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, page: Page, foot: Rect, actions: &mut Actions) {
    let row = Rect::from_center_size(foot.center(), vec2(foot.width() - 2. * (PAD - 1.), 36.));
    match page {
        Page::List => {
            if widgets::Pill::new("Export report").icon(icons::DOWNLOAD).height(36.).show_in(ui, row).clicked() {
                actions.export = true;
            }
        }
        // (There is nothing to ask about or to export yet.)
        _ if let Some(trying) = parts::late(sim, frame, page) => {
            let word = if trying { "Solving…" } else { "Solve it again" };
            if widgets::Pill::new(word).icon(icons::ROTATE_CW).primary().height(36.).enabled(!trying).show_in(ui, row).clicked() {
                let checked = page.group().and_then(|g| frame.summary.get(g)).is_some_and(|a| !a.checks.is_empty());
                actions.again = checked;
                // (Without a check to say how long, it gets more time.)
                sim.longer = !checked;
                if !checked {
                    ploceus_eval::studies::again();
                }
                sim.reset_field();
            }
        }
        Page::Group(g) | Page::Part(g, _) => {
            let (word, ask) = asks(sim, frame, g, page.part());
            let mut pill = widgets::Pill::new(word).icon(icons::MESSAGE_SQUARE).height(36.);
            // (It stands out where there is something to put right.)
            if parts::wrong(frame, page) {
                pill = pill.primary();
            }
            if pill.show_in(ui, row).clicked() {
                actions.ask = Some(ask);
            }
        }
    }
    let _ = t;
}

/// What a page's button asks for: to put right what is wrong, to explain what is there, or to
/// add what is missing.
fn asks(sim: &Sim, frame: &Frame<'_>, g: Group, part: Option<&str>) -> (&'static str, String) {
    const FIX: &str = "Ask the agent to fix it";
    let b = frame.build;
    let title = b.design.as_ref().map(|d| d.0.replace('_', " ")).unwrap_or_else(|| frame.project.title.clone());
    let what = g.name().to_lowercase();
    let Some(f) = frame.found.iter().find(|f| f.group == g) else { return ("Ask the agent about this", String::new()) };
    if !f.lacks.is_empty() {
        return ("Ask the agent about this", format!("Would a {what} check make sense for {title}? The app says: {} If it would help, tell me what it needs before you add it.", f.lacks));
    }
    if f.untested || g == Group::Looks {
        let (word, prompt) = g.ask();
        return (if f.untested { "Ask the agent to add this check" } else { word }, format!("{prompt} for {title}. Ask me first for anything you need to know."));
    }
    let Some(a) = frame.summary.get(g) else { return ("Ask the agent about this", String::new()) };
    let Some(p) = part.and_then(|p| f.part(p)) else {
        if f.how().trouble() {
            let wrong: Vec<String> = f.parts.iter().filter(|p| p.how.trouble()).take(6).map(|p| format!("{} ({})", p.name(), parts::wrongs(p))).collect();
            return (FIX, format!("The {what} check of {title} finds something wrong with: {}. Fix it, and keep everything else as it is.", wrong.join(", ")));
        }
        return ("Ask the agent about this", format!("The {what} check of {title} says: {}. {}. Explain what that means for how I would use it, and what I could improve.", a.title, a.line));
    };
    // The load shown, when it is that one that fails.
    if g == Group::Strength
        && let Some(c) = frame.cases.get(sim.choice).filter(|c| c.part == p.part)
        && let (Status::Fail, Some(f)) = (c.status, c.safety)
    {
        let need = c.need.map(|n| format!(", and it needs {}", answers::times(n))).unwrap_or_default();
        let bends = c.moved.zip(c.most).filter(|(m, most)| m > most).map(|(m, most)| format!(" It bends {} mm, over the {} mm allowed.", answers::bend(m), answers::figures(most))).unwrap_or_default();
        let at = sim.spots.first().map(|s| format!(" It is most stressed at the {}.", answers::lower(&s.name))).unwrap_or_default();
        let of = if frame.found.iter().any(|f| f.group == g && f.parts.len() > 1) { format!("The {} of {title}", answers::lower(&p.name())) } else { title };
        return (FIX, format!("{of} fails the {} load of {}: the safety factor is {}{need}.{bends}{at} Fix it, and keep everything else as it is.", answers::lower(&answers::case_name(&c.case)), c.amount, answers::times(f)));
    }
    let of = if p.part.is_empty() { title } else { format!("the {} of {title}", answers::lower(&p.name())) };
    if let Some(r) = p.rows().next().filter(|_| p.how == tested::How::Untested) {
        return ("Ask the agent to set it up", format!("The {what} check of {of} could not run: {}. The build says: {} Add what is missing, or change the check if it makes no sense for this part. Ask me first for anything you need to know.", answers::lower(&r.words), r.more));
    }
    if p.how.trouble() {
        (FIX, format!("The {what} check of {of} says: {}. Fix it, and keep everything else as it is.", parts::wrongs(p)))
    } else {
        let said = [p.value.as_str(), &p.words].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        ("Ask the agent about this", format!("The {what} check of {of} says: {said}. Explain what that means for how I would use it, and what I could improve."))
    }
}

/// The last build failed (what is shown is the one before): it goes to the agent.
fn broken(ui: &mut Ui, t: &Theme, frame: &Frame<'_>, actions: &mut Actions) {
    let b = frame.build;
    let says = if b.parts.is_empty() { "Build failed" } else { "Build failed · last good one shown" };
    if ask_row(ui, t, (icons::TRIANGLE_ALERT, t.bad, t.bad_bg), says, "Ask the agent to fix it") {
        // (The agent sees what is wrong when it builds.)
        actions.ask = Some(crate::chat::FIXES[0].2.into());
    }
}

/// Something the design needs, over the answers: pressed, the agent is asked for it.
pub(super) fn ask_row(ui: &mut Ui, t: &Theme, (icon, color, fill): (&'static str, Color32, Color32), says: &str, ask: &str) -> bool {
    ui.add_space(14.);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::click());
    let lit = widgets::hover_css(ui, &resp);
    let p = ui.painter();
    p.rect_filled(r, 12., fill);
    icons::paint(p, icon, r.left_center() + vec2(22., 0.), 15., color);
    icons::paint(p, icons::CHEVRON_RIGHT, r.right_center() + vec2(-15. + 2. * lit, 0.), 13., color);
    widgets::put(p, r.left_center() + vec2(41., -9.), Align2::LEFT_CENTER, widgets::galley_elide(ui, says, sans(13., 600), t.text, r.width() - 70.));
    widgets::put(p, r.left_center() + vec2(41., 9.), Align2::LEFT_CENTER, widgets::galley(ui, ask, sans(12.5, 400), t.text2));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, says));
    let clicked = resp.on_hover_cursor(CursorIcon::PointingHand).clicked();
    ui.add_space(10.);
    clicked
}

// ---------------------------------------------------------------- how it went

/// A status colour dark enough (light on a dark theme) to read as small text on its own tint.
pub(super) fn ink(t: &Theme, c: Color32) -> Color32 {
    mix(c, if t.dark { 0.78 } else { 0.7 }, t.text)
}

pub(super) fn tone(t: &Theme, s: Status) -> (Color32, Color32) {
    match s {
        Status::Pass => (ink(t, t.ok), t.ok_bg),
        Status::Fail | Status::Error => (ink(t, t.bad), t.bad_bg),
        Status::Warning => (ink(t, t.warn), t.warn_bg),
        Status::Measured | Status::NotTested => (t.text2, t.bg2),
    }
}

/// A status as a mark: the tick, the cross.
pub(super) fn mark(s: Status) -> &'static str {
    match s {
        Status::Pass | Status::Measured => icons::CIRCLE_CHECK,
        Status::Fail | Status::Error => icons::CIRCLE_X,
        Status::Warning => icons::TRIANGLE_ALERT,
        Status::NotTested => icons::CIRCLE_HELP,
    }
}

/// How it should look, from each side, for eyes to hold it against.
pub(super) fn looks(ui: &mut Ui, t: &Theme, b: &Build, a: &Answer) {
    ui.add_space(8.);
    for (from, what) in a.checks.iter().flat_map(|&i| answers::views(&b.checks[i])) {
        if !from.is_empty() {
            ui.label(RichText::new(from).font(sans(12.5, 500)).color(t.text2));
            ui.add_space(3.);
        }
        ui.add(egui::Label::new(RichText::new(what).font(sans(13., 450)).color(t.text)).wrap());
        ui.add_space(14.);
    }
}

/// A sentence of the engine with its names as words: "`bosses.side(+x)`" → "bosses side +x".
pub(crate) fn spoken(s: &str) -> String {
    let words = |(i, x): (usize, &str)| {
        if i % 2 == 0 {
            return x.to_string();
        }
        let c: Vec<char> = x.chars().collect();
        // (The point of a number stays: "`fillet 1.5 mm`".)
        let point = |k: usize| k > 0 && c[k - 1].is_ascii_digit() && c.get(k + 1).is_some_and(char::is_ascii_digit);
        let said: String = c.iter().enumerate().filter(|(_, c)| **c != ')').map(|(k, c)| if *c == '.' && !point(k) || matches!(c, '_' | '(') { ' ' } else { *c }).collect();
        // (The bore of a feature called bore is the bore.)
        match said.split_once(' ') {
            Some((a, b)) if a == b => a.into(),
            _ => said,
        }
    };
    runs::pretty(&american(s).split('`').enumerate().map(words).collect::<String>())
}

/// A part laid flat: its outline and holes, a dashed line where it is bent, and its size.
pub(super) fn pattern(ui: &mut Ui, t: &Theme, f: &ploceus_eval::making::pattern::Flat) {
    const TALL: f32 = 150.;
    let head = caption(ui, t, "Laid flat", None);
    let size = format!("{} × {} mm", ploceus_drawing::num((f.size.x * 10.).round() / 10.), ploceus_drawing::num((f.size.y * 10.).round() / 10.));
    ui.painter().text(head.right_center(), Align2::RIGHT_CENTER, size, sans(12.5, 500), t.text2);
    let w = ui.available_width();
    let k = ((w - 28.) / f.size.x as f32).min((TALL - 28.) / f.size.y as f32);
    let (r, resp) = ui.allocate_exact_size(vec2(w, f.size.y as f32 * k + 28.), Sense::hover());
    tile(ui.painter(), t, r, 12., 0.);
    let zero = r.center() + vec2(-0.5 * f.size.x as f32 * k, 0.5 * f.size.y as f32 * k);
    let on = |p: ploceus_geom::Vec2| zero + vec2(p.x as f32 * k, -p.y as f32 * k);
    let p = ui.painter();
    for c in &f.cuts {
        let pts: Vec<Pos2> = c.points(0.2 / k as f64).into_iter().map(on).collect();
        p.add(egui::Shape::closed_line(pts, Stroke::new(1.25, t.text)));
    }
    let near = resp.hover_pos();
    let mut told = None;
    for b in &f.folds {
        let (x, y) = (on(b.from), on(b.to));
        // The one pointed at says how it is bent.
        let lit = near.is_some_and(|n| (nearest(x, y, n) - n).length() < 6.) && told.is_none();
        if lit {
            told = Some(format!("{}° {}, {} mm inside", ploceus_drawing::num((b.angle * 10.).round() / 10.), if b.up { "up" } else { "down" }, ploceus_drawing::num(b.r)));
        }
        let ink = if b.up { t.accent } else { ink(t, t.warn) };
        p.extend(egui::Shape::dashed_line(&[x, y], Stroke::new(if lit { 2. } else { 1.25 }, ink), 5., 3.5));
    }
    if let Some(s) = told {
        resp.on_hover_text_at_pointer(s);
    }
}

/// The point of the line from `a` to `b` nearest to `p`.
fn nearest(a: Pos2, b: Pos2, p: Pos2) -> Pos2 {
    let d = b - a;
    a + d * ((p - a).dot(d) / d.length_sq().max(1e-6)).clamp(0., 1.)
}

/// Whether the heat page shows where the heat ends up, or how it gets there.
pub(super) fn when(ui: &mut Ui, sim: &mut Sim) {
    use ploceus_eval::studies::Course;
    const WAYS: [(widgets::SegOpt<'static>, Option<Course>); 3] =
        [(widgets::SegOpt::label("Settled"), None), (widgets::SegOpt::label("Warming up"), Some(Course::Warms)), (widgets::SegOpt::label("Cooling down"), Some(Course::Cools))];
    let Some(Source::Heat(_, now)) = &sim.source else { return };
    let was = WAYS.iter().position(|w| w.1 == sim.course.unwrap_or(now.map(|n| n.0))).unwrap_or(0);
    let mut i = was;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
    let opts = WAYS.map(|w| w.0);
    widgets::segmented(ui, r.left_center() - vec2(1., 0.), Align2::LEFT_CENTER, "heat-when", &opts, &mut i, true);
    if i != was {
        sim.course = Some(WAYS[i].1);
        ui.ctx().request_repaint();
    }
    ui.add_space(4.);
}

/// Which load of a part, where several fit and no check says.
pub(super) fn offered(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, g: Group, part: &str) {
    let all: Vec<_> = super::study::offers(b, g).into_iter().filter(|x| x.part == part).collect();
    if all.len() < 2 {
        return;
    }
    let name = |x: &super::study::Asked| answers::case_name(&x.case);
    let at = sim.offer.min(all.len() - 1);
    let mut to = None;
    widgets::combo(ui, t, "offered", &name(&all[at]), ui.available_width(), |ui| {
        for (i, x) in all.iter().enumerate() {
            if widgets::menu_item(ui, t, &name(x), i == at) {
                to = Some(i);
                ui.close();
            }
        }
    });
    if let Some(i) = to {
        sim.offer = i;
        sim.longer = false;
    }
    ui.add_space(14.);
}

/// What a study found: the places it marks, and what to know about it.
#[allow(clippy::too_many_arguments)]
pub(super) fn study(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, asked: &super::study::Asked, told: Option<&super::study::Told>, spots: &[Spot], a: &Answer, actions: &mut Actions) {
    if let Some(e) = sim.study.error.clone() {
        // (The engine says how to ask again in a check; here a click does.)
        let slow = answers::ran_out(&e);
        amber(ui, t, &if slow { "This one ran out of time.".into() } else { runs::pretty(&e.replace('`', "")) });
        ui.add_space(8.);
        if slow && !a.checks.is_empty() && frame.valid && !frame.building && link(ui, t, "Solve it again") {
            actions.again = true;
            sim.reset_field();
        }
        ui.add_space(8.);
        return;
    }
    let Some(f) = told else {
        // (Without a check the headline says so.)
        if a.checks.is_empty() {
            return;
        }
        rule(ui, t);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
        widgets::spinner(ui, r.left_center() + vec2(7., 0.), 13., t.muted);
        ui.painter().text(r.left_center() + vec2(21., 0.), Align2::LEFT_CENTER, "Solving it in 3D…", sans(13., 500), t.text2);
        return;
    };
    let (first, second) = spots.split_at(f.more.map_or(spots.len(), |m| m.2.min(spots.len())));
    if !first.is_empty() {
        places(ui, t, sim, f.list.0, f.list.1, first);
        ui.add_space(6.);
    }
    if let (Some((title, unit, from)), false) = (f.more, second.is_empty()) {
        places_from(ui, t, sim, title, unit, second, from);
        ui.add_space(6.);
    }
    if !f.lines.is_empty() && !frame.building && frame.valid {
        ui.add_space(4.);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
        let word = if f.holes.len() == 1 { "Cut this hole".into() } else { format!("Cut these {} holes", f.holes.len()) };
        if widgets::Pill::new(&word).icon(icons::PLUS).height(36.).show_in(ui, r).on_hover_text("Writes them at the end of the part").clicked() {
            match ploceus_eval::studies::at_end_of(frame.text, asked.part, &f.lines) {
                Some((at, text)) => {
                    let mut slip = None;
                    actions.replace(frame.text, at..at, text, &mut slip);
                    sim.slip = slip;
                }
                None => sim.slip = Some(format!("{} is not written in this file.", runs::pretty(asked.part))),
            }
        }
        if let Some(s) = &sim.slip {
            ui.add_space(8.);
            amber(ui, t, s);
        }
        ui.add_space(12.);
    }
    if let Some(s) = &f.sweep {
        sweep(ui, t, s);
        ui.add_space(12.);
    }
    if !f.facts.is_empty() {
        cards(ui, t, &f.facts);
        ui.add_space(12.);
    }
    for n in &f.notes {
        brief(ui, t, n);
        ui.add_space(8.);
    }
}

/// How far it goes at each speed, with the speeds it is shaken at behind it and the worst of them
/// marked. It is drawn in from the slow end.
fn sweep(ui: &mut Ui, t: &Theme, s: &super::study::Sweep) {
    const TALL: f32 = 128.;
    let head = caption(ui, t, "Movement by speed", None);
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, TALL), Sense::hover());
    tile(ui.painter(), t, r, 12., 0.);
    let plot = Rect::from_min_max(r.min + vec2(12., 14.), r.max - vec2(12., 24.));
    let (a, b) = (s.points[0].0, s.points[s.points.len() - 1].0);
    let top = s.points.iter().map(|p| p.1).fold(1e-9, f32::max) * 1.04;
    // (Each doubling of the speed is as wide as the next.)
    let x = |hz: f32| plot.left() + plot.width() * ((hz / a).ln() / (b / a).ln()).clamp(0., 1.);
    let y = |mm: f32| plot.bottom() - plot.height() * (mm / top).clamp(0., 1.);
    let at = |hz: f32| {
        let i = s.points.partition_point(|p| p.0 < hz).clamp(1, s.points.len() - 1);
        let (p, q) = (s.points[i - 1], s.points[i]);
        p.1 + (q.1 - p.1) * ((hz - p.0) / (q.0 - p.0).max(1e-6)).clamp(0., 1.)
    };
    let id = ui.scope_id().with(("sweep", s.worst.to_bits(), s.points.len()));
    let now = widgets::now(ui);
    let since = ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
    let drawn = widgets::play(ui.ctx(), since, 0.05, 0.7, widgets::ease);
    let p = ui.painter();
    let band = Rect::from_min_max(pos2(x(s.tried.0) - 1., plot.top() - 4.), pos2(x(s.tried.1) + 1., plot.bottom()));
    p.rect_filled(band, 4., alpha(t.accent, 0.14 * drawn));
    widgets::hline(p, plot.left(), plot.right(), plot.bottom(), t.line2);
    let end = plot.left() + plot.width() * drawn;
    let line: Vec<Pos2> = s.points.iter().map(|q| pos2(x(q.0), y(q.1))).filter(|q| q.x <= end).collect();
    p.add(egui::Shape::line(line, Stroke::new(1.75, t.accent)));
    // What is pointed at, or else the worst of the speeds it is shaken at.
    let near = resp.hover_pos().map(|q| a * (b / a).powf(((q.x - plot.left()) / plot.width()).clamp(0., 1.)));
    let hz = near.unwrap_or(s.worst);
    let mark = pos2(x(hz), y(at(hz)));
    if drawn > 0.98 || near.is_some() {
        p.line_segment([pos2(mark.x, plot.bottom()), mark], Stroke::new(1., t.line2));
        p.circle(mark, 4., t.accent, Stroke::new(2., t.raised));
    }
    let said = format!("{} mm at {} rpm", answers::figures(at(hz) as f64), answers::figures((60. * hz as f64).round()));
    p.text(head.right_center(), Align2::RIGHT_CENTER, said, sans(12.5, 500), t.text2);
    let rpm = |hz: f32| format!("{} rpm", answers::figures(((60. * hz as f64) / 10.).round() * 10.));
    p.text(pos2(plot.left(), r.bottom() - 7.), Align2::LEFT_BOTTOM, rpm(a), sans(11., 500), t.muted);
    p.text(pos2(plot.right(), r.bottom() - 7.), Align2::RIGHT_BOTTOM, rpm(b), sans(11., 500), t.muted);
}

/// The first thing to do about a warning, for people: no code, and sides by their names.
pub(super) fn todo(fix: &str) -> String {
    // (After its colon is how, in the design's own language or in words.)
    let end = [". ", "; ", ", `", ": `", " (", ", or "].iter().filter_map(|x| fix.find(x)).min().unwrap_or(fix.len());
    let said = fix[..end].trim_end_matches('.').trim_end_matches(" as the part's last line");
    // (One that opens with why goes straight to what to do.)
    let said = said.split_once(": ").filter(|(why, _)| why.len() > 50).map_or(said, |x| x.1);
    let mut s = runs::pretty(&spoken(said));
    for (side, word) in [("+x", "right"), ("-x", "left"), ("+y", "back"), ("-y", "front"), ("+z", "top"), ("-z", "bottom")] {
        s = s.replace(&format!("{side} side"), &format!("{word} side"));
    }
    s
}

// ---------------------------------------------------------------- shared pieces

/// A small heading over rows, with how many there are.
pub(super) fn caption(ui: &mut Ui, t: &Theme, text: &str, count: Option<usize>) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
    let said = ui.painter().text(r.left_center(), Align2::LEFT_CENTER, text, sans(12.5, 500), t.text2);
    if let Some(n) = count {
        ui.painter().text(pos2(said.right() + 7., r.center().y), Align2::LEFT_CENTER, n, sans(12.5, 500), t.muted);
    }
    r
}

pub(super) fn rule(ui: &mut Ui, t: &Theme) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    widgets::hline(ui.painter(), r.left(), r.right(), r.center().y, t.line);
}

/// A chevron that turns over as what it opens does.
pub(super) fn chevron(ui: &Ui, t: &Theme, at: Pos2, open: bool, lit: f32, salt: impl std::hash::Hash + std::fmt::Debug) {
    let k = widgets::anim(ui, ui.scope_id().with(("chevron", salt)), open, 0.26);
    icons::paint_rotated(ui.painter(), icons::CHEVRON_DOWN, at, 14., lerp_color(t.text2, t.text, lit), k * std::f32::consts::PI);
}

/// What opens under a line, growing to its own height and back. Its height is what it was drawn
/// at last, so it may change while it is open. As it opens the page goes along, to where all of it
/// is in sight with the line it is under.
pub(super) fn reveal(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug + Copy, open: bool, add: impl FnOnce(&mut Ui)) {
    let id = ui.scope_id().with(("reveal", salt));
    let k = widgets::tween(ui.ctx(), id, if open { 1. } else { 0. }, if open { 0.3 } else { 0.24 }, widgets::ease);
    let was_open = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or(id.with("open"), open), open));
    if open != was_open {
        ui.data_mut(|d| d.insert_temp(id.with("opening"), open));
    }
    if k <= 0. {
        return;
    }
    let (at, width) = (ui.cursor().min, ui.available_width());
    let was = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.);
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(width, 4000.))).id_salt(("reveal", salt)));
    if k < 1. {
        c.set_clip_rect(Rect::from_min_size(at - vec2(PAD, 0.), vec2(width + 2. * PAD, was * k)).intersect(ui.clip_rect()));
        c.multiply_opacity(k);
    }
    add(&mut c);
    let now = c.min_rect().height();
    if (now - was).abs() > 0.25 {
        ui.data_mut(|d| d.insert_temp(id, now));
        ui.ctx().request_repaint();
    }
    let (r, _) = ui.allocate_exact_size(vec2(width, now.min(if k < 1. { was.max(1.) } else { now }) * k), Sense::hover());
    if open && ui.data(|d| d.get_temp(id.with("opening"))).unwrap_or(false) {
        ui.scroll_to_rect_animation(Rect::from_min_max(r.min - vec2(0., LINE), r.max + vec2(0., 12.)), None, egui::style::ScrollAnimation::none());
        if k >= 1. {
            ui.data_mut(|d| d.insert_temp(id.with("opening"), false));
        }
    }
}

/// The height of a line that opens a section.
const LINE: f32 = 42.;

/// A line that opens a section: quiet, as what it holds can wait. Returns whether it was clicked.
pub(super) fn section(ui: &mut Ui, t: &Theme, title: &str, open: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), LINE), Sense::click());
    let lit = widgets::hover_css(ui, &resp);
    widgets::hline(ui.painter(), r.left(), r.right(), r.top() + 0.5, t.line);
    let k = widgets::anim(ui, resp.id.with("open"), open, 0.2);
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, title, sans(13., 500), lerp_color(t.text2, t.text, lit.max(k)));
    chevron(ui, t, r.right_center() - vec2(7., 0.), open, lit, title);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A reading in large type.
#[derive(Clone, Debug)]
pub(super) struct Stat {
    pub label: String,
    pub value: f32,
    /// "×" and "°" are set against the figure, any other unit after it.
    pub unit: String,
    pub sub: String,
    pub bad: bool,
}

/// Places on the model, each with its reading: the one picked is marked in the view, and its
/// button goes there.
pub(super) fn places(ui: &mut Ui, t: &Theme, sim: &mut Sim, title: &str, unit: &str, spots: &[Spot]) {
    places_from(ui, t, sim, title, unit, spots, 0);
}

/// The same for the ones from the `from`th on, in a list of their own.
fn places_from(ui: &mut Ui, t: &Theme, sim: &mut Sim, title: &str, unit: &str, spots: &[Spot], from: usize) {
    const H: f32 = 38.;
    let head = caption(ui, t, title, None);
    ui.painter().text(head.right_center(), Align2::RIGHT_CENTER, unit, sans(12.5, 500), t.text2);
    let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), H * spots.len() as f32), Sense::hover());
    let id = ui.scope_id().with(("places", title));
    let on = sim.on_spot() && (from..from + spots.len()).contains(&sim.spot);
    let y = widgets::tween(ui.ctx(), id.with("at"), sim.spot.clamp(from, from + spots.len().max(1) - 1) as f32 - from as f32, 0.28, widgets::ease);
    let k = widgets::anim(ui, id.with("on"), on, 0.2);
    ui.painter().rect_filled(Rect::from_min_size(all.min + vec2(-9., H * y), vec2(all.width() + 18., H)), 12., alpha(t.bg2, k));
    for (i, s) in spots.iter().enumerate() {
        let r = Rect::from_min_size(all.min + vec2(0., H * i as f32), vec2(all.width(), H));
        let resp = ui.interact(r.expand2(vec2(9., 0.)), id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let picked = on && sim.spot == from + i;
        let lit = widgets::hover_css(ui, &resp);
        if !picked {
            ui.painter().rect_filled(r.expand2(vec2(9., 0.)), 12., alpha(t.bg2, 0.45 * lit));
        }
        let eye = Rect::from_center_size(r.right_center() - vec2(8., 0.), vec2(26., 26.));
        let go = ui.interact(eye, id.with(("go", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let near = widgets::hover_css(ui, &go);
        let p = ui.painter();
        p.rect_filled(eye, 8., alpha(t.bg3, near));
        icons::paint(p, icons::FOCUS, eye.center(), 14., lerp_color(t.muted, t.text, near.max(if picked { 0.7 } else { 0.35 * lit })));
        p.circle_filled(r.left_center() + vec2(5., 0.), 4.5, if sim.strained { s.color() } else { t.muted });
        let v = widgets::galley(ui, &s.value, sans(13., 560), t.text);
        let left = r.right() - 27. - v.size().x;
        widgets::put(p, pos2(left, r.center().y), Align2::LEFT_CENTER, v);
        widgets::put(p, r.left_center() + vec2(21., 0.), Align2::LEFT_CENTER, widgets::galley_elide(ui, &s.name, sans(13., 500), t.text, left - r.left() - 31.));
        let gone = go.on_hover_text("Go to it").clicked();
        if gone || resp.clicked() {
            sim.spot = from + i;
            (sim.selected, sim.fault) = (None, None);
            sim.at_peaks();
            sim.sample = None;
            sim.look = Some(gone);
            ui.ctx().request_repaint();
        }
    }
}

/// A line of a section: what it is, and its value. With an icon, that goes first.
pub(super) fn fact(ui: &mut Ui, t: &Theme, icon: Option<&'static str>, label: &str, value: &str) -> Rect {
    fact_with(ui, t, icon, label, value, 0.)
}

/// `fact` with `room` left free at the end.
pub(super) fn fact_with(ui: &mut Ui, t: &Theme, icon: Option<&'static str>, label: &str, value: &str, room: f32) -> Rect {
    let (r, at) = fact_line(ui, t, icon, label);
    let g = widgets::galley_elide(ui, value, sans(13., 560), t.text, r.right() - room - at - 14.);
    widgets::put(ui.painter(), r.right_center() - vec2(room, 0.), Align2::RIGHT_CENTER, g)
}

/// The line itself and its label. Returns it and where the label ends.
pub(super) fn fact_line(ui: &mut Ui, t: &Theme, icon: Option<&'static str>, label: &str) -> (Rect, f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
    let mut x = r.left();
    if let Some(i) = icon {
        icons::paint(ui.painter(), i, pos2(x + 7.5, r.center().y), 14., t.muted);
        x += 24.;
    }
    let at = ui.painter().text(pos2(x, r.center().y), Align2::LEFT_CENTER, label, sans(13., 500), t.text2);
    (r, at.right())
}

/// The eye at the end of a line, which shows or hides that in the view.
pub(super) fn eye(ui: &mut Ui, t: &Theme, line: Rect, shown: bool, what: &str) -> bool {
    let r = Rect::from_center_size(pos2(line.right() - 8., line.center().y), vec2(24., 24.));
    let resp = ui.interact(r, ui.scope_id().with(("eye", what)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let lit = widgets::hover_css(ui, &resp);
    ui.painter().rect_filled(r, 8., alpha(t.bg2, lit));
    let k = widgets::anim(ui, resp.id.with("shown"), shown, 0.18);
    let ink = lerp_color(t.text2, t.text, lit);
    icons::paint(ui.painter(), icons::EYE, r.center(), 15., alpha(ink, k));
    icons::paint(ui.painter(), icons::EYE_OFF, r.center(), 15., alpha(mix(ink, 0.75, t.muted), 1. - k));
    resp.on_hover_text(format!("{} {what}", if shown { "Hide" } else { "Show" })).clicked()
}

pub(super) fn box_frame(ui: &mut Ui, fill: Color32, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE.fill(fill).inner_margin(egui::Margin::symmetric(12, 10)).corner_radius(widgets::cr(12.)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

pub(super) fn note(ui: &mut Ui, t: &Theme, text: &str) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(american(text)).font(sans(12., 400)).color(t.text2)).wrap())
}

/// The first thing a sentence of the engine says, for people: no quotes, brackets or asides.
fn first(s: &str) -> String {
    let end = [". ", "; ", " [", ": `", " (say", " (cached"].iter().filter_map(|x| s.find(x)).min().unwrap_or(s.len());
    runs::pretty(&s[..end].trim_end_matches('.').replace('`', ""))
}

/// A sentence of the engine on a card of its own, cut to what it says first: the rest shows on hover.
fn brief(ui: &mut Ui, t: &Theme, said: &str) {
    let g = widgets::galley_lh(ui, &american(&first(said)), sans(12.5, 500), t.text, ui.available_width() - 24., 17., 2);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 18.), Sense::hover());
    let lit = widgets::hover_css(ui, &resp);
    tile(ui.painter(), t, r, 12., lit);
    widgets::put(ui.painter(), r.left_center() + vec2(12., 0.), Align2::LEFT_CENTER, g);
    resp.on_hover_text(american(said));
}

/// Small readings, two to a row.
pub(super) fn cards(ui: &mut Ui, t: &Theme, all: &[(String, String)]) {
    let all: Vec<_> = all.iter().map(|(k, v)| cells::Cell::new(v.as_str()).label(k.as_str())).collect();
    cells::add(ui, &all, t);
}

/// Short words side by side, each in a pill, under what they have in common.
pub(super) fn tags(ui: &mut Ui, t: &Theme, title: &str, all: &[String]) {
    ui.label(RichText::new(title).font(sans(12., 500)).color(t.text2));
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        for s in all {
            let g = widgets::galley(ui, s.clone(), sans(12., 500), t.text);
            let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 20., 25.), Sense::hover());
            ui.painter().rect(r, 12.5, alpha(t.bg2, 0.6), Stroke::new(1., t.line), StrokeKind::Inside);
            widgets::put(ui.painter(), r.center(), Align2::CENTER_CENTER, g);
        }
    });
}

pub(super) fn amber(ui: &mut Ui, t: &Theme, text: &str) {
    box_frame(ui, t.warn_bg, |ui| {
        ui.add(egui::Label::new(RichText::new(text).font(sans(12.5, 500)).color(ink(t, t.warn))).wrap());
    });
}

pub(super) fn link(ui: &mut Ui, t: &Theme, text: &str) -> bool {
    ui.add(egui::Label::new(RichText::new(text).font(sans(12.5, 600)).color(t.text)).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A round-cornered surface on the card, for a list or a link.
pub(super) fn tile(p: &egui::Painter, t: &Theme, r: Rect, radius: f32, lit: f32) {
    p.rect(r, radius, alpha(t.bg2, 0.35 + 0.5 * lit), Stroke::new(1., t.line), StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_are_said_as_words_and_numbers_keep_their_point() {
        assert_eq!(super::spoken("between `bosses.side(+x)` and `top_rim`"), "Between bosses side +x and top rim");
        assert_eq!(super::spoken("round them: `fillet 1.5 mm` on those edges"), "Round them: fillet 1.5 mm on those edges");
        assert_eq!(super::spoken("`bore.bore` (58 mm²)"), "Bore (58 mm²)");
    }

    #[test]
    fn a_fix_says_what_to_do_without_the_code_for_it() {
        assert_eq!(super::todo("print it on its -x side, `part bracket print: -x {` (760 mm² of support there), or chamfer the edge"), "Print it on its left side");
        assert_eq!(super::todo("chamfer the bottom edges: `foot = chamfer edges(shape.bottom) 0.4` as the part's last line"), "Chamfer the bottom edges");
        assert_eq!(super::todo("hook it on: a peg needs a lip or a hook behind the board (a straight peg levers out)"), "Hook it on: a peg needs a lip or a hook behind the board");
        assert_eq!(super::todo("a falling part stops on any flat stretch and wedges in a narrow gap: slope every floor; then check it"), "Slope every floor");
    }
}
