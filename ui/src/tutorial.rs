//! The first-run tour (`Tutorial.svelte` with `TourKey.svelte`, `TourModel.svelte`,
//! `tour-gears.js` and the `roller-arm.json` samples): a modal with eight lessons,
//! each with a small interactive demo, then the sign-in step.
//!
//! The sign-in step shows only when nothing signs the agent in to Claude
//! (`access::claude_source`): a token from `claude setup-token` or an API key typed
//! there is saved where Settings keeps it (`access::save`), and the agent's next
//! sidecar signs in with it.
//!
//! TourModel was a three.js canvas. Here a small CPU rasteriser draws the same
//! meshes (the arm samples, the 608 bearing, M4 socket screws and the involute
//! gear pair) into a texture, with the same orthographic camera and orbit controls.

use std::sync::OnceLock;

use egui::{Align2, Color32, ColorImage, Context, CornerRadius, CursorIcon, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{Vec3, vec3};

use crate::icons::{self, Icon};
use crate::theme::{Theme, alpha, hex, mix, mono, sans};
use crate::widgets::{self, IconBtn, Pill, cr, ease, galley, galley_lh, galley_ls, put, theme};

// ---------------------------------------------------------------- lessons

struct Lesson {
    id: &'static str,
    tab: &'static str,
    icon: &'static str,
    title: &'static str,
    text: &'static str,
    prompt: &'static str,
}

const LESSONS: [Lesson; 8] = [
    Lesson {
        id: "welcome",
        tab: "Chat",
        icon: icons::MESSAGE_SQUARE,
        title: "Build a roller arm with Ploceus",
        text: "Choose New design and tell Ploceus what needs to fit. Ploceus writes the design as a .weave file, builds it and checks it against your dimensions.",
        prompt: "Design an aluminum roller arm with a 608 bearing, four M4 mounting holes and cutouts to save weight.",
    },
    Lesson {
        id: "research",
        tab: "Browser",
        icon: icons::GLOBE,
        title: "Find the dimensions that matter",
        text: "Paste a product link in chat. Ploceus can search the web, download drawings and measure reference images. Follow the search in Browser and open the saved references in Code.",
        prompt: "Find the 608-2RS drawing and check the bore, outside diameter and width before sizing the seat.",
    },
    Lesson {
        id: "assembly",
        tab: "Model",
        icon: icons::BOXES,
        title: "Take the assembly apart",
        text: "Drag the slider to separate the parts. In Model, explode multi-part designs or cut a section to see hidden features. For linked joints, move one part and watch for collisions marked in red.",
        prompt: "Add a pivoting base. Link the joints and check that the arm clears the base through its full swing.",
    },
    Lesson {
        id: "hardware",
        tab: "Hardware",
        icon: icons::WRENCH,
        title: "Know what to buy and where it fits",
        text: "Select a hardware type to lift those parts out of the arm. When the design lists hardware, open Hardware for quantities, sizes and what the build found about each one. Use Show in code to jump to its line.",
        prompt: "Use M4 × 16 socket screws. Check the hole count, shank clearance and room for each screw head.",
    },
    Lesson {
        id: "motion",
        tab: "Motion",
        icon: icons::COG,
        title: "Make two gears move together",
        text: "Turn the orange gear and watch the white marks on the hubs. The blue gear has twice as many teeth, so it turns half as far in reverse. Ask Ploceus to link joints in Model for gears or hinged mechanisms.",
        prompt: "Build a 2∶1 gear pair with 20 and 40 teeth, raised hubs and six cutouts per gear. Link their rotations.",
    },
    Lesson {
        id: "study",
        tab: "Simulation",
        icon: icons::ACTIVITY,
        title: "See where the arm bends",
        text: "Tell Ploceus the material, supports and load in chat. Every build solves the loads with beam and plate models; stress and deflection checks run FEA near their limits. Simulation lists each case, the numbers and the tier that answered.",
        prompt: "Fix the left end face of the 8 mm 6061 aluminum arm. Apply 100 N downward across the right end face.",
    },
    Lesson {
        id: "history",
        tab: "History",
        icon: icons::HISTORY,
        title: "Compare weight and stiffness",
        text: "Switch between two thicknesses under the same load. In your design, press P for Parameters or ask Ploceus to change it; the checks run again on every build. Restore an earlier version in History.",
        prompt: "Thicken the arm to 12 mm. How much deflection do we save for the extra mass?",
    },
    Lesson {
        id: "export",
        tab: "Export",
        icon: icons::DOWNLOAD,
        title: "From model to workshop",
        text: "Press M and pick two points to check a distance. Review the checks in chat, then use Export for STL, 3MF or STEP files.",
        prompt: "Add tolerances for the bearing seat and put the mounting hole dimensions on the drawing.",
    },
];

const REFERENCES: [&str; 3] = ["Search", "Drawing", "3D view"];
const HARDWARE: [&str; 2] = ["Bearing", "Screws"];
const FIELDS: [&str; 2] = ["Displacement", "Stress"];
const THICKNESS: [&str; 2] = ["8 mm", "12 mm"];
const FORMATS: [(&str, &str); 3] = [
    ("STL", "For printing, one file per part"),
    ("3MF", "All parts on one slicer plate"),
    ("STEP", "Exact solids for another CAD tool"),
];

/// `simulation-view.js` palette, low to high.
const PALETTE: [u32; 6] = [0x2946bd, 0x158dda, 0x19bdad, 0xe6ce42, 0xf38234, 0xcc3545];

// ---------------------------------------------------------------- state

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TutorialOutcome {
    None,
    /// Closed (Esc, Skip tour, Set up later, Finish tour). The caller drops the state.
    Closed,
    /// "Save and finish" with a well-formed key: show the "Key saved in Settings" toast and close.
    Saved,
}

pub struct TutorialState {
    /// The topic shown: 0..8 are lessons, 8 is the key step.
    pub step: usize,
    /// The agent can already sign in to Claude: there is no sign-in step.
    pub has_key: bool,
    angle: i32,
    separation: i32,
    selected: usize,
    field: usize,
    thickness: usize,
    reference: usize,
    format: usize,
    key: String,
    error: String,
    orbit: Orbit,
    /// What the camera was last reset for: (mode, sample, plot). `None` while TourModel is unmounted.
    orbit_for: Option<(usize, usize, usize)>,
    tex: Option<(egui::TextureHandle, u64)>,
    frame: u32,
    /// Screenshot scenes: a change applied on a later frame so its transition runs.
    pending: Option<(u32, Pending)>,
    /// Open/close animation (like Settings): when it opened, when the exit started
    /// (NaN until then) and what to report once the exit has played.
    opened: f64,
    closing: f64,
    result: TutorialOutcome,
    /// When the topic shown last changed (NaN: this frame); its content fades in.
    changed_at: f64,
    /// Hardware lesson: the bearing's and screws' lift (mm), eased between choices.
    bz: f32,
    sz: f32,
    /// The demo just before a field, thickness or view switch, faded out over the new one.
    fade_tex: Option<egui::TextureHandle>,
    fade_at: f64,
    last_img: Option<(ColorImage, (usize, usize, usize))>,
}

#[derive(Clone, Copy)]
enum Pending {
    Selected(usize),
    Field(usize),
    Thickness(usize),
    Format(usize),
    Reference(usize),
    Step(usize),
}

impl Default for TutorialState {
    fn default() -> Self {
        Self {
            step: 0,
            has_key: crate::access::claude_source().is_some(),
            angle: 90,
            separation: 22,
            selected: 0,
            field: 0,
            thickness: 1,
            reference: 0,
            format: 0,
            key: String::new(),
            error: String::new(),
            orbit: Orbit::reset("welcome"),
            orbit_for: None,
            tex: None,
            frame: 0,
            pending: None,
            opened: f64::NAN,
            closing: f64::NAN,
            result: TutorialOutcome::None,
            changed_at: f64::NEG_INFINITY,
            bz: 0.0,
            sz: 0.0,
            fade_tex: None,
            fade_at: f64::NEG_INFINITY,
            last_img: None,
        }
    }
}

impl TutorialState {
    /// `PLOCEUS_SCENE` = `tutorial`, `tutorial-<n>` (topic n) or `tutorial-<n>-<variant>`.
    pub fn for_scene(scene: &str) -> Option<Self> {
        let rest = scene.strip_prefix("tutorial")?;
        let mut st = Self { has_key: false, ..Self::default() };
        let mut parts = rest.trim_start_matches('-').split('-');
        if let Some(n) = parts.next().and_then(|n| n.parse::<usize>().ok()) {
            st.step = n.min(8);
        }
        let later = |p| Some((15, p));
        match parts.next() {
            Some("drawing") => st.reference = 1,
            Some("3d") => st.reference = 2,
            Some("screws") => st.pending = later(Pending::Selected(1)),
            Some("stress") => st.pending = later(Pending::Field(1)),
            Some("thin") => st.pending = later(Pending::Thickness(0)),
            Some("bom") => st.pending = later(Pending::Format(3)),
            Some("open3d") => st.pending = later(Pending::Reference(2)),
            Some("next") => st.pending = later(Pending::Step(st.step + 1)),
            Some("32") => st.separation = 32,
            Some("200") => st.angle = 200,
            Some("typed") => st.key = "sk-ant-oat01".into(),
            Some("error") => {
                st.key = "abc def".into();
                st.error = crate::access::check(&st.key).err().unwrap_or_default().to_string();
            }
            Some("haskey") => st.has_key = true,
            _ => {}
        }
        Some(st)
    }

    fn go(&mut self, next: usize) {
        self.error.clear();
        if next != self.step {
            self.changed_at = f64::NAN;
        }
        self.step = next;
    }
}

// ---------------------------------------------------------------- animation

/// `PLOCEUS_ANIM_FREEZE=<seconds>`: every transition that has started shows its state
/// that long after its start (like pausing the old app's animations at a time).
fn freeze() -> Option<f32> {
    static F: OnceLock<Option<f32>> = OnceLock::new();
    *F.get_or_init(|| std::env::var("PLOCEUS_ANIM_FREEZE").ok().and_then(|v| v.parse().ok()))
}

#[derive(Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: f64,
}

/// A CSS transition of a number: on a new `target` it runs from the current value
/// over `secs` with `--ease`. The first value seen shows at once.
fn tween(ctx: &Context, id: Id, target: f32, secs: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let prev = ctx.data(|d| d.get_temp::<Tween>(id));
    let value = |tw: &Tween| {
        let el = freeze().unwrap_or((now - tw.start) as f32);
        let k = ease((el / secs).clamp(0.0, 1.0));
        tw.from + (tw.to - tw.from) * k
    };
    let tw = match prev {
        None => Tween { from: target, to: target, start: f64::NEG_INFINITY },
        Some(tw) if tw.to != target => Tween { from: value(&tw), to: target, start: now },
        Some(tw) => tw,
    };
    ctx.data_mut(|d| d.insert_temp(id, tw));
    let v = if tw.start.is_finite() { value(&tw) } else { tw.to };
    if v != tw.to && freeze().is_none() {
        ctx.request_repaint();
    }
    v
}

// ---------------------------------------------------------------- dialog

pub fn show(ctx: &Context, st: &mut TutorialState) -> TutorialOutcome {
    st.frame += 1;
    if let Some((at, p)) = st.pending
        && st.frame >= at
    {
        st.pending = None;
        match p {
            Pending::Selected(i) => st.selected = i,
            Pending::Field(i) => st.field = i,
            Pending::Thickness(i) => st.thickness = i,
            Pending::Format(i) => st.format = i.min(FORMATS.len() - 1),
            Pending::Reference(i) => st.reference = i,
            Pending::Step(i) => st.go(i),
        }
    }
    let t = theme(ctx);
    let screen = ctx.content_rect();
    let now = ctx.input(|i| i.time);
    if st.opened.is_nan() {
        st.opened = now;
    }
    if st.changed_at.is_nan() {
        st.changed_at = now;
    }
    // Enter 0.26s from opacity 0, scale 0.97 and 8px down; exit 0.16s to opacity 0 and
    // scale 0.98 (Settings' dialog motion). The dim backdrop fades with it.
    let closing = !st.closing.is_nan();
    let (op, scale, dy) = if closing {
        let k = widgets::play(ctx, st.closing, 0.0, 0.16, ease);
        if k >= 1.0 && widgets::freeze().is_none() {
            return st.result;
        }
        (1.0 - k, 1.0 - 0.02 * k, 0.0)
    } else {
        let k = widgets::play(ctx, st.opened, 0.0, 0.26, ease);
        (k, 0.97 + 0.03 * k, 8.0 * (1.0 - k))
    };
    let mut out = TutorialOutcome::None;
    egui::Area::new(Id::NULL.with("tutorial-modal")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        // A plain shadow behind the tour (no blur): it dims the page and swallows clicks.
        ui.allocate_exact_size(screen.size(), Sense::click());
        let dim = if t.dark { 0.6 } else { 0.38 };
        ui.painter().rect_filled(screen, cr(widgets::page_radius(ui.ctx())), Color32::from_rgba_unmultiplied(8, 10, 14, (dim * op.clamp(0.0, 1.0) * 255.0) as u8));
        let c = screen.center().to_vec2();
        let tf = egui::emath::TSTransform::new(c * (1.0 - scale) + vec2(0.0, dy * scale), scale);
        ui.with_visual_transform(tf, |ui| {
            ui.set_opacity(op.clamp(0.0, 1.0));
            out = dialog(ui, st, &t, screen);
        });
    });
    if out == TutorialOutcome::None && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        out = TutorialOutcome::Closed;
    }
    // Clicks during the exit change nothing; otherwise a result starts the exit.
    if !closing && out != TutorialOutcome::None {
        st.result = out;
        st.closing = now;
        ctx.request_repaint();
    }
    TutorialOutcome::None
}


fn mode_of(step: usize) -> Option<&'static str> {
    LESSONS.get(step).map(|l| l.id)
}

/// Wrap like Chromium: break after spaces and after a hyphen inside a word; a line
/// takes words while their width (without the trailing space) fits.
fn css_wrap(ui: &Ui, text: &str, font: egui::FontId, width: f32) -> String {
    let mut tokens: Vec<String> = vec![];
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        cur.push(c);
        let after_dash = c == '-' && i > 0 && chars[i - 1].is_alphabetic() && chars.get(i + 1).is_some_and(|n| n.is_alphabetic());
        if c == ' ' || after_dash {
            tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    let mut lines: Vec<String> = vec![];
    let mut line = String::new();
    for tk in tokens {
        let cand = format!("{line}{tk}");
        if !line.is_empty() && widgets::text_width(ui, cand.trim_end(), font.clone()) > width {
            lines.push(line.trim_end().to_string());
            line = tk;
        } else {
            line = cand;
        }
    }
    lines.push(line.trim_end().to_string());
    lines.join("\n")
}

/// `css_wrap` laid out with a CSS line height.
fn para(ui: &Ui, text: &str, font: egui::FontId, color: Color32, width: f32, line_h: f32) -> std::sync::Arc<egui::Galley> {
    let wrapped = css_wrap(ui, text, font.clone(), width);
    galley_lh(ui, &wrapped, font, color, f32::INFINITY, line_h, usize::MAX)
}

/// Body text of the dialog: 14px Figtree 400.
fn body(size: f32) -> egui::FontId {
    sans(size, 400)
}

fn dialog(ui: &mut Ui, st: &mut TutorialState, t: &Theme, screen: Rect) -> TutorialOutcome {
    let mut out = TutorialOutcome::None;
    let w = 1010f32.min(screen.width() * 0.94);
    let inner_w = w - 2.0 - 56.0;
    let topics = LESSONS.len() + usize::from(!st.has_key);
    let last = topics - 1;
    st.step = st.step.min(last);
    let lesson = LESSONS.get(st.step);
    let mode = mode_of(st.step);
    let demo_w = (inner_w - 30.0) * 1.14 / 2.14;
    let copy_w = inner_w - 30.0 - demo_w;

    // ---- measure the lesson row
    let title = match lesson {
        Some(l) => l.title.to_string(),
        None => "Sign in to Claude".to_string(),
    };
    let h2 = galley_ls(ui, &title, sans(27.0, 700), t.text, -0.8 / 27.0);
    let para_text = match lesson {
        Some(l) => l.text.to_string(),
        None => "Ploceus's agent is Claude. Paste a token from claude setup-token (your Claude subscription) or an Anthropic API key. It stays on this computer, readable only by you, and Settings can change it later.".to_string(),
    };
    let p = para(ui, &para_text, body(15.0), t.text2, copy_w, 22.5);
    // U+2236 RATIO is in neither bundled font: show a colon, as the old fallback font looked.
    let prompt = lesson.map(|l| para(ui, &l.prompt.replace('\u{2236}', ":"), body(14.0), t.text, copy_w - 32.0, 21.0));
    let quote_h = prompt.as_ref().map(|g| 14.0 + 18.0 + 6.0 + g.size().y + 14.0).unwrap_or(0.0);
    let form_h = 21.0 + 8.0 + 40.0 + if st.error.is_empty() { 0.0 } else { 8.0 + 18.0 };
    let copy_h = 30.24 + 10.0 + p.size().y + if lesson.is_some() { 18.0 + quote_h } else { 22.0 + form_h };

    let tools_content = match mode {
        Some("welcome") => 21.0 + 8.0 + 19.5,
        Some("assembly") | Some("motion") => 21.0 + 8.0 + 24.0,
        Some("export") => 34.0 + 8.0 + 19.5,
        Some(_) => 38.0 + 8.0 + 19.5,
        None => 0.0,
    };
    let tools_h = if lesson.is_some() { (tools_content + 24.0f32).max(94.0) } else { 0.0 };
    let drawing = mode == Some("export") || (mode == Some("research") && st.reference == 1);
    let browser = mode == Some("research") && st.reference == 0;
    let stage_nat: f32 = if drawing {
        (demo_w - 2.0) * 0.94 * 240.0 / 400.0
    } else if browser {
        22.0 + BROWSER_H + 22.0
    } else {
        0.0
    };
    let stage_nat = if lesson.is_some() { stage_nat.max(258.0) } else { 0.0 };
    let row_h = 354f32.max(2.0 + stage_nat + tools_h).max(copy_h);
    // The dialog grows and shrinks between topics instead of jumping.
    let row_h = tween(ui.ctx(), Id::NULL.with("tour-row-h"), row_h, 0.32);
    // A new topic's demo, controls and text fade in (the text rises 6px).
    let k_c = widgets::play(ui.ctx(), st.changed_at, 0.0, 0.3, ease);
    let stage_h = row_h - 2.0 - tools_h;
    let h = 1.0 + 20.0 + 34.0 + 12.0 + 47.5 + 22.0 + row_h + 22.0 + 34.0 + 26.0 + 1.0;
    let rect = Rect::from_center_size(screen.center(), vec2(w, h));

    let painter = ui.painter().clone();
    // Swallow clicks on the dialog itself.
    ui.interact(rect, Id::NULL.with("tutorial-dialog"), Sense::click());
    widgets::card(&painter, rect, 24.0, t.surface, Some(t.line), &t.shadow_lg());
    let x0 = rect.left() + 1.0 + 28.0;
    let y0 = rect.top() + 1.0 + 20.0;

    // ---- header
    let hy = y0 + 17.0;
    put(&painter, pos2(x0, hy), Align2::LEFT_CENTER, galley(ui, format!("Tour · {} of {}", st.step + 1, last + 1), body(13.0), t.text2));
    let hx = x0 + inner_w + 12.0;
    if st.step < last {
        if Pill::new("Skip tour").ghost().show_at(ui, pos2(hx, hy), Align2::RIGHT_CENTER).clicked() {
            if st.has_key {
                out = TutorialOutcome::Closed;
            } else {
                st.go(last);
            }
        }
    } else if lesson.is_none() && Pill::new("Set up later").ghost().show_at(ui, pos2(hx, hy), Align2::RIGHT_CENTER).clicked() {
        out = TutorialOutcome::Closed;
    }

    // ---- nav (topics)
    let ny = y0 + 34.0 + 12.0;
    let nav_font = sans(13.0, 560);
    let mut items: Vec<(&str, &str)> = LESSONS.iter().map(|l| (l.tab, l.icon)).collect();
    if !st.has_key {
        items.push(("Sign in", icons::KEY_ROUND));
    }
    let widths: Vec<f32> = items.iter().map(|(l, _)| 16.0 + 15.0 + 6.0 + widgets::text_width(ui, l, nav_font.clone()) + 16.0).collect();
    let nav_w = (widths.iter().sum::<f32>() + (items.len() - 1) as f32 + 10.0).min(inner_w);
    let nav = Rect::from_min_size(pos2(x0 + (inner_w - nav_w) / 2.0, ny), vec2(nav_w, 47.5));
    painter.rect_filled(nav, cr(nav.height() / 2.0), t.bg1);
    let mut xs = vec![];
    let mut nx = nav.left() + 5.0;
    for bw in &widths {
        xs.push(nx);
        nx += bw + 1.0;
    }
    let cur = st.step.min(items.len() - 1);
    let mut clicked = None;
    let resps: Vec<_> = (0..items.len())
        .map(|i| {
            let r = Rect::from_min_size(pos2(xs[i], nav.top() + 5.0), vec2(widths[i], 37.5));
            (r, ui.interact(r, Id::NULL.with(("tour-topic", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand))
        })
        .collect();
    for (i, (r, resp)) in resps.iter().enumerate() {
        if i != cur && resp.hovered() {
            painter.rect_filled(*r, cr(r.height() / 2.0), t.bg2);
        }
    }
    // The current topic's pill slides to it (like a segmented control's thumb).
    let px = tween(ui.ctx(), Id::NULL.with("tour-nav-x"), xs[cur], 0.32);
    let pw = tween(ui.ctx(), Id::NULL.with("tour-nav-w"), widths[cur], 0.32);
    let pill = Rect::from_min_size(pos2(px, nav.top() + 5.0), vec2(pw, 37.5));
    widgets::shadows(&painter, pill, cr(pill.height() / 2.0), &t.shadow_sm());
    painter.rect_filled(pill, cr(pill.height() / 2.0), t.surface);
    for (i, ((label, ic), (r, resp))) in items.iter().zip(&resps).enumerate() {
        let on = tween(ui.ctx(), Id::NULL.with(("tour-topic-fg", i)), if i == cur { 1.0 } else { 0.0 }, 0.2);
        let fg = widgets::lerp_color(t.text2, t.text, on);
        icons::paint(&painter, Icon::from(*ic), pos2(r.left() + 16.0 + 7.5, r.center().y), 15.0, fg);
        put(&painter, pos2(r.left() + 16.0 + 15.0 + 6.0, r.center().y), Align2::LEFT_CENTER, galley(ui, *label, nav_font.clone(), fg));
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    if let Some(i) = clicked {
        st.go(i);
    }

    // ---- lesson row
    let ly = nav.bottom() + 22.0;
    let demo = Rect::from_min_size(pos2(x0, ly), vec2(demo_w, row_h));
    let stage = Rect::from_min_size(demo.min + vec2(1.0, 1.0), vec2(demo_w - 2.0, stage_h));
    let r17 = 17u8;
    let stage_cr = if lesson.is_some() { CornerRadius { nw: r17, ne: r17, sw: 0, se: 0 } } else { CornerRadius::same(r17) };
    paint_stage_bg(&painter, stage, stage_cr, t);
    {
        let mut sui = widgets::child(ui, stage, "tour-stage");
        sui.multiply_opacity(k_c);
        if lesson.is_none() {
            paint_key(&sui.painter().clone(), stage);
            st.orbit_for = None;
        } else if browser {
            browser_card(&mut sui, st, stage, t);
            st.orbit_for = None;
        } else if drawing {
            paint_drawing(&sui, stage, mode == Some("research"), t);
            st.orbit_for = None;
        } else {
            tour_model(&mut sui, st, stage, t);
        }
        if matches!(mode, Some("study") | Some("history")) {
            scale_bar(&sui, st, stage, t);
        }
    }
    painter.rect_stroke(demo, cr(18.0), Stroke::new(1.0, t.line), StrokeKind::Inside);
    if lesson.is_some() {
        let tools = Rect::from_min_size(pos2(stage.left(), stage.bottom()), vec2(stage.width(), tools_h));
        let mut tui = widgets::child(ui, tools, "tour-tools");
        tui.multiply_opacity(k_c);
        tools_ui(&mut tui, st, tools, tools_content, t);
    }

    // ---- copy (centred in the row)
    let cx = x0 + demo_w + 30.0;
    let mut cy = ly + (row_h - copy_h) / 2.0 + 6.0 * (1.0 - k_c);
    let painter = {
        let mut cp = painter.clone();
        cp.multiply_opacity(k_c);
        cp
    };
    put(&painter, pos2(cx, cy + 15.12), Align2::LEFT_CENTER, h2);
    cy += 30.24 + 10.0;
    let ph = p.size().y;
    put(&painter, pos2(cx, cy), Align2::LEFT_TOP, p);
    cy += ph;
    if let Some(g) = prompt {
        cy += 18.0;
        let q = Rect::from_min_size(pos2(cx, cy), vec2(copy_w, quote_h));
        painter.rect_filled(q, cr(14.0), t.bg1);
        let sy = q.top() + 14.0 + 9.0;
        icons::paint(&painter, icons::MESSAGE_SQUARE, pos2(q.left() + 16.0 + 7.0, sy), 14.0, t.text2);
        put(&painter, pos2(q.left() + 16.0 + 14.0 + 8.0, sy), Align2::LEFT_CENTER, galley(ui, "Example prompt", sans(12.0, 700), t.text2));
        put(&painter, pos2(q.left() + 16.0, q.top() + 14.0 + 18.0 + 6.0), Align2::LEFT_TOP, g);
    } else {
        cy += 22.0;
        let mut kui = widgets::child(ui, Rect::from_min_size(pos2(cx, cy), vec2(copy_w, form_h)).expand(6.0), "tour-key");
        kui.multiply_opacity(k_c);
        if key_form(&mut kui, st, Rect::from_min_size(pos2(cx, cy), vec2(copy_w, form_h)), t) {
            out = save(st);
        }
    }

    // ---- footer
    let fy = ly + row_h + 22.0 + 17.0;
    if st.step > 0 && Pill::new("Back").show_at(ui, pos2(x0, fy), Align2::LEFT_CENTER).clicked() {
        st.go(st.step - 1);
    }
    let right = pos2(x0 + inner_w, fy);
    if lesson.is_none() {
        let ok = !st.key.trim().is_empty();
        if Pill::new("Save and finish").primary().enabled(ok).show_at(ui, right, Align2::RIGHT_CENTER).clicked() {
            out = save(st);
        }
    } else if st.step == last {
        if Pill::new("Finish tour").primary().show_at(ui, right, Align2::RIGHT_CENTER).clicked() {
            out = TutorialOutcome::Closed;
        }
    } else {
        let label = if st.step == LESSONS.len() - 1 { "Set up access" } else { "Next" };
        if Pill::new(label).primary().icon_right(icons::ARROW_RIGHT).show_at(ui, right, Align2::RIGHT_CENTER).clicked() {
            st.go(st.step + 1);
        }
    }
    out
}

/// Save the key where Settings keeps it (`access::save`); a bad key or a failed
/// write shows under the field.
fn save(st: &mut TutorialState) -> TutorialOutcome {
    if st.key.trim().is_empty() {
        return TutorialOutcome::None;
    }
    match crate::access::save(crate::access::Key::Claude, &st.key) {
        Ok(()) => {
            st.key.clear();
            TutorialOutcome::Saved
        }
        Err(e) => {
            st.error = e;
            TutorialOutcome::None
        }
    }
}

// ---------------------------------------------------------------- stage

/// `.stage`: `color-mix(#68a8d9 12%, --bg-1)` with a 16px grid of 1px dots `#6592b63d`.
fn paint_stage_bg(p: &egui::Painter, stage: Rect, radius: CornerRadius, t: &Theme) {
    p.rect_filled(stage, radius, mix(hex(0x68a8d9), 0.12, t.bg1));
    let dot = Color32::from_rgba_unmultiplied(0x65, 0x92, 0xb6, 0x3d);
    let mut y = stage.top() + 8.0;
    while y < stage.bottom() {
        let mut x = stage.left() + 8.0;
        while x < stage.right() {
            p.circle_filled(pos2(x, y), 1.0, dot);
            x += 16.0;
        }
        y += 16.0;
    }
}

const BROWSER_H: f32 = 18.0 + 18.0 + 10.0 + 35.5 + 10.0 + 55.0 + 55.0 + 18.0;

/// The research lesson's example search: two results that open the drawing or the 3D view.
fn browser_card(ui: &mut Ui, st: &mut TutorialState, stage: Rect, t: &Theme) {
    let p = ui.painter().clone();
    let card = Rect::from_min_size(stage.min + vec2(22.0, 22.0), vec2(stage.width() - 44.0, BROWSER_H));
    widgets::card(&p, card, 15.0, t.surface, None, &t.shadow());
    let l = card.left() + 18.0;
    let iw = card.width() - 36.0;
    let sy = card.top() + 18.0 + 9.0;
    icons::paint(&p, icons::GLOBE, pos2(l + 7.5, sy), 15.0, t.text2);
    put(&p, pos2(l + 15.0 + 8.0, sy), Align2::LEFT_CENTER, galley(ui, "Browser · Example search", sans(12.0, 700), t.text2));
    let q = Rect::from_min_size(pos2(l, card.top() + 18.0 + 18.0 + 10.0), vec2(iw, 35.5));
    p.rect_filled(q, cr(q.height() / 2.0), t.bg2);
    icons::paint(&p, icons::SEARCH, pos2(q.left() + 12.0 + 7.5, q.center().y), 15.0, t.text);
    put(&p, pos2(q.left() + 12.0 + 15.0 + 12.0, q.center().y), Align2::LEFT_CENTER, galley(ui, "608-2RS bearing dimensions PDF", body(13.0), t.text));
    let rows = [
        (icons::FILE_TEXT, "Open the bearing drawing", "Check the supplier’s dimensions", 1),
        (icons::RULER, "Inspect the bearing in 3D", "Match the seat to the outer ring", 2),
    ];
    let mut y = q.bottom() + 10.0;
    for (ic, head, sub, target) in rows {
        let r = Rect::from_min_size(pos2(l, y), vec2(iw, 55.0));
        let resp = ui.interact(r, Id::NULL.with(("tour-result", target)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.hovered() {
            p.rect_filled(r, cr(10.0), t.bg1);
        }
        icons::paint(&p, ic, pos2(r.left() + 8.0 + 11.5, r.center().y), 23.0, t.text);
        let tx = r.left() + 8.0 + 23.0 + 12.0;
        put(&p, pos2(tx, r.top() + 8.0 + 10.5), Align2::LEFT_CENTER, galley(ui, head, sans(14.0, 700), t.text));
        put(&p, pos2(tx, r.top() + 8.0 + 21.0 + 9.0), Align2::LEFT_CENTER, galley(ui, sub, body(12.0), t.text2));
        icons::paint(&p, icons::ARROW_RIGHT, pos2(r.right() - 8.0 - 7.5, r.center().y), 15.0, t.text);
        if resp.clicked() {
            st.reference = target;
        }
        y += 55.0;
    }
}

/// The two SVG drawings (viewBox 400×240 at 94% of the stage width): the bearing
/// for research, the arm's plan and elevation for export.
fn paint_drawing(ui: &Ui, stage: Rect, research: bool, t: &Theme) {
    let p = ui.painter();
    let w = stage.width() * 0.94;
    let k = w / 400.0;
    let origin = pos2(stage.center().x - w / 2.0, stage.center().y - 240.0 * k / 2.0);
    let stroke = Stroke::new(1.4, t.text2);
    // User units → points, with an inner group transform (translate, scale).
    let at = |g: (f32, f32, f32), x: f32, y: f32| origin + vec2((g.0 + x * g.2) * k, (g.1 + y * g.2) * k);
    let circle = |g: (f32, f32, f32), cx: f32, cy: f32, r: f32| {
        p.circle_stroke(at(g, cx, cy), r * g.2 * k, stroke);
    };
    let path = |g: (f32, f32, f32), d: &str, s: Stroke| {
        for poly in svg_path(d) {
            let pts: Vec<Pos2> = poly.iter().map(|&(x, y)| at(g, x, y)).collect();
            p.add(Shape::line(pts, s));
        }
    };
    let label = |x: f32, y: f32, s: &str| {
        let g = galley(ui, s, mono(14.0 * k, 400), t.text);
        put_baseline(p, g, at((0.0, 0.0, 1.0), x, y));
    };
    if research {
        let g = (150.0, 128.0, 1.0);
        for r in [76.0, 65.0, 39.0, 28.0] {
            circle(g, 0.0, 0.0, r);
        }
        // Centre lines, dashed "10 3 2 3" at 45% opacity.
        let dash = Stroke::new(1.4, alpha(t.text2, 0.45));
        for (a, b) in [((-88.0, 0.0), (88.0, 0.0)), ((0.0, -88.0), (0.0, 88.0))] {
            dashed(p, at(g, a.0, a.1), at(g, b.0, b.1), &[10.0 * k, 3.0 * k, 2.0 * k, 3.0 * k], dash);
        }
        path(g, "M-76 -4V-94 M76 -4V-94 M-76 -90H76 M-28 0V12 M28 0V12 M-28 8H28", stroke);
        label(150.0, 128.0 - 98.0, "Ø22");
        label(150.0, 128.0 + 1.0, "Ø8");
        path((0.0, 0.0, 1.0), "M280 52h48v152h-48z M280 100h48 M280 156h48 M280 52V33 M328 52V33 M280 38H328", stroke);
        label(304.0, 30.0, "7");
    } else {
        let g = (200.0, 102.0, 2.8);
        let r = Rect::from_min_max(at(g, -57.0, -18.0), at(g, 57.0, 18.0));
        p.rect_stroke(r, cr(6.0 * 2.8 * k), stroke, StrokeKind::Middle);
        for cx in [-21.0, -2.0, 17.0] {
            circle(g, cx, 0.0, 7.0);
        }
        circle(g, 39.0, 0.0, 11.0);
        for cx in [-49.0, -36.0] {
            for cy in [-10.0, 10.0] {
                circle(g, cx, cy, 2.25);
            }
        }
        path(g, "M-57 29h114v8H-57z M-57 -12V-26 M57 -12V-26 M-57 -24H57 M57 29H65 M57 37H65 M63 29V37", stroke);
        label(200.0, 27.0, "114");
        label(388.0, 199.0, "8");
    }
}

/// A tiny SVG path reader for M/H/V/h/v/z: one polyline per subpath.
fn svg_path(d: &str) -> Vec<Vec<(f32, f32)>> {
    let mut out: Vec<Vec<(f32, f32)>> = vec![];
    let mut cur = (0.0f32, 0.0f32);
    let mut start = cur;
    let mut cmd = 'M';
    let mut nums: Vec<f32> = vec![];
    let mut tokens: Vec<String> = vec![];
    let mut tok = String::new();
    for c in d.chars() {
        if c.is_ascii_alphabetic() {
            if !tok.is_empty() {
                tokens.push(std::mem::take(&mut tok));
            }
            tokens.push(c.to_string());
        } else if c == ' ' || c == ',' {
            if !tok.is_empty() {
                tokens.push(std::mem::take(&mut tok));
            }
        } else if c == '-' && !tok.is_empty() {
            tokens.push(std::mem::take(&mut tok));
            tok.push(c);
        } else {
            tok.push(c);
        }
    }
    if !tok.is_empty() {
        tokens.push(tok);
    }
    let flush = |cmd: char, nums: &mut Vec<f32>, cur: &mut (f32, f32), start: &mut (f32, f32), out: &mut Vec<Vec<(f32, f32)>>| {
        match cmd {
            'M' => {
                for (i, xy) in nums.chunks(2).enumerate() {
                    *cur = (xy[0], xy[1]);
                    if i == 0 {
                        *start = *cur;
                        out.push(vec![*cur]);
                    } else if let Some(l) = out.last_mut() {
                        l.push(*cur);
                    }
                }
            }
            'H' | 'h' | 'V' | 'v' => {
                for &n in nums.iter() {
                    match cmd {
                        'H' => cur.0 = n,
                        'h' => cur.0 += n,
                        'V' => cur.1 = n,
                        _ => cur.1 += n,
                    }
                    if let Some(l) = out.last_mut() {
                        l.push(*cur);
                    }
                }
            }
            'z' | 'Z' => {
                *cur = *start;
                if let Some(l) = out.last_mut() {
                    l.push(*cur);
                }
            }
            _ => {}
        }
        nums.clear();
    };
    for tk in tokens {
        let c = tk.chars().next().unwrap();
        if c.is_ascii_alphabetic() {
            flush(cmd, &mut nums, &mut cur, &mut start, &mut out);
            cmd = c;
            if c == 'z' || c == 'Z' {
                flush(cmd, &mut nums, &mut cur, &mut start, &mut out);
            }
        } else if let Ok(n) = tk.parse() {
            nums.push(n);
        }
    }
    flush(cmd, &mut nums, &mut cur, &mut start, &mut out);
    out
}

/// A dashed line with a repeating dash pattern (on, off, on, off...).
fn dashed(p: &egui::Painter, a: Pos2, b: Pos2, pattern: &[f32], s: Stroke) {
    let len = (b - a).length();
    let dir = (b - a) / len.max(1e-6);
    let mut d = 0.0;
    let mut i = 0;
    while d < len {
        let seg = pattern[i % pattern.len()];
        if i % 2 == 0 {
            p.line_segment([a + dir * d, a + dir * (d + seg).min(len)], s);
        }
        d += seg;
        i += 1;
    }
}

/// Paint a one-line galley with its baseline at `at.y`, centred on `at.x` (SVG `text-anchor: middle`).
fn put_baseline(p: &egui::Painter, g: std::sync::Arc<egui::Galley>, at: Pos2) {
    let base = g.rows.first().map(|r| r.pos.y + r.glyphs.first().map(|gl| gl.pos.y).unwrap_or(0.0)).unwrap_or(0.0);
    let w = g.size().x;
    p.galley(pos2(at.x - w / 2.0, at.y - base), g, Color32::PLACEHOLDER);
}

/// `TourKey.svelte`: the extruded key with the Ploceus bow, drawn by resvg.
fn paint_key(p: &egui::Painter, stage: Rect) {
    static DOC: OnceLock<String> = OnceLock::new();
    let doc = DOC.get_or_init(|| {
        let mut layers = String::new();
        for i in 0..15 {
            layers.push_str(&format!(
                r##"<g transform="translate(0 {}) matrix(.91 -.36 .42 .74 0 0)"><use xlink:href="#blade" fill="url(#key-edge)"/><use xlink:href="#bow" fill="url(#key-rim)"/></g>"##,
                16 - i
            ));
        }
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="440" height="260" viewBox="0 0 440 260"><defs><linearGradient id="key-metal" x2="0" y2="1"><stop stop-color="#94a9bf"/><stop offset=".09" stop-color="#f9fcff"/><stop offset=".46" stop-color="#c7d7e5"/><stop offset="1" stop-color="#90a6bc"/></linearGradient><linearGradient id="key-edge"><stop stop-color="#3d5874"/><stop offset=".64" stop-color="#7892ac"/><stop offset=".7" stop-color="#415871"/><stop offset="1" stop-color="#617e99"/></linearGradient><linearGradient id="key-orange" x2=".8" y2="1"><stop stop-color="#ffac54"/><stop offset=".48" stop-color="#ff761e"/><stop offset="1" stop-color="#ef5006"/></linearGradient><linearGradient id="key-rim"><stop stop-color="#b63709"/><stop offset=".18" stop-color="#e35409"/><stop offset=".8" stop-color="#bf3706"/><stop offset=".92" stop-color="#902d10"/></linearGradient><path id="blade" d="M28 -29H226L250 -5V4L228 26H212L201 13H190L177 26H165L155 17H142L130 29H98V39H28Z"/><rect id="bow" x="-75" y="-75" width="150" height="150" rx="36"/><filter id="key-shadow" x="-50%" y="-80%" width="200%" height="260%"><feGaussianBlur stdDeviation="10"/></filter></defs><g stroke="#6992b9" fill="none" opacity=".5" stroke-dasharray="4 5"><circle cx="129" cy="165" r="100"/><path d="M0 216L440 40M129 34V260M356 0V136"/></g><g transform="translate(129 155)"><g transform="translate(0 27) matrix(.91 -.36 .42 .74 0 0)" filter="url(#key-shadow)" fill="#1a375a" opacity=".32"><use xlink:href="#blade"/><use xlink:href="#bow"/></g>{layers}<g transform="matrix(.91 -.36 .42 .74 0 0)"><use xlink:href="#blade" fill="url(#key-metal)" stroke="#f6fbff" stroke-width="1.6"/><path d="M72 -13H221L233 -1H72Z" fill="#698299"/><path d="M72 -9H225L233 -1H72Z" fill="#a3bacf"/><path d="M72 0H233" stroke="white" stroke-width="2"/><use xlink:href="#bow" fill="url(#key-orange)" stroke="#ffb26c" stroke-width="2"/><rect x="-58" y="-36" width="10" height="72" rx="5" fill="#ab3509" stroke="#ffab67" stroke-width="2"/><g transform="translate(-34 -44)"><svg width="88" height="88" viewBox="0 0 512 512"><path d="M180 0H397A115 115 0 0 1 512 115V397A115 115 0 0 1 397 512H180Z" fill="white"/><path d="M115 0H296.392C301.106 0 305.349 1.88577 309.122 5.65746L368.525 65.0608C376.068 72.6036 379.84 81.326 379.84 91.9337V289.945L352.967 316.818C345.424 324.361 341.652 332.376 341.652 340.862V429.967C341.652 433.739 339.767 437.51 335.994 441.282L272.348 504.928C267.634 509.642 261.504 512 253.961 512H115A115 115 0 0 1 0 397V115A115 115 0 0 1 115 0Z" fill="#FECA21"/><path d="M379.84 159.823L495.818 230.541L379.84 231.956V159.823Z" fill="#56575B"/><path d="M379.84 230.541H495.818L379.84 289.945V230.541Z" fill="#393A3D"/><path d="M241.232 108.906H379.84V289.945L352.967 316.818C345.424 324.36 341.652 332.376 341.652 340.862V360.663H0L241.232 108.906Z" fill="#242629"/><path d="M306.293 156.994H244.061V219.226H306.293V156.994Z" fill="white"/></svg></g></g></g></svg>"##
        )
    });
    // preserveAspectRatio xMidYMid meet over the whole stage.
    let s = (stage.width() / 440.0).min(stage.height() / 260.0);
    let r = Rect::from_center_size(stage.center(), vec2(440.0 * s, 260.0 * s));
    icons::paint_svg(p, "tour-key", doc, r, Color32::WHITE);
}

/// `.scale`: 0, the palette ramp and the limit, 14px above the stage bottom.
fn scale_bar(ui: &Ui, st: &TutorialState, stage: Rect, t: &Theme) {
    let p = ui.painter();
    let (plot, _) = plot_of(st);
    let limit = arm_samples()[0].limit(plot);
    let unit = if plot == 1 { "MPa" } else { "mm" };
    let x0 = stage.left() + stage.width() * 0.1;
    let x1 = x0 + stage.width() * 0.8;
    let cy = stage.bottom() - 14.0 - 8.25;
    let font = mono(11.0, 400);
    let g0 = galley(ui, "0", font.clone(), t.text);
    let g1 = galley(ui, format!("{} {unit}", precision3(limit)), font, t.text);
    let bl = x0 + g0.size().x + 8.0;
    let br = x1 - g1.size().x - 8.0;
    put(p, pos2(x0, cy), Align2::LEFT_CENTER, g0);
    put(p, pos2(x1, cy), Align2::RIGHT_CENTER, g1);
    gradient_bar(p, Rect::from_min_max(pos2(bl, cy - 3.5), pos2(br, cy + 3.5)));
}

/// A rounded horizontal bar filled with the palette as a CSS linear-gradient (sRGB interpolation).
fn gradient_bar(p: &egui::Painter, r: Rect) {
    let rad = r.height() / 2.0;
    let color_at = |x: f32| {
        let f = ((x - r.left()) / r.width()).clamp(0.0, 1.0) * 5.0;
        let i = (f.floor() as usize).min(4);
        widgets::lerp_color(hex(PALETTE[i]), hex(PALETTE[i + 1]), f - i as f32)
    };
    let mut mesh = egui::Mesh::default();
    let n = (r.width() / 2.0).ceil() as usize;
    for k in 0..=n {
        let x = r.left() + r.width() * k as f32 / n as f32;
        let dx = if x < r.left() + rad {
            r.left() + rad - x
        } else if x > r.right() - rad {
            x - (r.right() - rad)
        } else {
            0.0
        };
        let hh = (rad * rad - dx * dx).max(0.0).sqrt();
        let c = color_at(x);
        mesh.colored_vertex(pos2(x, r.center().y - hh), c);
        mesh.colored_vertex(pos2(x, r.center().y + hh), c);
        if k > 0 {
            let i = (k * 2) as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i + 1, i);
        }
    }
    p.add(mesh);
}

/// `Number.prototype.toPrecision(3)` for the positive limits shown here.
fn precision3(v: f32) -> String {
    if v <= 0.0 {
        return "0.00".into();
    }
    let digits = v.log10().floor() as i32 + 1;
    let dec = (3 - digits).max(0) as usize;
    format!("{v:.dec$}")
}

// ---------------------------------------------------------------- tools row

fn tools_ui(ui: &mut Ui, st: &mut TutorialState, tools: Rect, content_h: f32, t: &Theme) {
    let p = ui.painter().clone();
    let cx = tools.center().x;
    let top = tools.top() + (tools.height() - content_h) / 2.0;
    let span = |ui: &Ui, s: &str, y: f32| {
        put(&p, pos2(cx, y + 9.75), Align2::CENTER_CENTER, galley(ui, s, body(13.0), t.text2));
    };
    let mode = mode_of(st.step).unwrap_or("welcome");
    let salt = format!("tour-seg-{mode}");
    match mode {
        "welcome" => {
            put(&p, pos2(cx, top + 10.5), Align2::CENTER_CENTER, galley(ui, "Roller arm · 114 × 36 × 8 mm", sans(14.0, 700), t.text));
            span(ui, "Interactive example · No API key needed", top + 21.0 + 8.0);
        }
        "research" => {
            segmented(ui, pos2(cx, top + 19.0), &salt, &REFERENCES, &mut st.reference, false);
            span(ui, "608-2RS · 8 mm bore · 22 mm outside · 7 mm wide", top + 38.0 + 8.0);
        }
        "assembly" | "motion" => {
            let lw = (tools.width() - 24.0) * 0.88;
            let l = cx - lw / 2.0;
            let ry = top + 10.5;
            let (text, out) = if mode == "assembly" {
                ("Exploded view".to_string(), format!("{} mm", st.separation))
            } else {
                (format!("Drive {}°", st.angle), format!("Output {}°", half_angle(st.angle)))
            };
            put(&p, pos2(l, ry), Align2::LEFT_CENTER, galley(ui, text, body(14.0), t.text));
            put(&p, pos2(l + lw, ry), Align2::RIGHT_CENTER, galley(ui, out, mono(13.0, 400), t.text));
            let input = Rect::from_min_size(pos2(l, top + 21.0 + 8.0 + 4.0), vec2(lw, 16.0));
            if mode == "assembly" {
                range(ui, input, "tour-separation", &mut st.separation, 0, 32, t);
            } else {
                range(ui, input, "tour-angle", &mut st.angle, 0, 360, t);
            }
        }
        "hardware" => {
            segmented(ui, pos2(cx, top + 19.0), &salt, &HARDWARE, &mut st.selected, false);
            let s = if st.selected == 0 { "1 × 608-2RS bearing · Ø22 mm seat" } else { "4 × M4 × 16 socket screws · Ø4.5 mm holes" };
            span(ui, s, top + 38.0 + 8.0);
        }
        "study" => {
            segmented(ui, pos2(cx, top + 19.0), &salt, &FIELDS, &mut st.field, false);
            span(ui, "Precomputed surface estimates · Arm only · 100 N ↓", top + 38.0 + 8.0);
        }
        "history" => {
            segmented(ui, pos2(cx, top + 19.0), &salt, &THICKNESS, &mut st.thickness, false);
            let s = &arm_samples()[st.thickness];
            let max = s.disp.iter().copied().fold(0.0f32, f32::max);
            span(ui, &format!("{} g · {max:.3} mm max displacement", s.mass), top + 38.0 + 8.0);
        }
        _ => {
            let labels: Vec<&str> = FORMATS.iter().map(|f| f.0).collect();
            segmented(ui, pos2(cx, top + 17.0), &salt, &labels, &mut st.format, true);
            span(ui, FORMATS[st.format].1, top + 34.0 + 8.0);
        }
    }
}

/// `-(angle / 2)` as JavaScript prints it.
fn half_angle(angle: i32) -> String {
    if angle == 0 {
        return "0".into();
    }
    if angle % 2 == 0 { format!("{}", -angle / 2) } else { format!("{}", -(angle as f32) / 2.0) }
}

/// `Segmented.svelte`: a pill track whose thumb slides (0.32s `--ease`) to the
/// selected option; option colours fade over 0.2s; the hover tint is instant.
fn segmented(ui: &mut Ui, center: Pos2, salt: &str, labels: &[&str], sel: &mut usize, sm: bool) -> Rect {
    let t = theme(ui.ctx());
    let ctx = ui.ctx().clone();
    let (h, pad, font) = if sm { (26.0, 11.0, sans(12.5, 560)) } else { (30.0, 14.0, sans(13.0, 560)) };
    let widths: Vec<f32> = labels.iter().map(|l| pad * 2.0 + widgets::text_width(ui, l, font.clone())).collect();
    let rect = Rect::from_center_size(center, vec2(widths.iter().sum::<f32>() + 8.0, h + 8.0));
    let p = ui.painter().clone();
    p.rect(rect, cr(rect.height() / 2.0), t.bg2, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let mut xs = vec![];
    let mut x = rect.left() + 4.0;
    for w in &widths {
        xs.push(x);
        x += w;
    }
    let s = (*sel).min(labels.len() - 1);
    let id = Id::NULL.with(("tour-seg", salt));
    let tx = rect.left() + tween(&ctx, id.with("x"), xs[s] - rect.left(), 0.32);
    let tw = tween(&ctx, id.with("w"), widths[s], 0.32);
    let thumb = Rect::from_min_size(pos2(tx, rect.top() + 4.0), vec2(tw, h));
    widgets::shadows(&p, thumb, cr(h / 2.0), &t.shadow_sm());
    p.rect(thumb, cr(h / 2.0), t.surface, Stroke::new(1.0, t.line2), StrokeKind::Inside);
    let idle = mix(t.text2, 0.5, t.muted);
    for (i, l) in labels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(xs[i], rect.top() + 4.0), vec2(widths[i], h));
        let resp = ui.interact(r, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.hovered() && i != s {
            p.rect_filled(r, cr(h / 2.0), t.accent_bg);
        }
        let on = tween(&ctx, id.with(("c", i)), if i == s || resp.hovered() { 1.0 } else { 0.0 }, 0.2);
        put(&p, pos2(r.left() + pad, r.center().y), Align2::LEFT_CENTER, galley(ui, *l, font.clone(), widgets::lerp_color(idle, t.text, on)));
        if resp.clicked() {
            *sel = i;
        }
    }
    rect
}

/// A native `<input type="range">` with `accent-color: var(--accent)` as Chromium draws
/// it: an 8px track (filled up to the thumb) and a 16px thumb. `rect` is the 16px input box.
fn range(ui: &mut Ui, rect: Rect, salt: &str, value: &mut i32, min: i32, max: i32, t: &Theme) {
    let resp = ui.interact(rect, Id::NULL.with(salt), Sense::click_and_drag());
    if (resp.is_pointer_button_down_on() || resp.dragged())
        && let Some(pp) = resp.interact_pointer_pos()
    {
        let f = ((pp.x - rect.left() - 8.0) / (rect.width() - 16.0)).clamp(0.0, 1.0);
        *value = min + (f * (max - min) as f32).round() as i32;
    }
    let f = (*value - min) as f32 / (max - min) as f32;
    let tx = rect.left() + 8.0 + (rect.width() - 16.0) * f;
    let cy = rect.center().y;
    let p = ui.painter();
    let track = Rect::from_min_max(pos2(rect.left(), cy - 4.0), pos2(rect.right(), cy + 4.0));
    let (fill, border) = if t.dark { (hex(0x3d3d3d), hex(0x5f5f5f)) } else { (hex(0xefefef), hex(0xd0d0d0)) };
    p.rect(track, cr(4.0), fill, Stroke::new(1.0, border), StrokeKind::Inside);
    p.rect_filled(Rect::from_min_max(track.min, pos2(tx, track.bottom())), cr(4.0), t.accent);
    p.circle_filled(pos2(tx, cy), 8.0, t.accent);
}

// ---------------------------------------------------------------- key form

/// The access form: label (+ "Get a key"), the password field and the error.
/// Returns true when Enter submits it.
fn key_form(ui: &mut Ui, st: &mut TutorialState, r: Rect, t: &Theme) -> bool {
    let p = ui.painter().clone();
    let ry = r.top() + 10.5;
    put(&p, pos2(r.left(), ry), Align2::LEFT_CENTER, galley(ui, "Claude token or API key", sans(14.0, 560), t.text));
    {
        let g = galley(ui, "Get a key", sans(13.0, 560), t.text2);
        let gw = g.size().x;
        let lr = Rect::from_min_max(pos2(r.right() - 13.0 - 4.0 - gw, ry - 9.75), pos2(r.right(), ry + 9.75));
        let tr = put(&p, pos2(lr.left(), ry), Align2::LEFT_CENTER, g);
        p.hline(tr.left()..=tr.right(), tr.bottom() - 2.5, Stroke::new(1.0, t.text2));
        icons::paint(&p, icons::EXTERNAL_LINK, pos2(r.right() - 6.5, ry), 13.0, t.text2);
        let resp = ui.interact(lr, Id::NULL.with("tour-get-key"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab("https://console.anthropic.com/settings/keys"));
        }
    }
    let field = Rect::from_min_size(pos2(r.left(), r.top() + 21.0 + 8.0), vec2(r.width(), 40.0));
    let hint = "sk-ant-…";
    let submit = key_field(ui, field, &mut st.key, hint, t);
    if !st.error.is_empty() {
        put(&p, pos2(r.left(), field.bottom() + 8.0 + 9.0), Align2::LEFT_CENTER, galley(ui, &st.error, sans(12.0, 560), t.bad));
    }
    submit
}

/// `.field` (40px pill, 16px padding, 14px text) as a password input; focus fades
/// the border to `--muted` and a 3px `--accent-bg` ring in over 0.18s.
fn key_field(ui: &mut Ui, rect: Rect, value: &mut String, hint: &str, t: &Theme) -> bool {
    let id = Id::NULL.with("tour-key-field");
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let f = tween(ui.ctx(), id.with("focus"), if focused { 1.0 } else { 0.0 }, 0.18);
    let p = ui.painter().clone();
    if f > 0.0 {
        p.rect_filled(rect.expand(3.0), cr(rect.height() / 2.0 + 3.0), alpha(t.accent_bg, f));
    }
    p.rect(rect, cr(rect.height() / 2.0), t.surface, Stroke::new(1.0, widgets::lerp_color(t.line2, t.muted, f)), StrokeKind::Inside);
    let inner = rect.shrink2(vec2(16.0, 0.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt("tour-key-child"));
    let edit = egui::TextEdit::singleline(value)
        .id(id)
        .password(true)
        .frame(egui::Frame::NONE)
        .font(body(14.0))
        .text_color(t.text)
        .hint_text(egui::RichText::new(hint).color(hex(0x757575)).font(body(14.0)))
        .align(egui::Align2::LEFT_CENTER)
        .margin(egui::Margin::ZERO);
    let resp = child.put(inner, edit);
    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

// ---------------------------------------------------------------- TourModel

/// OrbitControls state around `target` (spherical angles in three's y-up frame).
#[derive(Clone, Copy)]
struct Orbit {
    theta: f32,
    phi: f32,
    zoom: f32,
    target: Vec3,
}

impl Orbit {
    /// TourModel `reset()`: the camera at target + (-80, -160, 138).
    fn reset(mode: &str) -> Self {
        let focus = mode == "research";
        let target = vec3(if focus { 39.0 } else { 0.0 }, 0.0, if mode == "hardware" || mode == "assembly" { 9.0 } else { 0.0 });
        let (x, y, z) = (-80.0f32, 138.0f32, 160.0f32); // the offset in the y-up frame
        let r = (x * x + y * y + z * z).sqrt();
        Self {
            theta: x.atan2(z),
            phi: (y / r).acos(),
            zoom: if focus { 3.0 } else if mode == "motion" { 0.92 } else { 1.0 },
            target,
        }
    }

    /// Unit vector from the target to the camera (z up).
    fn eye(&self) -> Vec3 {
        let (st, ct) = self.theta.sin_cos();
        let (sp, cp) = self.phi.sin_cos();
        vec3(sp * st, -(sp * ct), cp)
    }
}

/// Which samples the model shows: (plot field 0 displacement / 1 stress, sample index).
fn plot_of(st: &TutorialState) -> (usize, usize) {
    let mode = mode_of(st.step).unwrap_or("welcome");
    let plot = if mode == "study" { st.field } else { 0 };
    let sample = if mode == "history" { st.thickness } else { 0 };
    (plot, sample)
}

fn tour_model(ui: &mut Ui, st: &mut TutorialState, stage: Rect, t: &Theme) {
    let ctx = ui.ctx().clone();
    let mode = mode_of(st.step).unwrap_or("welcome");
    let (plot, sample) = plot_of(st);
    let key = (st.step, sample, plot);
    if st.orbit_for != Some(key) {
        st.orbit = Orbit::reset(mode);
        st.orbit_for = Some(key);
    }
    // .viewport: drag to orbit, wheel to zoom (0.7..3), no pan.
    let resp = ui.interact(stage, Id::NULL.with("tour-viewport"), Sense::click_and_drag());
    if resp.dragged() {
        let d = resp.drag_delta();
        let tau = std::f32::consts::TAU;
        st.orbit.theta -= tau * d.x / stage.height();
        st.orbit.phi = (st.orbit.phi - tau * d.y / stage.height()).clamp(1e-6, std::f32::consts::PI - 1e-6);
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    } else if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::Grab);
    }
    if resp.hovered() {
        // The wheel as DOM deltaY (a notch is 100): OrbitControls zooms by 0.95 per 100.
        let dy: f32 = ctx.input(|i| {
            i.events
                .iter()
                .map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => {
                        -delta.y
                            * match unit {
                                egui::MouseWheelUnit::Point => 1.0,
                                egui::MouseWheelUnit::Line => 100.0,
                                egui::MouseWheelUnit::Page => 800.0,
                            }
                    }
                    _ => 0.0,
                })
                .sum()
        });
        if dy != 0.0 {
            let s = 0.95f32.powf(dy.abs() * 0.01);
            st.orbit.zoom = if dy < 0.0 { st.orbit.zoom / s } else { st.orbit.zoom * s }.clamp(0.7, 3.0);
        }
    }

    // Hardware: the chosen kind lifts out of the arm, eased (0.45s); the exploded view
    // follows its slider directly.
    let hardware = mode == "hardware";
    let lift = |sel: usize, up: f32| if hardware && st.selected == sel { up } else { 0.0 };
    let (bz, sz) = (tween(&ctx, Id::NULL.with("tour-lift-b"), lift(0, 24.0), 0.45), tween(&ctx, Id::NULL.with("tour-lift-s"), lift(1, 26.0), 0.45));
    (st.bz, st.sz) = if mode == "assembly" { (st.separation as f32, st.separation as f32) } else { (bz, sz) };

    let ppp = ctx.pixels_per_point();
    let (w, h) = ((stage.width() * ppp).round() as usize, (stage.height() * ppp).round() as usize);
    let o = st.orbit;
    let mut hash = std::hash::DefaultHasher::new();
    use std::hash::{Hash, Hasher};
    (st.step, sample, plot, st.angle, w, h).hash(&mut hash);
    for v in [o.theta, o.phi, o.zoom, o.target.x, o.target.y, o.target.z, ppp, st.bz, st.sz] {
        v.to_bits().hash(&mut hash);
    }
    let hv = hash.finish();
    let now = ctx.input(|i| i.time);
    if st.tex.as_ref().map(|t| t.1) != Some(hv) {
        // A field or thickness switch in the same lesson cross-fades from the last image.
        if let Some((last, k)) = st.last_img.take()
            && k != key
            && k.0 == key.0
            && last.resolution() == [w, h]
        {
            match &mut st.fade_tex {
                Some(t) => t.set(last, egui::TextureOptions::LINEAR),
                None => st.fade_tex = Some(ctx.load_texture("tour-model-fade", last, egui::TextureOptions::LINEAR)),
            }
            st.fade_at = now;
        }
        let img = render_scene(st, mode, sample, plot, w, h, ppp);
        st.last_img = Some((img.clone(), key));
        match &mut st.tex {
            Some((tex, k)) => {
                tex.set(img, egui::TextureOptions::LINEAR);
                *k = hv;
            }
            None => st.tex = Some((ctx.load_texture("tour-model", img, egui::TextureOptions::LINEAR), hv)),
        }
    }
    let p = ui.painter();
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if let Some((tex, _)) = &st.tex {
        p.image(tex.id(), stage, uv, Color32::WHITE);
    }
    let fade = widgets::play(&ctx, st.fade_at, 0.0, 0.3, ease);
    if fade < 1.0
        && let Some(tex) = &st.fade_tex
    {
        p.image(tex.id(), stage, uv, Color32::from_white_alpha(((1.0 - fade) * 255.0) as u8));
    }
    // .hint and the reset button.
    let hy = stage.top() + 18.0 + 9.0;
    icons::paint(p, icons::ROTATE3D, pos2(stage.left() + 18.0 + 7.0, hy), 14.0, t.text2);
    put(p, pos2(stage.left() + 18.0 + 14.0 + 8.0, hy), Align2::LEFT_CENTER, galley(ui, "Drag to rotate", body(12.0), t.text2));
    let c = pos2(stage.right() - 12.0 - 17.0, stage.top() + 12.0 + 17.0);
    if IconBtn::new(icons::ROTATE_CCW).bg(t.surface).hover_bg(t.bg2).show(ui, c, "tour-reset").on_hover_text("Reset view").clicked() {
        st.orbit = Orbit::reset(mode);
    }
}

// ---------------------------------------------------------------- meshes

#[derive(Clone, Copy, PartialEq)]
enum Mat {
    /// MeshStandardMaterial, coloured by the vertex colour (arm, gears).
    Std,
    /// The hardware previews' polished steel.
    Steel,
    /// The bearing seal and socket recess (`0x22242a`).
    Dark,
    /// MeshBasicMaterial: the colour as is (plots, gear marks).
    Basic,
}

#[derive(Clone, Copy)]
struct Tri {
    p: [Vec3; 3],
    n: [Vec3; 3],
    c: [Vec3; 3],
    m: Mat,
}

fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

fn lin(hex: u32) -> Vec3 {
    vec3(srgb_to_linear((hex >> 16) as u8), srgb_to_linear((hex >> 8) as u8), srgb_to_linear(hex as u8))
}

/// A triangle soup in an object's local frame.
#[derive(Default, Clone)]
struct Mesh {
    tris: Vec<Tri>,
}

impl Mesh {
    fn flat(&mut self, a: Vec3, b: Vec3, c: Vec3, col: Vec3, m: Mat) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        self.tris.push(Tri { p: [a, b, c], n: [n; 3], c: [col; 3], m });
    }
    fn extend(&mut self, o: Mesh) {
        self.tris.extend(o.tris);
    }
}

/// three's `LatheGeometry` around Y (`(x sin φ, y, x cos φ)`) with its smoothed profile normals.
fn lathe(profile: &[[f32; 2]], sides: usize, y0: f32, col: Vec3, m: Mat) -> Mesh {
    let n = profile.len();
    let seg_normal = |j: usize| {
        let dx = profile[j + 1][0] - profile[j][0];
        let dy = profile[j + 1][1] - profile[j][1];
        glam::vec2(dy, -dx).normalize_or_zero()
    };
    let normals: Vec<glam::Vec2> = (0..n)
        .map(|j| {
            if j == 0 {
                seg_normal(0)
            } else if j == n - 1 {
                seg_normal(n - 2)
            } else {
                (seg_normal(j - 1) + seg_normal(j)).normalize_or_zero()
            }
        })
        .collect();
    let mut mesh = Mesh::default();
    let at = |i: usize, j: usize| {
        let phi = i as f32 / sides as f32 * std::f32::consts::TAU;
        let (s, c) = phi.sin_cos();
        let [x, y] = profile[j];
        let nn = normals[j];
        (vec3(x * s, y + y0, x * c), vec3(nn.x * s, nn.y, nn.x * c))
    };
    for i in 0..sides {
        for j in 0..n - 1 {
            let (a, na) = at(i, j);
            let (b, nb) = at(i + 1, j);
            let (c, nc) = at(i + 1, j + 1);
            let (d, nd) = at(i, j + 1);
            mesh.tris.push(Tri { p: [a, b, d], n: [na, nb, nd], c: [col; 3], m });
            mesh.tris.push(Tri { p: [b, c, d], n: [nb, nc, nd], c: [col; 3], m });
        }
    }
    mesh
}

/// hardware-preview.js `ring(outer, inner, height, y)`: a bevelled washer (or disc when inner is 0).
fn ring(outer: f32, inner: f32, height: f32, y: f32, sides: usize, col: Vec3, m: Mat) -> Mesh {
    let b = (height * 0.09).min((outer - inner) * 0.14).min(outer * 0.045);
    let h = height / 2.0;
    let profile: Vec<[f32; 2]> = if inner == 0.0 {
        vec![[0.0, -h], [outer - b, -h], [outer, -h + b], [outer, h - b], [outer - b, h], [0.0, h]]
    } else {
        vec![
            [inner, -h + b],
            [inner + b, -h],
            [outer - b, -h],
            [outer, -h + b],
            [outer, h - b],
            [outer - b, h],
            [inner + b, h],
            [inner, h - b],
            [inner, -h + b],
        ]
    };
    lathe(&profile, sides, y, col, m)
}

/// Extrude an outline with holes along +Z from z0 to z1 (flat normals, as three's
/// non-indexed ExtrudeGeometry shades). Outline and holes are 2D loops.
fn extrude(outline: &[glam::Vec2], holes: &[Vec<glam::Vec2>], z0: f32, z1: f32, col: Vec3, m: Mat) -> Mesh {
    let mut mesh = Mesh::default();
    let mut pts: Vec<[f64; 2]> = outline.iter().map(|p| [p.x as f64, p.y as f64]).collect();
    let mut hole_idx: Vec<u32> = vec![];
    for h in holes {
        hole_idx.push(pts.len() as u32);
        pts.extend(h.iter().map(|p| [p.x as f64, p.y as f64]));
    }
    let mut idx: Vec<u32> = vec![];
    earcut::Earcut::new().earcut(pts.iter().copied(), &hole_idx, &mut idx);
    let p3 = |i: u32, z: f32| vec3(pts[i as usize][0] as f32, pts[i as usize][1] as f32, z);
    for t in idx.chunks(3) {
        mesh.flat(p3(t[0], z1), p3(t[1], z1), p3(t[2], z1), col, m);
        mesh.flat(p3(t[0], z0), p3(t[2], z0), p3(t[1], z0), col, m);
    }
    let mut wall = |lp: &[glam::Vec2]| {
        for i in 0..lp.len() {
            let a = lp[i];
            let b = lp[(i + 1) % lp.len()];
            let (a0, b0, a1, b1) = (vec3(a.x, a.y, z0), vec3(b.x, b.y, z0), vec3(a.x, a.y, z1), vec3(b.x, b.y, z1));
            mesh.flat(a0, b0, b1, col, m);
            mesh.flat(a0, b1, a1, col, m);
        }
    };
    wall(outline);
    for h in holes {
        wall(h);
    }
    mesh
}

fn circle_loop(cx: f32, cy: f32, r: f32, n: usize) -> Vec<glam::Vec2> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            glam::vec2(cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// A Y-axis mesh turned so its axis is Z (`rotation.x = π/2`), then moved.
fn rot_x(mesh: &Mesh, offset: Vec3) -> Mesh {
    let f = |v: Vec3| vec3(v.x, -v.z, v.y);
    Mesh {
        tris: mesh
            .tris
            .iter()
            .map(|t| Tri { p: t.p.map(|p| f(p) + offset), n: t.n.map(f), c: t.c, m: t.m })
            .collect(),
    }
}

fn rot_z(mesh: &Mesh, angle: f32, offset: Vec3) -> Mesh {
    let (s, c) = angle.sin_cos();
    let f = |v: Vec3| vec3(v.x * c - v.y * s, v.x * s + v.y * c, v.z);
    Mesh {
        tris: mesh
            .tris
            .iter()
            .map(|t| Tri { p: t.p.map(|p| f(p) + offset), n: t.n.map(f), c: t.c, m: t.m })
            .collect(),
    }
}

/// The 608-2RS preview: outer and inner races in steel, the rubber seal between.
fn bearing() -> &'static Mesh {
    static M: OnceLock<Mesh> = OnceLock::new();
    M.get_or_init(|| {
        let steel = lin(0xbfc6d0);
        let dark = lin(0x22242a);
        let (r, b, h) = (11.0, 4.0, 7.0);
        let lip = (r - b) * 0.23;
        let mut m = ring(r, r - lip, h, 0.0, 96, steel, Mat::Steel);
        m.extend(ring(b + lip, b, h, 0.0, 96, steel, Mat::Steel));
        m.extend(ring(r - lip, b + lip, h * 0.89, 0.0, 96, dark, Mat::Dark));
        m
    })
}

/// The M4 × 16 socket head screw preview, centred on its bounds like `hardwareModel`.
fn screw() -> &'static Mesh {
    static M: OnceLock<Mesh> = OnceLock::new();
    M.get_or_init(|| {
        let steel = lin(0xbfc6d0);
        let dark = lin(0x22242a);
        let (d, r, h, shaft, pitch, key) = (4.0f32, 3.5f32, 4.0f32, 16.0f32, 0.7f32, 3.0f32);
        let core = (d * 0.33).max(d / 2.0 - pitch * 0.55);
        let mut m = ring(core, 0.0, shaft, -shaft / 2.0, 32, steel, Mat::Steel);
        // The helical thread ridge, smooth-shaded.
        let turns = (shaft / pitch - 0.9).clamp(0.01, 100.0);
        let steps = (turns * 24.0).ceil() as usize;
        let mut ring_pts: Vec<[Vec3; 3]> = vec![];
        for i in 0..=steps {
            let a = turns * std::f32::consts::TAU * i as f32 / steps as f32;
            let mut row = [Vec3::ZERO; 3];
            for (k, off) in [-1.0f32, 0.0, 1.0].iter().enumerate() {
                let radius = if *off != 0.0 { core } else { d / 2.0 };
                let y = -(shaft.min((turns * i as f32 / steps as f32 + 0.45 - off * 0.45) * pitch));
                row[k] = vec3(radius * a.cos(), y, radius * a.sin());
            }
            ring_pts.push(row);
        }
        // computeVertexNormals on the indexed strip: area-weighted face normals per vertex.
        let mut acc = vec![[Vec3::ZERO; 3]; ring_pts.len()];
        let mut faces = vec![];
        for i in 1..ring_pts.len() {
            for (a, b, c) in [((i - 1, 0), (i, 0), (i - 1, 1)), ((i, 0), (i, 1), (i - 1, 1)), ((i - 1, 1), (i, 1), (i - 1, 2)), ((i, 1), (i, 2), (i - 1, 2))] {
                let (pa, pb, pc) = (ring_pts[a.0][a.1], ring_pts[b.0][b.1], ring_pts[c.0][c.1]);
                let fnrm = (pb - pa).cross(pc - pa);
                for v in [a, b, c] {
                    acc[v.0][v.1] += fnrm;
                }
                faces.push([a, b, c]);
            }
        }
        for f in faces {
            let p = f.map(|v| ring_pts[v.0][v.1]);
            let n = f.map(|v| acc[v.0][v.1].normalize_or_zero());
            m.tris.push(Tri { p, n, c: [steel; 3], m: Mat::Steel });
        }
        // Socket head: a solid base, then the hex-recessed top, then the dark recess floor.
        m.extend(ring(r, 0.0, h * 0.47, h * 0.235, 32, steel, Mat::Steel));
        let hex_r = key / 3f32.sqrt();
        let hexagon: Vec<glam::Vec2> = (0..6).map(|i| {
            let a = -(i as f32) * std::f32::consts::TAU / 6.0;
            glam::vec2(hex_r * a.cos(), hex_r * a.sin())
        }).collect();
        // With its 0.06 bevel the extrusion spans 1.88..4.0.
        let top = extrude(&circle_loop(0.0, 0.0, r, 48), std::slice::from_ref(&hexagon), -h * 0.015, h * 0.515, steel, Mat::Steel);
        // ExtrudeGeometry.rotateX(-π/2): (x, y, z) → (x, z, -y), then up by 0.485h.
        let f = |v: Vec3| vec3(v.x, v.z + h * 0.485, -v.y);
        let fnrm = |v: Vec3| vec3(v.x, v.z, -v.y);
        m.tris.extend(top.tris.iter().map(|t| Tri { p: t.p.map(f), n: t.n.map(fnrm), c: t.c, m: t.m }));
        let floor = extrude(&hexagon, &[], 0.0, 0.0, dark, Mat::Dark);
        m.tris.extend(floor.tris.iter().map(|t| Tri { p: t.p.map(|v| vec3(v.x, h * 0.47 + 0.005, -v.y)), n: [vec3(0.0, 1.0, 0.0); 3], c: t.c, m: t.m }));
        // hardwareModel centres the group on its bounds (y from -16 to the top bevel at 4).
        let centre = -(shaft - (h * 0.985 + h * 0.015)) / 2.0;
        for t in &mut m.tris {
            for p in &mut t.p {
                p.y -= centre;
            }
        }
        m
    })
}

/// tour-gears.js `gear(teeth, color)`: involute teeth, a 4mm bore, six cutouts, a raised hub
/// and the white mark, in the gear's frame (z up).
fn gear(teeth: usize, color: u32) -> Mesh {
    let module = 1.7f32;
    let pressure = std::f32::consts::PI / 9.0;
    let involute = |a: f32| a.tan() - a;
    let pitch = teeth as f32 * module / 2.0;
    let base = pitch * pressure.cos();
    let root = pitch - 1.25 * module;
    let outer = pitch + module;
    let start = root.max(base);
    let half = std::f32::consts::PI / (2.0 * teeth as f32) + involute(pressure);
    let point = |r: f32, a: f32| glam::vec2(r * a.cos(), r * a.sin());
    let mut outline = vec![];
    for i in 0..teeth {
        let center = i as f32 * std::f32::consts::TAU / teeth as f32;
        let mut flank = vec![];
        for j in 0..=6 {
            let r = start + (outer - start) * j as f32 / 6.0;
            let offset = half - involute((base / r).min(1.0).acos());
            outline.push(point(r, center - offset));
            flank.push(point(r, center + offset));
        }
        flank.reverse();
        outline.extend(flank);
        if root < base {
            outline.push(point(root, center + half));
            outline.push(point(root, center + std::f32::consts::TAU / teeth as f32 - half));
        }
    }
    let col = lin(color);
    let mut holes = vec![circle_loop(0.0, 0.0, 4.0, 40)];
    for i in 0..6 {
        let c = point(pitch * 0.62, i as f32 * std::f32::consts::PI / 3.0);
        holes.push(circle_loop(c.x, c.y, pitch * 0.19, 40));
    }
    let mut m = extrude(&outline, &holes, -4.0, 4.0, col, Mat::Std);
    m.extend(extrude(&circle_loop(0.0, 0.0, 7.0, 40), &holes[..1], -6.5, 6.5, col, Mat::Std));
    // The mark: a white 2 × 1 × 0.25 box at (5.5, 0, 6.7).
    let white = vec3(1.0, 1.0, 1.0);
    let bx = |x: f32, y: f32, z: f32| vec3(5.5 + x, y, 6.7 + z);
    let (hx, hy, hz) = (1.0, 0.5, 0.125);
    let c = [
        bx(-hx, -hy, -hz),
        bx(hx, -hy, -hz),
        bx(hx, hy, -hz),
        bx(-hx, hy, -hz),
        bx(-hx, -hy, hz),
        bx(hx, -hy, hz),
        bx(hx, hy, hz),
        bx(-hx, hy, hz),
    ];
    for f in [[4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]] {
        m.flat(c[f[0]], c[f[1]], c[f[2]], white, Mat::Basic);
        m.flat(c[f[0]], c[f[2]], c[f[3]], white, Mat::Basic);
    }
    m
}

fn gears() -> &'static (Mesh, Mesh) {
    static G: OnceLock<(Mesh, Mesh)> = OnceLock::new();
    G.get_or_init(|| (gear(20, 0xe37d32), gear(40, 0x217b99)))
}

/// One thickness of `roller-arm.json`.
struct Sample {
    mass: f32,
    points: Vec<Vec3>,
    tris: Vec<[u32; 3]>,
    stress: Vec<f32>,
    disp: Vec<f32>,
    /// EdgesGeometry(geometry, 32): boundary edges and creases over 32°.
    edges: Vec<(Vec3, Vec3)>,
}

impl Sample {
    fn values(&self, plot: usize) -> &[f32] {
        if plot == 1 { &self.stress } else { &self.disp }
    }
    fn limit(&self, plot: usize) -> f32 {
        self.values(plot).iter().copied().fold(0.0, f32::max)
    }
}

fn arm_samples() -> &'static [Sample; 2] {
    static S: OnceLock<[Sample; 2]> = OnceLock::new();
    S.get_or_init(|| {
        let mut it = ARM_DATA.split('#').map(|s| {
            let mut sec = s.split(';');
            let _mm = sec.next();
            let nums = |s: Option<&str>| -> Vec<f32> { s.unwrap_or("").split_ascii_whitespace().map(|n| n.parse().unwrap_or(0.0)).collect() };
            let mass = nums(sec.next())[0];
            let points: Vec<Vec3> = nums(sec.next()).chunks(3).map(|c| vec3(c[0], c[1], c[2])).collect();
            let tris: Vec<[u32; 3]> = nums(sec.next()).chunks(3).map(|c| [c[0] as u32, c[1] as u32, c[2] as u32]).collect();
            let stress = nums(sec.next());
            let disp = nums(sec.next());
            let edges = feature_edges(&points, &tris, 32.0);
            Sample { mass, points, tris, stress, disp, edges }
        });
        [it.next().unwrap(), it.next().unwrap()]
    })
}

/// three's EdgesGeometry: edges used by one triangle, or by two whose normals differ by more than `deg`.
fn feature_edges(points: &[Vec3], tris: &[[u32; 3]], deg: f32) -> Vec<(Vec3, Vec3)> {
    use std::collections::HashMap;
    let key = |p: Vec3| ((p.x * 1e4).round() as i64, (p.y * 1e4).round() as i64, (p.z * 1e4).round() as i64);
    let thresh = deg.to_radians().cos();
    let mut map: HashMap<((i64, i64, i64), (i64, i64, i64)), (Vec3, Vec3, Vec3, Option<Vec3>)> = HashMap::new();
    for t in tris {
        let [a, b, c] = t.map(|i| points[i as usize]);
        let n = (b - a).cross(c - a).normalize_or_zero();
        for (p, q) in [(a, b), (b, c), (c, a)] {
            let (kp, kq) = (key(p), key(q));
            let k = if kp < kq { (kp, kq) } else { (kq, kp) };
            map.entry(k).and_modify(|e| e.3 = Some(n)).or_insert((p, q, n, None));
        }
    }
    map.into_values()
        .filter(|(_, _, n0, n1)| match n1 {
            None => true,
            Some(n1) => n0.dot(*n1) <= thresh,
        })
        .map(|(p, q, _, _)| (p, q))
        .collect()
}

/// The arm as triangles: flat-shaded standard material, or the plot's vertex colours.
fn arm_mesh(sample: &Sample, plot: Option<usize>) -> Mesh {
    let colors: Vec<Vec3> = PALETTE.iter().map(|&c| lin(c)).collect();
    let limit = arm_samples()[0].limit(plot.unwrap_or(0));
    let vcol = |i: u32| -> Vec3 {
        match plot {
            None => lin(0x287a94),
            Some(pl) => {
                let v = sample.values(pl).get(i as usize).copied().unwrap_or(0.0);
                let n = v / limit * (colors.len() - 1) as f32;
                let k = (n.floor().max(0.0) as usize).min(colors.len() - 2);
                colors[k].lerp(colors[k + 1], n - k as f32)
            }
        }
    };
    let m = if plot.is_some() { Mat::Basic } else { Mat::Std };
    Mesh {
        tris: sample
            .tris
            .iter()
            .map(|t| {
                let p = t.map(|i| sample.points[i as usize]);
                let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
                Tri { p, n: [n; 3], c: t.map(vcol), m }
            })
            .collect(),
    }
}

// ---------------------------------------------------------------- rasteriser

/// The directional light at (-30, -50, 100).
fn sun() -> Vec3 {
    vec3(-30.0, -50.0, 100.0).normalize()
}

/// Linear colour for a surface point. Fitted to the old three.js renders (room
/// environment, the sun and a hemisphere light whose sky is +Y).
fn shade(m: Mat, c: Vec3, n: Vec3, v: Vec3) -> Vec3 {
    let diffuse = |n: Vec3| 1.35 * n.dot(sun()).max(0.0) + 0.54 + 0.386 * n.y;
    match m {
        Mat::Basic => c,
        Mat::Std => c * diffuse(n) + Vec3::splat((0.035 - 0.035 * n.x + 0.022 * n.y).max(0.0)),
        Mat::Dark => c * diffuse(n) + Vec3::splat(0.02 + 0.05 * n.z.max(0.0)),
        Mat::Steel => {
            // The room environment's reflection: fitted to the old bearing render. The
            // room's ceiling lies along world +Y; the white glints are the sun's highlight.
            let r = 2.0 * n.dot(v) * n - v;
            let side = 0.283 + 0.928 * r.y * r.y + 0.327 * r.y;
            let w = ((r.z + 0.61) / 1.22).clamp(0.0, 1.0);
            let w = w * w * (3.0 - 2.0 * w);
            let env = side * (1.0 - w) + 0.7 * w;
            let glint = 3.0 * ((r.dot(sun()) - 1.0) / 0.025).exp();
            c * (env + glint)
        }
    }
}

struct Camera {
    right: Vec3,
    up: Vec3,
    fwd: Vec3,
    target: Vec3,
    /// Samples per world unit.
    scale: f32,
    w: usize,
    h: usize,
}

impl Camera {
    fn new(o: &Orbit, w: usize, h: usize) -> Self {
        let fwd = -o.eye();
        let right = fwd.cross(Vec3::Z).normalize_or(Vec3::X);
        let up = right.cross(fwd);
        // OrthographicCamera(-70, 70, 70h/w, -70h/w) at `zoom`.
        Self { right, up, fwd, target: o.target, scale: w as f32 / (140.0 / o.zoom), w, h }
    }
    fn project(&self, p: Vec3) -> Vec3 {
        let d = p - self.target;
        vec3(self.w as f32 / 2.0 + d.dot(self.right) * self.scale, self.h as f32 / 2.0 - d.dot(self.up) * self.scale, d.dot(self.fwd))
    }
}

/// Draw the lesson's parts into an RGBA image of `w × h` device pixels (2×2 supersampled).
fn render_scene(st: &TutorialState, mode: &str, sample: usize, plot: usize, w: usize, h: usize, ppp: f32) -> ColorImage {
    let ss = 2usize;
    let (sw, sh) = (w * ss, h * ss);
    let cam = Camera::new(&st.orbit, sw, sh);
    let mut tris: Vec<Tri> = vec![];
    let mut lines: Vec<(Vec3, Vec3)> = vec![];
    let mut line_alpha = 0.58;
    if mode == "motion" {
        let (pinion, wheel) = gears();
        let a = st.angle as f32 * std::f32::consts::PI / 180.0;
        let module = 1.7;
        tris.extend(rot_z(pinion, a, vec3(-20.0 * module, 0.0, 0.0)).tris);
        tris.extend(rot_z(wheel, std::f32::consts::PI / 40.0 - a / 2.0, vec3(10.0 * module, 0.0, 0.0)).tris);
    } else {
        let plotted = mode == "study" || mode == "history";
        let s = &arm_samples()[sample];
        if mode != "research" {
            tris.extend(arm_mesh(s, plotted.then_some(plot)).tris);
            lines.extend(s.edges.iter().copied());
            if plotted {
                line_alpha = 0.38;
            }
        }
        let show_bearing = matches!(mode, "welcome" | "research" | "assembly" | "hardware");
        let lifted = matches!(mode, "assembly" | "hardware");
        if show_bearing {
            let bz = if lifted { st.bz } else { 0.0 };
            tris.extend(rot_x(bearing(), vec3(39.0, 0.0, bz)).tris);
            if mode != "research" {
                let sz = if lifted { st.sz } else { 0.0 };
                for x in [-49.0, -36.0] {
                    for y in [-10.0, 10.0] {
                        tris.extend(rot_x(screw(), vec3(x, y, -2.0 + sz)).tris);
                    }
                }
            }
        }
    }

    // Project once, then rasterise in horizontal bands on every core.
    let v = -cam.fwd;
    let proj: Vec<([Vec3; 3], &Tri, f32)> = tris
        .iter()
        .filter_map(|t| {
            let s = t.p.map(|p| cam.project(p));
            let area = (s[1].x - s[0].x) * (s[2].y - s[0].y) - (s[1].y - s[0].y) * (s[2].x - s[0].x);
            (area.abs() >= 1e-8).then_some((s, t, 1.0 / area))
        })
        .collect();
    let segs: Vec<(Vec3, Vec3)> = lines.iter().map(|(a, b)| (cam.project(*a), cam.project(*b))).collect();
    let line_c = lin(0x12324a).map(linear_to_srgb);
    let half = (ss as f32 * ppp * 0.5).max(0.5);
    let bias = 0.6;
    let mut out = vec![0u8; w * h * 4];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
    let band_rows = h.div_ceil(threads).max(1);
    // One band: output rows `r0..r0 + rows` (supersampled rows `r0 * ss..`).
    let band = |r0: usize, out: &mut [u8]| {
        let rows = out.len() / (w * 4);
        let (y0, bh) = (r0 * ss, rows * ss);
        let n = sw * bh;
        let mut depth = vec![f32::INFINITY; n];
        let mut color = vec![Vec3::ZERO; n];
        for (s, t, inv) in &proj {
            let miny = s.iter().map(|p| p.y).fold(f32::INFINITY, f32::min).floor().max(y0 as f32) as usize;
            let maxy = (s.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max).ceil() as isize).min((y0 + bh) as isize - 1);
            if maxy < miny as isize {
                continue;
            }
            let minx = s.iter().map(|p| p.x).fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
            let maxx = (s.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max).ceil() as isize).min(sw as isize - 1);
            if maxx < 0 {
                continue;
            }
            for y in miny..=maxy as usize {
                let py = y as f32 + 0.5;
                for x in minx..=maxx as usize {
                    let px = x as f32 + 0.5;
                    let w0 = ((s[1].x - px) * (s[2].y - py) - (s[1].y - py) * (s[2].x - px)) * inv;
                    let w1 = ((s[2].x - px) * (s[0].y - py) - (s[2].y - py) * (s[0].x - px)) * inv;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-5 || w1 < -1e-5 || w2 < -1e-5 {
                        continue;
                    }
                    let d = w0 * s[0].z + w1 * s[1].z + w2 * s[2].z;
                    let i = (y - y0) * sw + x;
                    if d >= depth[i] {
                        continue;
                    }
                    depth[i] = d;
                    let mut nn = (t.n[0] * w0 + t.n[1] * w1 + t.n[2] * w2).normalize_or_zero();
                    if nn.dot(v) < 0.0 {
                        nn = -nn;
                    }
                    let c = t.c[0] * w0 + t.c[1] * w1 + t.c[2] * w2;
                    color[i] = shade(t.m, c, nn, v);
                }
            }
        }
        // Edge lines, 1px wide, depth-tested.
        let mut line = vec![false; n];
        for (pa, pb) in &segs {
            if pa.y.max(pb.y) + half < y0 as f32 || pa.y.min(pb.y) - half > (y0 + bh) as f32 {
                continue;
            }
            let len = ((pb.x - pa.x).powi(2) + (pb.y - pa.y).powi(2)).sqrt();
            let steps = (len * 2.0).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let q = pa.lerp(*pb, k as f32 / steps as f32);
                let (x0, x1) = ((q.x - half).floor().max(0.0) as usize, ((q.x + half).ceil() as isize).min(sw as isize - 1));
                let (ya, yb) = ((q.y - half).floor().max(y0 as f32) as usize, ((q.y + half).ceil() as isize).min((y0 + bh) as isize - 1));
                if x1 < 0 || yb < ya as isize {
                    continue;
                }
                for y in ya..=yb as usize {
                    for x in x0..=x1 as usize {
                        let (dx, dy) = (x as f32 + 0.5 - q.x, y as f32 + 0.5 - q.y);
                        if dx * dx + dy * dy > half * half {
                            continue;
                        }
                        let i = (y - y0) * sw + x;
                        if q.z <= depth[i] + bias {
                            line[i] = true;
                        }
                    }
                }
            }
        }
        let k = 1.0 / (ss * ss) as f32;
        for py in 0..rows {
            for px in 0..w {
                let (mut r, mut g, mut b, mut a) = (0.0, 0.0, 0.0, 0.0);
                for sy in 0..ss {
                    for sx in 0..ss {
                        let i = (py * ss + sy) * sw + px * ss + sx;
                        let mut c = Vec3::ZERO;
                        let mut cov = 0.0;
                        if depth[i].is_finite() {
                            c = color[i].map(linear_to_srgb);
                            cov = 1.0;
                        }
                        if line[i] {
                            c = c * (cov * (1.0 - line_alpha)) + line_c * line_alpha;
                            cov = cov + line_alpha * (1.0 - cov);
                        } else {
                            c *= cov;
                        }
                        r += c.x;
                        g += c.y;
                        b += c.z;
                        a += cov;
                    }
                }
                let o = (py * w + px) * 4;
                out[o] = (r * k * 255.0).round() as u8;
                out[o + 1] = (g * k * 255.0).round() as u8;
                out[o + 2] = (b * k * 255.0).round() as u8;
                out[o + 3] = (a * k * 255.0).round() as u8;
            }
        }
    };
    let band = &band;
    std::thread::scope(|scope| {
        for (i, chunk) in out.chunks_mut(band_rows * w * 4).enumerate() {
            scope.spawn(move || band(i * band_rows, chunk));
        }
    });
    ColorImage::from_rgba_premultiplied([w, h], &out)
}

// ---------------------------------------------------------------- data

/// `roller-arm.json`: per thickness "mm;mass g;points xyz;triangle indices;Stress;Displacement", samples split by `#`.
const ARM_DATA: &str = "8;68.9;-57 -12 4 -57 12 4 -57 -12 -4 -57 12 -4 -51 -18 4 51 -18 4 57 -12 4 57 12 4 51 18 4 -51 18 4 -46.75 -10 4 -33.75 -10 4 -14 0 4 5 0 4 \
24 0 4 50 0 4 -46.75 10 4 -33.75 10 4 -51 -18 -4 -51 18 -4 51 -18 -4 57 -12 -4 57 12 -4 51 18 -4 -46.75 -10 -4 -33.75 -10 -4 -14 0 -4 5 0 -4 \
24 0 -4 50 0 -4 -46.75 10 -4 -33.75 10 -4 -57 -9.1949 4 -57 -5.3285 4 -57 0 4 -57 5.3285 4 -57 9.1949 4 -57 -12 -2 -57 -12 0 -57 -12 2 -57 \
-9.1949 -4 -57 -5.3285 -4 -57 0 -4 -57 5.3285 -4 -57 9.1949 -4 -57 12 -2 -57 12 0 -57 12 2 -56.5433 -14.2961 4 -55.2426 -16.2426 4 -53.2961 \
-17.5433 4 -47.9871 -18 4 -43.7642 -18 4 -37.8185 -18 4 -30.3126 -18 4 -22.7345 -18 4 -15.1563 -18 4 -7.5782 -18 4 0 -18 4 7.5782 -18 4 \
15.1563 -18 4 22.7345 -18 4 30.3126 -18 4 37.8185 -18 4 43.7642 -18 4 47.9871 -18 4 56.5433 -14.2961 4 55.2426 -16.2426 4 53.2961 -17.5433 4 \
57 -9.1949 4 57 -5.3285 4 57 0 4 57 5.3285 4 57 9.1949 4 56.5433 14.2961 4 55.2426 16.2426 4 53.2961 17.5433 4 -47.9871 18 4 -43.7642 18 4 \
-37.8185 18 4 -30.3126 18 4 -22.7345 18 4 -15.1563 18 4 -7.5782 18 4 0 18 4 7.5782 18 4 15.1563 18 4 22.7345 18 4 30.3126 18 4 37.8185 18 4 \
43.7642 18 4 47.9871 18 4 -56.5433 14.2961 4 -55.2426 16.2426 4 -53.2961 17.5433 4 -47.5971 -8.2409 4 -49.5007 -7.8064 4 -51.0272 -9.0238 4 \
-51.0272 -10.9762 4 -49.5007 -12.1936 4 -47.5971 -11.7591 4 -34.5971 -8.2409 4 -36.5007 -7.8064 4 -38.0272 -9.0238 4 -38.0272 -10.9762 4 \
-36.5007 -12.1936 4 -34.5971 -11.7591 4 -14.5328 2.6788 4 -16.0503 4.9497 4 -18.3212 6.4672 4 -21 7 4 -23.6788 6.4672 4 -25.9497 4.9497 4 \
-27.4672 2.6788 4 -28 0 4 -27.4672 -2.6788 4 -25.9497 -4.9497 4 -23.6788 -6.4672 4 -21 -7 4 -18.3212 -6.4672 4 -16.0503 -4.9497 4 -14.5328 \
-2.6788 4 4.4672 2.6788 4 2.9497 4.9497 4 .6788 6.4672 4 -2 7 4 -4.6788 6.4672 4 -6.9497 4.9497 4 -8.4672 2.6788 4 -9 0 4 -8.4672 -2.6788 4 \
-6.9497 -4.9497 4 -4.6788 -6.4672 4 -2 -7 4 .6788 -6.4672 4 2.9497 -4.9497 4 4.4672 -2.6788 4 23.4672 2.6788 4 21.9497 4.9497 4 19.6788 \
6.4672 4 17 7 4 14.3212 6.4672 4 12.0503 4.9497 4 10.5328 2.6788 4 10 0 4 10.5328 -2.6788 4 12.0503 -4.9497 4 14.3212 -6.4672 4 17 -7 4 \
19.6788 -6.4672 4 21.9497 -4.9497 4 23.4672 -2.6788 4 49.1627 4.2095 4 46.7782 7.7782 4 43.2095 10.1627 4 39 11 4 34.7905 10.1627 4 31.2218 \
7.7782 4 28.8373 4.2095 4 28 0 4 28.8373 -4.2095 4 31.2218 -7.7782 4 34.7905 -10.1627 4 39 -11 4 43.2095 -10.1627 4 46.7782 -7.7782 4 \
49.1627 -4.2095 4 -47.5971 11.7591 4 -49.5007 12.1936 4 -51.0272 10.9762 4 -51.0272 9.0238 4 -49.5007 7.8064 4 -47.5971 8.2409 4 -34.5971 \
11.7591 4 -36.5007 12.1936 4 -38.0272 10.9762 4 -38.0272 9.0238 4 -36.5007 7.8064 4 -34.5971 8.2409 4 -56.5433 -14.2961 -4 -55.2426 -16.2426 \
-4 -53.2961 -17.5433 -4 -51 -18 -2 -51 -18 0 -51 -18 2 -51 18 -2 -51 18 0 -51 18 2 -56.5433 14.2961 -4 -55.2426 16.2426 -4 -53.2961 17.5433 \
-4 -47.9871 -18 -4 -43.7642 -18 -4 -37.8185 -18 -4 -30.3126 -18 -4 -22.7345 -18 -4 -15.1563 -18 -4 -7.5782 -18 -4 0 -18 -4 7.5782 -18 -4 \
15.1563 -18 -4 22.7345 -18 -4 30.3126 -18 -4 37.8185 -18 -4 43.7642 -18 -4 47.9871 -18 -4 56.5433 -14.2961 -4 55.2426 -16.2426 -4 53.2961 \
-17.5433 -4 57 -9.1949 -4 57 -5.3285 -4 57 0 -4 57 5.3285 -4 57 9.1949 -4 56.5433 14.2961 -4 55.2426 16.2426 -4 53.2961 17.5433 -4 -47.9871 \
18 -4 -43.7642 18 -4 -37.8185 18 -4 -30.3126 18 -4 -22.7345 18 -4 -15.1563 18 -4 -7.5782 18 -4 0 18 -4 7.5782 18 -4 15.1563 18 -4 22.7345 18 \
-4 30.3126 18 -4 37.8185 18 -4 43.7642 18 -4 47.9871 18 -4 -47.5971 -8.2409 -4 -49.5007 -7.8064 -4 -51.0272 -9.0238 -4 -51.0272 -10.9762 -4 \
-49.5007 -12.1936 -4 -47.5971 -11.7591 -4 -34.5971 -8.2409 -4 -36.5007 -7.8064 -4 -38.0272 -9.0238 -4 -38.0272 -10.9762 -4 -36.5007 -12.1936 \
-4 -34.5971 -11.7591 -4 -14.5328 2.6788 -4 -16.0503 4.9497 -4 -18.3212 6.4672 -4 -21 7 -4 -23.6788 6.4672 -4 -25.9497 4.9497 -4 -27.4672 \
2.6788 -4 -28 0 -4 -27.4672 -2.6788 -4 -25.9497 -4.9497 -4 -23.6788 -6.4672 -4 -21 -7 -4 -18.3212 -6.4672 -4 -16.0503 -4.9497 -4 -14.5328 \
-2.6788 -4 4.4672 2.6788 -4 2.9497 4.9497 -4 .6788 6.4672 -4 -2 7 -4 -4.6788 6.4672 -4 -6.9497 4.9497 -4 -8.4672 2.6788 -4 -9 0 -4 -8.4672 \
-2.6788 -4 -6.9497 -4.9497 -4 -4.6788 -6.4672 -4 -2 -7 -4 .6788 -6.4672 -4 2.9497 -4.9497 -4 4.4672 -2.6788 -4 23.4672 2.6788 -4 21.9497 \
4.9497 -4 19.6788 6.4672 -4 17 7 -4 14.3212 6.4672 -4 12.0503 4.9497 -4 10.5328 2.6788 -4 10 0 -4 10.5328 -2.6788 -4 12.0503 -4.9497 -4 \
14.3212 -6.4672 -4 17 -7 -4 19.6788 -6.4672 -4 21.9497 -4.9497 -4 23.4672 -2.6788 -4 49.1627 4.2095 -4 46.7782 7.7782 -4 43.2095 10.1627 -4 \
39 11 -4 34.7905 10.1627 -4 31.2218 7.7782 -4 28.8373 4.2095 -4 28 0 -4 28.8373 -4.2095 -4 31.2218 -7.7782 -4 34.7905 -10.1627 -4 39 -11 -4 \
43.2095 -10.1627 -4 46.7782 -7.7782 -4 49.1627 -4.2095 -4 -47.5971 11.7591 -4 -49.5007 12.1936 -4 -51.0272 10.9762 -4 -51.0272 9.0238 -4 \
-49.5007 7.8064 -4 -47.5971 8.2409 -4 -34.5971 11.7591 -4 -36.5007 12.1936 -4 -38.0272 10.9762 -4 -38.0272 9.0238 -4 -36.5007 7.8064 -4 \
-34.5971 8.2409 -4 51 -18 -2 51 -18 0 51 -18 2 51 18 -2 51 18 0 51 18 2 57 -12 -2 57 -12 0 57 -12 2 57 12 -2 57 12 0 57 12 2 -46.75 -10 -2 \
-46.75 -10 0 -46.75 -10 2 -33.75 -10 -2 -33.75 -10 0 -33.75 -10 2 -14 0 -1.3333 -14 0 1.3333 5 0 -1.3333 5 0 1.3333 24 0 -1.3333 24 0 1.3333 \
50 0 0 -46.75 10 -2 -46.75 10 0 -46.75 10 2 -33.75 10 -2 -33.75 10 0 -33.75 10 2 -57 8.1133 -.0089 -57 -8.1133 -.0089 -57 2.6843 -.0133 -57 \
-2.681 -.0037 -57 -10.6616 1.9982 -57 10.6616 1.9982 -57 -10.6616 -2.0018 -57 10.6616 -2.0018 -48.3096 -5.2988 4 -39.0325 6.586 4 -34.618 \
5.7981 4 -34.8429 -5.9772 4 -45.1961 -7.8587 4 -26.2855 -8.0045 4 -26.3881 7.5652 4 -40.3815 10.1094 4 52.9741 -13.6373 4 53.6514 14.7802 4 \
-48.3998 5.9772 4 -45.5711 -11.8738 4 9.3471 -4.6262 4 -9.7328 -5.7335 4 5.6584 5.6109 4 -13.2672 5.7335 4 -38.9036 -6.5679 4 -52.0346 \
-13.4009 4 -52.0346 13.4009 4 -52.3712 -6.8147 4 -51.8324 7.111 4 -7.1284 7.6752 4 4.0529 -7.9473 4 11.78 7.6898 4 22.1128 -7.9807 4 22.1128 \
7.9807 4 -15.8716 -7.6752 4 -18.1978 11.2508 4 -4.7264 -11.2508 4 -53.1482 10.2032 4 -53.41 -10.2351 4 51.8858 -7.8628 4 51.0182 8.0559 4 \
-47.874 14.8758 4 -48.1978 -14.4262 4 47.0589 -12.061 4 47.0589 12.061 4 15.3105 -10.24 4 .8638 10.289 4 -39.6115 -13.834 4 -39.4869 13.4563 \
4 -44.6902 7.9549 4 -44.3634 12.3079 4 7.507 -1.833 4 -11.4407 -1.9785 4 -11.5509 1.9658 4 7.431 1.9691 4 -31.6172 2.0837 4 -32.3798 -8.8205 \
4 -32.4953 8.279 4 25.5321 6.0094 4 25.5321 -6.0094 4 52.9943 2.5662 4 53.0699 -2.5746 4 -41.7112 -10.4235 4 41.1736 -13.8915 4 41.1736 \
13.8915 4 19.3301 11.1203 4 19.4568 -11.2519 4 -4.2415 10.874 4 -31.6793 -2.1242 4 -23.5867 -10.3741 4 -15.4673 8.1921 4 .2991 -10.6962 4 \
14.695 10.5975 4 3.1284 7.6752 4 -18.7285 -10.8772 4 -23.6303 10.3011 4 10.0933 -9.6018 4 -7.5175 -8.1921 4 31.5302 12.549 4 31.5302 -12.549 \
4 -28.1133 -11.5502 4 -29.7825 11.5235 4 -36.9827 .1501 4 -29.7445 5.9819 4 -29.7287 -5.8324 4 -51.0427 -1.0502 4 35.7709 13.9339 4 35.7709 \
-13.9339 4 -11.5204 -10.5471 4 -11.3981 10.5467 4 -44.0697 -.0134 4 54.3518 9.7787 4 26 1.7902 4 26 -1.7902 4 50.1828 14.0712 4 48.5653 \
-15.3385 4 7.5235 11.1678 4 -53.055 3.4733 4 4.4047 -12.8491 4 25.8321 11.9325 4 25.845 -11.9459 4 -31.7652 -11.8197 4 6.4029 -5.2728 4 \
-13.1914 -5.5938 4 -9.7936 5.5916 4 9.1627 5.6777 4 -54.3334 -16.9888 -1.9758 -55.9888 -15.3334 1.9758 -56.6665 -13.9724 -.9715 -53.1219 \
-17.6123 .9176 -56.6981 -13.8793 .963 -53.0123 -17.6525 -.9645 -55.9888 -15.3334 -2.1973 -55.2617 -16.2235 -.0819 -54.3334 -16.9888 2.1973 \
-52.3469 -17.8469 2.9126 -52.5771 -17.789 -2.7274 -56.7924 -13.5648 2.7267 -56.8477 -13.3433 -2.9101 -55.9888 15.3334 -1.9758 -54.3334 \
16.9888 1.9758 -52.9723 17.6666 -.972 -56.6123 14.1219 .9176 -56.6525 14.0123 -.9645 -52.8793 17.6981 .963 -54.3334 16.9888 -2.1973 -55.2236 \
16.2616 -.0819 -55.9888 15.3334 2.1973 -56.789 13.5771 -2.7274 -56.8469 13.3469 2.9126 -52.5648 17.7924 2.7267 -52.3414 17.8481 -2.9158 \
-48.3096 -5.2988 -4 -39.0325 6.586 -4 -34.618 5.7981 -4 -34.8429 -5.9772 -4 -45.1961 -7.8587 -4 -26.2855 -8.0045 -4 -26.3881 7.5652 -4 \
-40.3815 10.1094 -4 52.9741 -13.6373 -4 53.6514 14.7802 -4 -48.3998 5.9772 -4 -45.5711 -11.8738 -4 9.3471 -4.6262 -4 -9.8073 -5.7187 -4 \
-13.3416 5.7187 -4 5.6584 5.6109 -4 -38.9036 -6.5679 -4 -52.0346 -13.4009 -4 -52.0346 13.4009 -4 -52.3712 -6.8147 -4 -51.8324 7.111 -4 \
-7.1284 7.6752 -4 4.0529 -7.9473 -4 11.78 7.6898 -4 22.1128 -7.9807 -4 22.1128 7.9807 -4 -15.8716 -7.6752 -4 -18.1978 11.2508 -4 -4.7264 \
-11.2508 -4 -53.1482 10.2032 -4 -53.41 -10.2351 -4 51.8858 -7.8628 -4 51.0182 8.0559 -4 -47.874 14.8758 -4 -48.1978 -14.4262 -4 47.0589 \
-12.061 -4 47.0589 12.061 -4 15.3105 -10.24 -4 .8638 10.289 -4 -39.6115 -13.834 -4 -39.4869 13.4563 -4 -44.6902 7.9549 -4 -44.3634 12.3079 \
-4 -11.5151 -1.9891 -4 7.507 -1.833 -4 7.431 1.9691 -4 -11.5721 1.9622 -4 -31.6172 2.0837 -4 -32.3798 -8.8205 -4 -32.4953 8.279 -4 25.5321 \
6.0094 -4 25.5321 -6.0094 -4 52.9943 2.5662 -4 53.0699 -2.5746 -4 -41.7112 -10.4235 -4 41.1736 -13.8915 -4 41.1736 13.8915 -4 19.3301 \
11.1203 -4 19.4568 -11.2519 -4 -4.2415 10.874 -4 -31.6793 -2.1242 -4 -23.5867 -10.3741 -4 -15.4822 8.1892 -4 .2991 -10.6962 -4 -18.7285 \
-10.8772 -4 14.695 10.5975 -4 3.1284 7.6752 -4 -23.6303 10.3011 -4 10.0933 -9.6018 -4 -7.5324 -8.1892 -4 31.5302 12.549 -4 31.5302 -12.549 \
-4 -28.1133 -11.5502 -4 -29.7825 11.5235 -4 -36.9827 .1501 -4 -29.7445 5.9819 -4 -29.7287 -5.8324 -4 -51.0427 -1.0502 -4 35.7709 13.9339 -4 \
35.7709 -13.9339 -4 -11.5315 -10.5449 -4 -11.4093 10.5445 -4 -44.0697 -.0134 -4 54.3518 9.7787 -4 26 1.7902 -4 26 -1.7902 -4 50.1828 14.0712 \
-4 48.5653 -15.3385 -4 7.5235 11.1678 -4 -53.055 3.4733 -4 4.4047 -12.8491 -4 25.8321 11.9325 -4 25.845 -11.9459 -4 -31.7652 -11.8197 -4 \
6.4029 -5.2728 -4 -13.2181 -5.5927 -4 -9.8114 5.5882 -4 9.1627 5.6777 -4 -45.5936 -18 .1667 44.9004 -18 -.6 40.7913 -18 0 -40.7913 -18 0 \
-34.0302 -18 0 34.0302 -18 0 -49.0946 -18 .0278 48.2341 -18 .4857 26.5236 -18 0 -26.5236 -18 0 18.9454 -18 0 -18.9454 -18 0 -11.3672 -18 0 \
-3.7891 -18 0 3.7891 -18 0 11.3672 -18 0 -44.9004 18 .6 44.9004 18 -.6 40.7913 18 0 -40.7913 18 0 -34.0302 18 0 34.0302 18 0 -48.2341 18 \
-.4857 48.2341 18 .4857 -26.5236 18 0 26.5236 18 0 18.9454 18 0 -18.9454 18 0 -11.3672 18 0 -3.7891 18 0 3.7891 18 0 11.3672 18 0 54.3334 \
-16.9888 -1.9758 55.9888 -15.3334 1.9758 56.6122 -14.122 -.9175 52.9725 -17.6665 .9715 52.8793 -17.6981 -.9641 56.6525 -14.0122 .9655 \
54.3334 -16.9888 2.1973 55.2235 -16.2617 .0819 55.9888 -15.3334 -2.1973 52.3433 -17.8477 2.9101 56.789 -13.5771 2.7275 52.5648 -17.7924 \
-2.7268 56.8469 -13.3469 -2.9126 55.9888 15.3334 -1.9758 54.3334 16.9888 1.9758 53.122 17.6122 -.9175 56.6665 13.9725 .9715 56.6981 13.8792 \
-.9644 53.0122 17.6525 .9655 55.9888 15.3334 2.1973 55.2617 16.2235 .0819 54.3334 16.9888 -2.1973 56.8477 13.3433 2.9101 56.7927 13.5635 \
-2.731 52.5771 17.789 2.7275 52.3469 17.8469 -2.9126 57 8.1133 -.0089 57 -8.1133 .0089 57 2.6786 -.0129 57 -2.682 -.0007 57 -10.6616 2.0018 \
57 10.6616 1.9982 57 -10.6616 -1.9982 57 10.6616 -2.0018 -51.2446 -9.8436 -2.4775 -50.4908 -11.6852 2.2318 -50.6249 -8.4437 1.9185 -47.4756 \
-8.3451 -.951 -47.5026 -11.6794 -.9288 -47.416 -11.5979 .7335 -49.5303 -12.1866 0 -51.1903 -10.515 .269 -47.3473 -8.4733 1.0176 -48.9753 \
-7.7501 .2057 -51.2434 -10.1719 2.4099 -48.8822 -7.7531 -2.0347 -48.429 -12.1763 -2.3551 -48.4568 -7.8165 2.3804 -48.4993 -12.1936 2.4246 \
-50.4846 -8.3093 -.7729 -50.4824 -11.6926 -2.2313 -50.4762 -8.3019 -2.8137 -47.2361 -8.6032 -2.51 -47.2241 -11.3815 -2.5246 -47.0886 -8.8129 \
2.8538 -38.2446 -9.8436 -2.4775 -37.4908 -11.6852 2.2318 -37.6249 -8.4437 1.9185 -34.4756 -8.3451 -.951 -34.5026 -11.6794 -.9288 -34.416 \
-11.5979 .7335 -36.5303 -12.1866 0 -38.1903 -10.515 .269 -34.3473 -8.4733 1.0176 -35.9753 -7.7501 .2057 -38.2434 -10.1719 2.4099 -35.8822 \
-7.7531 -2.0347 -35.429 -12.1763 -2.3551 -35.4568 -7.8165 2.3804 -35.4993 -12.1936 2.4246 -37.4846 -8.3093 -.7729 -37.4824 -11.6926 -2.2313 \
-37.4762 -8.3019 -2.8137 -34.2361 -8.6032 -2.51 -34.2241 -11.3815 -2.5246 -34.0886 -8.8129 2.8538 -14.5303 -2.6726 0 -14.4851 2.5605 .0005 \
-17.1548 -5.8493 1.705 -26.821 3.8879 1.6542 -24.889 -5.8203 -1.6385 -22.3656 6.8655 -1.6385 -27.8655 -1.3656 -1.6385 -17.1545 5.8491 1.7051 \
-19.6344 -6.8655 -1.6385 -26.8203 -3.889 1.6385 -22.3656 -6.8655 1.6385 -26.8203 3.889 -1.6385 -22.3656 6.8655 1.6385 -17.1529 5.8481 \
-1.7036 -24.8946 5.8165 1.6347 -27.8653 -1.3664 1.6546 -26.824 -3.8834 -1.6347 -24.8834 -5.824 1.6347 -27.8642 1.3722 -1.6347 -19.6579 \
-6.8701 1.7015 -17.1546 -5.8492 -1.7046 -19.6683 6.8722 -1.7259 -27.8664 1.3609 1.6552 -24.8834 5.824 -1.6347 -19.6576 6.8701 1.7014 \
-22.3656 -6.8655 -1.6385 -15.2576 4.0031 1.7156 -15.2576 4.0031 -1.7156 -15.2576 -4.0031 -1.7156 -15.2576 -4.0031 1.7156 -21.0077 7 .0045 \
-25.9506 -4.9489 -.0066 -18.331 -6.4712 .0037 -21.0039 -7 -.0033 -28 .0011 .0009 -25.9495 4.95 -.0029 -27.4668 2.6798 .0056 -23.6809 6.4663 \
.0022 -27.4676 -2.6778 .0029 -23.6797 -6.4668 -.0065 -18.3439 6.4765 .0024 -16.0467 4.9462 .0016 -16.0653 -4.9648 0 -14.3064 -2.0483 2.0356 \
-14.3064 -2.0483 -2.0356 -14.2742 1.94 2.0592 -14.2742 1.94 -2.0592 4.4699 -2.672 0 4.5149 2.5605 .0005 1.8456 -5.8491 1.7045 -5.889 5.8203 \
1.6385 -8.8655 1.3656 1.6385 -5.889 -5.8203 1.6385 -.6344 6.8655 1.6385 -.6344 -6.8655 -1.6385 -7.8203 3.889 -1.6385 -3.3656 6.8655 -1.6385 \
-7.8155 -3.8962 -1.6692 1.847 5.8481 -1.7033 -8.8689 -1.3485 -1.681 -8.4672 -2.6787 .7402 -5.8873 -5.8214 -1.666 1.8454 -5.8492 -1.7049 \
-.6646 -6.8714 1.7248 1.8453 5.8492 1.7052 -5.889 5.8203 -1.6385 -.6686 6.8722 -1.7256 -7.8203 3.889 1.6385 -3.3656 6.8655 1.6385 -3.4027 \
-6.858 1.7337 -3.3656 -6.8655 -1.6385 -8.863 1.3783 -1.6677 3.7424 4.0031 1.7156 3.7424 4.0031 -1.7156 3.7424 -4.0031 -1.7156 3.7424 -4.0031 \
1.7156 -7.4014 -4.4525 1.9097 -8.9678 -.6706 1.9098 -4.6791 -6.467 -.0006 -1.9989 7 -.0066 .6612 -6.4744 .0022 -6.9497 4.9497 .0055 -4.678 \
6.4675 -.001 -2.0019 -7 -.0014 .6608 6.4746 -.0044 -8.4638 2.6869 -.0025 -9 .0141 -.0134 -6.9497 -4.9497 -.022 2.9494 4.9501 .0006 2.9374 \
-4.9621 0 4.6936 -2.0482 2.0356 4.6936 -2.0482 -2.0356 4.7258 1.94 -2.0592 4.7258 1.94 2.0592 23.4697 -2.6726 0 23.5153 2.5594 -.0004 \
20.8452 -5.8493 1.705 13.111 5.8203 1.6385 10.1345 1.3656 1.6385 13.111 -5.8203 -1.6385 18.3791 6.8628 -1.6689 15.635 -6.8656 1.6547 11.1797 \
3.889 -1.6385 10.1345 -1.3656 -1.6385 20.889 5.8203 1.6385 18.3656 -6.8655 -1.6385 11.1797 -3.889 1.6385 15.6255 6.8637 -1.682 17 7 .7383 \
13.115 -5.8229 1.6539 15.6278 -6.8642 -1.6347 13.109 5.819 -1.6595 20.8511 5.8455 -1.7132 10.1355 -1.3706 1.6523 18.3493 -6.8687 1.6865 \
20.8454 -5.8492 -1.7046 11.1797 3.889 1.6385 10.1345 1.3656 -1.6385 11.176 -3.8834 -1.6347 22.7424 4.0031 1.7156 22.7424 -4.0031 -1.7156 \
22.7424 -4.0031 1.7156 22.7454 3.9988 -1.7198 19.0465 6.6942 1.9096 14.9536 6.6942 1.9094 10 -.002 .0072 12.0522 -4.9517 .0082 16.9997 -7 \
.0071 19.6788 -6.4672 .0055 12.0503 4.9497 -.0055 10.5328 2.6788 .0055 14.3264 -6.4693 .0102 10.5334 -2.6801 .0075 19.6814 6.4661 -.0161 \
14.3212 6.4672 -.022 21.9347 -4.9648 0 21.9425 4.957 -.004 23.6936 -2.0483 2.0356 23.6936 -2.0483 -2.0356 23.7258 1.94 2.0592 23.7258 1.94 \
-2.0592 45.1113 -9.1462 .289 36.854 10.7886 -.289 29.8599 6.1203 .0561 29.8538 -6.1113 .289 36.854 -10.7886 -.0572 48.1462 6.1113 -.289 \
28.2063 -2.1203 -.2375 41.1775 10.7823 .1182 48.1462 -6.1113 -.289 32.8801 -9.1404 .2451 41.1561 -10.7866 .2451 45.1199 9.1404 -.2451 \
32.8973 9.1519 -.2451 28.2121 2.1496 -.2519 49.517 3.2238 .7924 49.517 -3.2238 .7924 49.5955 2.9557 -1.5951 49.5963 -2.9526 -1.6022 -51.2446 \
10.1564 -2.4775 -50.4908 8.3148 2.2318 -50.6249 11.5563 1.9185 -47.4756 11.6549 -.951 -47.5026 8.3206 -.9288 -47.416 8.4021 .7335 -49.5303 \
7.8134 0 -51.1903 9.485 .269 -47.3464 11.5259 1.0179 -48.9751 12.2499 .2058 -51.2434 9.8281 2.4099 -48.8822 12.2469 -2.0347 -48.429 7.8237 \
-2.3551 -48.4542 12.1828 2.3805 -48.4993 7.8064 2.4246 -50.4845 11.6908 -.7728 -50.4824 8.3074 -2.2313 -50.4762 11.6981 -2.8137 -47.2361 \
11.3968 -2.51 -47.2241 8.6185 -2.5246 -47.0867 11.184 2.8538 -38.2446 10.1564 -2.4775 -37.4908 8.3148 2.2318 -37.6249 11.5563 1.9185 \
-34.4756 11.6549 -.951 -34.5026 8.3206 -.9288 -34.416 8.4021 .7335 -36.5303 7.8134 0 -38.1903 9.485 .269 -34.3473 11.5267 1.0176 -35.9753 \
12.2499 .2057 -38.2434 9.8281 2.4099 -35.8822 12.2469 -2.0347 -35.429 7.8237 -2.3551 -35.4568 12.1835 2.3804 -35.4993 7.8064 2.4246 -37.4846 \
11.6907 -.7729 -37.4824 8.3074 -2.2313 -37.4762 11.6981 -2.8137 -34.2361 11.3968 -2.51 -34.2241 8.6185 -2.5246 -34.0886 11.1871 2.8538;0 32 \
351 39 0 351 36 1 352 1 47 352 2 37 353 40 2 353 3 44 354 45 3 354 32 33 348 32 348 351 33 34 350 348 33 350 34 35 349 34 349 350 35 36 347 \
35 347 349 347 36 352 37 38 353 38 39 351 348 38 351 38 348 353 41 40 348 348 40 353 42 41 350 41 348 350 43 42 349 349 42 350 44 43 347 347 \
43 349 44 347 354 46 45 354 47 46 352 46 347 352 347 46 354 0 385 32 48 372 0 372 385 0 36 384 1 1 373 92 1 384 373 4 372 50 51 389 4 4 389 \
372 5 442 65 68 363 5 363 442 5 6 363 66 69 363 6 7 438 73 74 364 7 364 438 7 8 364 76 91 441 8 8 441 364 9 388 77 94 373 9 373 388 9 10 359 \
95 100 366 10 10 366 359 11 403 101 106 448 11 11 448 403 12 400 107 121 399 12 399 400 12 13 401 122 136 398 13 398 401 13 14 439 137 151 \
440 14 14 440 439 15 407 152 166 408 15 15 408 407 16 397 167 172 396 16 396 397 16 17 428 173 178 404 17 404 428 17 32 374 33 32 385 374 33 \
432 34 374 432 33 34 444 35 432 444 34 35 375 36 35 444 375 375 384 36 49 372 48 50 372 49 52 389 51 53 394 52 366 389 52 52 409 366 394 409 \
52 54 106 53 53 106 105 105 394 53 55 427 54 54 448 106 427 448 54 56 421 55 55 421 416 416 427 55 57 435 56 56 435 421 58 383 57 383 435 57 \
59 445 58 58 418 383 58 445 418 60 423 59 423 445 59 61 413 60 60 413 392 392 423 60 62 447 61 61 447 413 63 434 62 62 434 426 426 447 62 64 \
410 63 410 434 63 65 442 64 390 410 64 64 442 390 66 363 67 67 363 68 70 386 69 69 386 363 71 408 70 70 408 386 72 407 71 407 408 71 73 438 \
72 387 407 72 72 438 387 75 364 74 76 364 75 77 388 78 78 395 79 388 397 78 78 397 395 80 79 173 173 79 174 79 395 174 80 428 81 173 428 80 \
81 382 82 81 422 382 81 428 422 82 436 83 382 436 82 83 414 84 83 436 414 84 443 85 84 414 393 393 443 84 85 443 86 86 412 87 86 419 412 86 \
443 419 87 446 88 412 446 87 88 433 89 425 433 88 88 446 425 89 411 90 89 433 411 90 391 91 90 411 391 391 441 91 92 373 93 93 373 94 95 355 \
96 95 359 355 96 374 97 355 374 96 97 385 98 374 385 97 98 372 99 98 385 372 99 389 100 372 389 99 100 389 366 101 358 102 101 403 358 102 \
371 103 358 371 102 103 409 104 371 409 103 104 394 105 104 409 394 107 370 108 107 400 370 108 417 109 370 417 108 109 382 110 109 417 382 \
110 422 111 382 422 110 111 361 112 111 422 361 112 430 113 361 430 112 113 402 114 113 430 402 114 415 115 402 415 114 115 431 116 415 431 \
115 116 360 117 116 431 360 117 416 118 360 416 117 118 421 119 416 421 118 119 381 120 119 421 381 120 450 121 381 450 120 121 450 399 122 \
369 123 122 401 369 123 420 124 369 420 123 124 393 125 124 420 393 125 414 126 393 414 125 126 376 127 126 414 376 127 451 128 376 451 127 \
128 400 129 128 451 400 129 399 130 129 400 399 130 368 131 130 399 368 131 424 132 368 424 131 132 383 133 132 424 383 133 418 134 383 418 \
133 134 377 135 134 418 377 135 449 136 377 449 135 136 449 398 137 405 138 137 439 405 138 380 139 138 405 380 139 412 140 380 412 139 140 \
419 141 412 419 140 141 378 142 141 419 378 142 452 143 378 452 142 143 401 144 143 452 401 144 398 145 144 401 398 145 367 146 145 398 367 \
146 423 147 367 423 146 147 392 148 147 423 392 148 413 149 392 413 148 149 379 150 149 413 379 150 406 151 379 406 150 406 440 151 152 387 \
153 152 407 387 153 391 154 387 391 153 154 411 155 391 411 154 155 433 156 411 433 155 156 425 157 156 433 425 157 405 158 157 446 405 425 \
446 157 158 439 159 405 439 158 159 440 160 439 440 159 160 406 161 160 440 406 161 426 162 406 447 161 161 447 426 162 434 163 426 434 162 \
163 410 164 163 434 410 164 390 165 164 410 390 165 386 166 165 390 386 386 408 166 167 388 168 167 397 388 168 373 169 168 388 373 169 384 \
170 373 384 169 170 375 171 170 384 375 171 365 172 171 375 365 365 396 172 174 395 175 175 362 176 175 395 362 176 356 177 176 362 356 177 \
357 178 356 357 177 357 404 178 359 437 355 355 432 374 355 437 432 356 429 357 362 396 356 396 437 356 356 437 429 357 429 402 402 430 357 \
357 430 404 358 429 371 403 431 358 415 429 358 358 431 415 366 409 359 359 409 371 371 437 359 360 427 416 360 431 427 422 428 361 428 430 \
361 395 397 362 362 397 396 386 390 363 390 442 363 364 441 438 375 444 365 365 437 396 432 437 365 365 444 432 398 449 367 367 449 423 399 \
450 368 368 435 424 368 450 435 401 452 369 369 443 420 369 452 443 400 451 370 370 436 417 370 451 436 429 437 371 414 436 376 436 451 376 \
418 445 377 377 445 423 423 449 377 419 443 378 443 452 378 379 447 406 413 447 379 405 446 380 380 446 412 421 435 381 435 450 381 417 436 \
382 424 435 383 387 441 391 438 441 387 420 443 393 402 429 415 427 431 403 403 448 427 404 430 428 39 464 0 0 464 48 2 465 37 179 465 2 50 \
462 4 4 462 184 18 463 181 182 463 18 37 455 38 37 465 455 38 457 39 455 457 38 457 464 39 48 454 49 48 464 454 49 461 50 454 461 49 461 462 \
50 180 459 179 459 465 179 181 453 180 453 459 180 181 463 453 183 458 182 458 463 182 184 456 183 456 458 183 184 462 456 458 460 453 453 \
463 458 453 460 459 457 460 454 454 464 457 460 461 454 455 460 457 459 460 455 455 465 459 456 460 458 456 461 460 456 462 461 1 476 47 92 \
476 1 45 475 3 3 475 188 9 477 94 187 477 9 19 478 185 190 478 19 46 470 45 470 475 45 47 469 46 469 470 46 47 476 469 93 474 92 474 476 92 \
94 467 93 467 474 93 94 477 467 185 468 186 185 478 468 186 471 187 468 471 186 471 477 187 188 466 189 188 475 466 189 472 190 466 472 189 \
472 478 190 470 473 466 466 475 470 466 473 472 471 473 467 467 477 471 473 474 467 468 473 471 472 473 468 468 478 472 469 473 470 469 474 \
473 469 476 474 2 40 509 179 2 496 496 2 509 44 3 508 3 188 497 3 497 508 18 181 496 191 18 513 18 496 513 190 19 497 19 217 512 497 19 512 \
20 205 566 208 20 487 487 20 566 21 206 487 209 21 487 22 213 562 214 22 488 488 22 562 23 216 488 231 23 565 23 488 565 24 232 483 237 24 \
490 24 483 490 25 238 527 243 25 572 25 527 572 26 244 525 258 26 522 522 26 525 27 259 524 273 27 523 523 27 524 28 274 563 288 28 564 28 \
563 564 29 289 531 303 29 532 29 531 532 30 304 521 309 30 520 520 30 521 31 310 552 315 31 528 528 31 552 40 41 498 40 498 509 41 42 556 \
498 41 556 42 43 568 556 42 568 43 44 499 43 499 568 499 44 508 180 179 496 181 180 496 188 189 497 189 190 497 192 191 513 193 192 518 490 \
192 513 192 490 533 518 192 533 194 193 243 193 242 243 242 193 518 195 194 551 194 243 572 551 194 572 196 195 543 195 540 543 540 195 551 \
197 196 559 196 543 559 198 197 507 507 197 559 199 198 569 198 507 542 198 542 569 200 199 547 547 199 569 201 200 537 200 516 537 516 200 \
547 202 201 571 201 537 571 203 202 558 202 550 558 550 202 571 204 203 534 534 203 558 205 204 566 514 204 534 204 514 566 206 207 487 207 \
208 487 210 209 510 209 487 510 211 210 532 210 510 532 212 211 531 531 211 532 213 212 562 511 212 531 212 511 562 215 214 488 216 215 488 \
217 218 512 218 219 519 512 218 521 218 519 521 220 310 219 310 311 219 219 311 519 220 221 552 310 220 552 221 222 506 221 506 546 221 546 \
552 222 223 560 506 222 560 223 224 538 223 538 560 224 225 567 224 517 538 517 224 567 225 226 567 226 227 536 226 536 544 226 544 567 227 \
228 570 536 227 570 228 229 557 549 228 557 228 549 570 229 230 535 229 535 557 230 231 515 230 515 535 515 231 565 232 233 479 232 479 483 \
233 234 498 479 233 498 234 235 509 498 234 509 235 236 496 235 496 509 236 237 513 496 236 513 237 490 513 238 239 482 238 482 527 239 240 \
495 482 239 495 240 241 533 495 240 533 241 242 518 241 518 533 244 245 493 244 493 525 245 246 541 493 245 541 246 247 506 246 506 541 247 \
248 546 506 247 546 248 249 485 248 485 546 249 250 554 485 249 554 250 251 526 250 526 554 251 252 539 526 251 539 252 253 555 539 252 555 \
253 254 484 253 484 555 254 255 540 484 254 540 255 256 543 540 255 543 256 257 505 256 505 543 257 258 574 505 257 574 258 522 574 259 260 \
494 259 494 524 260 261 545 494 260 545 261 262 517 261 517 545 262 263 538 517 262 538 263 264 500 263 500 538 264 265 575 500 264 575 265 \
266 525 265 525 575 266 267 522 266 522 525 267 268 492 267 492 522 268 269 548 492 268 548 269 270 507 269 507 548 270 271 542 507 270 542 \
271 272 501 271 501 542 272 273 573 501 272 573 273 523 573 274 275 529 274 529 563 275 276 504 275 504 529 276 277 536 504 276 536 277 278 \
544 536 277 544 278 279 502 278 502 544 279 280 576 502 279 576 280 281 524 280 524 576 281 282 523 281 523 524 282 283 491 282 491 523 283 \
284 547 491 283 547 284 285 516 284 516 547 285 286 537 516 285 537 286 287 503 286 503 537 287 288 530 503 287 530 530 288 564 289 290 511 \
289 511 531 290 291 515 511 290 515 291 292 535 515 291 535 292 293 557 535 292 557 293 294 549 293 549 557 294 295 529 294 529 570 549 294 \
570 295 296 563 529 295 563 296 297 564 563 296 564 297 298 530 297 530 564 298 299 550 530 298 571 298 550 571 299 300 558 550 299 558 300 \
301 534 300 534 558 301 302 514 301 514 534 302 303 510 302 510 514 510 303 532 304 305 512 304 512 521 305 306 497 305 497 512 306 307 508 \
497 306 508 307 308 499 307 499 508 308 309 489 308 489 499 489 309 520 311 312 519 312 313 486 312 486 519 313 314 480 313 480 486 314 315 \
481 480 314 481 481 315 528 483 479 561 479 498 556 479 556 561 480 481 553 486 480 520 520 480 561 480 553 561 481 526 553 526 481 554 481 \
528 554 482 495 553 527 482 555 539 482 553 482 539 555 490 483 533 483 495 533 495 483 561 484 540 551 484 551 555 546 485 552 552 485 554 \
519 486 521 486 520 521 510 487 514 514 487 566 488 562 565 499 489 568 489 520 561 556 489 561 489 556 568 523 491 573 491 547 573 522 492 \
574 492 548 559 492 559 574 525 493 575 493 541 560 493 560 575 524 494 576 494 545 567 494 567 576 553 495 561 538 500 560 560 500 575 542 \
501 569 501 547 569 547 501 573 544 502 567 567 502 576 503 530 571 537 503 571 529 504 570 504 536 570 543 505 559 559 505 574 541 506 560 \
548 507 559 511 515 565 562 511 565 545 517 567 526 539 553 551 527 555 527 551 572 528 552 554 51 4 184 65 318 5 18 191 182 20 316 205 52 \
51 577 51 184 583 577 51 583 53 52 580 52 577 580 54 53 581 53 580 581 55 54 586 54 581 586 56 55 588 55 586 588 57 56 589 56 588 589 58 57 \
590 57 589 590 59 58 591 58 590 591 60 59 592 59 591 592 61 60 587 587 60 592 62 61 585 585 61 587 63 62 582 582 62 585 64 63 579 579 63 582 \
65 64 584 578 64 579 64 578 584 318 65 584 183 182 583 182 191 583 184 183 583 191 192 577 191 577 583 192 193 580 577 192 580 193 194 581 \
580 193 581 194 195 586 581 194 586 195 196 588 586 195 588 196 197 589 588 196 589 197 198 590 589 197 590 198 199 591 590 198 591 199 200 \
592 591 199 592 200 201 587 200 587 592 201 202 585 201 585 587 202 203 582 202 582 585 203 204 579 203 579 582 204 205 578 204 578 579 205 \
316 584 578 205 584 316 317 584 317 318 584 91 8 321 77 187 9 19 185 217 23 231 319 78 593 77 77 599 187 593 599 77 79 596 78 78 596 593 80 \
597 79 79 597 596 81 601 80 80 601 597 82 604 81 81 604 601 83 605 82 82 605 604 84 606 83 83 606 605 85 607 84 84 607 606 86 608 85 85 608 \
607 87 603 86 603 608 86 88 602 87 602 603 87 89 598 88 598 602 88 90 595 89 595 598 89 91 600 90 594 595 90 90 600 594 321 600 91 186 599 \
185 185 599 217 187 599 186 217 599 218 218 596 219 593 596 218 218 599 593 219 597 220 596 597 219 220 601 221 597 601 220 221 604 222 601 \
604 221 222 605 223 604 605 222 223 606 224 605 606 223 224 607 225 606 607 224 225 608 226 607 608 225 226 603 227 226 608 603 227 602 228 \
227 603 602 228 598 229 228 602 598 229 595 230 229 598 595 230 594 231 230 595 594 231 600 319 594 600 231 319 600 320 320 600 321 5 618 68 \
318 618 5 66 619 6 6 619 324 208 620 20 20 620 316 21 621 206 322 621 21 67 610 66 610 619 66 68 615 67 67 615 610 68 618 615 206 617 207 \
206 621 617 207 609 208 207 617 609 609 620 208 316 613 317 316 620 613 317 612 318 317 613 612 612 618 318 323 611 322 611 621 322 324 614 \
323 323 614 611 324 619 614 609 616 613 613 620 609 609 617 616 610 616 614 614 619 610 615 616 610 614 616 611 616 617 611 617 621 611 613 \
616 612 612 616 615 615 618 612 7 631 74 327 631 7 76 633 8 8 633 321 214 632 22 22 632 325 23 634 216 319 634 23 74 628 75 74 631 628 75 \
623 76 75 628 623 623 633 76 215 622 214 622 632 214 216 630 215 215 630 622 216 634 630 320 624 319 624 634 319 321 627 320 320 627 624 321 \
633 627 325 626 326 325 632 626 326 625 327 326 626 625 625 631 327 622 629 626 626 632 622 622 630 629 623 629 627 627 633 623 628 629 623 \
627 629 624 629 630 624 630 634 624 626 629 625 625 629 628 628 631 625 6 639 69 324 639 6 73 640 7 7 640 327 209 641 21 21 641 322 22 642 \
213 325 642 22 69 636 70 69 639 636 70 638 71 636 638 70 71 637 72 71 638 637 72 635 73 72 637 635 635 640 73 210 636 209 636 641 209 211 \
638 210 210 638 636 212 637 211 637 638 211 213 635 212 635 637 212 213 642 635 322 641 323 323 639 324 636 639 323 323 641 636 326 642 325 \
327 640 326 326 640 635 635 642 326 10 95 663 100 10 330 330 10 663 232 24 661 24 237 662 24 328 661 328 24 662 95 96 656 95 656 663 96 97 \
645 96 645 656 97 98 653 645 97 653 98 99 644 98 644 653 99 100 657 644 99 657 100 330 657 233 232 654 654 232 661 234 233 660 233 654 660 \
235 234 643 643 234 660 236 235 659 235 643 659 237 236 655 655 236 659 237 655 662 328 329 646 329 328 647 328 646 661 647 328 662 330 329 \
648 329 330 651 646 329 651 329 647 648 330 648 657 651 330 663 650 643 658 643 650 659 658 643 660 644 649 650 649 644 657 644 650 653 650 \
645 653 645 650 658 645 652 656 652 645 658 646 651 652 646 652 654 646 654 661 648 647 649 649 647 655 655 647 662 648 649 657 650 649 659 \
649 655 659 652 651 656 656 651 663 654 652 658 654 658 660 11 101 684 106 11 333 333 11 684 238 25 682 25 243 683 25 331 682 331 25 683 101 \
102 677 101 677 684 102 103 666 102 666 677 103 104 674 666 103 674 104 105 665 104 665 674 105 106 678 665 105 678 106 333 678 239 238 675 \
675 238 682 240 239 681 239 675 681 241 240 664 664 240 681 242 241 680 241 664 680 243 242 676 676 242 680 243 676 683 331 332 667 332 331 \
668 331 667 682 668 331 683 333 332 669 332 333 672 667 332 672 332 668 669 333 669 678 672 333 684 671 664 679 664 671 680 679 664 681 665 \
670 671 670 665 678 665 671 674 671 666 674 666 671 679 666 673 677 673 666 679 667 672 673 667 673 675 667 675 682 669 668 670 670 668 676 \
676 668 683 669 670 678 671 670 680 670 676 680 673 672 677 677 672 684 675 673 679 675 679 681 12 107 730 121 12 728 12 335 728 335 12 730 \
244 26 731 26 258 729 334 26 729 26 334 731 107 108 711 107 711 730 108 109 692 108 692 711 109 110 709 692 109 709 110 111 697 110 697 709 \
111 112 699 697 111 699 112 113 688 112 688 699 113 114 707 688 113 707 114 115 700 114 700 707 115 116 694 115 694 700 116 117 702 694 116 \
702 117 118 695 117 695 702 118 119 704 695 118 704 119 120 687 119 687 704 120 121 714 687 120 714 714 121 728 245 244 712 712 244 731 246 \
245 698 698 245 712 247 246 706 246 698 706 248 247 690 690 247 706 249 248 708 248 690 708 250 249 696 696 249 708 251 250 703 250 696 703 \
252 251 691 691 251 703 253 252 701 252 691 701 254 253 689 689 253 701 255 254 710 254 689 710 256 255 693 693 255 710 257 256 705 256 693 \
705 258 257 713 257 705 713 258 713 729 335 334 685 334 335 686 685 334 729 334 686 731 335 685 728 686 335 730 685 713 727 713 685 729 714 \
685 727 685 714 728 686 711 726 711 686 730 712 686 726 686 712 731 704 687 717 687 714 727 717 687 727 699 688 720 688 707 721 720 688 721 \
689 701 716 710 689 724 689 716 724 690 706 715 708 690 722 690 715 722 701 691 723 691 703 719 691 719 723 692 709 725 711 692 726 692 725 \
726 705 693 717 693 710 718 717 693 718 700 694 723 694 702 716 694 716 723 702 695 724 695 704 718 695 718 724 703 696 721 696 708 720 696 \
720 721 697 699 722 709 697 715 715 697 722 706 698 725 698 712 726 725 698 726 699 720 722 707 700 719 719 700 723 716 701 723 716 702 724 \
719 703 721 704 717 718 713 705 727 705 717 727 715 706 725 707 719 721 720 708 722 709 715 725 718 710 724 13 122 778 136 13 775 13 337 775 \
337 13 778 259 27 777 27 273 776 336 27 776 27 336 777 122 123 757 122 757 778 123 124 749 123 749 757 124 125 738 124 738 749 125 126 753 \
738 125 753 126 127 735 126 735 753 127 128 752 735 127 752 128 129 736 128 736 752 129 130 762 736 129 762 130 131 761 745 130 761 130 745 \
762 131 132 737 131 737 761 132 133 754 737 132 754 133 134 748 133 748 754 134 135 734 134 734 748 135 136 760 734 135 760 760 136 775 260 \
259 758 758 259 777 261 260 743 743 260 758 262 261 751 261 743 751 263 262 741 741 262 751 264 263 750 263 741 750 265 264 740 740 264 750 \
266 265 756 265 740 756 267 266 744 744 266 756 268 267 742 742 267 744 269 268 746 268 742 746 270 269 755 269 746 755 271 270 739 739 270 \
755 272 271 747 271 739 747 273 272 759 272 747 759 273 759 776 337 336 732 336 337 733 732 336 776 336 733 777 337 732 775 733 337 778 732 \
759 774 759 732 776 760 732 774 732 760 775 733 757 773 757 733 778 758 733 773 733 758 777 748 734 765 734 760 774 765 734 774 735 752 766 \
753 735 767 735 766 767 752 736 770 736 762 771 770 736 771 737 754 763 761 737 772 737 763 772 749 738 769 738 753 764 738 764 769 747 739 \
765 739 755 768 765 739 768 740 750 766 756 740 770 740 766 770 750 741 767 741 751 764 741 764 767 742 744 745 742 745 772 746 742 772 751 \
743 769 743 758 773 769 743 773 745 744 771 744 756 771 745 761 772 762 745 771 755 746 763 763 746 772 759 747 774 747 765 774 754 748 768 \
748 765 768 757 749 773 749 769 773 766 750 767 764 751 769 766 752 770 764 753 767 763 754 768 755 763 768 756 770 771 14 137 824 151 14 \
822 14 339 822 339 14 824 274 28 825 28 288 823 338 28 823 28 338 825 137 138 804 137 804 824 138 139 789 138 789 804 139 140 808 789 139 \
808 140 141 809 140 793 808 793 140 809 141 142 782 141 782 809 142 143 801 782 142 801 143 144 783 143 783 801 144 145 798 783 144 798 145 \
146 791 145 791 798 146 147 794 791 146 794 147 148 786 147 786 794 148 149 799 786 148 799 149 150 781 149 781 799 150 151 806 781 150 806 \
806 151 822 275 274 807 807 274 825 276 275 797 797 275 807 277 276 785 785 276 797 278 277 792 277 785 792 279 278 796 278 792 796 280 279 \
787 787 279 796 281 280 802 280 787 802 282 281 788 788 281 802 283 282 803 282 788 803 284 283 784 784 283 803 285 284 795 284 784 795 286 \
285 790 790 285 795 287 286 800 286 790 800 288 287 805 287 800 805 288 805 823 339 338 779 338 339 780 779 338 823 338 780 825 339 779 822 \
780 339 824 779 805 820 805 779 823 806 779 820 779 806 822 780 804 821 804 780 824 807 780 821 780 807 825 799 781 813 781 806 820 813 781 \
820 782 801 814 809 782 819 782 814 819 783 798 810 801 783 815 783 810 815 795 784 816 784 803 811 784 811 816 792 785 793 793 785 818 785 \
797 818 794 786 816 786 799 812 786 812 816 787 796 814 802 787 815 787 814 815 788 802 810 803 788 817 788 810 817 804 789 821 789 808 818 \
789 818 821 790 795 812 800 790 813 790 812 813 791 794 811 798 791 817 791 811 817 792 793 819 796 792 819 808 793 818 793 809 819 811 794 \
816 812 795 816 814 796 819 797 807 821 818 797 821 810 798 817 812 799 813 805 800 820 800 813 820 814 801 815 810 802 815 811 803 817 15 \
152 840 166 15 841 340 15 840 15 340 841 289 29 842 29 303 843 29 340 842 340 29 843 152 153 831 152 831 840 153 154 837 831 153 837 154 155 \
833 154 833 837 155 156 827 155 827 833 156 157 838 827 156 838 157 158 828 157 828 838 158 159 839 828 158 839 159 160 832 159 832 839 160 \
161 829 160 829 832 161 162 835 829 161 835 162 163 830 162 830 835 163 164 836 830 163 836 164 165 826 164 826 836 165 166 834 826 165 834 \
834 166 841 290 289 831 831 289 842 291 290 837 290 831 837 292 291 833 833 291 837 293 292 827 827 292 833 294 293 838 293 827 838 295 294 \
828 828 294 838 296 295 839 295 828 839 297 296 832 832 296 839 298 297 829 829 297 832 299 298 835 298 829 835 300 299 830 830 299 835 301 \
300 836 300 830 836 302 301 826 826 301 836 303 302 834 302 826 834 303 834 843 340 840 842 841 340 843 840 831 842 834 841 843 16 167 864 \
172 16 343 343 16 864 304 30 862 30 309 863 30 341 862 341 30 863 167 168 857 167 857 864 168 169 846 168 846 857 169 170 854 846 169 854 \
170 171 845 170 845 854 171 172 858 845 171 858 172 343 858 305 304 855 855 304 862 306 305 861 305 855 861 307 306 844 844 306 861 308 307 \
860 307 844 860 309 308 856 856 308 860 309 856 863 341 342 847 342 341 848 341 847 862 848 341 863 343 342 849 342 343 852 847 342 852 342 \
848 849 343 849 858 852 343 864 851 844 859 844 851 860 859 844 861 845 850 851 850 845 858 845 851 854 851 846 854 846 851 859 846 853 857 \
853 846 859 847 852 853 847 853 855 847 855 862 849 848 850 850 848 856 856 848 863 849 850 858 851 850 860 850 856 860 853 852 857 857 852 \
864 855 853 859 855 859 861 17 173 885 178 17 346 346 17 885 310 31 883 31 315 884 31 344 883 344 31 884 173 174 878 173 878 885 174 175 867 \
174 867 878 175 176 875 867 175 875 176 177 866 176 866 875 177 178 879 866 177 879 178 346 879 311 310 876 876 310 883 312 311 882 311 876 \
882 313 312 865 865 312 882 314 313 881 313 865 881 315 314 877 877 314 881 315 877 884 344 345 868 345 344 869 344 868 883 869 344 884 346 \
345 870 345 346 873 868 345 873 345 869 870 346 870 879 873 346 885 872 865 880 865 872 881 880 865 882 866 871 872 871 866 879 866 872 875 \
872 867 875 867 872 880 867 874 878 874 867 880 868 873 874 868 874 876 868 876 883 870 869 871 871 869 877 877 869 884 870 871 879 872 871 \
881 871 877 881 874 873 878 878 873 885 876 874 880 876 880 882;29.301 28.997 28.966 26.542 17.953 2.2628 1.7588 1.8857 2.1371 16.535 13.316 \
13.139 1.5001 .76935 .42321 3.467 13.135 15.116 17.561 17.494 2.2077 1.7709 1.8297 2.1392 13.967 14.281 1.4506 .77012 .42873 3.6587 14.146 \
15.408 20.009 19.807 22.627 19.467 19.903 21.718 10.608 22.152 21.355 18.051 22.652 18.79 21.375 23.849 14.318 21.134 19.063 13.177 13.247 \
14.751 16.157 17.391 18.638 16.813 15.079 14.703 13.119 13.069 9.8063 7.6248 9.0606 7.7773 5.126 3.4916 1.0668 1.0368 1.227 2.7321 3.1629 \
3.196 3.1484 2.68 .95887 .93911 1.1183 14.325 16.467 19.75 21.162 16.999 14.917 14.11 13.233 12.618 11.485 7.9324 9.0654 7.778 5.0573 3.6201 \
19.868 12.954 12.714 33.238 30.722 20.335 24.266 34.84 20.756 29.27 30.351 16.12 19.673 31.944 27.604 5.5961 16.127 26.698 22.27 31.461 \
23.904 14.085 6.7595 14.054 24.234 31.297 25.257 27.29 15.515 5.4179 3.8527 11.294 19.584 16.437 22.573 13.976 4.7485 1.4952 4.7176 15.301 \
22.334 16.617 19.361 11.136 3.842 1.9072 6.0928 12.618 14.344 15.686 9.8465 3.3706 .71027 2.8945 10.225 12.537 15.55 12.689 6.1304 1.8799 \
2.7139 2.6656 5.6027 9.2336 9.9066 7.5181 2.1994 .39532 2.1788 7.662 10.17 9.404 5.8207 2.6793 2.7181 29.438 26.414 24.772 22.033 40.886 \
26.161 26.778 25.311 16.017 17.629 31.051 25.509 19.141 13.109 13.223 13.253 8.3992 13.136 13.589 9.0733 11.278 17.486 12.619 13.068 14.231 \
15.862 20.91 18.582 16.792 15.065 14.637 13.057 13.068 9.7952 7.6419 9.0596 7.7682 5.6529 3.4133 1.0462 1.0373 1.2297 2.7335 3.1668 3.195 \
3.1622 2.6929 .97127 .94164 1.1095 16.338 15.132 18.26 16.528 16.983 14.892 14.11 13.29 12.616 11.495 7.9674 9.053 7.7717 5.7463 3.5582 \
32.816 39.652 23.045 24.226 34.653 30.08 28.912 31.291 16.194 19.005 28.107 26.826 5.5647 16.169 26.746 22.288 30.703 23.966 14.094 6.7736 \
14.046 24.226 31.295 25.173 27.176 15.534 5.4962 3.8319 11.28 20.201 16.567 22.576 13.964 4.7656 1.4458 4.8669 14.489 22.165 16.402 19.352 \
11.131 3.8503 1.9205 6.1508 12.722 15.352 15.638 9.9084 3.3836 .71132 2.8839 10.199 12.51 15.479 12.644 6.1309 1.889 2.822 2.7905 5.7199 \
9.3926 10.345 7.5476 2.2619 .40021 2.3511 6.778 10.08 9.2537 5.5161 2.7327 2.8337 28.842 34.071 25.177 21.706 40.686 31.393 26.423 31.692 \
19.049 17.115 31.049 29.124 2.2428 2.1291 2.2422 2.1494 2.0354 2.2039 2.0158 2.5732 2.0191 1.9667 2.6276 2.1919 9.2951 4.9052 9.39 8.4415 \
4.5572 9.1312 .917 1.0193 .58609 .5853 .27121 .26668 1.9637 8.6687 5.2807 9.3523 9.4565 4.666 9.6896 12.4 12.971 16.223 14.865 13.948 11.797 \
11.663 15.888 23.315 13.62 19.078 19.441 17.589 19.002 21.607 13.486 2.1414 1.6878 23.147 15.502 5.6536 9.3143 8.0983 10.754 13.369 18.52 \
17.522 25.717 26.258 15.279 12.977 11.507 7.8236 7.3378 16.728 19.729 14 19.094 19.97 2.2225 2.237 18.04 17.541 3.0814 3.2093 9.9549 12.887 \
15.267 16.781 15.109 15.978 1.258 3.3983 2.8767 2.2581 11.673 15.418 15.097 4.8879 4.8242 2.7311 2.5465 13.15 5.7761 5.7191 7.831 9.1807 \
14.095 11.553 20.962 17.488 14.358 7.8366 13.877 19.095 19.402 9.6668 15.079 6.1342 6.0031 16.47 15.522 12.628 14.079 15.093 16.623 7.2428 \
7.336 13.566 13.613 14.997 2.3927 .90678 .93206 2.5232 3.0715 9.3157 23.253 9.1344 6.2834 6.451 14.664 6.8465 10.008 9.1222 7.0816 12.292 \
14.403 19.181 11.066 19.319 11.077 14.25 15.182 12.395 12.357 12.327 22.512 21.818 14.904 12.094 11.127 17.531 20.692 10.989 12.153 13.301 \
13.141 21.161 23.178 12.126 12.07 22.087 14.376 17.57 19.056 17.844 18.984 21.716 10.673 2.1347 1.7136 22.489 16.245 5.6467 10.528 10.761 \
8.0851 15.809 18.026 17.478 21.928 22.485 15.278 12.961 11.844 7.8118 7.6472 16.659 19.702 13.902 16.927 17.859 2.1976 2.2349 16.91 18.853 \
3.0645 3.2636 9.9359 13.219 18.163 15.051 17.658 15.151 3.1067 1.2586 2.2607 3.1085 11.627 17.381 17.707 4.9 4.9029 2.5302 2.3946 13.534 \
5.8536 5.9127 8.2312 9.1539 14.137 11.322 20.959 17.497 14.271 19.009 7.7289 12.924 17.209 9.2413 15.422 6.0217 6.1523 16.568 17.73 12.281 \
14.497 14.69 16.31 7.471 7.3781 13.577 13.614 15.196 2.4176 .93049 .94017 2.5225 3.0572 9.3202 22.391 9.5587 6.4682 6.2777 15.495 6.8451 \
10.662 9.1765 7.0838 9.6514 3.768 5.1589 12.697 12.388 5.7143 10.308 2.7041 6.1114 13.841 6.2354 11.461 11.264 10.762 8.9046 8.6134 9.2467 \
3.7569 5.1596 12.739 10.964 5.7168 10.001 2.7802 13.947 6.0971 7.0518 11.97 10.492 9.744 9.5085 8.1719 1.5321 1.5358 1.9977 1.9318 1.94 \
2.0086 1.5332 1.9833 1.5426 1.7575 1.5405 1.5897 1.5353 1.5685 1.5174 1.8452 2.0611 2.0845 1.8576 1.5564 1.9916 1.5272 1.7138 1.5964 1.7145 \
1.403 2.2854 2.3048 2.1819 1.9652 2.2942 2.4216 2.2902 2.4228 14.716 21.082 16.838 9.9399 7.2701 9.7439 12.515 10.316 9.9392 11.235 14.517 \
18.634 22.232 22.684 21.618 9.4041 17.869 16.961 16.629 14.524 18.694 8.683 11.434 11.993 6.2031 6.6652 8.069 11.3 5.1495 10.139 9.2703 \
9.1569 17.548 16.972 19.623 18.219 10.151 14.94 22.931 14.746 14.517 21.001 2.1703 1.9526 11.158 12.188 14.792 17.884 8.0698 13.263 17.434 \
15.699 21.841 12.674 19.114 13.267 18.738 8.2088 15.672 14.792 9.3089 17.519 11.089 15.607 9.3224 20.368 15.651 21.832 6.1873 6.1665 7.9889 \
7.939 7.3603 10.886 5.6981 7.74 5.734 9.8196 7.9415 10.232 8.3132 9.2345 5.4816 4.2489 4.2729 3.0478 3.0145 2.9101 2.9376 1.8758 1.4451 \
10.473 10.516 1.7157 12.421 10.562 13.52 4.8908 15.971 4.7408 8.5703 1.2573 3.3723 12.243 10.416 12.177 10.864 10.51 12.781 4.8444 15.93 \
13.803 12.82 1.6319 4.4481 4.4692 5.1591 5.1729 7.7393 1.2033 5.7997 5.4271 4.3373 5.297 5.7484 5.3392 4.217 2.89 1.0535 4.4422 3.1801 \
2.9696 2.0798 2.0832 2.0562 2.052 .63819 .62129 5.0786 8.4236 .91227 7.2198 7.8815 9.0647 3.5831 1.2161 4.4144 9.179 3.3864 8.4898 7.9483 \
7.2365 9.0211 8.461 5.5474 1.2186 9.2339 5.0573 3.5767 .91311 3.3799 3.418 3.4251 3.404 3.3529 11.219 13.38 .80474 3.5252 3.6211 2.5369 \
3.1101 2.1781 4.4329 1.9139 5.3027 7.1925 1.652 1.6445 .99259 1.0029 .96363 .97557 2.4956 6.1855 4.5636 4.4686 6.1887 1.5554 .67144 4.4366 \
2.0031 6.0168 4.4383 2.4546 6.0297 .67411 1.9341 1.9366 2.672 2.6876 14.951 22.108 16.049 9.3165 7.9216 9.6861 12.825 9.1004 7.9699 10.17 \
12.786 17.348 23.099 17.921 21.262 11.103 20.603 19.376 15.787 16.221 15.768 10.29 12.826 13.699 8.8052 9.2039 10.257 9.5728 5.7253 7.9388 \
7.7572 9.4985 18.942 19.011 20.499 19.114 6.5097 12.299 12.792 15.801 17.816 15.564;0 0 0 0 .0044252 .57409 .62707 .62711 .57415 .0044388 \
.0094045 .03522 .11093 .21943 .35387 .56768 .009392 .035256 .0044147 .0044641 .57409 .62707 .62711 .57416 .0094062 .035231 .11093 .21943 \
.35387 .56768 .0094155 .035257 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 .0025551 .0037984 .0041712 .0062432 .01155 .022795 .042912 .069651 .10273 \
.14158 .18556 .23421 .2867 .34261 .40138 .46216 .51207 .54816 .62264 .61102 .59397 .62761 .6282 .62855 .62823 .62766 .6227 .61108 .59403 \
.0062285 .011548 .022795 .042927 .06967 .10279 .14162 .18561 .23426 .28676 .34267 .40145 .46222 .51213 .54823 .0026111 .0038254 .0041806 \
.0083067 .0056361 .0033714 .0033772 .00556 .008015 .033358 .028535 .024342 .023959 .027697 .032646 .10833 .10111 .090694 .079068 .068085 \
.059192 .05351 .051555 .053483 .059169 .068057 .079049 .090676 .10108 .10833 .21597 .20625 .19202 .17575 .16004 .14717 .13892 .13609 .1389 \
.14715 .16002 .17573 .192 .20622 .21596 .34981 .33835 .32141 .30177 .28254 .26654 .25611 .25249 .25608 .26655 .2825 .30174 .32138 .33833 \
.3498 .56032 .5395 .50874 .47313 .43835 .4096 .39087 .3844 .39086 .40957 .43831 .47309 .50871 .53947 .5603 .0080239 .0055797 .0033717 \
.0032639 .0056013 .0083272 .032664 .027704 .023986 .024335 .028552 .033348 .0025539 .003798 .0041747 .0022563 .00013671 .0022725 .0023088 \
.00013326 .0022657 .0027181 .0038864 .0042123 .006239 .011547 .022798 .042908 .069648 .10273 .14158 .18556 .23421 .2867 .34261 .40138 .46216 \
.51207 .54816 .62264 .61102 .59397 .62761 .6282 .62855 .62823 .62766 .6227 .61108 .59404 .0062601 .011576 .022814 .042934 .069681 .1028 \
.14163 .18562 .23426 .28677 .34268 .40145 .46223 .51214 .54823 .0083164 .0056837 .0032585 .0033689 .0055562 .008041 .033354 .028545 .024322 \
.023968 .027717 .032635 .10834 .10111 .0907 .079072 .068079 .059202 .053511 .051558 .053488 .059172 .068059 .079051 .090679 .10109 .10833 \
.21597 .20625 .19202 .17576 .16004 .14718 .13892 .13609 .1389 .14716 .16002 .17572 .192 .20622 .21596 .34982 .33835 .32141 .30177 .28254 \
.26655 .25611 .25249 .25608 .26655 .2825 .30174 .32138 .33833 .34981 .56032 .5395 .50875 .47313 .43835 .4096 .39087 .3844 .39086 .40957 \
.43831 .47309 .50871 .53947 .5603 .0080427 .005664 .0033798 .0032801 .0056025 .008329 .032666 .027723 .023938 .024342 .028551 .033373 .5733 \
.57303 .5733 .57337 .5731 .57336 .62635 .62611 .62635 .6264 .62615 .6264 .007632 .0068922 .0076372 .033725 .03315 .033716 .10925 .10924 .218 \
.218 .3527 .3527 .56668 .0076332 .0068789 .0076209 .033726 .033155 .033727 0 0 0 0 0 0 0 0 .0074006 .022975 .033522 .032924 .011617 .058554 \
.058209 .01948 .59193 .59762 .0072433 .010546 .24822 .13252 .22376 .11461 .023246 .0034289 .0034277 .003013 .0033785 .14635 .21316 .26473 \
.33945 .33947 .10184 .090683 .15935 .0019932 .0018988 .58347 .57597 .0069572 .0067059 .54127 .54131 .28929 .19278 .020325 .020669 .012395 \
.012206 .236 .1238 .12325 .2355 .041705 .039297 .039034 .36553 .36551 .5936 .59425 .01702 .49092 .49097 .31843 .31931 .16221 .041515 .068358 \
.10372 .1892 .2849 .20729 .088368 .068224 .25297 .14418 .41194 .41189 .051992 .046619 .028017 .047213 .047246 .0045238 .44605 .446 .12282 \
.12348 .013766 .60457 .36914 .36913 .56783 .55363 .23549 .0027138 .21468 .36739 .36745 .040516 .22865 .11497 .13222 .24699 .0026265 .0023386 \
.0013915 .0016346 .0013432 .0016138 .0024347 .0019485 .0027792 .0032241 .003054 .001498 .0013802 .0024005 .0026479 .0016639 .0015129 \
.0015134 .0015786 .0028088 .0019842 .0024812 .0016928 .0013641 .0030388 .003261 .0073937 .022958 .033535 .032929 .011618 .058555 .058223 \
.019494 .59193 .59762 .0072452 .010549 .24823 .13214 .11424 .22377 .023235 .003401 .0034586 .0030298 .0033933 .14636 .21316 .26473 .33945 \
.33947 .10184 .09069 .15935 .0020379 .0018703 .58347 .57597 .0069824 .0067072 .54127 .54131 .28929 .19278 .020325 .020685 .012404 .012239 \
.12342 .236 .23551 .12315 .041709 .039301 .039042 .36553 .3655 .5936 .59425 .017016 .49092 .49097 .31843 .31931 .16221 .041517 .068358 \
.10366 .18921 .088368 .2849 .2073 .06822 .25298 .1441 .41194 .41189 .051991 .046628 .028028 .047217 .047248 .004526 .44605 .446 .12277 \
.12343 .01376 .60457 .36914 .36913 .56783 .55363 .2355 .0027109 .21469 .3674 .36745 .040517 .22865 .11484 .13213 .24699 .0062923 .52059 \
.4857 .014339 .029904 .42981 .0019413 .54919 .37024 .053344 .31273 .08332 .1195 .16106 .20758 .25836 .0073738 .52066 .48577 .014348 .029903 \
.42987 .002955 .54926 .053363 .37031 .3128 .083351 .11954 .16111 .20763 .25842 .60228 .61691 .62237 .5902 .58939 .62274 .60233 .60988 .61697 \
.58521 .6244 .58706 .62501 .61697 .60234 .59156 .62293 .62322 .59061 .61703 .61027 .6024 .62507 .62449 .58724 .58531 .62689 .62686 .62753 \
.62752 .62663 .62666 .62663 .62667 .0023835 .0031256 .0028414 .0061877 .0058391 .0059069 .0032712 .0020398 .006375 .0041962 .0023926 \
.0049193 .0054691 .005674 .0054548 .0026701 .0031497 .0034524 .0074082 .0072167 .0079104 .022737 .023947 .024182 .031648 .030858 .031047 \
.025452 .022081 .031982 .027807 .022643 .028577 .028977 .029855 .028856 .024188 .023963 .02501 .032973 .032456 .033582 .10639 .10662 .094217 \
.054664 .061746 .071605 .050989 .094232 .083055 .054635 .071587 .05466 .07161 .094241 .061742 .050988 .054623 .061764 .050989 .082981 \
.094219 .082969 .050986 .061802 .083002 .071588 .10322 .10323 .10321 .10321 .076845 .057513 .088435 .076834 .050326 .05752 .052185 .066077 \
.052136 .066021 .088419 .099041 .098932 .10802 .10801 .10818 .10819 .21434 .21463 .19777 .15165 .13551 .15163 .18236 .18235 .14107 .16607 \
.14108 .19779 .1355 .1374 .15165 .19777 .1822 .19779 .15165 .18221 .14107 .16607 .16587 .16605 .13553 .20992 .20992 .20991 .20991 .14341 \
.13506 .15817 .17382 .19 .14551 .15817 .17378 .19002 .13738 .13454 .14548 .20448 .20438 .21623 .21623 .21645 .21645 .34848 .34884 .32884 \
.27268 .25223 .27266 .31052 .29054 .25933 .25222 .32917 .31039 .25931 .29051 .30021 .27269 .29049 .27268 .32892 .25223 .31028 .32884 .25933 \
.25223 .25928 .3432 .34319 .34319 .34323 .31553 .2858 .25109 .26507 .30013 .31984 .26505 .2547 .28095 .25468 .31989 .28094 .33679 .33688 \
.35055 .35055 .35081 .35081 .52387 .45396 .39764 .39757 .45391 .55034 .38477 .49018 .55032 .42154 .48996 .52397 .42171 .38483 .56245 .56243 \
.56326 .56326 .0023731 .0031417 .002794 .005892 .0061482 .0061997 .0035726 .0020465 .0060971 .0038779 .00241 .0047045 .0057374 .0054558 \
.0056914 .0025246 .0031526 .0034541 .0071827 .0074479 .0077023 .022647 .02466 .023503 .03093 .03158 .031747 .026422 .022314 .031315 .026808 \
.0227 .027614 .029906 .028919 .02978 .023443 .024675 .024311 .032419 .033038 .033119#12;103.3;-57 -12 6 -57 12 6 -57 -12 -6 -57 12 -6 -51 \
-18 6 51 -18 6 57 -12 6 57 12 6 51 18 6 -51 18 6 -46.75 -10 6 -33.75 -10 6 -14 0 6 5 0 6 24 0 6 50 0 6 -46.75 10 6 -33.75 10 6 -51 -18 -6 \
-51 18 -6 51 -18 -6 57 -12 -6 57 12 -6 51 18 -6 -46.75 -10 -6 -33.75 -10 -6 -14 0 -6 5 0 -6 24 0 -6 50 0 -6 -46.75 10 -6 -33.75 10 -6 -57 \
-9.1949 6 -57 -5.3285 6 -57 0 6 -57 5.3285 6 -57 9.1949 6 -57 -12 -3.6 -57 -12 -1.2 -57 -12 1.2 -57 -12 3.6 -57 -9.1949 -6 -57 -5.3285 -6 \
-57 0 -6 -57 5.3285 -6 -57 9.1949 -6 -57 12 -3.6 -57 12 -1.2 -57 12 1.2 -57 12 3.6 -56.5433 -14.2961 6 -55.2426 -16.2426 6 -53.2961 -17.5433 \
6 -47.9871 -18 6 -43.7642 -18 6 -37.8185 -18 6 -30.3126 -18 6 -22.7345 -18 6 -15.1563 -18 6 -7.5782 -18 6 0 -18 6 7.5782 -18 6 15.1563 -18 6 \
22.7345 -18 6 30.3126 -18 6 37.8185 -18 6 43.7642 -18 6 47.9871 -18 6 56.5433 -14.2961 6 55.2426 -16.2426 6 53.2961 -17.5433 6 57 -9.1949 6 \
57 -5.3285 6 57 0 6 57 5.3285 6 57 9.1949 6 56.5433 14.2961 6 55.2426 16.2426 6 53.2961 17.5433 6 -47.9871 18 6 -43.7642 18 6 -37.8185 18 6 \
-30.3126 18 6 -22.7345 18 6 -15.1563 18 6 -7.5782 18 6 0 18 6 7.5782 18 6 15.1563 18 6 22.7345 18 6 30.3126 18 6 37.8185 18 6 43.7642 18 6 \
47.9871 18 6 -56.5433 14.2961 6 -55.2426 16.2426 6 -53.2961 17.5433 6 -47.5971 -8.2409 6 -49.5007 -7.8064 6 -51.0272 -9.0238 6 -51.0272 \
-10.9762 6 -49.5007 -12.1936 6 -47.5971 -11.7591 6 -34.5971 -8.2409 6 -36.5007 -7.8064 6 -38.0272 -9.0238 6 -38.0272 -10.9762 6 -36.5007 \
-12.1936 6 -34.5971 -11.7591 6 -14.5328 2.6788 6 -16.0503 4.9497 6 -18.3212 6.4672 6 -21 7 6 -23.6788 6.4672 6 -25.9497 4.9497 6 -27.4672 \
2.6788 6 -28 0 6 -27.4672 -2.6788 6 -25.9497 -4.9497 6 -23.6788 -6.4672 6 -21 -7 6 -18.3212 -6.4672 6 -16.0503 -4.9497 6 -14.5328 -2.6788 6 \
4.4672 2.6788 6 2.9497 4.9497 6 .6788 6.4672 6 -2 7 6 -4.6788 6.4672 6 -6.9497 4.9497 6 -8.4672 2.6788 6 -9 0 6 -8.4672 -2.6788 6 -6.9497 \
-4.9497 6 -4.6788 -6.4672 6 -2 -7 6 .6788 -6.4672 6 2.9497 -4.9497 6 4.4672 -2.6788 6 23.4672 2.6788 6 21.9497 4.9497 6 19.6788 6.4672 6 17 \
7 6 14.3212 6.4672 6 12.0503 4.9497 6 10.5328 2.6788 6 10 0 6 10.5328 -2.6788 6 12.0503 -4.9497 6 14.3212 -6.4672 6 17 -7 6 19.6788 -6.4672 \
6 21.9497 -4.9497 6 23.4672 -2.6788 6 49.1627 4.2095 6 46.7782 7.7782 6 43.2095 10.1627 6 39 11 6 34.7905 10.1627 6 31.2218 7.7782 6 28.8373 \
4.2095 6 28 0 6 28.8373 -4.2095 6 31.2218 -7.7782 6 34.7905 -10.1627 6 39 -11 6 43.2095 -10.1627 6 46.7782 -7.7782 6 49.1627 -4.2095 6 \
-47.5971 11.7591 6 -49.5007 12.1936 6 -51.0272 10.9762 6 -51.0272 9.0238 6 -49.5007 7.8064 6 -47.5971 8.2409 6 -34.5971 11.7591 6 -36.5007 \
12.1936 6 -38.0272 10.9762 6 -38.0272 9.0238 6 -36.5007 7.8064 6 -34.5971 8.2409 6 -56.5433 -14.2961 -6 -55.2426 -16.2426 -6 -53.2961 \
-17.5433 -6 -51 -18 -3.6 -51 -18 -1.2 -51 -18 1.2 -51 -18 3.6 -51 18 -3.6 -51 18 -1.2 -51 18 1.2 -51 18 3.6 -56.5433 14.2961 -6 -55.2426 \
16.2426 -6 -53.2961 17.5433 -6 -47.9871 -18 -6 -43.7642 -18 -6 -37.8185 -18 -6 -30.3126 -18 -6 -22.7345 -18 -6 -15.1563 -18 -6 -7.5782 -18 \
-6 0 -18 -6 7.5782 -18 -6 15.1563 -18 -6 22.7345 -18 -6 30.3126 -18 -6 37.8185 -18 -6 43.7642 -18 -6 47.9871 -18 -6 56.5433 -14.2961 -6 \
55.2426 -16.2426 -6 53.2961 -17.5433 -6 57 -9.1949 -6 57 -5.3285 -6 57 0 -6 57 5.3285 -6 57 9.1949 -6 56.5433 14.2961 -6 55.2426 16.2426 -6 \
53.2961 17.5433 -6 -47.9871 18 -6 -43.7642 18 -6 -37.8185 18 -6 -30.3126 18 -6 -22.7345 18 -6 -15.1563 18 -6 -7.5782 18 -6 0 18 -6 7.5782 18 \
-6 15.1563 18 -6 22.7345 18 -6 30.3126 18 -6 37.8185 18 -6 43.7642 18 -6 47.9871 18 -6 -47.5971 -8.2409 -6 -49.5007 -7.8064 -6 -51.0272 \
-9.0238 -6 -51.0272 -10.9762 -6 -49.5007 -12.1936 -6 -47.5971 -11.7591 -6 -34.5971 -8.2409 -6 -36.5007 -7.8064 -6 -38.0272 -9.0238 -6 \
-38.0272 -10.9762 -6 -36.5007 -12.1936 -6 -34.5971 -11.7591 -6 -14.5328 2.6788 -6 -16.0503 4.9497 -6 -18.3212 6.4672 -6 -21 7 -6 -23.6788 \
6.4672 -6 -25.9497 4.9497 -6 -27.4672 2.6788 -6 -28 0 -6 -27.4672 -2.6788 -6 -25.9497 -4.9497 -6 -23.6788 -6.4672 -6 -21 -7 -6 -18.3212 \
-6.4672 -6 -16.0503 -4.9497 -6 -14.5328 -2.6788 -6 4.4672 2.6788 -6 2.9497 4.9497 -6 .6788 6.4672 -6 -2 7 -6 -4.6788 6.4672 -6 -6.9497 \
4.9497 -6 -8.4672 2.6788 -6 -9 0 -6 -8.4672 -2.6788 -6 -6.9497 -4.9497 -6 -4.6788 -6.4672 -6 -2 -7 -6 .6788 -6.4672 -6 2.9497 -4.9497 -6 \
4.4672 -2.6788 -6 23.4672 2.6788 -6 21.9497 4.9497 -6 19.6788 6.4672 -6 17 7 -6 14.3212 6.4672 -6 12.0503 4.9497 -6 10.5328 2.6788 -6 10 0 \
-6 10.5328 -2.6788 -6 12.0503 -4.9497 -6 14.3212 -6.4672 -6 17 -7 -6 19.6788 -6.4672 -6 21.9497 -4.9497 -6 23.4672 -2.6788 -6 49.1627 4.2095 \
-6 46.7782 7.7782 -6 43.2095 10.1627 -6 39 11 -6 34.7905 10.1627 -6 31.2218 7.7782 -6 28.8373 4.2095 -6 28 0 -6 28.8373 -4.2095 -6 31.2218 \
-7.7782 -6 34.7905 -10.1627 -6 39 -11 -6 43.2095 -10.1627 -6 46.7782 -7.7782 -6 49.1627 -4.2095 -6 -47.5971 11.7591 -6 -49.5007 12.1936 -6 \
-51.0272 10.9762 -6 -51.0272 9.0238 -6 -49.5007 7.8064 -6 -47.5971 8.2409 -6 -34.5971 11.7591 -6 -36.5007 12.1936 -6 -38.0272 10.9762 -6 \
-38.0272 9.0238 -6 -36.5007 7.8064 -6 -34.5971 8.2409 -6 51 -18 -3.6 51 -18 -1.2 51 -18 1.2 51 -18 3.6 51 18 -3.6 51 18 -1.2 51 18 1.2 51 18 \
3.6 57 -12 -3.6 57 -12 -1.2 57 -12 1.2 57 -12 3.6 57 12 -3.6 57 12 -1.2 57 12 1.2 57 12 3.6 -46.75 -10 -3.6 -46.75 -10 -1.2 -46.75 -10 1.2 \
-46.75 -10 3.6 -33.75 -10 -3.6 -33.75 -10 -1.2 -33.75 -10 1.2 -33.75 -10 3.6 -14 0 -3.6 -14 0 -1.2 -14 0 1.2 -14 0 3.6 5 0 -3.6 5 0 -1.2 5 0 \
1.2 5 0 3.6 24 0 -3.6 24 0 -1.2 24 0 1.2 24 0 3.6 50 0 -2 50 0 2 -46.75 10 -3.6 -46.75 10 -1.2 -46.75 10 1.2 -46.75 10 3.6 -33.75 10 -3.6 \
-33.75 10 -1.2 -33.75 10 1.2 -33.75 10 3.6 -57 10.3079 -1.3722 -57 -10.3079 1.3722 -57 2.6643 2.0185 -57 -2.6643 -2.0185 -57 -8.6694 -2.3919 \
-57 7.2617 -3.1112 -57 -7.2617 3.1112 -57 8.6694 2.3919 -57 2.518 -3.0222 -57 -2.518 3.0222 -57 -10.1529 4.0167 -57 10.5633 4.7214 -57 \
10.1529 -4.0167 -57 -10.5633 -4.7214 -48.3096 -5.2988 6 -39.0325 6.586 6 -34.618 5.7981 6 -34.8429 -5.9772 6 -45.1961 -7.8587 6 -26.2855 \
-8.0045 6 -26.3881 7.5652 6 -40.3815 10.1094 6 52.9741 -13.6373 6 53.6514 14.7802 6 -48.3998 5.9772 6 -45.5711 -11.8738 6 9.3471 -4.6262 6 \
-9.8073 -5.7187 6 -13.1927 5.7187 6 5.6584 5.6109 6 -38.9036 -6.5679 6 -52.0346 -13.4009 6 -52.0346 13.4009 6 -52.3712 -6.8147 6 -51.8324 \
7.111 6 -7.1284 7.6752 6 4.0529 -7.9473 6 11.78 7.6898 6 22.1128 -7.9807 6 22.1128 7.9807 6 -15.8716 -7.6752 6 -18.1978 11.2508 6 -4.7264 \
-11.2508 6 -53.1482 10.2032 6 -53.41 -10.2351 6 51.8858 -7.8628 6 51.0182 8.0559 6 -47.874 14.8758 6 -48.1978 -14.4262 6 47.0589 -12.061 6 \
47.0589 12.061 6 15.3105 -10.24 6 .8638 10.289 6 -39.6115 -13.834 6 -39.4869 13.4563 6 -44.6902 7.9549 6 -44.3634 12.3079 6 -11.5472 -1.9353 \
6 7.507 -1.833 6 -11.5555 1.9699 6 7.431 1.9691 6 -31.6172 2.0837 6 -32.3798 -8.8205 6 -32.4953 8.279 6 25.5321 6.0094 6 25.5321 -6.0094 6 \
52.9943 2.5662 6 53.0699 -2.5746 6 -41.7112 -10.4235 6 41.1736 -13.8915 6 41.1736 13.8915 6 19.3301 11.1203 6 19.4568 -11.2519 6 -4.2415 \
10.874 6 -31.6793 -2.1242 6 -23.5867 -10.3741 6 -15.4524 8.1892 6 14.695 10.5975 6 3.1284 7.6752 6 -18.7285 -10.8772 6 .2991 -10.6962 6 \
-23.6303 10.3011 6 10.0933 -9.6018 6 -7.5324 -8.1892 6 31.5302 12.549 6 31.5302 -12.549 6 -28.1133 -11.5502 6 -29.7825 11.5235 6 -36.9827 \
.1501 6 -29.7445 5.9819 6 -29.7287 -5.8324 6 -51.0427 -1.0502 6 35.7709 13.9339 6 35.7709 -13.9339 6 -11.5315 -10.5449 6 -11.3869 10.5445 6 \
-44.0697 -.0134 6 54.3518 9.7787 6 26 1.7902 6 26 -1.7902 6 50.1828 14.0712 6 48.5653 -15.3385 6 7.5235 11.1678 6 -53.055 3.4733 6 4.4047 \
-12.8491 6 25.8321 11.9325 6 25.845 -11.9459 6 -31.7652 -11.8197 6 6.4029 -5.2728 6 -13.2235 -5.5838 6 -9.7801 5.5895 6 9.1627 5.6777 6 \
-53.1553 -17.5995 .123 -56.6871 -13.9123 -2.3678 -56.6955 -13.8873 2.3481 -54.5963 -16.8028 -3.8833 -54.4361 -16.9186 4.0074 -56.6405 \
-14.0458 -.0023 -55.0548 -16.4225 1.2818 -55.6025 -15.8493 -1.2 -56.0169 -15.291 -4.0353 -55.9888 -15.3334 4.1061 -52.7349 -17.7437 -2.3894 \
-52.9421 -17.677 2.3742 -52.7584 -17.7366 -4.2502 -52.6863 -17.7582 4.2748 -56.761 -13.6765 4.2847 -56.761 -13.6765 -4.2847 -54.2291 -17.057 \
-1.2698 -56.5995 14.1553 .123 -52.8873 17.6955 2.3481 -52.9123 17.6871 -2.3678 -55.8028 15.5963 -3.8833 -55.9186 15.4361 4.0074 -53.0458 \
17.6405 -.0023 -55.4225 16.0548 1.2818 -54.8493 16.6025 -1.2 -54.291 17.0169 -4.0353 -54.3334 16.9888 4.1061 -56.7437 13.7349 -2.3894 \
-56.677 13.9421 2.3742 -56.7582 13.6863 4.2748 -56.7366 13.7584 -4.2502 -52.6765 17.761 4.2847 -52.6765 17.761 -4.2847 -56.057 15.2291 \
-1.2698 -48.3096 -5.2988 -6 -39.0325 6.586 -6 -34.618 5.7981 -6 -34.8429 -5.9772 -6 -45.1961 -7.8587 -6 -26.2855 -8.0045 -6 -26.3881 7.5652 \
-6 -40.3815 10.1094 -6 52.9741 -13.6373 -6 53.6514 14.7802 -6 -48.3998 5.9772 -6 -45.5711 -11.8738 -6 9.3471 -4.6262 -6 -9.8073 -5.7187 -6 \
-13.3416 5.7187 -6 5.6584 5.6109 -6 -38.9036 -6.5679 -6 -52.0346 -13.4009 -6 -52.0346 13.4009 -6 -52.3712 -6.8147 -6 -51.8324 7.111 -6 \
-7.1284 7.6752 -6 4.0529 -7.9473 -6 11.78 7.6898 -6 22.1128 -7.9807 -6 22.1128 7.9807 -6 -15.8716 -7.6752 -6 -18.1978 11.2508 -6 -4.7264 \
-11.2508 -6 -53.1482 10.2032 -6 -53.41 -10.2351 -6 51.8858 -7.8628 -6 51.0182 8.0559 -6 -47.874 14.8758 -6 -48.1978 -14.4262 -6 47.0589 \
-12.061 -6 47.0589 12.061 -6 15.3105 -10.24 -6 .8638 10.289 -6 -39.6115 -13.834 -6 -39.4869 13.4563 -6 -44.6902 7.9549 -6 -44.3634 12.3079 \
-6 -11.5151 -1.9891 -6 7.507 -1.833 -6 7.431 1.9691 -6 -11.5721 1.9622 -6 -31.6172 2.0837 -6 -32.3798 -8.8205 -6 -32.4953 8.279 -6 25.5321 \
6.0094 -6 25.5321 -6.0094 -6 52.9943 2.5662 -6 53.0699 -2.5746 -6 -41.7112 -10.4235 -6 41.1736 -13.8915 -6 41.1736 13.8915 -6 19.3301 \
11.1203 -6 19.4568 -11.2519 -6 -4.2415 10.874 -6 -31.6793 -2.1242 -6 -23.5867 -10.3741 -6 -15.4822 8.1892 -6 .2991 -10.6962 -6 -18.7285 \
-10.8772 -6 14.695 10.5975 -6 3.1284 7.6752 -6 -23.6303 10.3011 -6 10.0933 -9.6018 -6 -7.5324 -8.1892 -6 31.5302 12.549 -6 31.5302 -12.549 \
-6 -28.1133 -11.5502 -6 -29.7825 11.5235 -6 -36.9827 .1501 -6 -29.7445 5.9819 -6 -29.7287 -5.8324 -6 -51.0427 -1.0502 -6 35.7709 13.9339 -6 \
35.7709 -13.9339 -6 -11.5315 -10.5449 -6 -11.4093 10.5445 -6 -44.0697 -.0134 -6 54.3518 9.7787 -6 26 1.7902 -6 26 -1.7902 -6 50.1828 14.0712 \
-6 48.5653 -15.3385 -6 7.5235 11.1678 -6 -53.055 3.4733 -6 4.4047 -12.8491 -6 25.8321 11.9325 -6 25.845 -11.9459 -6 -31.7652 -11.8197 -6 \
6.4029 -5.2728 -6 -13.2181 -5.5927 -6 -9.8114 5.5882 -6 9.1627 5.6777 -6 48.9215 -18 0 -49.1965 -18 -1.3109 40.7913 -18 1.5969 -40.5569 -18 \
-2.1574 -34.8763 -18 .0894 34.9098 -18 -.1695 26.6582 -18 -.0282 -26.6527 -18 .0149 18.9678 -18 -.0047 -11.3672 -18 0 -3.7891 -18 0 3.7891 \
-18 0 11.371 -18 -.0008 -18.9669 -18 .0025 -45.8756 -18 -2.8668 45.8756 -18 -2.8668 -47.3885 -18 2.5257 46.1389 -18 2.5883 -49.4936 -18 4.8 \
49.0095 -18 3.6377 -49.0119 -18 -3.9555 48.9569 -18 -3.6934 -41.0313 -18 2.4748 40.71 -18 -2.7346 49.1965 18 1.3109 -49.1965 18 -1.3109 \
-40.5569 18 -2.1574 40.7913 18 -1.5969 -34.8763 18 .0894 34.9098 18 .1695 26.6582 18 .0282 -26.6527 18 .0149 18.9678 18 .0047 -18.9669 18 \
.0025 -11.3708 18 .0004 -3.7897 18 .0001 3.789 18 0 11.371 18 .0008 -45.8756 18 -2.8668 47.3885 18 -2.3774 -47.3885 18 2.5257 45.8756 18 \
2.8668 -49.4936 18 4.8 49.0119 18 3.9555 -49.0119 18 -3.9555 49.4936 18 -4.8 -41.0313 18 2.4748 40.71 18 2.7346 56.6009 -14.1516 -.1217 \
52.888 -17.6952 -2.3483 52.9121 -17.6872 2.3675 55.9187 -15.4361 -4.0075 55.803 -15.596 3.8849 53.047 -17.64 0 55.423 -16.0543 -1.2814 \
54.8499 -16.602 1.1976 54.3334 -16.9888 -4.1061 54.2924 -17.016 4.0355 56.6771 -13.9419 -2.3742 56.7431 -13.737 2.392 56.7364 -13.7587 \
4.2503 56.7582 -13.6863 -4.2748 52.6765 -17.761 -4.2847 52.6765 -17.761 4.2847 56.0592 -15.2255 1.2959 53.1553 17.5995 .123 56.6871 13.9123 \
-2.3678 56.6955 13.8873 2.3481 54.5963 16.8028 -3.8833 54.4361 16.9186 4.0074 56.6405 14.0458 -.0023 55.0548 16.4225 1.2818 55.6025 15.8493 \
-1.2 56.0169 15.291 -4.0353 55.9888 15.3334 4.1061 52.7349 17.7437 -2.3894 52.9421 17.677 2.3742 52.6863 17.7582 4.2748 52.7584 17.7366 \
-4.2502 56.761 13.6765 4.2847 56.761 13.6765 -4.2847 54.2291 17.057 -1.2698 57 10.3079 -1.3722 57 -10.3079 1.3722 57 2.6643 2.0185 57 \
-2.6643 -2.0185 57 7.2617 -3.1112 57 -8.6694 -2.3919 57 -7.2617 3.1112 57 8.6694 2.3919 57 2.518 -3.0222 57 -2.518 3.0222 57 -10.1529 4.0167 \
57 10.5633 4.7214 57 10.1529 -4.0167 57 -10.5633 -4.7214 -51.2465 -10.1254 4.2515 -51.25 -10 -4.3239 -47.71 -11.8435 0 -47.71 -8.1565 0 \
-48.4993 -12.1936 4.3239 -48.4993 -12.1936 -4.3239 -48.4993 -7.8064 4.3239 -48.4993 -7.8064 -4.3239 -47.4009 -8.4171 -2.4029 -49.8804 \
-7.9294 -1.5378 -49.9394 -7.9555 1.5325 -47.9023 -11.964 -2.578 -50.2612 -11.8633 -1.1332 -49.5987 -12.1689 1.6452 -51.2192 -10.3713 .057 \
-47.4678 -8.3523 2.4458 -47.6386 -11.7914 2.2629 -51.2286 -9.6905 -2.1055 -51.1787 -9.4381 2.246 -50.2634 -11.8618 -3.656 -50.523 -8.3438 \
-4.1335 -50.4029 -11.7591 4.3239 -50.5195 -8.3406 4.1396 -47.1071 -8.7837 -4.662 -47.1137 -8.7734 4.6512 -47.2971 -11.4706 4.4744 -47.3329 \
-11.511 -4.5091 -50.9547 -11.1143 2.5529 -38.2465 -10.1254 4.2515 -38.25 -10 -4.3239 -34.71 -11.8435 0 -34.71 -8.1565 0 -35.4993 -12.1936 \
4.3239 -35.4993 -12.1936 -4.3239 -35.4993 -7.8064 4.3239 -35.4993 -7.8064 -4.3239 -34.4017 -8.4163 -2.4002 -36.8803 -7.9293 -1.5375 -36.9394 \
-7.9555 1.5326 -34.9023 -11.964 -2.578 -37.2612 -11.8633 -1.1332 -36.5987 -12.1689 1.6452 -38.2192 -10.3713 .057 -34.4678 -8.3523 2.4458 \
-34.6386 -11.7914 2.2629 -38.2286 -9.6905 -2.1055 -38.1787 -9.438 2.246 -37.2634 -11.8618 -3.656 -37.523 -8.3438 -4.1334 -37.4029 -11.7591 \
4.3239 -37.5195 -8.3406 4.1396 -34.1097 -8.7797 -4.6493 -34.1137 -8.7734 4.6512 -34.2971 -11.4706 4.4744 -34.3329 -11.511 -4.5091 -37.9547 \
-11.1143 2.5529 -14.3086 -2.0554 0 -14.3086 2.0554 0 -26.8196 3.89 3.6429 -19.6297 -6.8646 3.6385 -24.8143 -5.8695 3.7121 -22.3602 6.8666 \
-3.6001 -27.8412 -1.4826 3.4767 -22.3656 -6.8655 -3.6385 -27.8652 1.3673 -3.4982 -19.6355 6.8657 3.6369 -26.821 -3.8879 -3.6384 -17.2075 \
5.8836 -3.4749 -17.2085 -5.8843 -3.4762 -15.1797 3.889 3.6385 -15.2698 -4.0206 3.6839 -22.3669 6.8652 3.6357 -21.0012 7 1.268 -18.407 6.502 \
1.346 -23.7793 6.4246 1.1122 -20.0349 6.9332 -1.1868 -24.8976 5.8145 3.6391 -17.1173 5.8245 3.644 -24.925 5.7961 -3.6546 -22.3248 -6.8735 \
3.6555 -20.9874 -7 1.2699 -18.3987 -6.4987 1.3474 -20.0287 -6.9323 -1.187 -17.1525 -5.8478 3.6577 -27.8599 1.3937 3.5804 -27.4672 2.6788 \
1.2617 -15.2649 4.0135 -3.661 -15.7614 4.643 -1.4589 -24.9259 -5.7955 -3.6702 -26.1956 -4.6911 -1.309 -27.4736 -2.6632 -1.2676 -26.8278 \
-3.8777 1.1121 -27.8655 -1.3656 -3.6425 -26.8165 3.8946 -3.6347 -25.8964 5.0025 -1.3108 -15.2671 -4.0167 -3.6643 -15.7542 -4.6348 -1.4589 \
-23.3348 -6.5992 1.3142 -27.9966 .2171 1.2297 -19.6344 -6.8655 -3.7526 -26.6921 -4.0743 3.69 -19.6344 6.8655 -3.7538 -27.8681 1.3526 -.9878 \
-16.4719 -5.3382 1.4182 -22.3742 6.8638 -.99 -16.3438 5.2268 1.4078 -22.3624 -6.8661 -.9915 -26.1868 4.7008 1.1797 -14.5241 2.6575 2.1366 \
-14.5117 -2.6272 -2.0695 -14.5535 -2.7281 2.1453 -14.4495 2.4679 -2.1647 -27.1909 3.2668 -1.6334 -24.2681 -6.1903 -1.6413 -24.2646 6.1921 \
-1.6445 -27.9653 -.6958 -1.5167 -25.4587 -5.3963 1.6477 -17.6788 6.162 -.7165 -17.668 -6.1561 -.712 -27.7338 -1.9122 .8722 -14.3392 -2.1528 \
4.1023 -14.3287 -2.1199 -4.0949 -14.2979 2.0204 4.1029 -14.2521 1.8616 -4.2614 -14.9559 -3.5312 .0875 -14.9953 3.5977 .0596 4.6914 -2.0554 0 \
4.6914 2.0554 0 -.6358 -6.8658 3.6466 -5.8883 5.8208 -3.6412 -8.8473 1.4541 -3.7127 -5.889 -5.8203 -3.6385 -.6356 6.8658 -3.6384 -7.8203 \
3.889 3.6385 -3.4541 6.8473 3.7127 -8.8658 -1.3644 3.6384 -.6363 -6.8659 -3.6415 -5.8866 -5.8219 3.6406 1.9606 5.7718 3.7133 3.8203 3.889 \
-3.6385 3.8203 -3.889 3.6385 3.7298 -4.0211 -3.6808 -7.8203 -3.889 3.6385 -8.4672 -2.6788 1.2617 -8.999 .1157 1.1052 -8.8681 -1.3523 -1.1121 \
-7.9864 -3.6281 -1.1005 -6.9921 -4.907 1.2901 -4.6606 -6.4746 1.2365 -8.8633 1.3765 3.6386 -3.3656 -6.8655 3.6488 -5.9228 5.7975 3.6557 \
-7.0698 4.8267 1.2596 1.8897 -5.8198 3.6459 .6788 -6.4672 1.2617 1.8567 -5.8417 -3.6472 2.4491 -5.4042 -1.3425 1.8895 5.8199 -3.6428 .7774 \
6.4254 -1.1057 -2.1506 6.9984 -1.0481 -.6438 6.8674 1.1498 -3.379 6.8628 -3.6376 3.7387 4.0085 3.6903 2.9206 4.9788 1.3506 -7.8165 3.8946 \
-3.6347 -8.2359 3.1802 -1.1612 -3.3675 -6.8651 -3.6436 -2 -7 -1.2617 -5.1191 6.2667 1.1524 -.6383 6.8663 3.5674 -8.8665 -1.3605 -3.5469 \
-4.6788 -6.4672 -1.3786 -7.7026 -4.0596 -3.5746 -1.9688 -6.9999 1.4355 -8.4684 2.6757 1.3871 -5.0408 6.305 -1.4436 2.8452 5.0521 -1.5488 \
2.6498 -5.2325 1.584 .4551 -6.5553 -1.4725 -6.9452 4.9543 -1.3843 4.5182 2.5522 2.1411 4.5487 2.4729 -2.2286 4.4472 -2.7265 -2.1253 4.4447 \
-2.7323 2.1596 -6.493 -5.3678 -.8492 1.2732 6.1876 1.6446 -2.6761 6.9673 1.6551 -8.9673 .6761 -1.6551 4.6621 -2.1486 -4.0994 4.6985 -2.0323 \
4.1026 4.755 1.8358 -4.2636 4.7349 1.9081 4.2389 3.8669 3.8183 -.0911 3.867 -3.8181 .0925 23.6914 -2.0554 0 23.6914 2.0554 0 13.111 5.8203 \
-3.6385 18.2495 -6.8876 3.4761 10.1582 1.4798 -3.4762 13.041 -5.7729 3.7144 18.3668 6.8653 -3.6369 11.1771 3.885 3.6385 15.7477 6.8871 \
3.4749 15.6356 -6.8658 -3.6384 10.1342 -1.3642 3.6457 11.1805 -3.8902 -3.4976 20.9609 5.7716 3.7135 20.8889 -5.8203 -3.6415 22.8203 3.889 \
-3.6385 22.7303 -4.0204 3.6813 13.0851 5.8029 3.5776 12.0101 4.9092 1.2935 10.558 2.7388 1.3565 11.1347 3.8208 -1.0582 10.1353 1.3695 3.6489 \
20.8904 5.8194 -3.6416 19.7798 6.4244 -1.1046 17.0603 6.9997 -1.288 18.3509 6.8684 1.1131 15.6387 6.8664 -3.6422 11.1599 -3.8591 3.6594 \
10.4917 -2.5773 1.1123 13.111 -5.8203 -3.6385 14.6532 -6.5949 -1.3087 17.0521 -6.9998 -1.3614 15.6477 -6.8681 1.1121 18.3701 -6.8646 -3.6503 \
10.1345 -1.3656 -3.6385 10 0 -1.2617 22.7387 4.0084 3.6903 21.9209 4.9785 1.3508 20.8578 -5.841 3.595 21.686 -5.2002 1.4635 22.8203 -3.889 \
-3.6385 13.8527 6.2526 1.2011 11.8104 -4.6977 1.2868 19.6788 -6.4672 1.2617 11.3841 4.1787 -3.5508 15.4155 -6.8183 3.6909 18.5855 6.8181 \
3.6905 11.1503 -3.8446 -1.0915 10.0035 .2204 1.3272 19.6757 -6.4684 -1.3861 14.8203 6.652 -1.2858 21.6126 -5.2654 -1.3805 21.8429 5.0544 \
-1.5473 23.5182 2.552 2.1414 23.5486 2.473 -2.2283 23.4735 -2.6635 -2.1321 23.4645 -2.6852 2.1472 12.5375 5.3932 -1.1412 10.3135 -2.0714 \
-1.6384 12.5326 -5.3891 -1.6421 20.2727 6.1879 1.6443 13.6638 -6.1538 1.5441 17.7791 -6.9565 .8322 15.9793 6.9252 .88 10.2909 1.9969 -.712 \
23.7019 -2.0211 -4.1022 23.6632 -2.145 4.1037 23.755 1.8358 -4.2636 23.7349 1.908 4.2389 22.8632 -3.824 -.0618 22.8677 3.8171 -.0863 49.4545 \
3.4209 0 49.4545 -3.4209 0 32.8887 9.1462 -2.289 45.1113 -9.1462 -2.289 32.8898 -9.1469 -2.7931 28.2114 2.146 -2.289 41.146 10.7886 -2.289 \
41.1685 -10.7841 2.3299 36.8448 10.7868 2.3692 29.8666 -6.1303 2.3299 29.8538 6.1113 2.289 45.0664 9.176 2.3249 41.1439 10.7891 2.3534 \
36.8408 -10.786 2.3472 39.0107 -11 -.9936 28.2077 -2.1277 2.3495 28.8403 -4.2167 -.9928 45.0748 -9.1705 2.3268 36.8541 10.7887 -2.3112 \
45.0702 9.1735 -2.322 32.8903 -9.1472 2.3515 28.214 2.1593 2.3457 29.8528 6.1097 -2.3739 32.8518 9.1214 2.4074 48.0104 6.3098 2.4232 48.0104 \
-6.3098 -2.4232 48.0148 6.3034 -2.43 48.0148 -6.3034 2.43 30.4117 -6.8732 -2.8205 42.0634 -10.5648 -2.8205 28.0671 -1.2127 -2.8205 35.9366 \
-10.5648 -2.8205 49.6014 -2.9345 -3.128 49.6031 -2.9282 3.1309 49.6031 2.9282 -3.1309 49.6014 2.9345 3.128 43.1915 10.1701 -.009 28.8411 \
4.2186 .0081 34.7885 10.1618 .012 38.9985 11 -.0102 31.219 7.7753 .0134 31.2252 -7.7816 .0458 43.214 -10.1608 .0458 28 0 .0562 46.191 8.324 \
-.0067 46.196 -8.3197 .0142 34.7982 -10.1659 .0546 -51.2465 9.8746 4.2515 -51.25 10 -4.3239 -47.71 8.1565 0 -47.71 11.8435 0 -48.4993 7.8064 \
4.3239 -48.4993 7.8064 -4.3239 -48.4993 12.1936 4.3239 -48.4993 12.1936 -4.3239 -47.4017 11.5837 -2.4002 -49.8803 12.0707 -1.5375 -49.9394 \
12.0445 1.5326 -47.9023 8.036 -2.578 -50.2612 8.1367 -1.1332 -49.5987 7.8311 1.6452 -51.2192 9.6287 .057 -47.4678 11.6477 2.4458 -47.6386 \
8.2086 2.2629 -51.2286 10.3095 -2.1055 -51.1787 10.562 2.246 -50.2634 8.1382 -3.656 -50.4029 8.2409 4.3239 -50.5195 11.6594 4.1396 -50.523 \
11.6562 -4.1334 -47.1097 11.2203 -4.6493 -47.1137 11.2266 4.6512 -47.2971 8.5294 4.4744 -47.3329 8.489 -4.5091 -50.9547 8.8857 2.5529 \
-38.2465 9.8746 4.2515 -38.25 10 -4.3239 -34.71 8.1565 0 -34.71 11.8435 0 -35.4993 7.8064 4.3239 -35.4993 7.8064 -4.3239 -35.4993 12.1936 \
4.3239 -35.4993 12.1936 -4.3239 -34.4017 11.5837 -2.4002 -36.8803 12.0707 -1.5375 -36.9394 12.0445 1.5326 -34.9023 8.036 -2.578 -37.2612 \
8.1367 -1.1332 -36.5987 7.8311 1.6452 -38.2192 9.6287 .057 -34.4678 11.6477 2.4458 -34.6386 8.2086 2.2629 -38.2286 10.3095 -2.1055 -38.1787 \
10.562 2.246 -37.2634 8.1382 -3.656 -37.4029 8.2409 4.3239 -37.5195 11.6594 4.1396 -37.523 11.6562 -4.1334 -34.1097 11.2203 -4.6493 -34.1137 \
11.2266 4.6512 -34.2971 8.5294 4.4744 -34.3329 8.489 -4.5091 -37.9547 8.8857 2.5529;0 32 376 40 0 376 36 1 377 1 49 377 2 37 379 41 2 379 3 \
45 378 46 3 378 32 33 372 32 372 376 33 34 375 372 33 375 34 35 368 34 368 375 35 36 373 368 35 373 373 36 377 37 38 370 37 370 379 38 39 \
367 38 367 370 39 40 367 367 40 376 42 41 370 370 41 379 43 42 369 369 42 370 44 43 374 43 369 374 45 44 371 371 44 374 45 371 378 47 46 366 \
366 46 378 48 47 366 49 48 373 48 366 373 49 373 377 366 371 373 371 366 378 370 367 372 372 367 376 369 368 374 368 369 375 371 368 373 368 \
371 374 369 370 372 369 372 375 0 410 32 50 397 0 397 410 0 36 409 1 1 398 94 1 409 398 4 397 52 53 414 4 4 414 397 5 467 67 70 388 5 388 \
467 5 6 388 68 71 388 6 7 463 75 76 389 7 389 463 7 8 389 78 93 466 8 8 466 389 9 413 79 96 398 9 398 413 9 10 384 97 102 391 10 10 391 384 \
11 428 103 108 473 11 11 473 428 12 425 109 123 423 12 423 425 12 13 426 124 138 424 13 424 426 13 14 464 139 153 465 14 14 465 464 15 432 \
154 168 433 15 15 433 432 16 422 169 174 421 16 421 422 16 17 453 175 180 429 17 429 453 17 32 399 33 32 410 399 33 457 34 399 457 33 34 469 \
35 457 469 34 35 400 36 35 469 400 400 409 36 51 397 50 52 397 51 54 414 53 55 419 54 391 414 54 54 434 391 419 434 54 56 108 55 55 108 107 \
107 419 55 57 452 56 56 473 108 452 473 56 58 445 57 57 445 441 441 452 57 59 460 58 58 460 445 60 408 59 408 460 59 61 470 60 60 446 408 60 \
470 446 62 448 61 448 470 61 63 438 62 62 438 417 417 448 62 64 472 63 63 472 438 65 459 64 64 459 451 451 472 64 66 435 65 435 459 65 67 \
467 66 415 435 66 66 467 415 68 388 69 69 388 70 72 411 71 71 411 388 73 433 72 72 433 411 74 432 73 432 433 73 75 463 74 412 432 74 74 463 \
412 77 389 76 78 389 77 79 413 80 80 420 81 413 422 80 80 422 420 82 81 175 175 81 176 81 420 176 82 453 83 175 453 82 83 407 84 83 447 407 \
83 453 447 84 461 85 407 461 84 85 439 86 85 461 439 86 468 87 86 439 418 418 468 86 87 468 88 88 437 89 88 443 437 88 468 443 89 471 90 437 \
471 89 90 458 91 450 458 90 90 471 450 91 436 92 91 458 436 92 416 93 92 436 416 416 466 93 94 398 95 95 398 96 97 380 98 97 384 380 98 399 \
99 380 399 98 99 410 100 399 410 99 100 397 101 100 410 397 101 414 102 397 414 101 102 414 391 103 383 104 103 428 383 104 396 105 383 396 \
104 105 434 106 396 434 105 106 419 107 106 434 419 109 394 110 109 425 394 110 442 111 394 442 110 111 407 112 111 442 407 112 447 113 407 \
447 112 113 386 114 113 447 386 114 455 115 386 455 114 115 427 116 115 455 427 116 440 117 427 440 116 117 456 118 440 456 117 118 385 119 \
118 456 385 119 441 120 385 441 119 120 445 121 441 445 120 121 406 122 121 445 406 122 475 123 406 475 122 123 475 423 124 395 125 124 426 \
395 125 444 126 395 444 125 126 418 127 126 444 418 127 439 128 418 439 127 128 401 129 128 439 401 129 476 130 401 476 129 130 425 131 130 \
476 425 131 423 132 131 425 423 132 393 133 132 423 393 133 449 134 393 449 133 134 408 135 134 449 408 135 446 136 408 446 135 136 402 137 \
136 446 402 137 474 138 402 474 137 138 474 424 139 430 140 139 464 430 140 405 141 140 430 405 141 437 142 405 437 141 142 443 143 437 443 \
142 143 403 144 143 443 403 144 477 145 403 477 144 145 426 146 145 477 426 146 424 147 146 426 424 147 392 148 147 424 392 148 448 149 392 \
448 148 149 417 150 149 448 417 150 438 151 417 438 150 151 404 152 151 438 404 152 431 153 404 431 152 431 465 153 154 412 155 154 432 412 \
155 416 156 412 416 155 156 436 157 416 436 156 157 458 158 436 458 157 158 450 159 158 458 450 159 430 160 159 471 430 450 471 159 160 464 \
161 430 464 160 161 465 162 464 465 161 162 431 163 162 465 431 163 451 164 431 472 163 163 472 451 164 459 165 451 459 164 165 435 166 165 \
459 435 166 415 167 166 435 415 167 411 168 167 415 411 411 433 168 169 413 170 169 422 413 170 398 171 170 413 398 171 409 172 398 409 171 \
172 400 173 172 409 400 173 390 174 173 400 390 390 421 174 176 420 177 177 387 178 177 420 387 178 381 179 178 387 381 179 382 180 381 382 \
179 382 429 180 384 462 380 380 457 399 380 462 457 381 454 382 387 421 381 421 462 381 381 462 454 382 454 427 427 455 382 382 455 429 383 \
454 396 428 456 383 440 454 383 383 456 440 391 434 384 384 434 396 396 462 384 385 452 441 385 456 452 447 453 386 453 455 386 420 422 387 \
387 422 421 411 415 388 415 467 388 389 466 463 400 469 390 390 462 421 457 462 390 390 469 457 424 474 392 392 474 448 423 475 393 393 460 \
449 393 475 460 425 476 394 394 461 442 394 476 461 426 477 395 395 468 444 395 477 468 454 462 396 439 461 401 461 476 401 446 470 402 402 \
470 448 448 474 402 443 468 403 468 477 403 404 472 431 438 472 404 430 471 405 405 471 437 445 460 406 460 475 406 442 461 407 449 460 408 \
412 466 416 463 466 412 444 468 418 427 454 440 452 456 428 428 473 452 429 455 453 40 492 0 0 492 50 2 493 37 181 493 2 52 491 4 4 491 187 \
18 490 183 184 490 18 37 479 38 37 493 479 38 483 39 479 483 38 39 480 40 39 483 480 480 492 40 50 487 51 50 492 487 51 482 52 51 487 482 \
482 491 52 182 486 181 486 493 181 183 481 182 481 486 182 183 490 481 185 488 184 488 490 184 186 478 185 478 488 185 187 489 186 186 489 \
478 187 491 489 478 489 484 484 494 478 478 494 488 479 485 483 479 486 485 479 493 486 483 484 480 484 487 480 487 492 480 485 486 481 481 \
494 485 481 490 488 488 494 481 482 487 484 484 489 482 489 491 482 483 485 484 485 494 484 1 507 49 94 507 1 46 508 3 3 508 192 9 509 96 \
191 509 9 19 510 188 194 510 19 47 505 46 505 508 46 48 495 47 495 505 47 49 506 48 48 506 495 49 507 506 95 499 94 499 507 94 96 504 95 95 \
504 499 96 509 504 188 497 189 188 510 497 189 500 190 497 500 189 190 496 191 190 500 496 496 509 191 192 498 193 192 508 498 193 503 194 \
498 503 193 503 510 194 495 506 501 501 511 495 495 511 505 500 501 496 501 504 496 504 509 496 497 502 500 497 503 502 497 510 503 502 503 \
498 498 511 502 498 508 505 505 511 498 499 504 501 501 506 499 506 507 499 500 502 501 502 511 501 2 41 542 181 2 529 529 2 542 45 3 541 3 \
192 530 3 530 541 18 183 529 195 18 546 18 529 546 194 19 530 19 221 545 530 19 545 20 209 599 212 20 520 520 20 599 21 210 520 213 21 520 \
22 217 595 218 22 521 521 22 595 23 220 521 235 23 598 23 521 598 24 236 516 241 24 523 24 516 523 25 242 560 247 25 605 25 560 605 26 248 \
558 262 26 555 555 26 558 27 263 557 277 27 556 556 27 557 28 278 596 292 28 597 28 596 597 29 293 564 307 29 565 29 564 565 30 308 554 313 \
30 553 553 30 554 31 314 585 319 31 561 561 31 585 41 42 531 41 531 542 42 43 589 531 42 589 43 44 601 589 43 601 44 45 532 44 532 601 532 \
45 541 182 181 529 183 182 529 192 193 530 193 194 530 196 195 546 197 196 551 523 196 546 196 523 566 551 196 566 198 197 247 197 246 247 \
246 197 551 199 198 584 198 247 605 584 198 605 200 199 576 199 573 576 573 199 584 201 200 592 200 576 592 202 201 540 540 201 592 203 202 \
602 202 540 575 202 575 602 204 203 580 580 203 602 205 204 570 204 549 570 549 204 580 206 205 604 205 570 604 207 206 591 206 583 591 583 \
206 604 208 207 567 567 207 591 209 208 599 547 208 567 208 547 599 210 211 520 211 212 520 214 213 543 213 520 543 215 214 565 214 543 565 \
216 215 564 564 215 565 217 216 595 544 216 564 216 544 595 219 218 521 220 219 521 221 222 545 222 223 552 545 222 554 222 552 554 224 314 \
223 314 315 223 223 315 552 224 225 585 314 224 585 225 226 539 225 539 579 225 579 585 226 227 593 539 226 593 227 228 571 227 571 593 228 \
229 600 228 550 571 550 228 600 229 230 600 230 231 569 230 569 577 230 577 600 231 232 603 569 231 603 232 233 590 582 232 590 232 582 603 \
233 234 568 233 568 590 234 235 548 234 548 568 548 235 598 236 237 512 236 512 516 237 238 531 512 237 531 238 239 542 531 238 542 239 240 \
529 239 529 542 240 241 546 529 240 546 241 523 546 242 243 515 242 515 560 243 244 528 515 243 528 244 245 566 528 244 566 245 246 551 245 \
551 566 248 249 526 248 526 558 249 250 574 526 249 574 250 251 539 250 539 574 251 252 579 539 251 579 252 253 518 252 518 579 253 254 587 \
518 253 587 254 255 559 254 559 587 255 256 572 559 255 572 256 257 588 572 256 588 257 258 517 257 517 588 258 259 573 517 258 573 259 260 \
576 573 259 576 260 261 538 260 538 576 261 262 607 538 261 607 262 555 607 263 264 527 263 527 557 264 265 578 527 264 578 265 266 550 265 \
550 578 266 267 571 550 266 571 267 268 533 267 533 571 268 269 608 533 268 608 269 270 558 269 558 608 270 271 555 270 555 558 271 272 525 \
271 525 555 272 273 581 525 272 581 273 274 540 273 540 581 274 275 575 540 274 575 275 276 534 275 534 575 276 277 606 534 276 606 277 556 \
606 278 279 562 278 562 596 279 280 537 279 537 562 280 281 569 537 280 569 281 282 577 569 281 577 282 283 535 282 535 577 283 284 609 535 \
283 609 284 285 557 284 557 609 285 286 556 285 556 557 286 287 524 286 524 556 287 288 580 524 287 580 288 289 549 288 549 580 289 290 570 \
549 289 570 290 291 536 290 536 570 291 292 563 536 291 563 563 292 597 293 294 544 293 544 564 294 295 548 544 294 548 295 296 568 548 295 \
568 296 297 590 568 296 590 297 298 582 297 582 590 298 299 562 298 562 603 582 298 603 299 300 596 562 299 596 300 301 597 596 300 597 301 \
302 563 301 563 597 302 303 583 563 302 604 302 583 604 303 304 591 583 303 591 304 305 567 304 567 591 305 306 547 305 547 567 306 307 543 \
306 543 547 543 307 565 308 309 545 308 545 554 309 310 530 309 530 545 310 311 541 530 310 541 311 312 532 311 532 541 312 313 522 312 522 \
532 522 313 553 315 316 552 316 317 519 316 519 552 317 318 513 317 513 519 318 319 514 513 318 514 514 319 561 516 512 594 512 531 589 512 \
589 594 513 514 586 519 513 553 553 513 594 513 586 594 514 559 586 559 514 587 514 561 587 515 528 586 560 515 588 572 515 586 515 572 588 \
523 516 566 516 528 566 528 516 594 517 573 584 517 584 588 579 518 585 585 518 587 552 519 554 519 553 554 543 520 547 547 520 599 521 595 \
598 532 522 601 522 553 594 589 522 594 522 589 601 556 524 606 524 580 606 555 525 607 525 581 592 525 592 607 558 526 608 526 574 593 526 \
593 608 557 527 609 527 578 600 527 600 609 586 528 594 571 533 593 593 533 608 575 534 602 534 580 602 580 534 606 577 535 600 600 535 609 \
536 563 604 570 536 604 562 537 603 537 569 603 576 538 592 592 538 607 574 539 593 581 540 592 544 548 598 595 544 598 578 550 600 559 572 \
586 584 560 588 560 584 605 561 585 587 53 4 628 4 187 628 5 67 629 323 5 629 184 18 630 18 195 630 209 20 631 20 320 631 54 53 626 626 53 \
628 55 54 632 54 626 632 56 55 614 614 55 632 57 56 617 56 614 617 58 57 623 57 617 623 59 58 619 619 58 623 60 59 620 59 619 620 61 60 621 \
60 620 621 62 61 622 61 621 622 63 62 618 618 62 622 64 63 616 616 63 618 65 64 615 615 64 616 66 65 612 612 65 615 67 66 627 66 612 627 67 \
627 629 185 184 611 611 184 630 186 185 611 187 186 626 186 611 626 187 626 628 195 196 624 195 624 630 196 197 613 196 613 624 197 198 614 \
613 197 614 198 199 617 614 198 617 199 200 623 617 199 623 200 201 619 200 619 623 201 202 620 619 201 620 202 203 621 620 202 621 203 204 \
622 621 203 622 204 205 618 204 618 622 205 206 616 205 616 618 206 207 615 206 615 616 207 208 633 615 207 633 208 209 625 208 625 633 625 \
209 631 320 321 610 320 610 631 321 322 610 322 323 610 610 323 629 625 610 627 610 625 631 627 610 629 611 624 626 624 611 630 612 615 633 \
612 625 627 625 612 633 613 614 632 624 613 632 626 624 632 8 653 93 327 653 8 79 652 9 9 652 191 188 654 19 19 654 221 235 655 23 23 655 \
324 80 650 79 650 652 79 81 656 80 80 656 650 82 638 81 638 656 81 83 641 82 82 641 638 84 643 83 83 643 641 85 644 84 84 644 643 86 645 85 \
85 645 644 87 646 86 86 646 645 88 647 87 87 647 646 89 642 88 642 647 88 90 640 89 640 642 89 91 639 90 639 640 90 92 657 91 91 657 639 93 \
651 92 651 657 92 93 653 651 189 635 188 635 654 188 190 635 189 191 650 190 190 650 635 191 652 650 221 648 222 221 654 648 222 636 223 222 \
648 636 223 638 224 636 638 223 224 641 225 638 641 224 225 643 226 641 643 225 226 644 227 643 644 226 227 645 228 644 645 227 228 646 229 \
645 646 228 229 647 230 646 647 229 230 642 231 230 647 642 231 640 232 231 642 640 232 639 233 232 640 639 233 637 234 233 639 637 234 649 \
235 637 649 234 649 655 235 324 649 325 324 655 649 325 634 326 325 649 634 326 634 327 634 653 327 649 651 634 651 653 634 635 650 648 648 \
654 635 636 656 638 648 656 636 639 657 637 637 651 649 637 657 651 650 656 648 5 673 70 323 673 5 68 670 6 6 670 331 212 672 20 20 672 320 \
21 671 210 328 671 21 69 662 68 662 670 68 70 667 69 69 667 662 70 673 667 210 661 211 210 671 661 211 666 212 661 666 211 666 672 212 320 \
659 321 320 672 659 321 663 322 659 663 321 322 660 323 322 663 660 660 673 323 329 668 328 668 671 328 330 658 329 658 668 329 331 669 330 \
330 669 658 331 670 669 664 668 658 658 674 664 669 674 658 659 664 663 659 666 664 659 672 666 663 665 660 665 667 660 667 673 660 664 666 \
661 661 668 664 661 671 668 662 667 665 665 674 662 669 670 662 662 674 669 664 665 663 664 674 665 7 689 76 335 689 7 78 687 8 8 687 327 \
218 690 22 22 690 332 23 688 220 324 688 23 76 684 77 76 689 684 77 679 78 77 684 679 679 687 78 219 683 218 683 690 218 220 678 219 678 683 \
219 220 688 678 325 685 324 685 688 324 326 675 325 675 685 325 327 686 326 326 686 675 327 687 686 332 676 333 332 690 676 333 680 334 676 \
680 333 334 677 335 334 680 677 677 689 335 675 686 681 681 691 675 675 691 685 676 682 680 676 683 682 676 690 683 680 681 677 681 684 677 \
684 689 677 682 683 678 678 691 682 678 688 685 685 691 678 679 684 681 681 686 679 686 687 679 680 682 681 682 691 681 6 702 71 331 702 6 \
75 703 7 7 703 335 213 705 21 21 705 328 22 704 217 332 704 22 71 698 72 71 702 698 72 701 73 698 701 72 73 694 74 73 701 694 74 699 75 694 \
699 74 699 703 75 214 697 213 697 705 213 215 695 214 695 697 214 216 700 215 215 700 695 217 696 216 696 700 216 217 704 696 328 697 329 \
328 705 697 329 693 330 329 697 693 330 693 331 693 702 331 333 692 332 692 704 332 334 692 333 335 699 334 334 699 692 335 703 699 692 699 \
696 696 704 692 697 698 693 698 702 693 695 700 694 694 701 695 696 699 694 694 700 696 695 698 697 695 701 698 10 97 730 102 10 731 339 10 \
730 10 339 731 236 24 729 24 241 732 24 336 729 336 24 732 97 98 712 97 712 730 98 99 728 712 98 728 99 100 706 99 706 728 100 101 727 706 \
100 727 101 102 710 101 710 727 710 102 731 237 236 713 713 236 729 238 237 726 237 713 726 239 238 707 707 238 726 240 239 725 239 707 725 \
241 240 711 711 240 725 241 711 732 336 337 714 337 336 717 336 714 729 717 336 732 338 337 708 337 338 709 708 337 717 337 709 714 338 339 \
721 339 338 722 338 708 722 709 338 721 721 339 730 339 722 731 706 724 728 724 706 733 706 727 733 707 723 725 723 707 726 708 717 718 708 \
718 719 708 719 722 714 709 715 715 709 716 716 709 721 719 710 722 710 719 727 722 710 731 717 711 725 711 717 732 712 716 721 716 712 728 \
712 721 730 713 714 715 714 713 729 713 715 726 715 716 720 715 720 723 715 723 726 720 716 724 724 716 728 718 717 725 719 718 720 720 718 \
723 723 718 725 719 720 733 727 719 733 720 724 733 11 103 758 108 11 759 343 11 758 11 343 759 242 25 757 25 247 760 25 340 757 340 25 760 \
103 104 740 103 740 758 104 105 756 740 104 756 105 106 734 105 734 756 106 107 755 734 106 755 107 108 738 107 738 755 738 108 759 243 242 \
741 741 242 757 244 243 754 243 741 754 245 244 735 735 244 754 246 245 753 245 735 753 247 246 739 739 246 753 247 739 760 340 341 742 341 \
340 745 340 742 757 745 340 760 342 341 736 341 342 737 736 341 745 341 737 742 342 343 749 343 342 750 342 736 750 737 342 749 749 343 758 \
343 750 759 734 752 756 752 734 761 734 755 761 735 751 753 751 735 754 736 745 746 736 746 747 736 747 750 742 737 743 743 737 744 744 737 \
749 747 738 750 738 747 755 750 738 759 745 739 753 739 745 760 740 744 749 744 740 756 740 749 758 741 742 743 742 741 757 741 743 754 743 \
744 748 743 748 751 743 751 754 748 744 752 752 744 756 746 745 753 747 746 748 748 746 751 751 746 753 747 748 761 755 747 761 748 752 761 \
12 109 828 123 12 826 12 347 826 347 12 828 248 26 829 26 262 827 344 26 827 26 344 829 109 110 775 109 775 828 110 111 783 775 110 783 111 \
112 771 111 771 783 112 113 777 771 112 777 113 114 782 777 113 782 114 115 764 114 764 782 115 116 790 764 115 790 116 117 768 116 768 790 \
117 118 806 768 117 806 118 119 766 118 766 806 119 120 785 766 119 785 120 121 765 120 765 785 121 122 789 765 121 789 122 123 776 122 776 \
789 776 123 826 249 248 792 792 248 829 250 249 773 773 249 792 251 250 807 250 773 807 252 251 767 767 251 807 253 252 784 252 767 784 254 \
253 799 253 784 799 255 254 770 770 254 799 256 255 798 255 770 798 257 256 772 772 256 798 258 257 794 257 772 794 259 258 769 769 258 794 \
260 259 805 259 769 805 261 260 774 774 260 805 262 261 801 261 774 801 262 801 827 345 344 815 344 345 817 815 344 827 344 817 829 346 345 \
762 345 346 763 762 345 815 345 763 817 346 347 814 347 346 816 346 762 816 763 346 814 814 347 828 347 816 826 762 815 830 816 762 830 763 \
814 831 817 763 831 782 764 813 764 790 791 764 791 813 785 765 786 786 765 787 787 765 789 766 785 803 766 803 822 806 766 822 781 767 807 \
767 781 810 784 767 820 767 810 820 790 768 804 797 768 806 768 797 825 804 768 825 769 788 805 788 769 812 769 794 819 812 769 819 798 770 \
821 770 799 818 808 770 818 770 808 821 771 777 778 771 778 779 771 779 783 794 772 795 795 772 796 796 772 798 773 781 807 781 773 823 773 \
792 793 773 793 823 788 774 805 774 788 824 801 774 802 802 774 824 775 783 811 775 811 814 775 814 828 789 776 809 809 776 816 816 776 826 \
778 777 780 780 777 782 779 778 781 778 780 810 781 778 810 779 781 823 783 779 811 811 779 823 780 782 813 800 780 813 780 800 820 810 780 \
820 799 784 800 800 784 820 785 786 803 786 787 788 786 788 812 803 786 812 788 787 824 787 789 809 787 809 824 791 790 804 791 804 808 791 \
808 818 813 791 818 793 792 817 817 792 829 793 811 823 811 793 831 793 817 831 794 795 819 795 796 797 795 797 822 819 795 822 797 796 825 \
796 798 821 796 821 825 797 806 822 799 800 818 800 813 818 801 802 815 801 815 827 809 802 824 802 809 830 815 802 830 803 812 819 803 819 \
822 808 804 821 821 804 825 809 816 830 814 811 831 13 124 897 138 13 895 13 351 895 351 13 897 263 27 896 27 277 894 348 27 894 27 348 896 \
124 125 868 124 868 897 125 126 844 125 844 868 126 127 875 844 126 875 127 128 840 127 840 875 128 129 857 840 128 857 129 130 839 129 839 \
857 130 131 855 839 130 855 131 132 841 131 841 855 132 133 848 841 132 848 133 134 843 133 843 848 134 135 856 843 134 856 135 136 834 135 \
834 856 136 137 859 834 136 859 137 138 846 137 846 859 846 138 895 264 263 845 845 263 896 265 264 863 264 845 863 266 265 838 838 265 863 \
267 266 867 266 838 867 268 267 835 835 267 867 269 268 870 268 835 870 270 269 836 836 269 870 271 270 876 270 836 876 272 271 878 271 876 \
878 273 272 837 837 272 878 274 273 872 273 837 872 275 274 842 842 274 872 276 275 861 275 842 861 277 276 847 847 276 861 277 847 894 348 \
349 887 349 348 888 348 887 896 888 348 894 350 349 832 349 350 833 832 349 888 349 833 887 350 351 886 351 350 889 350 832 889 833 350 886 \
886 351 897 351 889 895 832 888 899 889 832 899 833 886 898 887 833 898 856 834 879 834 859 860 834 860 879 835 867 881 870 835 885 835 881 \
885 836 870 871 836 871 893 876 836 893 872 837 877 877 837 890 837 878 890 838 863 864 838 864 865 838 865 867 839 855 880 857 839 858 858 \
839 880 840 857 874 840 874 892 875 840 892 841 848 849 841 849 850 841 850 855 861 842 884 842 872 873 842 873 884 848 843 853 853 843 854 \
854 843 856 868 844 869 869 844 891 844 875 891 863 845 882 882 845 887 887 845 896 859 846 883 883 846 889 889 846 895 847 861 862 847 862 \
888 847 888 894 849 848 853 850 849 851 851 849 852 852 849 853 850 851 893 855 850 880 850 871 880 871 850 893 851 852 876 851 876 893 852 \
853 890 876 852 878 878 852 890 853 854 890 854 856 879 854 873 877 873 854 879 854 877 890 857 858 874 871 858 880 858 871 885 874 858 885 \
860 859 883 862 860 883 860 862 884 860 873 879 873 860 884 862 861 884 862 883 899 888 862 899 864 863 882 865 864 866 866 864 891 869 864 \
882 864 869 891 865 866 892 867 865 881 865 874 881 874 865 892 875 866 891 866 875 892 868 869 886 868 886 897 869 882 898 886 869 898 871 \
870 885 873 872 877 881 874 885 882 887 898 883 889 899 14 139 967 153 14 965 14 355 965 355 14 967 278 28 966 28 292 964 352 28 964 28 352 \
966 139 140 935 139 935 967 140 141 912 140 912 935 141 142 945 912 141 945 142 143 908 142 908 945 143 144 916 908 143 916 144 145 907 144 \
907 916 145 146 920 907 145 920 146 147 910 146 910 920 147 148 926 910 147 926 148 149 905 148 905 926 149 150 944 905 149 944 150 151 903 \
150 903 944 151 152 937 903 151 937 152 153 915 152 915 937 915 153 965 279 278 914 914 278 966 280 279 921 279 914 921 281 280 906 906 280 \
921 282 281 925 281 906 925 283 282 902 902 282 925 284 283 943 283 902 943 285 284 904 904 284 943 286 285 933 285 904 933 287 286 911 911 \
286 933 288 287 928 287 911 928 289 288 909 909 288 928 290 289 932 289 909 932 291 290 913 913 290 932 292 291 939 291 913 939 292 939 964 \
352 353 953 353 352 954 352 953 966 954 352 964 354 353 900 353 354 901 900 353 954 353 901 953 354 355 952 355 354 955 354 900 955 901 354 \
952 952 355 967 355 955 965 900 954 968 955 900 968 901 952 969 953 901 969 902 925 949 943 902 956 902 949 956 903 931 944 931 903 961 903 \
937 942 903 942 961 919 904 943 904 919 963 933 904 934 934 904 963 926 905 941 941 905 960 905 944 960 906 921 922 906 922 923 906 923 925 \
916 907 917 917 907 918 918 907 920 908 916 940 908 924 945 924 908 962 908 940 962 909 928 929 909 929 930 909 930 932 920 910 947 910 926 \
927 910 927 947 928 911 958 911 933 957 946 911 957 911 946 958 935 912 936 936 912 959 912 945 959 913 932 948 939 913 950 913 948 950 921 \
914 951 951 914 953 953 914 966 937 915 938 938 915 955 955 915 965 916 917 940 917 918 919 917 919 956 940 917 956 919 918 963 918 920 947 \
918 947 963 919 943 956 922 921 951 923 922 924 924 922 959 936 922 951 922 936 959 923 924 962 925 923 949 949 923 962 945 924 959 927 926 \
941 927 934 947 934 927 957 927 941 946 927 946 957 929 928 958 930 929 931 931 929 960 929 958 960 930 931 961 932 930 948 948 930 961 944 \
931 960 933 934 957 947 934 963 935 936 952 935 952 967 936 951 969 952 936 969 937 938 942 942 938 950 950 938 968 938 955 968 939 950 954 \
939 954 964 949 940 956 940 949 962 946 941 958 958 941 960 948 942 950 942 948 961 954 950 968 951 953 969 15 154 1005 168 15 1003 15 357 \
1003 357 15 1005 293 29 1004 29 307 1002 356 29 1002 29 356 1004 154 155 994 154 994 1005 155 156 981 155 981 994 156 157 982 981 156 982 \
157 158 978 157 978 982 158 159 993 978 158 993 159 160 980 159 980 993 160 161 991 980 160 991 161 162 985 161 985 991 162 163 979 162 979 \
985 163 164 990 979 163 990 164 165 983 164 983 990 165 166 977 165 977 983 166 167 987 977 166 987 167 168 997 987 167 997 997 168 1003 294 \
293 996 996 293 1004 295 294 989 989 294 996 296 295 976 976 295 989 297 296 988 296 976 988 298 297 972 972 297 988 299 298 992 298 972 992 \
300 299 975 975 299 992 301 300 1000 300 975 1000 302 301 998 301 986 998 986 301 1000 303 302 974 974 302 998 304 303 1001 303 974 1001 305 \
304 999 304 984 999 984 304 1001 306 305 973 973 305 999 307 306 995 306 973 995 307 995 1002 356 357 970 357 356 971 356 970 1004 971 356 \
1002 970 357 1005 357 971 1003 970 994 996 994 970 1005 970 996 1004 971 995 997 995 971 1002 971 997 1003 972 988 1008 992 972 1010 972 \
1008 1010 995 973 1015 973 999 1012 973 1012 1015 974 998 1011 1001 974 1016 974 1011 1016 975 992 1007 1000 975 1013 975 1007 1013 988 976 \
1009 976 989 1006 976 1006 1009 983 977 984 984 977 1012 977 987 1012 982 978 1009 978 993 1008 978 1008 1009 985 979 986 986 979 1011 979 \
990 1011 980 991 1007 993 980 1010 980 1007 1010 981 982 1006 994 981 1014 981 1006 1014 1006 982 1009 983 984 1016 990 983 1016 999 984 \
1012 984 1001 1016 985 986 1013 991 985 1013 998 986 1011 986 1000 1013 987 997 1015 1012 987 1015 1008 988 1009 989 996 1014 1006 989 1014 \
1011 990 1016 1007 991 1013 1007 992 1010 1008 993 1010 996 994 1014 997 995 1015 16 169 1041 174 16 1042 361 16 1041 16 361 1042 308 30 \
1040 30 313 1043 30 358 1040 358 30 1043 169 170 1023 169 1023 1041 170 171 1038 1023 170 1038 171 172 1017 171 1017 1038 172 173 1037 1017 \
172 1037 173 174 1021 173 1021 1037 1021 174 1042 309 308 1024 1024 308 1040 310 309 1039 309 1024 1039 311 310 1018 1018 310 1039 312 311 \
1036 311 1018 1036 313 312 1022 1022 312 1036 313 1022 1043 358 359 1025 359 358 1028 358 1025 1040 1028 358 1043 360 359 1019 359 360 1020 \
1019 359 1028 359 1020 1025 360 361 1032 361 360 1033 360 1019 1033 1020 360 1032 1032 361 1041 361 1033 1042 1017 1035 1038 1035 1017 1044 \
1017 1037 1044 1018 1034 1036 1034 1018 1039 1019 1028 1029 1019 1029 1030 1019 1030 1033 1025 1020 1026 1026 1020 1027 1027 1020 1032 1030 \
1021 1033 1021 1030 1037 1033 1021 1042 1028 1022 1036 1022 1028 1043 1023 1027 1032 1027 1023 1038 1023 1032 1041 1024 1025 1026 1025 1024 \
1040 1024 1026 1039 1026 1027 1031 1026 1031 1034 1026 1034 1039 1031 1027 1035 1035 1027 1038 1029 1028 1036 1030 1029 1031 1031 1029 1034 \
1034 1029 1036 1030 1031 1044 1037 1030 1044 1031 1035 1044 17 175 1069 180 17 1070 365 17 1069 17 365 1070 314 31 1068 31 319 1071 31 362 \
1068 362 31 1071 175 176 1051 175 1051 1069 176 177 1066 1051 176 1066 177 178 1045 177 1045 1066 178 179 1065 1045 178 1065 179 180 1049 \
179 1049 1065 1049 180 1070 315 314 1052 1052 314 1068 316 315 1067 315 1052 1067 317 316 1046 1046 316 1067 318 317 1064 317 1046 1064 319 \
318 1050 1050 318 1064 319 1050 1071 362 363 1053 363 362 1056 362 1053 1068 1056 362 1071 364 363 1047 363 364 1048 1047 363 1056 363 1048 \
1053 364 365 1060 365 364 1061 364 1047 1061 1048 364 1060 1060 365 1069 365 1061 1070 1045 1063 1066 1063 1045 1072 1045 1065 1072 1046 \
1062 1064 1062 1046 1067 1047 1056 1057 1047 1057 1058 1047 1058 1061 1053 1048 1054 1054 1048 1055 1055 1048 1060 1058 1049 1061 1049 1058 \
1065 1061 1049 1070 1056 1050 1064 1050 1056 1071 1051 1055 1060 1055 1051 1066 1051 1060 1069 1052 1053 1054 1053 1052 1068 1052 1054 1067 \
1054 1055 1059 1054 1059 1062 1054 1062 1067 1059 1055 1063 1063 1055 1066 1057 1056 1064 1058 1057 1059 1059 1057 1062 1062 1057 1064 1058 \
1059 1072 1065 1058 1072 1059 1063 1072;13.098 14.469 14.657 14.087 7.057 1.0349 .89615 .91234 1.0026 6.7346 6.1555 7.1011 .45205 .33223 \
.16395 2.0462 6.2089 7.5421 6.8472 6.8406 1.022 .89753 .94595 .93336 6.2502 6.9724 .45824 .31551 .15598 2.0434 6.2918 7.4881 10.871 12.317 \
12.044 9.6986 10.984 10.662 7.2651 6.0117 10.532 11.111 10.123 12.017 12.069 10.819 10.286 7.9069 4.8181 9.2746 9.1205 5.5928 5.1992 8.7629 \
8.2911 8.6671 9.3426 7.9317 7.723 6.5835 5.9983 5.9513 4.6268 4.477 3.5389 3.6136 2.6441 1.7587 .49993 .45228 .54311 1.3957 1.6434 1.5979 \
1.5924 1.4009 .43566 .37152 .46847 8.7344 8.7153 9.2902 9.626 8.0059 7.6276 6.6635 6.0001 5.0748 4.6666 3.758 3.6716 3.8019 2.7602 1.8786 \
8.8014 5.4705 5.2527 16.033 18.778 10.824 12.387 14.44 13.796 14.315 14.866 7.3878 9.3067 15.28 12.684 2.1857 7.0561 12.673 14.782 14.999 \
11.539 6.5902 2.9605 6.6314 11.667 15.286 14.844 13.011 6.8923 2.1994 1.635 4.9702 9.3534 9.5356 9.5123 6.233 1.8914 .50617 1.8997 6.4505 \
9.5357 11.044 9.1498 4.8764 1.5109 .66826 2.6045 5.9395 7.2721 7.1904 4.4591 1.3945 .30719 1.1449 4.8353 7.1722 7.3623 5.9311 2.6013 .66193 \
1.5138 1.4521 3.0656 4.9696 5.1903 3.5932 1.0193 .15315 .9713 3.5902 5.1724 4.9577 3.0664 1.4518 1.5301 13.265 16.769 12.514 10.829 19.974 \
15.474 12.56 15.349 9.3057 7.7912 14.852 14.239 8.8941 5.5139 5.1681 4.8153 4.2137 4.0085 4.2291 4.0119 4.2175 3.956 6.1621 9.1646 5.6964 \
5.2348 8.7684 8.4466 9.6552 9.6616 8.1041 6.5698 6.3292 5.9731 4.9205 4.5721 3.5527 3.6469 3.8056 2.7129 1.7855 .54006 .4682 .55058 1.4165 \
1.5624 1.5997 1.6449 1.3539 .59125 .3824 .48616 8.8236 9.0052 9.312 9.5496 8.2397 8.5094 6.6423 5.5492 5.7626 4.2495 3.9634 3.6111 3.6136 \
2.6257 1.831 16.076 18.771 11.041 12.519 16.739 13.879 14.156 14.742 7.5532 9.6404 14.266 12.79 2.1534 7.173 12.277 15.051 15.02 11.515 \
6.5546 3.0028 6.393 11.538 14.942 15.113 12.527 6.9242 2.1958 1.5692 4.9245 9.529 11.053 9.6157 6.2198 1.8465 .4986 1.9323 6.4809 10.475 \
10.961 8.0003 5.0058 1.5601 .67265 2.5641 5.9041 7.3252 7.3509 4.4657 1.485 .30672 1.1355 4.9396 7.1596 7.4155 5.9193 2.5673 .69199 1.4968 \
1.4414 3.0673 4.9545 5.1655 3.5922 .89006 .16193 1.0097 3.728 5.2749 4.7256 3.0135 1.4513 1.5353 13.417 13.218 12.604 11.374 19.734 15.309 \
12.545 14.592 9.5739 8.2769 11.57 14.555 1.178 1.3926 1.3513 1.1548 1.1754 1.3936 1.3146 1.1225 1.2692 1.7845 1.7744 1.2481 1.3189 1.4754 \
1.4851 1.2881 4.5562 2.694 2.3834 4.5955 5.0428 2.6608 2.5724 5.1368 .35742 .26604 .27859 .33744 .24981 .23357 .22717 .25147 .12467 .10273 \
.11339 .13464 .90201 .90095 5.1345 3.2522 2.721 4.6302 5.2605 2.3382 2.8076 5.4613 3.1224 3.1731 6.1116 5.9185 6.2737 6.9058 6.3242 5.8929 \
7.0911 6.6715 7.1948 8.7327 8.694 10.785 10.17 8.3445 9.2256 7.9577 9.2954 9.1878 9.2395 6.9258 1.1103 .7927 10.013 7.2953 3.2006 4.4536 \
4.9302 3.2986 8.7197 8.8233 9.1063 9.809 10.885 8.8657 6.5731 4.5035 3.493 3.7455 9.1745 8.3906 6.7469 10.805 11.329 1.2902 1.277 9.9933 \
9.4768 1.681 1.7841 4.8992 6.8721 8.6072 8.3868 8.3797 7.1551 1.2022 .63966 1.439 .89932 4.968 8.027 9.1821 1.7534 2.024 1.4908 1.6314 \
5.8255 3.163 3.2854 4.3104 3.6023 7.291 5.1778 8.1163 9.6442 4.3816 5.3864 8.5026 6.7682 7.7603 4.3609 6.8613 3.8817 3.8257 7.6483 8.1039 \
5.89 9.4867 9.0265 9.924 3.6327 3.4861 7.4373 6.7477 8.6764 1.2506 .27716 .35103 1.2832 1.4898 4.9657 10.054 4.822 3.1619 3.1768 9.5833 \
3.6526 4.715 5.032 3.0609 4.7672 8.9549 7.8398 5.7456 5.4482 6.9492 6.0607 6.0504 6.8323 6.8985 4.4969 4.6324 5.1352 5.3379 12.365 12.019 \
4.9214 7.2257 4.9431 4.6341 6.3236 6.4909 4.7077 5.8159 5.4303 5.2803 5.4069 8.3969 8.516 11.701 10.795 5.33 5.2083 6.8144 10.528 7.7364 \
8.6702 8.635 9.5762 9.3785 8.5823 5.1527 1.1119 .78004 9.6698 7.1041 2.8172 4.7299 4.9864 3.8415 8.0529 9.1171 8.7913 9.7317 11.036 7.9046 \
6.1831 4.5062 3.5903 3.2198 6.1842 6.5727 6.6955 11.689 10.879 1.2707 1.3167 9.0649 9.4311 1.8335 1.7313 4.7782 5.4148 8.1242 8.3974 8.061 \
7.5141 1.4778 .81127 .74938 1.1284 5.9793 7.0413 9.5104 2.2103 1.6705 1.6204 1.5322 6.8954 3.2267 3.0861 4.88 4.6591 7.9553 5.7782 8.7127 \
6.9279 6.6847 7.3766 4.9498 5.7123 7.9582 4.5013 8.4747 3.834 3.8415 7.7442 8.1659 6.5832 8.3708 7.3795 9.718 3.4995 3.5435 6.7256 6.2775 \
7.5648 1.2989 .3339 .25326 1.2966 1.5596 4.6299 10.19 5.5924 3.3151 3.5504 8.2947 3.3637 4.2816 4.944 3.8795 1.49 3.5044 2.2056 5.2197 5.132 \
2.6448 2.7081 5.8871 3.0082 4.8704 4.5792 3.7914 3.8733 5.5849 4.9364 1.8433 5.0788 1.8078 6.4641 1.4279 6.3409 1.4931 4.773 2.5172 1.4424 \
3.4426 5.2746 2.2223 5.1036 2.641 2.6774 6.2716 3.2099 5.5058 5.1945 4.1371 4.3565 3.5125 4.9153 1.7596 4.9301 1.7943 7.8192 1.4963 6.0169 \
1.3007 5.3851 2.4333 1.5969 1.2022 1.0974 .74183 .86395 1.3074 1.1859 1.2796 .86637 .823 1.193 1.4457 .896 .85131 .84743 .7331 1.3897 1.2891 \
1.3432 1.3328 .83272 .77515 1.4219 1.2533 1.2548 .80432 .81456 1.1438 1.1617 .84795 .84991 .89211 .95495 1.2134 1.5508 1.5043 .90704 .97282 \
1.1724 1.173 1.1726 1.2097 1.0798 1.0805 1.2983 1.3197 1.3597 1.2776 9.2518 8.6096 3.0695 3.3844 13.092 13.208 15.517 15.472 7.3831 7.0763 \
7.0218 5.5522 5.1318 4.8669 3.5035 7.0046 5.9817 6.3337 5.1389 10.583 14.197 11.75 10.42 9.7942 9.4891 9.8663 7.3394 6.3492 6.6684 4.7676 \
3.0319 2.6681 11.519 9.5184 7.7529 8.228 4.3192 4.698 5.1182 5.6926 2.8476 6.3257 1.9173 4.6348 6.2304 2.8717 4.0291 6.4884 7.335 12.249 \
10.244 9.9947 10.034 8.6001 10.188 5.1608 .50573 .38097 7.879 8.2636 7.6828 12.884 4.4459 12.628 4.401 8.7323 7.3289 5.95 6.9661 3.2163 \
3.7703 9.4893 4.0005 4.2496 5.0425 5.7651 8.0577 7.2187 9.5843 10.091 4.0014 4.3073 5.632 7.2874 3.3271 4.4492 2.874 2.1354 9.6806 5.2466 \
4.0936 5.0429 3.4143 7.46 4.6405 3.8123 2.8306 5.619 2.8715 12.607 7.9916 12.345 2.9703 2.1164 4.7924 2.1451 4.7655 4.8163 .94095 1.0011 \
1.0785 .82395 3.6742 6.2832 6.6091 2.8841 4.6559 3.9909 3.9924 3.167 1.0907 .90955 1.1252 .75418 1.1146 1.0428 .38185 .30465 6.0141 6.9526 \
.54633 6.3825 7.3337 2.359 7.9489 .46583 6.1578 6.6262 5.3803 2.1859 3.1226 2.7714 2.1234 .74982 .29923 .47278 1.5705 3.1225 2.8038 .49965 \
8.8441 5.3214 2.2188 6.1853 2.2138 5.3778 1.5419 4.7318 3.2737 3.9349 2.7216 8.6871 1.7585 1.1947 3.3391 .9819 7.1483 3.4371 2.5409 7.6995 \
.50528 3.3072 2.594 4.5729 1.0163 4.7566 1.7146 1.4539 2.6874 2.8876 .62221 .55561 .6054 .58174 2.2494 4.2819 3.6231 .309 .64916 .9603 \
.60669 .97013 .76082 .77665 .23341 .22373 3.1133 4.1331 .41857 4.425 4.8305 1.787 4.0254 4.5251 .29778 2.4884 2.8816 2.6561 1.5066 1.6163 \
3.8276 2.0807 .67558 .98079 .32208 2.4294 1.5608 1.982 1.7865 4.1465 2.7309 .54284 5.4562 2.878 2.3252 2.4579 5.2528 .43975 .20846 1.0752 \
.60226 2.4078 .88518 1.5448 2.3203 1.3029 2.2611 2.592 4.8935 3.8066 1.0964 .22429 2.1067 2.2734 1.046 .71654 .25156 .23643 .4032 .25502 \
1.4158 .50407 2.306 1.5242 2.8157 1.7021 1.709 .34925 .32942 .41095 .40449 .33743 .27899 .26381 .85565 .87257 2.9386 1.4589 3.3218 .2998 \
2.4485 2.4752 3.1081 2.0073 2.0488 1.4245 2.4429 2.9467 2.4438 .35609 .80178 1.2874 3.0145 1.3453 3.3695 .36005 2.1944 2.938 .9327 .97053 \
.93685 .95522 2.5357 2.2573 .26793 3.2346 1.2216 1.2789 1.2488 1.2236 1.4799 .66095 2.3952 1.8265 1.7031 1.8385 1.4844 .18357 .58792 .70925 \
2.3396 8.3869 8.3073 3.4024 2.9107 17.752 16.422 9.6401 11.812 5.9553 5.8386 4.466 7.1485 4.2261 7.2982 3.3749 6.041 6.1249 5.6075 6.2423 \
8.3542 10.847 11.934 9.5346 9.9454 10.129 11.039 11.212 5.3893 5.3514 5.5357 3.0847 2.8958 11.447 11.623 9.7359 9.3336 5.5656 5.1721 4.7266 \
6.2166 3.6114 3.9009 2.004 5.2967 5.8814 3.2034 3.0662 7.1615 7.3083 6.8374 8.6207 9.5022 8.2189 8.9571 10.264 3.5607;0 0 0 0 .002342 .17531 \
.19138 .1914 .17533 .0023519 .0037412 .011746 .034992 .067924 .10861 .17346 .0037481 .011757 .0023476 .0023356 .17531 .19138 .1914 .17533 \
.0037353 .011742 .03499 .067922 .10861 .17346 .0037452 .011751 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 .0013092 .0019427 .0022155 .002802 \
.0043745 .0078576 .014053 .02225 .032387 .044241 .057615 .072394 .088302 .10523 .12302 .14141 .15653 .16746 .19001 .18648 .18132 .19159 \
.19181 .19195 .19182 .19161 .19003 .1865 .18134 .002813 .0043864 .0078625 .014067 .022263 .032402 .044258 .057635 .072412 .088326 .10526 \
.12304 .14143 .15655 .16749 .0012924 .0019332 .0022106 .0032913 .0022648 .0013331 .001457 .0024562 .0032946 .011133 .009574 .0081415 \
.0080511 .0093794 .010944 .034212 .032039 .028879 .02529 .021821 .018954 .017034 .016358 .017029 .018945 .021829 .025279 .028874 .03203 \
.034211 .066886 .063962 .059673 .054738 .049919 .045931 .043383 .042525 .043378 .045921 .049911 .054718 .059669 .063955 .066878 .10739 \
.10394 .09884 .092894 .087038 .082156 .078966 .077871 .078967 .082151 .087026 .092887 .098828 .10394 .10739 .17124 .16494 .15563 .14482 \
.13423 .12545 .11974 .11779 .11974 .12544 .13422 .14481 .15561 .16493 .17123 .0032983 .0024808 .0014828 .0013275 .0022636 .0033019 .010946 \
.0093792 .0080644 .0081434 .009588 .011138 .0013141 .0019523 .0022189 .0014602 .00050895 .00050381 .0014526 .0014449 .00049947 .00051213 \
.001464 .0012781 .0019211 .0022011 .0028026 .0043798 .0078475 .014056 .02225 .032384 .04424 .057615 .072391 .088302 .10523 .12302 .14141 \
.15653 .16746 .19001 .18648 .18132 .19159 .19181 .19195 .19182 .19161 .19003 .1865 .18134 .0028005 .0043797 .0078502 .014061 .022258 .0324 \
.044257 .057634 .072413 .088325 .10526 .12304 .14143 .15655 .16748 .0032903 .0022656 .0013328 .0014718 .0024546 .0032966 .011133 .0095746 \
.0081499 .0080645 .009369 .010943 .034215 .032044 .028875 .025293 .021819 .018945 .017033 .016356 .017027 .018955 .021812 .025281 .028872 \
.032034 .034209 .066882 .063964 .059673 .05473 .049918 .045926 .043377 .042523 .043379 .045923 .049905 .054715 .059674 .063953 .066878 \
.10739 .10394 .098838 .0929 .087041 .082156 .078967 .077871 .078963 .082149 .087025 .092888 .098828 .10393 .10739 .17124 .16493 .15563 \
.14482 .13423 .12545 .11974 .11779 .11973 .12544 .13422 .14481 .15561 .16492 .17123 .00329 .0024415 .0014625 .0013291 .0022893 .0032986 \
.010938 .0093737 .0080718 .0081479 .0095786 .011134 .17486 .17463 .17463 .17485 .17488 .17466 .17466 .17488 .19097 .19076 .19076 .19097 \
.19098 .19077 .19077 .19098 .0028729 .0022712 .0022699 .0028633 .010898 .010402 .010408 .010892 .034189 .033783 .033783 .034191 .067232 \
.066887 .066885 .067234 .10804 .10776 .10776 .10804 .17286 .17286 .0028637 .0022717 .0022699 .0028765 .010902 .010408 .010404 .010897 0 0 0 \
0 0 0 0 0 0 0 0 0 0 0 .0028733 .0078278 .011104 .01093 .0042998 .018867 .018756 .0067125 .18074 .18245 .0028324 .0040271 .07661 .041381 \
.036192 .069238 .0079032 .0017081 .0017199 .0013058 .0014229 .045728 .066031 .081642 .10427 .10428 .032202 .028767 .049688 .00090454 \
.0008837 .17823 .17596 .0029677 .0028726 .16543 .16545 .089096 .059852 .0070409 .0071583 .0045463 .0045373 .038681 .07291 .038672 .072762 \
.013496 .012941 .012855 .11213 .11212 .18132 .18152 .0059627 .15017 .15019 .097918 .098181 .050564 .013447 .021925 .032788 .08777 .064255 \
.028061 .058767 .021883 .078086 .045042 .12622 .1262 .016868 .015209 .0093764 .015287 .015303 .0018744 .13657 .13655 .038543 .03878 .0049414 \
.1846 .1132 .1132 .17345 .16914 .07279 .0011747 .066477 .11272 .11274 .013329 .070708 .036142 .041423 .076249 .00058938 .00071291 .00067001 \
.0015232 .0015649 .00056818 .00089938 .0008655 .0012962 .0013122 .0010588 .0010643 .0016863 .0016913 .00082835 .00084355 .00086892 .00058783 \
.0010561 .001051 .0013096 .0013125 .00056602 .00087107 .00086119 .0015665 .0015959 .00065656 .00070642 .00082675 .00080215 .0017055 .001685 \
.00079779 .0028747 .007812 .011105 .010927 .0043031 .018867 .018749 .0067082 .18074 .18245 .0028325 .0040365 .076612 .04138 .035966 .069236 \
.0079059 .001719 .0017231 .0013035 .0014269 .045729 .066027 .081641 .10427 .10428 .032204 .02876 .049687 .00094969 .00087411 .17823 .17596 \
.0029581 .0028753 .16543 .16544 .089096 .059854 .0070425 .0071485 .0045411 .0045309 .038729 .072908 .072761 .038645 .013503 .012943 .012847 \
.11213 .11212 .18132 .18152 .0059704 .15017 .15019 .097917 .098182 .050564 .013449 .021926 .032749 .058767 .028059 .087767 .064254 .021879 \
.078085 .045041 .12622 .1262 .016863 .015204 .0093711 .015289 .015288 .0018771 .13657 .13655 .038543 .038739 .0049393 .1846 .1132 .1132 \
.17345 .16914 .072787 .0011814 .066479 .11272 .11274 .013329 .070704 .036149 .041377 .076247 .16916 .00073499 .14814 .004773 .0085481 .13328 \
.11339 .016334 .095675 .036783 .049479 .063665 .07912 .025654 .0022636 .16138 .0016168 .16204 .0020372 .16966 .0017901 .16953 .0045603 \
.14804 .16994 .00073343 .0047762 .14816 .0085557 .13331 .11341 .016344 .095698 .025668 .036794 .049496 .063685 .079141 .0022599 .16529 \
.0016167 .16141 .0020536 .16974 .0017724 .17114 .0045678 .14807 .18952 .17967 .17974 .18794 .18761 .17999 .18634 .1848 .18371 .18359 .18984 \
.19003 .19023 .1903 .17935 .17935 .18806 .1803 .18989 .18991 .1844 .18399 .18965 .18537 .18684 .18823 .18817 .17929 .17984 .1794 .17959 \
.19033 .19033 .18317 .19091 .1909 .19134 .19134 .19125 .19108 .19124 .19109 .19144 .19143 .19117 .19126 .19118 .19125 .00096062 .00099251 \
.0016804 .0018144 .0022967 .0022772 .002248 .0022508 .0022201 .0010874 .0010646 .0019802 .00087184 .001151 .00060246 .0022051 .002024 \
.00071157 .00072877 .0013903 .0012472 .0014726 .0012583 .0030666 .0030577 .0028898 .0028561 .00088737 .0074067 .0074621 .0093777 .0096581 \
.0095043 .0094938 .0097546 .0097598 .010128 .0080857 .0080419 .009488 .0074749 .0079861 .0069032 .010094 .0096648 .0070751 .0071542 .0079288 \
.0080674 .008002 .0080673 .010989 .010982 .010609 .010581 .0072335 .033258 .033256 .017241 .026163 .01961 .022606 .01604 .022614 .016004 \
.026167 .01723 .029475 .029474 .032455 .032331 .022616 .023897 .027372 .020415 .025144 .019504 .029651 .019484 .022684 .023909 .027378 \
.025149 .029601 .016016 .016194 .03233 .031164 .019479 .017623 .01619 .016885 .016024 .017242 .017965 .032324 .031172 .020967 .01564 .026201 \
.017392 .026212 .01575 .030114 .022116 .030307 .02213 .017627 .033096 .033105 .033056 .033215 .016543 .019883 .019893 .015672 .018491 \
.028338 .028349 .015884 .03382 .033831 .03388 .033994 .032276 .032228 .066223 .066223 .056405 .047024 .042131 .047016 .056413 .043787 \
.051302 .042087 .056404 .047017 .061339 .064918 .064919 .064753 .043776 .042379 .04153 .041734 .043148 .044791 .048746 .042091 .051443 \
.046969 .044664 .061183 .058458 .061112 .061856 .061182 .058636 .053196 .055971 .051418 .064777 .062785 .043782 .042748 .051439 .053478 \
.047945 .056392 .042065 .048728 .043958 .053553 .04239 .048113 .062656 .062277 .058054 .044883 .066023 .066091 .065873 .065874 .045591 \
.059638 .052305 .041625 .066678 .06675 .066904 .066864 .064587 .064583 .10701 .10701 .083772 .09494 .077567 .083633 .095252 .0797 .089426 \
.089207 .077548 .079683 .1011 .10092 .10534 .10513 .083709 .081122 .078114 .079285 .077552 .10093 .098071 .091996 .094857 .089224 .079672 \
.077959 .083762 .086726 .091976 .088873 .09525 .077547 .076969 .10516 .10297 .10084 .10244 .10533 .085009 .080698 .097843 .080117 .08874 \
.095744 .079312 .07698 .097848 .087097 .10226 .10281 .10673 .1068 .10662 .1066 .082216 .077633 .082238 .099231 .084629 .093555 .089597 \
.077533 .10745 .10736 .10761 .10756 .10509 .10511 .17132 .17132 .12877 .15988 .12883 .11758 .14957 .14962 .13861 .12148 .12146 .15978 .14957 \
.13859 .14397 .11758 .11895 .15979 .13863 .15979 .12878 .1176 .12147 .1287 .16757 .16756 .16758 .16757 .12284 .15199 .11731 .13638 .1719 \
.1719 .17191 .1719 .15475 .11894 .13334 .14393 .1246 .1246 .1548 .11697 .16263 .16263 .13335 .00098253 .00097811 .0018128 .0016848 .0022479 \
.0022293 .0022857 .0022901 .0021581 .0010447 .0010347 .0020251 .00092735 .0012042 .00062147 .0021419 .0020942 .00071794 .00075637 .001315 \
.0013615 .001397 .0013683 .0030432 .0030487 .0029153 .0029001 .0008431 .0074418 .0074528 .0096585 .0093814 .0097767 .0097595 .0094962 \
.0094859 .0099148 .0077721 .0077338 .0097707 .007759 .0083165 .0069594 .0098508 .0099253 .0070394 .0070752 .0081646 .0082206 .0078743 \
.0078793 .010847 .010854 .010776 .010767 .0073855";
