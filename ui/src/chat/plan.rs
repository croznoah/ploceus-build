//! The agent's plan (its tool `plan`, `agent_tools.rs`): the step it is at and a bar with a piece
//! for each, on top of the composer for as long as it works. A click opens it: the step large, what
//! comes after it, and the finished ones as one line, which a click turns into them until it is closed again. The agent sends the whole list anew whenever a step is done or the plan changes.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum State {
    Todo,
    Doing,
    Done,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Step {
    pub text: String,
    pub state: State,
}

const HEAD: f32 = 44.0;
/// Opened: to its rows, each of them, and what is left under the last.
const TOP: f32 = 58.0;
const ROW: f32 = 29.0;
const FOOT: f32 = 8.0;
const BAR: f32 = 5.0;
const MOST: usize = 12;
const SIDE: f32 = 16.0;

/// The steps of a call of the tool. (Where none is said to be under way, the first that is left is.)
pub(super) fn read(input: &serde_json::Value) -> Vec<Step> {
    let mut steps: Vec<Step> = input["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let text = s["text"].as_str().or(s.as_str())?.split_whitespace().collect::<Vec<_>>().join(" ");
            let state = match s["state"].as_str() {
                Some("done") => State::Done,
                Some("doing") => State::Doing,
                _ => State::Todo,
            };
            (!text.is_empty()).then_some(Step { text, state })
        })
        .take(MOST)
        .collect();
    if !steps.iter().any(|s| s.state == State::Doing)
        && let Some(next) = steps.iter_mut().find(|s| s.state == State::Todo)
    {
        next.state = State::Doing;
    }
    steps
}

/// The step it is at (the last, once all are done), and how many are done.
fn at(steps: &[Step]) -> (Option<&Step>, usize) {
    let now = steps.iter().find(|s| s.state == State::Doing).or(steps.last());
    (now, steps.iter().filter(|s| s.state == State::Done).count())
}

/// Which step it is at, in words.
fn count(steps: &[Step]) -> String {
    let n = steps.len();
    match at(steps) {
        (_, done) if done == n => format!("{n} of {n} done"),
        (now, _) => format!("Step {} of {n}", now.and_then(|s| steps.iter().position(|o| std::ptr::eq(o, s))).unwrap_or(0) + 1),
    }
}

/// The plan of the chat that is open, how far it is shown, and how far its list is open. (It goes
/// with what it last was.)
fn shown(st: &ChatState, ui: &Ui, design: u32) -> (Vec<Step>, f32, f32) {
    let th = st.designs.get(&design).and_then(|d| d.threads.iter().find(|t| Some(t.id) == d.current));
    let steps = th.map(|t| t.plan.clone()).unwrap_or_default();
    let id = gid(("plan", design, th.map(|t| t.id)));
    let k = tb(ui, id, !steps.is_empty(), 0.3, EASE).clamp(0.0, 1.0);
    let steps = if steps.is_empty() {
        ui.data(|d| d.get_temp(id)).unwrap_or_default()
    } else {
        ui.data_mut(|d| d.insert_temp(id, steps.clone()));
        steps
    };
    let open = tb(ui, id.with("open"), st.open.contains("plan"), 0.26, CUBIC_OUT).clamp(0.0, 1.0);
    if steps.is_empty() { (steps, 0.0, open) } else { (steps, k, open) }
}

/// The rows under the step it is at: how many are finished besides that one, and those still to do.
fn rows(steps: &[Step]) -> (usize, Vec<&Step>) {
    let (now, done) = at(steps);
    let itself = now.is_some_and(|s| s.state == State::Done);
    (done - usize::from(itself), steps.iter().filter(|s| s.state == State::Todo).collect())
}

/// How tall it is, opened. `all`: with the finished ones listed.
fn tall(steps: &[Step], all: bool) -> f32 {
    let (done, next) = rows(steps);
    TOP + ROW * (usize::from(done > 0) + if all { done.saturating_sub(1) } else { 0 } + next.len()) as f32 + FOOT
}

/// What is open while the finished ones are listed, in place of their line.
const PAST: &str = "plan-past";

/// The room it takes on the composer.
pub(super) fn height(st: &ChatState, ui: &Ui, design: u32) -> f32 {
    let (steps, k, open) = shown(st, ui, design);
    // (A step that is over folds away.)
    let full = widgets::tween(ui.ctx(), gid(("plan-tall", design)), tall(&steps, st.open.contains(PAST)), 0.26, widgets::ease);
    (HEAD + (full - HEAD) * open) * k
}

/// Draw it in `r`.
pub(super) fn show(st: &mut ChatState, ui: &mut Ui, design: u32, r: Rect) {
    let (steps, k, open) = shown(st, ui, design);
    if k <= 0.0 || (open <= 0.0 && !st.open.contains("plan")) {
        st.open.remove(PAST);
    }
    if k <= 0.0 {
        return;
    }
    let (past, next) = rows(&steps);
    // (How far they are listed, and the room that takes as the whole grows, in step with it.)
    let listed = st.open.contains(PAST);
    let glide = |what: &str, to: f32| widgets::tween(ui.ctx(), gid((what, design)), to, 0.26, widgets::ease);
    let all = glide("plan-past-all", if listed { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
    let more = glide("plan-past-more", if listed { ROW * past.saturating_sub(1) as f32 } else { 0.0 });
    let t = theme(ui.ctx());
    let mut p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    p.multiply_opacity(k);
    let (now, done) = at(&steps);
    let head = Rect::from_min_size(r.min, vec2(r.width(), (HEAD + (TOP - HEAD) * open).min(r.height())));
    let resp = widgets::click_area(ui, head, "plan");
    let said = now.map(|s| s.text.clone()).unwrap_or_default();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Plan: {said}, {done} of {} done", steps.len())));
    if resp.clicked() {
        toggle(&mut st.open, "plan");
    }
    let h = tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE);
    let (left, right) = (r.left() + SIDE, r.right() - SIDE);
    let cy = r.top() + 18.0 + 10.0 * open;
    let col = lerp_color(t.text2, t.text, h);
    chevron(&p, right - 13.0, cy, open, col);
    let n = steps.len();
    if open < 1.0 {
        let mut p = p.clone();
        p.multiply_opacity(1.0 - open);
        let cy = r.top() + 18.0;
        let count = put(&p, pos2(right - 18.0, cy), Align2::RIGHT_CENTER, galley(ui, count(&steps), sans(12.5, 500), col));
        put(&p, pos2(left, cy), Align2::LEFT_CENTER, galley_elide(ui, &said, sans(13.5, 560), t.text, count.left() - 12.0 - left));
        // A piece for each step: done ones are full, and the one it is at is between.
        let (y, gap) = (r.top() + 31.5, 3.0);
        let each = (right - left - gap * (n - 1) as f32) / n as f32;
        for (i, s) in steps.iter().enumerate() {
            let b = Rect::from_min_size(pos2(left + (each + gap) * i as f32, y), vec2(each, BAR));
            let at = tb(ui, gid(("plan-at", design, i)), s.state == State::Doing, 0.35, EASE).clamp(0.0, 1.0);
            p.rect_filled(b, BAR / 2.0, lerp_color(t.bg3, mix(t.text, 0.35, t.bg3), at));
            let full = tb(ui, gid(("plan-bar", design, i)), s.state == State::Done, 0.35, EASE).clamp(0.0, 1.0);
            if full > 0.0 {
                p.rect_filled(Rect::from_min_size(b.min, vec2(each * full, BAR)), BAR / 2.0, t.text);
            }
        }
    }
    if open > 0.0 {
        let mut lp = p.clone();
        lp.multiply_opacity(slide_opacity(open) * open);
        let up = -4.0 * (1.0 - open);
        let over = done == n;
        put(&lp, pos2(left, r.top() + 19.0 + up), Align2::LEFT_CENTER, galley(ui, count(&steps), sans(12.5, 480), t.muted));
        let (font, room) = (sans(15.5, 600), right - 30.0 - left);
        let title = if over { galley_elide(ui, &said, font, t.text, room) } else { shimmer(ui, &said, font, (ui.input(|i| i.time) % 1800.0) as f32, room) };
        put(&lp, pos2(left, r.top() + 39.0 + up), Align2::LEFT_CENTER, title);
        let mut y = r.top() + TOP + ROW / 2.0 + up;
        if past > 0 {
            if all < 1.0 {
                let mut dp = lp.clone();
                dp.multiply_opacity(1.0 - all);
                let hit = Rect::from_min_max(pos2(r.left() + 6.0, y - ROW / 2.0), pos2(r.right() - 6.0, y + ROW / 2.0)).intersect(r);
                let resp = widgets::click_area(ui, hit, PAST);
                let words = format!("{past} step{} done", if past == 1 { "" } else { "s" });
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &words));
                let col = lerp_color(t.muted, t.text, tb(ui, resp.id.with("hover"), resp.hovered(), 0.15, CSS_EASE));
                let line = put(&dp, pos2(left + TEXT_AT, y), Align2::LEFT_CENTER, galley(ui, words, sans(13.5, 450), col));
                chevron(&dp, line.right() + 3.0, y, 0.0, col);
                if resp.clicked() && !listed {
                    st.open.insert(PAST.into());
                }
            }
            // (The mark of the line is that of the first.)
            paint(&lp, icons::CHECK, pos2(left + 7.0, y), 14.0, t.text);
            if all > 0.0 {
                let top = y - ROW / 2.0;
                let mut dp = lp.with_clip_rect(Rect::from_x_y_ranges(r.x_range(), top..=top + ROW + more).intersect(lp.clip_rect()));
                dp.multiply_opacity(all);
                let over = steps.iter().filter(|s| s.state == State::Done && !now.is_some_and(|n| std::ptr::eq(n, *s)));
                for (i, s) in over.enumerate() {
                    let y = y + ROW * i as f32;
                    if i > 0 {
                        paint(&dp, icons::CHECK, pos2(left + 7.0, y), 14.0, t.text);
                    }
                    put(&dp, pos2(left + TEXT_AT, y), Align2::LEFT_CENTER, galley_elide(ui, &s.text, sans(13.5, 450), t.text2, right - left - TEXT_AT));
                }
            }
            y += more;
            y += ROW;
        }
        for (i, s) in next.iter().enumerate() {
            lp.circle_filled(pos2(left + 7.0, y), 3.0, t.line2);
            let mut end = right;
            if i == 0 {
                end = put(&lp, pos2(right, y), Align2::RIGHT_CENTER, galley(ui, "Next", sans(13.0, 450), t.muted)).left() - 12.0;
            }
            put(&lp, pos2(left + TEXT_AT, y), Align2::LEFT_CENTER, galley_elide(ui, &s.text, sans(13.5, 450), t.text2, end - left - TEXT_AT));
            y += ROW;
        }
    }
    widgets::hline(&p, r.left(), r.right(), r.bottom() - 0.5, t.line);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_plan_is_read_changed_and_put_away() {
        let mut st = ChatState { providers: Providers::new(true), ..Default::default() };
        let key = (1, 7);
        st.design(1).threads.push(Thread { id: 7, used: Some(1), ..Default::default() });
        st.live.insert(key, Default::default());
        let plan = |steps: serde_json::Value| json!({"type": "tool_use", "id": "p", "name": "mcp__app__plan", "input": {"steps": steps}});
        let marks = |st: &mut ChatState| st.thread_mut(key).unwrap().plan.iter().map(|s| format!("{} {:?}", s.text, s.state)).collect::<Vec<_>>();
        // Half written it is not shown; it makes no line of its own.
        let mut part = plan(json!([{"text": "Wid"}]));
        part["partial"] = json!(true);
        st.apply(key, part, 0.0);
        assert!(marks(&mut st).is_empty());
        st.apply(key, plan(json!([{"text": "Widen the arm", "state": "todo"}, "Round  it"])), 0.0);
        st.apply(key, json!({"type": "tool_result", "id": "p", "text": "ok"}), 0.0);
        assert_eq!(marks(&mut st), ["Widen the arm Doing", "Round it Todo"]);
        assert!(st.thread_mut(key).unwrap().items.is_empty() && st.run.is_some());
        st.thread_mut(key).unwrap().items.push(Item::User { id: 99, text: "Widen it".into(), attachments: vec![].into(), steer: None });
        st.apply(key, plan(json!([{"text": "Widen the arm", "state": "done"}, {"text": "Round it", "state": "doing"}, {"text": "Test it", "state": "todo"}])), 1.0);
        assert_eq!(marks(&mut st), ["Widen the arm Done", "Round it Doing", "Test it Todo"]);
        let plan_now = st.thread_mut(key).unwrap().plan.clone();
        assert_eq!((at(&plan_now).1, rows(&plan_now).0, rows(&plan_now).1.len()), (1, 1, 1));
        // (The last one, done, is the one it is at.)
        let over: Vec<Step> = plan_now.iter().map(|s| Step { state: State::Done, ..s.clone() }).collect();
        assert_eq!((at(&over).1, rows(&over).0, rows(&over).1.len()), (3, 2, 0));
        // The finished ones are one line, or one each in its place.
        assert_eq!((count(&plan_now), count(&over)), ("Step 2 of 3".into(), "3 of 3 done".into()));
        assert_eq!(tall(&plan_now, true), tall(&plan_now, false));
        assert_eq!(tall(&over, true), tall(&over, false) + ROW);
        // Kept with the chat, and where the turn was stopped; put away when one ends well.
        assert_eq!(load_json(&save_json(&st.designs[&1].threads))[0].plan.len(), 3);
        st.stop(2.0);
        assert_eq!(marks(&mut st).len(), 3);
        st.live.get_mut(&key).unwrap().stopping = false;
        st.apply(key, plan(json!([{"text": "Test it", "state": "done"}])), 3.0);
        st.end_run(key, 4.0, None);
        assert!(marks(&mut st).is_empty());
    }
}
