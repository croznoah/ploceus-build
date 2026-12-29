//! A color picked from anywhere on the screen. The desktop has a dropper of its own, which its
//! portal brings up; where there is none it is picked from Ploceus's own window, under a glass.

use std::sync::{Arc, mpsc};

use egui::{Color32, ColorImage, CursorIcon, Id, Key, Order, Pos2, Rect, Sense, Stroke, Ui, ViewportCommand, vec2};

use crate::theme::alpha;

enum Got {
    /// The one that was picked, or none.
    Picked(Option<Color32>),
    /// The window as it is, to pick from.
    Shot(Arc<ColorImage>),
}

pub(super) struct Dropper {
    rx: mpsc::Receiver<Got>,
    shot: Option<Arc<ColorImage>>,
}

/// Across the glass: how many of the screen's own points, and how large each is.
const SEEN: i32 = 11;
const LARGE: f32 = 9.0;

impl Dropper {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let c = ctx.clone();
        let work = move || {
            #[cfg(target_os = "linux")]
            if let Ok(picked) = portal::pick() {
                let _ = tx.send(Got::Picked(picked));
                c.request_repaint();
                return;
            }
            let again = c.clone();
            c.send_viewport_cmd(ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let _ = tx.send(Got::Shot(img));
                again.request_repaint();
            })));
            c.request_repaint();
        };
        let _ = std::thread::Builder::new().name("ploceus-dropper".into()).spawn(work);
        Self { rx, shot: None }
    }

    /// What was picked, once that is known: none if it was given up.
    pub fn show(&mut self, ui: &mut Ui) -> Option<Option<Color32>> {
        match self.rx.try_recv() {
            Ok(Got::Picked(c)) => return Some(c),
            Ok(Got::Shot(img)) => self.shot = Some(img),
            Err(mpsc::TryRecvError::Disconnected) if self.shot.is_none() => return Some(None),
            Err(_) => {}
        }
        let ctx = ui.ctx().clone();
        let Some(img) = &self.shot else {
            // (The desktop has it. Clicked in here, it was given up there.)
            return ctx.input(|i| i.pointer.any_pressed()).then_some(None);
        };
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            return Some(None);
        }
        let all = ctx.content_rect();
        let id = Id::NULL.with("hand-dropper");
        let area = egui::Area::new(id).order(Order::Tooltip).fixed_pos(all.min).constrain(false);
        area.show(&ctx, |ui| {
            let resp = ui.interact(all, id.with("all"), Sense::click()).on_hover_cursor(CursorIcon::Crosshair);
            let at = ctx.input(|i| i.pointer.latest_pos())?;
            glass(ui, img, all, at);
            resp.clicked().then(|| Some(of(img, all, at, (0, 0))))
        }).inner
    }
}

/// The point of the picture under `at`, or so many beside that.
fn of(img: &ColorImage, all: Rect, at: Pos2, by: (i32, i32)) -> Color32 {
    let [w, h] = img.resolution();
    let on = |v: f32, lo: f32, size: f32, n: usize, by: i32| (((v - lo) / size * n as f32) as i32 + by).clamp(0, n as i32 - 1) as usize;
    let x = on(at.x, all.left(), all.width(), w, by.0);
    let y = on(at.y, all.top(), all.height(), h, by.1);
    let c = img.pixels()[y * w + x];
    Color32::from_rgb(c.r(), c.g(), c.b())
}

/// What is under the pointer, larger, beside it.
fn glass(ui: &Ui, img: &ColorImage, all: Rect, at: Pos2) {
    let wide = SEEN as f32 * LARGE;
    let (dx, dy) = (if at.x + wide + 30.0 > all.right() { -1.0 } else { 1.0 }, if at.y - wide - 30.0 < all.top() { 1.0 } else { -1.0 });
    let c = at + vec2(dx, dy) * (wide / 2.0 + 18.0);
    let p = ui.painter();
    let r = Rect::from_center_size(c, vec2(wide, wide));
    p.rect_filled(r.expand(5.0).translate(vec2(0.0, 2.0)), 12.0, Color32::from_black_alpha(60));
    p.rect_filled(r.expand(4.0), 11.0, of(img, all, at, (0, 0)));
    let half = SEEN / 2;
    for y in -half..=half {
        for x in -half..=half {
            let m = r.center() + vec2(x as f32, y as f32) * LARGE;
            p.rect_filled(Rect::from_center_size(m, vec2(LARGE, LARGE)), 0.0, of(img, all, at, (x, y)));
        }
    }
    let mid = Rect::from_center_size(r.center(), vec2(LARGE, LARGE));
    p.rect_stroke(mid.expand(1.0), 1.0, Stroke::new(1.0, alpha(Color32::BLACK, 0.6)), egui::StrokeKind::Outside);
    p.rect_stroke(mid, 1.0, Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Outside);
}

#[cfg(target_os = "linux")]
mod portal {
    use egui::Color32;

    /// Let one be picked with the desktop's own (none: it was given up). An error where it has none.
    pub fn pick() -> zbus::Result<Option<Color32>> {
        let Some(got) = crate::portal::ask("Screenshot", "PickColor", |options| ("", options))? else { return Ok(None) };
        let (r, g, b) = <(f64, f64, f64)>::try_from(got.get("color").ok_or(zbus::Error::InvalidReply)?.try_clone()?)?;
        let of = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Ok(Some(Color32::from_rgb(of(r), of(g), of(b))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn the_point_under_the_pointer_is_the_one_that_is_picked() {
        // (The picture has two points for each of the window's.)
        let img = ColorImage::new([8, 4], (0..32).map(|i| Color32::from_rgb(i, 0, 0)).collect());
        let all = Rect::from_min_size(pos2(0.0, 0.0), vec2(4.0, 2.0));
        assert_eq!(of(&img, all, pos2(1.6, 0.6), (0, 0)).r(), 8 + 3);
        assert_eq!(of(&img, all, pos2(1.6, 0.6), (1, 1)).r(), 16 + 4);
        assert_eq!(of(&img, all, pos2(9.0, 9.0), (0, 0)).r(), 31);
    }
}
