//! What the Model tab's card (`model_view/deck.rs`) holds on Checks: the list of questions, sorted into what needs
//! attention and what is fine, and a page for each that slides in over it. Its buttons stay at
//! the foot; what is between scrolls when it has to. Edits are queued
//! until the borrowed build has been drawn.
use super::answers::{self, Answer, Group, Spot, Status};
use super::*;
use crate::american::american;
use crate::cells;
use crate::model_view::deck::{BACK, Deck, HEAD, Mode, Slot as Room};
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
    let room = (slot.room - HEAD - low).max(60.);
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
    let mut home = first && sim.page != Page::List;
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

    // The page left goes as the one opened comes: back to the list, the other way.
    let way = if sim.page == Page::List { -1. } else { 1. };
    let mut pages = vec![(sim.page, TRAVEL * way * (1. - at.slide), ((at.slide - 0.15) / 0.85).clamp(0., 1.))];
    if let Some((was, _)) = sim.leaving {
        pages.insert(0, (was, -TRAVEL * way * at.slide, (1. - at.slide * 1.8).max(0.)));
    }
    for (page, dx, op) in pages {
        if op <= 0. {
            continue;
        }
        let gone = page != sim.page;
        if let Page::Group(g) = page {
            let line = body.with_max_y(top + BACK).translate(vec2(dx, 0.));
            let mut c = widgets::child(ui, line, "back");
            c.set_clip_rect(face.clip.intersect(ui.clip_rect()));
            c.multiply_opacity(op * open);
            if deck.locked {
                let at = pos2(line.left() + PAD, line.center().y);
                widgets::text(&c, c.painter(), at, egui::Align2::LEFT_CENTER, g.name(), crate::theme::sans(13., 500), t.text2);
            } else {
                home |= deck::back(&mut c, t, line, g.name(), "All checks", true, !gone);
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
                // (A missing material has a row of its own, on the list.)
                if !frame.valid && !sim.historical() && (page != Page::List || frame.build.diags.iter().any(|d| d.error && d.code != "E0622")) {
                    broken(ui, t, frame, actions);
                }
                match page {
                    // (Of nothing there is nothing to say.)
                    Page::List if sim.nothing => ui.add_space(4.),
                    Page::List => list(ui, t, sim, frame, actions),
                    Page::Group(Group::Strength) => strength::show(ui, t, sim, frame, actions),
                    Page::Group(g) => other(ui, t, sim, frame, g, actions),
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
    if home {
        if sim.historical() {
            sim.reset_field();
            sim.refit = true;
        }
        sim.go(Page::List, widgets::now(ui));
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
        Page::Group(g) if let Some(trying) = late(sim, frame, g) => {
            let word = if trying { "Solving…" } else { "Solve it again" };
            if widgets::Pill::new(word).icon(icons::ROTATE_CW).primary().height(36.).enabled(!trying).show_in(ui, row).clicked() {
                let checked = frame.summary.get(g).is_some_and(|a| !a.checks.is_empty());
                actions.again = checked;
                // (Without a check to say how long, it gets more time.)
                sim.longer = !checked;
                if !checked {
                    ploceus_eval::studies::again();
                }
                sim.reset_field();
            }
        }
        Page::Group(g) => {
            let (word, ask) = asks(sim, frame, g);
            // (It stands out where there is something to put right.)
            let wrong = frame.summary.get(g).is_some_and(|a| a.status.trouble()) || g == Group::Strength && frame.cases.get(sim.choice).is_some_and(|c| c.status.trouble());
            let mut pill = widgets::Pill::new(if wrong { "Ask agent to fix it" } else { "Ask agent" }).icon(icons::MESSAGE_SQUARE).height(36.);
            if wrong {
                pill = pill.primary();
            }
            if pill.show_in(ui, row).on_hover_text(word).clicked() {
                actions.ask = Some(ask);
            }
        }
    }
    let _ = t;
}

/// The page has nothing to show, as its solve ran out of time; whether it is being tried again.
fn late(sim: &Sim, frame: &Frame<'_>, g: Group) -> Option<bool> {
    if sim.page != Page::Group(g) || !frame.valid || !(g.studied() || matches!(g, Group::Heat | Group::Fatigue)) {
        return None;
    }
    let a = frame.summary.get(g)?;
    if sim.study.result.as_ref().is_some_and(|f| f.told.is_some()) {
        return None;
    }
    let picked = sim.subject.filter(|i| a.checks.contains(i));
    let mut of = picked.into_iter().chain(a.checks.iter().copied().filter(|_| picked.is_none()));
    let failed = sim.study.error.as_deref().is_some_and(slow);
    if a.checks.is_empty() {
        return failed.then_some(false);
    }
    let own = g.studied() && sim.study.error.is_none() && sim.source.is_some();
    of.all(|i| answers::out_of_time(&frame.build.checks[i])).then_some(frame.building || own)
}

/// A run's error says that it ran out of time.
fn slow(e: &str) -> bool {
    answers::ran_out(e)
}

/// What a page's button asks for: to put right what is wrong, to explain what is there, or to
/// add what is missing.
fn asks(sim: &Sim, frame: &Frame<'_>, g: Group) -> (&'static str, String) {
    let b = frame.build;
    let title = b.design.as_ref().map(|d| d.0.replace('_', " ")).unwrap_or_else(|| frame.project.title.clone());
    let a = frame.summary.get(g);
    if g == Group::Strength
        && let Some(c) = frame.cases.get(sim.choice)
    {
        if let (Status::Fail, Some(f)) = (c.status, c.safety) {
            let need = c.need.map(|n| format!(", and it needs {}", answers::times(n))).unwrap_or_default();
            let bends = c.moved.zip(c.most).filter(|(m, most)| m > most).map(|(m, most)| format!(" It bends {} mm, over the {} mm allowed.", answers::bend(m), answers::figures(most))).unwrap_or_default();
            let at = sim.spots.first().map(|s| format!(" It is most stressed at the {}.", answers::lower(&s.name))).unwrap_or_default();
            let prompt = format!("{title} fails the {} load of {}: the safety factor is {}{need}.{bends}{at} Fix it, and keep everything else as it is.", answers::lower(&answers::case_name(&c.case)), c.amount, answers::times(f));
            return ("Ask the agent to fix it", prompt);
        }
    }
    let prompt = match a.filter(|a| a.status != Status::NotTested) {
        Some(a) if a.status.trouble() => format!("The {} check of {title} says: {}. {}. Fix it, and keep everything else as it is.", g.name().to_lowercase(), a.title, a.line),
        Some(a) => format!("The {} check of {title} says: {}. {}. Explain what that means for how I would use it, and what I could improve.", g.name().to_lowercase(), a.title, a.line),
        None => {
            let (word, prompt) = g.ask();
            return (word, format!("{prompt} for {title}. Ask me first for anything you need to know."));
        }
    };
    (if a.is_some_and(|a| a.status.trouble()) { "Ask the agent to fix it" } else { "Ask the agent to explain it" }, prompt)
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
fn ask_row(ui: &mut Ui, t: &Theme, (icon, color, fill): (&'static str, Color32, Color32), says: &str, ask: &str) -> bool {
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

// ---------------------------------------------------------------- the list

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

fn list(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, actions: &mut Actions) {
    let of = |f: fn(Status) -> bool| frame.summary.groups.iter().filter(|a| f(a.status)).collect::<Vec<_>>();
    let trouble = of(Status::trouble);
    let fine = of(|s| matches!(s, Status::Pass | Status::Measured));
    let rest = of(|s| s == Status::NotTested);
    let mut open = None;
    // Without a material there is nothing to weigh or load: ask for it, before the answers.
    let bare: Vec<_> = frame.build.parts.iter().filter(|p| p.ours && p.of.is_none()).map(|p| p.name).collect();
    if let Some(first) = bare.first() {
        let of = if bare.len() == 1 { runs::pretty(first) } else { format!("{} parts", bare.len()) };
        if ask_row(ui, t, (icons::BOX, t.warn, t.warn_bg), &format!("{of}: no material"), "Ask the agent to choose one") {
            let names: Vec<String> = bare.iter().map(|n| format!("`{n}`")).collect();
            actions.ask = Some(format!("Choose a material for {}, and how each is made. Ask me if it depends on how I will use it.", names.join(", ")));
        }
    }
    for (name, some) in [("Needs attention", &trouble), ("Results", &fine)] {
        if some.is_empty() {
            continue;
        }
        caption(ui, t, name, Some(some.len()));
        for (i, a) in some.iter().enumerate() {
            if row(ui, t, a, i > 0) {
                open = Some(a.group);
            }
        }
        ui.add_space(4.);
    }
    // What the design says nothing about waits behind a line, unless that is all there is.
    if !rest.is_empty() {
        let alone = trouble.is_empty() && fine.is_empty();
        let shown = sim.untested.unwrap_or(alone);
        if section(ui, t, "Not tested", Some((&rest.len().to_string(), t.text2)), shown) {
            sim.untested = Some(!shown);
        }
        reveal(ui, "untested", shown, |ui| {
            for (i, a) in rest.iter().enumerate() {
                if row(ui, t, a, i > 0) {
                    open = Some(a.group);
                }
            }
            ui.add_space(6.);
        });
    }
    if let Some(g) = open {
        sim.go(Page::Group(g), widgets::now(ui));
    }
}

fn row(ui: &mut Ui, t: &Theme, a: &Answer, rule: bool) -> bool {
    let (fg, bg) = tone(t, a.status);
    // (What needs attention says why; what holds has a tick, and a measurement is only that.)
    let word = a.status.trouble().then(|| widgets::galley(ui, a.status.word(), sans(11.5, 560), fg));
    let ticked = a.status == Status::Pass;
    let taken = word.as_ref().map_or(if ticked { 24. } else { 0. }, |g| g.size().x + 18.);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::click());
    let lit = widgets::hover_css(ui, &resp);
    let press = widgets::anim(ui, resp.id.with("press"), resp.is_pointer_button_down_on(), 0.16);
    let x = r.left() + 41.;
    if rule {
        widgets::hline(ui.painter(), x, r.right(), r.top(), alpha(t.line, 1. - lit));
    }
    ui.painter().rect_filled(r.expand2(vec2(9., -2.)), 13., alpha(t.bg2, 0.6 * lit));
    let w = r.right() - 32. - taken - x;
    let cut = widgets::text_width(ui, &a.short, sans(12.5, 400)) > w;
    widgets::scaled(ui, r.center(), 1. - 0.012 * press, |ui| {
        let p = ui.painter();
        let tile = Rect::from_min_size(pos2(r.left(), r.center().y - 15.5), vec2(31., 31.));
        p.rect_filled(tile, 10., lerp_color(t.bg2, t.bg3, lit));
        icons::paint(p, a.group.icon(), tile.center(), 15., lerp_color(t.text2, t.text, 0.4 + 0.6 * lit));
        if let Some(word) = &word {
            let pill = Rect::from_center_size(pos2(r.right() - 25. - word.size().x / 2. - 7., r.center().y), vec2(word.size().x + 16., 21.));
            p.rect_filled(pill, 10.5, bg);
            widgets::put(p, pill.center(), Align2::CENTER_CENTER, word.clone());
        } else if ticked {
            icons::paint(p, icons::CHECK, pos2(r.right() - 32., r.center().y), 15., fg);
        }
        icons::paint(p, icons::CHEVRON_RIGHT, pos2(r.right() - 6. + 2. * lit, r.center().y), 13., lerp_color(t.muted, t.text, lit));
        widgets::put(p, pos2(x, r.center().y - 9.5), Align2::LEFT_CENTER, widgets::galley_elide(ui, a.group.name(), sans(13., 600), t.text, w));
        widgets::put(p, pos2(x, r.center().y + 9.5), Align2::LEFT_CENTER, widgets::galley_elide(ui, &a.short, sans(12.5, 400), t.text2, w));
    });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", a.group.name(), a.status.word())));
    let clicked = resp.clicked();
    // (All of it, where the row has less.)
    let tip = match a.line.is_empty() {
        true if cut => a.short.clone(),
        false if cut || a.short != a.line => a.line.clone(),
        _ => String::new(),
    };
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if !tip.is_empty() {
        resp.on_hover_text(tip);
    }
    clicked
}

// ---------------------------------------------------------------- the other pages

fn other(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, g: Group, actions: &mut Actions) {
    let b = frame.build;
    let Some(a) = frame.summary.get(g) else {
        if sim.page == Page::Group(g) {
            sim.go(Page::List, widgets::now(ui));
        }
        return;
    };
    ui.add_space(1.);
    // What the page's own run found, in words. (Going out, it shows what it did.)
    let told = sim.study.result.as_ref().filter(|_| sim.page == Page::Group(g)).and_then(|f| f.told.clone());
    let working = g.studied() && sim.page == Page::Group(g) && sim.source.is_some() && told.is_none() && sim.study.error.is_none();
    // The answer, with its mark. A check has the last word; without one, what was found.
    // (The one picked, where the page shows its run.)
    let picked = sim.subject.filter(|i| g.studied() && a.checks.contains(i)).map(|i| {
        let c = &b.checks[i];
        let status = match c.pass {
            Some(true) => Status::Pass,
            Some(false) => Status::Fail,
            None => Status::Error,
        };
        (if status == Status::Fail { answers::failure(c, &frame.reads[i]) } else { answers::sentence(c, &frame.reads[i]) }, status)
    });
    let late = late(sim, frame, g);
    let (said, status) = match &told {
        _ if late == Some(true) => ("Solving it again…", Status::NotTested),
        _ if late == Some(false) => ("Ran out of time", Status::Warning),
        // (The build ran out of time for the check, and this page did not.)
        Some(f) if g.studied() && sim.subject.filter(|i| a.checks.contains(i)).map_or_else(|| a.checks.iter().all(|&i| answers::out_of_time(&b.checks[i])), |i| answers::out_of_time(&b.checks[i])) => (f.title.as_str(), if f.bad { Status::Warning } else { Status::Measured }),
        _ if picked.is_some() => picked.as_ref().map(|p| (p.0.as_str(), p.1)).unwrap_or((a.title.as_str(), a.status)),
        Some(f) if g.studied() && a.checks.is_empty() => (f.title.as_str(), if f.bad { Status::Warning } else { Status::Measured }),
        None if working && a.checks.is_empty() => ("Working it out…", Status::NotTested),
        _ => (a.title.as_str(), a.status),
    };
    // (Where nothing is tested yet the page says what would be.)
    let bare = a.checks.is_empty() && told.is_none() && !working && late.is_none() && a.status == Status::NotTested;
    let busy = working && a.checks.is_empty() || late == Some(true);
    let resp = headline(ui, t, (!busy).then_some(status), said, bare.then(|| g.about()));
    if !bare {
        resp.on_hover_text(g.about());
    }
    if late.is_some() {
        if a.checks.is_empty() {
            offered(ui, t, sim, b, a);
        }
        note(ui, t, "This happens when the computer is busy.");
        ui.add_space(16.);
        return;
    }

    if g == Group::Heat && matches!(sim.source, Some(Source::Heat(..))) {
        when(ui, sim);
    }
    if g.studied() {
        offered(ui, t, sim, b, a);
    }
    // (Of the part it shows, once one is picked: two parts' readings side by side say little.)
    let of = match &sim.source {
        Some(Source::Study(x)) if g.studied() && sim.subject.is_some() => Some(x.part),
        _ => None,
    };
    let mut figures = figures_of(b, frame.reads, a, of.filter(|p| a.checks.iter().any(|&i| frame.reads[i].part == Some(p))));
    if let Some(f) = &told {
        // (Over time, the page is about that: its own readings, not the settled ones.)
        if g == Group::Heat || figures.is_empty() {
            figures = f.stats.clone();
        } else if figures.len() == 1 {
            figures.extend(f.stats.iter().find(|s| s.label != figures[0].label && s.unit != figures[0].unit).cloned());
        }
    }
    if !figures.is_empty() {
        stats(ui, t, &figures);
        ui.add_space(16.);
    }
    if late.is_none() && (g != Group::Making || a.warnings.iter().any(|&i| !answers::of_making(&b.diags[i].code))) {
        warnings(ui, t, sim, b, a, said);
    }
    let spots = std::mem::take(&mut sim.spots);
    if g == Group::Printability && !spots.is_empty() {
        places(ui, t, sim, "Needs support", "Area", &spots);
        ui.add_space(8.);
    }
    if g == Group::Making {
        making(ui, t, sim, b, &spots);
    }
    match (sim.source.clone(), g) {
        (Some(Source::Wear(l)), Group::Fatigue) if !spots.is_empty() => {
            let times = answers::figures(l.cycles);
            places(ui, t, sim, "Wears out first", "Limit used", &spots);
            ui.add_space(4.);
            let top = sim.study.result.as_ref().and_then(|f| f.places_of(field::Metric::Wear).first()).map_or(0., |p| p.value as f64);
            if top > 1.25 * l.says {
                cards(ui, t, &[("Loads to last".into(), times), ("Without sharp edges".into(), format!("{}%", answers::figures(l.says)))]);
            } else {
                cards(ui, t, &[("Loads to last".into(), times)]);
            }
            ui.add_space(12.);
        }
        (Some(Source::Study(asked)), _) if g.studied() => study(ui, t, sim, frame, &asked, told.as_deref(), &spots, a, actions),
        (Some(Source::Heat(_, Some(_))), Group::Heat) if !spots.is_empty() => {
            if let Some(f) = &told {
                places(ui, t, sim, f.list.0, f.list.1, &spots);
            }
            ui.add_space(4.);
        }
        (Some(Source::Heat(..)), Group::Heat) if sim.study.error.is_some() => {
            amber(ui, t, &sim.study.error.clone().unwrap_or_default());
            ui.add_space(12.);
        }
        (Some(Source::Heat(case, None)), Group::Heat) if !spots.is_empty() => {
            let maps = b.analysis.as_ref().map(|m| m.heat.as_slice()).unwrap_or_default();
            let room = maps.iter().find(|m| m.case == case).map(|m| m.ambient);
            places(ui, t, sim, "Hottest places", "Temperature", &spots);
            ui.add_space(4.);
            if let Some(room) = room {
                let mut of = vec![("Air around it".to_string(), format!("{} °C", answers::figures(room)))];
                if maps.len() > 1 {
                    of.push(("Heat case".into(), answers::case_name(&case)));
                }
                cards(ui, t, &of);
                ui.add_space(12.);
            }
        }
        _ => {}
    }
    sim.spots = spots;
    if g == Group::Looks {
        looks(ui, t, b, a);
    }
    if g == Group::Printability
        && let [p] = b.prints.as_slice()
        && !matches!(p.how, ploceus_eval::printing::How::Modelled)
    {
        cards(ui, t, &[("Printed".into(), runs::pretty(answers::lies(p)))]);
        ui.add_space(14.);
    }
    if g == Group::Size {
        weights(ui, t, sim, b, &figures);
    }
    if g == Group::Stability && a.checks.is_empty() {
        forms::push_test(ui, t, sim, b, actions);
        ui.add_space(16.);
    }
    design_checks(ui, t, sim, frame, a, a.open || fails(b, a) || a.checks.len() > 1 && g.studied(), actions);
}

/// More than one of its checks fails, and the headline has only the first.
pub(super) fn fails(b: &Build, a: &Answer) -> bool {
    a.checks.iter().filter(|&&i| b.checks[i].pass == Some(false)).count() > 1
}

/// The page's answer: the one thing on it in large type, with its mark (none: it is being worked
/// out), and a line under it.
pub(super) fn headline(ui: &mut Ui, t: &Theme, status: Option<Status>, said: &str, under: Option<&str>) -> egui::Response {
    // (A measurement is neither good nor bad.)
    let left = if status == Some(Status::Measured) { 0. } else { 29. };
    let w = ui.available_width() - left;
    let title = widgets::galley_lh(ui, said, sans(19., 650), t.text, w, 24., 3);
    let under = under.map(|s| widgets::galley_lh(ui, s, sans(13., 450), t.text2, w, 18., 4));
    let high = title.size().y;
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), high + under.as_ref().map_or(0., |g| g.size().y + 5.)), Sense::hover());
    let at = r.min + vec2(10., 12.);
    match status {
        Some(Status::Measured) => {}
        Some(s) => icons::paint(ui.painter(), mark(s), at, 20., tone(t, s).0),
        None => widgets::spinner(ui, at, 16., t.text2),
    }
    widgets::put(ui.painter(), r.min + vec2(left, 0.), Align2::LEFT_TOP, title);
    if let Some(g) = under {
        widgets::put(ui.painter(), r.min + vec2(left, high + 5.), Align2::LEFT_TOP, g);
    }
    ui.add_space(18.);
    resp
}

/// How it should look, from each side, for eyes to hold it against.
fn looks(ui: &mut Ui, t: &Theme, b: &Build, a: &Answer) {
    for (from, what) in a.checks.iter().flat_map(|&i| answers::views(&b.checks[i])) {
        if !from.is_empty() {
            ui.label(RichText::new(from).font(sans(12.5, 500)).color(t.text2));
            ui.add_space(3.);
        }
        ui.add(egui::Label::new(RichText::new(what).font(sans(13., 450)).color(t.text)).wrap());
        ui.add_space(14.);
    }
}

/// What it weighs in all, where the figures over it do not say, and each part's share behind a line.
fn weights(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, figures: &[Stat]) {
    let h = answers::heft(b);
    if h.grams <= 0. {
        return;
    }
    let grams = |g: f64| format!("{} g", answers::figures(g));
    let mut more = vec![];
    let mut add = |name: &str, value: String| {
        if !figures.iter().any(|s| s.label == name) {
            more.push((name.to_string(), value));
        }
    };
    if h.printed {
        add("Weight, printed", grams(h.grams));
    }
    if !h.printed || (h.solid / h.grams - 1.).abs() > 0.02 {
        add("Weight, solid", grams(h.solid));
    }
    if h.metres > 0. {
        add("Filament", format!("{} m", answers::figures(h.metres)));
    }
    if !more.is_empty() {
        cards(ui, t, &more);
        ui.add_space(14.);
    }
    let each = answers::weights(b);
    if each.len() < 2 {
        return;
    }
    if section(ui, t, "Weight by part", None, sim.parts_open) {
        sim.parts_open = !sim.parts_open;
    }
    reveal(ui, "weights", sim.parts_open, |ui| {
        for (name, n, g) in &each {
            let (name, value) = if *n > 1 { (format!("{name} ×{n}"), format!("{} each", grams(*g))) } else { (name.clone(), grams(*g)) };
            fact(ui, t, None, &name, &value);
        }
        ui.add_space(10.);
    });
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

/// How the parts are made: each on a card, what is wrong with them as places to go to, what to do
/// about the one picked, and what is fine as it is.
fn making(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, spots: &[Spot]) {
    let title = |m: &ploceus_eval::making::Making| crate::model_view::menu::made_title(m.made).to_string();
    if !spots.is_empty() {
        let found = answers::unmade(b);
        if b.makings.len() > 1 {
            // Each problem over the parts that have it.
            let mut from = 0;
            while from < spots.len() {
                let kind = &spots[from].name;
                let n = spots[from..].iter().take_while(|s| s.name == *kind).count();
                let parts: Vec<Spot> = (from..from + n).map(|i| Spot { name: found.get(i).map_or(String::new(), |u| u.part()), value: String::new(), ..spots[i].clone() }).collect();
                places_from(ui, t, sim, kind, "", &parts, from);
                ui.add_space(8.);
                from += n;
            }
        } else {
            places(ui, t, sim, "To change", "", spots);
        }
        let more = b.makings.iter().map(|m| m.found.len()).sum::<usize>().saturating_sub(found.iter().map(|u| u.times).sum());
        if more > 0 {
            note(ui, t, &format!("And {more} more"));
        }
        ui.add_space(6.);
        if let Some(f) = found.get(sim.spot).map(|u| u.finding) {
            let r = ui.available_rect_before_wrap();
            let w = r.width() - 24.;
            let says = widgets::galley_lh(ui, &spoken(&f.says), sans(12.5, 500), t.text, w, 17., 5);
            let fix = widgets::galley_lh(ui, &spoken(f.fix.split(": `draft").next().unwrap_or_default()), sans(12.5, 400), t.text2, w, 17., 5);
            let (r, _) = ui.allocate_exact_size(vec2(r.width(), says.size().y + fix.size().y + 28.), Sense::hover());
            tile(ui.painter(), t, r, 12., 0.);
            let y = says.size().y;
            widgets::put(ui.painter(), r.min + vec2(12., 11.), Align2::LEFT_TOP, says);
            widgets::put(ui.painter(), r.min + vec2(12., 17. + y), Align2::LEFT_TOP, fix);
        }
        ui.add_space(14.);
    }
    // The part laid flat: the one the picked spot is on, or each in turn.
    let picked = answers::unmade(b).get(sim.spot).map(|u| u.making.part.clone());
    let flat: Vec<_> = b.makings.iter().filter_map(|m| Some((m, m.flat.as_ref()?.as_ref().ok()?))).collect();
    let at = flat.iter().position(|(m, _)| Some(&m.part) == picked.as_ref()).unwrap_or(0);
    let shown = if flat.len() > 3 { at..at + 1 } else { 0..flat.len() };
    for (m, f) in &flat[shown] {
        pattern(ui, t, if flat.len() > 1 { Some(&m.part) } else { None }, f);
        ui.add_space(14.);
    }
    // How many are made each way.
    let lines: Vec<(String, String)> = match b.makings.as_slice() {
        [m] => vec![("Made".into(), title(m)), ("Of".into(), m.material.into())],
        many => {
            let mut ways: Vec<(String, usize)> = vec![];
            for m in many {
                match ways.iter_mut().find(|w| w.0 == title(m)) {
                    Some(w) => w.1 += 1,
                    None => ways.push((title(m), 1)),
                }
            }
            ways.into_iter().map(|(w, n)| (w, format!("{n} part{}", if n == 1 { "" } else { "s" }))).collect()
        }
    };
    cards(ui, t, &lines);
    ui.add_space(14.);
}

/// A part laid flat: its outline and holes, a dashed line where it is bent, and its size.
fn pattern(ui: &mut Ui, t: &Theme, part: Option<&str>, f: &ploceus_eval::making::pattern::Flat) {
    const TALL: f32 = 150.;
    let head = caption(ui, t, &part.map_or("Laid flat".into(), |p| format!("{} laid flat", runs::pretty(p))), None);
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
fn when(ui: &mut Ui, sim: &mut Sim) {
    use ploceus_eval::studies::Course;
    const WAYS: [(widgets::SegOpt<'static>, Option<Course>); 3] =
        [(widgets::SegOpt::label("Settled"), None), (widgets::SegOpt::label("Warming up"), Some(Course::Warms)), (widgets::SegOpt::label("Cooling down"), Some(Course::Cools))];
    let Some(Source::Heat(_, now)) = &sim.source else { return };
    let was = WAYS.iter().position(|w| w.1 == sim.course.unwrap_or(*now)).unwrap_or(0);
    let mut i = was;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
    let opts = WAYS.map(|w| w.0);
    widgets::segmented(ui, r.left_center() - vec2(1., 0.), Align2::LEFT_CENTER, "heat-when", &opts, &mut i, true);
    if i != was {
        sim.course = Some(WAYS[i].1);
        ui.ctx().request_repaint();
    }
    ui.add_space(16.);
}

/// Which part, where several fit and no check says.
fn offered(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, a: &Answer) {
    if !a.checks.is_empty() {
        return;
    }
    let all = super::study::offers(b, a.group);
    if all.len() < 2 {
        return;
    }
    let name = |x: &super::study::Asked| if all.iter().filter(|y| y.part == x.part).count() > 1 { format!("{} · {}", runs::pretty(x.part), answers::case_name(&x.case)) } else { runs::pretty(x.part) };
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
fn study(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, asked: &super::study::Asked, told: Option<&super::study::Told>, spots: &[Spot], a: &Answer, actions: &mut Actions) {
    if let Some(e) = sim.study.error.clone() {
        // (The engine says how to ask again in a check; here a click does.)
        let slow = slow(&e);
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

/// The readings worth a large figure: two of the group's checks that measure something against
/// a limit (a failed one first), or a size that has none.
fn figures_of(b: &Build, reads: &[Read], a: &Answer, part: Option<&str>) -> Vec<Stat> {
    let mut of: Vec<(bool, Stat)> = a
        .checks
        .iter()
        .filter_map(|&i| {
            let c = &b.checks[i];
            if part.is_some_and(|p| reads[i].part != Some(p)) {
                return None;
            }
            let mut m = answers::measured(c, &reads[i])?;
            // (Two that measure the same say what of.)
            let kin = |&&j: &&usize| answers::measured(&b.checks[j], &reads[j]).is_some_and(|x| x.name == m.name);
            if part.is_none() && a.checks.iter().filter(kin).count() > 1 && reads[i].part.is_some() {
                m.name = format!("{} · {}", m.name, answers::subject(c, &reads[i]).to_lowercase());
            }
            Some((c.pass == Some(false), Stat { label: m.name, value: m.value, unit: m.unit, sub: m.limit, bad: c.pass == Some(false) }))
        })
        .collect();
    of.sort_by_key(|(bad, _)| !bad);
    of.truncate(2);
    if of.is_empty() && a.group == Group::Size {
        let h = answers::heft(b);
        let mut add = |label: &str, value: f64, unit: &str| of.push((false, Stat { label: label.into(), value: value as f32, unit: unit.into(), sub: String::new(), bad: false }));
        if h.grams > 0. {
            add(if h.printed { "Weight, printed" } else { "Weight, solid" }, h.grams, "g");
        }
        if h.metres > 0. {
            add("Filament", h.metres, "m");
        }
    }
    of.into_iter().map(|(_, s)| s).collect()
}

/// "All 5 passed", "1 of 3 failed", and its colour.
fn tally(b: &Build, checks: &[usize], t: &Theme) -> (String, Color32) {
    let all = checks.len();
    let n = |f: fn(&crate::real::Check) -> bool| checks.iter().filter(|&&i| f(&b.checks[i])).count();
    let (failed, passed) = (n(|c| c.pass == Some(false)), n(|c| c.pass == Some(true)));
    match (failed, passed) {
        (0, p) if p == all => (match all { 1 => "Passed".into(), 2 => "Both passed".into(), n => format!("All {n} passed") }, t.text2),
        (0, p) => (if all == 1 { "No answer".into() } else { format!("{} without an answer", all - p) }, tone(t, Status::Warning).0),
        (f, _) => (if all == 1 { "Failed".into() } else { format!("{f} of {all} failed") }, tone(t, Status::Fail).0),
    }
}

/// The design's own checks, behind a line that says how they went. `open`: they say what is not
/// over them, until it is clicked.
pub(super) fn design_checks(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, a: &Answer, open: bool, actions: &mut Actions) {
    let b = frame.build;
    // (A look has no answer of its own: its page is what it says.)
    let checks: Vec<usize> = a.checks.iter().copied().filter(|&i| !b.checks[i].look).collect();
    if checks.is_empty() {
        return;
    }
    let open = sim.checks_open.unwrap_or(open) || a.group == Group::Stability && sim.form.open;
    let (said, ink) = tally(b, &checks, t);
    // (One by itself says what it is of, as "Passed" alone could be of all there is on the page.)
    let one = if let [i] = checks[..] { Some(answers::name(&b.checks[i], &frame.reads[i])) } else { None };
    if section(ui, t, one.as_deref().unwrap_or("Checks in the design"), Some((&said, ink)), open) {
        sim.checks_open = Some(!open);
    }
    let apart = a.group.studied() || a.group == Group::Heat;
    reveal(ui, "design-checks", open, |ui| {
        for line in answers::told(b, frame.reads, &checks, apart) {
            self::line(ui, t, frame, sim, a, &line, checks.len() == 1, actions);
        }
        if a.group == Group::Stability {
            ui.add_space(6.);
            forms::push_test(ui, t, sim, b, actions);
        }
        ui.add_space(10.);
    });
}

/// What one check says, or several that ask the same, opening to what is behind it. (`lone`: there
/// is no other to open instead.)
#[allow(clippy::too_many_arguments)]
fn line(ui: &mut Ui, t: &Theme, frame: &Frame<'_>, sim: &mut Sim, a: &Answer, line: &answers::Line, lone: bool, actions: &mut Actions) {
    let b = frame.build;
    let i = line.checks[0];
    let (c, r) = (&b.checks[i], &frame.reads[i]);
    let mut text = line.text.clone();
    if line.checks.len() > 1 || c.text.starts_with("meshes(") {
    } else if let Some((_, tail)) = c.text.split_once("case:") {
        text.push_str(&format!(" · {}", runs::pretty(tail.split([',', ')']).next().unwrap_or_default().trim())));
    } else if b.parts.iter().filter(|p| !p.reference).count() > 1 && r.part.is_some() {
        text.push_str(&format!(" · {}", answers::subject(c, r)));
    }
    let status = match c.pass {
        Some(true) => Status::Pass,
        Some(false) => Status::Fail,
        None if c.detail.trim().is_empty() => Status::NotTested,
        None => Status::Error,
    };
    let selected = lone || sim.selected == Some(i);
    if lone {
        note(ui, t, &text);
        ui.add_space(6.);
    } else if check_row(ui, t, &text, status, selected, i) {
        sim.selected = (!selected).then_some(i);
        // (Its own run is what the page shows from here on.)
        if !selected && (a.group.studied() || a.group == Group::Heat) {
            sim.subject = Some(i);
            sim.course = None;
        }
    }
    reveal(ui, ("check", i), selected, |ui| {
        ui.add_space(2.);
        box_frame(ui, t.bg2, |ui| {
            ui.spacing_mut().item_spacing.y = 5.;
            if line.checks.len() > 1 {
                for &i in &line.checks {
                    let c = &b.checks[i];
                    ui.add(egui::Label::new(RichText::new(answers::subject(c, &frame.reads[i])).font(sans(12.5, 500)).color(t.text)).wrap()).on_hover_text(&c.detail);
                }
                return;
            }
            // (All the build said is a hover away; the agent reads it too.)
            ui.add(egui::Label::new(RichText::new(&c.text).font(mono(11.5, 600)).color(t.text)).wrap()).on_hover_text(&c.detail);
            if let Some(f) = c.detail.split_once("fix: ").map(|x| x.1) {
                note(ui, t, &first(f));
            } else if c.pass.is_none() {
                note(ui, t, &first(&c.detail)).on_hover_text(&c.detail);
            }
            if is_structural(&c.text) && !frame.building {
                let (word, to) = if c.text.contains("fine: true") { ("Let the build choose the solve", without_fine(&c.text)) } else { ("Always use the finer solve here", with_fine(&c.text)) };
                if let Some(to) = to
                    && link(ui, t, word)
                {
                    actions.fine = Some((c.text.clone(), to));
                }
            }
        });
        ui.add_space(6.);
    });
}

/// What the build warns of, each with what to do about it: two of them, the rest behind a line.
/// `said`: the page's headline, which need not be said again.
pub(super) fn warnings(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, a: &Answer, said: &str) {
    const SHOWN: usize = 2;
    if a.warnings.is_empty() {
        return;
    }
    caption(ui, t, "To fix", None);
    ui.spacing_mut().item_spacing.y = 5.;
    let one = |ui: &mut Ui, i: usize| {
        let d = &b.diags[i];
        let title = answers::warning(d);
        // (Where it needs support is listed over this.)
        let known = title == said || d.code == "W0751" && a.group == Group::Printability;
        advice(ui, t, (!known).then_some(title.as_str()), d);
    };
    for &i in a.warnings.iter().take(SHOWN) {
        one(ui, i);
    }
    ui.add_space(14.);
    let more = a.warnings.len().saturating_sub(SHOWN);
    if more > 0 {
        if section(ui, t, &format!("{more} more"), None, sim.warned_open) {
            sim.warned_open = !sim.warned_open;
        }
        reveal(ui, "warnings", sim.warned_open, |ui| {
            ui.spacing_mut().item_spacing.y = 5.;
            for &i in &a.warnings[SHOWN..] {
                one(ui, i);
            }
            ui.add_space(8.);
        });
    }
    ui.spacing_mut().item_spacing.y = 0.;
}

/// A warning on a card: what is wrong, and what to do. All the build says of it shows on hover.
fn advice(ui: &mut Ui, t: &Theme, title: Option<&str>, d: &crate::real::Diag) {
    let w = ui.available_width() - 24.;
    let fix = d.fix.as_deref().map(todo).filter(|f| !f.is_empty());
    let title = title.map(String::from).or_else(|| fix.is_none().then(|| first(&d.message)));
    let title = title.map(|s| widgets::galley_lh(ui, &s, sans(12.5, 560), t.text, w, 17., 3));
    let ink = if title.is_some() { t.text2 } else { t.text };
    let fix = fix.map(|s| widgets::galley_lh(ui, &s, sans(12.5, 450), ink, w, 17., 4));
    let tall = |g: &Option<std::sync::Arc<egui::Galley>>| g.as_ref().map_or(0., |g| g.size().y);
    let gap = if title.is_some() && fix.is_some() { 3. } else { 0. };
    let (r, resp) = ui.allocate_exact_size(vec2(w + 24., tall(&title) + gap + tall(&fix) + 20.), Sense::hover());
    let lit = widgets::hover_css(ui, &resp);
    tile(ui.painter(), t, r, 12., lit);
    let mut at = r.min + vec2(12., 10.);
    if let Some(g) = title {
        at.y = widgets::put(ui.painter(), at, Align2::LEFT_TOP, g).bottom() + gap;
    }
    if let Some(g) = fix {
        widgets::put(ui.painter(), at, Align2::LEFT_TOP, g);
    }
    resp.on_hover_text(match &d.fix {
        Some(f) => format!("{}\n\n{f}", d.message),
        None => d.message.clone(),
    });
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
/// at last, so it may change while it is open.
pub(super) fn reveal(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug + Copy, open: bool, add: impl FnOnce(&mut Ui)) {
    let id = ui.scope_id().with(("reveal", salt));
    let k = widgets::tween(ui.ctx(), id, if open { 1. } else { 0. }, if open { 0.3 } else { 0.24 }, widgets::ease);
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
    ui.allocate_exact_size(vec2(width, now.min(if k < 1. { was.max(1.) } else { now }) * k), Sense::hover());
}

/// A line that opens a section: quiet, as what it holds can wait. Returns whether it was clicked.
pub(super) fn section(ui: &mut Ui, t: &Theme, title: &str, hint: Option<(&str, Color32)>, open: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
    let lit = widgets::hover_css(ui, &resp);
    widgets::hline(ui.painter(), r.left(), r.right(), r.top() + 0.5, t.line);
    let k = widgets::anim(ui, resp.id.with("open"), open, 0.2);
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, title, sans(13., 500), lerp_color(t.text2, t.text, lit.max(k)));
    chevron(ui, t, r.right_center() - vec2(7., 0.), open, lit, title);
    if let Some((h, ink)) = hint {
        ui.painter().text(r.right_center() - vec2(22., 0.), Align2::RIGHT_CENTER, h, sans(12.5, 500), alpha(ink, 1. - k));
    }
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

/// One or two readings side by side. A figure that changes runs to what it is now.
pub(super) fn stats(ui: &mut Ui, t: &Theme, all: &[Stat]) {
    // (With no limits to say under them they take less.)
    let tall = if all.iter().all(|s| s.sub.is_empty()) { 46. } else { 66. };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
    let w = r.width() / 2.;
    for (i, s) in all.iter().enumerate() {
        let x = r.left() + i as f32 * (w + 9.);
        let room = if all.len() == 1 { r.width() } else { w - 9. };
        if i > 0 {
            ui.painter().vline(x - 17., r.top() + 2.0..=r.bottom() - 1., Stroke::new(1., t.line));
        }
        let id = ui.scope_id().with(("stat", i));
        widgets::put(ui.painter(), pos2(x, r.top()), Align2::LEFT_TOP, widgets::galley_elide(ui, &s.label, sans(12.5, 500), t.text2, room));
        let color = widgets::tween_color(ui.ctx(), id.with("color"), if s.bad { ink(t, t.bad) } else { t.text }, 0.3, widgets::ease);
        let value = match s.value {
            v if v.is_nan() => "–".into(),
            v if v.is_infinite() || v > 1000. && s.unit == "×" => answers::times(v as f64),
            v => {
                let v = widgets::tween(ui.ctx(), id.with("value"), v, 0.45, widgets::ease) as f64;
                match s.unit.as_str() {
                    "×" => answers::times(v),
                    "mm" => answers::bend(v),
                    _ => answers::figures(v),
                }
            }
        };
        // (Under the headline's size: that is what the page says first.)
        let g = widgets::galley(ui, value, sans(18., 600), color);
        let line = pos2(x, r.top() + 32.);
        let end = widgets::put(ui.painter(), line, Align2::LEFT_CENTER, g).right();
        if s.unit != "×" && !s.value.is_nan() {
            ui.painter().text(line + if s.unit == "°" { vec2(end - x + 1., 0.) } else { vec2(end - x + 4., 1.5) }, Align2::LEFT_CENTER, &s.unit, sans(13., 500), t.text2);
        }
        widgets::put(ui.painter(), pos2(x, r.bottom()), Align2::LEFT_BOTTOM, widgets::galley_elide(ui, &s.sub, sans(12., 500), t.text2, room));
    }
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
    let on = sim.selected.is_none() && (from..from + spots.len()).contains(&sim.spot);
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
            sim.selected = None;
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

/// A check as a sentence, wrapping, with its mark.
fn check_row(ui: &mut Ui, t: &Theme, text: &str, status: Status, selected: bool, i: usize) -> bool {
    let g = widgets::galley_lh(ui, text, sans(12.5, 500), t.text, ui.available_width() - 46., 17., 3);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 17.), Sense::click());
    let lit = widgets::hover_css(ui, &resp);
    ui.painter().rect_filled(r.expand2(vec2(9., 0.)), 11., alpha(t.bg2, 0.6 * lit));
    icons::paint(ui.painter(), mark(status), r.left_center() + vec2(7.5, 0.), 15., if status == Status::NotTested { t.muted } else { tone(t, status).0 });
    widgets::put(ui.painter(), r.left_center() + vec2(24., 0.), Align2::LEFT_CENTER, g);
    chevron(ui, t, r.right_center() - vec2(7., 0.), selected, lit, ("check", i));
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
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
