//! The agent's picture tools: `view_image` (a crop, a pixel grid, a PDF page),
//! `compare` (the design's edges over a reference image at the image's scale)
//! and `rectify` (a photo made square-on and true to scale from a rectangle of
//! known size in it). All in Rust on the calling thread, a few to a few hundred
//! milliseconds each.

use super::{Ctx, Reply};
use glam::Vec3;
use image::{DynamicImage, GenericImageView, Rgb, RgbImage, imageops::FilterType};
use serde_json::Value;
use std::path::Path;

/// Pictures for the model: at most `max` px on a side, transparency on white, JPEG.
pub fn for_model(img: &DynamicImage, max: u32) -> Vec<u8> {
    jpeg(&fit(&flatten(img), max))
}

fn jpeg(img: &RgbImage) -> Vec<u8> {
    let mut out = vec![];
    let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86).encode_image(img);
    out
}

fn flatten(img: &DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y).0;
        let a = p[3] as u32;
        Rgb([0, 1, 2].map(|c| ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8))
    })
}

fn fit(img: &RgbImage, max: u32) -> RgbImage {
    let (w, h) = img.dimensions();
    if w <= max && h <= max {
        return img.clone();
    }
    let k = max as f64 / w.max(h) as f64;
    image::imageops::resize(img, ((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1), FilterType::Triangle)
}

/// An image in the workspace: any format the app reads, or a page of a PDF.
fn load(ctx: &Ctx, rel: &str, page: u32) -> Result<(DynamicImage, std::path::PathBuf), String> {
    let path = ctx.resolve(rel)?;
    if !path.is_file() {
        return Err(format!("No such file: {rel}"));
    }
    let is_pdf = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if is_pdf {
        return pdf_page(&path, page.max(1)).map(|img| (img, path));
    }
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > 64 << 20 {
        return Err(format!("{rel} is over 64 MB."));
    }
    let img = image::ImageReader::open(&path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| format!("Could not read {rel} as an image: {e}"))?;
    Ok((img, path))
}

fn pdf_page(path: &Path, page: u32) -> Result<DynamicImage, String> {
    if !super::which("pdftoppm") {
        return Err("Reading PDF pages needs pdftoppm (poppler-utils), which is not installed. Read its text in the shell instead, or open the PDF's URL with browser_open.".into());
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root = dir.path().join("page");
    let out = std::process::Command::new("pdftoppm")
        .args(["-png", "-r", "110", "-singlefile", "-f", &page.to_string(), "-l", &page.to_string()])
        .arg(path)
        .arg(&root)
        .output()
        .map_err(|e| e.to_string())?;
    let png = dir.path().join("page.png");
    if !out.status.success() || !png.is_file() {
        return Err(format!("Could not draw page {page}: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    image::open(&png).map_err(|e| e.to_string())
}

/// [x, y, w, h] from the arguments, clamped to the image; the whole image if not given.
fn crop_of(a: &Value, w: u32, h: u32) -> Option<[u32; 4]> {
    let c = a.as_array().filter(|c| c.len() == 4)?;
    let v: Vec<f64> = c.iter().map(|x| x.as_f64().unwrap_or(0.0).round()).collect();
    let x = v[0].clamp(0.0, (w - 1) as f64) as u32;
    let y = v[1].clamp(0.0, (h - 1) as f64) as u32;
    let cw = (v[2].max(1.0) as u32).min(w - x);
    let ch = (v[3].max(1.0) as u32).min(h - y);
    Some([x, y, cw, ch])
}

// ------------------------------------------------------------------ view_image

pub fn view_image(ctx: &Ctx, a: &Value) -> Reply {
    let rel = a["path"].as_str().unwrap_or("");
    let page = a["page"].as_u64().unwrap_or(1) as u32;
    let (img, path) = match load(ctx, rel, page) {
        Ok(v) => v,
        Err(e) => return Reply::error(e),
    };
    let (w, h) = img.dimensions();
    let cropped = crop_of(&a["crop"], w, h);
    let [cx, cy, cw, ch] = cropped.unwrap_or([0, 0, w, h]);
    let scale = (1400.0 / cw as f64).min(1400.0 / ch as f64).min(if cropped.is_some() { 6.0 } else { 1.0 });
    let (ow, oh) = (((cw as f64 * scale).round() as u32).max(1), ((ch as f64 * scale).round() as u32).max(1));
    let region = flatten(&img.crop_imm(cx, cy, cw, ch));
    let filter = if scale > 1.0 { FilterType::CatmullRom } else { FilterType::Triangle };
    let mut out = if (ow, oh) == (cw, ch) { region } else { image::imageops::resize(&region, ow, oh, filter) };
    let grid = a["grid"].as_bool() == Some(true);
    if grid {
        draw_grid(&mut out, [cx, cy, cw, ch], scale);
    }
    let pdf = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) { format!(" (page {page}, drawn at 110 dpi)") } else { String::new() };
    Reply {
        text: format!(
            "{rel}{pdf}: {w}x{h}px. Showing region x={cx} y={cy} w={cw} h={ch} at {scale:.2}x{}.",
            if grid { ", grid labels are original pixel coordinates" } else { "" }
        ),
        images: vec![jpeg(&out)],
        error: false,
    }
}

/// A pixel grid about ten lines across, labelled in the original image's pixels.
fn draw_grid(img: &mut RgbImage, [cx, cy, cw, ch]: [u32; 4], scale: f64) {
    let target = cw.max(ch) as f64 / 10.0;
    let step = [1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000, 2000, 5000].into_iter().find(|&s| s as f64 >= target).unwrap_or(5000);
    let (w, h) = img.dimensions();
    let red = [255, 45, 85];
    let blue = [0, 122, 255];
    let mut x = cx.div_ceil(step) * step;
    while x <= cx + cw {
        let px = ((x - cx) as f64 * scale).round() as i32;
        for y in 0..h as i32 {
            blend(img, px, y, red, 0.55);
        }
        text(img, px + 3, 3, &x.to_string(), red);
        x += step;
    }
    let mut y = cy.div_ceil(step) * step;
    while y <= cy + ch {
        let py = ((y - cy) as f64 * scale).round() as i32;
        for x in 0..w as i32 {
            blend(img, x, py, blue, 0.55);
        }
        text(img, 3, py - 12, &y.to_string(), blue);
        y += step;
    }
}

// ------------------------------------------------------------------ compare

/// A model point (mm) as seen in `view`: (right, up) in mm.
fn project(view: &str, p: Vec3) -> (f64, f64) {
    let (x, y, z) = (p.x as f64, p.y as f64, p.z as f64);
    match view {
        "back" => (-x, z),
        "right" => (y, z),
        "left" => (-y, z),
        "top" => (x, y),
        "bottom" => (x, -y),
        _ => (x, z),
    }
}

/// The similarity (scale, turn, shift) taking view mm (right, up) to image pixels
/// (right, down) that best fits the pairs: px = [a -b; b a]·(u, -v) + t.
#[derive(Clone, Copy, Debug)]
struct Similarity {
    a: f64,
    b: f64,
    tx: f64,
    ty: f64,
}

impl Similarity {
    fn fit(pairs: &[((f64, f64), (f64, f64))]) -> Option<Similarity> {
        let n = pairs.len() as f64;
        let (mut mu, mut mx) = ((0.0, 0.0), (0.0, 0.0));
        for &((u, v), (x, y)) in pairs {
            mu = (mu.0 + u / n, mu.1 - v / n);
            mx = (mx.0 + x / n, mx.1 + y / n);
        }
        let (mut dot, mut cross, mut norm) = (0.0, 0.0, 0.0);
        for &((u, v), (x, y)) in pairs {
            let (p, q) = (u - mu.0, -v - mu.1);
            let (r, s) = (x - mx.0, y - mx.1);
            dot += p * r + q * s;
            cross += p * s - q * r;
            norm += p * p + q * q;
        }
        if norm < 1e-9 {
            return None;
        }
        let (a, b) = (dot / norm, cross / norm);
        if (a * a + b * b).sqrt() < 1e-9 {
            return None;
        }
        Some(Similarity { a, b, tx: mx.0 - (a * mu.0 - b * mu.1), ty: mx.1 - (b * mu.0 + a * mu.1) })
    }

    fn apply(&self, (u, v): (f64, f64)) -> (f64, f64) {
        let (p, q) = (u, -v);
        (self.a * p - self.b * q + self.tx, self.b * p + self.a * q + self.ty)
    }

    /// Pixels per mm.
    fn scale(&self) -> f64 {
        self.a.hypot(self.b)
    }

    fn degrees(&self) -> f64 {
        self.b.atan2(self.a).to_degrees()
    }
}

pub fn compare(ctx: &Ctx, a: &Value) -> Reply {
    let rel = a["image"].as_str().unwrap_or("");
    let view = a["view"].as_str().unwrap_or("front");
    let (img, _) = match load(ctx, rel, 1) {
        Ok(v) => v,
        Err(e) => return Reply::error(e),
    };
    let mut pairs = vec![];
    for p in a["points"].as_array().into_iter().flatten() {
        let px: Vec<f64> = p["px"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        let at: Vec<f64> = p["at"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        if px.len() != 2 || at.len() != 3 {
            return Reply::error("Each point needs px [x, y] (image pixels) and at [x, y, z] (model mm).");
        }
        pairs.push((project(view, Vec3::new(at[0] as f32, at[1] as f32, at[2] as f32)), (px[0], px[1])));
    }
    if pairs.len() < 2 {
        return Reply::error("compare needs at least two points, far apart.");
    }
    let Some(fit) = Similarity::fit(&pairs) else {
        return Reply::error(format!("The points' model positions are all the same place in the {view} view: pick points apart across it."));
    };

    // The design as last saved.
    let Some(design) = &ctx.design else { return Reply::error("No design folder in this chat.") };
    let file = design.join(&ctx.file);
    let src = match std::fs::read_to_string(&file) {
        Ok(s) => s,
        Err(e) => return Reply::error(format!("Could not read {}: {e}", ctx.file)),
    };
    let build = crate::real::build(&src, &file);
    let only: Vec<&str> = a["parts"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let parts: Vec<&crate::real::Part> = build.parts.iter().filter(|p| only.is_empty() || only.contains(&p.name)).collect();
    if parts.is_empty() {
        let why = if build.parts.is_empty() { format!("{} builds no parts ({} errors).", ctx.file, build.errors) } else { format!("No part named {}.", only.join(", ")) };
        return Reply::error(why);
    }

    // The image, cropped and scaled for display.
    let (w, h) = img.dimensions();
    let cropped = crop_of(&a["crop"], w, h);
    let [x0, y0, cw, ch] = cropped.unwrap_or([0, 0, w, h]);
    if cw < 8 || ch < 8 {
        return Reply::error("The crop is outside the image or too small.");
    }
    let k = (1400.0 / cw as f64).min(1400.0 / ch as f64).min(if cw < 700 && ch < 700 { 1400.0 / cw.max(ch) as f64 } else { 1.0 });
    let (ow, oh) = (((cw as f64 * k).round() as u32).max(1), ((ch as f64 * k).round() as u32).max(1));
    let mut out = image::imageops::resize(&flatten(&img.crop_imm(x0, y0, cw, ch)), ow, oh, FilterType::Triangle);
    // Fade the image a little so the lines read.
    for p in out.pixels_mut() {
        p.0 = p.0.map(|c| (c as u32 * 3 / 4 + 64) as u8);
    }
    let to_display = |(x, y): (f64, f64)| ((x - x0 as f64) * k, (y - y0 as f64) * k);
    for part in &parts {
        let colour = if part.reference { [90, 110, 140] } else { [230, 20, 30] };
        for e in &part.edges {
            let (p, q) = (to_display(fit.apply(project(view, e[0]))), to_display(fit.apply(project(view, e[1]))));
            line(&mut out, p, q, colour, 1.6);
        }
    }
    let mut residuals = vec![];
    for (i, &(uv, px)) in pairs.iter().enumerate() {
        let model = fit.apply(uv);
        let (d, m) = (to_display(px), to_display(model));
        ring(&mut out, d, 7.0, [0, 160, 60]);
        line(&mut out, (m.0 - 6.0, m.1), (m.0 + 6.0, m.1), [255, 140, 0], 2.0);
        line(&mut out, (m.0, m.1 - 6.0), (m.0, m.1 + 6.0), [255, 140, 0], 2.0);
        text(&mut out, d.0 as i32 + 9, d.1 as i32 - 14, &(i + 1).to_string(), [0, 160, 60]);
        let off = (model.0 - px.0).hypot(model.1 - px.1);
        residuals.push((i + 1, off, off / fit.scale()));
    }

    let rms = (residuals.iter().map(|r| r.2 * r.2).sum::<f64>() / residuals.len() as f64).sqrt();
    let mut text_out = format!(
        "Overlay of {} ({}) on {rel}, {view} view: red lines are the model's edges{}. Fitted scale {:.3} px/mm ({:.4} mm/px) in original-image pixels, turned {:.1}°.",
        ctx.file,
        parts.iter().map(|p| p.name).collect::<Vec<_>>().join(", "),
        if parts.iter().any(|p| p.reference) { ", gray-blue ones reference parts" } else { "" },
        fit.scale(),
        1.0 / fit.scale(),
        fit.degrees(),
    );
    if pairs.len() > 2 {
        text_out += &format!(
            " Point residuals (green ring: your pixel, orange cross: where the model puts it): {}; RMS {rms:.2} mm.",
            residuals.iter().map(|(i, px, mm)| format!("{i}: {mm:.2} mm ({px:.1} px)")).collect::<Vec<_>>().join(", ")
        );
    } else {
        text_out += " Two points fit exactly: add a third, far from both, to see how well the model and image agree.";
    }
    if fit.degrees().abs() > 2.0 {
        text_out += &format!(" The image is turned {:.1}° from the view's axes: check the view and the points, or the photo is not square-on.", fit.degrees());
    }
    if k != 1.0 {
        text_out += &format!(" Shown at {k:.2}x; points stay in original pixels.");
    }
    if build.errors > 0 {
        text_out += &format!(" The design has {} errors: the overlay shows the parts that built.", build.errors);
    }
    Reply { text: text_out, images: vec![jpeg(&out)], error: false }
}

// ------------------------------------------------------------------ rectify

/// The homography taking each `from` point to its `to` point (four pairs).
fn homography(from: [(f64, f64); 4], to: [(f64, f64); 4]) -> Option<[f64; 9]> {
    let mut m = [[0.0f64; 9]; 8];
    for i in 0..4 {
        let ((x, y), (u, v)) = (from[i], to[i]);
        m[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        m[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    for c in 0..8 {
        let p = (c..8).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs()))?;
        if m[p][c].abs() < 1e-12 {
            return None;
        }
        m.swap(c, p);
        for r in 0..8 {
            if r != c {
                let f = m[r][c] / m[c][c];
                for k in c..9 {
                    m[r][k] -= f * m[c][k];
                }
            }
        }
    }
    let h: Vec<f64> = (0..8).map(|i| m[i][8] / m[i][i]).collect();
    Some([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0])
}

fn apply_h(h: &[f64; 9], (x, y): (f64, f64)) -> Option<(f64, f64)> {
    let w = h[6] * x + h[7] * y + h[8];
    (w > 1e-9).then(|| ((h[0] * x + h[1] * y + h[2]) / w, (h[3] * x + h[4] * y + h[5]) / w))
}

pub fn rectify(ctx: &Ctx, a: &Value) -> Reply {
    let rel = a["image"].as_str().unwrap_or("");
    let corners: Vec<(f64, f64)> = a["corners"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| Some((c.get(0)?.as_f64()?, c.get(1)?.as_f64()?)))
        .collect();
    let size: Vec<f64> = a["size_mm"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
    if corners.len() != 4 || size.len() != 2 || size.iter().any(|v| *v <= 0.0) {
        return Reply::error("rectify needs corners (four [x, y] pixels: top-left, top-right, bottom-right, bottom-left) and size_mm [width, height].");
    }
    let (img, path) = match load(ctx, rel, 1) {
        Ok(v) => v,
        Err(e) => return Reply::error(e),
    };
    let src = flatten(&img);
    let (w0, h0) = (src.width() as f64, src.height() as f64);
    let (rw, rh) = (size[0], size[1]);
    let rect = [(0.0, 0.0), (rw, 0.0), (rw, rh), (0.0, rh)];
    let corners = [corners[0], corners[1], corners[2], corners[3]];
    let (Some(to_mm), Some(to_px)) = (homography(corners, rect), homography(rect, corners)) else {
        return Reply::error("Those corners do not make a rectangle's outline: three of them lie on one line. Give the four corners in order, going round.");
    };
    // Cover the whole photo, within reason (a far edge near the horizon would be endless).
    let (lo_cap, hi_cap) = ((-3.0 * rw, -3.0 * rh), (4.0 * rw, 4.0 * rh));
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for c in [(0.0, 0.0), (w0, 0.0), (w0, h0), (0.0, h0)] {
        match apply_h(&to_mm, c) {
            Some((x, y)) => {
                lo = (lo.0.min(x), lo.1.min(y));
                hi = (hi.0.max(x), hi.1.max(y));
            }
            None => {
                lo = lo_cap;
                hi = hi_cap;
            }
        }
    }
    let lo = (lo.0.max(lo_cap.0).min(0.0), lo.1.max(lo_cap.1).min(0.0));
    let hi = (hi.0.min(hi_cap.0).max(rw), hi.1.min(hi_cap.1).max(rh));
    let span = (hi.0 - lo.0, hi.1 - lo.1);
    let mut ppm = a["px_per_mm"].as_f64().unwrap_or(10.0).clamp(1.0, 40.0);
    let mut notes = vec!["Only things in the plane of the rectangle are true scale.".to_string()];
    if span.0.max(span.1) * ppm > 4000.0 {
        ppm = 4000.0 / span.0.max(span.1);
        notes.push(format!("Lowered to {ppm:.2} px/mm to keep the image under 4000 px."));
    }
    let (ow, oh) = ((span.0 * ppm).round().max(1.0) as u32, (span.1 * ppm).round().max(1.0) as u32);
    let out = RgbImage::from_fn(ow, oh, |i, j| {
        let mm = ((i as f64 + 0.5) / ppm + lo.0, (j as f64 + 0.5) / ppm + lo.1);
        apply_h(&to_px, mm).map(|(x, y)| bilinear(&src, x - 0.5, y - 0.5)).unwrap_or(Rgb([255, 255, 255]))
    });
    let origin_px = (-lo.0 * ppm, -lo.1 * ppm);

    // Beside the image (or in the working copy, for an attachment).
    let shell = ctx.shell_path(&path);
    let stem = Path::new(&shell).with_extension("");
    let out_rel = if Path::new(&shell).is_absolute() || shell.starts_with('$') {
        format!("{}-true.png", stem.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "photo".into()))
    } else {
        format!("{}-true.png", stem.to_string_lossy())
    };
    let mut png = vec![];
    if let Err(e) = DynamicImage::ImageRgb8(out.clone()).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png) {
        return Reply::error(e.to_string());
    }
    if let Err(e) = ctx.save(&out_rel, &png) {
        return Reply::error(e);
    }
    Reply {
        text: format!(
            "True-scale square-on view saved as {out_rel} ({ow} x {oh} px, {ppm:.2} px/mm). Pixel (u, v) is at ((u - {:.1}) / {ppm:.2}, (v - {:.1}) / {ppm:.2}) mm from the rectangle's top-left corner, x right along its top edge, y down. Measure it with view_image (grid), and overlay the model on it with compare (points: px from this image, at: model mm). {}",
            origin_px.0,
            origin_px.1,
            notes.join(" ")
        ),
        images: vec![jpeg(&fit(&out, 1200))],
        error: false,
    }
}

fn bilinear(img: &RgbImage, x: f64, y: f64) -> Rgb<u8> {
    let (w, h) = (img.width() as i64, img.height() as i64);
    if x < -0.5 || y < -0.5 || x > w as f64 - 0.5 || y > h as f64 - 0.5 {
        return Rgb([255, 255, 255]);
    }
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = (x - fx, y - fy);
    let px = |i: i64, j: i64| img.get_pixel(i.clamp(0, w - 1) as u32, j.clamp(0, h - 1) as u32).0;
    let (i, j) = (fx as i64, fy as i64);
    let (a, b, c, d) = (px(i, j), px(i + 1, j), px(i, j + 1), px(i + 1, j + 1));
    Rgb([0, 1, 2].map(|k| {
        let top = a[k] as f64 * (1.0 - tx) + b[k] as f64 * tx;
        let bottom = c[k] as f64 * (1.0 - tx) + d[k] as f64 * tx;
        (top * (1.0 - ty) + bottom * ty).round() as u8
    }))
}

// ------------------------------------------------------------------ drawing

fn blend(img: &mut RgbImage, x: i32, y: i32, c: [u8; 3], a: f32) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
        return;
    }
    let p = img.get_pixel_mut(x as u32, y as u32);
    for k in 0..3 {
        p.0[k] = (p.0[k] as f32 * (1.0 - a) + c[k] as f32 * a).round() as u8;
    }
}

/// An antialiased line `width` px wide.
fn line(img: &mut RgbImage, (x0, y0): (f64, f64), (x1, y1): (f64, f64), c: [u8; 3], width: f64) {
    let (w, h) = (img.width() as f64, img.height() as f64);
    if (x0 < 0.0 && x1 < 0.0) || (y0 < 0.0 && y1 < 0.0) || (x0 > w && x1 > w) || (y0 > h && y1 > h) {
        return;
    }
    let len = (x1 - x0).hypot(y1 - y0);
    if !len.is_finite() || len > 40_000.0 {
        return;
    }
    let r = width / 2.0;
    let (lx, hx) = ((x0.min(x1) - r - 1.0).max(0.0) as i32, (x0.max(x1) + r + 1.0).min(w - 1.0) as i32);
    let (ly, hy) = ((y0.min(y1) - r - 1.0).max(0.0) as i32, (y0.max(y1) + r + 1.0).min(h - 1.0) as i32);
    for y in ly..=hy {
        for x in lx..=hx {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let t = if len < 1e-9 { 0.0 } else { (((px - x0) * (x1 - x0) + (py - y0) * (y1 - y0)) / (len * len)).clamp(0.0, 1.0) };
            let d = (px - (x0 + t * (x1 - x0))).hypot(py - (y0 + t * (y1 - y0)));
            let cover = (r + 0.5 - d).clamp(0.0, 1.0);
            if cover > 0.0 {
                blend(img, x, y, c, cover as f32);
            }
        }
    }
}

fn ring(img: &mut RgbImage, (cx, cy): (f64, f64), r: f64, c: [u8; 3]) {
    let n = 32;
    for i in 0..n {
        let (a, b) = (i as f64 / n as f64 * std::f64::consts::TAU, (i + 1) as f64 / n as f64 * std::f64::consts::TAU);
        line(img, (cx + r * a.cos(), cy + r * a.sin()), (cx + r * b.cos(), cy + r * b.sin()), c, 2.0);
    }
}

/// Digits (and - .) in a 3x5 font, drawn 2x with a white halo.
fn text(img: &mut RgbImage, x: i32, y: i32, s: &str, c: [u8; 3]) {
    const GLYPHS: [(char, [u8; 5]); 12] = [
        ('0', [7, 5, 5, 5, 7]),
        ('1', [2, 6, 2, 2, 7]),
        ('2', [7, 1, 7, 4, 7]),
        ('3', [7, 1, 3, 1, 7]),
        ('4', [5, 5, 7, 1, 1]),
        ('5', [7, 4, 7, 1, 7]),
        ('6', [7, 4, 7, 5, 7]),
        ('7', [7, 1, 1, 2, 2]),
        ('8', [7, 5, 7, 5, 7]),
        ('9', [7, 5, 7, 1, 7]),
        ('-', [0, 0, 7, 0, 0]),
        ('.', [0, 0, 0, 0, 2]),
    ];
    let lit = |ch: char, gx: i32, gy: i32| -> bool {
        GLYPHS.iter().find(|g| g.0 == ch).is_some_and(|g| (0..3).contains(&gx) && (0..5).contains(&gy) && g.1[gy as usize] >> (2 - gx) & 1 == 1)
    };
    let s: Vec<char> = s.chars().collect();
    for pass in 0..2 {
        for (i, &ch) in s.iter().enumerate() {
            let ox = x + i as i32 * 8;
            for gy in 0..5 {
                for gx in 0..3 {
                    if !lit(ch, gx, gy) {
                        continue;
                    }
                    for dy in 0..2 {
                        for dx in 0..2 {
                            let (px, py) = (ox + gx * 2 + dx, y + gy * 2 + dy);
                            if pass == 0 {
                                for (hx, hy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                                    blend(img, px + hx, py + hy, [255, 255, 255], 0.9);
                                }
                            } else {
                                blend(img, px, py, c, 1.0);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn similarity_recovers_scale_turn_and_shift() {
        let truth = Similarity { a: 3.0 * 0.2f64.cos(), b: 3.0 * 0.2f64.sin(), tx: 100.0, ty: 50.0 };
        let pts = [(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (5.0, 30.0)];
        let pairs: Vec<_> = pts.iter().map(|&p| (p, truth.apply(p))).collect();
        let f = Similarity::fit(&pairs).unwrap();
        assert!((f.scale() - 3.0).abs() < 1e-9 && (f.degrees() - 0.2f64.to_degrees()).abs() < 1e-9);
        let (x, y) = f.apply((10.0, 10.0));
        let (ex, ey) = truth.apply((10.0, 10.0));
        assert!((x - ex).abs() < 1e-9 && (y - ey).abs() < 1e-9);
        // Model up is image up: a higher point has a smaller row.
        let plain = Similarity::fit(&[((0.0, 0.0), (0.0, 100.0)), ((10.0, 10.0), (10.0, 90.0))]).unwrap();
        assert!((plain.scale() - 1.0).abs() < 1e-9 && plain.degrees().abs() < 1e-9);
    }

    #[test]
    fn homography_maps_corners() {
        let from = [(812.0, 402.0), (1630.0, 455.0), (1598.0, 977.0), (790.0, 930.0)];
        let to = [(0.0, 0.0), (85.6, 0.0), (85.6, 53.98), (0.0, 53.98)];
        let h = homography(from, to).unwrap();
        for i in 0..4 {
            let (x, y) = apply_h(&h, from[i]).unwrap();
            assert!((x - to[i].0).abs() < 1e-6 && (y - to[i].1).abs() < 1e-6);
        }
        assert!(homography([(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 3.0)], to).is_none());
    }

    fn ctx(work: &Path, design: &Path) -> Ctx {
        Ctx { work: Some(work.into()), design: Some(design.into()), file: "design.weave".into(), attachments: None, docs: None, chat: String::new() }
    }

    #[test]
    fn rectify_makes_the_card_true_scale() {
        let work = tempfile::tempdir().unwrap();
        // A photo: white, with a black quadrilateral where a card lies.
        let quad = [(120.0, 80.0), (520.0, 110.0), (500.0, 380.0), (100.0, 330.0)];
        let inside = |x: f64, y: f64| {
            (0..4).all(|i| {
                let (a, b) = (quad[i], quad[(i + 1) % 4]);
                (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0) >= 0.0
            })
        };
        let photo = RgbImage::from_fn(640, 480, |x, y| if inside(x as f64, y as f64) { Rgb([0, 0, 0]) } else { Rgb([255, 255, 255]) });
        std::fs::create_dir_all(work.path().join("refs")).unwrap();
        photo.save(work.path().join("refs/photo.png")).unwrap();
        let c = ctx(work.path(), work.path());
        let r = rectify(&c, &serde_json::json!({"image": "refs/photo.png", "corners": quad.map(|(x, y)| [x, y]), "size_mm": [85.6, 53.98], "px_per_mm": 5}));
        assert!(!r.error, "{}", r.text);
        let out = image::open(work.path().join("refs/photo-true.png")).unwrap().to_rgb8();
        // The card's middle is black and true to scale: its width at mid-height is 85.6 mm.
        let text = &r.text;
        let ox: f64 = text.split("((u - ").nth(1).unwrap().split(')').next().unwrap().parse().unwrap();
        let oy: f64 = text.split("(v - ").nth(1).unwrap().split(')').next().unwrap().parse().unwrap();
        let row = (oy + 27.0 * 5.0) as u32;
        let dark: Vec<u32> = (0..out.width()).filter(|&x| out.get_pixel(x, row).0[0] < 128).collect();
        let width_mm = (dark.last().unwrap() - dark.first().unwrap() + 1) as f64 / 5.0;
        assert!((width_mm - 85.6).abs() < 1.0, "{width_mm}");
        assert!(((dark[0] as f64 - ox) / 5.0).abs() < 1.0);
    }

    #[test]
    fn view_image_crops_with_a_grid() {
        let work = tempfile::tempdir().unwrap();
        RgbImage::from_pixel(300, 200, Rgb([200, 200, 200])).save(work.path().join("a.jpg")).unwrap();
        let r = view_image(&ctx(work.path(), work.path()), &serde_json::json!({"path": "a.jpg", "crop": [50, 20, 100, 50], "grid": true}));
        assert!(!r.error, "{}", r.text);
        assert!(r.text.contains("300x200px") && r.text.contains("w=100 h=50 at 6.00x"), "{}", r.text);
        let shown = image::load_from_memory(&r.images[0]).unwrap();
        assert_eq!(shown.dimensions(), (600, 300));
        assert!(view_image(&ctx(work.path(), work.path()), &serde_json::json!({"path": "missing.png"})).error);
    }

    #[test]
    fn compare_draws_the_design_at_the_image_scale() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("design.weave"), "design plate\npart plate material PLA {\n  base = plate(40, 20, t: 4)\n}\n").unwrap();
        // A drawing of the plate's front at 5 px/mm: 40 x 4 mm at (100, 100).
        let mut img = RgbImage::from_pixel(400, 200, Rgb([255, 255, 255]));
        for x in 100..300 {
            for y in 100..120 {
                img.put_pixel(x, y, Rgb([0, 0, 0]));
            }
        }
        img.save(dir.path().join("front.png")).unwrap();
        let c = ctx(dir.path(), dir.path());
        let build = crate::real::build(&std::fs::read_to_string(dir.path().join("design.weave")).unwrap(), &dir.path().join("design.weave"));
        let p = &build.parts[0];
        assert!(build.errors == 0 && !p.edges.is_empty(), "{:?}", build.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let (lo, hi) = (p.lo, p.hi);
        let r = compare(
            &c,
            &serde_json::json!({"image": "front.png", "view": "front", "points": [
                {"px": [100, 120], "at": [lo.x, lo.y, lo.z]},
                {"px": [300, 100], "at": [hi.x, lo.y, hi.z]},
                {"px": [300, 120], "at": [hi.x, lo.y, lo.z]}
            ]}),
        );
        assert!(!r.error, "{}", r.text);
        assert!(r.text.contains("5.000 px/mm") && r.text.contains("RMS 0.00 mm"), "{}", r.text);
    }
}
