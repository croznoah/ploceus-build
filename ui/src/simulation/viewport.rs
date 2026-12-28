//! The model on Checks: as it is on the other modes of the Model tab, and drawn over that, so the
//! one goes into the other. What is stressed is in colour (the parts turn gray for it), with the
//! load, what holds it and the place picked marked over it, and the scale those colours are on.
use super::*;
use crate::model_view::PEACH;
use crate::slider;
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
    let on_strength = sim.page.group() == Some(answers::Group::Strength);
    let heat = matches!(sim.source, Some(Source::Heat(..)));
    let kind = sim.study.result.as_ref().map(|f| f.kind).unwrap_or_default();
    // Several parts in one picture, not one on its own.
    let many = heat || sim.study.result.as_ref().is_some_and(|f| !f.parts.is_empty());
    // (Away from the strength page the colours are all there is to see: a check opened there leaves them.)
    let plain = sim.selected.is_none() || !on_strength;
    let field_on = valid && sim.source.is_some() && sim.study.result.as_ref().is_some_and(|f| sim.metric != field::Metric::Wear || f.worn()) && plain && !sim.picking() && together;
    let group = frame.here;
    let one = sim.page.part().filter(|p| !p.is_empty());
    let ctx = ui.ctx().clone();
    // The model's own part of the view: beside the card, and over the scale (with the tools under it).
    let has_legend = field_on && stage.free.width() > 218. && stage.free.height() > 330.;
    let legend_k = widgets::tween(&ctx, id.with("legend"), if has_legend { 1. } else { 0. }, 0.34, widgets::ease);
    // The part's page of how it moves has it moved, and a player for that in the scale's place.
    let moves = valid && sim.moving.of.is_some() && !sim.moving.joint.is_empty();
    // The same for what it is asked to stand up to.
    let stands = valid && sim.standing.up();
    let wets = valid && sim.wet.up();
    let moved = moves || stands || wets;
    let has_player = moved && stage.free.width() > 218. && stage.free.height() > 330.;
    let player_k = widgets::tween(&ctx, id.with("player"), if has_player { 1. } else { 0. }, 0.34, widgets::ease);
    let more = kind.plays() || matches!(kind, field::Kind::Stress | field::Kind::Hot | field::Kind::Holds | field::Kind::Welds);
    stage.legend = if has_legend { LEGEND + if more { CONTROLS } else { 0. } } else if has_player { PLAYER } else { 0. };
    // (Off the page it goes back to where it is built.)
    let mk = widgets::tween(&ctx, id.with("moved"), if moves { 1. } else { 0. }, 0.36, widgets::cubic_in_out);
    let sk = widgets::tween(&ctx, id.with("stood"), if stands { 1. } else { 0. }, 0.36, widgets::cubic_in_out);
    let mut poses = b.filter(|_| mk > 0. && !sim.moving.joint.is_empty()).map(|b| crate::moving::poses(b, &sim.moving.values(b, sim.moving.at, mk))).unwrap_or_default();
    // (One that is only let go has nothing to be put back from.)
    let shown = if valid && sim.standing.here() && !stands { 1. } else { sk };
    if shown > 0. {
        let own = sim.standing.poses(shown);
        poses.retain(|p| !own.iter().any(|o| o.0 == p.0));
        poses.extend(own.into_iter().filter(|o| b.is_some_and(|b| b.part(o.0).is_some())));
    }
    // (Nor has what is only filled, unless it is asked of it posed.)
    let wk = widgets::tween(&ctx, id.with("wet"), if valid && sim.wet.now().is_some() { 1. } else { 0. }, 0.36, widgets::ease);
    let wet = sim.wet.now().filter(|_| valid);
    if let Some(n) = &wet {
        poses.push(n.pose(wk));
    }
    let posed = |name: &str| poses.iter().find(|p| p.0 == name).map_or((glam::Quat::IDENTITY, Vec3::ZERO), |p| (p.1, p.2));
    let free = stage.free.with_max_y(stage.free.max.y - stage.low);
    // What is over the foot of the view ends here.
    let foot = stage.foot;
    let focus_part = frame.parts.first().copied().filter(|_| field_on && !many);
    // What the page is about is seen from close up.
    let mut framed: Vec<&str> = focus_part.map_or_else(|| frame.focus.to_vec(), |p| vec![p]);
    // (And what it stands with.)
    if stands && let Some(n) = &sim.standing.now {
        framed = n.stand.parts.clone();
    }
    if valid && sim.standing.here() {
        framed.extend(sim.standing.with.iter());
    }
    if sim.framed != framed && b.is_some_and(|b| b.parts.len() > 1) {
        sim.refit = true;
    }
    sim.framed = framed;
    let framed = sim.framed.clone();
    let within = |name: &str| framed.is_empty() || framed.contains(&name);
    // Undersides that need support cannot be seen from above: look from below on that page.
    let below = sim.page.group() == Some(answers::Group::Printability) && frame.build.prints.iter().any(|p| Some(p.part.as_str()) == one && !p.analysis.issues.is_empty());
    // So does a weld under what it holds up.
    let below = below || valid && kind == field::Kind::Welds && sim.spots.first().is_some_and(|s| s.normal.z < -0.3);
    let turned = sim.below != below;
    sim.below = below;
    sim.refit |= turned;
    let making = valid && one.is_some() && sim.page.group() == Some(answers::Group::Making);
    let made = sim.lit.get(sim.spot).filter(|_| making && !sim.spots.is_empty()).cloned();
    let made = made.as_ref();
    // The parts turn gray first (the others go, when it is about one), then the colours come in
    // over the plain shape, which bends as they do; and back the same way.
    let solved = valid && sim.study.result.is_some();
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
    opts.clip = opts.clip.or(sim.cut.filter(|_| plain && valid));
    // (It comes on as the page does, as the paths of Motion do.)
    opts.wire = widgets::tween(&ctx, id.with("wire"), if sim.bare { 0. } else { 1. }, 0.24, widgets::ease);
    for (name, q, at) in &poses {
        opts.rotations.push((name, *q));
        opts.offsets.push((name, *at));
    }
    opts.edges = if drawn { many || kind == field::Kind::Spares } else { opts.edges };
    opts.light_below = below;
    // (What is bought is drawn faint, but here it is what moves.)
    opts.opaque_refs |= moved || wet.is_some() || valid && sim.standing.here();
    opts.field_in = bloom;
    opts.field_mesh = widgets::tween(&ctx, id.with("mesh"), if if heat { !sim.bare } else { sim.meshed() } { 0.5 } else { 0. }, 0.24, widgets::ease);
    // What shuts the place picked in is seen through; picked itself, it shows its colours.
    if field_on && many && let Some(f) = &mut sim.study.result {
        let mut round = sim.spots.get(sim.spot).map(|p| p.hides.clone()).unwrap_or_default();
        // (Of one part's heat, all but that part is. Of its welds, all but what they join.)
        if (heat || kind == field::Kind::Welds) && !framed.is_empty() {
            round = f.parts.iter().map(|p| p.name).filter(|n| !within(n)).collect();
        }
        // (Nor are the others where the page is about how strong its own part is.)
        if kind == field::Kind::Holds && !sim.joined.both {
            round = f.parts.iter().map(|p| p.name).filter(|n| Some(*n) != one).collect();
        }
        f.veil(&round);
    }
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    let mut bent = None;
    // The part and face under the pointer.
    let mut over = None;
    if let Some(b) = b {
        for p in &b.parts {
            if within(p.name) {
                lo = lo.min(p.lo);
                hi = hi.max(p.hi);
            }
            let focus = valid && one.is_none() && sim.near_part == Some(p.name);
            // (On a design of one part it would say nothing about where.)
            let failed = valid
                && one.is_none()
                && b.parts.iter().filter(|p| !p.reference).count() > 1
                && reads.iter().zip(&b.checks).enumerate().any(|(i, (r, c))| {
                    r.part == Some(p.name) && c.pass == Some(false) && group.is_none_or(|g| g.checks.contains(&i))
                });
            let faint = sim.study.result.as_ref().filter(|_| drawn).and_then(|f| {
                let (lo, hi) = f.scale(sim.metric);
                f.veiled(p.name).map(|w| if w.mean.is_nan() { GRAY } else { field::palette((w.mean - lo) / (hi - lo)) })
            });
            // (What the page is not about stands aside, and is gone while colours show.)
            let aside = widgets::tween(&ctx, id.with(("aside", p.name)), if valid && !within(p.name) { 1. } else { 0. }, 0.3, widgets::ease);
            // (Of a movement, what it moves among stays in sight.)
            let mut seen = 1. - if moves { 0.8 } else { 0.95 } * aside;
            if faint.is_some() {
                seen = seen.min(1. - 0.84 * bloom);
            } else if gray > 0. && sim.only.is_some_and(|n| n != p.name) {
                seen = seen.min(1. - gray);
            }
            let deep = wet.as_ref().is_some_and(|n| n.deep()) && within(p.name);
            let inside = widgets::tween(&ctx, id.with(("inside", p.name)), if deep { 0.5 } else if moves && sim.moving.inside && within(p.name) { 0.6 } else { 0. }, 0.3, widgets::ease);
            seen = seen.min(1. - inside);
            if seen < 1. {
                opts.opacity.insert(0, (p.name, seen));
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
            for print in b.prints.iter().filter(|p| Some(p.part.as_str()) == one) {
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
        if !field_on
            && poses.is_empty()
            && resp.hovered()
            && !resp.dragged()
            && let Some(pos) = resp.hover_pos()
        {
            // (What stands aside is not there to click.)
            let past: Vec<&'static str> = b.parts.iter().map(|p| p.name).filter(|n| user_hidden.contains(n) || !sim.picking() && valid && !within(n)).collect();
            let (o, d) = sim.view.cam.ray((pos - rect.min).to_pos2(), rect.size());
            over = pick(b, o, d, opts.clip, &past);
        }
        if sim.picking() {
            opts.highlights.extend(over.map(|(i, f)| (b.parts[i].name, f, t.accent, 0.3)));
        }
        let lit = over.map(|(i, _)| b.parts[i].name).filter(|n| !sim.picking() && Some(*n) != one);
        for p in &b.parts {
            let k = widgets::tween(&ctx, id.with(("over", p.name)), if lit == Some(p.name) { 0.5 } else { 0. }, 0.12, widgets::ease);
            if k > 0. {
                opts.glows.push((p.name, (0..p.faces.len() as u32).collect(), PEACH, k));
            }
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
            field::Kind::Spares => {
                let most = f.takes() as f32;
                f.take(sim.gone * most);
            }
            _ => {}
        }
    }
    let scale = if kind.runs() { 1. } else { sim.fraction } * sim.amplification * bloom;
    let clip = opts.clip;
    // (What is seen through, or not there, hides nothing of a way.)
    let mut clear: Vec<&'static str> = opts.opacity.iter().filter(|o| o.1 < 0.6).map(|o| o.0).collect();
    clear.extend(opts.hidden.iter().copied());
    if let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.as_ref()) {
        if drawn && let Some(f) = &mut sim.study.result {
            opts.field = Some((f.surface(&rs.device, k), scale));
        }
        if let Some(b) = b.filter(|_| valid) {
            opts.water = sim.wet.surface(&rs.device, b, wk * near);
        }
        if lo.is_finite() && lo != hi {
            // (Into the room there will be, once the scale is there.)
            let room = deck::room(stage.settled, stage.takes()).translate(-rect.min.to_vec2());
            // (What is drawn bent or grown is there as well as what it was.)
            let way = sim.moving.way();
            let tried = sim.standing.now.clone();
            let points = |dir: Vec3| -> Vec<Vec3> {
                if let Some(b) = b.filter(|_| moves) {
                    return motion::reach(b, &way, &within, dir);
                }
                if let Some((b, n)) = b.zip(wet.as_ref()) {
                    return n.all(b, dir);
                }
                if let Some((b, n)) = b.zip(tried.as_ref()).filter(|_| stands) {
                    return n.all(b, dir);
                }
                let own = b.iter().flat_map(|b| &b.parts).filter(|p| within(p.name));
                own.flat_map(|p| crate::assemble::plan::extremes(p, dir)).chain(bent.into_iter().flat_map(|(lo, hi)| fit::corners(lo, hi))).collect()
            };
            // What may be in the way of a place that is gone to.
            let solid = (sim.look.is_some() && stage.live).then(|| {
                let bent = if kind.runs() { 1. } else if kind.swings() { 0. } else if sim.playing { 0.5 } else { sim.fraction } * sim.amplification;
                let mut tris: Vec<_> = sim.study.result.iter().filter(|_| field_on).flat_map(|f| f.drawn(k, bent)).collect();
                let there = |p: &&crate::real::Part| {
                    let shown = opts.opacity.iter().find(|o| o.0 == p.name).is_none_or(|o| o.1 > 0.5);
                    // (Of one part's colours the others are gone, though they may still be going.)
                    !p.reference && within(p.name) && shown && !(field_on && (!many || sim.study.result.as_ref().is_some_and(|f| f.parts.iter().any(|w| w.name == p.name))))
                };
                // (Of a movement, as it is where it is going.)
                let goal = b.filter(|_| moves).map(|b| sim.moving.values(b, sim.moving.clear_of(b), 1.));
                tris.extend(b.iter().flat_map(|b| &b.parts).filter(there).filter(|p| !user_hidden.contains(&p.name)).flat_map(|p| {
                    let (q, at) = b.zip(goal.as_ref()).map_or((glam::Quat::IDENTITY, Vec3::ZERO), |(b, v)| crate::moving::pose(b, p.name, v));
                    p.tris.iter().map(move |t| t.map(|v| q * v + at))
                }));
                (sight::Solid::new(tris, stage.base.clip), if field_on { bent } else { 0. })
            });
            aim(ui, sim, stage, points, rect.size(), room, below, turned, solid);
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
    // The marks are not on parts that are still on their way.
    ui.multiply_opacity(near);
    let painter = ui.painter().clone();
    let project = |p: Vec3| sim.view.cam.project(p, rect.size()).map(|s| rect.min + s.to_vec2()).filter(|_| clip.is_none_or(|(n, d)| n.dot(p) <= d));
    // The size whose card is pointed at, of the part the page is about or of all that is made.
    if let Some(b) = b.filter(|_| valid && sim.page.group() == Some(answers::Group::Size)) {
        let mut made: Vec<_> = b.parts.iter().filter(|p| !p.reference).collect();
        if made.len() > 1 && one.is_some() {
            made.retain(|p| Some(p.name) == one);
        }
        let (lo, hi) = made.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p.lo), hi.max(p.hi)));
        let said = answers::sides(&made);
        let (is, was, since, held) = sim.sizes.at(widgets::now(ui));
        stage.look = is.filter(|_| stage.live && lo.is_finite()).map(|way| (way, lo, hi));
        let turn = widgets::play(&ctx, since, 0., 0.18, widgets::ease);
        // (One left half way goes from there.)
        for (way, k, run) in [(was, 1. - turn, (held as f32 / 0.6).min(1.)), (is, turn, (widgets::elapsed(&ctx, since) / 0.6).clamp(0., 1.))] {
            if let Some(way) = way.filter(|_| k > 0. && lo.is_finite()) {
                if run < 1. {
                    ctx.request_repaint();
                }
                crate::model_view::measure::draw_side(ui, t, rect, &sim.view.cam, (lo, hi), way, &said[way].1, k, widgets::cubic_in_out(run));
            }
        }
    }
    let hovered = resp.hovered() && !resp.dragged();
    if hovered {
        ui.ctx().set_cursor_icon(if sim.picking() { CursorIcon::Crosshair } else if b.zip(over).is_some_and(|(b, (i, _))| Some(b.parts[i].name) != one) { CursorIcon::PointingHand } else { CursorIcon::Grab });
    }
    if resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    let loaded = matches!(sim.source, Some(Source::Load(..) | Source::Wear(_) | Source::Study(_)));
    let marks = loaded && valid && plain;
    let show = |key: &str, on: bool| widgets::tween(&ctx, id.with(("mark", key)), if marks && on { 1. } else { 0. }, 0.24, widgets::ease);
    // Where marks are, for the reading to keep clear of.
    let mut taken: Vec<Rect> = vec![crate::model_view::cube_at(rect)];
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
        for (key, h) in &sim.held {
            let k = show(key, !sim.hidden.contains(key));
            if k <= 0. {
                continue;
            }
            let at = h.mouth(sim.view.cam.dir());
            let Some(pt) = project(at).filter(|p| rect.contains(*p)) else { continue };
            let dim = if behind(b, &sim.view.cam, at, clip, &user_hidden) { 0.5 } else { 1. };
            taken.push(Rect::from_center_size(pt, vec2(34., 34.)));
            badge(ui, t, icons::LOCK, pt, k * dim);
        }
        // (How it swings by itself is a matter of what rides on it, not of what pushes.)
        let seen = |l: &ploceus_eval::loads::Load| kind != field::Kind::Rings || l.weight;
        let pushes = c.loads.iter().filter(|l| l.kind != ploceus_eval::loads::LoadKind::Torque);
        for ((p, d, _), l) in load.arrows.iter().zip(pushes).filter(|(_, l)| frame.parts.contains(&l.part.as_str())) {
            let key = key(&l.part, &l.text);
            let k = show(&key, !sim.hidden.contains(&key) && seen(l));
            if k <= 0. {
                continue;
            }
            // (It goes with what it pushes.)
            let gone = sim.study.result.as_ref().filter(|_| field_on && kind.plays()).map(|f| f.move_near(*p) * scale).unwrap_or_default();
            let Some(tip) = project(*p + gone) else { continue };
            let back = sim.view.cam.project(*p + gone - *d, rect.size()).map(|a| (rect.min + a.to_vec2() - tip).normalized()).unwrap_or(vec2(0., -1.));
            // It comes down onto the face as it shows.
            let tip = tip + back * (5. + 10. * (1. - k));
            // (As long as the parts are large, to come out from over them.)
            let g = widgets::galley(ui, answers::amount(l), sans(13., 600), alpha(t.text, k));
            let away = back * (11. + g.size().x / 2. * back.x.abs());
            let long = (rect.size().min_elem() * 0.23).clamp(64., 136.);
            let tail = tip + back * long.min(room(tip + away, back, g.size(), rect.shrink(8.))).max(24.);
            arrow(&painter, tail, tip, alpha(t.text, k), 2.);
            taken.push(Rect::from_two_pos(tail, tip).expand(9.));
            taken.push(Rect::from_center_size(tail + away, g.size() + vec2(12., 8.)));
            widgets::put(&painter, tail + away, Align2::CENTER_CENTER, g);
        }
        // (A twist has no way to come from: a mark where it is.)
        for l in c.loads.iter().filter(|l| l.kind == ploceus_eval::loads::LoadKind::Torque && !l.of_height && frame.parts.contains(&l.part.as_str())) {
            let key = key(&l.part, &l.text);
            let k = show(&key, !sim.hidden.contains(&key) && seen(l));
            let at = Vec3::new(l.point.x as f32, l.point.y as f32, l.point.z as f32);
            let Some(pt) = project(at).filter(|p| k > 0. && rect.contains(*p)) else { continue };
            let g = widgets::galley(ui, answers::amount(l), sans(13., 600), alpha(t.text, k));
            badge(ui, t, icons::ROTATE_CW, pt, k);
            let said = pt - vec2(0., 27.);
            taken.extend([Rect::from_center_size(pt, vec2(34., 34.)), Rect::from_center_size(said, g.size() + vec2(12., 8.))]);
            widgets::put(&painter, said, Align2::CENTER_CENTER, g);
        }
    }
    // The holes to cut. (They go as the slider takes it away: that is another shape.)
    let whole = widgets::tween(&ctx, id.with("whole"), if sim.gone > 0. { 0. } else { 1. }, 0.2, widgets::ease);
    if field_on && whole > 0. && let Some(told) = sim.study.result.as_ref().and_then(|f| f.told.as_ref()) {
        for (i, h) in told.holes.iter().enumerate() {
            ring(&painter, &project, sim.view.cam.dir(), h, bloom * whole, i == sim.spot);
        }
    }
    // The way what is moved goes, and where it runs into something.
    if let Some(b) = b.filter(|_| moves) {
        motion::draw(&painter, &project, b, sim, clip, &clear, mk);
    }
    if valid && shown > 0. {
        taken.extend(stability::draw(ui, t, sim, &project, sim.view.cam.eye(), shown));
    }
    // The place picked, with what was read there; or that of a warning.
    let mut fault = sim.fault.as_ref().filter(|_| valid && !sim.picking()).map(|f| (f.at, Vec3::ZERO, f.name.clone()));
    if let (Some(f), Some((_, moved, _))) = (&sim.fault, &mut fault) {
        let points: Vec<Vec3> = f.line.iter().flat_map(|e| e.ends).chain([f.at]).collect();
        let field = sim.study.result.as_mut().filter(|_| field_on);
        let moves: Vec<Vec3> = field.map(|x| x.moves_at(f.diag, &points)).filter(|m| m.len() == points.len()).unwrap_or_else(|| vec![Vec3::ZERO; points.len()]);
        *moved = moves[points.len() - 1] * scale;
        let k = widgets::tween(&ctx, id.with(("fault", f.diag)), 1., 0.3, widgets::ease);
        edge(&painter, &project, sim.view.cam.dir(), &f.line, |i| points[i] + moves[i] * scale, k);
        // (Its name stays off it.)
        for i in 0..f.line.len() {
            let ends = [2 * i, 2 * i + 1].map(|i| points[i] + moves[i] * scale);
            taken.extend((0..=8).filter_map(|s| project(ends[0].lerp(ends[1], s as f32 / 8.))).map(|p| Rect::from_center_size(p, vec2(6., 6.))));
        }
    }
    let marked = fault.is_some() || sim.gone <= 0. && (sim.selected.is_none() || field_on) && !sim.picking() && (field_on || making || moved || wet.is_some() || valid && sim.standing.here() || (sim.below && valid));
    let place = if fault.is_some() {
        fault
    } else if field_on && k == field::Metric::Displacement {
        sim.study.result.as_ref().map(|f| (f.peak(1, 0.), f.peak(1, scale) - f.peak(1, 0.), format!("{} mm", answers::figures(f.range[1].1 as f64))))
    } else {
        sim.spots.get(sim.spot).map(|s| {
            let moved = sim.study.result.as_ref().filter(|_| field_on).and_then(|f| s.node.map(|n| f.move_of(n) * scale)).unwrap_or_default();
            (s.at, moved, if making || s.value.is_empty() { s.name.clone() } else { s.value.clone() })
        })
    };
    let ck = widgets::tween(&ctx, id.with("callout"), if marked && place.is_some() { 1. } else { 0. }, 0.3, widgets::ease);
    let mut go = false;
    // The part clicked.
    let mut clicked = None;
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
        let text = if making { text } else { widgets::counted(&ctx, id.with("callout-figure"), &text) };
        if let Some(pt) = project(here + moved).filter(|p| at_free(rect, free).contains(*p)) {
            // (Turned away from by hand, it is seen to be behind what is in front of it.)
            let at = here + moved;
            let eye = sim.view.cam.eye();
            let skin = 0.004 * eye.distance(at);
            let covered = match &sim.study.result {
                Some(f) if field_on => sight::between(f.drawn(k, scale), at, eye, skin, clip),
                _ => b.is_some_and(|b| b.parts.iter().filter(|p| !p.reference && within(p.name) && !user_hidden.contains(&p.name)).any(|p| {
                    let (q, off) = posed(p.name);
                    sight::between(p.tris.iter().map(|t| t.map(|v| q * v + off)), at, eye, skin, clip)
                })),
            };
            let seen = widgets::tween(&ctx, id.with("callout-seen"), if covered { 0.3 } else { 1. }, 0.16, widgets::ease);
            go = callout(ui, t, pt, &text, ck, seen, at_free(rect, free), &taken);
        }
    }
    if go {
        sim.look = Some(true);
    }
    if field_on && let Some(f) = &sim.study.result {
        let (name, unit) = match k {
            field::Metric::Stress | field::Metric::Displacement => field::METRICS[(k == field::Metric::Displacement) as usize],
            _ => (sim.called(k), k.unit()),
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
        if resp.clicked()
            && let Some((i, face)) = over
        {
            let part = &b.parts[i];
            if !sim.picking() {
                clicked = Some(part.name).filter(|n| Some(*n) != one);
            } else if let Some(f) = part.faces.get(face as usize)
                && part.made_here()
                && !f.feature.is_empty()
            {
                sim.form.part = part.name.into();
                sim.form.at = format!("{}.{}", part.name, f.feature);
                sim.form.picking = false;
            }
        }
        if valid && let Some(g) = group.filter(|g| !matches!(g.group, answers::Group::Stability | answers::Group::Water)) {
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
                    clicked = None;
                }
            }
        }
    }
    if player_k > 0. && let Some(b) = b {
        let free = stage.free.with_max_y(foot);
        if stands { stability::player(ui, t, sim, free, player_k) } else if wets { water::player(ui, t, sim, free, player_k) } else { player(ui, t, sim, b, free, player_k) }
    }
    if legend_k > 0. {
        legend(ui, t, sim, stage.free.with_max_y(foot), legend_k);
    }
    stage.solving = !sim.picking() && sim.source.is_some() && sim.study.busy();
    // Over the colours, the mesh is the one solved.
    let own = field_on && !heat;
    stage.mesh = if own { sim.meshed() } else { !sim.bare };
    if std::mem::take(&mut stage.press_mesh) || field_on && std::mem::take(&mut sim.wants_mesh) {
        sim.show_mesh(!stage.mesh);
        ctx.request_repaint();
    }
    if std::mem::take(&mut stage.press_fit) {
        sim.refit = true;
        ctx.request_repaint();
    }
    // A click on a part opens it: what the check found of it, else the part itself.
    if let Some(part) = clicked {
        let now = widgets::now(ui);
        match sim.page.group().filter(|g| frame.found.iter().any(|f| f.group == *g && f.part(part).is_some())) {
            Some(g) => sim.go(Page::Part(g, part), now),
            None => app.editor.model.open_part(rect, part, now),
        }
        ctx.request_repaint();
    }
}

/// The legend's height, with the controls for how it bends folded, and what those take.
const LEGEND: f32 = 97.;
const CONTROLS: f32 = 45.;

/// The player's height.
const PLAYER: f32 = 52.;

/// What a player has: `at` of the way (0..1), what that is, and the room for saying it.
pub(super) struct Player<'a> {
    pub playing: bool,
    pub tip: &'static str,
    pub said: String,
    /// It is where something is wrong.
    pub warn: bool,
    pub room: f32,
    pub at: f32,
    pub look: slider::Look<'a>,
}

/// What was done to it: play or pause, and where it was put.
pub(super) struct Played {
    pub pressed: bool,
    pub moved: Option<f32>,
}

pub(super) fn playing(ui: &mut Ui, t: &Theme, free: Rect, k: f32, on: Player<'_>) -> Played {
    let id = ui.scope_id().with("player");
    let size = vec2((free.width() - 28.).min(360.), PLAYER);
    let card = Rect::from_min_size(pos2(free.center().x - size.x / 2., free.bottom() - size.y + 12. * (1. - k)), size);
    let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(card).id_salt("player"));
    lui.multiply_opacity(k);
    let ui = &mut lui;
    widgets::card_blur(&ui.painter().clone(), card, 18., t.raised, Some(t.line), &t.shadow(), 12.);
    ui.interact(card, id.with("cover"), Sense::click_and_drag());
    let y = card.center().y;
    let play = pos2(card.left() + 26., y);
    let (icon, tip) = if on.playing { (icons::PAUSE, "Pause") } else { (icons::PLAY, on.tip) };
    let pressed = widgets::IconBtn::new(icon).size(30.).icon_size(13.).bg(t.accent).hover_bg(t.accent_hover).color(t.on_accent).show(ui, play, "play").on_hover_text(tip).clicked();
    let ink = widgets::tween_color(ui.ctx(), id.with("value"), if on.warn { parts::said(t, tested::How::Close) } else { t.text }, 0.15, widgets::css_ease);
    ui.painter().text(pos2(card.right() - 18., y), Align2::RIGHT_CENTER, on.said, sans(13., 600), ink);
    let slide = Rect::from_min_max(pos2(play.x + 26., y - 14.), pos2(card.right() - on.room, y + 14.));
    let mut at = on.at;
    let moved = slider::show(ui, slide, id.with("slider"), &mut at, &on.look).changed().then_some(at);
    Played { pressed, moved }
}

/// What is moved, played or put anywhere in its range, with where it runs into something marked.
fn player(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, free: Rect, k: f32) {
    let Some(i) = b.inputs.iter().find(|i| i.part == sim.moving.joint) else { return };
    let slides = b.joints.iter().any(|j| j.part == i.part && j.kind == ploceus_eval::motion::JointKind::Slide);
    let steps = sim.moving.order.len();
    let (lo, hi) = sim.moving.range(i);
    let v = if i.endless && steps == 0 { sim.moving.at.rem_euclid(360.) } else { sim.moving.at };
    let share = |v: f32| ((v - lo) / (hi - lo).max(1e-6)).clamp(0., 1.);
    let marks: Vec<(f32, f32)> = sim.moving.hits().map(|h| (share(h.from), share(h.to))).collect();
    let warn = sim.moving.hits().any(|h| v >= h.from - 1e-3 && v <= h.to + 1e-3);
    let said = if steps > 0 { format!("Step {} of {steps}", (v.floor() as usize + 1).min(steps)) } else { tested::turned(v as f64, slides) };
    let look = slider::Look { marks: &marks, mark: slider::AMBER, free: (!marks.is_empty()).then_some((share(crate::moving::rest(i)), t.ok)), ..Default::default() };
    let got = playing(ui, t, free, k, Player { playing: sim.moving.playing, tip: "Move it", said, warn, room: if steps > 0 { 102. } else { 78. }, at: share(v), look });
    if got.pressed {
        let on = !sim.moving.playing;
        sim.moving.play(on);
        ui.ctx().request_repaint();
    }
    if let Some(at) = got.moved {
        sim.moving.set(lo + (hi - lo) * at);
    }
}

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

/// A sharp inside edge, faint where the part is in front of it: that is where one of its two faces
/// looks away.
fn edge(p: &egui::Painter, project: &impl Fn(Vec3) -> Option<Pos2>, eye: Vec3, line: &[field::Inside], at: impl Fn(usize) -> Vec3, k: f32) {
    for (wide, ink) in [(6., Color32::BLACK), (3., Color32::WHITE)] {
        for (i, e) in line.iter().enumerate() {
            let (Some(a), Some(b)) = (project(at(2 * i)), project(at(2 * i + 1))) else { continue };
            let seen = e.normals.iter().all(|n| n.dot(eye) > 0.);
            let k = k * if seen { 1. } else { 0.35 } * if ink == Color32::BLACK { 0.45 } else { 1. };
            p.line_segment([a, b], Stroke::new(wide, alpha(ink, k)));
        }
    }
}

/// The part of the view a mark may be in: all of it but what the card and the legend cover.
fn at_free(rect: Rect, free: Rect) -> Rect {
    Rect::from_min_max(pos2(free.left(), rect.top()), pos2(rect.right(), free.bottom()))
}

/// Point the camera: at the whole of what is shown when that changes, and at a place that was
/// picked, from where nothing is in front of it. It glides there; a hand on the view stops it.
#[allow(clippy::too_many_arguments)]
fn aim(ui: &Ui, sim: &mut Sim, stage: &mut Stage<'_>, points: impl Fn(Vec3) -> Vec<Vec3>, size: egui::Vec2, room: Rect, below: bool, turned: bool, solid: Option<(sight::Solid, f32)>) {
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
        sim.cut = None;
        glide(sim, stage, all);
    }
    if let Some(near) = sim.look.take()
        && let Some((solid, bent)) = solid
        && let Some((at, normal)) = match &sim.study.result {
            _ if let Some(f) = &sim.fault => Some((f.at + sim.study.result.as_ref().map(|r| r.move_near(f.at) * bent).unwrap_or_default(), f.normal)),
            // (What the view marks then is where it moves most.)
            Some(f) if sim.metric == field::Metric::Displacement => Some((f.peak(1, bent), study::normal(f, f.peaks[1]))),
            f => sim.spots.get(sim.spot).map(|s| (s.at + f.as_ref().and_then(|f| s.node.map(|n| f.move_of(n) * bent)).unwrap_or_default(), s.normal)),
        }
    {
        let from = stage.glide.map_or(sim.view.cam, |g| g.1);
        let round = 0.13 * all.dist * NEAR * (all.fov / 32.);
        // (A gap is seen from its side, where the parts stand apart: from over it, it is a line.)
        let from_gaps = sim.joined.gaps.or_else(|| Some(sim.study.result.as_ref()?.told.as_ref()?.held.as_ref()?.used.len()));
        let holds = sim.study.result.as_ref().is_some_and(|f| f.kind == field::Kind::Holds);
        let gap = holds && sim.fault.is_none() && sim.metric != field::Metric::Displacement && from_gaps.is_some_and(|n| sim.spot >= n) && normal != Vec3::ZERO;
        let shown = || from.project(at, size).is_some_and(|p| room.contains(p)) && normal.dot((from.eye() - at).normalize_or_zero()) > if gap { 0.9 } else { 0.1 } && !solid.covers(at, from.eye(), round * 0.05);
        // Marked only, it is left as it is seen, if it is.
        if !near && sim.cut.is_none() && shown() {
            return;
        }
        let near = near || sim.near;
        let to = |way: Vec3| {
            let mut to = from;
            to.yaw = way.y.atan2(way.x);
            to.pitch = way.z.clamp(-1., 1.).asin().clamp(-1.5, 1.5);
            (to.target, to.dist) = if near { (at, all.dist * NEAR) } else { (all.target, all.dist) };
            to
        };
        let way = solid.best(at, normal, if gap { (normal + 0.12 * Vec3::Z).normalize() } else { from.dir() }, round, |way| to(way).eye());
        // (Nothing of what moves is cut open: what is in the way of the place is seen through.)
        sim.moving.inside = way.cut.is_some();
        sim.cut = way.cut.filter(|_| sim.moving.of.is_none() && !sim.standing.up() && sim.wet.now().is_none());
        let mut to = to(way.dir);
        if near {
            sim.near = true;
        } else {
            to = fit::add(stage.fits, Fit::new(points(to.dir()), &to, size, room, 0.03, 5.));
        }
        if to != sim.view.cam {
            glide(sim, stage, to);
        }
    }
}

/// How near the view goes to a place, of how far off all of it is seen from.
const NEAR: f32 = 0.55;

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

/// What a load or support is hidden by: its part, and what the design says of it. (So it stays
/// hidden in every case it is in, and through a rebuild.)
pub(super) fn key(part: &str, says: &str) -> String {
    format!("{part}: {says}")
}

/// Each thing that holds a part, by its `key`: every hole of a set, each face of its own.
fn holds(b: &Build, c: &Case, part: &str) -> Vec<(String, Hold)> {
    let Some(p) = b.part(part) else { return Vec::new() };
    #[derive(Default)]
    struct Sum {
        mid: Vec3,
        area: f32,
        normal: Vec3,
        square: Vec3,
        ends: Option<(Vec3, Vec3)>,
    }
    // By the support, the feature and which copy of it: a hole's bore and its countersink are one.
    let mut of: Vec<((&str, &str, u32), Sum)> = Vec::new();
    for s in c.supports.iter().filter(|s| s.part == part) {
        for (tri, face) in p.tris.iter().zip(&p.tri_face).filter(|(_, f)| s.faces.face_of.iter().any(|x| *x as u32 == **f)) {
            let Some(f) = p.faces.get(*face as usize) else { continue };
            let key = (s.what.as_str(), f.feature.as_str(), f.instance);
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
    of.into_iter().filter(|x| x.1.area > 0.).map(|((what, ..), s)| (key(part, what), hold(s))).collect()
}

/// Whether the model is in front of a point, by more than the point's own feature is deep.
fn behind(b: &Build, cam: &Camera, at: Vec3, clip: Option<(Vec3, f32)>, hidden: &[&'static str]) -> bool {
    let dir = cam.dir();
    let size = b.parts.iter().map(|p| (p.hi - p.lo).length()).fold(0., f32::max);
    let from = at + dir * size * 3.;
    b.parts.iter().filter(|p| !hidden.contains(&p.name)).any(|p| p.tris.iter().any(|t| intersection(*t, from, -dir, clip).is_some_and(|(d, ..)| d < size * 3. - size * 0.06)))
}

/// A mark on a round: a lock where it is held.
fn badge(ui: &Ui, t: &Theme, icon: &'static str, at: Pos2, k: f32) {
    let p = ui.painter();
    let r = 14.5 * (0.8 + 0.2 * k);
    let sh: Vec<_> = t.shadow_sm().into_iter().map(|s| egui::Shadow { color: alpha(s.color, k), ..s }).collect();
    widgets::shadows(p, Rect::from_center_size(at, vec2(2. * r, 2. * r)), widgets::cr(r), &sh);
    p.circle(at, r, alpha(t.surface, 0.94 * k), Stroke::new(1., alpha(t.line2, k)));
    icons::paint(p, icon, at, 14., alpha(t.text, k));
}

/// A dot on the model, faint where it is not `seen`, and its reading on a line beside it. Returns
/// whether the reading was clicked.
#[allow(clippy::too_many_arguments)]
fn callout(ui: &mut Ui, t: &Theme, at: Pos2, text: &str, k: f32, seen: f32, free: Rect, taken: &[Rect]) -> bool {
    let g = widgets::galley(ui, text, sans(13., 600), alpha(t.text, k));
    let size = vec2(g.size().x + 47., 30.);
    // Up and to the right, unless that is off the view or over another mark.
    let place = |(way, up): (f32, f32)| {
        let end = at + vec2(58. * way, up);
        Rect::from_center_size(end + vec2(size.x / 2. * way, 0.), size)
    };
    let ways = [(1., -88.), (1., -44.), (-1., -88.), (1., 60.), (-1., -44.), (-1., 60.), (1., -150.), (-1., -150.), (1., -20.), (-1., -20.)];
    let room = Rect::from_min_max(free.min + vec2(8., deck::EDGE), free.max - vec2(8., 8.));
    let inside = |w: &(f32, f32)| room.contains_rect(place(*w));
    let clear = |w: &(f32, f32)| {
        let r = place(*w);
        inside(w) && !taken.iter().any(|t| t.intersects(r.expand(4.)))
    };
    // It stays where it is while that will do, and glides to another.
    let id = ui.scope_id().with("callout-way");
    let kept = ui.data(|d| d.get_temp::<(f32, f32)>(id)).filter(clear);
    let (way, up) = kept.or_else(|| ways.into_iter().find(clear)).or_else(|| ways.into_iter().find(inside)).unwrap_or(ways[0]);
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
    p.circle(at, 5.5, alpha(hex(0x1b1c1f), k * seen), Stroke::new(2.25, alpha(Color32::WHITE, k * seen)));
    let sh: Vec<_> = t.shadow_sm().into_iter().map(|s| egui::Shadow { color: alpha(s.color, k), ..s }).collect();
    widgets::shadows(&p, r, widgets::cr(15.), &sh);
    widgets::backdrop_blur(&p, r, 15., 12.);
    let resp = ui.interact(r, ui.scope_id().with("callout"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let lit = widgets::hover_css(ui, &resp);
    p.rect(r, 15., alpha(lerp_color(t.raised, t.bg3, lit), k), Stroke::new(1., alpha(t.line2, k)), egui::StrokeKind::Inside);
    icons::paint(&p, icons::FOCUS, r.left_center() + vec2(18., 0.), 13.5, alpha(t.text, k));
    widgets::put(&p, r.left_center() + vec2(32., 0.), Align2::LEFT_CENTER, g);
    widgets::ring(&p, &resp, r, 15., alpha(t.accent, k));
    resp.on_hover_text("Go to it").clicked()
}

/// What the view waits for you to do.
fn hint(sim: &Sim) -> Option<&'static str> {
    sim.picking().then_some("Click a face on the model")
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
    let (name, unit) = (sim.called(sim.metric), sim.metric.unit());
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
    widgets::ring(&p, &resp, r, 10., t.accent);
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
        widgets::ring(ui.painter(), &resp, r, 10., t.accent);
        resp.on_hover_text(tip).clicked()
    };
    if button(ui, inner.right() - 7., icons::CROSSHAIR, false, "peak", "Go to where it is highest") {
        sim.fault = None;
        if sim.metric != field::Metric::Displacement {
            sim.spot = 0;
            sim.at_peaks();
        }
        sim.look = Some(true);
    }

    // The scale. Its numbers run to a new range.
    let bar = Rect::from_min_size(pos2(inner.left(), card.top() + 52.), vec2(inner.width(), 7.));
    if let Some(f) = &sim.study.result {
        // (Kept: it is a walk over every triangle.)
        let of = (format!("{:?} {:?} {:?}", sim.metric, sim.study.current.as_ref().map(|r| r.id), f.veil), f.scale(sim.metric).1.to_bits(), f.frames.now.to_bits());
        let kept = id.with("spread");
        let much = ui.data(|d| d.get_temp::<((String, u32, u32), std::sync::Arc<Vec<f32>>)>(kept)).filter(|k| k.0 == of).map(|k| k.1).unwrap_or_else(|| {
            let much = std::sync::Arc::new(f.spread(sim.metric, 90));
            ui.data_mut(|d| d.insert_temp(kept, (of, much.clone())));
            much
        });
        // (Into the room there is over the scale, between its name and the button.)
        crate::dials::spread(&p, bar.with_min_y(card.top() + 38.), &much, field::palette);
    } else {
        ramp(&p, bar);
    }
    let (min, max) = sim.study.result.as_ref().map_or((0., 0.), |f| f.scale(sim.metric));
    let min = if min < 0.004 * max { 0. } else { min };
    let max = widgets::tween(&ctx, id.with("max"), max, 0.45, widgets::ease);
    for i in 0..5 {
        let a = i as f32 / 4.;
        let v = answers::figures((min + (max - min) * a) as f64);
        let (text, align) = match i {
            // (How far that is, is up to what shakes it.)
            0 if sim.metric == field::Metric::Swing => ("Least".into(), Align2::LEFT_TOP),
            4 if sim.metric == field::Metric::Swing => ("Most".into(), Align2::RIGHT_TOP),
            _ if sim.metric == field::Metric::Swing => continue,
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
        let slider = Rect::from_min_max(pos2(play.x + 33., y - 14.), pos2(times.left() - 16., y + 14.));
        if plays && kind != field::Kind::Shakes && let Some(f) = &sim.study.result {
            // Through it, or for what swings how far it is drawn to.
            let said = match kind {
                field::Kind::Rings => sim.spots.get(f.frames.now.max(0.) as usize).map(|s| s.value.clone()).unwrap_or_default(),
                field::Kind::Warming => study::time(moment(f, sim.fraction) as f64),
                _ => format!("{} mm", answers::bend(f.move_of(f.peaks[1]).length() as f64)),
            };
            let g = widgets::galley(ui, said, sans(12.5, 600), t.text);
            let slider = slider.with_max_x(inner.right() - 78.);
            widgets::put(ui.painter(), pos2(inner.right(), y), Align2::RIGHT_CENTER, g);
            if kind == field::Kind::Rings {
                let mut still = false;
                track(ui, slider, "swing", &mut sim.amplification, 0.2, 2., &mut still).on_hover_text("How far it is drawn to swing");
            } else {
                track(ui, slider, "through", &mut sim.fraction, 0., 1., &mut sim.playing);
            }
        } else {
            let least = if kind.swings() { -1. } else { 0. };
            track(ui, slider, "deformation", &mut sim.fraction, least, 1., &mut sim.playing);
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
            ui.painter().text(row.left_center() + vec2(11., 0.), Align2::LEFT_CENTER, sim.called(metric), sans(13., 560), t.text);
            if sim.metric == metric {
                icons::paint(ui.painter(), icons::CHECK, row.right_center() - vec2(15., 0.), 14., t.text);
            }
            if resp.clicked() && sim.metric_open {
                sim.metric = metric;
                sim.sample = None;
                (sim.selected, sim.fault) = (None, None);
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

pub(crate) fn track(ui: &mut Ui, r: Rect, id: &str, value: &mut f32, min: f32, max: f32, playing: &mut bool) -> egui::Response {
    // (Its ends are where the knob's middle goes.)
    let mut at = (*value - min) / (max - min);
    let drag = slider::show(ui, r.expand2(vec2(slider::KNOB, 0.)), ui.scope_id().with(id), &mut at, &slider::Look { ruler: true, ..Default::default() });
    if drag.changed() {
        *playing = false;
        *value = min + (max - min) * at;
    }
    let percent = (*value - min) / (max - min) * 100.;
    drag.on_hover_text(format!("{percent:.0}%"))
}

/// Under the switch, at `y`: what the view waits for you to do, for as long as it does. (That it
/// solves is on the tools.)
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
        let g = widgets::galley(ui, said, sans(12.5, 560), alpha(t.text, k));
        let w = g.size().x + 28.;
        let r = Rect::from_min_size(pos2(x - w / 2., y - 5. * (1. - k)), vec2(w, 34.));
        let p = ui.painter().clone();
        let sh: Vec<_> = t.shadow_sm().into_iter().map(|s| egui::Shadow { color: alpha(s.color, k), ..s }).collect();
        widgets::shadows(&p, r, widgets::cr(17.), &sh);
        p.rect_filled(r, 17., alpha(t.raised, k));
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

/// How far a label of a size can go from a place before it leaves the view.
fn room(from: Pos2, way: egui::Vec2, size: egui::Vec2, within: Rect) -> f32 {
    let axis = |at: f32, way: f32, half: f32, low: f32, high: f32| match way {
        w if w > 1e-3 => (high - half - at) / w,
        w if w < -1e-3 => (low + half - at) / w,
        _ => f32::INFINITY,
    };
    axis(from.x, way.x, size.x / 2., within.left(), within.right()).min(axis(from.y, way.y, size.y / 2., within.top(), within.bottom()))
}

pub(super) fn arrow(p: &egui::Painter, from: Pos2, to: Pos2, col: Color32, w: f32) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_support_has_a_mark_of_its_own_to_hide() {
        let b = crate::real::test("part block material PLA {\n  b = box(20, 20, h: 40)\n}\nfixed block.b.bottom\nfixed block.b.side(-y)\nload 5 N on block.b.top toward -z\n", std::path::Path::new("design.weave"), &[]);
        let marks = holds(&b, &b.analysis.as_ref().unwrap().loads[0], "block");
        assert_eq!(marks.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), [key("block", "block.b.bottom"), key("block", "block.b.side(-y)")]);
    }

    #[test]
    fn the_size_of_a_load_stays_in_the_view() {
        let view = Rect::from_min_size(pos2(0., 50.), vec2(400., 300.));
        let size = vec2(30., 16.);
        // Up from 100 below the top: half of its height short of that.
        assert_eq!(room(pos2(200., 150.), vec2(0., -1.), size, view), 92.);
        assert_eq!(room(pos2(200., 150.), vec2(1., 0.), size, view), 185.);
    }
}
