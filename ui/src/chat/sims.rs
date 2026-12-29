//! What the agent is simulating, on a card over the composer for as long as it runs. It looks as its
//! row in Checks does, which alone tells of what the app solves by itself. Once one is over, the chat
//! says how it came out (`strength.rs`).
use super::*;
use crate::simulation::{Group, working_badge, case_name, group_of, part_title};
use ploceus_eval::running::{self, Asked, Now, Sim};
use std::collections::HashMap;

/// How often it is looked up, and how long one has to run to be worth showing.
const OFTEN: f64 = 0.3;
const WORTH: f64 = 0.6;
/// How long the card stays with nothing on it: from one solve to the next.
const BETWEEN: f64 = 1.2;
const PAD: f32 = 12.0;
const ROW: f32 = 44.0;
/// How many it lists, those begun first; under them, how many more there are.
const MOST: usize = 3;
const MORE: f32 = 24.0;
/// The bar of the checks, with the room over it.
const BAR: f32 = 5.0;
/// Between the card and the composer.
const FOOT: f32 = 10.0;

#[derive(Default)]
pub(super) struct Sims {
    design: u32,
    /// What runs, and when each came to be listed (never yet: past the first [`MOST`]).
    shown: Vec<(Sim, f64)>,
    /// Those that made way, with their row and since when.
    gone: Vec<(Sim, usize, f64)>,
    checks: Vec<Asked>,
    /// Of each run seen to have some to solve: the simulations whose results were told.
    told: HashMap<u64, Vec<Group>>,
    /// The checks of those that are over, to be told.
    over: Vec<Vec<Answer>>,
    at: f64,
    /// When something was last seen to run.
    seen: Option<f64>,
}

/// A check, whether it passed, and what was found.
pub(super) type Answer = (String, Option<bool>, String);

fn same(a: &Sim, b: &Sim) -> bool {
    (&a.part, &a.what, &a.case) == (&b.part, &b.what, &b.case)
}

impl Sims {
    /// Look up what the agent's commands simulate, while it works on `design` (`agents`).
    pub fn look(&mut self, ctx: &egui::Context, design: u32, agents: bool) {
        let now = ctx.input(|i| i.time);
        if self.design != design {
            *self = Sims { design, at: f64::NEG_INFINITY, told: std::mem::take(&mut self.told), ..Default::default() };
        }
        if agents || self.on(now) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(OFTEN));
        }
        if now - self.at < OFTEN {
            return;
        }
        self.at = now;
        let all = if agents { running::read(agent::running()) } else { Now::default() };
        self.end(&all.checks);
        self.take(all, now);
    }

    /// The checks of simulations that are over since this was last asked.
    pub fn over(&mut self) -> Vec<Vec<Answer>> {
        std::mem::take(&mut self.over)
    }

    /// A simulation is over once every check it was asked for has its answer.
    fn end(&mut self, checks: &[Asked]) {
        // (A run that was over when first seen was another design's, or is no news.)
        for c in checks.iter().filter(|c| c.answer.is_none()) {
            self.told.entry(c.lot).or_default();
        }
        for c in checks {
            let group = group_of(&c.text);
            let Some(told) = self.told.get_mut(&c.lot).filter(|t| !t.contains(&group)) else { continue };
            let of: Vec<&Asked> = checks.iter().filter(|o| o.lot == c.lot && group_of(&o.text) == group).collect();
            if of.iter().all(|o| o.answer.is_some()) {
                told.push(group);
                self.over.push(of.iter().filter_map(|o| o.answer.clone().map(|(pass, found)| (o.text.clone(), pass, found))).collect());
            }
        }
    }

    fn take(&mut self, all: Now, now: f64) {
        let sims: Vec<Sim> = all.sims.into_iter().filter(|s| s.secs >= WORTH).collect();
        self.gone.retain(|g| now - g.2 < 0.3);
        if sims.is_empty() {
            return;
        }
        if !self.on(now) {
            self.shown.clear();
        }
        self.seen = Some(now);
        self.checks = all.checks;
        for (i, (s, _)) in self.shown.iter().enumerate().take(MOST).filter(|x| !sims.iter().any(|s| same(s, &x.1.0))) {
            self.gone.push((s.clone(), i, now));
        }
        let came = |i: usize, s: &Sim| if i < MOST { self.shown.iter().find(|o| same(&o.0, s)).map_or(now, |o| o.1.min(now)) } else { f64::INFINITY };
        self.shown = sims.into_iter().enumerate().map(|(i, s)| { let came = came(i, &s); (s, came) }).collect();
    }

    /// Those listed, and how many are not.
    fn listed(&self) -> (&[(Sim, f64)], usize) {
        let n = self.shown.len().min(MOST);
        (&self.shown[..n], self.shown.len() - n)
    }

    pub fn on(&self, now: f64) -> bool {
        self.seen.is_some_and(|s| now - s < BETWEEN)
    }
}

/// Which simulation it is, and of what: "Harley part 2 · Held".
fn words(s: &Sim) -> (Group, String) {
    let of = part_title(&s.part);
    (group_of(&format!("{}(", s.what)), if s.case.is_empty() { of } else { format!("{of} · {}", case_name(&s.case)) })
}

/// Draw them at the bottom of `body`. Returns the room they take.
pub(super) fn show(st: &mut ChatState, ui: &mut Ui, body: Rect) -> f32 {
    let now = ui.input(|i| i.time);
    let on = st.sims.on(now) && body.height() > 260.0;
    let id = gid("sims");
    let k = tb(ui, id.with("k"), on, 0.32, EASE).clamp(0.0, 1.0);
    if k <= 0.0 || st.sims.shown.is_empty() {
        return 0.0;
    }
    let t = theme(ui.ctx());
    let sims = &st.sims;
    let (listed, more) = sims.listed();
    let full = 2.0 * PAD + ROW * listed.len() as f32 + if more > 0 { MORE } else { 0.0 } + BAR;
    let tall = widgets::tween(ui.ctx(), id.with("tall"), full, 0.3, widgets::ease);
    let w = super::column(body).width() - 40.0;
    let card = Rect::from_min_size(pos2(body.center().x - w / 2.0, body.bottom() - (tall + FOOT) * k), vec2(w, tall));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("sims"));
    cui.set_clip_rect(body.intersect(ui.clip_rect()));
    cui.set_opacity(cui.opacity() * k);
    let ui = &mut cui;
    let p = ui.painter().clone();
    p.rect(card, cr(14.0), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let inner = card.shrink2(vec2(PAD, PAD));
    let place = |i: usize| Rect::from_min_size(pos2(inner.left(), inner.top() + ROW * i as f32), vec2(inner.width(), ROW));

    // One that made way rises out as the next comes in under it.
    for (s, i, at) in &sims.gone {
        let q = EASE.at((now - at) as f32 / 0.22);
        if q < 1.0 {
            line(ui, &p, &t, place(*i).translate(vec2(0.0, -8.0 * q)), s, (0.0, 0.0), 1.0 - q);
        }
    }
    let mut open = None;
    for (i, (s, came)) in listed.iter().enumerate() {
        let r = place(i);
        let q = EASE.at((now - came) as f32 / 0.32);
        let resp = widgets::click_area(ui, r.expand2(vec2(6.0, 0.0)), ("sim", i));
        let (group, of) = words(s);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {of}", group.name())));
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
        line(ui, &p, &t, r.translate(vec2(0.0, 8.0 * (1.0 - q))), s, (h, (now - sims.at).max(0.0) as f32), q);
        if resp.clicked() && on {
            open = Some(group);
        }
    }

    if more > 0 {
        put(&p, pos2(inner.left() + 39.0, place(listed.len()).top() + 7.0), Align2::LEFT_CENTER, galley(ui, format!("And {more} more"), sans(12.5, 500), t.text2));
    }

    // A piece for each check, in the colour of how it did; the one that is solved now runs.
    let track = Rect::from_min_max(pos2(inner.left(), card.bottom() - PAD - 5.0), pos2(inner.right(), card.bottom() - PAD));
    // (All answered, and still at it: the design's variants are asked the same.)
    let checks = if sims.checks.iter().any(|c| c.answer.is_none()) { sims.checks.as_slice() } else { &[] };
    let n = checks.len().max(1);
    let each = (track.width() - 3.0 * (n - 1) as f32) / n as f32;
    let at = checks.iter().position(|c| c.answer.is_none()).unwrap_or(0);
    let age = sims.shown.iter().map(|s| s.1).fold(now, f64::min);
    for i in 0..n {
        let r = Rect::from_min_size(pos2(track.left() + (each + 3.0) * i as f32, track.top()), vec2(each, track.height()));
        let c = match checks.get(i).and_then(|c| c.answer.as_ref()) {
            Some((Some(true), _)) => t.ok,
            Some((Some(false), _)) => t.bad,
            Some((None, _)) => t.line2,
            None => t.bg3,
        };
        p.rect_filled(r, 2.5, c);
        if i == at {
            build::bar(&p.with_clip_rect(r.intersect(p.clip_rect())), r, t.accent, (now - age) as f32);
        }
    }
    ui.ctx().request_repaint();
    if open.is_some() {
        st.open_check = open;
    }
    (tall + FOOT) * k
}

/// `lit`: the pointer is on it; `since`: how long ago it was looked up.
fn line(ui: &Ui, p: &Painter, t: &Theme, r: Rect, s: &Sim, (lit, since): (f32, f32), opacity: f32) {
    let mut p = p.clone();
    p.multiply_opacity(opacity);
    let (group, of) = words(s);
    let mid = r.top() + 15.5;
    working_badge(ui, &p, t, group, pos2(r.left() + 15.5, mid), lit);
    let time = put(&p, pos2(r.right(), mid - 8.5), Align2::RIGHT_CENTER, galley(ui, duration((s.secs as f32 + since) as u32), sans(12.5, 500), t.text2));
    let x = r.left() + 39.0;
    put(&p, pos2(x, mid - 8.5), Align2::LEFT_CENTER, galley_elide(ui, group.name(), sans(13.0, 600), t.text, time.left() - x - 10.0));
    put(&p, pos2(x, mid + 8.5), Align2::LEFT_CENTER, galley_elide(ui, &of, sans(12.5, 400), t.text2, r.right() - x));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim(what: &str, case: &str, secs: f64) -> Sim {
        Sim { part: "lever_arm".into(), what: what.into(), case: case.into(), secs }
    }

    /// A letter each: `s`trength and `h`eat checks, large where solved.
    fn asked(lot: u64, how: &str) -> Vec<Asked> {
        how.chars().map(|c| Asked { lot, text: if "hH".contains(c) { "temperature(arm) <= 55 degC" } else { "safety_factor(arm) >= 2" }.into(), answer: (c == '+' || c.is_uppercase()).then(|| (Some(true), String::new())) }).collect()
    }

    #[test]
    fn a_simulation_is_over_once_all_it_was_asked_is_answered() {
        let mut s = Sims::default();
        let mut end = |checks: Vec<Asked>| {
            s.end(&checks);
            s.over().into_iter().map(|a| (group_of(&a[0].0), a.len())).collect::<Vec<_>>()
        };
        // (Over before it was seen to run: another design's, or old.)
        assert!(end(asked(1, "SS")).is_empty());
        assert!(end(asked(2, "ssh")).is_empty());
        assert!(end(asked(2, "Ssh")).is_empty(), "strength has another to come");
        assert_eq!(end(asked(2, "SsH")), [(Group::Heat, 1)]);
        assert_eq!(end(asked(2, "SSH")), [(Group::Strength, 2)]);
        assert!(end(asked(2, "SSH")).is_empty(), "each is told once");
        // The next run tells its own.
        end(asked(3, "s"));
        assert_eq!(end(asked(3, "S")), [(Group::Strength, 1)]);
    }

    #[test]
    fn it_lists_the_three_begun_first_and_counts_the_rest() {
        let mut s = Sims::default();
        let of = |cases: &[&str]| Now { sims: cases.iter().map(|c| sim("safety_factor", c, 2.0)).collect(), checks: vec![] };
        let said = |s: &Sims| (s.listed().0.iter().map(|x| x.0.case.clone()).collect::<Vec<_>>().join(" "), s.listed().1);
        s.take(of(&["a", "b", "c"]), 10.0);
        assert_eq!(said(&s), ("a b c".into(), 0));
        s.take(of(&["a", "b", "c", "d", "e"]), 11.0);
        assert_eq!(said(&s), ("a b c".into(), 2));
        // One is over: the next in turn comes into the list, and comes in now.
        s.take(of(&["a", "c", "d", "e"]), 12.0);
        assert_eq!((said(&s), s.shown[2].1, s.gone.len()), (("a c d".into(), 1), 12.0, 1));
    }

    #[test]
    fn the_card_names_a_simulation_as_checks_does() {
        let of = |s: Sim| { let (g, w) = words(&s); (g.name(), w) };
        assert_eq!(of(sim("safety_factor", "held", 1.0)), ("Strength", "Lever arm · Held".into()));
        assert_eq!(of(sim("safety_factor", "main", 1.0)), ("Strength", "Lever arm · Main load".into()));
        assert_eq!(of(sim("assembly_safety", "", 1.0)), ("Parts together", "Lever arm".into()));
        assert_eq!(of(sim("cooling_time", "", 1.0)).0, "Heat");
    }

    #[test]
    fn the_next_takes_the_place_of_the_one_before() {
        let mut s = Sims::default();
        let now = |sims: Vec<Sim>, checks: &str| Now { sims, checks: asked(7, checks) };
        s.take(now(vec![sim("safety_factor", "held", 0.2)], ".."), 10.0);
        assert!(!s.on(10.0), "one that has only begun may be over at once");
        s.take(now(vec![sim("safety_factor", "held", 5.0)], ".."), 15.0);
        // (Nothing runs for a moment: the card waits for the next.)
        s.take(now(vec![], "+."), 15.5);
        assert!(s.on(15.5) && s.shown.len() == 1);
        s.take(now(vec![sim("assembly_safety", "", 1.0)], "+."), 16.0);
        assert_eq!((s.shown.len(), s.shown[0].0.what.as_str(), s.shown[0].1, s.gone.len(), s.checks.as_slice()), (1, "assembly_safety", 16.0, 1, asked(7, "+.").as_slice()));
        s.take(now(vec![sim("assembly_safety", "", 2.0)], "+."), 17.0);
        assert_eq!((s.shown[0].1, s.gone.len()), (16.0, 0));
        s.take(Now::default(), 19.0);
        assert!(!s.on(19.0));
    }
}
