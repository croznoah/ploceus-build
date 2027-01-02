//! A card in a chat: a short list to read at a glance, as the parts are listed beside the model.
//! The import window puts what it found in the files on these, and they stay in the design's chat,
//! with the parts' pictures: the parts change, and their names with them.

use egui::{Align2, CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::american::american;
use super::attachments::Thumbnail;
use crate::icons;
use crate::theme::{alpha, sans};
use crate::widgets::{self, cr, galley, galley_elide, galley_lh, lerp_color, put};

const HEAD: f32 = 36.0;
const ROW: f32 = 42.0;
const MORE: f32 = 36.0;
const ROUND: f32 = super::around::ROUND;
/// Rows before "Show all".
const SHOWN: usize = 4;

#[derive(Clone, Default, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Row {
    pub name: String,
    /// Under the name.
    #[serde(default)]
    pub under: String,
    /// At the right.
    #[serde(default)]
    pub value: String,
    /// How many are the same.
    #[serde(default)]
    pub n: usize,
    /// Something to put right: what is under it is said in full.
    #[serde(default)]
    pub warn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pic: Option<Pic>,
}

/// A part's picture, kept with the chat.
#[derive(Clone)]
pub(crate) struct Pic(std::sync::Arc<Thumbnail>);

/// How big one is made, in points, and its pixels to a point.
const PIC: (f32, f32) = (34.0, 2.0);

impl Pic {
    pub(crate) fn of(renderer: &mut crate::viewer::Renderer, rs: &egui_wgpu::RenderState, kind: crate::data::ModelKind, color: egui::Color32, part: &str) -> Option<Pic> {
        let (target, _) = renderer.thumbnail_of(rs, kind, color, PIC.0, PIC.1, &[part]);
        let img = target.snapshot(rs);
        if let Some(tex) = target.tex {
            rs.renderer.write().free_texture(&tex);
        }
        // (Its edges are premultiplied, which a PNG is not.)
        img.map(|mut img| {
            for px in img.pixels_mut() {
                *px = image::Rgba(egui::Color32::from_rgba_premultiplied(px[0], px[1], px[2], px[3]).to_srgba_unmultiplied());
            }
            Pic::new(img)
        })
    }

    fn new(img: image::RgbaImage) -> Pic {
        Pic(std::sync::Arc::new(Thumbnail::new(img)))
    }

    fn paint(&self, p: &egui::Painter, row: Rect) {
        let [w, h] = self.0.size.map(|n| n as f32 / PIC.1 - 2.0 * crate::viewer::THUMB_PAD);
        self.0.paint(p, crate::viewer::thumb_rect(vec2(w.max(1.0), h.max(1.0)), picture(row)), 0);
    }
}

impl std::fmt::Debug for Pic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pic({:?})", self.0.size)
    }
}

impl serde::Serialize for Pic {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Pic {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Pic, D::Error> {
        Thumbnail::deserialize(d).map(|t| Pic(t.into()))
    }
}

/// The part a row is about, in the design as it is now: by what its file called it, which Import
/// wrote after `//` on its line, or by its name (`plate` is `plate_1` and its like).
fn part_of(row: &str, src: &str) -> Option<String> {
    let plain = |s: &str| s.replace(['_', '-'], " ").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let row = plain(row);
    let parts: Vec<(&str, String)> = src
        .lines()
        .filter_map(|l| {
            let name = l.strip_prefix("part ")?.split_whitespace().next()?;
            Some((name, plain(l.rsplit_once("//").map_or("", |c| c.1))))
        })
        .collect();
    let one_of = |s: &str| s.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end() == row;
    let by = |f: &dyn Fn(&str, &str) -> bool| parts.iter().find(|(n, said)| f(&plain(n), said)).map(|p| p.0.to_string());
    by(&|_, said| said == row).or_else(|| by(&|n, _| n == row)).or_else(|| by(&|n, said| one_of(n) || one_of(said)))
}

/// Give the cards of the open chat their pictures, in a chat saved before they were kept.
pub(super) fn restore(app: &mut crate::app::App) {
    let Some((design, kind, color)) = app.current().map(|p| (p.id, p.model, p.theme)) else { return };
    let chat = &mut app.editor.chat;
    let Some(d) = chat.designs.get_mut(&design) else { return };
    let Some(thread) = d.current.filter(|t| !chat.pictured.contains(&(design, *t))) else { return };
    let Some(th) = d.threads.iter_mut().find(|t| t.id == thread) else { return };
    let mut bare: Vec<&mut Row> = th.items.iter_mut().filter_map(|i| if let super::Item::Found { card, .. } = i { Some(&mut card.rows) } else { None }).flatten().filter(|r| r.pic.is_none() && !r.warn).collect();
    if !bare.is_empty() {
        // (Once its parts are there.)
        let Some(b) = crate::real::get(kind).filter(|b| !b.partial && !b.parts.is_empty()) else { return };
        let (Some(g), Some(rs), Some(doc)) = (app.renderer.as_mut(), app.rs.as_ref(), app.docs.get(&design)) else { return };
        for row in &mut bare {
            row.pic = part_of(&row.name, &doc.text).filter(|p| b.part(p).is_some()).and_then(|p| Pic::of(g, rs, kind, color, &p));
        }
        if bare.iter().any(|r| r.pic.is_some()) {
            chat.dirty.insert(design);
        }
    }
    chat.pictured.insert((design, thread));
}

#[derive(Clone, Default, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Card {
    pub title: String,
    /// Pieces in all, where that is worth saying.
    #[serde(default)]
    pub count: usize,
    pub rows: Vec<Row>,
}

/// Where its pieces are, and what the pointer did.
pub(crate) struct Laid {
    pub height: f32,
    pub head: Rect,
    /// Where the rows show, as it opens and closes.
    pub clip: Rect,
    /// The rows in sight, with their number.
    pub rows: Vec<(usize, Rect)>,
    pub over: Option<usize>,
    pub toggled: bool,
}

/// The room for a row's picture.
pub(crate) fn picture(row: Rect) -> Rect {
    Rect::from_min_size(pos2(row.left() + 6.0, row.center().y - 15.0), vec2(34.0, 30.0))
}

/// Draw it at `at`. `open`: all its rows are shown. `live`: its rows light up under the pointer, and
/// the caller draws their pictures. `switch`: its head has room for one.
pub(crate) fn card(ui: &mut Ui, at: Pos2, w: f32, card: &Card, id: Id, open: bool, live: bool, switch: bool) -> Laid {
    let head_h = if switch { 50.0 } else { HEAD };
    let t = widgets::theme(ui.ctx());
    let warned = card.rows.iter().any(|r| r.warn);
    let inset = if live || warned || card.rows.iter().any(|r| r.pic.is_some()) { 52.0 } else { 6.0 };
    let long = card.rows.len() > SHOWN + 1;
    let count = |open: bool| if open || !long { card.rows.len() } else { SHOWN };
    let unders: Vec<_> = card.rows.iter().map(|r| r.warn.then(|| galley_lh(ui, &american(&r.under), sans(12.0, 480), t.text2, w - 16.0 - inset - 10.0, 16.0, 5))).collect();
    let tall = |i: usize| unders[i].as_ref().map_or(ROW, |g| 28.0 + g.size().y + 10.0);
    let full = head_h + (0..count(open)).map(tall).sum::<f32>() + if long { MORE } else { 0.0 } + 6.0;
    let height = widgets::tween(ui.ctx(), id.with("tall"), full, 0.26, widgets::ease);
    let r = Rect::from_min_size(at, vec2(w, height));
    let p = ui.painter().clone();
    p.rect(r, cr(ROUND), t.surface, Stroke::new(1.0, t.line), StrokeKind::Inside);
    let (left, right) = (r.left() + 8.0, r.right() - 8.0);
    let head = Rect::from_min_max(pos2(left, r.top()), pos2(right, r.top() + head_h));
    let y = head.center().y + 1.0;
    let g = put(&p, pos2(left + 6.0, y), Align2::LEFT_CENTER, galley(ui, american(&card.title), sans(12.0, 620), t.text2));
    if card.count > 1 {
        put(&p, pos2(g.right() + 6.0, y), Align2::LEFT_CENTER, galley(ui, card.count.to_string(), sans(12.0, 500), t.muted));
    }
    let foot = r.bottom() - if long { MORE + 6.0 } else { 0.0 };
    let clip = Rect::from_min_max(r.min, pos2(r.right(), foot)).intersect(ui.clip_rect());
    let mut out = Laid { height, head, clip, rows: vec![], over: None, toggled: false };
    let p = p.with_clip_rect(clip);
    let mut top = r.top() + head_h;
    for (i, row) in card.rows.iter().enumerate() {
        let rr = Rect::from_min_max(pos2(left, top), pos2(right, top + tall(i)));
        top = rr.bottom();
        if rr.top() >= foot {
            break;
        }
        if !rr.intersects(clip) {
            continue;
        }
        let over = live && ui.rect_contains_pointer(rr.intersect(clip));
        let hv = widgets::anim_with(ui, id.with(("row", i)), over, 0.15, widgets::css_ease);
        p.rect_filled(rr.shrink2(vec2(0.0, 1.0)), cr(11.0), alpha(t.accent_bg, hv));
        if over {
            out.over = Some(i);
        }
        out.rows.push((i, rr));
        if let Some(pic) = &row.pic {
            pic.paint(&p, rr);
        }
        let x = rr.left() + inset;
        let mut end = rr.right() - 10.0;
        if !row.value.is_empty() {
            end = put(&p, pos2(end, rr.top() + ROW / 2.0), Align2::RIGHT_CENTER, galley_elide(ui, &american(&row.value), sans(13.0, 600), t.text, (end - x) * 0.6)).left() - 8.0;
        }
        if row.n > 1 {
            end = put(&p, pos2(end, rr.top() + ROW / 2.0), Align2::RIGHT_CENTER, galley(ui, format!("×{}", row.n), sans(12.5, 520), t.muted)).left() - 8.0;
        }
        let name = galley_elide(ui, &row.name, sans(13.5, 560), t.text, end - x);
        if let Some(g) = &unders[i] {
            icons::paint(&p, icons::TRIANGLE_ALERT, pos2(rr.left() + 23.0, rr.top() + 19.0), 17.0, t.warn);
            put(&p, pos2(x, rr.top() + 19.0), Align2::LEFT_CENTER, name);
            put(&p, pos2(x, rr.top() + 30.0), Align2::LEFT_TOP, g.clone());
            continue;
        }
        let up = if row.under.is_empty() { 0.0 } else { 8.0 };
        put(&p, pos2(x, rr.center().y - up), Align2::LEFT_CENTER, name);
        if up > 0.0 {
            put(&p, pos2(x, rr.center().y + 9.0), Align2::LEFT_CENTER, galley_elide(ui, &american(&row.under), sans(12.0, 480), t.muted, end - x));
        }
    }
    if long {
        let line = Rect::from_min_max(pos2(left, r.bottom() - MORE - 2.0), pos2(right, r.bottom() - 6.0));
        let resp = ui.interact(line, id.with("more"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let hv = widgets::hover_css(ui, &resp);
        let p = ui.painter();
        p.rect_filled(line, cr(10.0), alpha(t.bg2, hv));
        let ink = lerp_color(t.text2, t.text, hv);
        let word = if open { "Show less".to_string() } else { format!("Show all {}", card.count.max(card.rows.len())) };
        let g = put(p, pos2(line.left() + 6.0, line.center().y), Align2::LEFT_CENTER, galley(ui, &word, sans(12.5, 560), ink));
        let turn = widgets::anim(ui, id.with("turn"), open, 0.24);
        icons::paint_rotated(p, icons::CHEVRON_DOWN, pos2(g.right() + 11.0, line.center().y), 14.0, ink, turn * std::f32::consts::PI);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &word));
        out.toggled = resp.clicked();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_finds_its_part_after_it_is_renamed() {
        let src = "part swing_lever material PLA {  // Harley part 2\n}\npart tube_clamp {  // Harley part 1\n}\npart l_bracket_1 {\n}\npart l_bracket_2 {\n}\npart post color \"#4a6fa1\" {\n}";
        for (row, part) in [("Harley part 2", "swing_lever"), ("Harley part 1", "tube_clamp"), ("l-bracket", "l_bracket_1"), ("Post", "post")] {
            assert_eq!(part_of(row, src).as_deref(), Some(part), "{row}");
        }
        assert_eq!(part_of("Harley part 4", src), None);
    }

    /// The picture is saved with the card, and cards from before have none.
    #[test]
    fn a_card_keeps_its_pictures() {
        let img = image::RgbaImage::from_pixel(108, 80, image::Rgba([10, 20, 30, 255]));
        let card = Card { title: "No material".into(), count: 1, rows: vec![Row { name: "Arm".into(), pic: Some(Pic::new(img)), ..Default::default() }] };
        let again: Card = serde_json::from_value(serde_json::to_value(&card).unwrap()).unwrap();
        assert_eq!(again.rows[0].pic.as_ref().unwrap().0.size, [108, 80]);
        let old: Card = serde_json::from_str(r#"{"title": "No material", "rows": [{"name": "Arm"}]}"#).unwrap();
        assert!(old.rows[0].pic.is_none());
    }
}
