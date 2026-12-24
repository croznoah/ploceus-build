//! What the Checks tab lets you type and pick: values edited in place, a new load, a push
//! test, and the saved 3D solves.
use super::panel::{box_frame, note};
use super::*;

/// Start changing the value of `slot`, from what the source says now.
pub(super) fn open(ui: &Ui, sim: &mut Sim, slot: Slot, raw: &str, faces: bool) {
    sim.edit = Some((slot, raw.into()));
    sim.pick = faces.then_some(slot);
    sim.slip = None;
    sim.selected = None;
    ui.ctx().memory_mut(|m| m.request_focus(ui.scope_id().with(("slot", slot))));
    ui.ctx().request_repaint();
}

/// A value in a box that reads plainly until it is clicked, then takes what the design's source
/// says. With `faces`, a click on the model fills it in. Returns the new text once it is entered.
#[allow(clippy::too_many_arguments)]
pub(super) fn input(ui: &mut Ui, t: &Theme, sim: &mut Sim, r: Rect, shown: &str, raw: &str, slot: Slot, faces: Option<&Build>) -> Option<String> {
    let id = ui.scope_id().with(("slot", slot));
    let editing = sim.edit.as_ref().is_some_and(|e| e.0 == slot);
    let hover = ui.interact(r, id.with("open"), if editing { Sense::hover() } else { Sense::click() });
    let border = if editing { t.text } else if hover.hovered() { t.muted } else { t.line2 };
    ui.painter().rect(r, 9., t.surface, Stroke::new(1., border), egui::StrokeKind::Inside);
    if !editing {
        let g = widgets::galley_elide(ui, shown, sans(13., 560), t.text, r.width() - 22.);
        widgets::put(ui.painter(), r.right_center() - vec2(11., 0.), Align2::RIGHT_CENTER, g);
        hover.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, shown));
        if hover.on_hover_cursor(CursorIcon::Text).clicked() {
            open(ui, sim, slot, raw, faces.is_some());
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

// ---------------------------------------------------------------- adding tests

/// The button that starts the first load.
pub(super) fn add_load(ui: &mut Ui, sim: &mut Sim, frame: &Frame<'_>) {
    if !frame.valid || frame.build.prints.is_empty() {
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
    if widgets::Pill::new("Add a load").icon(icons::PLUS).height(36.).show_in(ui, r).clicked() {
        start_load(sim, frame.build);
    }
}

pub(super) fn start_load(sim: &mut Sim, b: &Build) {
    sim.loading = Loading { open: true, ..Default::default() };
    // The face already picked in the view is where it pushes.
    if let Some((i, face)) = sim.probe
        && let Some(p) = b.parts.get(i).filter(|p| !p.reference)
    {
        sim.loading.on = p.face_name(face);
    }
}

/// "Add a load": how much, on what, held by what, and the margin wanted, written as the
/// design's own `load`, `fixed` and `check safety_factor` lines.
pub(super) fn loading(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, actions: &mut Actions) {
    let b = frame.build;
    if !frame.valid || b.prints.is_empty() {
        return;
    }
    box_frame(ui, t.bg2, |ui| {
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
        widgets::combo(&mut c, t, "new-way-menu", WAYS[l.way].0, 168f32.min(r.width() - 60.), |ui| {
            for (k, (name, _)) in WAYS.iter().enumerate() {
                if widgets::menu_item(ui, t, name, k == l.way) {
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

pub(super) fn push_test(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, actions: &mut Actions) {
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
pub(super) fn picker(ui: &mut Ui, r: Rect, t: &Theme, sim: &mut Sim, frame: &Frame<'_>) {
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
                    let state = if !run.holds_for(&sim.archive.revision) { "Earlier revision" } else { "This design" };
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
    box_frame(ui, t.bg2, |ui| {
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
