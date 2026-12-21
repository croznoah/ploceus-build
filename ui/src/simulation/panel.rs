//! Resizable study panel. Queue edits until the borrowed build has been drawn.
use super::*;

pub(super) fn show(ui: &mut Ui, aside: Rect, sim: &mut Sim, t: &Theme, frame: &Frame<'_>, log: &[crate::real::BuildLog], actions: &mut Actions) {
    let project = frame.project;
    let b = frame.build;
    let choices = frame.choices;

    let (valid, building) = (frame.valid, frame.building);
    let title = b.design.as_ref().map(|d| d.0.as_str()).unwrap_or(&project.title);
    let mut panel = widgets::child(ui, aside, ("simulation-panel", project.id));
    let ui = &mut panel;
    ui.painter().rect_filled(aside, 0., t.bg);
    let inner = aside.shrink2(vec2(16., 16.));
    let top = header(ui, inner, sim, t, frame, title);
    widgets::hline(ui.painter(), aside.left(), aside.right(), top, t.line);
    widgets::hline(ui.painter(), aside.left(), aside.right(), inner.bottom() - 54., t.line);
    let body = Rect::from_min_max(pos2(inner.left() - 5., top + 1.), pos2(inner.right() + 5., inner.bottom() - 55.));
    let mut content = widgets::child(ui, body, "body");
    content.spacing_mut().item_spacing = vec2(8., 10.);
    egui::ScrollArea::vertical().id_salt(("sim-scroll", sim.mode)).auto_shrink([false, false]).show(&mut content, |ui| {
        ui.set_width(ui.available_width());
        ui.add_space(16.);
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(5, 0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if sim.historical() {
                box_frame(ui, t.warn_bg, |ui| note(ui, t, "Earlier revision. This run shows its saved geometry and results."));
                surface(ui, t, sim, frame, actions);
                return;
            }
            if building {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
            if !valid {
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
            if sim.mode == 0 {
                setup(ui, t, frame, sim, title, actions);
            } else {
                verdict(ui, t, b);
                if !choices.is_empty() && valid {
                    surface(ui, t, sim, frame, actions);
                }
                checks(ui, t, frame, sim, actions);
                if log.len() > 1 {
                    details(ui, t, "Compare builds", |ui| {
                        for l in log.iter().rev().take(6) {
                            note(ui, t, &format!("#{}  {}  ·  {}", l.n, l.change, l.checks.map(|(p, n)| format!("{p}/{n} passed")).unwrap_or_default()));
                        }
                    });
                }
            }
            let warnings: Vec<_> = b.diags.iter().filter(|d| !d.error && (physics(d) || d.code.starts_with("W064"))).collect();
            if !warnings.is_empty() {
                details(ui, t, &format!("Warnings ({})", warnings.len()), |ui| {
                    for d in warnings {
                        note(ui, t, &d.message);
                        if let Some(f) = &d.fix {
                            note(ui, t, f);
                        }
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
        });
        ui.add_space(12.);
    });
    let footer = Rect::from_min_size(pos2(inner.left() + 4., inner.bottom() - 38.), vec2(inner.width() - 8., 36.));
    let results = sim.mode == 1;
    let waiting = results && (sim.study.busy() || building);
    let action = ui.interact(footer, ui.scope_id().with("action"), if waiting { Sense::hover() } else { Sense::click() }).on_hover_cursor(if waiting {
        CursorIcon::Wait
    } else {
        CursorIcon::PointingHand
    });
    ui.painter().rect_filled(
        footer,
        18.,
        if waiting {
            t.muted
        } else if action.hovered() {
            t.text2
        } else {
            t.text
        },
    );
    let word = if results { "Export report" } else { "Review in chat" };
    icons::paint(ui.painter(), if results { icons::DOWNLOAD } else { icons::ARROW_UP_RIGHT }, footer.center() - vec2(51., 0.), 15., t.surface);
    ui.painter().text(footer.center() + vec2(10., 0.), Align2::CENTER_CENTER, word, sans(13., 600), t.surface);
    if action.clicked() {
        if results {
            actions.export = true;
        } else {
            actions.ask = Some(format!("Review the simulation setup for {title}. Suggest loads, supports and checks, and explain the assumptions."));
        }
    }
}

fn setup(ui: &mut Ui, t: &Theme, frame: &Frame<'_>, sim: &mut Sim, title: &str, actions: &mut Actions) {
    let b = frame.build;
    card(ui, t, "Loads & supports", |ui| {
        let Some(c) = frame.case else {
            note(ui, t, "Select a face to start a load test or ask for a structural study in chat.");
            return;
        };
        let target = |name: &str, index: Option<&usize>| index.and_then(|f| b.parts.iter().position(|p| p.name == name).map(|i| (i, *f as u32)));
        for support in &c.supports {
            let face = target(&support.part, support.faces.face_of.first());
            condition(ui, t, "Fixed", &support.what, "", face, sim);
        }
        for load in &c.loads {
            use ploceus_eval::loads::LoadKind;
            let (kind, unit) = match load.kind {
                LoadKind::Force => ("Force", "N"),
                LoadKind::Pressure => ("Pressure", "MPa"),
                LoadKind::Torque => ("Torque", "N·mm"),
            };
            let face = target(&load.part, load.faces.as_ref().and_then(|f| f.face_of.first()));
            let direction = load.text.split_once("toward ").map(|(_, d)| format!("{}  ", d.trim())).unwrap_or_default();
            condition(ui, t, kind, &load.what, &format!("{direction}{} {unit}", trim(load.magnitude)), face, sim);
        }
        if let Some(g) = &c.gravity {
            condition(ui, t, "Gravity", "Whole model", &format!("{} g", trim(g.accel.length() / ploceus_lang::units::G_MM)), None, sim);
        }
    });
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
    if frame.case.is_none() && !sim.form.open {
        section(ui, t, "Suggested simulations");
        for (name, prompt) in [
            ("Strength under load", "Identify the likely supports and loads, then propose a stress and displacement study"),
            ("Stability", "Check whether this design can tip, slide or come loose"),
            ("Heat & airflow", "Review heat sources and cooling assumptions and suggest thermal checks"),
        ] {
            if link(ui, t, name) {
                actions.ask = Some(format!("{prompt} for {title}. Ask for any missing operating conditions first."));
            }
        }
    }
    card(ui, t, "Material", |ui| {
        for part in b.parts.iter().filter(|p| !p.reference) {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
            icons::paint(ui.painter(), icons::BOX, r.left_center() + vec2(8., 0.), 16., t.text2);
            let mat = ui.painter().text(
                r.left_center() + vec2(24., 0.),
                Align2::LEFT_CENTER,
                part.material.as_deref().unwrap_or("Printer default"),
                sans(13., 600),
                t.text,
            );
            widgets::put(
                ui.painter(),
                r.right_center(),
                Align2::RIGHT_CENTER,
                widgets::galley_elide(ui, part.name, sans(12., 500), t.text2, (r.right() - mat.right() - 8.).max(0.)),
            );
        }
        note(ui, t, &b.printer);
    });
    card(ui, t, "Mesh", |ui| {
        note(ui, t, &format!("{} surface triangles", b.parts.iter().map(|p| p.tris.len()).sum::<usize>()));
        if let Some(f) = &sim.study.result {
            note(ui, t, &f.stats);
        }
    });
    if let Some((_, Some(description))) = &b.design {
        card(ui, t, "Description", |ui| note(ui, t, description));
    }
}

fn card(ui: &mut Ui, t: &Theme, title: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE.fill(t.surface).stroke(Stroke::new(1., t.line)).corner_radius(16.).shadow(t.shadow_sm()[0]).inner_margin(13).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 7.;
        ui.label(RichText::new(title).font(sans(13., 650)).color(t.text));
        add(ui);
    });
}

fn header(ui: &mut Ui, inner: Rect, sim: &mut Sim, t: &Theme, frame: &Frame<'_>, title: &str) -> f32 {
    let project = frame.project;
    let p = ui.painter().clone();
    let art = Rect::from_min_size(inner.min, vec2(46., 46.));
    if let Some((tex, size)) = crate::drive_thumbs::get(project).filter(|_| !sim.historical()) {
        let r = Rect::from_center_size(art.center(), size * (46. / size.x.max(size.y)));
        p.image(tex, r, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
    } else {
        icons::paint(&p, icons::BOX, art.center(), 24., t.text2);
    }
    let runs = Rect::from_center_size(inner.right_top() + vec2(-39., 23.), vec2(78., 34.));
    let part = sim.study.current.as_ref().map(|r| r.part.as_str()).or_else(|| frame.choices.get(sim.choice).map(|c| c.1)).unwrap_or(title);
    let label = runs::pretty(part);
    let x = art.right() + 10.;
    let width = runs.left() - x - 8.;
    widgets::put(&p, pos2(x, art.center().y - 10.), Align2::LEFT_CENTER, widgets::galley_elide(ui, &label, sans(18., 650), t.text, width));
    let subtitle = if frame.building {
        "Building…"
    } else if sim.historical() || !frame.choices.is_empty() {
        "Static structural"
    } else {
        "Design checks"
    };
    widgets::put(&p, pos2(x, art.center().y + 12.), Align2::LEFT_CENTER, widgets::galley_elide(ui, subtitle, sans(12., 500), t.text2, width));
    let run_title = if sim.mode == 0 {
        frame.case.map(|c| format!("{} · Setup", runs::pretty(&c.name))).unwrap_or_else(|| "Current setup".into())
    } else if let Some(r) = &sim.study.current {
        r.title()
    } else if let Some(c) = frame.case {
        format!("{} · Standard FEA", runs::pretty(&c.name))
    } else {
        "Current build".into()
    };
    let cases = frame.build.analysis.as_ref().map(|m| m.loads.as_slice()).unwrap_or_default();
    let choices = frame.choices;
    let can_pick = !sim.historical() && (choices.len() > 1 || (choices.is_empty() && cases.len() > 1));
    let g = widgets::galley_lh(ui, &run_title, sans(15., 600), t.text, inner.width() - if can_pick { 24. } else { 0. }, 20., 2);
    let title_rect = widgets::put(&p, art.left_bottom() + vec2(0., 10.), Align2::LEFT_TOP, g);
    let bottom = title_rect.bottom() + 15.;
    if can_pick {
        let rect = Rect::from_min_max(title_rect.min - vec2(0., 5.), pos2(inner.right(), bottom - 10.));
        let pick = ui
            .interact(rect, ui.scope_id().with("load-case"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Select part and load case");
        let popup = egui::Popup::from_toggle_button_response(&pick)
            .width(inner.width())
            .gap(5.)
            .frame(egui::Frame::NONE.fill(t.surface).stroke(Stroke::new(1., t.line2)).inner_margin(7).corner_radius(16.).shadow(t.shadow()[0]));
        icons::paint(&p, if popup.is_open() { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN }, rect.right_center() - vec2(10., 0.), 16., t.text2);
        popup.show(|ui| {
            ui.set_width(inner.width() - 16.);
            egui::ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                let count = if choices.is_empty() { cases.len() } else { choices.len() };
                for j in 0..count {
                    let (i, name) = choices.get(j).copied().unwrap_or((j, title));
                    let selected = if choices.is_empty() { sim.case } else { sim.choice };
                    if option(ui, t, &runs::pretty(&cases[i].name), &runs::pretty(name), selected == j) && selected != j {
                        sim.case = i;
                        if !choices.is_empty() {
                            sim.choice = j;
                        }
                        sim.reset_field();
                        sim.probe = None;
                        ui.ctx().request_repaint();
                    }
                }
            });
        });
    }
    picker(ui, runs, t, sim, frame);
    bottom
}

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

fn picker(ui: &mut Ui, r: Rect, t: &Theme, sim: &mut Sim, frame: &Frame<'_>) {
    let response = ui.interact(r, ui.scope_id().with("runs"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let popup = egui::Popup::from_toggle_button_response(&response)
        .align(egui::RectAlign::BOTTOM_END)
        .gap(8.)
        .frame(egui::Frame::NONE.fill(t.surface).stroke(Stroke::new(1., t.line2)).corner_radius(16.).inner_margin(8).shadow(t.shadow_lg()[0]));
    let open = popup.is_open();
    let p = ui.painter();
    p.rect(r, 17., if open || response.hovered() { t.bg2 } else { t.bg1 }, Stroke::new(1., t.line), egui::StrokeKind::Inside);
    p.text(r.left_center() + vec2(13., 0.), Align2::LEFT_CENTER, "Runs", sans(13., 600), t.text);
    icons::paint(p, if open { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN }, r.right_center() - vec2(17., 0.), 15., t.text);
    let screen = ui.ctx().content_rect();
    let mut chosen = None;
    let mut setup = false;
    popup.width((screen.width() * 0.9).min(380.)).show(|ui| {
        ui.set_width((screen.width() * 0.9).min(380.) - 18.);
        ui.spacing_mut().item_spacing.y = 4.;
        egui::ScrollArea::vertical().max_height((screen.height() * 0.64).min(550.)).show(ui, |ui| {
            if option(ui, t, "Current setup", "Loads, supports and materials", sim.mode == 0) {
                setup = true;
            }
            if sim.archive.entries.is_empty() {
                ui.add_space(6.);
                note(ui, t, if sim.study.busy() { "Solving the first run…" } else { "Completed structural runs will appear here." });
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
                    let state = if run.revision != sim.archive.revision { "Earlier revision" } else { "Static structural" };
                    let on = sim.mode == 1 && sim.study.current.as_ref().is_some_and(|r| r.id == run.id);
                    if option(ui, t, &run.title(), &format!("{state}  ·  {age}  ·  {} MPa", number(run.peaks[0])), on) {
                        chosen = Some(run.clone());
                    }
                }
            }
        });
    });
    if setup {
        if sim.historical() {
            sim.reset_field();
            sim.view.fitted = false;
        }
        sim.mode = 0;
        sim.selected = None;
    } else if let Some(run) = chosen {
        sim.open_run(run, frame, ui.ctx());
    }
}
fn verdict(ui: &mut Ui, t: &Theme, b: &Build) {
    if b.checks.is_empty() {
        return;
    }
    let failed = b.checks.iter().filter(|c| c.pass == Some(false)).count();
    let passed = b.checks.iter().filter(|c| c.pass == Some(true)).count();
    let open = b.checks.len() - failed - passed;
    let (color, bg, word) = if failed > 0 {
        (t.bad, t.bad_bg, format!("{failed} check{} failed", if failed == 1 { "" } else { "s" }))
    } else if open > 0 {
        (t.warn, t.warn_bg, format!("{open} unmeasured"))
    } else {
        (t.ok, t.ok_bg, "All checks passed".into())
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 68.), Sense::hover());
    let p = ui.painter();
    p.rect(r, 16., bg, Stroke::new(1., t.line), egui::StrokeKind::Inside);
    let center = r.left_center() + vec2(34., 0.);
    p.circle_filled(center, 20., t.surface);
    icons::paint(p, if failed + open > 0 { icons::TRIANGLE_ALERT } else { icons::CIRCLE_CHECK }, center, 20., color);
    p.text(center + vec2(33., -10.), Align2::LEFT_CENTER, word, sans(14.5, 650), t.text);
    p.text(center + vec2(33., 11.), Align2::LEFT_CENTER, format!("{passed} of {} design checks passed", b.checks.len()), sans(11.5, 560), color);
}

fn fields(ui: &mut Ui, t: &Theme, sim: &mut Sim) {
    let Some(f) = &sim.study.result else { return };
    section(ui, t, "Results");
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

fn surface(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, actions: &mut Actions) {
    if sim.study.busy() {
        ui.horizontal(|ui| {
            ui.spinner();
            note(ui, t, "Solving displacement and stress…");
        });
    }
    if let Some(e) = &sim.study.error {
        box_frame(ui, t.warn_bg, |ui| note(ui, t, e));
    }
    fields(ui, t, sim);
    if let Some(f) = &sim.study.result {
        if let Some(n) = f.notes.first() {
            ui.horizontal_top(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18., 17.), Sense::hover());
                icons::paint(ui.painter(), icons::INFO, r.center(), 15., t.text2);
                note(ui, t, n);
            });
        }
        details(ui, t, "Solver checks", |ui| {
            ui.horizontal(|ui| {
                note(ui, t, "Deformation scale");
                ui.add(egui::DragValue::new(&mut sim.amplification).range(1.0..=100.).speed(0.1).suffix("×"));
            });
            note(ui, t, &f.stats);
            for n in f.notes.iter().skip(1) {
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
            details(ui, t, "Compare runs", |ui| {
                note(ui, t, &format!("{} → {}", other.title(), current.title()));
                if other.revision != current.revision {
                    note(ui, t, "These runs use different design revisions.");
                }
                for (j, (name, unit)) in field::METRICS.iter().enumerate() {
                    note(ui, t, &format!("{name}   {} → {} {unit}", number(other.peaks[j]), number(current.peaks[j])));
                }
                if link(ui, t, "View comparison run") {
                    actions.run = Some(other.clone());
                }
            });
        }
    }
    if !sim.historical()
        && !sim.study.busy()
        && !frame.building
        && let Some(&(i, part)) = frame.choices.get(sim.choice)
        && let Some(model) = &frame.build.analysis
    {
        let fine = !sim.study.result.as_ref().is_some_and(|f| f.fine);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        if widgets::Pill::new(if fine { "Run fine FEA" } else { "Run standard FEA" })
            .icon(icons::PLAY)
            .font(sans(12.5, 600))
            .show_in(ui, r)
            .on_hover_text(if fine { "Up to 20 seconds" } else { "Up to 2 seconds" })
            .clicked()
        {
            sim.study.start(model.clone(), part.into(), model.loads[i].name.clone(), fine, &sim.archive, ui.ctx().clone());
        }
    }
}
fn checks(ui: &mut Ui, t: &Theme, frame: &Frame<'_>, sim: &mut Sim, actions: &mut Actions) {
    let b = frame.build;
    let reads = frame.reads;
    let building = frame.building;
    let choices = frame.choices;
    if b.checks.is_empty() && choices.is_empty() {
        section(ui, t, "No results yet");
        note(ui, t, "Add a load test in Setup or define a check in Code.");
    }
    if b.checks.is_empty() {
        return;
    }
    card(ui, t, "Design checks", |ui| {
        ui.spacing_mut().item_spacing.y = 2.;
        for (i, c) in b.checks.iter().enumerate() {
            if i > 0 {
                widgets::hline(ui.painter(), ui.cursor().left(), ui.cursor().left() + ui.available_width(), ui.cursor().top() - 1., t.line);
            }
            let r = &reads[i];
            let mut name = c.text.split('(').next().unwrap_or_default().replace('_', " ");
            if let Some(first) = name.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            if let Some((_, tail)) = c.text.split_once("case:") {
                name.push_str(&format!(" · {}", tail.split([',', ')']).next().unwrap_or_default().trim()));
            } else if b.parts.len() > 1
                && let Some(part) = r.part
            {
                name.push_str(&format!(" · {part}"));
            }
            let status = match c.pass {
                Some(true) => "Pass",
                Some(false) => "Fail",
                None => "Unknown",
            };
            let value = r.value.as_deref().unwrap_or(status);
            let selected = sim.selected == Some(i);
            if check_row(ui, t, &name, value, c.pass, selected) {
                sim.selected = (!selected).then_some(i);
            }
            if selected {
                box_frame(ui, t.bg1, |ui| {
                    ui.label(RichText::new(&c.text).font(mono(11.5, 600)).color(t.text));
                    note(ui, t, &c.detail);
                    if is_structural(&c.text) && !building {
                        let (word, to) = if c.text.contains("fine: true") {
                            ("Use automatic tier in design", without_fine(&c.text))
                        } else {
                            ("Set fine FEA in design", with_fine(&c.text))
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
fn section(ui: &mut Ui, t: &Theme, title: &str) {
    ui.add_space(2.);
    ui.label(RichText::new(title).font(sans(13., 650)).color(t.text));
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
        "Solver checks" => icons::SLIDERS_HORIZONTAL,
        "Forces & reactions" => icons::ACTIVITY,
        "Compare runs" | "Compare builds" => icons::GIT_COMPARE,
        "Assumptions" => icons::INFO,
        "Design checks" => icons::LIST_CHECKS,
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
fn condition(ui: &mut Ui, t: &Theme, name: &str, what: &str, value: &str, face: Option<(usize, u32)>, sim: &mut Sim) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), if face.is_some() { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let selected = face.is_some() && sim.probe == face;
    p.rect(
        r,
        15.,
        if face.is_some() && resp.hovered() { t.bg2 } else { t.bg1 },
        if selected { Stroke::new(1.5, t.text) } else { Stroke::NONE },
        egui::StrokeKind::Inside,
    );
    let left = r.left_center() + vec2(14., -10.);
    p.circle_filled(left + vec2(4.5, 0.), 4.5, if name == "Fixed" { hex(0x1baf83) } else { hex(0xf38b38) });
    p.text(left + vec2(19., 0.), Align2::LEFT_CENTER, name, sans(13., 600), t.text);
    let val = p.text(r.right_center() - vec2(14., 0.), Align2::RIGHT_CENTER, value, sans(12., 500), t.text2);
    widgets::put(p, left + vec2(19., 20.), Align2::LEFT_CENTER, widgets::galley_elide(ui, what, sans(12., 400), t.text2, (val.left() - left.x - 23.).max(1.)));
    if face.is_some() && resp.on_hover_text(what).on_hover_cursor(CursorIcon::PointingHand).clicked() {
        sim.probe = if selected { None } else { face };
    }
}

fn check_row(ui: &mut Ui, t: &Theme, name: &str, value: &str, pass: Option<bool>, selected: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    let p = ui.painter();
    if selected || resp.hovered() {
        p.rect_filled(r, 9., t.bg1);
    }
    let (icon, color) = match pass {
        Some(true) => (icons::CIRCLE_CHECK, t.ok),
        Some(false) => (icons::CIRCLE_ALERT, t.bad),
        None => (icons::INFO, t.muted),
    };
    icons::paint(p, icon, r.left_center() + vec2(10., 0.), 14., color);
    let val = p.text(r.right_center() - vec2(4., 0.), Align2::RIGHT_CENTER, value, sans(13., 600), t.text);
    widgets::put(
        p,
        r.left_center() + vec2(25., 0.),
        Align2::LEFT_CENTER,
        widgets::galley_elide(ui, name, sans(12.5, if selected { 650 } else { 500 }), t.text2, (val.left() - r.left() - 32.).max(0.)),
    );
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
/// "Add a load test": part, load, where and which way it pushes, and the limit, written
/// as a `check moves(…)` line.
fn form(ui: &mut Ui, t: &Theme, f: &mut Form, b: &Build, write: &mut Option<String>) {
    let parts: Vec<&str> = b.parts.iter().filter(|p| !p.reference).map(|p| p.name).collect();
    if parts.is_empty() {
        return;
    }
    if !f.open {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        if widgets::Pill::new("Add a load test").icon(icons::PLUS).show_in(ui, r).clicked() {
            f.open = true;
            if !parts.contains(&f.part.as_str()) {
                f.part = parts[0].to_string();
            }
        }
        return;
    }
    box_frame(ui, mix(t.surface, 0.5, t.bg2), |ui| {
        ui.label(RichText::new("New load test").font(sans(12.5, 650)).color(t.text));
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
