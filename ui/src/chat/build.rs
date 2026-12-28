//! A shell call that builds the design, as a pill: a bar that runs while it builds, then whether
//! it built and what stands out. The rest (the command, its output) is a click away.

use super::*;

/// How a build ended, as far as its output says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Built {
    /// The counts at the end of what `ploceus` prints. `failed`: checks that did not pass.
    Counts { errors: u32, warnings: u32, failed: u32 },
    /// What `ploceus test` came to: checks that failed, and that got no answer.
    Tested { failed: u32, open: u32 },
    /// It ended, and its output (often cut by `grep` or `tail`) does not say how.
    Unsaid,
    /// The shell tool itself gave an error.
    Broken,
    Slow,
    Memory,
    Stopped,
}

/// What a build came to: its mark, and its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mark {
    Good,
    Doubt,
    Bad,
    Neutral,
}

pub(super) fn colour(mark: Mark, t: &Theme) -> Color32 {
    match mark {
        Mark::Good => t.ok,
        Mark::Doubt => t.warn,
        Mark::Bad => t.bad,
        Mark::Neutral => t.muted,
    }
}

impl Built {
    /// From the shell tool's answer (`limit_message` and `shell` in `agent/workbench.py`).
    pub(super) fn read(text: &str, error: bool) -> Built {
        if text.starts_with("The user stopped") {
            return Built::Stopped;
        } else if text.starts_with("Shell killed") {
            return Built::Slow;
        } else if text.starts_with("Shell ran out of memory") {
            return Built::Memory;
        }
        // The last build counts: a command can run several.
        match text.lines().rev().find_map(counts) {
            _ if error => Built::Broken,
            Some(c) => c,
            None => Built::Unsaid,
        }
    }

    pub(super) fn bad(self) -> bool {
        self.mark() == Mark::Bad
    }

    fn mark(self) -> Mark {
        match self {
            Built::Counts { errors: 0, failed: 0, .. } | Built::Tested { failed: 0, open: 0 } => Mark::Good,
            Built::Counts { errors: 0, .. } | Built::Tested { .. } => Mark::Doubt,
            Built::Counts { .. } | Built::Broken | Built::Slow | Built::Memory => Mark::Bad,
            Built::Unsaid | Built::Stopped => Mark::Neutral,
        }
    }

    fn title(self, name: &str) -> &'static str {
        match (self, name == "render") {
            (Built::Tested { failed: 0, open: 0 }, _) => "Checks passed",
            (Built::Counts { .. } | Built::Broken, _) if name == "test" => "Checks not run",
            (Built::Tested { .. } | Built::Unsaid, _) if name == "test" => "Checked",
            (Built::Tested { .. }, _) => "Checked",
            (Built::Counts { errors: 0, .. }, false) => "Built",
            (Built::Counts { errors: 0, .. }, true) => "Rendered",
            (Built::Counts { .. } | Built::Broken, false) => "Build failed",
            (Built::Counts { .. } | Built::Broken, true) => "Render failed",
            (Built::Unsaid, false) => "Build finished",
            (Built::Unsaid, true) => "Render finished",
            (Built::Slow, _) => "Took too long",
            (Built::Memory, _) => "Ran out of memory",
            (Built::Stopped, _) => "Stopped",
        }
    }

    /// What was wrong, for a build that is one line among others.
    pub(super) fn trouble(self) -> String {
        let s = |n: u32, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        match self {
            Built::Counts { errors: 0, failed: 0, .. } | Built::Tested { failed: 0, open: 0 } | Built::Unsaid | Built::Stopped => String::new(),
            Built::Counts { errors: 0, failed, .. } | Built::Tested { failed, .. } if failed > 0 => format!("{} failed", s(failed, "check")),
            Built::Counts { errors, .. } => s(errors, "error"),
            Built::Tested { open, .. } => format!("{open} without an answer"),
            Built::Broken => "did not run".into(),
            Built::Slow => "took too long".into(),
            Built::Memory => "ran out of memory".into(),
        }
    }

    pub(super) fn save(self) -> serde_json::Value {
        match self {
            Built::Counts { errors, warnings, failed } => serde_json::json!([errors, warnings, failed]),
            Built::Tested { failed, open } => serde_json::json!({"failed": failed, "open": open}),
            Built::Unsaid => "unsaid".into(),
            Built::Broken => "broken".into(),
            Built::Slow => "slow".into(),
            Built::Memory => "memory".into(),
            Built::Stopped => "stopped".into(),
        }
    }

    pub(super) fn load(v: &serde_json::Value) -> Option<Built> {
        if let Some(a) = v.as_array() {
            let n = |i: usize| a.get(i).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            return Some(Built::Counts { errors: n(0), warnings: n(1), failed: n(2) });
        }
        if let Some(failed) = v["failed"].as_u64() {
            return Some(Built::Tested { failed: failed as u32, open: v["open"].as_u64().unwrap_or(0) as u32 });
        }
        [Built::Unsaid, Built::Broken, Built::Slow, Built::Memory, Built::Stopped].into_iter().find(|b| b.save() == *v)
    }
}

/// `built in 3 ms, 1 part, 0 errors, 2 warnings; 1 of 6 checks FAILED`, or `end: 0 errors, …`; and
/// `end: 3 pass, 1 FAIL, 0 without an answer` of a test.
fn counts(line: &str) -> Option<Built> {
    let line = line.trim_start();
    if !line.starts_with("end: ") && !line.starts_with("built in ") {
        return None;
    }
    let words: Vec<&str> = line.split([' ', ',', ';']).filter(|w| !w.is_empty()).collect();
    let before = |what: &str| words.windows(2).find(|w| w[1].strip_suffix('s').unwrap_or(w[1]) == what).and_then(|w| w[0].parse().ok());
    if let (Some(failed), Some(open)) = (before("FAIL"), before("without")) {
        return Some(Built::Tested { failed, open });
    }
    let failed = words.windows(5).find(|w| w[1] == "of" && w[4] == "FAILED").and_then(|w| w[0].parse().ok()).unwrap_or(0);
    Some(Built::Counts { errors: before("error")?, warnings: before("warning")?, failed })
}

/// Whether a shell command builds, tests or renders a design (not one that only mentions it): the
/// kind of its row, and the design's file. Of several, a test says the most and a picture the least.
pub(super) fn in_command(command: &str) -> Option<(&'static str, String)> {
    let mut found: Option<(&'static str, String)> = None;
    for words in commands(command) {
        let mut w = words.iter().map(String::as_str).peekable();
        while let Some(&x) = w.peek() {
            let assigns = x.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_'));
            if x == "timeout" {
                w.next();
                while w.peek().is_some_and(|a| a.starts_with(|c: char| c == '-' || c.is_ascii_digit())) {
                    w.next();
                }
            } else if assigns || matches!(x, "do" | "then" | "else" | "if" | "while" | "!" | "{" | "time" | "env" | "exec" | "nice") {
                w.next();
            } else {
                break;
            }
        }
        if !w.next().is_some_and(|x| base_name(x) == "ploceus") {
            continue;
        }
        let kind = match w.next() {
            Some("build") => "build",
            Some("test") => "test",
            Some("render") => "render",
            _ => continue,
        };
        let file = w.find(|a| a.ends_with(".weave")).map(base_name).unwrap_or_default();
        let says = |k: &str| ["render", "build", "test"].iter().position(|x| *x == k);
        if found.as_ref().is_none_or(|f| says(f.0) <= says(kind)) {
            found = Some((kind, file));
        }
    }
    found
}

/// The simple commands of a Bash script, as words. Close enough to tell what runs: quotes and
/// here-documents (a design written into its file) are not taken for commands.
fn commands(script: &str) -> Vec<Vec<String>> {
    let mut text = String::new();
    let mut lines = script.lines();
    while let Some(l) = lines.next() {
        text.push_str(l);
        text.push('\n');
        if let Some((_, rest)) = l.split_once("<<").filter(|(_, r)| !r.starts_with('<')) {
            let tag: String = rest.trim_start_matches('-').trim_start().trim_start_matches(['\'', '"', '\\']).chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if !tag.is_empty() {
                lines.by_ref().find(|b| b.trim() == tag);
            }
        }
    }
    let (mut out, mut words, mut word, mut quote) = (vec![], vec![], String::new(), None);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('\''), c) => word.push(c),
            (_, '\\') => word.extend(chars.next().filter(|c| *c != '\n')),
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => quote = Some(c),
            (None, c) if c.is_whitespace() || ";|&()`".contains(c) => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                if c == '\n' || !c.is_whitespace() {
                    out.push(std::mem::take(&mut words));
                }
            }
            (None, c) => word.push(c),
        }
    }
    words.extend((!word.is_empty()).then_some(word));
    out.push(words);
    out
}

/// Whether an item is a build shown as a card. (One still being written shows as it is written.)
pub(super) fn is_build(item: &Item) -> bool {
    matches!(item, Item::Tool { name: "build" | "render" | "test", args: Some(a), writing: false, .. } if a.starts_with("$ "))
}

const HEIGHT: f32 = 40.0;
/// What the bar adds while it runs.
const BAR: f32 = 12.0;
const PAD: f32 = 16.0;
/// The bar keeps clear of the pill's round ends.
const BAR_PAD: f32 = 22.0;
/// A build shows for this long, however fast it was: the bar would only flash by.
const SHOWN: f64 = 0.7;

/// Whether a build runs simulations that are on their own card now.
pub(super) fn simulates(st: &ChatState, item: Option<&Item>, now: f64) -> bool {
    matches!(item, Some(Item::Tool { name: "test", status: Status::Running, .. })) && st.sims.on(now)
}

/// While the simulations it runs are on their own card (`sims.rs`), it makes room for that.
#[allow(clippy::too_many_arguments)]
pub(super) fn row(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, item: &Item, run: u64, pos: Pos2, w: f32) -> f32 {
    let on = simulates(st, Some(item), ctx.now);
    let away = tb(ui, gid(("b-away", run)), on, 0.3, EASE).clamp(0.0, 1.0);
    if away <= 0.0 {
        return card(st, ui, ctx, item, run, pos, w);
    }
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt(("b-away-ui", run)));
    cui.set_opacity(cui.opacity() * (1.0 - away));
    card(st, &mut cui, ctx, item, run, pos, w) * (1.0 - away)
}

/// `run`: the first call of its run of tool calls. The next build of the run takes over the card.
#[allow(clippy::too_many_arguments)]
fn card(st: &mut ChatState, ui: &mut Ui, ctx: &Ctx, item: &Item, run: u64, pos: Pos2, w: f32) -> f32 {
    let t = &ctx.t;
    let Item::Tool { id, name, status, args, output, built, .. } = item else { return 0.0 };
    let output = output.as_deref().and_then(steps::printed);
    let shown = st.shelf.there(ui.ctx(), steps::pictures(item));
    let born = appear(&mut st.seen, format!("b-{run}"), true, ctx.now).unwrap_or(ctx.now);
    let (mut rui, pos, _) = row_ui(ui, pos, w, born, 0.35, 6.0, ("build", run));
    let ui = &mut rui;

    // When it began and ended here. One that was over before the chat was shown is just over.
    let live = format!("b-live-{id}");
    let began = if *status == Status::Running { appear(&mut st.seen, live, true, ctx.now) } else { st.seen.get(&live).copied() };
    let ended = match (*status, began) {
        (Status::Running, _) => None,
        (_, None) => Some(f64::MIN),
        (_, Some(b)) => Some(*st.seen.entry(format!("b-done-{id}")).or_insert(ctx.now.max(b + SHOWN))),
    };
    let since = ended.map_or(-1.0, |e| (ctx.now - e).min(1e6) as f32);
    let building = since < 0.0;
    // Progress of a step of the ending: from `at` seconds after it, for `dur`.
    let step = |at: f32, dur: f32, curve: Curve| if building { 0.0 } else { curve.at((since - at) / dur) };
    if building || since < 1.2 {
        ui.ctx().request_repaint();
    }
    let built = built.unwrap_or(Built::Unsaid);
    let mark_c = colour(built.mark(), t);

    // The bar's room opens as a build begins and closes once the bar has filled.
    let room = EASE.at(began.map_or(1.0, |b| (ctx.now - b) as f32 / 0.3)) * (1.0 - step(0.28, 0.3, EASE));
    let card = Rect::from_min_size(pos, vec2(w, HEIGHT + BAR * room));
    let key = format!("act-{id}");
    let open = st.open.contains(&key);
    let ls = line_state(ui, card, ("b-card", id), open, !building);
    if ls.resp.clicked() {
        toggle(&mut st.open, &key);
    }
    let p = ui.painter().clone();
    p.rect(card, cr(card.height() / 2.0), lerp_color(t.bg, t.bg1, ls.hover), Stroke::new(1.0, t.line2), StrokeKind::Inside);
    let cy = card.top() + HEIGHT / 2.0;
    let ic = pos2(card.left() + PAD + 8.0, cy);
    let x = card.left() + PAD + 26.0;
    let right = card.right() - PAD;
    let font = sans(PROSE, 560);

    // Building: the box breathes, the word shimmers, and the seconds count.
    let away = step(0.0, 0.16, EASE_OUT);
    if away < 1.0 {
        let age = began.map_or(0.0, |b| (ctx.now - b).max(0.0)) as f32;
        let come = EASE.at(age / 0.3);
        let mut op = p.clone();
        op.multiply_opacity(come * (1.0 - away));
        let breathe = 0.5 - 0.5 * (age * TAU / 1.8).cos();
        let m = mark(ui);
        paint(&op, icons::BOX, ic, 16.0, lerp_color(t.text2, t.text, breathe));
        transform_since(ui, m, ic, (0.94 + 0.08 * breathe) * (1.0 - 0.3 * away), egui::Vec2::ZERO);
        let word = shimmer(ui, match *name { "render" => "Rendering", "test" => "Checking", _ => "Building" }, font.clone(), t.text2, t.text, age, w);
        put(&op, pos2(x, cy + 6.0 * (1.0 - come) - 6.0 * away), Align2::LEFT_CENTER, word);
        if age >= 2.0 {
            let mut sp = op.clone();
            sp.multiply_opacity(EASE.at((age - 2.0) / 0.3));
            put(&sp, pos2(right, cy), Align2::RIGHT_CENTER, galley(ui, duration(age as u32), sans(PROSE, 450), t.muted));
        }
    }
    if room > 0.0 {
        let mut bp = p.clone();
        bp.multiply_opacity(room);
        let track = Rect::from_min_max(pos2(card.left() + BAR_PAD, card.top() + HEIGHT - 2.0), pos2(card.right() - BAR_PAD, card.top() + HEIGHT + 1.0));
        let bp = bp.with_clip_rect(track.intersect(p.clip_rect()).intersect(card));
        // It fills in the colour of how it went (and full, hides what it covers as it fades).
        let fill = step(0.0, 0.26, EASE);
        if fill < 1.0 {
            bp.rect_filled(track, 1.5, t.bg3);
            bar(&bp, track, t.accent, began.map_or(0.0, |b| ctx.now - b) as f32);
        }
        if fill > 0.01 {
            bp.rect_filled(Rect::from_min_size(track.min, vec2(track.width() * fill, track.height())), 1.5, mark_c);
        }
    }

    // Over: the mark draws itself, the word rises in, and what stands out pops in after it.
    if !building {
        sign(&p, built.mark(), ic, mark_c, step(0.1, 0.5, EASE_OUT));
        let q = step(0.1, 0.32, EASE);
        let mut np = p.clone();
        np.multiply_opacity(q.clamp(0.0, 1.0));
        let word = put(&np, pos2(x, cy + 6.0 * (1.0 - q)), Align2::LEFT_CENTER, galley(ui, built.title(name), font, t.text));
        // Right to left: warnings, then what failed.
        let mut rx = right;
        // (What it showed the agent comes last, at the very right.)
        if !shown.is_empty() {
            let mut pui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).id_salt(("b-seen", id)));
            pui.set_opacity(pui.opacity() * step(0.34, 0.3, EASE).clamp(0.0, 1.0));
            let chips = !built.trouble().is_empty() || matches!(built, Built::Counts { warnings: 1.., .. });
            rx = card.right() - 12.0;
            rx -= pictures::previews(st, &mut pui, t, &shown, pos2(rx, cy), if chips { 0.0 } else { 120.0 }, ("build", id)) + 12.0;
        }
        if let Built::Counts { errors, warnings, failed } = built {
            let s = |n: u32| if n == 1 { "" } else { "s" };
            if warnings > 0 {
                rx -= chip(ui, &p, pos2(rx, cy), Some(icons::TRIANGLE_ALERT), &warnings.to_string(), t.warn, step(0.34, 0.4, SPRING)) + 12.0;
            }
            if errors > 0 {
                rx -= chip(ui, &p, pos2(rx, cy), None, &format!("{errors} error{}", s(errors)), t.bad, step(0.28, 0.4, SPRING)) + 12.0;
            } else if failed > 0 {
                rx -= chip(ui, &p, pos2(rx, cy), None, &format!("{failed} check{} failed", s(failed)), t.warn, step(0.28, 0.4, SPRING)) + 12.0;
            }
        }
        if let Built::Tested { failed, open } = built {
            if open > 0 {
                rx -= chip(ui, &p, pos2(rx, cy), None, &format!("{open} without an answer"), t.warn, step(0.34, 0.4, SPRING)) + 12.0;
            }
            if failed > 0 {
                rx -= chip(ui, &p, pos2(rx, cy), None, &format!("{failed} failed"), t.warn, step(0.28, 0.4, SPRING)) + 12.0;
            }
        }
        let show = ls.hover.max(ls.turn);
        if show > 0.0 && word.right() + 20.0 < rx {
            chevron(&p, word.right() + 3.0, cy, ls.turn, alpha(t.text2, 0.8 * show));
        }
    }

    // The command and its output, as other calls show theirs.
    let k = tb(ui, gid(("act-k", id)), open && !building, 0.24, CUBIC_OUT);
    if k <= 0.0 {
        return card.height();
    }
    let top = pos2(pos.x, card.bottom() + 6.0);
    let full = io_card(ui, ctx, args.as_deref(), output.as_deref(), top, w, true) + 6.0;
    let (shown, clip) = body_clip(ui, card.bottom(), full, k);
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(clip).id_salt(("b-io", id)));
    cui.set_clip_rect(clip);
    cui.set_opacity(cui.opacity() * slide_opacity(k));
    io_card(&cui, ctx, args.as_deref(), output.as_deref(), top - vec2(0.0, 4.0 * (1.0 - k)), w, false);
    card.height() + shown
}

/// A bar with no end in sight: two runners, half a lap apart, that stretch as they set off and
/// gather as they arrive.
pub(super) fn bar(p: &Painter, track: Rect, color: Color32, age: f32) {
    for lap in [0.0, 0.5] {
        let x = age / 1.7 - lap;
        if x < 0.0 {
            continue;
        }
        let at = |from: f32| track.left() + track.width() * EASE_IN_OUT.at((x.fract() - from) / 0.7);
        let r = Rect::from_min_max(pos2(at(0.3), track.top()), pos2(at(0.0), track.bottom()));
        if r.width() > 3.0 {
            p.rect_filled(r, 1.5, color);
        }
    }
}

/// The mark of an ending, drawn as with a pen, `k` of the way: its ring, then what is in it.
pub(super) fn sign(p: &Painter, mark: Mark, c: Pos2, color: Color32, k: f32) {
    let u = 16.0 / 24.0;
    let width = 1.7;
    let round = (k / 0.6).min(1.0);
    if round >= 1.0 {
        p.circle_stroke(c, 10.0 * u, Stroke::new(width, color));
    } else if round > 0.0 {
        let n = (48.0 * round).ceil().max(2.0);
        let ring: Vec<Pos2> = (0..=n as u32).map(|i| TAU * round * i as f32 / n).map(|a| c + vec2(a.sin(), -a.cos()) * 10.0 * u).collect();
        p.add(egui::Shape::line(ring, Stroke::new(width, color)));
    }
    let strokes: &[&[(f32, f32)]] = match mark {
        Mark::Good => &[&[(-4.0, 0.2), (-1.4, 2.8), (4.0, -2.8)]],
        Mark::Bad => &[&[(-3.0, -3.0), (3.0, 3.0)], &[(3.0, -3.0), (-3.0, 3.0)]],
        Mark::Doubt => &[&[(0.0, -4.0), (0.0, 0.6)], &[(0.0, 4.0), (0.0, 4.01)]],
        Mark::Neutral => &[&[(-3.4, 0.0), (3.4, 0.0)]],
    };
    let mut left = ((k - 0.5) / 0.5).clamp(0.0, 1.0) * strokes.len() as f32;
    for s in strokes {
        pen(p, &s.iter().map(|(x, y)| c + vec2(*x, *y) * u).collect::<Vec<_>>(), left.clamp(0.0, 1.0), Stroke::new(width, color));
        left -= 1.0;
    }
}

/// The first `k` of a line through `pts`, with round ends.
fn pen(p: &Painter, pts: &[Pos2], k: f32, stroke: Stroke) {
    if k <= 0.0 {
        return;
    }
    let mut left = pts.windows(2).map(|s| s[0].distance(s[1])).sum::<f32>() * k;
    let mut line = vec![pts[0]];
    for s in pts.windows(2) {
        let len = s[0].distance(s[1]);
        line.push(s[0] + (s[1] - s[0]) * (left / len).min(1.0));
        left -= len;
        if left <= 0.0 {
            break;
        }
    }
    for end in [line[0], line[line.len() - 1]] {
        p.circle_filled(end, stroke.width / 2.0, stroke.color);
    }
    p.add(egui::Shape::line(line, stroke));
}

/// A count at the card's right end, popping in. Returns its width.
fn chip(ui: &Ui, p: &Painter, right: Pos2, icon: Option<&'static str>, text: &str, color: Color32, q: f32) -> f32 {
    let g = galley(ui, text, sans(PROSE, 560), color);
    let w = g.size().x + if icon.is_some() { 18.0 } else { 0.0 };
    if q > 0.0 {
        let mut op = p.clone();
        op.multiply_opacity(q.clamp(0.0, 1.0));
        let m = mark(ui);
        put(&op, right, Align2::RIGHT_CENTER, g);
        if let Some(i) = icon {
            paint(&op, i, pos2(right.x - w + 7.0, right.y - 0.5), 14.0, color);
        }
        transform_since(ui, m, right - vec2(w / 2.0, 0.0), 0.7 + 0.3 * q, egui::Vec2::ZERO);
    }
    w
}

/// The scenes `editor-chat-build-<state>`: a build that ends after a second, as events from the
/// agent would have it (`building` does not end; `again` is one after two others; `open` shows the
/// command and output).
pub(super) struct Scene {
    key: (u32, u64),
    ends: f64,
    text: Option<&'static str>,
}

const COMMAND: &str = "ploceus build design.weave 2>&1 | tail -30";

pub(super) fn scene(st: &mut ChatState, design: u32, state: &str, now: f64) {
    let text = match state {
        "building" => None,
        "warnings" => Some("Shell exit 0\nbuilt in 412 ms, 2 parts, 0 errors, 3 warnings; 4 checks pass\nend: 0 errors, 3 warnings; 4 checks pass"),
        "checks" => Some("Shell exit 0\nbuilt in 1594 ms, 2 parts, 0 errors, 1 warning; 2 of 6 checks FAILED\nend: 0 errors, 1 warning; 2 of 6 checks FAILED"),
        "failed" => Some("Shell exit 1\nbuilt in 8 ms, 1 part, 1 error, 2 warnings\nend: 1 error, 2 warnings; first error[E0520] lid.soft"),
        "slow" => Some("Shell killed after 3600 s (the per-call wall-clock limit)"),
        "memory" => Some("Shell ran out of memory (exit 134): the per-call limit is 4 GB"),
        "unsaid" => Some("Shell exit 0\n  body  box 80x20x4"),
        "stopped" => Some(""),
        _ => Some("Shell exit 0\nbuilt in 96 ms, 2 parts, 0 errors, 0 warnings; 1 check pass\nend: 0 errors, 0 warnings; 1 check pass"),
    };
    st.design(design).current = None;
    st.send(design, "Make the door 1 mm thicker.".into(), now, None);
    let Some(r) = &mut st.run else { return };
    r.live = true;
    let key = (design, r.thread);
    st.live.insert(key, Default::default());
    let call = |id: &str| serde_json::json!({"type": "tool_use", "id": id, "name": "mcp__ploceus__shell", "input": {"command": if state == "rendered" { "ploceus render design.weave a.png" } else { COMMAND }}});
    if state == "again" {
        for id in ["s1", "s2"] {
            st.apply(key, call(id), now);
            st.apply(key, serde_json::json!({"type": "tool_result", "id": id, "text": "Shell exit 1\nend: 1 error, 0 warnings"}), now);
        }
    }
    st.apply(key, call("s"), now);
    if state == "open"
        && let Some(Item::Tool { id, .. }) = st.thread_mut(key).and_then(|t| t.items.iter().rfind(|i| is_build(i)))
    {
        let open = format!("act-{id}");
        st.open.insert(open);
    }
    st.scene_build = Some(Scene { key, ends: now + 1.0, text });
}

/// End the scene's build when it is time.
pub(super) fn scene_step(st: &mut ChatState, now: f64) {
    if let Some(Scene { key, text: Some(text), .. }) = st.scene_build.take_if(|s| s.text.is_some() && now >= s.ends) {
        if text.is_empty() {
            st.stop(now);
        } else {
            st.apply(key, serde_json::json!({"type": "tool_result", "id": "s", "text": text}), now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_build_says() {
        let c = |errors, warnings, failed| Built::Counts { errors, warnings, failed };
        let digest = "Shell exit 0\nbuilt in 941 ms, 1 part, 1 error, 1 warning; 1 check pass\nend: 0 errors, 2 warnings; 2 checks pass; first warning[W0750] hook; fix: join it to 3 errors\nSaved a.weave";
        assert_eq!(Built::read(digest, false), c(0, 2, 0), "the last build");
        assert_eq!(Built::read("Shell exit 0\nbuilt in 9 ms, 1 part, 0 errors, 0 warnings (2 accepted); 3 of 6 checks FAILED", false), c(0, 0, 3));
        assert_eq!(Built::read("Shell exit 0\nend: 0 errors, 0 warnings; 1 of 1 check FAILED", false), c(0, 0, 1));
        assert_eq!(Built::read("Shell exit 1\n  body  box; the end: 3 errors", false), Built::Unsaid);
        assert_eq!(Built::read("a.weave changed outside shell. Re-read it first.", true), Built::Broken);
        assert_eq!(Built::read("Shell killed after 100 s (the limit)\nend: 0 errors, 0 warnings", false), Built::Slow);
        assert_eq!(Built::read("Shell ran out of memory (exit 134)", false), Built::Memory);
        assert_eq!(Built::read("The user stopped this command. Output so far is below.", false), Built::Stopped);
        let tested = |failed, open| Built::Tested { failed, open };
        assert_eq!(Built::read("Shell exit 1\npass  a\nFAIL  b\nend: 3 pass, 1 FAIL, 2 without an answer", false), tested(1, 2));
        assert_eq!(Built::read("Shell exit 0\nend: 3 pass, 0 FAIL, 0 without an answer; every check of the design passes as it is now", false).title("test"), "Checks passed");
        for b in [c(1, 2, 3), tested(1, 2), Built::Unsaid, Built::Broken, Built::Slow, Built::Memory, Built::Stopped] {
            assert_eq!(Built::load(&b.save()), Some(b));
        }
        assert_eq!(Built::load(&serde_json::Value::Null), None);
    }

    #[test]
    fn which_commands_build() {
        let is = |c: &str| in_command(c).map(|(k, f)| format!("{k} {f}"));
        for c in [
            "ploceus build a.weave",
            "cd /work; sed -i 's/x/y/' a.weave && ploceus build a.weave 2>&1 | tail -30",
            "time PLOCEUS_X=1 timeout -k 5 95 /opt/bin/ploceus build \"parts/a.weave\" --json",
            "for i in 1 2; do\n  ploceus build a.weave; done",
            "cat > a.weave <<'EOF'\n// the lid's edge; don't cut\npart a material PLA {}\nEOF\nploceus build a.weave",
            "ploceus build a.weave; ploceus render a.weave a.png",
            "ploceus render b.weave b.png && ploceus build a.weave",
            "ploceus build \\\n  a.weave",
        ] {
            assert_eq!(is(c).as_deref(), Some("build a.weave"), "{c}");
        }
        assert_eq!(is("ploceus render a.weave a.png --view iso").as_deref(), Some("render a.weave"));
        assert_eq!(is("ploceus build a.weave && ploceus test a.weave 'safety_factor(arm)' 2>&1 | tail").as_deref(), Some("test a.weave"));
        assert_eq!(is("ploceus build $F").as_deref(), Some("build "));
        for c in ["grep -rn 'ploceus build' docs", "echo \"x; ploceus build a.weave\"", "cat <<EOF\nploceus build a.weave\nEOF", "ploceus docs cli", "echo ploceus build a.weave", ""] {
            assert_eq!(is(c), None, "{c}");
        }
    }
}
