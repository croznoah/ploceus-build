//! The push test the Checks tab lets you add.
use super::panel::box_frame;
use super::*;

// ---------------------------------------------------------------- adding tests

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
