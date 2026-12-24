//! The model on Checks: as it is on the other modes of the Model tab, and drawn over that, so the
//! one goes into the other. What is stressed is in colour (the parts turn gray for it), with the
//! load, what holds it and the place picked marked over it, and the scale those colours are on.
use super::*;
use crate::theme::alpha;
use crate::viewer::Camera;

/// The parts while colours are shown, and what a place without a value is drawn in.
const GRAY: Color32 = hex(0xb7c4d6);

#[allow(clippy::too_many_arguments)]
pub(super) fn show(app: &mut App, ui: &mut Ui, rect: Rect, stage: &mut Stage<'_>, sim: &mut Sim, t: &Theme, frame: &Frame<'_>, b: Option<&Build>, ask: &mut Option<String>) {
    let (shape, theme) = (frame.project.model, frame.project.theme);
    let (case, valid, reads) = (frame.case, frame.valid, frame.reads);
    // The Model tab's own camera: what is done to it here is done to that.
    sim.view.cam = *stage.cam;
    sim.view.fitted = true;
    sim.view.backdrop = stage.live;
    let id = ui.scope_id().with("checks-view");
    let mut vui = widgets::child(ui, rect, "checks-view");
    vui.multiply_opacity(stage.k);
    if !stage.live {
        vui.disable();
    }
    let ui = &mut vui;
    let resp = ui.interact(rect.shrink(5.), id.with("viewport"), Sense::click_and_drag());
    // Colours and marks are of the design as it is built: they wait for the parts to be back.
    let together = !stage.live || stage.apart <= 0.;
    let near = if stage.live { (1. - stage.apart * 4.).max(0.) } else { 1. };
    let user_hidden = stage.base.hidden.clone();
    let on_strength = sim.page == Page::Group(answers::Group::Strength);
    let heat = matches!(sim.source, Some(Source::Heat(..)));
    let kind = sim.study.result.as_ref().map(|f| f.kind).unwrap_or_default();
    // Several parts in one picture, not one on its own.
    let many = heat || sim.study.result.as_ref().is_some_and(|f| !f.parts.is_empty());
    // (Away from the strength page the colours are all there is to see: a check opened there leaves them.)
    let plain = sim.selected.is_none() || !on_strength;
    let field_on = if on_strength { valid || sim.historical() } else { valid && sim.source.is_some() } && sim.study.result.as_ref().is_some_and(|f| sim.metric != field::Metric::Wear || f.worn()) && plain && !sim.picking() && together;
    let group = match sim.page {
        Page::Group(g) => frame.summary.get(g),
        _ => None,
    };
    let ctx = ui.ctx().clone();
    // The model's own part of the view: beside the card, and over the scale (with the tools under it).
    let has_legend = field_on && stage.free.width() > 218. && stage.free.height() > 330.;
    let legend_k = widgets::tween(&ctx, id.with("legend"), if has_legend { 1. } else { 0. }, 0.34, widgets::ease);
    let more = kind.plays() || matches!(kind, field::Kind::Stress | field::Kind::Hot | field::Kind::Holds | field::Kind::Welds);
    stage.legend = if has_legend { LEGEND + if more { CONTROLS } else { 0. } } else { 0. };
    let free = stage.free.with_max_y(stage.free.max.y - stage.low);
    // What is over the foot of the view ends here.
    let foot = stage.foot;
    let focus_part = frame.parts.first().copied().filter(|_| field_on && !many);
    if sim.framed_part != focus_part && b.is_some_and(|b| b.parts.len() > 1) {
        sim.refit = true;
    }
    sim.framed_part = focus_part;
    // Undersides that need support cannot be seen from above: look from below on that page.
    let below = sim.page == Page::Group(answers::Group::Printability) && frame.build.prints.iter().any(|p| !p.analysis.issues.is_empty());
    // So does a weld under what it holds up.
    let below = below || valid && kind == field::Kind::Welds && sim.spots.first().is_some_and(|s| s.normal.z < -0.3);
    let turned = sim.below != below;
    sim.below = below;
    sim.refit |= turned;
    let making = valid && sim.page == Page::Group(answers::Group::Making);
    let made = sim.lit.get(sim.spot).filter(|_| making && !sim.spots.is_empty()).cloned();
    let made = made.as_ref();
    // The parts turn gray first (the others go, when it is about one), then the colours come in
    // over the plain shape, which bends as they do; and back the same way.
    let solved = valid && sim.study.result.is_some() && !sim.historical();
    if stage.fresh && !together {
        sim.bloom = 0.;
        widgets::tween_set(&ctx, id.with("bloom"), 0.);
        widgets::tween_set(&ctx, id.with("gray"), 0.);
    }
    let gray = widgets::tween(&ctx, id.with("gray"), if field_on || sim.bloom > 0.01 { 1. } else { 0. }, 0.26, widgets::ease);
    let ripe = field_on && gray >= 1.;
    let bloom = widgets::tween(&ctx, id.with("bloom"), if ripe { 1. } else { 0. }, if ripe { 0.7 } else { 0.3 }, widgets::ease);
    sim.bloom = bloom;
    if field_on {
        sim.only = focus_part;
    }
    // (They stay drawn while they fade.)
    let drawn = ripe || bloom > 0.01 && solved;
    let mut opts = stage.base.clone();
    opts.wire = sim.wire;
    opts.edges = if drawn { many || kind == field::Kind::Spares && sim.metric != field::Metric::Left } else { opts.edges } && !sim.wire;
    opts.light_below = below;
    opts.field_in = bloom;
    opts.field_mesh = widgets::tween(&ctx, id.with("mesh"), if if heat { !sim.wire } else { sim.hide_mesh || sim.metric == field::Metric::Left || kind == field::Kind::Welds && sim.metric == field::Metric::Used } { 0. } else { 0.5 }, 0.24, widgets::ease);
    // What shuts the place picked in is seen through; picked itself, it shows its colours.
    if field_on && many && let Some(f) = &mut sim.study.result {
        let round = sim.spots.get(sim.spot).map(|p| p.hides.clone()).unwrap_or_default();
        f.veil(&round);
    }
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    let mut bent = None;
    if let Some(b) = b {
        for p in &b.parts {
            if focus_part.is_none_or(|n| n == p.name) {
                lo = lo.min(p.lo);
                hi = hi.max(p.hi);
            }
            let focus = valid && sim.selected.and_then(|i| reads[i].part) == Some(p.name);
            // (On a design of one part it would say nothing about where.)
            let failed = valid
                && b.parts.iter().filter(|p| !p.reference).count() > 1
                && reads.iter().zip(&b.checks).enumerate().any(|(i, (r, c))| {
                    r.part == Some(p.name) && c.pass == Some(false) && group.is_none_or(|g| g.checks.contains(&i))
                });
            let faint = sim.study.result.as_ref().filter(|_| drawn).and_then(|f| {
                let (lo, hi) = f.scale(sim.metric);
                f.veiled(p.name).map(|w| if w.mean.is_nan() { GRAY } else { field::palette((w.mean - lo) / (hi - lo)) })
            });
            if faint.is_some() {
                opts.opacity.insert(0, (p.name, 1. - 0.84 * bloom));
            } else if gray > 0. && sim.only.is_some_and(|n| n != p.name) {
                opts.opacity.insert(0, (p.name, 1. - gray));
            }
            // What the page is about: what fails on it, or the check picked.
            let fail = widgets::tween(&ctx, id.with(("fails", p.name)), if failed && group.is_some() { 0.75 } else { 0. }, 0.3, widgets::ease);
            let pick = widgets::tween(&ctx, id.with(("picked", p.name)), if focus && !failed { 0.8 } else { 0. }, 0.3, widgets::ease);
            let ground = faint.map_or(GRAY, |c| lerp_color(GRAY, c, bloom));
            let (ink, k) = if fail > 0. { (t.bad, fail) } else { (hex(0x74a2e9), pick) };
            if gray > 0. {
                opts.tints.insert(0, (p.name, lerp_color(if k > 0. { ink } else { GRAY }, ground, gray), gray.max(k)));
            } else if k > 0. {
                opts.tints.insert(0, (p.name, ink, k));
            }
            if focus && p.reference {
                opts.opaque_refs = true;
            }
            // (How one part is made: the others stand aside.)
            let aside = made.is_some_and(|m| m.0 != p.name);
            let aside = widgets::tween(&ctx, id.with(("aside", p.name)), if aside { 1. } else { 0. }, 0.3, widgets::ease);
            if aside > 0. && faint.is_none() {
                opts.opacity.insert(0, (p.name, 1. - 0.86 * aside));
            }
            if drawn && sim.study.result.as_ref().is_some_and(|f| f.parts.is_empty() || f.parts.iter().any(|w| w.name == p.name && f.veiled(p.name).is_none())) {
                opts.hidden.push(p.name);
            }
        }
        if drawn && !heat && let Some(bounds) = sim.study.bounds {
            (lo, hi) = bounds;
            bent = Some(bounds);
        }
        // (A cut goes through what is shown.)
        stage.cut = (drawn && sim.only.is_some() && lo.is_finite()).then_some((lo, hi));
        // What needs support, on the page that says so.
        if valid && below {
            for print in &b.prints {
                let Some(p) = b.part(&print.part) else { continue };
                for issue in &print.analysis.issues {
                    let (name, copy) = issue.face.split_once('[').map_or((issue.face.as_str(), None), |(n, c)| (n, c.trim_end_matches(']').parse::<u32>().ok()));
                    for (f, face) in p.faces.iter().enumerate() {
                        if name.strip_prefix(face.feature.as_str()).and_then(|r| r.strip_prefix('.')) == Some(face.role.as_str())
                            && copy.is_none_or(|c| c == face.instance)
                        {
                            opts.highlights.push((p.name, f as u32, hex(0xe0a03c), 0.8));
                        }
                    }
                }
            }
        }
        if let Some((part, faces)) = made {
            opts.glows.push((*part, faces.clone(), hex(0xe0a03c), 0.8));
        }
        // Which faces a load takes, while one is added. (The marks say the rest.)
        if sim.loading.open
            && !field_on
            && on_strength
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
            && let Some(pos) = resp.hover_pos()
        {
            let (o, d) = sim.view.cam.ray((pos - rect.min).to_pos2(), rect.size());
            if let Some((i, f)) = pick(b, o, d, opts.clip, &user_hidden) {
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
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        match kind {
            // Both ways, over and over.
            k if k.swings() => {
                sim.phase = (sim.phase + dt * 0.95) % 1.;
                sim.fraction = (sim.phase * std::f32::consts::TAU).sin();
            }
            // Once through, and it stays where it ends.
            k if k.runs() => {
                sim.fraction = (sim.fraction + dt / if k == field::Kind::Warming { 7. } else { 2.2 }).min(1.);
                sim.playing = sim.fraction < 1.;
            }
            _ => {
                sim.phase = (sim.phase + dt * 0.45) % 1.;
                sim.fraction = 0.5 - 0.5 * (sim.phase * std::f32::consts::TAU).cos();
            }
        }
        ui.ctx().request_repaint();
    }
    if let Some(f) = &mut sim.study.result {
        match kind {
            field::Kind::Rings => f.turn_to(sim.spot),
            k if k.runs() => f.seek(moment(f, sim.fraction)),
            _ => {}
        }
    }
    let scale = if kind.runs() { 1. } else { sim.fraction } * sim.amplification * bloom;
    let clip = opts.clip;
    if let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.as_ref()) {
        if drawn && let Some(f) = &mut sim.study.result {
            opts.field = Some((f.surface(&rs.device, k), scale));
        }
        if lo.is_finite() && lo != hi {
            // (Into the room there will be, once the scale is there.)
            let room = deck::room(stage.settled, stage.takes()).translate(-rect.min.to_vec2());
            // (What is drawn bent or grown is there as well as what it was.)
            let points = |dir: Vec3| -> Vec<Vec3> {
                let own = b.iter().flat_map(|b| &b.parts).filter(|p| focus_part.is_none_or(|n| n == p.name));
                own.flat_map(|p| crate::assemble::plan::extremes(p, dir)).chain(bent.into_iter().flat_map(|(lo, hi)| fit::corners(lo, hi))).collect()
            };
            aim(ui, sim, stage, points, rect.size(), room, below, turned);
        }
        sim.view.cam.shift = Camera::shift_to(rect.size(), deck::room(stage.free, stage.low).translate(-rect.min.to_vec2()));
        sim.view.show(ui, renderer, rs, rect, &resp, shape, theme, opts);
        if stage.live {
            if resp.dragged() || (resp.hovered() && ui.input(crate::viewer::gesturing)) {
                *stage.glide = None;
            }
            *stage.cam = sim.view.cam;
        }
    }
    // The marks are not in a screenshot, nor on parts that are still on their way.
    ui.multiply_opacity(near * (1. - stage.away));
    let painter = ui.painter().clone();
    let project = |p: Vec3| sim.view.cam.project(p, rect.size()).map(|s| rect.min + s.to_vec2()).filter(|_| clip.is_none_or(|(n, d)| n.dot(p) <= d));
    let hovered = resp.hovered() && !resp.dragged();
    if hovered {
        ui.ctx().set_cursor_icon(if sim.picking() { CursorIcon::Crosshair } else { CursorIcon::Grab });
    }
    if resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    let loaded = matches!(sim.source, Some(Source::Load(..) | Source::Wear(_) | Source::Study(_)));
    let marks = loaded && valid && plain && !sim.historical();
    let show_load = widgets::tween(&ctx, id.with("load"), if marks && !sim.hide_load && !kind.swings() { 1. } else { 0. }, 0.24, widgets::ease);
    let show_held = widgets::tween(&ctx, id.with("held"), if marks && !sim.hide_held { 1. } else { 0. }, 0.24, widgets::ease);
    // Where marks are, for the reading to keep clear of.
    let mut taken: Vec<Rect> = Vec::new();
    if let Some(b) = b
        && loaded
        && let Some(c) = case
        && let Some(load) = b.loads.iter().find(|l| l.name == c.name)
    {
        let of = Some((sim.build.unwrap_or_default(), format!("{} {:?}", c.name, frame.parts)));
        if sim.held_of != of {
            sim.held_of = of;
            sim.held = frame.parts.iter().flat_map(|part| holds(b, c, part)).collect();
        }
        for h in sim.held.iter().filter(|_| show_held > 0.) {
            let at = h.mouth(sim.view.cam.dir());
            let Some(pt) = project(at).filter(|p| rect.contains(*p)) else { continue };
            let dim = if behind(b, &sim.view.cam, at, clip, &user_hidden) { 0.5 } else { 1. };
            taken.push(Rect::from_center_size(pt, vec2(34., 34.)));
            badge(ui, t, pt, show_held * dim);
        }
        let pushes = c.loads.iter().filter(|l| l.kind != ploceus_eval::loads::LoadKind::Torque);
        for ((p, d, _), l) in load.arrows.iter().zip(pushes).filter(|(_, l)| show_load > 0. && frame.parts.contains(&l.part.as_str())) {
            // (It goes with what it pushes.)
            let gone = sim.study.result.as_ref().filter(|_| field_on && kind.plays()).map(|f| f.move_near(*p) * scale).unwrap_or_default();
            let Some(tip) = project(*p + gone) else { continue };
            let back = sim.view.cam.project(*p + gone - *d, rect.size()).map(|a| (rect.min + a.to_vec2() - tip).normalized()).unwrap_or(vec2(0., -1.));
            // It comes down onto the face as it shows.
            let tip = tip + back * (5. + 10. * (1. - show_load));
            let tail = tip + back * 46.;
            arrow(&painter, tail, tip, alpha(t.text, show_load), 2.);
            let g = widgets::galley(ui, answers::amount(l), sans(13., 600), alpha(t.text, show_load));
            let away = back * (11. + g.size().x / 2. * back.x.abs());
            taken.push(Rect::from_two_pos(tail, tip).expand(9.));
            taken.push(Rect::from_center_size(tail + away, g.size() + vec2(12., 8.)));
            widgets::put(&painter, tail + away, Align2::CENTER_CENTER, g);
        }
    }
    // The holes to cut.
    if field_on && let Some(told) = sim.study.result.as_ref().and_then(|f| f.told.as_ref()) {
        for (i, h) in told.holes.iter().enumerate() {
            ring(&painter, &project, sim.view.cam.dir(), h, bloom, i == sim.spot);
        }
    }
    // The place picked, with what was read there.
    let marked = (sim.selected.is_none() || field_on) && !sim.picking() && (field_on || making || (sim.below && valid));
    let place = if field_on && k == field::Metric::Displacement {
        sim.study.result.as_ref().map(|f| (f.peak(1, 0.), f.peak(1, scale) - f.peak(1, 0.), format!("{} mm", answers::bend(f.range[1].1 as f64))))
    } else {
        sim.spots.get(sim.spot).map(|s| {
            let moved = sim.study.result.as_ref().filter(|_| field_on).and_then(|f| s.node.map(|n| f.move_of(n) * scale)).unwrap_or_default();
            (s.at, moved, if making { s.name.clone() } else { s.value.clone() })
        })
    };
    let ck = widgets::tween(&ctx, id.with("callout"), if marked && place.is_some() { 1. } else { 0. }, 0.3, widgets::ease);
    let mut go = false;
    if let Some((at, moved, text)) = place.filter(|_| ck > 0. && marked) {
        let now = widgets::now(ui);
        // From the place before to this one, over the model.
        let (from, to, since) = sim.callout.unwrap_or((at, at, now - 1.));
        let along = widgets::play(&ctx, since, 0., 0.42, widgets::ease);
        let here = from.lerp(to, along);
        if to != at {
            sim.callout = Some((here, at, now));
            ctx.request_repaint();
        } else {
            sim.callout = Some((from, to, since));
        }
        if let Some(pt) = project(here + moved).filter(|p| at_free(rect, free).contains(*p)) {
            go = callout(ui, t, pt, &text, ck, at_free(rect, free), &taken);
        }
    }
    if go {
        sim.look = Some(true);
    }
    if field_on && let Some(f) = &sim.study.result {
        let (name, unit) = match k {
            field::Metric::Stress | field::Metric::Displacement => field::METRICS[(k == field::Metric::Displacement) as usize],
            _ => (k.name(), k.unit()),
        };
        let say = |v: f32| if matches!(k, field::Metric::Stress | field::Metric::Displacement) { format!("{} {unit}", number(v)) } else { k.say(v as f64) };
        if hovered
            && !sim.playing
            && let Some(p) = resp.hover_pos()
        {
            let (o, d) = sim.view.cam.ray((p - rect.min).to_pos2(), rect.size());
            if let Some((point, v)) = f.sample(k, scale, o, d, clip) {
                label(&painter, t, p + vec2(13., 14.), &say(v), t.text);
                if resp.clicked() {
                    sim.sample = Some((point, v));
                }
            }
        }
        if let Some((point, v)) = sim.sample {
            let pin = pos2(free.center().x, foot - stage.legend - 14.);
            let text = format!("{name}  ·  {}", say(v));
            if widgets::Pill::new(&text).icon_right(icons::ARROW_UP_RIGHT).show_at(ui, pin, Align2::CENTER_CENTER).clicked() {
                let case = sim.study.current.as_ref().map(|r| format!(" in the {} case", answers::lower(&answers::case_name(&r.case)))).unwrap_or_default();
                *ask = Some(format!("Explain the {} reading of {} at ({:.2}, {:.2}, {:.2}) mm{case} and suggest improvements.", answers::lower(name), say(v), point.x, point.y, point.z));
            }
            if widgets::IconBtn::new(icons::X).size(26.).bg(t.surface).show(ui, pin + vec2(132., 0.), "clear-sample").clicked() {
                sim.sample = None;
            }
        }
    } else if let Some(b) = b {
        if hovered
            && let Some(p) = resp.hover_pos()
            && resp.clicked()
        {
            let (o, d) = sim.view.cam.ray((p - rect.min).to_pos2(), rect.size());
            sim.probe = pick(b, o, d, clip, &user_hidden);
            if let Some(slot) = sim.pick
                && let Some((i, face)) = sim.probe
                && !b.parts[i].reference
            {
                sim.edit = Some((slot, b.parts[i].face_name(face)));
                sim.picked = true;
                sim.probe = None;
            }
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
        if valid && let Some(g) = group {
            for (i, r) in reads.iter().enumerate().filter(|(i, _)| g.checks.contains(i)) {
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
                widgets::child(ui, Rect::from_center_size(pos2(free.center().x, foot - 21.), vec2((free.width() - 24.).min(390.), 42.)), "probe");
            probe.horizontal_centered(|ui| {
                if ui.button("×").clicked() {
                    sim.probe = None;
                }
                if ui
                    .add(egui::Label::new(RichText::new(&text).font(sans(12.5, 600)).color(t.accent)).sense(Sense::click()))
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    *ask = Some(format!("About the {}: ", answers::lower(&part.face_name(face))));
                }
            });
        }
    }
    if legend_k > 0. {
        legend(ui, t, sim, stage.free.with_max_y(foot), legend_k);
    }
    // Over the colours, the mesh is the one solved.
    let own = field_on && !heat;
    stage.mesh = if own { !sim.hide_mesh } else { sim.wire };
    if std::mem::take(&mut stage.press_mesh) {
        if own { sim.hide_mesh = !sim.hide_mesh } else { sim.wire = !sim.wire }
        ctx.request_repaint();
    }
    if std::mem::take(&mut stage.press_fit) {
        sim.refit = true;
        ctx.request_repaint();
    }
}

/// The legend's height, with the controls for how it bends folded, and what those take.
const LEGEND: f32 = 97.;
const CONTROLS: f32 = 45.;

/// The moment (seconds, or a share of the load) `k` of the way through what a study follows: what
/// warms does most of it at first, so that is shown slower.
fn moment(f: &field::Field, k: f32) -> f32 {
    f.lasts() * if f.kind == field::Kind::Warming { k * k } else { k }
}

/// A hole to cut, as a line round it on the side it is seen from.
fn ring(p: &egui::Painter, project: &impl Fn(Vec3) -> Option<Pos2>, eye: Vec3, h: &study::Hole, k: f32, picked: bool) {
    let way = (h.ends[0] - h.ends[1]).normalize_or(Vec3::Z);
    let mid = if way.dot(eye) >= 0. { h.ends[0] } else { h.ends[1] };
    let (s, t) = way.any_orthonormal_pair();
    let round: Option<Vec<Pos2>> = (0..48).map(|i| (i as f32 / 48. * std::f32::consts::TAU).sin_cos()).map(|(y, x)| project(mid + h.r * (x * s + y * t))).collect();
    let Some(round) = round else { return };
    p.add(Shape::convex_polygon(round.clone(), Color32::from_white_alpha(((if picked { 70. } else { 26. }) * k) as u8), Stroke::NONE));
    p.add(Shape::closed_line(round.clone(), Stroke::new(4., Color32::from_black_alpha((90. * k) as u8))));
    p.add(Shape::closed_line(round, Stroke::new(2., Color32::from_white_alpha((255. * k) as u8))));
}

/// The part of the view a mark may be in: all of it but what the card and the legend cover.
fn at_free(rect: Rect, free: Rect) -> Rect {
    Rect::from_min_max(pos2(free.left(), rect.top()), pos2(rect.right(), free.bottom()))
}

/// Point the camera: at the whole of what is shown when that changes, and at a place that was
/// picked. It glides there; a hand on the view stops it.
#[allow(clippy::too_many_arguments)]
fn aim(ui: &Ui, sim: &mut Sim, stage: &mut Stage<'_>, points: impl Fn(Vec3) -> Vec<Vec3>, size: egui::Vec2, room: Rect, below: bool, turned: bool) {
    let now = widgets::now(ui);
    if !stage.live || (!sim.refit && sim.look.is_none()) {
        return;
    }
    let mut all = sim.view.cam;
    if turned {
        all = Camera { fov: all.fov, ..Camera::iso() };
        if below {
            all.pitch = -all.pitch;
        }
    }
    // (With little room, more of it for the marks.)
    let all = fit::add(stage.fits, Fit::new(points(all.dir()), &all, size, room, if room.height() < 260. { 0.08 } else { 0.03 }, 5.));
    // The view goes where the page needs it: it is put back as Checks is left.
    let glide = |sim: &mut Sim, stage: &mut Stage<'_>, to: Camera| {
        sim.view.stop_tween();
        sim.steered = true;
        *stage.glide = Some((sim.view.cam, to, now));
        ui.ctx().request_repaint();
    };
    if std::mem::take(&mut sim.refit) {
        glide(sim, stage, all);
    }
    if let Some(near) = sim.look.take()
        && let Some(s) = sim.spots.get(sim.spot)
    {
        let mut to = stage.glide.map_or(sim.view.cam, |g| g.1);
        // Seen from its own side when it faces away.
        if s.normal.dot(to.dir()) < if near { 0.35 } else { 0.1 } {
            let d = (s.normal * 1.1 + to.dir() * 0.7).normalize_or(to.dir());
            to.yaw = d.y.atan2(d.x);
            to.pitch = d.z.clamp(-1., 1.).asin().clamp(-1.5, 1.5);
        }
        if near {
            sim.near = true;
            to.target = s.at;
            to.dist = all.dist * 0.42;
        }
        if to != sim.view.cam {
            glide(sim, stage, to);
        }
    }
}

/// Something that holds a part: its middle, and for a hole the way through it and how deep.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hold {
    mid: Vec3,
    through: Vec3,
}

impl Hold {
    /// Its middle, or the middle of the end of a hole that is toward the eye.
    fn mouth(&self, dir: Vec3) -> Vec3 {
        self.mid + self.through * self.through.dot(dir).signum()
    }
}

/// Each thing that holds a part: every hole of a set, each face of its own.
fn holds(b: &Build, c: &Case, part: &str) -> Vec<Hold> {
    let Some(p) = b.part(part) else { return Vec::new() };
    #[derive(Default)]
    struct Sum {
        mid: Vec3,
        area: f32,
        normal: Vec3,
        square: Vec3,
        ends: Option<(Vec3, Vec3)>,
    }
    // By the feature and which copy of it: a hole's bore and its countersink are one.
    let mut of: Vec<((&str, u32), Sum)> = Vec::new();
    for s in c.supports.iter().filter(|s| s.part == part) {
        for (tri, face) in p.tris.iter().zip(&p.tri_face).filter(|(_, f)| s.faces.face_of.iter().any(|x| *x as u32 == **f)) {
            let Some(f) = p.faces.get(*face as usize) else { continue };
            let key = (f.feature.as_str(), f.instance);
            let i = of.iter().position(|x| x.0 == key).unwrap_or_else(|| {
                of.push((key, Sum::default()));
                of.len() - 1
            });
            let sum = &mut of[i].1;
            let cross = (tri[1] - tri[0]).cross(tri[2] - tri[0]) / 2.;
            let area = cross.length();
            let n = cross.normalize_or_zero();
            sum.mid += (tri[0] + tri[1] + tri[2]) / 3. * area;
            sum.area += area;
            sum.normal += cross;
            sum.square += n * n * area;
            let (lo, hi) = sum.ends.unwrap_or((tri[0], tri[0]));
            sum.ends = Some(tri.iter().fold((lo, hi), |(lo, hi), v| (lo.min(*v), hi.max(*v))));
        }
    }
    let hold = |s: Sum| {
        let mid = s.mid / s.area;
        let (lo, hi) = s.ends.unwrap_or((mid, mid));
        // A bore faces every way but along its axis. (A flat face is held where it is.)
        let flat = s.normal.length() > 0.9 * s.area;
        let axis = (0..3).min_by(|a, b| s.square[*a].total_cmp(&s.square[*b])).unwrap_or(0);
        let mut through = Vec3::ZERO;
        if !flat {
            through[axis] = (hi - lo)[axis] / 2.;
        }
        Hold { mid: if flat { mid } else { (lo + hi) / 2. }, through }
    };
    of.into_iter().map(|x| x.1).filter(|s| s.area > 0.).map(hold).collect()
}

/// Whether the model is in front of a point, by more than the point's own feature is deep.
fn behind(b: &Build, cam: &Camera, at: Vec3, clip: Option<(Vec3, f32)>, hidden: &[&'static str]) -> bool {
    let dir = cam.dir();
    let size = b.parts.iter().map(|p| (p.hi - p.lo).length()).fold(0., f32::max);
    let from = at + dir * size * 3.;
    b.parts.iter().filter(|p| !hidden.contains(&p.name)).any(|p| p.tris.iter().any(|t| intersection(*t, from, -dir, clip).is_some_and(|(d, ..)| d < size * 3. - size * 0.06)))
}

/// Held here: a lock on a dark round.
fn badge(ui: &Ui, t: &Theme, at: Pos2, k: f32) {
    let p = ui.painter();
    let r = 14.5 * (0.8 + 0.2 * k);
    let sh: Vec<_> = t.shadow_sm().into_iter().map(|s| egui::Shadow { color: alpha(s.color, k), ..s }).collect();
    widgets::shadows(p, Rect::from_center_size(at, vec2(2. * r, 2. * r)), widgets::cr(r), &sh);
    p.circle(at, r, alpha(t.surface, 0.94 * k), Stroke::new(1., alpha(t.line2, k)));
    icons::paint(p, icons::LOCK, at, 14., alpha(t.text, k));
}

/// A dot on the model and its reading on a line beside it. Returns whether the reading was
/// clicked.
fn callout(ui: &mut Ui, t: &Theme, at: Pos2, text: &str, k: f32, free: Rect, taken: &[Rect]) -> bool {
    let g = widgets::galley(ui, text, sans(13., 600), alpha(t.text, k));
    let size = vec2(g.size().x + 47., 30.);
    // Up and to the right, unless that is off the view or over another mark.
    let place = |(way, up): (f32, f32)| {
        let end = at + vec2(58. * way, up);
        Rect::from_center_size(end + vec2(size.x / 2. * way, 0.), size)
    };
    let ways = [(1., -88.), (1., -44.), (-1., -88.), (1., 60.), (-1., -44.), (-1., 60.), (1., -150.), (-1., -150.)];
    let room = Rect::from_min_max(free.min + vec2(8., deck::EDGE), free.max - vec2(8., 8.));
    let clear = |w: &(f32, f32)| {
        let r = place(*w);
        room.contains_rect(r) && !taken.iter().any(|t| t.intersects(r.expand(4.)))
    };
    // It stays where it is while that will do, and glides to another.
    let id = ui.scope_id().with("callout-way");
    let kept = ui.data(|d| d.get_temp::<(f32, f32)>(id)).filter(clear);
    let (way, up) = kept.or_else(|| ways.into_iter().find(clear)).unwrap_or(ways[0]);
    ui.data_mut(|d| d.insert_temp(id, (way, up)));
    let side = widgets::tween(ui.ctx(), id.with("side"), way, 0.32, widgets::ease);
    let up = widgets::tween(ui.ctx(), id.with("up"), up, 0.32, widgets::ease);
    let elbow = at + vec2(37. * side, up) * k;
    let end = elbow + vec2(21. * side * k, 0.);
    let r = Rect::from_center_size(end + vec2(size.x / 2. * side, 0.), size);
    let p = ui.painter().clone();
    // A dark edge under the line keeps it clear of the colours.
    p.add(Shape::line(vec![at, elbow, end], Stroke::new(3., Color32::from_black_alpha((60. * k) as u8))));
    p.add(Shape::line(vec![at, elbow, end], Stroke::new(1.25, alpha(if t.dark { t.text } else { t.surface }, k))));
    p.circle(at, 5.5, alpha(hex(0x1b1c1f), k), Stroke::new(2.25, alpha(Color32::WHITE, k)));
    let sh: Vec<_> = t.shadow_sm().into_iter().map(|s| egui::Shadow { color: alpha(s.color, k), ..s }).collect();
    widgets::shadows(&p, r, widgets::cr(15.), &sh);
    widgets::backdrop_blur(&p, r, 15., 12.);
    let resp = ui.interact(r, ui.scope_id().with("callout"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let lit = widgets::hover_css(ui, &resp);
    p.rect(r, 15., alpha(lerp_color(t.raised, t.bg3, lit), k), Stroke::new(1., alpha(t.line2, k)), egui::StrokeKind::Inside);
    icons::paint(&p, icons::FOCUS, r.left_center() + vec2(18., 0.), 13.5, alpha(t.text, k));
    widgets::put(&p, r.left_center() + vec2(32., 0.), Align2::LEFT_CENTER, g);
    resp.on_hover_text("Go to it").clicked()
}

/// What the view is waiting for.
fn hint(sim: &Sim) -> Option<&'static str> {
    if sim.picking() {
        return Some("Click a face on the model");
    }
    (sim.source.is_some() && sim.study.busy()).then_some("Solving…")
}

/// The scale the colours are on: what they show, picked from a list, its ticks, and under those
/// the controls for how it bends.
fn legend(ui: &mut Ui, t: &Theme, sim: &mut Sim, free: Rect, k: f32) {
    let ctx = ui.ctx().clone();
    let id = ui.scope_id().with("legend");
    let kind = sim.study.result.as_ref().map(|f| f.kind).unwrap_or_default();
    let plays = kind.plays();
    let bends = matches!(kind, field::Kind::Stress | field::Kind::Hot | field::Kind::Holds | field::Kind::Welds);
    let more = widgets::anim(ui, id.with("bend"), bends || plays, 0.28);
    let size = vec2((free.width() - 28.).min(360.), LEGEND + CONTROLS * more);
    let card = Rect::from_min_size(pos2(free.center().x - size.x / 2., free.bottom() - size.y + 12. * (1. - k)), size);
    let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(card).id_salt("legend"));
    lui.multiply_opacity(k);
    let ui = &mut lui;
    let p = ui.painter().clone();
    widgets::card_blur(&p, card, 18., t.raised, Some(t.line), &t.shadow(), 12.);
    ui.interact(card, id.with("cover"), Sense::click_and_drag());
    let inner = card.shrink2(vec2(18., 0.));
    let y = card.top() + 27.;

    // What it shows.
    let (name, unit) = (sim.metric.name(), sim.metric.unit());
    // (Some have several things to show, others one.)
    let metrics = sim.study.result.as_ref().filter(|_| sim.metric != field::Metric::Wear).map(|f| f.metrics()).unwrap_or_default();
    let choose = metrics.len() > 1;
    sim.metric_open &= choose;
    let w = widgets::text_width(ui, name, sans(13.5, 600));
    let r = Rect::from_min_max(pos2(inner.left() - 9., y - 15.), pos2(inner.left() + 23. + w + 29., y + 15.));
    let resp = ui.interact(r, id.with("metric"), if choose { Sense::click() } else { Sense::hover() });
    if choose {
        resp.clone().on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, name));
    }
    let lit = if choose { widgets::hover_css(ui, &resp) } else { 0. };
    p.rect_filled(r, 10., alpha(t.bg2, lit.max(if sim.metric_open { 1. } else { 0. })));
    icons::paint(&p, if sim.metric == field::Metric::Temperature { icons::THERMOMETER } else { icons::LAYERS }, pos2(inner.left() + 7.5, y), 15., t.text);
    p.text(pos2(inner.left() + 23., y), Align2::LEFT_CENTER, name, sans(13.5, 600), t.text);
    if choose {
        panel::chevron(ui, t, pos2(r.right() - 15., y), sim.metric_open, lit, "metric");
    }
    if resp.clicked() {
        sim.metric_open = !sim.metric_open;
    } else if sim.metric_open && ui.input(|i| i.pointer.any_pressed()) && !ui.rect_contains_pointer(r) && !ui.rect_contains_pointer(menu_rect(card, metrics.len())) {
        sim.metric_open = false;
    }
    let button = |ui: &mut Ui, x: f32, icon: &'static str, on: bool, salt: &str, tip: &str| {
        let r = Rect::from_center_size(pos2(x, y), vec2(30., 30.));
        let resp = ui.interact(r, id.with(salt), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let lit = widgets::hover_css(ui, &resp);
        let on = widgets::anim(ui, resp.id.with("on"), on, 0.2);
        ui.painter().rect_filled(r, 10., alpha(t.bg2, lit.max(on)));
        icons::paint(ui.painter(), icon, r.center(), 15., lerp_color(t.text2, t.text, lit.max(on)));
        resp.on_hover_text(tip).clicked()
    };
    if button(ui, inner.right() - 7., icons::CROSSHAIR, false, "peak", "Go to where it is highest") {
        sim.spot = 0;
        sim.at_peaks();
        sim.look = Some(true);
    }

    // The scale. Its numbers run to a new range.
    let bar = Rect::from_min_size(pos2(inner.left(), card.top() + 52.), vec2(inner.width(), 7.));
    ramp(&p, bar);
    let (min, max) = sim.study.result.as_ref().map_or((0., 0.), |f| f.scale(sim.metric));
    let min = if min < 0.004 * max { 0. } else { min };
    let max = widgets::tween(&ctx, id.with("max"), max, 0.45, widgets::ease);
    for i in 0..5 {
        let a = i as f32 / 4.;
        let v = answers::figures((min + (max - min) * a) as f64);
        let (text, align) = match i {
            0 => (v, Align2::LEFT_TOP),
            4 => (if unit == "%" { format!("{v}%") } else { format!("{v} {unit}") }, Align2::RIGHT_TOP),
            _ => (v, Align2::CENTER_TOP),
        };
        // (The last label is longer than the others: they make room for it.)
        let x = inner.left() + a * inner.width() - if i == 3 { 8. } else { 0. };
        p.text(pos2(x, bar.bottom() + 7.), align, text, sans(11.5, 500), t.text2);
    }

    // How it bends: played, held part way, and drawn larger than it is.
    if more > 0. {
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(card).id_salt("bend"));
        b.set_clip_rect(card.intersect(ui.clip_rect()));
        b.multiply_opacity(more);
        let ui = &mut b;
        let y = card.top() + LEGEND + 20.;
        widgets::hline(ui.painter(), inner.left(), inner.right(), card.top() + LEGEND - 1., t.line);
        let play = pos2(inner.left() + 14., y);
        let start = match kind {
            k if k.swings() => "Let it swing",
            field::Kind::Warming => "Play it from the start",
            field::Kind::Bends => "Push it again",
            _ => "Bend it back and forth",
        };
        let (icon, tip) = if sim.playing { (icons::PAUSE, "Pause") } else { (icons::PLAY, start) };
        if widgets::IconBtn::new(icon).size(28.).icon_size(13.).bg(t.accent).hover_bg(t.accent_hover).color(t.on_accent).show(ui, play, "play").on_hover_text(tip).clicked() {
            sim.playing = !sim.playing;
            match kind {
                k if k.swings() => {}
                k if k.runs() => sim.fraction = if sim.fraction >= 1. { 0. } else { sim.fraction },
                _ => sim.phase = (1. - 2. * sim.fraction).acos() / std::f32::consts::TAU,
            }
        }
        let times = Rect::from_min_max(pos2(inner.right() - 52., y - 13.), pos2(inner.right(), y + 13.));
        let slider = Rect::from_min_max(pos2(play.x + 27., y - 14.), pos2(times.left() - 16., y + 14.));
        if plays && kind != field::Kind::Shakes && let Some(f) = &sim.study.result {
            // Through it, or for what swings how far it is drawn to.
            let said = match kind {
                field::Kind::Rings => sim.spots.get(sim.spot).map(|s| s.value.clone()).unwrap_or_default(),
                field::Kind::Warming => study::time(moment(f, sim.fraction) as f64),
                _ => format!("{} mm", answers::bend(f.move_of(f.peaks[1]).length() as f64)),
            };
            let g = widgets::galley(ui, said, sans(12.5, 600), t.text);
            let slider = slider.with_max_x(inner.right() - 78.);
            widgets::put(ui.painter(), pos2(inner.right(), y), Align2::RIGHT_CENTER, g);
            if kind == field::Kind::Rings {
                let mut still = false;
                track(ui, t, slider, "swing", &mut sim.amplification, 0.2, 2., &mut still).on_hover_text("How far it is drawn to swing");
            } else {
                track(ui, t, slider, "through", &mut sim.fraction, 0., 1., &mut sim.playing);
            }
        } else {
            let least = if kind.swings() { -1. } else { 0. };
            track(ui, t, slider, "deformation", &mut sim.fraction, least, 1., &mut sim.playing);
            ui.put(times, egui::DragValue::new(&mut sim.amplification).range(1.0..=1000.).speed(0.1).max_decimals(1).suffix("×")).on_hover_text("Draw the bending this many times larger");
        }
    }

    menu(ui, t, sim, card, id, &metrics);
}

/// The list of what the colours can show, over the legend.
fn menu(ui: &mut Ui, t: &Theme, sim: &mut Sim, card: Rect, id: Id, metrics: &[field::Metric]) {
    if let Some(k) = widgets::transition(&ui.ctx().clone(), id.with("menu"), sim.metric_open, 0.18, widgets::cubic_out) {
        let r = menu_rect(card, metrics.len()).translate(vec2(0., 6. * (1. - k)));
        let mut m = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("metric-menu"));
        m.multiply_opacity(k);
        let ui = &mut m;
        widgets::card_blur(ui.painter(), r, 14., t.raised, Some(t.line2), &t.shadow(), 12.);
        ui.interact(r, id.with("menu-cover"), Sense::click_and_drag());
        for (i, metric) in metrics.iter().copied().enumerate() {
            let row = Rect::from_min_size(r.min + vec2(5., 5. + 34. * i as f32), vec2(r.width() - 10., 34.));
            let resp = ui.interact(row, id.with(("metric", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let lit = widgets::hover_css(ui, &resp);
            ui.painter().rect_filled(row, 10., alpha(t.bg2, lit));
            ui.painter().text(row.left_center() + vec2(11., 0.), Align2::LEFT_CENTER, metric.name(), sans(13., 560), t.text);
            if sim.metric == metric {
                icons::paint(ui.painter(), icons::CHECK, row.right_center() - vec2(15., 0.), 14., t.text);
            }
            if resp.clicked() && sim.metric_open {
                sim.metric = metric;
                sim.sample = None;
                sim.selected = None;
                sim.metric_open = false;
            }
        }
    }
}

/// Where the legend's list opens.
fn menu_rect(card: Rect, rows: usize) -> Rect {
    let h = 10. + 34. * rows as f32;
    Rect::from_min_size(pos2(card.left(), card.top() - 8. - h), vec2(188., h))
}

/// The palette as a bar, low to high.
fn ramp(p: &egui::Painter, bar: Rect) {
    let mut mesh = Mesh::default();
    let (last, h) = (field::STOPS.len() as u32 - 1, bar.height() / 2.);
    for i in 0..=last {
        let x = i as f32 / last as f32;
        let pos = bar.left_center() + vec2(h + x * (bar.width() - 2. * h), 0.);
        let color = field::palette(x);
        mesh.colored_vertex(pos - vec2(0., h), color);
        mesh.colored_vertex(pos + vec2(0., h), color);
        if i == 0 || i == last {
            p.circle_filled(pos, h, color);
        }
        if i > 0 {
            let j = i * 2;
            mesh.add_triangle(j - 2, j - 1, j);
            mesh.add_triangle(j, j - 1, j + 1);
        }
    }
    p.add(Shape::mesh(mesh));
}

pub(crate) fn track(ui: &mut Ui, t: &Theme, r: Rect, id: &str, value: &mut f32, min: f32, max: f32, playing: &mut bool) -> egui::Response {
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
    p.line_segment([r.left_center(), thumb], Stroke::new(5., t.slider));
    p.circle(thumb, 7., t.surface, Stroke::new(2., t.slider));
    let percent = (*value - min) / (max - min) * 100.;
    drag.on_hover_text(format!("{percent:.0}%"))
}

/// Under the switch, at `y`: what the view waits for, for as long as it does.
pub(super) fn waits(ui: &mut Ui, x: f32, y: f32, sim: &Sim, t: &Theme) {
    let hint = hint(sim);
    let id = ui.scope_id().with("sim-hint");
    let last = ui.data_mut(|d| {
        if let Some(h) = hint {
            d.insert_temp(id, h);
        }
        d.get_temp::<&'static str>(id)
    });
    if let Some(k) = widgets::transition(ui.ctx(), id, hint.is_some(), 0.2, widgets::cubic_out)
        && let Some(said) = last
    {
        let busy = said.ends_with('…');
        let g = widgets::galley(ui, said, sans(12.5, 560), alpha(t.text, k));
        let w = g.size().x + if busy { 46. } else { 28. };
        let r = Rect::from_min_size(pos2(x - w / 2., y - 5. * (1. - k)), vec2(w, 34.));
        let p = ui.painter().clone();
        let sh: Vec<_> = t.shadow_sm().into_iter().map(|s| egui::Shadow { color: alpha(s.color, k), ..s }).collect();
        widgets::shadows(&p, r, widgets::cr(17.), &sh);
        p.rect_filled(r, 17., alpha(t.raised, k));
        if busy {
            widgets::spinner(ui, r.left_center() + vec2(18., 0.), 13., alpha(t.text2, k));
        }
        widgets::put(&p, r.right_center() - vec2(14., 0.), Align2::RIGHT_CENTER, g);
    }
}

fn pick(b: &Build, o: Vec3, d: Vec3, clip: Option<(Vec3, f32)>, hidden: &[&'static str]) -> Option<(usize, u32)> {
    let mut best = None;
    let mut nearest = f32::INFINITY;
    for (i, p) in b.parts.iter().enumerate().filter(|(_, p)| !hidden.contains(&p.name)) {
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
    let d = (to - from).normalized();
    p.line_segment([from, to - d * 9.], Stroke::new(w, col));
    let n = vec2(-d.y, d.x);
    p.add(Shape::convex_polygon(vec![to, to - d * 11.0 + n * 5.5, to - d * 11.0 - n * 5.5], col, Stroke::NONE));
}

fn label(p: &egui::Painter, t: &Theme, at: Pos2, text: &str, col: Color32) {
    let g = p.layout_no_wrap(text.into(), sans(11.5, 600), col);
    let size = g.size() + vec2(18., 10.);
    let bounds = p.clip_rect().shrink(6.);
    let r = Rect::from_min_size(at.min(bounds.max - size).max(bounds.min), size);
    widgets::shadows(p, r, widgets::cr(10.), &t.shadow_sm());
    p.rect(r, 10., t.surface, Stroke::new(1., t.line), egui::StrokeKind::Inside);
    p.galley(r.min + vec2(9., 5.), g, col);
}
