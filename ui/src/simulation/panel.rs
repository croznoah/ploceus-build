//! The Checks panel: the list of questions, a page for each, and Print setup. Edits are
//! queued until the borrowed build has been drawn.
use super::answers::{self, Answer, Group, Status};
use super::*;

pub(super) fn show(ui: &mut Ui, aside: Rect, sim: &mut Sim, t: &Theme, frame: &Frame<'_>, log: &[crate::real::BuildLog], actions: &mut Actions) {
    let b = frame.build;
    let mut panel = widgets::child(ui, aside, ("simulation-panel", frame.project.id));
    let ui = &mut panel;
    ui.painter().rect_filled(aside, 0., t.bg);
    let mut body = aside.shrink2(vec2(11., 0.));
    if sim.page == Page::List {
        let card = Rect::from_min_max(pos2(body.left() + 5., body.bottom() - 76.), pos2(body.right() - 5., body.bottom() - 16.));
        body.max.y = card.top() - 8.;
        if print_card(ui, t, card, b) {
            sim.go(Page::Print);
        }
    }
    let mut content = widgets::child(ui, body, "body");
    content.spacing_mut().item_spacing = vec2(8., 10.);
    egui::ScrollArea::vertical().id_salt(("sim-scroll", sim.page)).auto_shrink([false, false]).show(&mut content, |ui| {
        ui.set_width(ui.available_width());
        ui.add_space(16.);
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(5, 0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if frame.building {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
            if sim.page != Page::List && back(ui, t, "All checks") {
                if sim.historical() {
                    sim.reset_field();
                    sim.view.fitted = false;
                }
                sim.go(Page::List);
            }
            if !frame.valid && !sim.historical() {
                box_frame(ui, t.bad_bg, |ui| {
                    ui.label(RichText::new("Build failed · showing last good geometry").font(sans(12.5, 600)).color(t.bad));
                    for d in b.diags.iter().filter(|d| d.error) {
                        note(ui, t, &d.message);
                        if let Some(f) = &d.fix {
                            note(ui, t, f);
                        }
                    }
                });
            }
            match sim.page {
                Page::List => list(ui, t, sim, frame),
                Page::Group(Group::Strength) => strength(ui, t, sim, frame, log, actions),
                Page::Group(g) => other(ui, t, sim, frame, g, log, actions),
                Page::Print => print_setup(ui, t, sim, frame, actions),
            }
        });
        ui.add_space(18.);
    });
}

// ---------------------------------------------------------------- the list

fn heading(ui: &mut Ui, t: &Theme, title: &str, sub: &str) {
    ui.add(egui::Label::new(RichText::new(title).font(sans(20., 650)).color(t.text)).wrap());
    if !sub.is_empty() {
        ui.add_space(-5.);
        ui.add(egui::Label::new(RichText::new(sub).font(sans(13., 400)).color(t.text2)).wrap());
    }
}

/// A status colour dark enough (light on a dark theme) to read as small text on its own tint.
fn ink(t: &Theme, c: Color32) -> Color32 {
    mix(c, 0.62, t.text)
}

fn tone(t: &Theme, s: Status) -> (Color32, Color32) {
    match s {
        Status::Pass => (ink(t, t.ok), t.ok_bg),
        Status::Fail => (ink(t, t.bad), t.bad_bg),
        Status::Warning => (ink(t, t.warn), t.warn_bg),
        Status::NotTested => (t.text2, t.bg2),
    }
}

fn list(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>) {
    heading(ui, t, &frame.summary.title, if frame.building { "Building…" } else { &frame.summary.sub });
    ui.add_space(6.);
    ui.spacing_mut().item_spacing.y = 0.;
    for a in &frame.summary.groups {
        if row(ui, t, a) {
            sim.go(Page::Group(a.group));
        }
    }
}

fn row(ui: &mut Ui, t: &Theme, a: &Answer) -> bool {
    let word = widgets::galley(ui, a.status.word(), sans(12., 600), tone(t, a.status).0);
    let width = ui.available_width();
    let pill = vec2(word.size().x + 18., 23.);
    let line = widgets::galley_lh(ui, &a.line, sans(12.5, 400), t.text2, width - pill.x - 12., 17., 3);
    let (r, resp) = ui.allocate_exact_size(vec2(width, (line.size().y + 40.).max(60.)), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r.expand2(vec2(7., 0.)), 11., t.bg1);
    }
    widgets::hline(p, r.left(), r.right(), r.top(), t.line);
    p.text(r.min + vec2(0., 11.), Align2::LEFT_TOP, a.group.name(), sans(13.5, 650), t.text);
    widgets::put(p, r.min + vec2(0., 30.), Align2::LEFT_TOP, line);
    let at = Rect::from_center_size(pos2(r.right() - pill.x / 2., r.center().y), pill);
    p.rect_filled(at, 11.5, tone(t, a.status).1);
    widgets::put(p, at.center(), Align2::CENTER_CENTER, word);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", a.group.name(), a.status.word())));
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn print_card(ui: &mut Ui, t: &Theme, r: Rect, b: &Build) -> bool {
    let resp = ui.interact(r, ui.scope_id().with("print-setup"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect(r, 14., if resp.hovered() { t.bg1 } else { t.surface }, Stroke::new(1., t.line2), egui::StrokeKind::Inside);
    let edit = p.text(r.right_center() - vec2(14., 0.), Align2::RIGHT_CENTER, "Edit", sans(13., 650), t.text);
    let left = r.left_center() + vec2(14., 0.);
    p.text(left - vec2(0., 9.), Align2::LEFT_CENTER, "Print setup", sans(13.5, 650), t.text);
    widgets::put(
        p,
        left + vec2(0., 10.),
        Align2::LEFT_CENTER,
        widgets::galley_elide(ui, &answers::print_line(b), sans(12.5, 400), t.text2, edit.left() - left.x - 10.),
    );
    resp.clicked()
}

fn back(ui: &mut Ui, t: &Theme, text: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(100., 22.), Sense::click());
    let color = if resp.hovered() { t.text } else { t.text2 };
    icons::paint(ui.painter(), icons::ARROW_LEFT, r.left_center() + vec2(7., 0.), 14., color);
    ui.painter().text(r.left_center() + vec2(21., 0.), Align2::LEFT_CENTER, text, sans(13., 560), color);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

// ---------------------------------------------------------------- strength

fn strength(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, log: &[crate::real::BuildLog], actions: &mut Actions) {
    let b = frame.build;
    let a = frame.summary.get(Group::Strength);
    if sim.historical() {
        let title = sim.study.current.as_ref().map(|r| r.title()).unwrap_or_default();
        heading(ui, t, &title, "An earlier version of this design, with the shape and results saved then.");
        solve(ui, t, sim, frame, None, actions);
        return;
    }
    let Some(&(case_index, part)) = frame.choices.get(sim.choice) else {
        heading(ui, t, a.map_or("Strength is not tested", |a| &a.title), Group::Strength.about());
        loading(ui, t, sim, frame, actions);
        chat_button(ui, t, Group::Strength, frame, actions);
        if let Some(a) = a {
            rows(ui, t, frame, sim, a, actions);
            warnings(ui, t, b, a);
        }
        common(ui, t, sim, frame, log, actions);
        return;
    };
    let case = &frame.build.analysis.as_ref().unwrap().loads[case_index];
    cases(ui, t, sim, frame);
    let found = b.strength.iter().find(|s| s.part == part && s.case == case.name);
    if let Some(s) = found {
        let (title, bend) = answers::holds(b, s);
        heading(ui, t, &title, &bend);
    }
    if sim.study.busy() {
        ui.horizontal(|ui| {
            ui.spinner();
            note(ui, t, "Working out where it is stressed…");
        });
    }
    if let Some(e) = &sim.study.error {
        box_frame(ui, t.warn_bg, |ui| note(ui, t, e));
    }
    if let Some(solid) = found.and_then(|s| s.solid.as_deref()) {
        let core = solid.contains("lattice");
        let text = if core {
            "Assumes solid plastic. The lattice inside makes it weaker than this.".to_string()
        } else {
            format!("Assumes solid plastic. A print at {}% infill is weaker than this.", trim(b.machine.infill * 100.))
        };
        amber(ui, t, &text);
    }

    // What pushes and what holds, written back to the design.
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        let loads: Vec<_> = case.loads.iter().filter(|l| l.part == part).collect();
        for (n, l) in loads.iter().enumerate() {
            let start = l.span.start as usize;
            let ranges = source::load_ranges(&l.text).filter(|_| source::still_there(frame.text, start, &l.text));
            let nth = if loads.len() > 1 { format!(" {}", n + 1) } else { String::new() };
            let amount = answers::amount(l);
            let way = way(l.direction);
            let place = answers::place(&l.what, part);
            match ranges {
                Some((v, on)) => {
                    let raw = l.text[v.clone()].to_string();
                    let shown = if l.kind == ploceus_eval::loads::LoadKind::Force { format!("{amount}, {way}") } else { amount };
                    if let Some(new) = field_row(ui, t, sim, &format!("Load{nth}"), &shown, &raw, Slot::Amount(l.span.start), None) {
                        actions.replace(frame.text, start + v.start..start + v.end, new, &mut sim.slip);
                    }
                    let raw = l.text[on.clone()].to_string();
                    if let Some(new) = field_row(ui, t, sim, &format!("Pushes on{nth}"), &place, &raw, Slot::Place(l.span.start), Some(b)) {
                        actions.replace(frame.text, start + on.start..start + on.end, new, &mut sim.slip);
                    }
                }
                // Written in another file, or from a value the tab cannot find in the text.
                None => {
                    fact_row(ui, t, &format!("Load{nth}"), &format!("{amount}, {way}"));
                    fact_row(ui, t, &format!("Pushes on{nth}"), &place);
                }
            }
        }
        if let Some(g) = &case.gravity {
            let g = g.accel.length() / ploceus_lang::units::G_MM;
            fact_row(ui, t, "Its own weight", if (g - 1.).abs() < 1e-3 { "Counted" } else { "Counted, scaled" });
        }
        let held: Vec<_> = case.supports.iter().filter(|s| s.part == part).collect();
        for (n, s) in held.iter().enumerate() {
            let label = if held.len() > 1 { format!("Held by {}", n + 1) } else { "Held by".into() };
            let line = frame.text.get(s.span.start as usize..s.span.end as usize).unwrap_or_default();
            let place = answers::place(&s.what, part);
            match line.find(&s.what) {
                Some(k) => {
                    if let Some(new) = field_row(ui, t, sim, &label, &place, &s.what, Slot::Held(s.span.start, n), Some(b)) {
                        let at = s.span.start as usize + k;
                        actions.replace(frame.text, at..at + s.what.len(), new, &mut sim.slip);
                    }
                }
                None => fact_row(ui, t, &label, &place),
            }
        }
        if let Some(p) = b.prints.iter().find(|p| p.part == part) {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
            widgets::hline(ui.painter(), r.left(), r.right(), r.top(), t.line);
            widgets::hline(ui.painter(), r.left(), r.right(), r.bottom(), t.line);
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "Printed in", sans(13., 400), t.text);
            let text = format!("{}, {}", p.material, answers::lies(p));
            let g = widgets::galley(ui, text, sans(13., 560), t.text);
            let at = Align2::RIGHT_CENTER.anchor_size(r.right_center(), g.size());
            let resp = ui.interact(at.expand(4.), ui.scope_id().with("printed-in"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            widgets::hline(ui.painter(), at.left(), at.right(), at.bottom(), if resp.hovered() { t.text } else { t.muted });
            widgets::put(ui.painter(), r.right_center(), Align2::RIGHT_CENTER, g);
            if resp.clicked() {
                sim.go(Page::Print);
            }
        }
    });
    if let Some(slip) = &sim.slip {
        amber(ui, t, slip);
    }
    if sim.pick.is_some() {
        note(ui, t, "Click a face on the model, or type its name and press Enter.");
    }
    if let Some(a) = a {
        rows(ui, t, frame, sim, a, actions);
        warnings(ui, t, b, a);
    }
    loading(ui, t, sim, frame, actions);
    if disclose(ui, t, sim) {
        if let Some(answer) = found.and_then(|s| s.answer.as_ref()) {
            let material = b.prints.iter().find(|p| p.part == part).map_or("It", |p| &p.material);
            figure(ui, t, "Stress used for the margin", &format!("{} MPa", answers::figures(answer.stress)));
            figure(ui, t, &format!("{material} yields at"), &format!("{} MPa", answers::figures(answer.yields)));
        }
        let (peak, mesh) = match &sim.study.result {
            Some(f) => (format!("{} MPa", number(f.range[0].1)), f.stats.split(" · ").next().unwrap_or_default().to_string()),
            None => ("Not run".into(), "Not run".into()),
        };
        figure(ui, t, "Highest stress in the 3D solve", &peak);
        figure(ui, t, "3D mesh", &mesh);
        if let Some(why) = differ(sim, found) {
            note(ui, t, &why);
        }
        solve(ui, t, sim, frame, Some((case_index, part)), actions);
        common_parts(ui, t, frame, log);
    }
}

/// Why the margin's stress and the 3D solve's highest stress are two numbers.
fn differ(sim: &Sim, s: Option<&ploceus_eval::sim::Strength>) -> Option<String> {
    let f = sim.study.result.as_ref()?;
    let a = s?.answer.as_ref()?;
    let used = if a.fea { "the stress away from that edge" } else { "the stress along the part" };
    if f.notes.iter().any(|n| n.contains("sharp edge")) {
        return Some(format!("The 3D peak sits on a sharp inside edge, where it keeps rising as the mesh gets finer. The margin uses {used} instead."));
    }
    ((f.range[0].1 as f64 - a.stress).abs() > 0.05 * a.stress).then(|| {
        if a.fea {
            "The two come from different meshes. The margin uses the one the build refined.".into()
        } else {
            "The margin comes from a formula for this shape, far enough from its limit that the build did not need a 3D solve. The 3D solve also sees corners and edges.".into()
        }
    })
}

fn way(d: ploceus_geom::Vec3) -> &'static str {
    let (x, y, z) = (d.x.abs(), d.y.abs(), d.z.abs());
    if x.max(y).max(z) < 0.99 {
        "at an angle"
    } else if z > x.max(y) {
        if d.z < 0. { "down" } else { "up" }
    } else if x > y {
        if d.x < 0. { "to the left" } else { "to the right" }
    } else if d.y < 0. {
        "to the front"
    } else {
        "to the back"
    }
}

/// The load case shown: side by side when few, a menu when many.
fn cases(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>) {
    let choices = frame.choices;
    if choices.len() < 2 {
        return;
    }
    let loads = &frame.build.analysis.as_ref().unwrap().loads;
    let several = choices.iter().any(|c| c.1 != choices[0].1);
    let names: Vec<String> = choices
        .iter()
        .map(|&(i, part)| {
            let case = runs::pretty(&loads[i].name);
            if several { format!("{} · {case}", runs::pretty(part)) } else { case }
        })
        .collect();
    let old = sim.choice;
    let width = ui.available_width();
    let wide = names.iter().map(|n| widgets::text_width(ui, n, sans(13., 560)) + 22.).fold(0., f32::max) * names.len() as f32 + 8.;
    if names.len() <= 4 && wide <= width {
        let (r, _) = ui.allocate_exact_size(vec2(width, 40.), Sense::hover());
        ui.painter().rect_filled(r, 12., t.bg2);
        let w = (width - 8.) / names.len() as f32;
        for (k, name) in names.iter().enumerate() {
            let one = Rect::from_min_size(r.min + vec2(4. + w * k as f32, 4.), vec2(w, 32.));
            let resp = ui.interact(one, ui.scope_id().with(("case", k)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            if k == sim.choice {
                widgets::shadows(ui.painter(), one, widgets::cr(9.), &t.shadow_sm());
                ui.painter().rect_filled(one, 9., t.surface);
            }
            ui.painter().text(one.center(), Align2::CENTER_CENTER, name, sans(13., 560), if k == sim.choice || resp.hovered() { t.text } else { t.text2 });
            if resp.clicked() {
                sim.choice = k;
            }
        }
    } else {
        combo(ui, t, "case-menu", &names[sim.choice.min(names.len() - 1)], width, |ui| {
            for (k, name) in names.iter().enumerate() {
                if menu_item(ui, t, name, k == sim.choice) {
                    sim.choice = k;
                }
            }
        });
    }
    if old != sim.choice {
        sim.reset_field();
        sim.probe = None;
        sim.edit = None;
        sim.pick = None;
        ui.ctx().request_repaint();
    }
}

/// The 3D solve: its readings, its forces, and the buttons that run, compare and save it.
fn solve(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, choice: Option<(usize, &str)>, actions: &mut Actions) {
    fields(ui, t, sim);
    if let Some(f) = &sim.study.result {
        details(ui, t, "3D solve", |ui| {
            ui.horizontal(|ui| {
                note(ui, t, "Exaggerate bending");
                ui.add(egui::DragValue::new(&mut sim.amplification).range(1.0..=100.).speed(0.1).suffix("×"));
            });
            note(ui, t, &f.stats);
            for n in f.notes.iter().filter(|n| !n.starts_with("Assumes ")) {
                note(ui, t, n);
            }
        });
        details(ui, t, "Forces & reactions", |ui| {
            for (name, v) in &f.forces {
                note(ui, t, name);
                ui.columns(3, |cols| {
                    for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
                        let (r, _) = cols[i].allocate_exact_size(vec2(cols[i].available_width(), 42.), Sense::hover());
                        let p = cols[i].painter();
                        p.rect_filled(r, 9., t.bg1);
                        p.text(r.center() - vec2(0., 9.), Align2::CENTER_CENTER, axis, sans(10., 500), t.muted);
                        p.text(r.center() + vec2(0., 8.), Align2::CENTER_CENTER, format!("{} N", trim(v[i])), sans(12., 600), t.text);
                    }
                });
            }
        });
        if let Some(current) = &sim.study.current
            && let Some(other) = sim.archive.entries.iter().find(|r| r.id != current.id && r.part == current.part)
        {
            details(ui, t, "Compared with the last run", |ui| {
                note(ui, t, &format!("{} → {}", other.title(), current.title()));
                if other.revision != current.revision {
                    note(ui, t, "These runs use different versions of the design.");
                }
                for (j, (name, unit)) in field::METRICS.iter().enumerate() {
                    note(ui, t, &format!("{name}   {} → {} {unit}", number(other.peaks[j]), number(current.peaks[j])));
                }
                if link(ui, t, "Show that run") {
                    actions.run = Some(other.clone());
                }
            });
        }
    }
    let idle = !sim.study.busy() && !frame.building;
    let fine = !sim.study.result.as_ref().is_some_and(|f| f.fine);
    let word = if fine { "Run finer solve" } else { "Run quick solve" };
    let runs = 140.;
    let gap = 8.;
    let run_width = widgets::Pill::new(word).icon(icons::PLAY).width(ui);
    let inline = choice.is_some() && run_width + gap + runs <= ui.available_width();
    let (first, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
    let mut x = first.left();
    if let Some((case, part)) = choice
        && let Some(model) = &frame.build.analysis
    {
        let r = Rect::from_min_size(first.min, vec2(run_width, 34.));
        let pill = widgets::Pill::new(word).icon(icons::PLAY).enabled(idle).show_in(ui, r);
        if pill.on_hover_text(if fine { "Up to 20 seconds" } else { "Up to 2 seconds" }).clicked() {
            sim.study.start(model.clone(), part.into(), model.loads[case].name.clone(), fine, &sim.archive, ui.ctx().clone());
        }
        x = r.right() + gap;
    }
    if inline || choice.is_none() {
        picker(ui, Rect::from_min_size(pos2(x, first.top()), vec2(runs, 34.)), t, sim, frame);
    }
    let (second, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
    let mut x = second.left();
    if !inline && choice.is_some() {
        picker(ui, Rect::from_min_size(second.min, vec2(runs, 34.)), t, sim, frame);
        x += runs + gap;
    }
    export(ui, pos2(x, second.center().y), actions);
}

fn export(ui: &mut Ui, at: Pos2, actions: &mut Actions) {
    if widgets::Pill::new("Export report").icon(icons::DOWNLOAD).show_at(ui, at, Align2::LEFT_CENTER).clicked() {
        actions.export = true;
    }
}

// ---------------------------------------------------------------- the other pages

fn other(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, g: Group, log: &[crate::real::BuildLog], actions: &mut Actions) {
    let b = frame.build;
    let Some(a) = frame.summary.get(g) else {
        sim.go(Page::List);
        return;
    };
    let mut text = g.about().to_string();
    if g == Group::Printability
        && let Some(under) = support_text(b)
    {
        text = under;
    }
    heading(ui, t, &a.title, &text);
    rows(ui, t, frame, sim, a, actions);
    if g == Group::Printability {
        for p in b.prints.iter().filter(|_| b.prints.len() > 1) {
            let need = if p.analysis.support > 0.5 { format!("{} mm² of support", answers::figures(p.analysis.support)) } else { "no support".into() };
            figure(ui, t, &runs::pretty(&p.part), &need);
        }
    }
    if g == Group::Size {
        for p in &b.prints {
            if let Some(e) = &p.estimate {
                let name = if b.prints.len() > 1 { format!("{} as printed", runs::pretty(&p.part)) } else { "As printed".into() };
                figure(ui, t, &name, &format!("about {} g, {} m of filament", answers::figures(e.printed), answers::figures(e.length)));
            }
        }
    }
    warnings(ui, t, b, a);
    if g == Group::Stability {
        push_test(ui, t, sim, b, actions);
    }
    chat_button(ui, t, g, frame, actions);
    common(ui, t, sim, frame, log, actions);
}

/// What needs support, said plainly (the faces are marked on the model).
fn support_text(b: &Build) -> Option<String> {
    let mut need: Vec<_> = b.prints.iter().filter(|p| p.analysis.support > 0.5 && !p.analysis.issues.is_empty()).collect();
    need.sort_by(|x, y| y.analysis.support.total_cmp(&x.analysis.support));
    let p = need.first()?;
    let mut places: Vec<String> = Vec::new();
    for i in &p.analysis.issues {
        let name = i.face.split('.').next().unwrap_or_default().replace('_', " ");
        if !places.contains(&name) {
            places.push(name);
        }
    }
    let more = places.len().saturating_sub(2);
    places.truncate(2);
    let mut of = places.join(" and the ");
    if more > 0 {
        of.push_str(&format!(" and {more} more"));
    }
    let big = b.diags.iter().any(|d| matches!(d.code.as_str(), "W0620" | "W0630"));
    let bed = if big { "It is too big for the bed." } else { "It fits the bed." };
    let on = if b.prints.len() > 1 { format!(" on {}", runs::pretty(&p.part).to_lowercase()) } else { String::new() };
    Some(format!("{bed} The underside of the {of}{on} hangs over nothing, so the slicer has to add support there. It is marked on the model."))
}

/// The design's own checks on this page: a sentence each, opening to what the build said.
fn rows(ui: &mut Ui, t: &Theme, frame: &Frame<'_>, sim: &mut Sim, a: &Answer, actions: &mut Actions) {
    if a.checks.is_empty() {
        return;
    }
    let b = frame.build;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 2.;
        for &i in &a.checks {
            let c = &b.checks[i];
            let mut text = answers::sentence(c, &frame.reads[i]);
            if let Some((_, tail)) = c.text.split_once("case:") {
                text.push_str(&format!(" · {}", runs::pretty(tail.split([',', ')']).next().unwrap_or_default().trim())));
            } else if b.parts.iter().filter(|p| !p.reference).count() > 1
                && let Some(part) = frame.reads[i].part
            {
                text.push_str(&format!(" · {}", runs::pretty(part)));
            }
            let selected = sim.selected == Some(i);
            if check_row(ui, t, &text, c.pass, selected) {
                sim.selected = (!selected).then_some(i);
            }
            if selected {
                box_frame(ui, t.bg1, |ui| {
                    ui.add(egui::Label::new(RichText::new(&c.text).font(mono(11.5, 600)).color(t.text)).wrap());
                    note(ui, t, &c.detail);
                    if is_structural(&c.text) && !frame.building {
                        let (word, to) = if c.text.contains("fine: true") {
                            ("Let the build choose the solve", without_fine(&c.text))
                        } else {
                            ("Always use the finer solve here", with_fine(&c.text))
                        };
                        if let Some(to) = to
                            && link(ui, t, word)
                        {
                            actions.fine = Some((c.text.clone(), to));
                        }
                    }
                });
            }
        }
    });
}

fn warnings(ui: &mut Ui, t: &Theme, b: &Build, a: &Answer) {
    if a.warnings.is_empty() {
        return;
    }
    let title = if a.warnings.len() == 1 { "Warning from the build".into() } else { format!("{} warnings from the build", a.warnings.len()) };
    details(ui, t, &title, |ui| {
        for &i in &a.warnings {
            note(ui, t, &b.diags[i].message);
            if let Some(f) = &b.diags[i].fix {
                note(ui, t, &format!("To fix: {f}"));
            }
        }
    });
}

fn chat_button(ui: &mut Ui, t: &Theme, g: Group, frame: &Frame<'_>, actions: &mut Actions) {
    let b = frame.build;
    let title = b.design.as_ref().map(|d| d.0.replace('_', " ")).unwrap_or_else(|| frame.project.title.clone());
    let a = frame.summary.get(g);
    let trouble = a.filter(|a| matches!(a.status, Status::Fail | Status::Warning));
    let (word, prompt) = match trouble {
        Some(a) => ("Ask for a fix in chat", format!("The {} check of {title} says: {}. {}. Fix it, and keep everything else as it is.", g.name().to_lowercase(), a.title, a.line)),
        None => {
            let (word, prompt) = g.ask();
            (word, format!("{prompt} for {title}. Ask me first for anything you need to know."))
        }
    };
    let _ = t;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
    let pill = widgets::Pill::new(word).primary().height(38.).pad(18.);
    if pill.show_at(ui, r.left_center(), Align2::LEFT_CENTER).clicked() {
        actions.ask = Some(prompt);
    }
}

/// "Show details": the same switch on every page.
fn disclose(ui: &mut Ui, t: &Theme, sim: &mut Sim) -> bool {
    let word = if sim.details { "Hide details" } else { "Show details" };
    let resp = ui.add(egui::Label::new(RichText::new(word).font(sans(13., 650)).color(t.text)).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        sim.details = !sim.details;
        ui.ctx().request_repaint();
    }
    sim.details
}

fn common(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, log: &[crate::real::BuildLog], actions: &mut Actions) {
    if disclose(ui, t, sim) {
        common_parts(ui, t, frame, log);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        export(ui, r.left_center(), actions);
    }
}

fn common_parts(ui: &mut Ui, t: &Theme, frame: &Frame<'_>, log: &[crate::real::BuildLog]) {
    let b = frame.build;
    if log.len() > 1 {
        details(ui, t, "Compare builds", |ui| {
            for l in log.iter().rev().take(6) {
                note(ui, t, &format!("#{}  {}  ·  {}", l.n, l.change, l.checks.map(|(p, n)| format!("{p}/{n} passed")).unwrap_or_default()));
            }
        });
    }
    details(ui, t, "Assumptions", |ui| {
        for c in &b.loads {
            note(ui, t, &c.head);
            for l in &c.lines {
                note(ui, t, l);
            }
        }
        for n in &b.notes {
            note(ui, t, n);
        }
        note(ui, t, &format!("Built in {:.0} ms", b.total_ms));
    });
}

// ---------------------------------------------------------------- print setup

const SIDES: [(&str, Option<&str>); 7] = [
    ("As modelled", None),
    ("Pick for me", Some("auto")),
    ("Upside down", Some("flipped")),
    ("Left side", Some("-x")),
    ("Right side", Some("+x")),
    ("Front", Some("-y")),
    ("Back", Some("+y")),
];

fn print_setup(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, actions: &mut Actions) {
    let b = frame.build;
    let sub = if frame.building { "Building…" } else { "" };
    heading(ui, t, "Print setup", sub);
    let parts: Vec<&str> = b.prints.iter().map(|p| p.part.as_str()).collect();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        if parts.len() > 1 {
            sim.print.part = sim.print.part.min(parts.len() - 1);
            let shown = runs::pretty(parts[sim.print.part]);
            setting(ui, t, "Part", |ui| {
                combo(ui, t, "print-part", &shown, 150., |ui| {
                    for (k, p) in parts.iter().enumerate() {
                        if menu_item(ui, t, &runs::pretty(p), k == sim.print.part) {
                            sim.print.part = k;
                        }
                    }
                });
            });
        }
        if let Some(p) = b.prints.get(sim.print.part.min(parts.len().saturating_sub(1))) {
            let here = source::has_part(frame.text, &p.part);
            if here {
                setting(ui, t, "Material", |ui| {
                    combo(ui, t, "print-material", &p.material, 150., |ui| {
                        for m in ploceus_eval::material::MATERIALS.iter() {
                            if menu_item(ui, t, m.name, m.name == p.material)
                                && let Some((r, new)) = source::part_word(frame.text, &p.part, "material", Some(source::material_word(m)))
                            {
                                actions.replace(frame.text, r, new, &mut sim.slip);
                            }
                        }
                    });
                });
            } else {
                fact_row(ui, t, "Material", &p.material);
            }
            let now = match p.how {
                ploceus_eval::printing::How::Modelled => None,
                ploceus_eval::printing::How::Auto => Some("auto"),
                ploceus_eval::printing::How::Written if p.side == "+z" => Some("flipped"),
                ploceus_eval::printing::How::Written => Some(p.side.as_str()).filter(|s| *s != "-z"),
            };
            let shown = SIDES.iter().find(|s| s.1 == now).map_or("As modelled", |s| s.0);
            if here {
                setting(ui, t, "Side on the bed", |ui| {
                    combo(ui, t, "print-side", shown, 150., |ui| {
                        for (name, side) in SIDES {
                            if menu_item(ui, t, name, side == now)
                                && let Some((r, new)) = source::part_word(frame.text, &p.part, "print", side)
                            {
                                actions.replace(frame.text, r, new, &mut sim.slip);
                            }
                        }
                    });
                });
            } else {
                fact_row(ui, t, "Side on the bed", shown);
            }
            if now == Some("auto") {
                fact_row(ui, t, "Picked", answers::side_words(&p.side));
            }
        }
        let infill = sim.print.infill.unwrap_or((b.machine.infill * 100.) as f32);
        setting(ui, t, &format!("Infill, {}%", trim(infill as f64)), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(150., 24.), Sense::hover());
            let mut v = infill;
            let resp = viewport::track(ui, t, r.shrink2(vec2(7., 0.)), "infill", &mut v, 0., 100., &mut false);
            if resp.dragged() || resp.clicked() {
                sim.print.infill = Some((v / 5.).round() * 5.);
            }
            if (resp.drag_stopped() || resp.clicked())
                && let Some(v) = sim.print.infill
            {
                let (r, new) = source::printer_value(frame.text, "infill", &trim(v as f64));
                actions.replace(frame.text, r, new, &mut sim.slip);
            }
        });
        let walls = b.machine.walls;
        setting(ui, t, "Walls", |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(150., 34.), Sense::hover());
            ui.painter().rect(r, 9., t.surface, Stroke::new(1., t.line2), egui::StrokeKind::Inside);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, trim(walls), sans(13., 560), t.text);
            for (icon, x, to) in [(icons::MINUS, r.left() + 17., walls - 1.), (icons::PLUS, r.right() - 17., walls + 1.)] {
                let ok = (1. ..=20.).contains(&to) && !frame.building;
                if widgets::IconBtn::new(icon).size(26.).icon_size(14.).enabled(ok).show(ui, pos2(x, r.center().y), ("walls", to > walls)).clicked() && ok {
                    let (r, new) = source::printer_value(frame.text, "walls", &trim(to));
                    actions.replace(frame.text, r, new, &mut sim.slip);
                }
            }
        });
        let [x, y, z] = b.machine.bed;
        let bed = if z.is_finite() { format!("{} × {} × {} mm", trim(x), trim(y), trim(z)) } else { format!("{} × {} mm", trim(x), trim(y)) };
        if let Some(new) = field_row(ui, t, sim, "Printer bed", &bed, &bed, Slot::Bed, None) {
            match bed_size(&new) {
                Some(d) => actions.bed = Some(d),
                None => sim.slip = Some("A bed is three sizes in mm, like 256 × 256 × 256.".into()),
            }
        }
        let y = ui.cursor().top();
        widgets::hline(ui.painter(), ui.cursor().left(), ui.cursor().left() + ui.available_width(), y, t.line);
    });
    if let Some(slip) = &sim.slip {
        amber(ui, t, slip);
    }
    let printed: Vec<_> = b.prints.iter().filter_map(|p| p.estimate.as_ref()).collect();
    if !printed.is_empty() {
        let (g, m) = printed.iter().fold((0., 0.), |(g, m), e| (g + e.printed, m + e.length));
        note(ui, t, &format!("Prints at about {} g, with {} m of filament.", answers::figures(g), answers::figures(m)));
    }
    note(ui, t, "Supports, export and strength all use the same side on the bed.");
    amber(ui, t, "Infill and walls change weight and filament only. Strength still assumes solid plastic.");
}

fn bed_size(s: &str) -> Option<[f32; 3]> {
    let v: Vec<f32> = s.split(['×', 'x', ',', '*']).map(|p| p.trim().trim_end_matches("mm").trim().parse().ok()).collect::<Option<_>>()?;
    let v: [f32; 3] = v.try_into().ok()?;
    v.iter().all(|x| (20. ..=2000.).contains(x)).then_some(v)
}

// ---------------------------------------------------------------- rows and fields

/// A label on the left and a control on the right.
fn setting(ui: &mut Ui, t: &Theme, label: &str, add: impl FnOnce(&mut Ui)) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::hover());
    widgets::hline(ui.painter(), r.left(), r.right(), r.top(), t.line);
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, sans(13., 400), t.text);
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("setting", label.split(',').next())).layout(egui::Layout::right_to_left(egui::Align::Center)));
    add(&mut c);
}

fn fact_row(ui: &mut Ui, t: &Theme, label: &str, value: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
    let p = ui.painter();
    widgets::hline(p, r.left(), r.right(), r.top(), t.line);
    let l = p.text(r.left_center(), Align2::LEFT_CENTER, label, sans(13., 400), t.text);
    widgets::put(p, r.right_center(), Align2::RIGHT_CENTER, widgets::galley_elide(ui, value, sans(13., 560), t.text, r.right() - l.right() - 12.));
}

fn figure(ui: &mut Ui, t: &Theme, label: &str, value: &str) {
    let v = widgets::galley(ui, value, sans(12.5, 560), t.text);
    let l = widgets::galley_lh(ui, label, sans(12.5, 400), t.text2, ui.available_width() - v.size().x - 12., 17., 2);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), l.size().y.max(18.)), Sense::hover());
    widgets::put(ui.painter(), r.left_top(), Align2::LEFT_TOP, l);
    widgets::put(ui.painter(), r.right_top(), Align2::RIGHT_TOP, v);
}

fn amber(ui: &mut Ui, t: &Theme, text: &str) {
    box_frame(ui, t.warn_bg, |ui| {
        ui.add(egui::Label::new(RichText::new(text).font(sans(12.5, 500)).color(ink(t, t.warn))).wrap());
    });
}

/// A value that reads plainly until it is clicked, then takes what the design's source says.
/// With `faces`, a click on the model fills it in. Returns the new text once it is entered.
#[allow(clippy::too_many_arguments)]
fn field_row(ui: &mut Ui, t: &Theme, sim: &mut Sim, label: &str, shown: &str, raw: &str, slot: Slot, faces: Option<&Build>) -> Option<String> {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
    widgets::hline(ui.painter(), r.left(), r.right(), r.top(), t.line);
    let l = ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, sans(13., 400), t.text);
    let w = 178f32.min(r.right() - l.right() - 12.);
    input(ui, t, sim, Rect::from_center_size(pos2(r.right() - w / 2., r.center().y), vec2(w, 34.)), shown, raw, slot, faces)
}

#[allow(clippy::too_many_arguments)]
fn input(ui: &mut Ui, t: &Theme, sim: &mut Sim, r: Rect, shown: &str, raw: &str, slot: Slot, faces: Option<&Build>) -> Option<String> {
    let id = ui.scope_id().with(("slot", slot));
    let open = sim.edit.as_ref().is_some_and(|e| e.0 == slot);
    let hover = ui.interact(r, id.with("open"), if open { Sense::hover() } else { Sense::click() });
    let border = if open { t.text } else if hover.hovered() { t.muted } else { t.line2 };
    ui.painter().rect(r, 9., t.surface, Stroke::new(1., border), egui::StrokeKind::Inside);
    if !open {
        let g = widgets::galley_elide(ui, shown, sans(13., 560), t.text, r.width() - 22.);
        widgets::put(ui.painter(), r.right_center() - vec2(11., 0.), Align2::RIGHT_CENTER, g);
        hover.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, shown));
        if hover.on_hover_cursor(CursorIcon::Text).clicked() {
            sim.edit = Some((slot, raw.into()));
            sim.pick = faces.is_some().then_some(slot);
            sim.slip = None;
            sim.selected = None;
            ui.ctx().memory_mut(|m| m.request_focus(id));
            ui.ctx().request_repaint();
        }
        return None;
    }
    let (_, text) = sim.edit.as_mut()?;
    let font = if faces.is_some() { mono(12., 500) } else { sans(13., 560) };
    let edit = egui::TextEdit::singleline(text).id(id).frame(egui::Frame::NONE).font(font).text_color(t.text).align(Align2::RIGHT_CENTER).margin(egui::Margin::ZERO);
    let inner = r.shrink2(vec2(11., 8.));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(id));
    c.set_clip_rect(inner.intersect(ui.clip_rect()));
    let resp = c.put(inner, edit);
    let picked = std::mem::take(&mut sim.picked);
    if !(resp.lost_focus() || picked) {
        return None;
    }
    let (_, new) = sim.edit.take()?;
    sim.pick = None;
    let new = new.trim().to_string();
    if new.is_empty() || new == raw || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return None;
    }
    if let Some(b) = faces
        && !names_a_face(b, &new)
    {
        sim.slip = Some(format!("The model has no face called {new}. Click one on the model instead."));
        return None;
    }
    Some(new)
}

/// Whether `part.feature`, `part.feature.role` or a list of them is on the model.
fn names_a_face(b: &Build, path: &str) -> bool {
    path.split(',').map(|p| p.trim()).all(|path| {
        path.split_once('.').and_then(|(part, _)| b.part(part)).is_some_and(|p| {
            let on = |name: &str| name == path || name.strip_prefix(path).is_some_and(|r| r.starts_with(['.', '(']));
            (0..p.faces.len() as u32).any(|f| on(&p.face_name(f))) || p.faces.iter().flat_map(|f| &f.merged).any(|m| on(&format!("{}.{m}", p.name))) || p.features.iter().any(|f| format!("{}.{}.tip", p.name, f.name) == path)
        })
    })
}

fn popup_frame(t: &Theme) -> egui::Frame {
    egui::Frame::NONE.fill(t.surface).stroke(Stroke::new(1., t.line2)).inner_margin(6).corner_radius(13.).shadow(t.shadow()[0])
}

/// A button that opens a menu of choices, showing the one in use.
fn combo(ui: &mut Ui, t: &Theme, salt: &str, shown: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, shown));
    let popup = egui::Popup::menu(&resp).width(width).gap(4.).frame(popup_frame(t));
    let p = ui.painter();
    p.rect(r, 9., t.surface, Stroke::new(1., if popup.is_open() { t.text } else if resp.hovered() { t.muted } else { t.line2 }), egui::StrokeKind::Inside);
    widgets::put(p, r.left_center() + vec2(11., 0.), Align2::LEFT_CENTER, widgets::galley_elide(ui, shown, sans(13., 560), t.text, r.width() - 38.));
    icons::paint(p, icons::CHEVRON_DOWN, r.right_center() - vec2(15., 0.), 14., t.text2);
    popup.show(|ui| {
        ui.set_width((width - 12.).max(150.));
        egui::ScrollArea::vertical().max_height(300.).show(ui, add);
    });
}

fn menu_item(ui: &mut Ui, t: &Theme, name: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 8., t.bg2);
    }
    widgets::put(p, r.left_center() + vec2(9., 0.), Align2::LEFT_CENTER, widgets::galley_elide(ui, name, sans(13., if on { 650 } else { 500 }), t.text, r.width() - 34.));
    if on {
        icons::paint(p, icons::CHECK, r.right_center() - vec2(13., 0.), 13., t.text);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on
}

// ---------------------------------------------------------------- adding tests

/// "Add a load": how much, on what, held by what, and the margin wanted, written as the
/// design's own `load`, `fixed` and `check safety_factor` lines.
fn loading(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, actions: &mut Actions) {
    let b = frame.build;
    if !frame.valid || b.prints.is_empty() {
        return;
    }
    if !sim.loading.open {
        let word = if frame.choices.is_empty() { "Add a load" } else { "Add another load" };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        if widgets::Pill::new(word).icon(icons::PLUS).show_at(ui, r.left_center(), Align2::LEFT_CENTER).clicked() {
            sim.loading = Loading { open: true, ..Default::default() };
            // The face already picked in the view is where it pushes.
            if let Some((i, face)) = sim.probe
                && let Some(p) = b.parts.get(i).filter(|p| !p.reference)
            {
                sim.loading.on = p.face_name(face);
            }
        }
        return;
    }
    box_frame(ui, t.bg1, |ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        ui.label(RichText::new("New load").font(sans(13., 650)).color(t.text));
        let row = |ui: &mut Ui, sim: &mut Sim, label: &str, value: &str, slot: Slot, faces: Option<&Build>| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
            let l = ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, sans(12.5, 400), t.text);
            let w = 168f32.min(r.right() - l.right() - 10.);
            let part = value.split('.').next().unwrap_or_default();
            let shown = if value.is_empty() {
                "Click to pick a face".into()
            } else if faces.is_some() {
                answers::place(value, part)
            } else {
                value.to_string()
            };
            input(ui, t, sim, Rect::from_center_size(pos2(r.right() - w / 2., r.center().y), vec2(w, 32.)), &shown, value, slot, faces)
        };
        let l = sim.loading.clone();
        if let Some(v) = row(ui, sim, "Load", &l.load, Slot::NewLoad, None) {
            sim.loading.load = v;
        }
        if let Some(v) = row(ui, sim, "Pushes on", &l.on, Slot::NewPlace, Some(b)) {
            sim.loading.on = v;
        }
        let part = l.on.split('.').next().unwrap_or_default();
        let held = frame.build.analysis.as_ref().is_some_and(|m| m.loads.iter().any(|c| c.name == "main" && c.supports.iter().any(|s| s.part == part)));
        if !held && let Some(v) = row(ui, sim, "Held by", &l.held, Slot::NewHeld, Some(b)) {
            sim.loading.held = v;
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "Pushes", sans(12.5, 400), t.text);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("new-way").layout(egui::Layout::right_to_left(egui::Align::Center)));
        combo(&mut c, t, "new-way-menu", WAYS[l.way].0, 168f32.min(r.width() - 60.), |ui| {
            for (k, (name, _)) in WAYS.iter().enumerate() {
                if menu_item(ui, t, name, k == l.way) {
                    sim.loading.way = k;
                }
            }
        });
        if let Some(v) = row(ui, sim, "Margin at least", &l.margin, Slot::NewMargin, None) {
            sim.loading.margin = v.trim_end_matches(['x', '×']).to_string();
        }
        if sim.pick.is_some() {
            note(ui, t, "Click a face on the model.");
        }
        let line = new_load(&sim.loading, held, b);
        if let Err(e) = &line
            && !sim.loading.on.is_empty()
        {
            note(ui, t, e);
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
        let add = widgets::Pill::new("Add to the design").primary().enabled(line.is_ok());
        let x = r.left() + add.width(ui) + 8.;
        if add.show_at(ui, r.left_center(), Align2::LEFT_CENTER).clicked()
            && let Ok(line) = line
        {
            actions.write = Some(line);
            sim.loading = Default::default();
        }
        if widgets::Pill::new("Cancel").ghost().show_at(ui, pos2(x, r.center().y), Align2::LEFT_CENTER).clicked() {
            sim.loading = Default::default();
            sim.edit = None;
            sim.pick = None;
        }
    });
}

fn push_test(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, actions: &mut Actions) {
    let opening = !sim.form.open;
    form(ui, t, &mut sim.form, b, &mut actions.write);
    if opening
        && sim.form.open
        && let Some((i, face)) = sim.probe
        && let Some(p) = b.parts.get(i)
        && !p.reference
        && let Some(f) = p.faces.get(face as usize)
        && !f.feature.is_empty()
    {
        sim.form.part = p.name.into();
        sim.form.at = format!("{}.{}", p.name, f.feature);
    }
}

// ---------------------------------------------------------------- shared pieces

fn option(ui: &mut Ui, t: &Theme, title: &str, sub: &str, on: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 64.), Sense::click());
    let p = ui.painter();
    if on || response.hovered() {
        p.rect(r, 13., if on { t.accent_bg } else { t.bg1 }, Stroke::new(1., if on { t.line2 } else { t.bg1 }), egui::StrokeKind::Inside);
    }
    let left = r.left_center() + vec2(14., 0.);
    widgets::put(p, left - vec2(0., 11.), Align2::LEFT_CENTER, widgets::galley_elide(ui, title, sans(15., 650), t.text, r.width() - 58.));
    icons::paint(p, icons::ACTIVITY, left + vec2(7., 11.), 14., t.text2);
    widgets::put(p, left + vec2(20., 11.), Align2::LEFT_CENTER, widgets::galley_elide(ui, sub, sans(12.5, 500), t.text2, r.width() - 78.));
    let center = r.right_center() - vec2(22., 0.);
    p.circle_stroke(center, 7.5, Stroke::new(1.5, if on { t.accent } else { t.line2 }));
    if on {
        p.circle_filled(center, 4.5, t.accent);
    }
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// "Compare runs": every saved solve of this design, to open one in the view.
fn picker(ui: &mut Ui, r: Rect, t: &Theme, sim: &mut Sim, frame: &Frame<'_>) {
    let response = ui.interact(r, ui.scope_id().with("runs"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let popup = egui::Popup::from_toggle_button_response(&response)
        .align(egui::RectAlign::BOTTOM_END)
        .gap(8.)
        .frame(egui::Frame::NONE.fill(t.surface).stroke(Stroke::new(1., t.line2)).corner_radius(16.).inner_margin(8).shadow(t.shadow_lg()[0]));
    let open = popup.is_open();
    let p = ui.painter();
    p.rect(r, 17., if open || response.hovered() { t.bg2 } else { t.surface }, Stroke::new(1., t.line2), egui::StrokeKind::Inside);
    p.text(r.left_center() + vec2(15., 0.), Align2::LEFT_CENTER, "Compare runs", sans(13., 560), t.text);
    icons::paint(p, if open { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN }, r.right_center() - vec2(17., 0.), 15., t.text);
    let screen = ui.ctx().content_rect();
    let mut chosen = None;
    popup.width((screen.width() * 0.9).min(380.)).show(|ui| {
        ui.set_width((screen.width() * 0.9).min(380.) - 18.);
        ui.spacing_mut().item_spacing.y = 4.;
        egui::ScrollArea::vertical().max_height((screen.height() * 0.64).min(550.)).show(ui, |ui| {
            if sim.archive.entries.is_empty() {
                ui.add_space(6.);
                note(ui, t, if sim.study.busy() { "Solving the first run…" } else { "Finished 3D solves will appear here." });
            }
            let mut groups = Vec::new();
            for run in &sim.archive.entries {
                if !groups.contains(&&run.part) {
                    groups.push(&run.part);
                }
            }
            for part in groups {
                let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
                widgets::hline(ui.painter(), head.left(), head.right(), head.top(), t.line);
                icons::paint(ui.painter(), icons::BOX, head.left_center() + vec2(22., 0.), 18., t.text2);
                widgets::put(
                    ui.painter(),
                    head.left_center() + vec2(42., 0.),
                    Align2::LEFT_CENTER,
                    widgets::galley_elide(ui, &runs::pretty(part), sans(16., 700), t.text, head.width() - 54.),
                );
                for (i, run) in sim.archive.entries.iter().enumerate().filter(|(_, r)| &r.part == part) {
                    let age = match i {
                        0 => "Latest".into(),
                        1 => "Previous".into(),
                        _ => format!("{i} runs ago"),
                    };
                    let state = if run.revision != sim.archive.revision { "Earlier revision" } else { "This design" };
                    let on = sim.study.current.as_ref().is_some_and(|r| r.id == run.id);
                    if option(ui, t, &run.title(), &format!("{state}  ·  {age}  ·  {} MPa", number(run.peaks[0])), on) {
                        chosen = Some(run.clone());
                    }
                }
            }
        });
    });
    if let Some(run) = chosen {
        sim.open_run(run, frame, ui.ctx());
    }
}
fn fields(ui: &mut Ui, t: &Theme, sim: &mut Sim) {
    let Some(f) = &sim.study.result else { return };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 102.), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 19., t.bg1);
    let y = widgets::tween(ui.ctx(), ui.scope_id().with("result-indicator"), sim.metric as f32, 0.27, widgets::ease);
    if sim.selected.is_none() {
        let thumb = Rect::from_min_size(r.min + vec2(5., 5. + 46. * y), vec2(r.width() - 10., 46.));
        widgets::shadows(p, thumb, widgets::cr(15.), &t.shadow_sm());
        p.rect(thumb, 15., t.surface, Stroke::new(1., t.line), egui::StrokeKind::Inside);
    }
    for (k, (name, unit)) in field::METRICS.iter().enumerate() {
        let row = Rect::from_min_size(r.min + vec2(5., 5. + 46. * k as f32), vec2(r.width() - 10., 46.));
        let resp = ui.interact(row, ui.scope_id().with(("field", k)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let active = sim.metric == k && sim.selected.is_none();
        let dot = row.left_center() + vec2(17.5, 0.);
        p.circle_stroke(
            dot,
            if active { 4.5 } else { 5.75 },
            Stroke::new(
                if active { 4. } else { 1.5 },
                if active {
                    t.text
                } else if resp.hovered() {
                    t.muted
                } else {
                    t.line2
                },
            ),
        );
        let unit_rect = p.text(row.right_center() - vec2(11., 0.), Align2::RIGHT_CENTER, unit, sans(11., 500), t.text2);
        let val = p.text(unit_rect.left_center() - vec2(4., 0.), Align2::RIGHT_CENTER, number(f.range[k].1), sans(14., 650), t.text);
        let label = widgets::galley_elide(
            ui,
            name,
            sans(12.5, if active { 650 } else { 500 }),
            if active || resp.hovered() { t.text } else { t.text2 },
            val.left() - dot.x - 20.,
        );
        widgets::put(p, dot + vec2(15.5, 0.), Align2::LEFT_CENTER, label);
        if resp.clicked() {
            sim.metric = k;
            sim.selected = None;
            sim.sample = None;
        }
    }
}

fn box_frame(ui: &mut Ui, fill: Color32, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE.fill(fill).inner_margin(egui::Margin::symmetric(10, 8)).corner_radius(widgets::cr(10.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

fn note(ui: &mut Ui, t: &Theme, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).font(sans(12., 400)).color(t.text2)).wrap());
}
fn link(ui: &mut Ui, t: &Theme, text: &str) -> bool {
    ui.add(egui::Label::new(RichText::new(text).font(sans(12.5, 600)).color(t.accent)).sense(Sense::click()))
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
}
fn details(ui: &mut Ui, t: &Theme, title: &str, add: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id(("study-details", title));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let icon = match title {
        "3D solve" => icons::SLIDERS_HORIZONTAL,
        "Forces & reactions" => icons::ACTIVITY,
        "Compared with the last run" | "Compare builds" => icons::GIT_COMPARE,
        "Assumptions" => icons::INFO,
        _ => icons::TRIANGLE_ALERT,
    };
    egui::Frame::NONE
        .fill(t.surface)
        .stroke(Stroke::new(1., t.line))
        .corner_radius(16.)
        .shadow(t.shadow_sm()[0])
        .inner_margin(egui::Margin::symmetric(13, 0))
        .show(ui, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
            let resp = ui.interact(r.expand2(vec2(12., 0.)), id.with("toggle"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                state.toggle(ui);
            }
            let p = ui.painter();
            icons::paint(p, icon, r.left_center() + vec2(8., 0.), 15., t.text2);
            p.text(r.left_center() + vec2(25., 0.), Align2::LEFT_CENTER, title, sans(13., 600), t.text);
            icons::paint(
                p,
                if state.is_open() { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN },
                r.right_center() - vec2(8., 0.),
                15.,
                if resp.hovered() { t.text } else { t.text2 },
            );
            state.show_body_unindented(ui, |ui| {
                ui.set_width(ui.available_width());
                add(ui);
                ui.add_space(5.);
            });
        });
}
/// A check as a sentence, wrapping, with its mark.
fn check_row(ui: &mut Ui, t: &Theme, text: &str, pass: Option<bool>, selected: bool) -> bool {
    let g = widgets::galley_lh(ui, text, sans(12.5, if selected { 650 } else { 500 }), t.text, ui.available_width() - 44., 17., 3);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 16.), Sense::click());
    let p = ui.painter();
    if selected || resp.hovered() {
        p.rect_filled(r.expand2(vec2(5., 0.)), 9., t.bg1);
    }
    let (icon, color) = match pass {
        Some(true) => (icons::CIRCLE_CHECK, t.ok),
        Some(false) => (icons::CIRCLE_ALERT, t.bad),
        None => (icons::INFO, t.muted),
    };
    icons::paint(p, icon, r.left_center() + vec2(7., 0.), 14., color);
    widgets::put(p, r.left_center() + vec2(23., 0.), Align2::LEFT_CENTER, g);
    icons::paint(p, if selected { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN }, r.right_center() - vec2(8., 0.), 14., t.muted);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
/// "Add a push test" (does it come loose, not does it break): part, load, where and which way it pushes, and the limit, written
/// as a `check moves(…)` line.
fn form(ui: &mut Ui, t: &Theme, f: &mut Form, b: &Build, write: &mut Option<String>) {
    let parts: Vec<&str> = b.parts.iter().filter(|p| !p.reference).map(|p| p.name).collect();
    if parts.is_empty() {
        return;
    }
    if !f.open {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        if widgets::Pill::new("Add a push test").icon(icons::PLUS).show_in(ui, r).clicked() {
            f.open = true;
            if !parts.contains(&f.part.as_str()) {
                f.part = parts[0].to_string();
            }
        }
        return;
    }
    box_frame(ui, mix(t.surface, 0.5, t.bg2), |ui| {
        ui.label(RichText::new("New push test").font(sans(12.5, 650)).color(t.text));
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("part").font(sans(12.0, 500)).color(t.muted));
            for p in &parts {
                if ui.selectable_label(f.part == *p, RichText::new(*p).font(mono(11.5, 600))).clicked() && f.part != *p {
                    f.part = p.to_string();
                    f.at.clear();
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("load").font(sans(12.0, 500)).color(t.muted));
            ui.add(egui::TextEdit::singleline(&mut f.load).desired_width(80.0).font(mono(12.0, 500)).hint_text("2 kg or 20 N"));
            ui.label(RichText::new("moves at most").font(sans(12.0, 500)).color(t.muted));
            ui.add(egui::TextEdit::singleline(&mut f.limit).desired_width(40.0).font(mono(12.0, 500)));
            ui.label(RichText::new("mm").font(sans(12.0, 500)).color(t.muted));
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("at").font(sans(12.0, 500)).color(t.muted));
            ui.add(egui::TextEdit::singleline(&mut f.at).desired_width(150.0).font(mono(12.0, 500)).hint_text("part.feature"));
            let pick = if f.picking { "click a face…" } else { "pick in view" };
            if ui.selectable_label(f.picking, RichText::new(pick).font(sans(12.0, 500))).clicked() {
                f.picking = !f.picking;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("toward").font(sans(12.0, 500)).color(t.muted));
            for (k, w) in TOWARD.iter().enumerate().take(6) {
                if ui.selectable_label(f.toward == k, RichText::new(*w).font(mono(11.5, 500))).clicked() {
                    f.toward = k;
                }
            }
        });
        let line = load_line(f);
        match &line {
            Ok(l) => ui.label(RichText::new(l).font(mono(11.5, 500)).color(t.text2)),
            Err(e) => ui.label(RichText::new(e).font(sans(12.0, 500)).color(t.warn)),
        };
        ui.horizontal(|ui| {
            if ui.add_enabled(line.is_ok(), egui::Button::new(RichText::new("Add to the design").font(sans(12.5, 650)))).clicked() {
                *write = line.ok();
                f.open = false;
                f.picking = false;
            }
            if ui.button(RichText::new("Cancel").font(sans(12.5, 500))).clicked() {
                f.open = false;
                f.picking = false;
            }
        });
    });
}
