//! How a design's simulations came out, in its chat: a pill for each as it is over (or after the
//! turn that built it), which opens it in Checks; and what to ask next when a load case fails.
use super::*;
use crate::simulation::{Group, Held, How, Told};
use build::Mark;

/// Between one pill and the next.
/// One offer over the composer.
const OFFER: f32 = 38.0;

/// A turn that built its design, whose load cases are to be read once the last build is in.
pub(super) struct Due {
    design: u32,
    thread: u64,
    turn: u64,
    at: f64,
}

pub(super) fn save(cases: &[Held]) -> serde_json::Value {
    cases.iter().map(|c| serde_json::json!([c.part, c.case, c.name, c.amount, c.safety, c.good, c.place])).collect()
}

pub(super) fn load(v: &serde_json::Value) -> Vec<Held> {
    let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    let read = |c: &serde_json::Value| Held { part: text(&c[0]), case: text(&c[1]), name: text(&c[2]), amount: text(&c[3]), safety: c[4].as_f64(), good: c[5].as_bool().unwrap_or(false), place: c[6].as_str().map(String::from) };
    v.as_array().into_iter().flatten().map(read).collect()
}

const HOWS: [How; 5] = [How::Fails, How::ToFix, How::Unproven, How::Close, How::Passes];

pub(super) fn save_sims(sims: &[Told]) -> serde_json::Value {
    sims.iter().map(|s| serde_json::json!([s.group.name(), HOWS.iter().position(|h| *h == s.how)])).collect()
}

pub(super) fn load_sims(v: &serde_json::Value) -> Vec<Told> {
    let read = |s: &serde_json::Value| Some(Told { group: *Group::ALL.iter().find(|g| Some(g.name()) == s[0].as_str())?, how: *HOWS.get(s[1].as_u64()? as usize)? });
    v.as_array().into_iter().flatten().filter_map(read).collect()
}

/// What an item says. (One from before there were others than Strength has only load cases.)
fn sims_of(cases: &[Held], sims: &[Told]) -> Vec<Told> {
    if !sims.is_empty() {
        return sims.to_vec();
    }
    let how = if cases.iter().any(|c| !c.good && c.safety.is_some()) { How::Fails } else { How::Passes };
    vec![Told { group: Group::Strength, how }]
}

fn sims_in(i: &Item) -> Vec<Told> {
    if let Item::Strength { cases, sims, .. } = i { sims_of(cases, sims) } else { vec![] }
}

/// Everything `items[i]` says is said anew before `end`.
pub(super) fn again(items: &[Item], i: usize, end: usize) -> bool {
    let later = |t: &Told| items[i + 1..end].iter().any(|o| sims_in(o).iter().any(|s| s.group == t.group));
    sims_in(&items[i]).iter().all(later)
}

/// In a word, and its mark.
fn verdict(how: How) -> (&'static str, Mark) {
    match how {
        How::Fails | How::ToFix => ("Failed", Mark::Bad),
        How::Unproven | How::Close => ("Close", Mark::Doubt),
        _ => ("Passed", Mark::Good),
    }
}

impl ChatState {
    /// `turn` of a chat built its design: say what it holds.
    pub(super) fn strength_due(&mut self, (design, thread): (u32, u64), turn: u64, now: f64) {
        self.due.push(Due { design, thread, turn, at: now });
    }

    /// Read what is due. `held`: the load cases and simulations of a design, none while it builds.
    pub fn strengths(&mut self, now: f64, held: impl Fn(u32) -> Option<(Vec<Held>, Vec<Told>)>) {
        // (A file just written is seen, and starts building, within half a second.)
        for d in std::mem::take(&mut self.due) {
            let cases = if now - d.at < 0.9 { None } else { held(d.design) };
            match cases {
                Some(cases) => self.add_strength(d, cases),
                None if now - d.at < 120.0 => self.due.push(d),
                None => {}
            }
        }
    }

    /// Simulations of `design` are over: say so in the chat that is worked in, or that is open.
    pub(super) fn simulated(&mut self, design: u32, sims: Vec<Told>) {
        let working = self.run.as_ref().filter(|r| r.design == design).map(|r| r.thread);
        let Some(thread) = working.or_else(|| self.designs.get(&design)?.current) else { return };
        for told in sims {
            let id = self.id();
            let Some(th) = self.thread_mut((design, thread)) else { return };
            // (What is still being written goes on after it.)
            let writes = working.is_some() && matches!(th.items.last(), Some(Item::Assistant { .. } | Item::Thinking { .. }));
            th.items.insert(th.items.len() - writes as usize, Item::Strength { id, cases: vec![], sims: vec![told] });
            self.dirty.insert(design);
        }
    }

    fn add_strength(&mut self, d: Due, (cases, sims): (Vec<Held>, Vec<Told>)) {
        let ids: Vec<u64> = sims.iter().map(|_| self.id()).collect();
        let Some(th) = self.thread_mut((d.design, d.thread)) else { return };
        let Some(mut end) = th.items.iter().position(|i| item_id(i) == d.turn) else { return };
        for (told, id) in sims.into_iter().zip(ids) {
            // The same answer as last time is not news.
            let last = th.items[..end].iter().rev().find_map(|i| sims_in(i).into_iter().find(|s| s.group == told.group));
            if last != Some(told) {
                th.items.insert(end, Item::Strength { id, cases: vec![], sims: vec![told] });
                end += 1;
            }
        }
        // Which load case fails, for what to ask next.
        let from = th.items[..end].iter().rposition(|i| matches!(i, Item::Turn { .. })).map_or(0, |i| i + 1);
        let strength = th.items[from..end].iter_mut().rev().find(|i| sims_in(i).iter().any(|s| s.group == Group::Strength));
        if let Some(Item::Strength { cases: c, .. }) = strength {
            *c = cases;
        }
        self.dirty.insert(d.design);
    }

    pub fn waits_for_strength(&self) -> bool {
        !self.due.is_empty()
    }

    /// `PLOCEUS_ACT=chat:strength` (or `chat:again`, once it was made to hold): a chat about what
    /// the open design holds, with its own load cases, for screenshots.
    pub fn strength_scene(&mut self, design: u32, state: &str, (cases, sims): (Vec<Held>, Vec<Told>), now: f64) {
        let mut ids = (0..9).map(|_| self.id()).collect::<Vec<_>>().into_iter();
        let mut id = move || ids.next().unwrap_or_default();
        let user = |id: u64, text: &str| Item::User { id, text: text.into(), attachments: vec![].into(), steer: None };
        let said = |id: u64, text: String| Item::Assistant { id, text };
        let turn = |id: u64| Item::Turn { id, seconds: 14, time: "10:24".into(), model: "Sonnet", cost: None, others: String::new(), stopped: false };
        let bad = cases.iter().find(|c| !c.good).cloned();
        let thread = id();
        let mut items = vec![];
        if state == "again" {
            items.push(user(id(), "Reinforce this so it holds."));
            items.push(said(id(), "The arm is thicker where it meets the plate now, with a wider round. Every load case has the margin you asked for.".into()));
            items.push(Item::Strength { id: id(), cases, sims });
        } else {
            items.push(user(id(), "Can you check how much weight this hook can hold?"));
            items.push(said(id(), match &bad {
                Some(c) => format!("{} of {} load cases hold. The **{} pull** puts too much stress where the arm meets the plate.", cases.iter().filter(|c| c.good).count(), cases.len(), c.amount),
                None => "It holds every load case with the margin you asked for.".into(),
            }));
            items.push(Item::Strength { id: id(), cases, sims });
            if bad.is_some() {
                items.push(said(id(), "I’d widen the round at the base to spread the load.".into()));
            }
        }
        items.push(turn(id()));
        let d = self.design(design);
        d.threads.push(Thread { id: thread, title: "How much it holds".into(), items, session: None, used: None, ..Default::default() });
        d.current = Some(thread);
        self.list = false;
        self.seen.clear();
        let _ = now;
    }
}

/// How simulations came out, on one card: what did not simply pass has a row each, the worst first,
/// and the rest share one. The rest is in Checks, a click away.
pub(super) fn row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, items: &[Item], all: &[usize], pos: Pos2, w: f32) -> f32 {
    const ROW: f32 = 40.0;
    let t = &ctx.t;
    let Some(&first) = all.first() else { return 0.0 };
    let id = item_id(&items[first]);
    let born = appear(&mut st.seen, format!("s-{id}"), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.35, 6.0, ("strength", id));
    let ui = &mut rui;
    let rows = results(all.iter().map(|&i| &items[i]));
    let card = Rect::from_min_size(pos, vec2(w, ROW * rows.len() as f32));
    let p = ui.painter().clone();
    p.rect_filled(card, cr(14.0), t.bg);
    for (i, r) in rows.iter().enumerate() {
        let (word, mark) = verdict(r.how);
        let color = build::colour(mark, t);
        let line = Rect::from_min_size(pos + vec2(0.0, ROW * i as f32), vec2(w, ROW));
        let resp = widgets::click_area(ui, line, ("sim-over", id, i));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {word}", r.name)));
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
        let (up, low) = (if i == 0 { 14 } else { 0 }, if i + 1 == rows.len() { 14 } else { 0 });
        p.rect_filled(line, CornerRadius { nw: up, ne: up, sw: low, se: low }, alpha(t.bg1, h));
        if i > 0 {
            widgets::hline(&p, line.left(), line.right(), line.top(), t.line);
        }
        let (cy, font) = (line.center().y, sans(PROSE, 560));
        paint(&p, r.icon, pos2(line.left() + 22.0, cy), 16.0, lerp_color(t.text2, t.text, h));
        // The mark draws itself as the word rises in.
        let at = born + 0.1 + 0.06 * i as f64;
        build::sign(&p, mark, pos2(line.right() - 21.0, cy), color, played(ui.ctx(), at, 0.5, EASE_OUT).clamp(0.0, 1.0));
        let q = played(ui.ctx(), at, 0.32, EASE).clamp(0.0, 1.0);
        let mut wp = p.clone();
        wp.multiply_opacity(q);
        let said = put(&wp, pos2(line.right() - 36.0, cy + 6.0 * (1.0 - q)), Align2::RIGHT_CENTER, galley(ui, word, font.clone(), color));
        let x = line.left() + 39.0;
        let room = said.left() - 14.0;
        let name = put(&p, pos2(x, cy), Align2::LEFT_CENTER, galley_elide(ui, &r.name, font, t.text, room - x));
        if room - name.right() > 40.0 {
            put(&p, pos2(name.right() + 8.0, cy), Align2::LEFT_CENTER, galley_elide(ui, &r.about, sans(13.5, 450), t.text2, room - name.right() - 8.0));
        }
        if resp.clicked() {
            match &r.case {
                Some(c) => st.open_case = Some(Some(c.clone())),
                None => st.open_check = Some(r.group),
            }
        }
    }
    p.rect_stroke(card, cr(14.0), Stroke::new(1.0, t.line2), StrokeKind::Inside);
    card.height()
}

/// A row of the card.
struct Shown {
    group: Group,
    how: How,
    icon: &'static str,
    name: String,
    /// Of strength, the load it is weakest for, and how much of it that holds.
    about: String,
    /// The load it is too weak for.
    case: Option<String>,
}

fn results<'a>(items: impl Iterator<Item = &'a Item>) -> Vec<Shown> {
    let mut out: Vec<Shown> = vec![];
    for i in items {
        let Item::Strength { cases, sims, .. } = i else { continue };
        for s in sims_of(cases, sims) {
            let least = cases.iter().filter(|c| s.group == Group::Strength && c.safety.is_some()).min_by(|a, b| a.safety.unwrap_or(0.0).total_cmp(&b.safety.unwrap_or(0.0)));
            let about = least.map(|c| format!("{} · {:.1}×", c.name, c.safety.unwrap_or(0.0))).unwrap_or_default();
            // (Found anew, the last answer counts.)
            out.retain(|o| o.group != s.group);
            out.push(Shown { group: s.group, how: s.how, icon: s.group.icon(), name: s.group.name().into(), about, case: worst(cases).filter(|_| s.group == Group::Strength).map(|c| c.case.clone()) });
        }
    }
    out.sort_by_key(|o| o.how);
    let good = out.iter().position(|o| o.how == How::Passes).unwrap_or(out.len());
    if out.len() - good > 1 {
        let rest = out.split_off(good);
        let name = rest.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ");
        out.push(Shown { group: rest[0].group, how: How::Passes, icon: icons::LIST_CHECKS, name, about: String::new(), case: None });
    }
    out
}

fn worst(cases: &[Held]) -> Option<&Held> {
    let bad = cases.iter().filter(|c| !c.good && c.safety.is_some());
    bad.min_by(|a, b| a.safety.unwrap_or(0.0).total_cmp(&b.safety.unwrap_or(0.0)))
}

/// The load case that was last found to fail, while nothing was said since.
fn failing(items: &[Item]) -> Option<&Held> {
    let from = items.iter().rposition(|i| matches!(i, Item::User { .. })).map_or(0, |i| i + 1);
    let last = items[from..].iter().rev().find(|i| sims_in(i).iter().any(|s| s.group == Group::Strength))?;
    if let Item::Strength { cases, .. } = last { worst(cases) } else { None }
}

/// What to ask next, over the composer, when a load case fails: how much of the chat's foot they
/// take. A click writes it in the composer.
pub(super) fn offers(st: &mut ChatState, ui: &mut Ui, body: Rect, items: &[Item], running: bool) -> f32 {
    let body = super::column(body);
    let t = theme(ui.ctx());
    let now = failing(items).filter(|_| !running && st.text.is_empty() && body.height() > 260.0).cloned();
    let key = gid("strength-offers");
    if let Some(c) = &now {
        ui.data_mut(|d| d.insert_temp(key, c.clone()));
    }
    let k = tb(ui, key.with("k"), now.is_some(), 0.32, EASE).clamp(0.0, 1.0);
    let Some(c) = ui.data(|d| d.get_temp::<Held>(key)).filter(|_| k > 0.0) else { return 0.0 };
    let place = c.place.as_deref().map(|p| p.to_lowercase());
    let asks = [
        (match &place { Some(p) => format!("Reinforce the {p}"), None => "Reinforce the part".into() }, format!("Reinforce {} so it holds {} with the safety factor the design asks for, without changing what it fits.", place.as_ref().map_or("this".into(), |p| format!("the {p}")), format!("the {} ({})", c.name.to_lowercase(), c.amount))),
        ("Explain the failure".into(), format!("Explain why {} fails: where the stress comes from, and what would lower it.", c.name)),
    ];
    let tall = 8.0 + OFFER * asks.len() as f32;
    let top = body.bottom() - tall * k;
    let mut p = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
    p.multiply_opacity(k);
    for (i, (label, prompt)) in asks.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(body.left() + 10.0, top + OFFER * i as f32), vec2(body.width() - 20.0, OFFER));
        let resp = widgets::click_area(ui, r, ("strength-offer", i));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
        p.rect_filled(r.shrink2(vec2(0.0, 1.0)), cr(12.0), alpha(t.bg2, h));
        put(&p, pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, galley_elide(ui, &label, sans(14.0, 500), lerp_color(t.text2, t.text, 0.6 + 0.4 * h), r.width() - 56.0));
        paint(&p, icons::ARROW_UP_RIGHT, pos2(r.right() - 22.0 + h, r.center().y - h), 15.0, lerp_color(t.muted, t.text, h));
        if resp.clicked() && now.is_some() {
            st.suggest(&prompt);
            ui.ctx().memory_mut(|m| m.request_focus(gid("composer-text")));
        }
    }
    tall * k
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(case: &str, safety: f64, good: bool) -> Held {
        Held { part: "hook".into(), case: case.into(), name: case.into(), amount: "220 N".into(), safety: Some(safety), good, place: Some("Arm".into()) }
    }

    fn turn(id: u64) -> Item {
        Item::Turn { id, seconds: 1, time: String::new(), model: "", cost: None, others: String::new(), stopped: false }
    }

    fn told(group: Group, how: How) -> Told {
        Told { group, how }
    }

    fn said(items: &[Item]) -> Vec<(Group, How)> {
        items.iter().flat_map(sims_in).map(|s| (s.group, s.how)).collect()
    }

    #[test]
    fn a_turn_that_built_says_once_how_its_simulations_came_out() {
        let mut st = ChatState::default();
        st.design(1).threads.push(Thread { id: 5, title: String::new(), items: vec![Item::Assistant { id: 2, text: "Done.".into() }, turn(3)], session: None, used: None, ..Default::default() });
        st.strength_due((1, 5), 3, 0.0);
        let cases = vec![held("light", 3.0, true), held("heavy", 0.8, false)];
        let sims = vec![told(Group::Strength, How::Fails), told(Group::Heat, How::Close)];
        let found = |_| Some((cases.clone(), sims.clone()));
        st.strengths(0.2, found);
        assert!(st.waits_for_strength(), "its last build may not have started");
        st.strengths(1.0, |_| None);
        assert!(st.waits_for_strength(), "it still builds");
        st.strengths(2.0, found);
        let items = st.thread_mut((1, 5)).unwrap().items.clone();
        assert!(matches!(items.as_slice(), [Item::Assistant { .. }, Item::Strength { .. }, Item::Strength { .. }, Item::Turn { .. }]));
        assert_eq!(said(&items), [(Group::Strength, How::Fails), (Group::Heat, How::Close)]);
        assert_eq!(failing(&items).map(|c| c.case.as_str()), Some("heavy"));
        // The next turn finds the same: nothing to add.
        st.thread_mut((1, 5)).unwrap().items.push(turn(40));
        st.strength_due((1, 5), 40, 2.0);
        st.strengths(4.0, found);
        assert_eq!(st.thread_mut((1, 5)).unwrap().items.len(), 5);
        assert!(!st.waits_for_strength());
        // And it is kept with the chat.
        assert_eq!(load(&save(&cases)), cases);
        assert_eq!(load_sims(&save_sims(&sims)), sims);
        // (A chat from before has only the load cases.)
        assert_eq!(sims_of(&cases, &[]), [told(Group::Strength, How::Fails)]);
    }

    #[test]
    fn results_share_a_card_with_the_worst_first() {
        let one = |id, cases, sims| Item::Strength { id, cases, sims };
        let items = [
            one(1, vec![], vec![told(Group::Vibration, How::Passes)]),
            one(2, vec![held("light", 3.0, true), held("heavy", 0.8, false)], vec![told(Group::Strength, How::Fails)]),
            one(3, vec![], vec![told(Group::Heat, How::Close), told(Group::Fit, How::Passes)]),
        ];
        let said = |items: &[Item]| results(items.iter()).iter().map(|r| format!("{} {} {:?}", r.name, r.about, r.how)).collect::<Vec<_>>();
        let names = format!("{}, {}  Passes", Group::Vibration.name(), Group::Fit.name());
        assert_eq!(said(&items), ["Strength heavy · 0.8× Fails".to_string(), format!("{}  Close", Group::Heat.name()), names]);
        // Found anew, the last answer counts.
        assert_eq!(said(&[items[1].clone(), one(4, vec![held("heavy", 2.4, true)], vec![told(Group::Strength, How::Passes)])]), ["Strength heavy · 2.4× Passes"]);
    }

    #[test]
    fn a_simulation_that_is_over_is_said_at_once_and_not_again_at_the_end() {
        let mut st = ChatState::default();
        st.design(1).threads.push(Thread { id: 5, title: String::new(), items: vec![Item::User { id: 1, text: "Make it hold".into(), attachments: vec![].into(), steer: None }], session: None, used: None, ..Default::default() });
        st.design(1).current = Some(5);
        st.simulated(1, vec![told(Group::Strength, How::Fails)]);
        st.thread_mut((1, 5)).unwrap().items.push(Item::Assistant { id: 7, text: "Thicker now.".into() });
        st.simulated(1, vec![told(Group::Strength, How::Passes)]);
        st.thread_mut((1, 5)).unwrap().items.push(turn(80));
        st.strength_due((1, 5), 80, 0.0);
        st.strengths(2.0, |_| Some((vec![held("heavy", 2.4, true)], vec![told(Group::Strength, How::Passes), told(Group::Vibration, How::Passes)])));
        let items = st.thread_mut((1, 5)).unwrap().items.clone();
        assert_eq!(said(&items), [(Group::Strength, How::Fails), (Group::Strength, How::Passes), (Group::Vibration, How::Passes)]);
        // Of the finished turn, only how it came out in the end stays in view.
        let end = items.len() - 1;
        assert_eq!((1..end).filter(|&i| matches!(items[i], Item::Strength { .. })).map(|i| again(&items, i, end)).collect::<Vec<_>>(), [true, false, false]);
        assert!(failing(&items).is_none());
    }
}
