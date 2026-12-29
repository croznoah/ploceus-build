//! What a file sent with a message is to look at: the pages of a PDF, what a text says, a picture
//! of anything else the system can make one of. Read off the window's thread.

use super::*;
use std::process::{Command, Stdio};
use std::sync::mpsc;

/// No more of a text is shown.
const TEXT_MOST: usize = 400 << 10;
/// How wide a page is drawn at the most, in pixels.
const PAGE_MOST: f32 = 3200.0;
/// Pages near the ones seen stay drawn.
const AROUND: usize = 1;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Look {
    Plain,
    Markdown,
}

pub(super) enum Paper {
    Coming(mpsc::Receiver<Paper>),
    Picture {
        texture: egui::TextureHandle,
        size: egui::Vec2,
    },
    Pages(Pages),
    Text {
        text: String,
        look: Look,
    },
    Table(sheet::Sheet),
    /// Nothing here can show it.
    Nothing,
}

fn ext(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The first page of a PDF, this wide (pixels).
pub(crate) fn cover(path: &Path, wide: f32) -> Option<egui::ColorImage> {
    let size = *page_sizes(path)?.first()?;
    draw_page(path, 0, wide / size.x)
}

/// A picture this app reads itself.
pub(super) fn picture(name: &str) -> bool {
    matches!(ext(name).as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif")
}

/// A picture that takes the system to read.
pub(super) fn photo(name: &str) -> bool {
    cfg!(target_os = "macos") && matches!(ext(name).as_str(), "heic" | "heif" | "avif" | "tif" | "tiff" | "bmp")
}

/// Text written to be read, and not by a program.
pub(super) fn prose(name: &str) -> bool {
    matches!(ext(name).as_str(), "txt" | "")
}

/// Opening it shows it, and runs nothing.
pub(super) fn harmless(name: &str) -> bool {
    picture(name)
        || matches!(
            ext(name).as_str(),
            "pdf" | "heic" | "heif" | "avif" | "tif" | "tiff" | "bmp" | "txt" | "md" | "csv" | "tsv" | "json" | "log" | "rtf" | "doc" | "docx" | "odt" | "pages" | "xls" | "xlsx" | "ods" | "numbers" | "ppt" | "pptx" | "odp" | "key" | "stl" | "step" | "stp" | "3mf" | "obj" | "ply" | "iges" | "igs" | "dxf" | "dwg" | "f3d" | "fcstd"
        )
}

/// `text`: what is in it, if that is not what the file has.
pub(super) fn read(ctx: &egui::Context, path: &Path, name: &str, text: Option<String>) -> Paper {
    let (tx, rx) = mpsc::channel();
    let (ctx, path, name) = (ctx.clone(), path.to_path_buf(), name.to_string());
    std::thread::spawn(move || {
        let _ = tx.send(look_at(&ctx, &path, &name, text));
        ctx.request_repaint();
    });
    Paper::Coming(rx)
}

/// Take what was read, once it is.
pub(super) fn arrived(paper: &mut Paper) {
    if let Paper::Coming(rx) = paper {
        match rx.try_recv() {
            Ok(it) => *paper = it,
            Err(mpsc::TryRecvError::Disconnected) => *paper = Paper::Nothing,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}

/// How far the keys of a page move it: a `line`, a `page`, or to an end.
pub(super) fn keys(ctx: &egui::Context, line: f32, page: f32) -> f32 {
    ctx.input_mut(|i| {
        let mut key = |key, by: f32| if i.consume_key(egui::Modifiers::NONE, key) { by } else { 0.0 };
        key(egui::Key::ArrowUp, line) - key(egui::Key::ArrowDown, line) + key(egui::Key::PageUp, page) - key(egui::Key::PageDown, page) - key(egui::Key::Space, page) + key(egui::Key::Home, 1.0e6) - key(egui::Key::End, 1.0e6)
    })
}

/// Text that says more drawn than read.
pub(super) fn drawn(name: &str) -> bool {
    matches!(ext(name).as_str(), "md" | "markdown" | "csv" | "tsv" | "svg") || cfg!(target_os = "macos") && ext(name) == "rtf"
}

/// What opens a file that cannot be shown.
pub(super) fn elsewhere(name: &str) -> &'static str {
    if harmless(name) {
        "Open in its app"
    } else if cfg!(target_os = "macos") {
        "Show in Finder"
    } else {
        "Show in its folder"
    }
}

fn look_at(ctx: &egui::Context, path: &Path, name: &str, unsaved: Option<String>) -> Paper {
    let ext = ext(name);
    let text_of = |path: &Path, most: usize| unsaved.clone().or_else(|| text_of(path, most));
    let shown = |img: image::DynamicImage| {
        let size = vec2(img.width() as f32, img.height() as f32);
        let img = if img.width().max(img.height()) > 2560 { img.thumbnail(2560, 2560) } else { img }.into_rgba8();
        let img = egui::ColorImage::from_rgba_unmultiplied([img.width() as _, img.height() as _], &img);
        Paper::Picture { texture: ctx.load_texture("chat file", img, egui::TextureOptions::LINEAR), size }
    };
    if ext == "pdf" && let Some(sizes) = page_sizes(path) {
        return Paper::Pages(Pages { path: path.into(), sizes, made: Default::default(), coming: None });
    }
    if picture(name) && let Some((img, size, _)) = pictures::read(path, false) {
        return Paper::Picture { texture: ctx.load_texture("chat file", img, egui::TextureOptions::LINEAR), size };
    }
    if ext == "svg" && let Some(img) = unsaved.clone().or_else(|| std::fs::read_to_string(path).ok()).and_then(|s| drawing(&s)) {
        return shown(img);
    }
    if let "csv" | "tsv" = ext.as_str() && let Some(text) = text_of(path, sheet::MOST) {
        return Paper::Table(sheet::Sheet::read(&text, if ext == "csv" { ',' } else { '\t' }));
    }
    // (Rich text is text that is not to be read as it is.)
    if !matches!(ext.as_str(), "rtf" | "pdf" | "svg") && let Some(text) = text_of(path, TEXT_MOST) {
        return match ext.as_str() {
            "md" | "markdown" => Paper::Text { text, look: Look::Markdown },
            _ => Paper::Text { text, look: Look::Plain },
        };
    }
    // (What the system does not know either takes it long to find out.)
    if !harmless(name) {
        return Paper::Nothing;
    }
    system_picture(path, name).map_or(Paper::Nothing, shown)
}

/// What is written in a file, if it is text.
fn text_of(path: &Path, most: usize) -> Option<String> {
    let mut bytes = vec![];
    std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(path).ok()?, most as u64 + 1), &mut bytes).ok()?;
    let cut = bytes.len() > most;
    bytes.truncate(most);
    if bytes.iter().any(|b| *b < 32 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0c | 0x1b)) {
        return None;
    }
    let mut text = match std::str::from_utf8(&bytes) {
        Ok(s) => s.to_string(),
        Err(e) if cut && e.error_len().is_none() => String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned(),
        // (An older program's: one letter a byte.)
        Err(_) => bytes.iter().map(|b| *b as char).collect(),
    };
    text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    if cut {
        text += "\n\n… There is more of it than is shown here.";
    }
    Some(text)
}

/// A vector drawing, 2000 pixels on its longer side.
fn drawing(doc: &str) -> Option<image::DynamicImage> {
    use resvg::{tiny_skia, usvg};
    // (It is read, and no file it names is.)
    let still = usvg::Resolvers { image_href: usvg::ImageHrefResolver { resolve_string: Box::new(|_, _, _| None), ..Default::default() }, ..Default::default() };
    let tree = usvg::Tree::from_str(doc, &usvg::Options::default(), &still).ok()?;
    let s = 2000.0 / tree.size().width().max(tree.size().height());
    let mut map = tiny_skia::Pixmap::new((tree.size().width() * s).ceil().max(1.0) as u32, (tree.size().height() * s).ceil().max(1.0) as u32)?;
    map.fill(tiny_skia::Color::WHITE);
    resvg::render(&tree, tiny_skia::Transform::from_scale(s, s), &mut map.as_mut());
    image::RgbaImage::from_raw(map.width(), map.height(), map.take()).map(Into::into)
}

/// The system's own picture of a file: of a document, its first page.
pub(super) fn system_picture(path: &Path, name: &str) -> Option<image::DynamicImage> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    // (It goes by the name's ending, and names what it makes after it.)
    let dir = tempfile::tempdir().ok()?;
    let (file, out) = (dir.path().join(format!("file.{}", ext(name))), dir.path().join("out"));
    std::fs::copy(path, &file).ok()?;
    std::fs::create_dir(&out).ok()?;
    let mut run = Command::new("/usr/bin/qlmanage").args(["-t", "-s", "2048", "-o"]).arg(&out).arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let from = std::time::Instant::now();
    while run.try_wait().ok()?.is_none() {
        if from.elapsed().as_secs() > 10 {
            let _ = run.kill();
            let _ = run.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    image::open(std::fs::read_dir(&out).ok()?.flatten().next()?.path()).ok()
}

/// The file under its own `name`, which says what program it is for: one not sent yet has another,
/// and gets a copy beside it (in a folder that goes with it).
fn called(path: &Path, name: &str) -> PathBuf {
    if path.file_name() == Some(name.as_ref()) || Path::new(name).file_name() != Some(name.as_ref()) {
        return path.into();
    }
    let named = path.with_file_name(name);
    if named.is_file() || std::fs::copy(path, &named).is_ok() { named } else { path.into() }
}

/// Show a file in the program it is for, or, where that could run it, in its folder.
pub(super) fn open(path: &Path, name: &str) {
    if harmless(name) {
        return crate::history::open_external(&called(path, name).to_string_lossy());
    }
    if cfg!(target_os = "macos") {
        let _ = Command::new("open").arg("-R").arg(path).spawn();
    } else {
        crate::history::open_external(&path.parent().unwrap_or(path).to_string_lossy());
    }
}

// ---------------------------------------------------------------- the pages of a PDF

/// A page as it is drawn, and how many pixels wide.
type Page = (u32, egui::TextureHandle);

pub(super) struct Pages {
    path: PathBuf,
    /// Each page's, in points.
    pub(super) sizes: Vec<egui::Vec2>,
    /// Those drawn. None: it could not be.
    made: HashMap<usize, Option<Page>>,
    coming: Option<(usize, mpsc::Receiver<Option<Page>>)>,
}

impl Pages {
    /// The picture of page `n`, as it is by now.
    pub(super) fn page(&self, n: usize) -> Option<&egui::TextureHandle> {
        self.made.get(&n)?.as_ref().map(|p| &p.1)
    }

    /// Have pages `seen` drawn `wide` pixels wide, one after the other, and let go of those far off.
    pub(super) fn want(&mut self, ctx: &egui::Context, seen: std::ops::Range<usize>, wide: f32) {
        if let Some((n, rx)) = &self.coming {
            match rx.try_recv() {
                Ok(page) => {
                    self.made.insert(*n, page);
                    self.coming = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.made.insert(*n, None);
                    self.coming = None;
                }
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }
        let wide = wide.min(PAGE_MOST).round() as u32;
        let near = seen.start.saturating_sub(AROUND)..(seen.end + AROUND).min(self.sizes.len());
        self.made.retain(|n, _| near.contains(n));
        // (One drawn a little finer than needed will do.)
        let due = |n: &usize| self.made.get(n).is_none_or(|p| p.as_ref().is_some_and(|p| p.0 < wide || p.0 > wide * 3 / 2));
        let Some(n) = seen.clone().find(due).or_else(|| near.clone().find(due)) else { return };
        let (tx, rx) = mpsc::channel();
        let (ctx, path) = (ctx.clone(), self.path.clone());
        let size = self.sizes[n];
        std::thread::spawn(move || {
            let scale = (wide as f32 / size.x).min(8000.0 / size.y);
            let page = draw_page(&path, n, scale).map(|img| (wide, ctx.load_texture("chat page", img, egui::TextureOptions::LINEAR)));
            let _ = tx.send(page);
            ctx.request_repaint();
        });
        self.coming = Some((n, rx));
    }
}

#[cfg(not(target_os = "macos"))]
use portable::{draw_page, page_sizes};

/// PDFs where the system does not draw them itself. (Tried on every system.)
#[cfg(any(not(target_os = "macos"), test))]
mod portable {
    use super::*;
    use hayro::hayro_syntax::Pdf;

    fn document(path: &Path) -> Option<Pdf> {
        Pdf::new(std::fs::read(path).ok()?).ok()
    }

    /// How large its pages are. None: it cannot be read, or not without its password.
    pub(super) fn page_sizes(path: &Path) -> Option<Vec<egui::Vec2>> {
        let doc = document(path)?;
        let ok = |v: f32| if v.is_finite() { v.clamp(1.0, 20000.0) } else { 1.0 };
        let sizes: Vec<_> = doc.pages().iter().take(5000).map(|p| p.render_dimensions()).map(|(w, h)| vec2(ok(w), ok(h))).collect();
        (!sizes.is_empty()).then_some(sizes)
    }

    /// Page `n` (from 0), `scale` pixels a point, on white.
    pub(super) fn draw_page(path: &Path, n: usize, scale: f32) -> Option<egui::ColorImage> {
        let doc = document(path)?;
        let page = doc.pages().get(n)?;
        let (w, h) = page.render_dimensions();
        let side = |v: f32| (v * scale).round().clamp(1.0, 8192.0);
        // (Half a pixel more, for what is cut off is not to be one.)
        let to = hayro::PixmapSettings { x_scale: (side(w) + 0.5) / w, y_scale: (side(h) + 0.5) / h, bg_color: hayro::vello_cpu::color::palette::css::WHITE };
        let map = hayro::render(page, &hayro::RenderCache::new(), &Default::default(), &Default::default(), &to);
        Some(egui::ColorImage::from_rgba_premultiplied([map.width() as usize, map.height() as usize], map.data_as_u8_slice()))
    }
}

#[cfg(target_os = "macos")]
use quartz::{draw_page, page_sizes};

/// PDFs as macOS itself draws them.
#[cfg(target_os = "macos")]
mod quartz {
    use super::*;
    use std::ffi::c_void;
    use std::os::unix::ffi::OsStrExt;

    type Ref = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Box4 {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Affine {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        tx: f64,
        ty: f64,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(allocator: Ref, bytes: *const u8, len: isize, directory: u8) -> Ref;
        fn CFRelease(it: Ref);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPDFDocumentCreateWithURL(url: Ref) -> Ref;
        fn CGPDFDocumentIsUnlocked(doc: Ref) -> bool;
        fn CGPDFDocumentGetNumberOfPages(doc: Ref) -> usize;
        fn CGPDFDocumentGetPage(doc: Ref, n: usize) -> Ref;
        fn CGPDFPageGetBoxRect(page: Ref, which: i32) -> Box4;
        fn CGPDFPageGetRotationAngle(page: Ref) -> i32;
        fn CGPDFPageGetDrawingTransform(page: Ref, which: i32, rect: Box4, rotate: i32, keep: bool) -> Affine;
        fn CGColorSpaceCreateDeviceRGB() -> Ref;
        fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bits: usize, row: usize, space: Ref, info: u32) -> Ref;
        fn CGContextSetRGBFillColor(c: Ref, r: f64, g: f64, b: f64, a: f64);
        fn CGContextFillRect(c: Ref, r: Box4);
        fn CGContextScaleCTM(c: Ref, x: f64, y: f64);
        fn CGContextConcatCTM(c: Ref, m: Affine);
        fn CGContextClipToRect(c: Ref, r: Box4);
        fn CGContextDrawPDFPage(c: Ref, page: Ref);
    }

    /// Something made here, let go of at the end.
    struct Own(Ref);
    impl Own {
        fn new(it: Ref) -> Option<Own> {
            // (Not `then_some`: a null one would be made, and released.)
            (!it.is_null()).then(|| Own(it))
        }
    }
    impl Drop for Own {
        fn drop(&mut self) {
            // SAFETY: it came from a Create function, was not null, and is released once.
            unsafe { CFRelease(self.0) }
        }
    }

    const CROP: i32 = 1;

    fn document(path: &Path) -> Option<Own> {
        let bytes = path.as_os_str().as_bytes();
        // SAFETY: the bytes outlive the call, and what it makes is checked before it is used.
        unsafe {
            let url = Own::new(CFURLCreateFromFileSystemRepresentation(std::ptr::null_mut(), bytes.as_ptr(), bytes.len() as isize, 0))?;
            Own::new(CGPDFDocumentCreateWithURL(url.0)).filter(|d| CGPDFDocumentIsUnlocked(d.0))
        }
    }

    /// A page's own size as it is to be read, turned as it says.
    fn size(page: Ref) -> egui::Vec2 {
        // SAFETY: `page` is a page of a document that is still held.
        let (r, turned) = unsafe { (CGPDFPageGetBoxRect(page, CROP), CGPDFPageGetRotationAngle(page) % 180 != 0) };
        let (w, h) = if turned { (r.h, r.w) } else { (r.w, r.h) };
        let ok = |v: f64| if v.is_finite() { v.clamp(1.0, 20000.0) as f32 } else { 1.0 };
        vec2(ok(w), ok(h))
    }

    /// How large its pages are. None: it cannot be read, or not without its password.
    pub(super) fn page_sizes(path: &Path) -> Option<Vec<egui::Vec2>> {
        let doc = document(path)?;
        // SAFETY: the document is held; a page of it that is null is left out.
        let sizes: Vec<_> = unsafe {
            let n = CGPDFDocumentGetNumberOfPages(doc.0).min(5000);
            (1..=n).map(|k| CGPDFDocumentGetPage(doc.0, k)).map(|p| if p.is_null() { vec2(612.0, 792.0) } else { size(p) }).collect()
        };
        (!sizes.is_empty()).then_some(sizes)
    }

    /// Page `n` (from 0), `scale` pixels a point, on white.
    pub(super) fn draw_page(path: &Path, n: usize, scale: f32) -> Option<egui::ColorImage> {
        let doc = document(path)?;
        // SAFETY: the document and the context are held to the end, and `data` holds h rows of 4w bytes
        // and is not touched in between.
        unsafe {
            let page = CGPDFDocumentGetPage(doc.0, n + 1);
            if page.is_null() {
                return None;
            }
            let size = size(page);
            let (w, h) = (((size.x * scale).round() as usize).clamp(1, 8192), ((size.y * scale).round() as usize).clamp(1, 8192));
            let mut data = vec![255u8; w * h * 4];
            {
                let space = Own::new(CGColorSpaceCreateDeviceRGB())?;
                // (1: red, green, blue, then alpha, which the others are multiplied by.)
                let c = Own::new(CGBitmapContextCreate(data.as_mut_ptr().cast(), w, h, 8, w * 4, space.0, 1))?;
                CGContextSetRGBFillColor(c.0, 1.0, 1.0, 1.0, 1.0);
                CGContextFillRect(c.0, Box4 { x: 0.0, y: 0.0, w: w as f64, h: h as f64 });
                CGContextScaleCTM(c.0, w as f64 / size.x as f64, h as f64 / size.y as f64);
                let all = Box4 { x: 0.0, y: 0.0, w: size.x as f64, h: size.y as f64 };
                CGContextClipToRect(c.0, all);
                CGContextConcatCTM(c.0, CGPDFPageGetDrawingTransform(page, CROP, all, 0, true));
                CGContextDrawPDFPage(c.0, page);
            }
            Some(egui::ColorImage::from_rgba_premultiplied([w, h], &data))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_told_from_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let p = dir.path().join(name);
            std::fs::write(&p, bytes).unwrap();
            text_of(&p, TEXT_MOST)
        };
        assert_eq!(file("a", "\u{feff}one\r\ntwo é".as_bytes()).as_deref(), Some("one\ntwo é"));
        assert_eq!(file("b", b"caf\xe9").as_deref(), Some("café"));
        assert_eq!(file("c", b"solid\0\x01"), None);
        let long = file("d", "é".repeat(TEXT_MOST).as_bytes()).unwrap();
        assert!(long.ends_with("than is shown here.") && long.len() < TEXT_MOST + 100);
        assert!(harmless("a.PDF") && !harmless("a.command") && !harmless("a.html") && !harmless("a"));
    }

    /// A PDF of one page, 200 by 100, its left half red.
    #[test]
    fn a_file_is_opened_under_its_own_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("original");
        std::fs::write(&path, "x").unwrap();
        assert_eq!(called(&path, "original"), path);
        assert_eq!(called(&path, "../a.pdf"), path);
        let named = called(&path, "a.pdf");
        assert_eq!((named.clone(), std::fs::read(&named).unwrap()), (dir.path().join("a.pdf"), b"x".to_vec()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_pdf_is_drawn_the_right_way_up() {
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut at = vec![];
        let draw = "1 0 0 rg 0 50 100 50 re f";
        for (n, o) in ["<</Type/Catalog/Pages 2 0 R>>".into(), "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(), "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents 4 0 R>>".into(), format!("<</Length {}>>stream\n{draw}\nendstream", draw.len())].iter().enumerate() {
            at.push(pdf.len());
            pdf.extend(format!("{} 0 obj{o}endobj\n", n + 1).bytes());
        }
        let xref = pdf.len();
        pdf.extend(b"xref\n0 5\n0000000000 65535 f \n");
        for a in at {
            pdf.extend(format!("{a:010} 00000 n \n").bytes());
        }
        pdf.extend(format!("trailer<</Size 5/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF").bytes());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a page é.pdf");
        std::fs::write(&path, pdf).unwrap();
        type Way = (fn(&Path) -> Option<Vec<egui::Vec2>>, fn(&Path, usize, f32) -> Option<egui::ColorImage>);
        let ways: [Way; 2] = [(page_sizes, draw_page), (portable::page_sizes, portable::draw_page)];
        for (sizes, draw) in ways {
            assert_eq!(sizes(&path), Some(vec![vec2(200.0, 100.0)]));
            let img = draw(&path, 0, 2.0).unwrap();
            assert_eq!(img.resolution(), [400, 200]);
            // (Up is up: the red is in the upper left.)
            let red = |x, y| img[(x, y)].r() > 200 && img[(x, y)].g() < 80;
            assert!(red(50, 50) && !red(50, 150) && !red(300, 50));
            assert_eq!(img[(300, 150)], Color32::WHITE);
            assert!(draw(&path, 1, 2.0).is_none());
        }
        std::fs::write(&path, b"%PDF-1.4 nothing").unwrap();
        for (sizes, _) in ways {
            assert_eq!(sizes(&path), None);
        }
    }
}
