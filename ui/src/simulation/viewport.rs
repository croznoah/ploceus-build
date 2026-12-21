//! Model inspection, analysis overlays and playback.
use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn show(app: &mut App, ui: &mut Ui, rect: Rect, sim: &mut Sim, t: &Theme, frame: &Frame<'_>, b: Option<&Build>, ask: &mut Option<String>) {
    let (kind, theme) = (frame.project.model, frame.project.theme);
    let (case, valid, reads) = (frame.case, frame.valid, frame.reads);
    let resp = ui.interact(rect.shrink(5.), ui.scope_id().with("viewport"), Sense::click_and_drag());
    let field_on = sim.mode == 1 && sim.study.result.is_some() && (valid || sim.historical()) && sim.selected.is_none();
    // Keep the model centered above playback. Projection, picking and rendering
    // all use the same inset, including after a panel resize.
    let stage = rect;
    let mut rect = stage;
    if field_on {
        rect.max.y -= (stage.height() * 0.35).min(116.);
    }
    let focus_part = frame.choices.get(sim.choice).filter(|_| field_on).map(|c| c.1);
    if sim.framed_part != focus_part && b.is_some_and(|b| b.parts.len() > 1) {
        sim.view.fitted = false;
    }
    sim.framed_part = focus_part;
    let mut opts = RenderOpts { background: Some(t.viewer), dark: t.dark, wire: sim.wire, edges: !field_on && !sim.wire, ..Default::default() };
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    if let Some(b) = b {
        for p in &b.parts {
            if focus_part.is_none_or(|n| n == p.name) {
                lo = lo.min(p.lo);
                hi = hi.max(p.hi);
            }
            let focus = sim.mode == 1 && valid && sim.selected.and_then(|i| reads[i].part) == Some(p.name);
            let failed = sim.mode == 1 && valid && reads.iter().zip(&b.checks).any(|(r, c)| r.part == Some(p.name) && c.pass == Some(false));
            opts.tints.push((
                p.name,
                if failed {
                    mix(t.bad, 0.6, hex(0xb7c4d6))
                } else if focus {
                    hex(0x74a2e9)
                } else {
                    hex(0xb7c4d6)
                },
                1.,
            ));
            if focus && p.reference {
                opts.opaque_refs = true;
            }
            if field_on {
                opts.hidden.push(p.name);
            }
        }
        if field_on && let Some(bounds) = sim.study.bounds {
            (lo, hi) = bounds;
        }
        if let Some(axis) = sim.axis
            && lo.is_finite()
        {
            let n = [Vec3::X, Vec3::Y, Vec3::Z][axis];
            opts.clip = Some((n, lo.lerp(hi, sim.cut).dot(n)));
        }
        if !field_on
            && valid
            && let Some(c) = case
        {
            for s in &c.supports {
                if let Some(p) = b.part(&s.part) {
                    for &f in &s.faces.face_of {
                        let item = (p.name, f as u32, hex(0x26ab98), 0.9);
                        if !opts.highlights.contains(&item) {
                            opts.highlights.push(item);
                        }
                    }
                }
            }
            for l in &c.loads {
                if let (Some(p), Some(faces)) = (b.part(&l.part), &l.faces) {
                    for &f in &faces.face_of {
                        let item = (p.name, f as u32, hex(0xf38b38), 0.95);
                        if !opts.highlights.contains(&item) {
                            opts.highlights.push(item);
                        }
                    }
                }
            }
        }
        if !field_on
            && resp.hovered()
            && !resp.dragged()
            && sim.view.fitted
            && let Some(pos) = resp.hover_pos()
        {
            let (o, d) = sim.view.cam.ray((pos - rect.min).to_pos2(), rect.size());
            if let Some((i, f)) = pick(b, o, d, opts.clip) {
                opts.highlights.push((b.parts[i].name, f, t.accent, 0.3));
            }
        }
        if !field_on
            && let Some((i, f)) = sim.probe
            && let Some(p) = b.parts.get(i)
        {
            opts.highlights.retain(|h| h.0 != p.name || h.1 != f);
            opts.highlights.insert(0, (p.name, f, t.accent, 0.85));
        }
    }
    let k = sim.metric;
    if field_on && sim.playing {
        sim.phase = (sim.phase + ui.input(|i| i.stable_dt) * 0.45) % 1.;
        sim.fraction = 0.5 - 0.5 * (sim.phase * std::f32::consts::TAU).cos();
        ui.ctx().request_repaint();
    }
    let scale = sim.fraction * sim.amplification;
    let clip = opts.clip;
    if let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.as_ref()) {
        if field_on && let Some(f) = &mut sim.study.result {
            opts.field = Some((f.surface(&rs.device, k), scale));
        }
        if !sim.view.fitted && lo.is_finite() && lo != hi {
            sim.view.cam = Camera::iso();
            sim.view.cam.fov = 9.;
            sim.view.cam.fit(lo, hi, rect.aspect_ratio(), 1.30);
            sim.view.fitted = true;
        }
        sim.view.show(ui, renderer, rs, rect, &resp, kind, theme, opts);
    }
    let painter = ui.painter().clone();
    let project = |p: Vec3| sim.view.cam.project(p, rect.size()).map(|s| rect.min + s.to_vec2()).filter(|_| clip.is_none_or(|(n, d)| n.dot(p) <= d));
    let hovered = resp.hovered() && !resp.dragged();
    if hovered {
        ui.ctx().set_cursor_icon(if sim.form.picking { CursorIcon::Crosshair } else { CursorIcon::Grab });
    }
    if resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    if field_on && let Some(f) = &sim.study.result {
        let (name, unit) = field::METRICS[k];
        let (min, max) = f.range[k];
        if let Some(pt) = project(f.peak(k, scale)).filter(|p| rect.contains(*p)) {
            painter.circle(pt, 5., field::palette(1.), Stroke::new(2., t.surface));
            label(&painter, t, pt, &format!("Peak  {} {unit}", number(max)), t.text);
        }
        if hovered
            && !sim.playing
            && let Some(p) = resp.hover_pos()
        {
            let (o, d) = sim.view.cam.ray((p - rect.min).to_pos2(), rect.size());
            if let Some((point, v)) = f.sample(k, scale, o, d, clip) {
                label(&painter, t, p + vec2(13., 14.), &format!("{} {unit}", number(v)), t.text);
                if resp.clicked() {
                    sim.sample = Some((point, v));
                }
            }
        }
        if let Some((point, v)) = sim.sample {
            let pin = stage.center_bottom() - vec2(0., 178.);
            let text = format!("{name}  ·  {} {unit}", number(v));
            if widgets::Pill::new(&text).icon_right(icons::ARROW_UP_RIGHT).show_at(ui, pin, Align2::CENTER_CENTER).clicked() {
                let case = sim.study.current.as_ref().map(|r| r.case.as_str()).unwrap_or_default();
                *ask = Some(format!(
                    "Explain the {name} reading of {} {unit} at ({:.2}, {:.2}, {:.2}) mm in case {case} and suggest improvements.",
                    number(v),
                    point.x,
                    point.y,
                    point.z
                ));
            }
            if widgets::IconBtn::new(icons::X).size(26.).bg(t.surface).show(ui, pin + vec2(132., 0.), "clear-sample").clicked() {
                sim.sample = None;
            }
        }
        legend(ui, stage, t, sim, min, max);
    } else if let Some(b) = b {
        if hovered
            && let Some(p) = resp.hover_pos()
            && resp.clicked()
        {
            let (o, d) = sim.view.cam.ray((p - rect.min).to_pos2(), rect.size());
            sim.probe = pick(b, o, d, clip);
            if sim.form.picking
                && let Some((i, face)) = sim.probe
            {
                let part = &b.parts[i];
                let f = &part.faces[face as usize];
                if !part.reference && !f.feature.is_empty() {
                    sim.form.part = part.name.into();
                    sim.form.at = format!("{}.{}", part.name, f.feature);
                    sim.form.picking = false;
                }
            }
        }
        if valid
            && let Some(c) = case
            && let Some(load) = b.loads.iter().find(|l| l.name == c.name)
        {
            for (p, d, size) in &load.arrows {
                if let Some(tip) = project(*p) {
                    let dir = sim.view.cam.project(*p - *d, rect.size()).map(|a| (rect.min + a.to_vec2() - tip).normalized()).unwrap_or_default();
                    let a = tip + dir * 57.;
                    arrow(&painter, a, tip, hex(0xf38b38), 3.);
                    label(&painter, t, a + vec2(6., -12.), size, t.text);
                }
            }
            for s in &c.supports {
                let v = s.faces.centroid;
                if let Some(pt) = project(Vec3::new(v.x as f32, v.y as f32, v.z as f32)) {
                    painter.circle(pt, 5., hex(0x269e92), Stroke::new(2., t.surface));
                    label(&painter, t, pt - vec2(52., 12.), "Fixed", t.text);
                }
            }
        }
        if valid && sim.mode == 1 {
            for (i, r) in reads.iter().enumerate() {
                if sim.selected.is_some_and(|s| s != i) || (sim.selected.is_none() && r.load.is_none() && reads.len() > 1) {
                    continue;
                }
                let Some(pt) = r.load.as_ref().map(|l| l.0).or(r.at).and_then(project) else { continue };
                if let Some((p, force, d)) = &r.load
                    && let Some(a) = project(*p - *d * 18.)
                {
                    arrow(&painter, a, pt, t.accent, 2.);
                    label(&painter, t, a, force, t.text);
                }
                painter.circle(pt, 5., t.accent, Stroke::new(2., t.surface));
                label(&painter, t, pt + vec2(9., 3.), r.value.as_deref().unwrap_or("Check"), t.text);
                if resp.clicked() && resp.interact_pointer_pos().is_some_and(|q| q.distance(pt) < 12.) {
                    sim.selected = Some(i);
                    sim.probe = None;
                }
            }
        }
        if let Some((i, face)) = sim.probe
            && let Some(part) = b.parts.get(i)
            && let Some(f) = part.faces.get(face as usize)
        {
            let text = format!("{} · {} · {} mm²", part.face_name(face), f.surface, trim(f.area));
            let mut probe =
                widgets::child(ui, Rect::from_center_size(rect.center_bottom() - vec2(0., 32.), vec2((rect.width() - 24.).min(390.), 42.)), "probe");
            probe.horizontal_centered(|ui| {
                if ui.button("×").clicked() {
                    sim.probe = None;
                }
                if ui
                    .add(egui::Label::new(RichText::new(&text).font(sans(12.5, 600)).color(t.accent)).sense(Sense::click()))
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    *ask = Some(format!("Use {} in the simulation setup. ", part.face_name(face)));
                }
            });
        }
    }
    toolbar(ui, stage, sim, t);
}

fn legend(ui: &mut Ui, rect: Rect, t: &Theme, sim: &mut Sim, min: f32, max: f32) {
    let (name, unit) = field::METRICS[sim.metric];
    let p = ui.painter().clone();
    let card = Rect::from_center_size(rect.center_bottom() - vec2(0., 85.), vec2((rect.width() - 32.).min(330.), 130.));
    widgets::shadows(&p, card, widgets::cr(14.), &t.shadow_sm());
    widgets::backdrop_blur(&p, card, 14., 14.);
    p.rect(card, 14., t.raised, Stroke::new(1., t.line), egui::StrokeKind::Inside);
    let inner = card.shrink2(vec2(16., 13.));
    p.text(inner.min, Align2::LEFT_TOP, name, sans(13., 650), t.text);
    p.text(inner.right_top(), Align2::RIGHT_TOP, unit, sans(12., 500), t.text2);
    let bar = Rect::from_min_size(inner.min + vec2(0., 25.), vec2(inner.width(), 9.));
    let mut ramp = Mesh::default();
    for i in 0..=5 {
        let x = i as f32 / 5.;
        let pos = bar.left_center() + vec2(4.5 + x * (bar.width() - 9.), 0.);
        let color = field::palette(x);
        ramp.colored_vertex(pos - vec2(0., 4.5), color);
        ramp.colored_vertex(pos + vec2(0., 4.5), color);
        if i == 0 || i == 5 {
            p.circle_filled(pos, 4.5, color);
        }
        if i > 0 {
            let j = i * 2;
            ramp.add_triangle(j - 2, j - 1, j);
            ramp.add_triangle(j, j - 1, j + 1);
        }
    }
    p.add(Shape::mesh(ramp));
    for (a, align) in [(0., Align2::LEFT_TOP), (0.5, Align2::CENTER_TOP), (1., Align2::RIGHT_TOP)] {
        let value = min + (max - min) * a;
        let value = if value.abs() < (max - min) * 0.0001 { 0. } else { value };
        p.text(bar.left_bottom() + vec2(a * bar.width(), 6.), align, number(value), mono(11., 500), t.text2);
    }
    widgets::hline(&p, inner.left(), inner.right(), inner.top() + 64., t.line2);
    let center = inner.center_bottom() - vec2(0., 14.);
    let play = pos2(inner.left() + 15., center.y);
    if widgets::IconBtn::new(if sim.playing { icons::PAUSE } else { icons::PLAY })
        .size(30.)
        .icon_size(15.)
        .bg(t.accent)
        .hover_bg(t.accent_hover)
        .color(t.on_accent)
        .show(ui, play, "play")
        .on_hover_text("Animate deformation")
        .clicked()
    {
        sim.playing = !sim.playing;
        sim.phase = (1. - 2. * sim.fraction).acos() / std::f32::consts::TAU;
    }
    let reset = pos2(inner.right() - 14., center.y);
    let slider = Rect::from_min_max(pos2(play.x + 32., center.y - 14.), pos2(reset.x - 32., center.y + 14.));
    track(ui, t, slider, "deformation", &mut sim.fraction, 0., 1., &mut sim.playing);
    if widgets::IconBtn::new(icons::ROTATE_CCW).size(30.).icon_size(15.).show(ui, reset, "reset").on_hover_text("Reset deformation").clicked() {
        sim.playing = false;
        sim.fraction = 0.;
    }
}

fn track(ui: &mut Ui, t: &Theme, r: Rect, id: &str, value: &mut f32, min: f32, max: f32, playing: &mut bool) {
    let drag = ui.interact(r, ui.scope_id().with(id), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
    if (drag.dragged() || drag.clicked())
        && let Some(pos) = drag.interact_pointer_pos()
    {
        *playing = false;
        *value = min + (max - min) * ((pos.x - r.left()) / r.width()).clamp(0., 1.);
    }
    let thumb = r.left_center() + vec2(r.width() * (*value - min) / (max - min), 0.);
    let p = ui.painter();
    p.line_segment([r.left_center(), r.right_center()], Stroke::new(5., t.line2));
    p.line_segment([r.left_center(), thumb], Stroke::new(5., t.text));
    p.circle(thumb, 7., t.surface, Stroke::new(2., t.text));
    drag.on_hover_text(format!("{:.0}%", *value * 100.));
}

fn tool(ui: &mut Ui, t: &Theme, pos: Pos2, icon: &'static str, label: &str, active: bool) -> bool {
    let r = Rect::from_center_size(pos, vec2(36., 36.));
    let p = ui.painter();
    widgets::shadows(p, r, widgets::cr(18.), &t.shadow_sm());
    p.circle(pos, 18., t.raised, Stroke::new(1., t.line2));
    widgets::IconBtn::new(icon)
        .size(34.)
        .bg(if active { t.accent } else { Color32::TRANSPARENT })
        .color(if active { t.on_accent } else { t.text })
        .hover_bg(if active { t.accent_hover } else { t.bg2 })
        .show(ui, pos, label)
        .on_hover_text(label)
        .clicked()
}
fn toolbar(ui: &mut Ui, rect: Rect, sim: &mut Sim, t: &Theme) {
    let top = rect.min + vec2(16., 16.);
    let old = sim.mode;
    let tabs = widgets::segmented_with(
        ui,
        top,
        Align2::LEFT_TOP,
        "sim-mode",
        &[widgets::SegOpt::label("Setup"), widgets::SegOpt::label("Results")],
        &mut sim.mode,
        true,
        true,
    );
    if old != sim.mode {
        if sim.historical() {
            sim.reset_field();
            sim.view.fitted = false;
        }
        sim.selected = None;
        sim.form.picking = false;
        ui.ctx().request_repaint();
    }
    let pos = tabs.right_center() + vec2(26., 0.);
    if tool(ui, t, pos, icons::GRID3_X3, "Show mesh", sim.wire) {
        sim.wire = !sim.wire;
    }
    if tool(ui, t, pos + vec2(44., 0.), icons::SCISSORS, "Section view", sim.axis.is_some()) {
        sim.axis = if sim.axis.is_none() {
            sim.cut = 0.5;
            Some(0)
        } else {
            None
        };
    }
    if let Some(axis) = &mut sim.axis {
        let center = if rect.width() > 585. { pos + vec2(171., 0.) } else { top + vec2(101., 62.) };
        let panel = Rect::from_center_size(center, vec2(202., 36.));
        widgets::shadows(ui.painter(), panel, widgets::cr(18.), &t.shadow_sm());
        ui.painter().rect(panel, 18., t.surface, Stroke::new(1., t.line), egui::StrokeKind::Inside);
        for (i, label) in ["X", "Y", "Z"].iter().enumerate() {
            let pt = panel.left_center() + vec2(18. + 28. * i as f32, 0.);
            let resp = ui
                .interact(Rect::from_center_size(pt, vec2(26., 26.)), ui.scope_id().with(("plane", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                *axis = i;
            }
            if *axis == i || resp.hovered() {
                ui.painter().circle_filled(pt, 13., if *axis == i { t.text } else { t.bg2 });
            }
            ui.painter().text(pt, Align2::CENTER_CENTER, label, sans(11.5, 600), if *axis == i { t.bg } else { t.text2 });
        }
        track(ui, t, Rect::from_center_size(center + vec2(42., 0.), vec2(89., 28.)), "cut", &mut sim.cut, 0.02, 0.98, &mut sim.playing);
    }
    if let Some(face) =
        view_cube(ui, &mut sim.view.cam, rect.right_top() + vec2(-62., if rect.width() < 365. { 108. } else { 60. }), t, &mut sim.cube_drag, &mut sim.tween)
    {
        sim.view.stop_tween();
        sim.view.cam.face(face);
    }
}

fn pick(b: &Build, o: Vec3, d: Vec3, clip: Option<(Vec3, f32)>) -> Option<(usize, u32)> {
    let mut best = None;
    let mut nearest = f32::INFINITY;
    for (i, p) in b.parts.iter().enumerate() {
        for (tri, face) in p.tris.iter().zip(&p.tri_face) {
            if let Some((dist, _, _)) = intersection(*tri, o, d, clip)
                && dist < nearest
            {
                nearest = dist;
                best = Some((i, *face));
            }
        }
    }
    best
}
fn arrow(p: &egui::Painter, from: Pos2, to: Pos2, col: Color32, w: f32) {
    p.line_segment([from, to], Stroke::new(w, col));
    let d = (to - from).normalized();
    let n = vec2(-d.y, d.x);
    p.add(Shape::convex_polygon(vec![to, to - d * 9.0 + n * 4.5, to - d * 9.0 - n * 4.5], col, Stroke::NONE));
}

fn label(p: &egui::Painter, t: &Theme, at: Pos2, text: &str, col: Color32) {
    let peak = text.starts_with("Peak ");
    let g = p.layout_no_wrap(text.into(), sans(11.5, 600), col);
    let size = g.size() + vec2(18., 10.);
    let bounds = p.clip_rect().shrink(6.);
    let origin = if peak { at - vec2(size.x / 2., size.y + 13.) } else { at };
    let r = Rect::from_min_size(origin.min(bounds.max - size).max(bounds.min), size);
    if peak {
        p.line_segment([at - vec2(0., 5.), r.center_bottom()], Stroke::new(1.5, t.text2));
    }
    widgets::shadows(p, r, widgets::cr(10.), &t.shadow_sm());
    p.rect(r, 10., t.surface, Stroke::new(1., t.line), egui::StrokeKind::Inside);
    p.galley(r.min + vec2(9., 5.), g, col);
}
