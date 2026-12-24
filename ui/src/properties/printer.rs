//! Properties › Printer: the canvas (the printer's build volume, with its isometric preview),
//! infill and walls, and each part's material and side on the bed. All of it is written to the
//! design's source, which rebuilds.

use egui::{Align2, Color32, FontId, Id, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use ploceus_eval::printing::{How, PartPrint};
use ploceus_lang::units::trim;

use crate::app::App;
use crate::data;
use crate::history::motion;
use crate::icons::{self, icon};
use crate::pages::{Control, FIELD, Page, Row};
use crate::simulation::{self, source};
use crate::theme::{Theme, alpha, hex, mix, mono, sans};
use crate::widgets::{self, cr, galley};

/// What is typed or dragged here before it is in the design.
#[derive(Default)]
pub struct Draft {
    dims: [String; 3],
    /// Canvas preview tweens (X, Y, Z).
    tween: [Tween; 3],
    /// The part shown (the first when the design has none of this name).
    pub part: String,
    /// Infill while it is dragged and until the build has it: the design, its build, percent.
    infill: Option<(u32, u32, f32)>,
    /// Why the last change was not written.
    slip: Option<String>,
}

/// svelte/motion `Tween` (280ms, cubicOut): a new target starts from the current value.
#[derive(Default, Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: f64,
}

impl Tween {
    fn value(&self, now: f64) -> f32 {
        let k = (motion::age(now, self.start) / 0.28).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * motion::cubic_out(k)
    }
    fn set(&mut self, to: f32, now: f64, initial: f32) {
        if self.to == 0.0 {
            // `new Tween(220)`: the preview starts from the default printer size.
            *self = Tween { from: initial, to: initial, start: f64::NEG_INFINITY };
        }
        if to != self.to {
            *self = Tween { from: self.value(now), to, start: now };
        }
    }
    fn busy(&self, now: f64) -> bool {
        motion::age(now, self.start) < 0.28 && (now - self.start) < 0.28
    }
}

// ---------------------------------------------------------------- the page

const AX: [u32; 3] = [0xe5484d, 0x2f9e6a, 0x3b7cf6];

/// The side a part lies on, and how `print:` says it.
const SIDES: [(&str, Option<&str>); 7] = [
    ("As modelled", None),
    ("Pick for me", Some("auto")),
    ("Upside down", Some("flipped")),
    ("Left side", Some("-x")),
    ("Right side", Some("+x")),
    ("Front", Some("-y")),
    ("Back", Some("+y")),
];

pub fn page(app: &mut App, ui: &mut Ui, page: &mut Page, project: &data::Project) {
    canvas(app, ui, page, project);
    let t = page.t;
    let Some(doc) = app.docs.get(&project.id) else { return };
    let building = doc.building().is_some();
    let Some(b) = doc.latest.clone() else {
        page.section(ui, "Print");
        page.rows(ui, vec![Row { title: "Building…", note: "The rest shows when the first build finishes.", control: Control::Fact("") }]);
        return;
    };
    let (text, build) = (doc.text.clone(), doc.builds_done);
    let mut edit = None;
    let st = &mut app.editor.properties.printer;

    page.section(ui, "Print");
    if st.infill.is_some_and(|(id, n, _)| (id, n) != (project.id, build)) {
        st.infill = None;
    }
    let mut infill = st.infill.map_or((b.machine.infill * 100.0) as f32, |x| x.2);
    let (mut moved, mut let_go, mut walls) = (false, false, None);
    let title = format!("Infill, {}%", trim(infill as f64));
    page.rows(ui, vec![
        Row {
            title: &title,
            note: "Strength, weight and heat all count it. Walls carry most of a load, so more of those help more than infill.",
            control: Control::Other(vec2(FIELD, 24.0), Box::new(|ui, r| {
                let resp = simulation::track(ui, &t, r.shrink2(vec2(7.0, 0.0)), "infill", &mut infill, 0.0, 100.0, &mut false);
                moved = resp.dragged() || resp.clicked();
                let_go = resp.drag_stopped() || resp.clicked();
            })),
        },
        Row { title: "Walls", note: "", control: Control::Other(vec2(FIELD, 34.0), Box::new(|ui, r| walls = stepper(ui, &t, r, b.machine.walls, !building))) },
    ]);
    if moved {
        infill = (infill / 5.0).round() * 5.0;
        st.infill = Some((project.id, build, infill));
    }
    if let_go {
        edit = Some(source::printer_value(&text, "infill", &trim(infill as f64)));
    }
    if let Some(n) = walls {
        edit = Some(source::printer_value(&text, "walls", &trim(n)));
    }
    let (g, m) = b.prints.iter().filter_map(|p| p.estimate.as_ref()).fold((0.0, 0.0), |(g, m), e| (g + e.printed, m + e.length));
    if building {
        page.caption(ui, None, t.text2, "Building…");
    } else if g > 0.0 {
        page.caption(ui, None, t.text2, &format!("Prints at about {} g, with {} m of filament.", simulation::figures(g), simulation::figures(m)));
    }

    if !b.prints.is_empty() {
        let at = b.prints.iter().position(|p| p.part == st.part).unwrap_or(0);
        page.section(ui, if b.prints.len() > 1 { "Parts" } else { "Part" });
        edit = part_rows(ui, page, &b.prints, at, &text, &mut st.part).or(edit);
    }
    if let Some(e) = edit {
        match source::parses(&text, &e) {
            Ok(()) => {
                st.slip = None;
                simulation::change(app, project.id, e, widgets::now(ui));
            }
            Err(e) => st.slip = Some(format!("Not changed: {e}")),
        }
    }
    if let Some(slip) = &app.editor.properties.printer.slip {
        page.caption(ui, Some(icon(icons::TRIANGLE_ALERT)), t.warn, slip);
    }
}

/// The part picked, its material and the side it lies on. Returns the edit a pick makes.
fn part_rows(ui: &mut Ui, page: &mut Page, prints: &[PartPrint], at: usize, text: &str, part: &mut String) -> Option<source::Edit> {
    let p = &prints[at];
    // A part of another file is changed there.
    let here = source::has_part(text, &p.part);
    let names: Vec<String> = prints.iter().map(|p| simulation::pretty(&p.part)).collect();
    // (What a printer takes; the rest are picked in the Model menu.)
    let printable: Vec<_> = ploceus_eval::material::all().filter(|m| m.prints).collect();
    let materials: Vec<String> = printable.iter().map(|m| m.name.to_string()).collect();
    let sides: Vec<String> = SIDES.iter().map(|s| s.0.to_string()).collect();
    let written = match p.how {
        How::Modelled => None,
        How::Auto => Some("auto"),
        How::Written if p.side == "+z" => Some("flipped"),
        How::Written => Some(p.side.as_str()).filter(|s| *s != "-z"),
    };
    // (A material the list does not name shows as the build has it.)
    let material = materials.iter().position(|m| *m == p.material);
    let side = SIDES.iter().position(|s| s.1 == written).unwrap_or(0);
    let (mut to_part, mut to_material, mut to_side) = (at, material.unwrap_or(usize::MAX), side);
    let mut note = "Supports, export and strength all use this side.".to_string();
    if written == Some("auto") {
        note = format!("Picked: {}. {note}", simulation::side_words(&p.side));
    }
    let mut rows = Vec::new();
    if prints.len() > 1 {
        rows.push(Row { title: "Part", note: "", control: Control::Menu(&names, &mut to_part) });
    }
    rows.push(Row { title: "Material", note: "", control: if here && material.is_some() { Control::Menu(&materials, &mut to_material) } else { Control::Fact(&p.material) } });
    rows.push(Row { title: "Side on the bed", note: &note, control: if here { Control::Menu(&sides, &mut to_side) } else { Control::Fact(&sides[side]) } });
    page.rows(ui, rows);
    if to_part != at {
        *part = prints[to_part].part.clone();
    }
    if let Some(m) = printable.get(to_material).filter(|_| Some(to_material) != material) {
        return source::part_word(text, &p.part, "material", Some(&m.word()));
    }
    if to_side != side { source::part_word(text, &p.part, "print", SIDES[to_side].1) } else { None }
}

/// A whole number with a button to either side. Returns the number a press asks for.
fn stepper(ui: &mut Ui, t: &Theme, r: Rect, value: f64, enabled: bool) -> Option<f64> {
    let p = ui.painter();
    p.rect(r, cr(9.0), t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    widgets::text(ui, p, r.center(), Align2::CENTER_CENTER, &trim(value), sans(13.0, 560), t.text);
    let mut to = None;
    for (icon, x, next) in [(icons::MINUS, r.left() + 17.0, value - 1.0), (icons::PLUS, r.right() - 17.0, value + 1.0)] {
        let ok = enabled && (1.0..=20.0).contains(&next);
        if widgets::IconBtn::new(icon).size(26.0).icon_size(14.0).enabled(ok).show(ui, pos2(x, r.center().y), ("step", next > value)).clicked() && ok {
            to = Some(next);
        }
    }
    to
}

/// The printer a design is checked against: its `check fits_bed(…, bed: size(x, y, z))` line.
struct Printer {
    /// The text inside `size(…)` (what an edit replaces).
    range: std::ops::Range<usize>,
    dims: [f32; 3],
    line: usize,
    /// From the design's `printer { bed: size(…) }` block (else a `fits_bed` line).
    block: bool,
}

/// The printer every design is drawn with when it names none (labelled as assumed).
const ASSUMED: [f32; 3] = [220.0, 220.0, 250.0];

/// The `printer { … }` block: its `{` offset, its `}` offset and its line.
fn printer_block(src: &str) -> Option<(usize, usize, usize)> {
    let mut at = 0;
    for line in src.split_inclusive('\n') {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("printer")
            && rest.trim_start().starts_with('{')
        {
            let open = at + (line.len() - t.len()) + 7 + (rest.len() - rest.trim_start().len());
            let close = open + src[open..].find('}')?;
            return Some((open, close, src[..at].matches('\n').count() + 1));
        }
        at += line.len();
    }
    None
}

/// `size(x, y, z)` at the start of `s` (after `bed:`): the inner text's range and the numbers.
fn size_at(s: &str) -> Option<(std::ops::Range<usize>, [f32; 3])> {
    let lead = s.len() - s.trim_start().len();
    let args = s.trim_start().strip_prefix("size(")?;
    let close = args.find(')')?;
    let nums: Vec<f32> = args[..close].split(',').filter_map(|a| a.trim().trim_end_matches("mm").trim().parse().ok()).collect();
    if nums.len() != 3 || args[..close].split(',').count() != 3 {
        return None;
    }
    Some((lead + 5..lead + 5 + close, [nums[0], nums[1], nums[2]]))
}

/// The design's printer: the `bed: size(x, y, z)` of its `printer` block, else of its
/// `fits_bed` check.
fn printer(src: &str) -> Option<Printer> {
    if let Some((open, close, line)) = printer_block(src)
        && let Some(b) = src[open..close].find("bed:")
        && let Some((r, dims)) = size_at(&src[open + b + 4..close])
    {
        let base = open + b + 4;
        return Some(Printer { range: base + r.start..base + r.end, dims, line, block: true });
    }
    let mut from = 0;
    while let Some(k) = src[from..].find("fits_bed(") {
        let i = from + k;
        from = i + 9;
        let line_start = src[..i].rfind('\n').map_or(0, |j| j + 1);
        if src[line_start..i].contains("//") {
            continue;
        }
        let line_end = src[i..].find('\n').map_or(src.len(), |j| i + j);
        let call = &src[i..line_end];
        let Some(b) = call.find("bed:") else { continue };
        let rest = &call[b + 4..];
        let lead = rest.len() - rest.trim_start().len();
        let Some(args) = rest.trim_start().strip_prefix("size(") else { continue };
        let Some(close) = args.find(')') else { continue };
        let start = i + b + 4 + lead + 5;
        let nums: Vec<f32> = args[..close].split(',').filter_map(|a| a.trim().trim_end_matches("mm").trim().parse().ok()).collect();
        if nums.len() != 3 || args[..close].split(',').count() != 3 {
            continue;
        }
        return Some(Printer { range: start..start + close, dims: [nums[0], nums[1], nums[2]], line: src[..i].matches('\n').count() + 1, block: false });
    }
    None
}

/// Draw the bed the design is checked against (or the assumed one) in the 3D view.
pub fn sync_printer(app: &mut App, id: u32) {
    let dims = app.docs.get(&id).map(|d| printer(&d.text).map_or(ASSUMED, |p| p.dims));
    if let Some(dims) = dims
        && let Some(pr) = app.projects.iter_mut().find(|p| p.id == id)
    {
        pr.canvas = dims;
    }
}

/// A size typed on the canvas, written into the design.
fn write_printer(app: &mut App, id: u32, dims: [f32; 3], now: f64) {
    let Some(doc) = app.docs.get_mut(&id) else { return };
    let size = format!("{}, {}, {}", dims[0], dims[1], dims[2]);
    let r = match printer(&doc.text) {
        Some(p) if p.dims == dims => return,
        Some(p) => doc.apply_edit(p.range, &size, now),
        // Into the `printer` block, or a new one. The build checks every made part against the
        // printer's bed (W0620).
        None => {
            let (range, new) = source::printer_value(&doc.text, "bed", &format!("size({size})"));
            doc.apply_edit(range, &new, now)
        }
    };
    if let Err(e) = r {
        app.notify(format!("Could not save the printer size: {e}"));
    }
}

// ---------------------------------------------------------------- canvas

fn dim_id(project: &data::Project, i: usize) -> Id {
    Id::NULL.with(("props-dim", project.id, i))
}

/// The build volume drawn beside its three sizes, and whether the 3D view shows it.
fn canvas(app: &mut App, ui: &mut Ui, page: &mut Page, project: &data::Project) {
    let t = page.t;
    let now = widgets::now(ui);
    // Drafts follow the saved values while nothing is being typed.
    let focus = ui.ctx().memory(|m| m.focused());
    if !(0..3).any(|i| focus == Some(dim_id(project, i))) {
        sync_printer(app, project.id);
        let dims = app.projects.iter().find(|p| p.id == project.id).map_or(project.canvas, |p| p.canvas);
        app.editor.properties.printer.dims = dims.map(|v| format!("{v}"));
    }
    let st = &mut app.editor.properties.printer;
    // The preview only follows in-range values, so a half-typed number keeps the box.
    for i in 0..3 {
        if let Some(v) = valid(&st.dims[i]) {
            st.tween[i].set(v, now, ASSUMED[i]);
        }
    }
    if st.tween.iter().any(|tw| tw.busy(now)) {
        ui.ctx().request_repaint();
    }
    let dims = st.tween.map(|tw| tw.value(now));

    page.section(ui, "Canvas");
    const FIELDS: f32 = 3.0 * 62.0 + 2.0 * 12.0;
    let mut bed = project.bed;
    let head = page.rows_under(ui, FIELDS + 36.0, vec![Row { title: "Show in the 3D view", note: "Draw the printer’s bed and build volume around the design.", control: Control::Switch(&mut bed, None) }]);
    if bed != project.bed
        && let Some(pr) = app.projects.iter_mut().find(|p| p.id == project.id)
    {
        pr.bed = bed;
    }
    let inner = head.shrink(18.0);
    let p = ui.painter().clone();
    let left = inner.right() - FIELD;
    build_volume(ui, &p, &t, Rect::from_min_max(inner.min, pos2(left - 18.0, inner.bottom())), dims);
    for (i, (name, axis)) in [("Width", "X"), ("Depth", "Y"), ("Height", "Z")].into_iter().enumerate() {
        let y = inner.top() + i as f32 * 74.0;
        let ax = hex(AX[i]);
        p.circle_filled(pos2(left + 3.5, y + 8.5), 3.5, ax);
        let r = widgets::text(ui, &p, pos2(left + 13.0, y + 9.0), Align2::LEFT_CENTER, name, sans(12.0, 600), t.text2);
        widgets::text(ui, &p, pos2(r.right() + 5.0, y + 9.0), Align2::LEFT_CENTER, axis, sans(12.0, 500), t.muted);
        dim_field(app, ui, &t, project, i, Rect::from_min_size(pos2(left, y + 24.0), vec2(FIELD, 38.0)), ax);
    }

    let Some(doc) = app.docs.get(&project.id) else {
        page.caption(ui, None, t.text2, "Assumed: the design has no file yet, so nothing checks its parts against a printer.");
        return;
    };
    let line = match printer(&doc.text) {
        Some(pr) => format!("From line {} of {}, where a size typed here is written. {}", pr.line, doc.file_name(), if pr.block { "Every build checks that each part fits." } else { "Every build checks that the parts listed there fit." }),
        None => format!("Assumed, as {} names no printer. A size typed here is written to it.", doc.file_name()),
    };
    page.caption(ui, None, t.text2, &line);
    let fits = doc.latest.as_ref().and_then(|b| b.checks.iter().find(|c| c.text.contains("fits_bed")).map(|c| (c.pass, c.detail.clone())));
    if let Some((pass, detail)) = fits {
        let (ic, col, words) = match pass {
            Some(true) => (icons::CIRCLE_CHECK, t.ok, "Every listed part fits".to_string()),
            Some(false) => (icons::CIRCLE_X, t.bad, format!("Does not fit: {detail}")),
            None => (icons::CIRCLE_ALERT, t.muted, format!("Not checked: {detail}")),
        };
        page.y -= 4.0;
        page.caption(ui, Some(icon(ic)), col, &words);
    }
}

fn valid(s: &str) -> Option<f32> {
    let v: f32 = s.trim().parse().ok()?;
    (v.is_finite() && (20.0..=2000.0).contains(&v)).then_some(v)
}

/// The isometric build-volume drawing (an SVG with a 300×210 viewBox, drawn to scale).
fn build_volume(ui: &Ui, p: &egui::Painter, t: &Theme, svg: Rect, [x, y, z]: [f32; 3]) {
    const VW: f32 = 300.0;
    const VH: f32 = 210.0;
    let c = (std::f32::consts::PI / 6.0).cos();
    let s = 0.5;
    let (x, y, z) = (x.max(1.0), y.max(1.0), z.max(1.0));
    let k = 0.3f32.min((VW - 90.0) / ((x + y) * c)).min((VH - 44.0) / ((x + y) * s + z));
    let raw = |px: f32, py: f32, pz: f32| [(px - py) * c * k, (px + py) * s * k - pz * k];
    let (l, r) = (raw(0.0, y, 0.0)[0], raw(x, 0.0, 0.0)[0]);
    let (tp, bt) = (raw(0.0, 0.0, z)[1], raw(x, y, 0.0)[1]);
    let (ox, oy) = (VW / 2.0 - (l + r) / 2.0, VH / 2.0 - (tp + bt) / 2.0 + 4.0);
    // viewBox → screen (preserveAspectRatio: xMidYMid meet).
    let sc = (svg.width() / VW).min(svg.height() / VH);
    let off = svg.center() - vec2(VW, VH) * sc / 2.0;
    let to = |q: [f32; 2]| off + vec2(q[0], q[1]) * sc;
    let pt = |px: f32, py: f32, pz: f32| {
        let q = raw(px, py, pz);
        to([q[0] + ox, q[1] + oy])
    };
    let v_o = pt(0.0, 0.0, 0.0);
    let v_x = pt(x, 0.0, 0.0);
    let v_y = pt(0.0, y, 0.0);
    let v_xy = pt(x, y, 0.0);
    let v_z = pt(0.0, 0.0, z);
    let v_xz = pt(x, 0.0, z);
    let v_yz = pt(0.0, y, z);
    let v_xyz = pt(x, y, z);

    let edge = Stroke::new(sc, t.line2);
    let poly = |pts: Vec<Pos2>, fill: Color32| {
        p.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
        let mut closed = pts;
        closed.push(closed[0]);
        p.add(Shape::line(closed, edge));
    };
    poly(vec![v_o, v_x, v_xy, v_y], t.bg2);
    for b in [v_z, v_x, v_y] {
        p.extend(Shape::dashed_line(&[v_o, b], edge, 3.0 * sc, 3.0 * sc));
    }
    poly(vec![v_y, v_xy, v_xyz, v_yz], mix(t.surface, 0.55, Color32::TRANSPARENT));
    poly(vec![v_x, v_xy, v_xyz, v_xz], mix(t.bg2, 0.60, Color32::TRANSPARENT));
    poly(vec![v_z, v_xz, v_xyz, v_yz], mix(t.surface, 0.80, Color32::TRANSPARENT));
    let axis = |a: Pos2, b: Pos2, col: Color32| {
        let st = Stroke::new(2.5 * sc, col);
        p.line_segment([a, b], st);
        p.circle_filled(a, 1.25 * sc, col);
        p.circle_filled(b, 1.25 * sc, col);
    };
    let (ax, ay, az) = (hex(AX[0]), hex(AX[1]), hex(AX[2]));
    axis(v_y, v_xy, ax);
    axis(v_x, v_xy, ay);
    axis(v_y, v_yz, az);
    let mid = |a: Pos2, b: Pos2, dx: f32, dy: f32| pos2((a.x + b.x) / 2.0 + dx * sc, (a.y + b.y) / 2.0 + dy * sc);
    let font = mono(11.5 * sc, 600);
    label(ui, p, mid(v_y, v_xy, -10.0, 16.0), &format!("{}", x.round() as i32), font.clone(), ax, true);
    label(ui, p, mid(v_x, v_xy, 10.0, 16.0), &format!("{}", y.round() as i32), font.clone(), ay, false);
    label(ui, p, mid(v_y, v_yz, -10.0, 4.0), &format!("{}", z.round() as i32), font, az, true);
}

/// SVG `<text>`: `at` is on the baseline, anchored at its end or start.
fn label(ui: &Ui, p: &egui::Painter, at: Pos2, s: &str, font: FontId, color: Color32, end: bool) {
    let g = galley(ui, s, font, color);
    let base = g.rows.first().and_then(|r| r.row.glyphs.first().map(|gl| r.pos.y + gl.pos.y)).unwrap_or(g.size().y * 0.8);
    let x = if end { at.x - g.size().x } else { at.x };
    p.galley(pos2(x, at.y - base), g, color);
}

fn dim_field(app: &mut App, ui: &mut Ui, t: &Theme, project: &data::Project, i: usize, rect: Rect, ax: Color32) {
    let id = dim_id(project, i);
    let p = ui.painter().clone();
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    // border-color and box-shadow (0 → 0 0 0 4px axis 14%), 0.2s --ease, both ways.
    let f = motion::scalar(ui, id.with("focus"), if focused { 1.0 } else { 0.0 }, 0.2, motion::ease);
    if f > 0.0 {
        p.rect_filled(rect.expand(4.0 * f), cr(9.0 + 4.0 * f), alpha(mix(ax, 0.14, Color32::TRANSPARENT), f));
    }
    p.rect(rect, cr(9.0), t.surface, Stroke::new(1.0, widgets::lerp_color(t.line2, ax, f)), StrokeKind::Inside);
    let mm = widgets::text(ui, &p, pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, "mm", sans(11.5, 400), t.muted);
    let inner = Rect::from_min_max(pos2(rect.left() + 14.0, rect.top()), pos2(mm.left() - 2.0, rect.bottom()));
    let st = &mut app.editor.properties.printer;
    let edit = egui::TextEdit::singleline(&mut st.dims[i])
        .id(id)
        .frame(egui::Frame::NONE)
        .font(mono(13.0, 500))
        .text_color(t.text)
        .align(egui::Align2::LEFT_CENTER)
        .margin(egui::Margin::ZERO)
        .char_limit(6)
        .desired_width(inner.width());
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(id));
    c.set_clip_rect(inner.intersect(ui.clip_rect()));
    let resp = c.put(inner, edit);
    if resp.changed() {
        st.dims[i].retain(|ch| ch.is_ascii_digit() || ch == '.');
        // Save in-range values as they are typed; anything else waits for blur.
        if let (Some(a), Some(b), Some(c)) = (valid(&st.dims[0]), valid(&st.dims[1]), valid(&st.dims[2])) {
            if let Some(pr) = app.projects.iter_mut().find(|p| p.id == project.id) {
                pr.canvas = [a, b, c];
            }
        }
    }
    if resp.lost_focus() {
        let fix = |s: &str, fallback: f32| s.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| (v.clamp(20.0, 2000.0) * 10.0).round() / 10.0).unwrap_or(fallback);
        let st = &mut app.editor.properties.printer;
        let cur = app.projects.iter().find(|p| p.id == project.id).map(|p| p.canvas).unwrap_or(project.canvas);
        let next = [fix(&st.dims[0], cur[0]), fix(&st.dims[1], cur[1]), fix(&st.dims[2], cur[2])];
        st.dims = next.map(|v| format!("{v}"));
        if let Some(pr) = app.projects.iter_mut().find(|p| p.id == project.id) {
            pr.canvas = next;
        }
        // Into the design's source, so the build checks it and the agent sees it.
        write_printer(app, project.id, next, widgets::now(ui));
    }
}

#[cfg(test)]
mod tests {
    use super::printer;

    #[test]
    fn printer_block_wins_over_fits_bed() {
        let src = "part a = box(10, 10, 10)\nprinter { nozzle: 0.4 mm, bed: size(256, 256, 250) }\ncheck fits_bed(a, bed: size(100, 100, 100))\n";
        let p = printer(src).unwrap();
        assert!(p.block);
        assert_eq!((p.dims, p.line), ([256.0, 256.0, 250.0], 2));
        assert_eq!(&src[p.range], "256, 256, 250");
        let p = printer("part a = box(10, 10, 10)\ncheck fits_bed(a, bed: size(100, 90, 80))\n").unwrap();
        assert!(!p.block);
        assert_eq!(p.dims, [100.0, 90.0, 80.0]);
        assert!(printer("printer { nozzle: 0.6 mm }\n").is_none());
    }
}
