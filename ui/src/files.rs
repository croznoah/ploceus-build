//! Helpers the Code tab (the design's real folder and its files) shares: file icons, size
//! labels and Ploceus's syntax colours, plus the CSS-like motion used by several tabs.
//!
//! The old Files tab (a dummy project with a dummy datasheet, PDF and images) was deleted:
//! the Code tab lists the design's real folder and opens its files.

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, FontId};

use crate::icons::{self, Icon, icon};
use crate::theme::{Theme, hex};

pub(crate) fn entry_icon(path: &str, dir: bool) -> Icon {
    if dir {
        return icon(icons::FOLDER);
    }
    let ext = ext_of(path);
    let any = |list: &[&str]| list.contains(&ext.as_str());
    icon(if any(&["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif", "ico", "svg"]) {
        icons::FILE_IMAGE
    } else if any(&["json", "geojson", "ipynb", "jsonl"]) {
        icons::FILE_BRACES
    } else if any(&["csv", "tsv", "xls", "xlsx", "ods"]) {
        icons::FILE_SPREADSHEET
    } else if any(&[
        "py", "pyi", "js", "mjs", "cjs", "ts", "tsx", "jsx", "sh", "bash", "c", "h", "cpp", "cc", "hpp", "ino", "rs", "scad", "gcode", "gco", "nc", "html",
        "htm", "css", "xml", "yml", "yaml", "toml", "ini", "cfg", "sql", "weave",
    ]) {
        icons::FILE_CODE
    } else if any(&["stl", "step", "stp", "3mf", "obj", "ply", "glb", "gltf", "iges", "igs", "brep", "brp", "fcstd", "off", "dxf"]) {
        icons::FILE_BOX
    } else if any(&["zip", "gz", "7z", "tar"]) {
        icons::FILE_ARCHIVE
    } else if any(&["pdf", "md", "markdown", "txt", "log", "rst"]) {
        icons::FILE_TEXT
    } else {
        icons::FILE
    })
}

fn ext_of(path: &str) -> String {
    path.rsplit('/').next().unwrap_or("").rsplit('.').next().unwrap_or("").to_lowercase()
}

pub(crate) fn size_label(n: u64) -> String {
    if n > 1_000_000 {
        format!("{:.1} MB", n as f64 / 1e6)
    } else if n > 1000 {
        format!("{} KB", (n as f64 / 1e3).round())
    } else {
        format!("{n} B")
    }
}

// ---------------------------------------------------------------- preview


fn line_job(spans: &[(Tok, String)], font: &FontId, base: Color32, colors: &Syntax) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (tok, s) in spans {
        if s.is_empty() {
            continue;
        }
        let (color, italics) = match tok {
            Tok::Plain => (base, false),
            Tok::Kw => (colors.kw, false),
            Tok::Str => (colors.str, false),
            Tok::Num => (colors.num, false),
            Tok::Fn => (colors.fn_, false),
            Tok::Type => (colors.ty, false),
            Tok::Com => (colors.com, true),
            Tok::Attr => (colors.attr, false),
            Tok::Meta => (colors.meta, false),
        };
        let font_id = font.clone();
        job.append(s, 0.0, TextFormat { font_id, color, italics, ..Default::default() });
    }
    if job.sections.is_empty() {
        job.append(" ", 0.0, TextFormat { font_id: font.clone(), color: base, ..Default::default() });
    }
    job.wrap = TextWrapping::no_max_width();
    job
}

/// Ploceus source as one layout job, coloured for the Code
/// tab's editor. Plain if the colouring would not give back the text.
pub fn ploceus_job(text: &str, font: &FontId, t: &Theme) -> LayoutJob {
    let colors = syntax(t);
    let mut job = LayoutJob::default();
    let plain = TextFormat { font_id: font.clone(), color: t.text, ..Default::default() };
    for (i, line) in hl_ploceus(text).iter().enumerate() {
        if i > 0 {
            job.append("\n", 0.0, plain.clone());
        }
        if line.iter().all(|(_, s)| s.is_empty()) {
            continue;
        }
        let lj = line_job(line, font, t.text, &colors);
        for sec in &lj.sections {
            job.append(&lj.text[sec.byte_range.start.0..sec.byte_range.end.0], 0.0, sec.format.clone());
        }
    }
    if job.text != text {
        return LayoutJob::single_section(text.to_string(), plain);
    }
    job.wrap = TextWrapping::no_max_width();
    job
}

struct Syntax {
    kw: Color32,
    str: Color32,
    num: Color32,
    fn_: Color32,
    ty: Color32,
    com: Color32,
    attr: Color32,
    meta: Color32,
}

fn syntax(t: &Theme) -> Syntax {
    if t.dark {
        Syntax {
            kw: hex(0xd08bf0),
            str: hex(0x9ccc65),
            num: hex(0xf0a35e),
            fn_: hex(0x7cb0ff),
            ty: hex(0xe8c070),
            com: hex(0x7d838c),
            attr: hex(0xff8f80),
            meta: hex(0xa99cff),
        }
    } else {
        Syntax {
            kw: hex(0xa626a4),
            str: hex(0x3d8a2a),
            num: hex(0xb35c00),
            fn_: hex(0x2f63c9),
            ty: hex(0xb0761a),
            com: hex(0x8a8f98),
            attr: hex(0xc0392b),
            meta: hex(0x6b5fc7),
        }
    }
}

// ---------------------------------------------------------------- highlighting

/// highlight.js scopes, reduced to the colours FilesPanel gives them.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tok {
    Plain,
    Kw,
    Str,
    Num,
    Fn,
    Type,
    Com,
    Attr,
    Meta,
}


type Line = Vec<(Tok, String)>;

struct Spans(Line);

impl Spans {
    fn push(&mut self, tok: Tok, s: &str) {
        if s.is_empty() {
            return;
        }
        if let Some(last) = self.0.last_mut()
            && last.0 == tok
        {
            last.1.push_str(s);
            return;
        }
        self.0.push((tok, s.to_string()));
    }
}

fn ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}
fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn cat(c: &[char]) -> String {
    c.iter().collect()
}

/// A number literal at `i`, if one starts there: returns its end.
fn number_at(c: &[char], i: usize) -> Option<usize> {
    if i > 0 && (ident_char(c[i - 1]) || c[i - 1] == '.') {
        return None;
    }
    let digit = |k: usize| k < c.len() && c[k].is_ascii_digit();
    if !(digit(i) || (c[i] == '.' && digit(i + 1))) {
        return None;
    }
    let mut j = i;
    if c[j] == '0' && j + 1 < c.len() && matches!(c[j + 1], 'x' | 'X') {
        j += 2;
        while j < c.len() && (c[j].is_ascii_hexdigit() || c[j] == '_') {
            j += 1;
        }
        return Some(j);
    }
    while digit(j) || (j < c.len() && c[j] == '_') {
        j += 1;
    }
    if j < c.len() && c[j] == '.' && !(j + 1 < c.len() && (ident_start(c[j + 1]) || c[j + 1] == '.')) {
        j += 1;
        while digit(j) {
            j += 1;
        }
    }
    if j < c.len() && matches!(c[j], 'e' | 'E') && (digit(j + 1) || (j + 2 < c.len() && matches!(c[j + 1], '+' | '-') && digit(j + 2))) {
        j += 2;
        while digit(j) {
            j += 1;
        }
    }
    if j < c.len() && matches!(c[j], 'j' | 'J' | 'l' | 'L') {
        j += 1;
    }
    if j < c.len() && ident_char(c[j]) {
        return None;
    }
    Some(j)
}


fn word_end(c: &[char], mut j: usize) -> usize {
    while j < c.len() && ident_char(c[j]) {
        j += 1;
    }
    j
}


const PLOCEUS_KEYWORDS: &[&str] = &[
    "design", "param", "let", "part", "material", "check", "require", "in", "on", "at", "through", "cut", "add", "fn", "if", "else", "for", "use", "include", "as", "export",
    "along", "depth", "true", "false",
];

/// Ploceus source, coloured the way the highlight.js grammars colour their closest relatives.
fn hl_ploceus(text: &str) -> Vec<Line> {
    text.split('\n')
        .map(|line| {
            let c: Vec<char> = line.chars().collect();
            let mut s = Spans(vec![]);
            let mut i = 0;
            let mut name_next = false;
            while i < c.len() {
                let ch = c[i];
                if ch == '/' && c.get(i + 1) == Some(&'/') {
                    s.push(Tok::Com, &cat(&c[i..]));
                    break;
                }
                if ch == '"' {
                    let end = c[i + 1..].iter().position(|&x| x == '"').map(|k| i + k + 2).unwrap_or(c.len());
                    s.push(Tok::Str, &cat(&c[i..end]));
                    i = end;
                    continue;
                }
                if ch == '@' && c.get(i + 1).is_some_and(|x| ident_start(*x)) {
                    let k = word_end(&c, i + 1);
                    s.push(Tok::Meta, &cat(&c[i..k]));
                    i = k;
                    continue;
                }
                if let Some(end) = number_at(&c, i) {
                    s.push(Tok::Num, &cat(&c[i..end]));
                    i = end;
                    continue;
                }
                if ident_start(ch) {
                    let k = word_end(&c, i);
                    let w = cat(&c[i..k]);
                    let tok = if name_next {
                        name_next = false;
                        Tok::Type
                    } else if PLOCEUS_KEYWORDS.contains(&w.as_str()) && c.get(k) != Some(&':') {
                        name_next = matches!(w.as_str(), "design" | "part");
                        Tok::Kw
                    } else if c.get(k) == Some(&'(') {
                        Tok::Fn
                    } else if i > 0 && c[i - 1] == '.' {
                        Tok::Attr
                    } else {
                        Tok::Plain
                    };
                    s.push(tok, &w);
                    i = k;
                    continue;
                }
                s.push(Tok::Plain, &ch.to_string());
                i += 1;
            }
            s.0
        })
        .collect()
}

// ---------------------------------------------------------------- JSON formatting


/// CSS transitions and keyframe animations for the Code, Browser and Hardware
/// tabs: exact cubic-bezier timing, retargeting from the current value, and
/// Chromium's reversing shortening when a transition is undone half way.
///
/// `PLOCEUS_ANIM_FREEZE=<seconds>` pins every running animation here at that many
/// seconds after its start (for checking frames mid-animation in screenshots).
pub(crate) mod motion {
    use egui::{Color32, Context, Id};

    /// A CSS `cubic-bezier(x1, y1, x2, y2)`.
    pub type Curve = (f64, f64, f64, f64);
    /// `--ease`
    pub const EASE: Curve = (0.22, 1.0, 0.36, 1.0);
    /// CSS `ease` (the default timing function).
    pub const CSS_EASE: Curve = (0.25, 0.1, 0.25, 1.0);
    /// CSS `ease-in-out`
    pub const EASE_IN_OUT: Curve = (0.42, 0.0, 0.58, 1.0);

    /// The eased output of `curve` at input progress `x` (0..1).
    pub fn bezier(c: Curve, x: f64) -> f64 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let (x1, y1, x2, y2) = c;
        let bx = |t: f64| 3.0 * (1.0 - t) * (1.0 - t) * t * x1 + 3.0 * (1.0 - t) * t * t * x2 + t * t * t;
        let by = |t: f64| 3.0 * (1.0 - t) * (1.0 - t) * t * y1 + 3.0 * (1.0 - t) * t * t * y2 + t * t * t;
        let dx = |t: f64| 3.0 * (1.0 - t) * (1.0 - t) * x1 + 6.0 * (1.0 - t) * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2);
        // Newton's method, then bisection if it didn't settle.
        let mut t = x;
        for _ in 0..8 {
            let e = bx(t) - x;
            if e.abs() < 1e-7 {
                return by(t);
            }
            let d = dx(t);
            if d.abs() < 1e-7 {
                break;
            }
            t = (t - e / d).clamp(0.0, 1.0);
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        t = x;
        for _ in 0..40 {
            if bx(t) < x {
                lo = t;
            } else {
                hi = t;
            }
            t = (lo + hi) / 2.0;
        }
        by(t)
    }

    pub fn freeze() -> Option<f64> {
        static F: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
        *F.get_or_init(|| std::env::var("PLOCEUS_ANIM_FREEZE").ok().and_then(|v| v.parse().ok()))
    }

    fn elapsed(ctx: &Context, start: f64) -> f64 {
        freeze().unwrap_or_else(|| ctx.input(|i| i.time) - start)
    }

    #[derive(Clone, Copy)]
    struct Tr {
        from: [f32; 4],
        to: [f32; 4],
        start: f64,
        dur: f64,
        delay: f64,
        curve: Curve,
        /// Reversing shortening factor (CSS Transitions §3.1).
        factor: f64,
    }

    impl Tr {
        /// Current value, output progress, and whether it is still running.
        fn eval(&self, ctx: &Context) -> ([f32; 4], f64, bool) {
            let el = elapsed(ctx, self.start) - self.delay;
            let x = if self.dur <= 0.0 { if el >= 0.0 { 1.0 } else { 0.0 } } else { (el / self.dur).clamp(0.0, 1.0) };
            let p = bezier(self.curve, x);
            let v = std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * p as f32);
            (v, p, x < 1.0)
        }
    }

    /// A CSS transition of up to four numbers towards `target`.
    pub fn transition(ctx: &Context, id: Id, target: [f32; 4], dur: f64, delay: f64, curve: Curve) -> [f32; 4] {
        let now = ctx.input(|i| i.time);
        let tr = ctx.data(|d| d.get_temp::<Tr>(id));
        let tr = match tr {
            // First sight: no transition, like a freshly rendered element.
            None => Tr { from: target, to: target, start: f64::NEG_INFINITY, dur, delay, curve, factor: 1.0 },
            Some(tr) if tr.to != target => {
                let (value, p, running) = tr.eval(ctx);
                let factor = if running && target == tr.from { (p * tr.factor + 1.0 - tr.factor).abs().clamp(0.0, 1.0) } else { 1.0 };
                Tr { from: value, to: target, start: now, dur: dur * factor, delay, curve, factor }
            }
            Some(tr) => tr,
        };
        ctx.data_mut(|d| d.insert_temp(id, tr));
        let (v, _, running) = tr.eval(ctx);
        if running && tr.start.is_finite() {
            ctx.request_repaint();
        }
        v
    }

    pub fn value(ctx: &Context, id: Id, target: f32, dur: f64, curve: Curve) -> f32 {
        transition(ctx, id, [target, 0.0, 0.0, 0.0], dur, 0.0, curve)[0]
    }

    /// A colour transition (interpolated premultiplied, as CSS does).
    pub fn color(ctx: &Context, id: Id, target: Color32, dur: f64, curve: Curve) -> Color32 {
        let c = target.to_array().map(|v| v as f32);
        let v = transition(ctx, id, c, dur, 0.0, curve).map(|v| v.round().clamp(0.0, 255.0) as u8);
        Color32::from_rgba_premultiplied(v[0], v[1], v[2], v[3])
    }

    use crate::icons::{self, Icon};
    use crate::widgets::{Pill, cr, galley, put, theme};
    use egui::{Align2, CursorIcon, Pos2, Rect, Response, Sense, Ui, Vec2, pos2};

    /// `.icon-btn` (app.css:203): background, color and transform over 0.18s
    /// --ease; `:active` scale(0.92); disabled opacity 0.35 (no transition).
    pub fn icon_btn(ui: &mut Ui, icon: impl Into<Icon>, icon_size: f32, enabled: bool, center: Pos2, salt: impl std::hash::Hash + std::fmt::Debug) -> Response {
        let t = theme(ui.ctx());
        let rect = Rect::from_center_size(center, Vec2::splat(34.0));
        let id = ui.scope_id().with(("iconbtn", salt));
        let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        let hot = enabled && resp.hovered();
        let ctx = ui.ctx().clone();
        let bg = color(&ctx, id.with("bg"), if hot { t.bg2 } else { Color32::TRANSPARENT }, 0.18, EASE);
        let fg = color(&ctx, id.with("fg"), if hot { t.text } else { t.text2 }, 0.18, EASE);
        let s = value(&ctx, id.with("scale"), if enabled && resp.is_pointer_button_down_on() { 0.92 } else { 1.0 }, 0.18, EASE);
        let mut p = ui.painter().clone();
        if !enabled {
            p.set_opacity(0.35);
        }
        p.rect_filled(Rect::from_center_size(center, Vec2::splat(34.0 * s)), cr(17.0 * s), bg);
        icons::paint(&p, icon.into(), center, icon_size * s, fg);
        if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
    }

    /// `.btn` (app.css:145), default kind: background (surface to bg-2 on hover)
    /// over 0.18s --ease, `:active` scale(0.97) over 0.18s --ease.
    pub fn btn(ui: &mut Ui, b: Pill, pos: Pos2, align: Align2) -> Response {
        let t = theme(ui.ctx());
        let w = b.width(ui);
        let rect = align.anchor_size(pos, egui::vec2(w, b.height));
        let id = ui.scope_id().with(("btn", b.label, rect.min.x as i32, rect.min.y as i32));
        let resp = ui.interact(rect, id, Sense::click());
        let ctx = ui.ctx().clone();
        let fill = color(&ctx, id.with("bg"), if resp.hovered() { t.bg2 } else { t.surface }, 0.18, EASE);
        let s = value(&ctx, id.with("scale"), if resp.is_pointer_button_down_on() { 0.97 } else { 1.0 }, 0.18, EASE);
        let r = Rect::from_center_size(rect.center(), rect.size() * s);
        let p = ui.painter();
        p.rect(r, cr(r.height() / 2.0), fill, egui::Stroke::new(s, t.line2), egui::StrokeKind::Inside);
        // Content scales with the box, around its centre.
        let c = rect.center();
        let at = |x: f32| c.x + (x - c.x) * s;
        let mut x = rect.left() + b.pad;
        if let Some(i) = b.icon {
            icons::paint(p, i, pos2(at(x + b.icon_size / 2.0), c.y), b.icon_size * s, t.text);
            x += b.icon_size + b.gap;
        }
        if !b.label.is_empty() {
            let mut f = b.font.clone();
            f.size *= s;
            put(p, pos2(at(x), c.y), Align2::LEFT_CENTER, galley(ui, b.label, f, t.text));
        }
        resp.on_hover_cursor(CursorIcon::PointingHand)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn bezier_matches_css() {
            // Reference values from Chromium's gfx::CubicBezier.
            assert!((bezier(CSS_EASE, 0.5) - 0.8024033877399112).abs() < 1e-5);
            assert!((bezier(EASE_IN_OUT, 0.5) - 0.5).abs() < 1e-6);
            assert!((bezier(EASE_IN_OUT, 0.25) - 0.1291).abs() < 1e-3);
            let mut last = 0.0;
            for i in 0..=1000 {
                let y = bezier(EASE, i as f64 / 1000.0);
                assert!(y >= last - 1e-9 && y <= 1.0 + 1e-9);
                last = y;
            }
        }
    }

    /// Seconds since `id` was first seen (for looping keyframes).
    pub fn since(ctx: &Context, id: Id) -> f64 {
        let now = ctx.input(|i| i.time);
        let start: f64 = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
        elapsed(ctx, start)
    }

    /// Restart a [`since`] clock: the next call counts from then.
    pub fn since_reset(ctx: &Context, id: Id) {
        ctx.data_mut(|d| d.remove::<f64>(id));
    }
}
