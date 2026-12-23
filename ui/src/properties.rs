//! Properties (a window of pages like Settings, `pages.rs`), opened from File. General: the design's
//! name, how the view draws it, and its source and last build. Printer: the canvas and how each
//! part prints (`properties/printer.rs`). Part colours come from the design itself
//! (`color "#…"` on a part).

mod printer;

use egui::{Context, Id, Rect, Stroke, StrokeKind, Ui, vec2};

pub use printer::sync_printer;

use crate::app::App;
use crate::data;
use crate::icons::{self, icon};
use crate::pages::{self, Control, Page, Row};
use crate::theme::{Theme, sans};
use crate::widgets::{self, cr};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    General,
    Printer,
}

const TABS: [pages::Tab<Tab>; 2] = [(Tab::General, "General", icons::SLIDERS_HORIZONTAL), (Tab::Printer, "Printer", icons::PRINTER_3D)];

pub type Window = pages::Window<Tab>;

#[derive(Default)]
pub struct PropertiesState {
    title: String,
    printer: printer::Draft,
}

/// The window at a page, by its name in lower case (General for any other), for screenshots.
/// `printer-bottom` is scrolled to its foot.
pub fn named(name: &str) -> Window {
    let (page, foot) = name.strip_suffix("bottom").map_or((name, false), |n| (n.trim_end_matches('-'), true));
    let mut w = Window::named(&TABS, page);
    w.foot = foot;
    w
}

pub fn open(app: &mut App) {
    app.props_window = Some(Window::at(Tab::General));
}

/// Open the Printer page with `part` picked.
pub fn open_printer(app: &mut App, part: &str) {
    app.editor.properties.printer.part = part.into();
    app.props_window = Some(Window::at(Tab::Printer));
}

pub fn window(app: &mut App, ctx: &Context) {
    let Some(project) = app.current().cloned() else {
        app.props_window = None;
        return;
    };
    let Some(mut st) = app.props_window.take() else { return };
    let open = pages::show(ctx, &mut st, "Properties", &TABS, |ui, tab, page| match tab {
        Tab::General => general(app, ui, page, &project),
        Tab::Printer => printer::page(app, ui, page, &project),
    });
    if open {
        app.props_window = Some(st);
    }
}

// ------------------------------------------------------------------ General

fn general(app: &mut App, ui: &mut Ui, page: &mut Page, project: &data::Project) {
    let t = page.t;
    // The draft follows the saved name while nothing is being typed.
    let mut title = std::mem::take(&mut app.editor.properties.title);
    if ui.ctx().memory(|m| m.focused()) != Some(title_id(project)) {
        title = project.title.clone();
    }
    page.section(ui, "Design");
    let mut named = None;
    page.rows(ui, vec![Row {
        title: "Name",
        note: "",
        control: Control::Other(vec2(320.0, 36.0), Box::new(|ui, r| named = title_field(ui, &t, project, &mut title, r))),
    }]);
    app.editor.properties.title = title;
    if let Some(name) = named {
        if let Some(pr) = app.projects.iter_mut().find(|p| p.id == project.id) {
            pr.title = name.clone();
        }
        // Into the file's `design` line, so the title is the file's.
        let now = widgets::now(ui);
        if let Some(doc) = app.docs.get_mut(&project.id) {
            let _ = doc.set_description(&name, now);
        }
    }

    page.section(ui, "View");
    page.rows(ui, vec![Row { title: "Show edges", note: "Outline the edges between faces in the 3D view.", control: Control::Switch(&mut app.editor.edges, None) }]);

    page.section(ui, "Source");
    let Some(doc) = app.docs.get(&project.id) else {
        let path = project.file.as_ref().map(|f| f.display().to_string());
        page.rows(ui, vec![Row { title: "File", note: path.as_deref().unwrap_or("None yet. The design gets its design.weave when Ploceus first builds it."), control: Control::Fact("") }]);
        return;
    };
    let latest = doc.latest.clone().filter(|_| doc.building().is_none());
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    let (mark, color, word, note) = match &latest {
        None => (icons::LOADER_CIRCLE, t.muted, "Building…".to_string(), String::new()),
        Some(b) => {
            let note = format!("Build {} · {:.0} ms · {}", doc.builds_done, b.total_ms, count(b.parts.len(), "part"));
            let (mark, color, word) = match (b.errors, b.warnings) {
                (0, 0) => (icons::CIRCLE_CHECK, t.ok, "No problems".to_string()),
                (0, w) => (icons::TRIANGLE_ALERT, t.warn, count(w, "warning")),
                (e, 0) => (icons::CIRCLE_X, t.bad, count(e, "error")),
                (e, w) => (icons::CIRCLE_X, t.bad, format!("{}, {}", count(e, "error"), count(w, "warning"))),
            };
            (mark, color, word, note)
        }
    };
    let words = widgets::galley(ui, word, sans(13.0, 560), t.text);
    let size = vec2(words.size().x + 22.0, 20.0);
    let mut code = false;
    page.rows(ui, vec![
        Row { title: &doc.file_name(), note: &crate::home::short_path(&doc.path), control: Control::Button("Open code", &mut code) },
        Row {
            title: "Last build",
            note: &note,
            control: Control::Other(size, Box::new(move |ui, r| {
                icons::paint(ui.painter(), icon(mark), r.left_center() + vec2(7.0, 0.0), 14.0, color);
                widgets::put(ui.painter(), r.left_center() + vec2(22.0, 0.0), egui::Align2::LEFT_CENTER, words);
            })),
        },
    ]);
    if let Some(b) = &latest {
        let shown = 4;
        for (i, d) in b.diags.iter().take(shown).enumerate() {
            let file = d.file.map(|k| format!("{}:", b.files[k].0)).unwrap_or_default();
            page.y -= if i > 0 { 8.0 } else { 0.0 };
            let (mark, color) = if d.error { (icons::CIRCLE_X, t.bad) } else { (icons::TRIANGLE_ALERT, t.warn) };
            page.caption(ui, Some(icon(mark)), color, &format!("{file}{}:{} {}", d.line, d.col, d.message));
        }
        if b.diags.len() > shown {
            page.y -= 8.0;
            page.caption(ui, None, t.muted, &format!("and {} more", b.diags.len() - shown));
        }
    }
    if code {
        app.editor.tab = "code";
        page.close = true;
    }
}

fn title_id(project: &data::Project) -> Id {
    Id::NULL.with(("props-title", project.id))
}

/// `designTitle()`: collapse whitespace and keep it to a sane length.
fn clean_title(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.chars().take(120).collect()
}

/// The design's name. Returns the new one once it is entered.
fn title_field(ui: &mut Ui, t: &Theme, project: &data::Project, draft: &mut String, rect: Rect) -> Option<String> {
    let id = title_id(project);
    let p = ui.painter().clone();
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    // `.title:focus` has no transition: the ring and fill switch at once.
    if focused {
        p.rect_filled(rect.expand(4.0), cr(14.0), t.accent_bg);
    }
    let (fill, border) = if focused { (t.surface, t.muted) } else { (t.surface, t.line2) };
    p.rect(rect, cr(10.0), fill, Stroke::new(1.0, border), StrokeKind::Inside);
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let edit = egui::TextEdit::singleline(draft)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(sans(14.0, 480))
        .text_color(t.text)
        .align(egui::Align2::LEFT_CENTER)
        .margin(egui::Margin::ZERO)
        .desired_width(inner.width());
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(id));
    c.set_clip_rect(inner.intersect(ui.clip_rect()));
    let resp = c.put(inner, edit);
    if !resp.lost_focus() {
        return None;
    }
    let next = clean_title(draft);
    if next.is_empty() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        *draft = project.title.clone();
        return None;
    }
    *draft = next.clone();
    (next != project.title).then_some(next)
}
