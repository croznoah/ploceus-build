//! The Code tab of a design opened from a `.panda` file: the source in an
//! editor (edits rebuild live off the UI thread; Ctrl+S saves to disk), and the
//! build beside it: errors and warnings (click one to jump to its line), the
//! checks, and the digest the CLI prints. An assembly's other files (the part
//! files it includes, the params it uses) open from a row of tabs above the
//! editor; they are edited here and saved to disk, which builds the design again.

use egui::{Align2, CursorIcon, Id, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use crate::app::App;
use crate::icons;
use crate::theme::{Theme, mono, sans};
use crate::widgets::{self, Pill, SegOpt, galley_elide, put, theme};

#[derive(Default)]
pub struct CodeState {
    /// Byte offset to move the editor's cursor to (a clicked diagnostic).
    jump: Option<usize>,
    /// The side panel: 0 problems, 1 checks, 2 digest.
    side: usize,
    /// The file in the editor: 0 the design's own, k the build's `files[k - 1]`.
    file: usize,
    /// That other file: where it is, the editor's text and the text on disk.
    other: Option<(std::path::PathBuf, String, String)>,
}

/// Height of the row of file tabs (shown when the design reads other files).
const FILES: f32 = 40.0;

const HEAD: f32 = 44.0;

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = theme(ui.ctx());
    let Some(id) = app.active else { return };
    let now = widgets::now(ui);
    let mut toast = None;
    let Some(doc) = app.docs.get_mut(&id) else { return };
    let st = &mut app.editor.code;
    let p = ui.painter().clone();
    p.rect_filled(rect, 0.0, t.bg);
    // The design's other files, from its last build; the one in the editor, read from disk.
    let files: Vec<(String, std::path::PathBuf)> = doc.latest.as_ref().map(|b| b.files.clone()).unwrap_or_default();
    if st.file > files.len() {
        st.file = 0;
    }
    if st.file > 0 {
        let path = &files[st.file - 1].1;
        if st.other.as_ref().is_none_or(|o| o.0 != *path) {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            st.other = Some((path.clone(), text.clone(), text));
        }
    } else {
        st.other = None;
    }
    let other_dirty = st.other.as_ref().is_some_and(|o| o.1 != o.2);

    // ------------------------------------------------ header: file, unsaved, save
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD));
    widgets::hline(&p, head.left(), head.right(), head.bottom() - 0.5, t.line);
    let cy = head.center().y;
    icons::paint(&p, icons::FILE_CODE, pos2(head.left() + 16.0 + 7.0, cy), 14.0, t.text2);
    let mut right = head.right() - 10.0;
    let save = Pill::new("Save").icon(icons::DOWNLOAD);
    let save = if doc.dirty() || other_dirty { save.primary() } else { save };
    let w = save.width(ui);
    let r = Rect::from_min_size(pos2(right - w, cy - 15.0), vec2(w, 30.0));
    let saving = save.show_in(ui, r).on_hover_text("Save to disk (Ctrl+S)").clicked() || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
    right = r.left() - 6.0;
    if let Some(o) = &mut st.other {
        if other_dirty {
            let revert = Pill::new("Revert").icon(icons::UNDO2);
            let w = revert.width(ui);
            let r = Rect::from_min_size(pos2(right - w, cy - 15.0), vec2(w, 30.0));
            if revert.show_in(ui, r).on_hover_text("Drop the edits and take the file on disk").clicked() {
                o.1 = o.2.clone();
            }
            right = r.left() - 6.0;
        }
        // Saved to disk, the design builds again (the app watches the files it reads).
        if saving {
            let name = o.0.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            toast = Some(match std::fs::write(&o.0, &o.1) {
                Ok(()) => {
                    o.2 = o.1.clone();
                    doc.touch();
                    format!("Saved {name}.")
                }
                Err(e) => format!("Couldn't save {name}: {e}"),
            });
        }
    } else {
        if doc.dirty() || doc.conflict {
            let revert = Pill::new("Revert").icon(icons::UNDO2);
            let w = revert.width(ui);
            let r = Rect::from_min_size(pos2(right - w, cy - 15.0), vec2(w, 30.0));
            if revert.show_in(ui, r).on_hover_text("Drop the edits and take the file on disk").clicked() {
                doc.revert(now);
            }
            right = r.left() - 6.0;
        }
        if saving {
            toast = Some(match doc.save() {
                Ok(()) => format!("Saved {}.", doc.file_name()),
                Err(e) => format!("Couldn't save {}: {e}", doc.file_name()),
            });
        }
    }
    let mut x = head.left() + 16.0 + 14.0 + 8.0;
    let shown_path = st.other.as_ref().map_or_else(|| doc.path.display().to_string(), |o| o.0.display().to_string());
    let g = galley_elide(ui, &shown_path, mono(12.0, 500), t.text2, (right - x - 90.0).max(40.0));
    let gw = g.size().x;
    put(&p, pos2(x, cy), Align2::LEFT_CENTER, g);
    x += gw + 10.0;
    if st.other.is_none() && doc.dirty() {
        p.circle_filled(pos2(x + 3.0, cy), 3.5, t.warn);
        widgets::text(ui, &p, pos2(x + 12.0, cy), Align2::LEFT_CENTER, "unsaved · live preview", sans(12.0, 500), t.muted);
    } else if other_dirty {
        p.circle_filled(pos2(x + 3.0, cy), 3.5, t.warn);
        widgets::text(ui, &p, pos2(x + 12.0, cy), Align2::LEFT_CENTER, "unsaved · save to build", sans(12.0, 500), t.muted);
    }

    // ------------------------------------------------ the design's files
    let head = if files.is_empty() {
        head
    } else {
        let row = Rect::from_min_size(pos2(rect.left(), head.bottom()), vec2(rect.width(), FILES));
        widgets::hline(&p, row.left(), row.right(), row.bottom() - 0.5, t.line);
        let names: Vec<String> = std::iter::once(doc.file_name()).chain(files.iter().map(|f| f.0.clone())).collect();
        let opts: Vec<SegOpt> = names.iter().map(|n| SegOpt::label(n)).collect();
        let mut pick = st.file;
        widgets::segmented(ui, pos2(row.left() + 16.0, row.center().y), Align2::LEFT_CENTER, "code-files", &opts, &mut pick, true);
        if pick != st.file {
            st.file = pick;
            st.other = None;
            if pick > 0 {
                let path = files[pick - 1].1.clone();
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                st.other = Some((path, text.clone(), text));
            }
        }
        Rect::from_min_max(head.min, pos2(head.right(), row.bottom()))
    };

    // ------------------------------------------------ editor
    let side_w = 380f32.min(rect.width() * 0.42);
    let body = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
    let editor = Rect::from_min_max(body.min, pos2(body.right() - side_w, body.bottom()));
    let side = Rect::from_min_max(pos2(editor.right(), body.top()), body.max);
    p.rect_filled(side, 0.0, t.bg1);
    p.vline(side.left() + 0.5, side.y_range(), Stroke::new(1.0, t.line));

    let font = mono(12.5, 400);
    let row_h = ui.fonts_mut(|f| f.row_height(&font));
    let edit_id = Id::NULL.with(("code-edit", id));
    let mut scroll_to = None;
    let edit_id = edit_id.with(st.file);
    let shown = match &mut st.other {
        Some(o) => &mut o.1,
        None => &mut doc.text,
    };
    if let Some(at) = st.jump.take() {
        let at = at.min(shown.len());
        let at = (0..=at).rev().find(|i| shown.is_char_boundary(*i)).unwrap_or(0);
        let ch = shown[..at].chars().count();
        let line = shown[..at].matches('\n').count();
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), edit_id).unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(ch))));
        state.store(ui.ctx(), edit_id);
        ui.ctx().memory_mut(|m| m.request_focus(edit_id));
        scroll_to = Some((line as f32 * row_h - editor.height() * 0.35).max(0.0));
    }
    let mut eui = widgets::child(ui, editor.shrink2(vec2(0.0, 1.0)), ("code-editor", id));
    let mut area = egui::ScrollArea::both().id_salt(("code-scroll", id)).auto_shrink([false, false]);
    if let Some(y) = scroll_to {
        area = area.vertical_scroll_offset(y);
    }
    let mut changed = false;
    area.show(&mut eui, |ui| {
        ui.add_space(10.0);
        ui.horizontal_top(|ui| {
            let n = shown.split('\n').count();
            let digits = n.to_string().len().max(3);
            let nums: String = (1..=n).map(|i| format!("{i:>digits$}")).collect::<Vec<_>>().join("\n");
            ui.add_space(12.0);
            ui.add(egui::Label::new(RichText::new(nums).font(font.clone()).color(t.muted)).selectable(false).wrap_mode(egui::TextWrapMode::Extend));
            ui.add_space(14.0);
            let tt = t;
            let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, _wrap: f32| ui.fonts_mut(|f| f.layout_job(crate::files::panda_job(buf.as_str(), &mono(12.5, 400), &tt)));
            let out = ui.add(
                egui::TextEdit::multiline(shown)
                    .id(edit_id)
                    .font(font.clone())
                    .code_editor()
                    .frame(egui::Frame::NONE)
                    .margin(vec2(0.0, 0.0))
                    .desired_width(f32::INFINITY)
                    .desired_rows(n.max(30))
                    .lock_focus(true)
                    .layouter(&mut layouter),
            );
            changed = out.changed();
        });
        ui.add_space(24.0);
    });
    if changed && st.file == 0 {
        doc.edited(now);
    }

    // ------------------------------------------------ side: problems, checks, digest
    let latest = doc.latest.clone();
    let building = doc.building().is_some();
    let mut sui = widgets::child(ui, side.shrink2(vec2(16.0, 12.0)), ("code-side", id));
    let sp = sui.painter().clone();
    let top = sui.max_rect().top();
    let (ic, ic_c, status) = match &latest {
        _ if building => (icons::LOADER_CIRCLE, t.muted, "Building…".to_string()),
        None => (icons::LOADER_CIRCLE, t.muted, "Building…".to_string()),
        Some(b) if b.errors > 0 => (icons::CIRCLE_X, t.bad, counts(b)),
        Some(b) if b.warnings > 0 => (icons::TRIANGLE_ALERT, t.warn, counts(b)),
        Some(b) => (icons::CIRCLE_CHECK, t.ok, format!("Built in {:.0} ms · {} part{}", b.total_ms, b.parts.len(), if b.parts.len() == 1 { "" } else { "s" })),
    };
    if building {
        icons::paint_rotated(&sp, ic, pos2(sui.max_rect().left() + 7.0, top + 12.0), 14.0, ic_c, (now as f32 * 5.0) % std::f32::consts::TAU);
        ui.ctx().request_repaint();
    } else {
        icons::paint(&sp, ic, pos2(sui.max_rect().left() + 7.0, top + 12.0), 14.0, ic_c);
    }
    widgets::text(&sui, &sp, pos2(sui.max_rect().left() + 22.0, top + 12.0), Align2::LEFT_CENTER, &status, sans(13.0, 650), t.text);
    let n_problems = latest.as_ref().map(|b| b.diags.len()).unwrap_or(0);
    let n_checks = latest.as_ref().map(|b| b.checks.len()).unwrap_or(0);
    let _ = (n_problems, n_checks);
    let opts = [SegOpt::label("Problems"), SegOpt::label("Checks"), SegOpt::label("Digest")];
    let seg_at = pos2(sui.max_rect().left(), top + 30.0);
    widgets::segmented(&mut sui, seg_at, Align2::LEFT_TOP, "code-side-tabs", &opts, &mut st.side, true);
    let list = Rect::from_min_max(pos2(sui.max_rect().left(), top + 30.0 + 26.0 + 12.0), sui.max_rect().max);
    let mut lui = widgets::child(&mut sui, list, ("code-side-list", id, st.side));
    lui.spacing_mut().item_spacing = vec2(6.0, 8.0);
    let Some(b) = latest else {
        if let Some(msg) = toast {
            app.notify(msg);
        }
        return;
    };
    egui::ScrollArea::vertical().id_salt(("code-side-scroll", id, st.side)).auto_shrink([false, false]).show(&mut lui, |ui| {
        ui.set_width(list.width());
        match st.side {
            0 => {
                if b.diags.is_empty() {
                    ui.label(RichText::new("No errors or warnings.").font(sans(12.5, 500)).color(t.muted));
                }
                for (i, d) in b.diags.iter().enumerate() {
                    let at = d.file.map(|k| b.files[k].0.as_str());
                    if diag_row(ui, &t, d, i, at) {
                        // In another file: open it there.
                        let k = d.file.map_or(0, |k| k + 1);
                        if k != st.file {
                            st.file = k;
                            st.other = d.file.map(|k| {
                                let text = std::fs::read_to_string(&b.files[k].1).unwrap_or_default();
                                (b.files[k].1.clone(), text.clone(), text)
                            });
                        }
                        st.jump = Some(d.start);
                    }
                }
                if !b.notes.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Notes").font(sans(12.5, 650)).color(t.text));
                    for n in &b.notes {
                        ui.label(RichText::new(n).font(sans(12.0, 400)).color(t.text2));
                    }
                }
            }
            1 => {
                if b.checks.is_empty() {
                    ui.label(RichText::new("This design has no checks.").font(sans(12.5, 500)).color(t.muted));
                }
                for c in &b.checks {
                    let (ic, col) = match c.pass {
                        Some(true) => (icons::CIRCLE_CHECK, t.ok),
                        Some(false) => (icons::CIRCLE_X, t.bad),
                        None => (icons::CIRCLE_HELP, t.muted),
                    };
                    ui.horizontal_top(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                        icons::paint(ui.painter(), ic, r.center(), 14.0, col);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&c.text).font(mono(12.0, 600)).color(t.text));
                            if !c.detail.is_empty() {
                                ui.label(RichText::new(&c.detail).font(sans(12.0, 400)).color(t.muted));
                            }
                        });
                    });
                }
            }
            _ => {
                egui::ScrollArea::horizontal().id_salt(("code-digest", id)).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(&b.digest).font(mono(11.0, 400)).color(t.text2)).wrap_mode(egui::TextWrapMode::Extend));
                });
            }
        }
    });
    if let Some(msg) = toast {
        app.notify(msg);
    }
}

fn counts(b: &crate::real::Build) -> String {
    let mut s = vec![];
    if b.errors > 0 {
        s.push(format!("{} error{}", b.errors, if b.errors == 1 { "" } else { "s" }));
    }
    if b.warnings > 0 {
        s.push(format!("{} warning{}", b.warnings, if b.warnings == 1 { "" } else { "s" }));
    }
    s.join(" · ")
}

/// One diagnostic: code, path, message, where, and the fix. Returns whether it
/// was clicked (to jump to it).
fn diag_row(ui: &mut Ui, t: &Theme, d: &crate::real::Diag, i: usize, file: Option<&str>) -> bool {
    let (ic, col) = if d.error { (icons::CIRCLE_X, t.bad) } else { (icons::TRIANGLE_ALERT, t.warn) };
    let frame = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 6)).corner_radius(widgets::cr(10.0));
    let id = Id::NULL.with(("code-diag", i));
    let hovered = ui.ctx().data(|m| m.get_temp::<bool>(id)).unwrap_or(false);
    let frame = if hovered { frame.fill(t.accent_bg) } else { frame };
    let out = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
            icons::paint(ui.painter(), ic, r.center(), 14.0, col);
            ui.vertical(|ui| {
                let head = format!("{}[{}]{}", if d.error { "error" } else { "warning" }, d.code, d.path.as_ref().map(|p| format!(" {p}")).unwrap_or_default());
                ui.label(RichText::new(head).font(mono(11.5, 650)).color(col));
                ui.label(RichText::new(&d.message).font(sans(12.5, 500)).color(t.text));
                let at = match file {
                    Some(f) => format!("{f}, line {}, column {}", d.line, d.col),
                    None => format!("line {}, column {}", d.line, d.col),
                };
                ui.label(RichText::new(at).font(mono(11.0, 400)).color(t.muted));
                if let Some(f) = &d.fix {
                    ui.label(RichText::new(format!("fix: {f}")).font(sans(12.0, 400)).color(t.text2));
                }
            });
        });
    });
    let resp = ui.interact(out.response.rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Go to this line");
    ui.ctx().data_mut(|m| m.insert_temp(id, resp.hovered()));
    resp.clicked()
}
