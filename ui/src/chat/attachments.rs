//! Draft files are private snapshots. Keep them alive through delivery to the sidecar.
use super::*;
use base64::prelude::*;
use std::{io::Cursor, process::Command, sync::mpsc};

pub(super) type Key = (u32, Option<u64>);
/// How far the tiles stand in from the composer's edges, and their corners: its own, less that.
const TILE_IN: f32 = 10.;
pub(super) const TILE_R: f32 = BOX_R - TILE_IN;
pub(super) struct Upload {
    dir: tempfile::TempDir,
    preview: bool,
    /// What to tell the agent of it, besides its name: where a screenshot was taken from, what is
    /// known of a part.
    note: Option<String>,
    /// Where a copy of it is kept with the chat (`kept`): none of one too large for that.
    keep: Option<String>,
}

/// Where the files sent with messages are kept, beside the chats: each in a folder named after what
/// is in it, under its own name.
pub(super) const KEPT: &str = ".ploceus/attachments";
/// A larger one is not kept: it is with the agent, and cannot be opened from the chat.
const KEPT_MOST: u64 = 200 << 20;

/// A place under `KEPT` this wrote (a chat's file could hold any path).
pub(super) fn ours(place: &str) -> bool {
    place.split_once('/').is_some_and(|(sha, name)| sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()) && !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':', '\0']))
}

/// Where the file at `path`, called `name`, is to be kept.
fn place(path: &Path, name: &str) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    if f.metadata().ok()?.len() > KEPT_MOST {
        return None;
    }
    let mut sha = sha1_smol::Sha1::new();
    let mut part = vec![0; 1 << 20];
    loop {
        match std::io::Read::read(&mut f, &mut part).ok()? {
            0 => break,
            n => sha.update(&part[..n]),
        }
    }
    let name: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '\0') { '-' } else { c }).collect();
    Some(format!("{}/{name}", sha.digest())).filter(|p| ours(p))
}

/// Keep a copy of `from`, whole or not at all. It is not to be written to: it is what was sent.
fn keep(from: &Path, to: &Path) -> std::io::Result<()> {
    let dir = to.parent().unwrap_or(to);
    if to.is_file() {
        // (Sent again, it is as good as new to `storage::tidy`.)
        let _ = std::fs::File::open(dir).and_then(|d| d.set_modified(std::time::SystemTime::now()));
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let part = tempfile::NamedTempFile::new_in(dir)?;
    std::fs::copy(from, part.path())?;
    let f = part.persist(to)?;
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o444))?;
    drop(f);
    Ok(())
}

pub(super) enum Source {
    File(PathBuf),
    Paste(Arc<egui::ColorImage>),
    Screenshot(super::capture::Shot),
    Part(Box<super::part::Shape>),
}

fn prepare(src: Source) -> Result<Tile, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join("original");
    let (mut note, mut part) = (None, None);
    // (What the agent sees of it, where that is not its own picture.)
    let mut seen = None;
    let (name, img) = match src {
        Source::Screenshot(shot) => {
            let (img, info) = shot.render()?;
            note = Some(info);
            img.save_with_format(&path, image::ImageFormat::Png).map_err(|e| e.to_string())?;
            ("Screenshot.png".into(), Some(image::DynamicImage::ImageRgba8(img)))
        }
        Source::Part(shape) => {
            let (ext, bytes) = crate::export::part_file(&shape.model, &shape.part)?;
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            let pictures = shape.pictures();
            let name = format!("{}.{ext}", shape.part);
            (note, part) = (Some(shape.note), Some(shape.part));
            let clear = pictures.map(|(clear, solid)| {
                seen = Some(image::DynamicImage::ImageRgba8(solid));
                image::DynamicImage::ImageRgba8(clear)
            });
            (name, clear)
        }
        Source::File(file) => {
            if !file.is_file() {
                return Err(format!("Choose a regular file instead of {}", file.display()));
            }
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            std::fs::copy(&file, &path).map_err(|e| format!("Couldn't attach {name} — {e}"))?;
            let img = image::ImageReader::open(&path).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|mut r| {
                let mut limits = image::Limits::default();
                limits.max_alloc = Some(256 << 20);
                r.limits(limits);
                r.decode().ok()
            });
            // (A photo from an iPhone, a scan: a picture too, which the system reads.)
            let img = img.or_else(|| papers::photo(&name).then(|| papers::system_picture(&path, &name)).flatten());
            (name, img)
        }
        Source::Paste(data) => {
            let img = image::RgbaImage::from_fn(data.width() as _, data.height() as _, |x, y| image::Rgba(data[(x as usize, y as usize)].to_srgba_unmultiplied()));
            img.save_with_format(&path, image::ImageFormat::Png).map_err(|e| e.to_string())?;
            ("Pasted image.png".into(), Some(image::DynamicImage::ImageRgba8(img)))
        }
    };
    let mut texture = None;
    if let Some(img) = img {
        texture = Some(Thumbnail::new(img.thumbnail(304, 304).into_rgba8()));
        let img = seen.unwrap_or(img);
        // Bound the vision payload, while preserving the original for the shell.
        let mut png = Cursor::new(Vec::new());
        let small = if img.width().max(img.height()) > 1152 { img.thumbnail(1152, 1152) } else { img };
        small.into_rgba8().write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        std::fs::write(dir.path().join("preview.png"), png.into_inner()).map_err(|e| e.to_string())?;
    }
    // (A part is a picture to look at, whatever file of it goes with the message.)
    let keep = if part.is_some() { place(&dir.path().join("preview.png"), &format!("{name}.png")) } else { place(&path, &name) };
    let upload = Upload { dir, note, preview: texture.is_some(), keep };
    Ok(Tile { part, ..Tile::new(name, upload, texture) })
}

/// Ask for files with the system's own picker (none: it was cancelled).
pub(crate) fn choose_files() -> Result<Vec<PathBuf>, String> {
    let output = if cfg!(target_os="macos") {
        Command::new("osascript").args(["-e", "set names to \"\"\nrepeat with f in (choose file with multiple selections allowed)\nset names to names & POSIX path of f & linefeed\nend repeat\nreturn names"]).output()
    } else if cfg!(windows) {
        Command::new("powershell").args(["-NoProfile","-STA","-Command",r#"Add-Type -AssemblyName System.Windows.Forms; $d=New-Object System.Windows.Forms.OpenFileDialog; $d.Multiselect=$true; if($d.ShowDialog() -eq 'OK'){[Console]::OutputEncoding=[Text.UTF8Encoding]::new(); $d.FileNames}"#]).output()
    } else {
        Command::new("zenity").args(["--file-selection","--multiple","--title=Add files","--separator=\n"]).output()
            .or_else(|_| Command::new("kdialog").args(["--getopenfilename",".","*","--multiple","--separate-output"]).output())
    }.map_err(|_| "Couldn't open a file picker. Drop the files here instead.".to_string())?;
    if !output.status.success() {
        return Ok(vec![]);
    }
    Ok(String::from_utf8(output.stdout).map_err(|e| e.to_string())?.lines().filter(|s| !s.is_empty()).map(PathBuf::from).collect())
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Thumbnail {
    png: String,
    pub(super) size: [u32; 2],
    #[serde(skip)]
    texture: std::sync::OnceLock<Option<egui::TextureHandle>>,
}
impl Thumbnail {
    pub(super) fn new(image: image::RgbaImage) -> Self {
        let mut data = Cursor::new(Vec::new());
        image.write_to(&mut data, image::ImageFormat::Png).expect("encoding an RGBA thumbnail");
        Self { png: BASE64_STANDARD.encode(data.get_ref()), size: [image.width(), image.height()], texture: Default::default() }
    }
    /// Where all of it goes in `room`.
    fn fit(&self, room: Rect) -> Rect {
        let size = vec2(self.size[0].max(1) as f32, self.size[1].max(1) as f32);
        Rect::from_center_size(room.center(), size * (room.width() / size.x).min(room.height() / size.y))
    }
    pub(super) fn paint(&self, p: &Painter, r: Rect, radius: u8) {
        if !p.clip_rect().intersects(r) {
            return;
        }
        let texture = self.texture.get_or_init(|| {
            let bytes = BASE64_STANDARD.decode(&self.png).ok()?;
            let mut reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(304);
            limits.max_image_height = Some(304);
            reader.limits(limits);
            let img = reader.decode().ok()?.into_rgba8();
            let image = egui::ColorImage::from_rgba_unmultiplied([img.width() as _, img.height() as _], &img);
            Some(p.ctx().load_texture("chat preview", image, Default::default()))
        });
        if let Some(tex) = texture {
            let scale = r.aspect_ratio() / tex.aspect_ratio();
            let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(scale.min(1.), scale.recip().min(1.)));
            p.add(egui::epaint::RectShape::filled(r, cr(radius as f32), Color32::WHITE).with_texture(tex.id(), uv));
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Sent {
    pub(super) name: String,
    thumbnail: Option<Thumbnail>,
    // Retain previews from chats saved with the old face picker.
    face: Option<(usize, [u8; 4], String)>,
    /// The part of the design it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    part: Option<String>,
    bytes: u64,
    /// The copy of it, under `KEPT`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) kept: Option<String>,
}
pub(super) struct Tile {
    id: Id,
    name: String,
    upload: Upload,
    /// The part of the design it is.
    part: Option<String>,
    thumbnail: Option<Thumbnail>,
    born: Option<f64>,
    removed: Option<f64>,
}
impl Tile {
    fn new(name: String, upload: Upload, thumbnail: Option<Thumbnail>) -> Self {
        Self { id: Id::unique(agent::uuid()), name, upload, part: None, thumbnail, born: None, removed: None }
    }
}
#[derive(Default)]
pub(super) struct Draft {
    tiles: Vec<Tile>,
    pending: Vec<mpsc::Receiver<Result<Tile, String>>>,
    /// The parts attached, each with the build it was last made from (none yet: still to be made).
    parts: Vec<(String, Option<crate::data::ModelKind>)>,
    scroll: f32,
    reveal: bool,
}
impl Draft {
    pub(super) fn pending(&self) -> bool {
        !self.pending.is_empty() || self.parts.iter().any(|p| p.1.is_none())
    }
    pub(super) fn wants(&self, part: &str) -> bool {
        self.parts.iter().any(|p| p.0 == part)
    }
    pub(super) fn want(&mut self, part: &str) {
        self.parts.push((part.into(), None));
    }
    /// The parts to make, or to make again, from the build `kind`.
    pub(super) fn due(&self, kind: crate::data::ModelKind) -> Vec<String> {
        self.parts.iter().filter(|p| p.1 != Some(kind)).map(|p| p.0.clone()).collect()
    }
    pub(super) fn made(&mut self, part: &str, kind: crate::data::ModelKind) {
        self.parts.iter_mut().filter(|p| p.0 == part).for_each(|p| p.1 = Some(kind));
    }
    /// Take `part` off again. False if it was not there.
    pub(super) fn drop_part(&mut self, part: &str, now: f64) -> bool {
        let had = self.wants(part);
        self.parts.retain(|p| p.0 != part);
        self.tiles.iter_mut().filter(|a| a.removed.is_none() && a.part.as_deref() == Some(part)).for_each(|a| a.removed = Some(now));
        had
    }
    pub(super) fn active(&self) -> impl Iterator<Item = &Tile> {
        self.tiles.iter().filter(|a| a.removed.is_none())
    }
    pub(super) fn load(&mut self, ctx: &egui::Context, sources: Option<Vec<Source>>) {
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.pending.push(rx);
        std::thread::spawn(move || {
            match sources.map(Ok).unwrap_or_else(|| Ok(choose_files()?.into_iter().map(Source::File).collect())) {
                Ok(files) => {
                    for src in files {
                        if tx.send(prepare(src)).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                }
            }
            drop(tx);
            ctx.request_repaint();
        });
    }
    pub(super) fn poll(&mut self, notes: &mut Vec<String>) {
        self.pending.retain(|rx| {
            loop {
                match rx.try_recv() {
                    // (Taken off while it was made.)
                    Ok(Ok(Tile { part: Some(part), .. })) if !self.parts.iter().any(|p| p.0 == part) => {}
                    Ok(Ok(mut tile)) => {
                        // Made again, it takes the place of what it was.
                        if tile.part.is_some()
                            && let Some(was) = self.tiles.iter_mut().find(|a| a.removed.is_none() && a.part == tile.part)
                        {
                            (tile.id, tile.born) = (was.id, was.born);
                            *was = tile;
                            continue;
                        }
                        self.tiles.push(tile);
                        self.reveal = true;
                    }
                    Ok(Err(e)) => notes.push(e),
                    Err(mpsc::TryRecvError::Empty) => return true,
                    Err(mpsc::TryRecvError::Disconnected) => return false,
                }
            }
        });
        // (One that could not be made is not attached.)
        if self.pending.is_empty() {
            let tiles = &self.tiles;
            self.parts.retain(|p| p.1.is_none() || tiles.iter().any(|a| a.removed.is_none() && a.part.as_ref() == Some(&p.0)));
        }
    }
    /// The one clicked, and where it is.
    pub(super) fn strip(&mut self, ui: &mut Ui, r: Rect, now: f64) -> Option<(usize, Rect)> {
        self.tiles.retain(|a| a.removed.is_none_or(|at| now - at < 0.24));
        if r.height() < 1.0 {
            return None;
        }
        let mut clicked = None;
        let t = theme(ui.ctx());
        let clip = r.shrink2(vec2(6., 0.)).intersect(ui.clip_rect());
        let p = ui.painter().with_clip_rect(clip);
        let max = (self.active().count() as f32 * 97. - clip.width()).max(0.);
        if self.reveal {
            self.scroll = max;
            self.reveal = false;
        }
        if ui.rect_contains_pointer(clip) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
        }
        self.scroll = self.scroll.clamp(0., max);
        let off = widgets::tween(ui.ctx(), gid("tray-scroll"), self.scroll, 0.2, widgets::ease);
        let mut x = clip.left() + TILE_IN - 6. - off;
        for (n, a) in self.tiles.iter_mut().enumerate() {
            let enter = played(ui.ctx(), *a.born.get_or_insert(now), 0.24, EASE);
            let opacity = a.removed.map_or(1., |at| 1. - played(ui.ctx(), at, 0.24, EASE));
            let q = (enter * opacity).clamp(0., 1.);
            let size = 88. * (0.78 + 0.22 * q);
            let tile = Rect::from_center_size(pos2(x + 44., r.bottom() - 44.), vec2(size, size));
            x += 97. * opacity;
            let mut tp = p.clone();
            tp.multiply_opacity(q);
            tp.rect_filled(tile, cr(TILE_R), t.bg2);
            let c = tile.center();
            if let Some(tex) = &a.thumbnail {
                if let Some(part) = &a.part {
                    let room = Rect::from_min_max(tile.min + vec2(9., 8.), tile.max - vec2(9., 23.));
                    tex.paint(&tp, tex.fit(room), 0);
                    let at = pos2(c.x, tile.bottom() - 13.);
                    put(&tp, at, Align2::CENTER_CENTER, galley_elide(ui, &crate::model_view::menu::pretty(part), sans(10.5, 560), t.text, size - 13.));
                } else if a.upload.note.is_some() {
                    let dims = vec2(tex.size[0] as f32, tex.size[1] as f32);
                    let fit = dims * ((size - 6.) / dims.max_elem());
                    tex.paint(&tp, Rect::from_center_size(tile.center(), fit), 2);
                } else {
                    tex.paint(&tp, tile, TILE_R as u8);
                }
            } else {
                let ext = Path::new(&a.name).extension().and_then(|s| s.to_str()).unwrap_or("file").to_uppercase();
                paint(&tp, if matches!(ext.as_str(), "STL" | "STEP" | "STP" | "IGES" | "IGS" | "BREP" | "BRP" | "FCSTD" | "PLY" | "AMF" | "DXF" | "OBJ" | "3MF" | "WEAVE") { icons::BOX } else { icons::FILE_TEXT }, c - vec2(0., 13.), 25., t.text2);
                put(&tp, c + vec2(0., 9.), Align2::CENTER_CENTER, galley_elide(ui, &ext, sans(10., 600), t.muted, size - 12.));
                let band = Rect::from_min_max(pos2(tile.left(), tile.bottom() - 22.), tile.max);
                tp.rect_filled(band, corners(false, true, TILE_R as u8), alpha(t.surface, 0.86));
                put(&tp, band.center(), Align2::CENTER_CENTER, galley_elide(ui, &a.name, sans(10.5, 500), t.text, size - 13.));
            }
            tp.rect_stroke(tile, cr(TILE_R), Stroke::new(1., t.line2), StrokeKind::Inside);
            let close = pos2(tile.right() - 15., tile.top() + 15.);
            let hit = Rect::from_center_size(close, vec2(23., 23.)).intersect(clip);
            let mut hover = false;
            if a.removed.is_none() && tile.intersects(clip) {
                let icon = if a.thumbnail.is_some() && a.part.is_none() { CursorIcon::ZoomIn } else { CursorIcon::PointingHand };
                let resp = ui.interact(tile.intersect(clip), a.id, Sense::click()).on_hover_cursor(icon);
                if resp.clicked() {
                    clicked = Some((n, tile));
                }
                resp.on_hover_text(a.part.as_deref().map_or_else(|| a.name.clone(), crate::model_view::menu::pretty));
                if hit.is_positive() {
                    let resp = ui.interact(hit, a.id.with("remove"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Remove");
                    hover = resp.hovered();
                    if resp.clicked() {
                        a.removed = Some(now);
                        self.parts.retain(|p| a.part.as_ref() != Some(&p.0));
                        ui.ctx().request_repaint();
                    }
                }
            }
            tp.circle_filled(close, 10., Color32::from_black_alpha(if hover { 230 } else { 165 }));
            paint(&tp, icons::X, close, 12., Color32::WHITE);
        }
        for (edge, dir, gap) in [(clip.left(), 1., off), (clip.right(), -1., max - off)] {
            if gap <= 0. {
                continue;
            }
            let mut mesh = egui::Mesh::default();
            for (x, opacity) in [(edge, 1.), (edge + dir * gap.min(20.), 0.)] {
                for y in [clip.top(), clip.bottom()] {
                    mesh.colored_vertex(pos2(x, y), alpha(t.surface, opacity));
                }
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(1, 2, 3);
            p.add(mesh);
        }
        clicked
    }
    /// Its files, to look at before they are sent.
    pub(super) fn media(&self) -> Vec<pictures::Media> {
        self.tiles.iter().map(|a| a.upload.media(&a.name, a.part.is_some())).collect()
    }
}

impl Upload {
    fn media(&self, name: &str, part: bool) -> pictures::Media {
        if part { pictures::Media { path: self.dir.path().join("preview.png"), name: format!("{name}.png") } } else { pictures::Media { path: self.dir.path().join("original"), name: name.into() } }
    }
}

impl ChatState {
    pub(super) fn draft_key(&self, design: u32) -> Key {
        (design, self.designs.get(&design).and_then(|d| d.current))
    }
    pub(super) fn tray_height(&self, ui: &Ui, design: u32) -> f32 {
        let show = self.drafts.get(&self.draft_key(design)).is_some_and(|d| d.active().next().is_some());
        widgets::anim(ui, gid(("tray-height", design == IMPORT)), show, 0.24) * (88. + TILE_IN)
    }
    /// What goes with a message of `key`, a copy of each kept in the design's `folder`.
    pub(super) fn take_attachments(&mut self, key: Key, folder: Option<&Path>) -> (Arc<[Sent]>, Vec<Upload>, Vec<serde_json::Value>) {
        let mut display = vec![];
        let mut files = vec![];
        let mut uploads = vec![];
        for tile in self.drafts.remove(&key).unwrap_or_default().tiles.into_iter().filter(|a| a.removed.is_none()) {
            let Tile { upload, thumbnail, part, .. } = tile;
            let bytes = upload.dir.path().join("original").metadata().map(|m| m.len()).unwrap_or(0);
            let kept = upload.keep.clone().zip(folder).and_then(|(place, folder)| {
                let from = upload.dir.path().join(if part.is_some() { "preview.png" } else { "original" });
                keep(&from, &folder.join(KEPT).join(&place)).ok().map(|()| place)
            });
            display.push(Sent { name: tile.name.clone(), thumbnail, face: None, part, bytes, kept });
            files.push(serde_json::json!({
                "name": tile.name, "path": upload.dir.path().join("original"),
                "preview": upload.preview.then(||upload.dir.path().join("preview.png")),
                "note": upload.note,
            }));
            uploads.push(upload);
        }
        // Keep previews together above the file cards, preserving order in each group.
        display.sort_by_key(|a| !a.visual());
        (display.into(), uploads, files)
    }
}

impl Sent {
    /// A file as itself, with no picture of it.
    pub(crate) fn file(path: &Path) -> Sent {
        Sent { name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), thumbnail: None, face: None, part: None, bytes: path.metadata().map_or(0, |m| m.len()), kept: None }
    }
    /// The same, with its picture where it is one.
    pub(crate) fn pictured(path: &Path) -> Sent {
        let img = image::ImageReader::open(path).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|mut r| {
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(256 << 20);
            r.limits(limits);
            r.decode().ok()
        });
        Sent { thumbnail: img.map(|i| Thumbnail::new(i.thumbnail(304, 304).into_rgba8())), ..Sent::file(path) }
    }
    /// The copy of it kept in the design's `folder`, to look at.
    pub(super) fn media(&self, folder: &Path) -> Option<pictures::Media> {
        let kept = self.kept.as_deref().filter(|k| ours(k))?;
        Some(pictures::Media { path: folder.join(KEPT).join(kept), name: kept.split_once('/')?.1.into() })
    }
    /// Whether what is shown of it is a picture of it.
    fn pictured_here(&self) -> bool {
        self.face.is_none() && self.part.is_none() && self.thumbnail.is_some()
    }
    fn visual(&self) -> bool {
        self.face.is_some() || self.thumbnail.is_some()
    }
    fn size(&self, max: f32) -> egui::Vec2 {
        if self.face.is_some() || self.part.is_some() && self.thumbnail.is_some() {
            return vec2(112., 112.);
        }
        if let Some(pic) = &self.thumbnail {
            let aspect = (pic.size[0] as f32 / pic.size[1].max(1) as f32).max(0.01);
            let width = (112. * aspect).min(190.).min(max);
            return vec2(width, width / aspect);
        }
        vec2(172f32.min(max), 54.)
    }

    /// `opens`: a click on it is for something, and true if there was one. `away`: it is elsewhere now.
    fn show(&self, ui: &Ui, r: Rect, id: Id, opens: bool, away: bool) -> bool {
        if !ui.is_rect_visible(r) {
            return false;
        }
        let t = theme(ui.ctx());
        let p = ui.painter();
        // (What is on a card is on the ground of a message, with its edge; a picture fills its own.)
        let picture = self.thumbnail.is_some() && self.part.is_none() && self.face.is_none();
        let mut border = if picture { t.line2 } else { t.line };
        p.rect_filled(r, cr(14.), if picture { t.bg2 } else { t.bg });
        let mut tooltip = &self.name;
        if let Some((n, color, desc)) = &self.face {
            border = Color32::from_rgba_premultiplied(color[0], color[1], color[2], color[3]);
            tooltip = desc;
            if let Some(pic) = &self.thumbnail {
                pic.paint(p, r.shrink(7.).translate(vec2(0., -6.)), 0);
            }
            let badge = r.min + vec2(16., 16.);
            p.circle_filled(badge, 10., border);
            put(p, badge, Align2::CENTER_CENTER, galley(ui, &n.to_string(), sans(11., 650), Color32::WHITE));
            put(p, pos2(r.center().x, r.bottom() - 12.), Align2::CENTER_CENTER, galley_elide(ui, &self.name, sans(11., 550), t.text, r.width() - 16.));
        } else if let Some((part, pic)) = self.part.as_ref().zip(self.thumbnail.as_ref()) {
            pic.paint(p, pic.fit(Rect::from_min_max(r.min + vec2(12., 11.), r.max - vec2(12., 29.))), 0);
            put(p, pos2(r.center().x, r.bottom() - 15.), Align2::CENTER_CENTER, galley_elide(ui, &crate::model_view::menu::pretty(part), sans(11., 560), t.text, r.width() - 16.));
        } else if let Some(pic) = &self.thumbnail {
            if !away {
                pic.paint(p, r, 14);
            }
        } else {
            let ext = Path::new(&self.name).extension().and_then(|s| s.to_str()).unwrap_or("File").to_uppercase();
            let cad = matches!(ext.as_str(), "STL" | "STEP" | "STP" | "IGES" | "IGS" | "BREP" | "BRP" | "FCSTD" | "PLY" | "AMF" | "DXF" | "OBJ" | "3MF" | "WEAVE");
            let color = if cad {
                hex(0x5377d1)
            } else if ext == "PDF" {
                hex(0xd74b4b)
            } else {
                hex(0x7863be)
            };
            let icon = pos2(r.left() + 26., r.center().y);
            p.rect_filled(Rect::from_center_size(icon, vec2(34., 34.)), cr(9.), color);
            paint(p, if cad { icons::BOX } else { icons::FILE_TEXT }, icon, 19., Color32::WHITE);
            let size = if self.bytes < 1024 {
                format!("{} B", self.bytes)
            } else if self.bytes < 1048576 {
                format!("{:.1} KB", self.bytes as f32 / 1024.)
            } else {
                format!("{:.1} MB", self.bytes as f32 / 1048576.)
            };
            let left = icon + vec2(26., 0.);
            put(p, left - vec2(0., 9.), Align2::LEFT_CENTER, galley_elide(ui, &self.name, sans(12.5, 600), t.text, r.width() - 62.));
            put(p, left + vec2(0., 9.), Align2::LEFT_CENTER, galley_elide(ui, &format!("{ext} · {size}"), sans(11., 450), t.muted, r.width() - 62.));
        }
        let resp = ui.interact(r, id, if opens { Sense::click() } else { Sense::hover() });
        let lit = if opens { tb(ui, id.with("hover"), resp.hovered(), 0.18, EASE) } else { 0.0 };
        p.rect_stroke(r, cr(14.), Stroke::new(1., lerp_color(border, t.muted, lit)), StrokeKind::Inside);
        let resp = if opens { resp.on_hover_cursor(if self.pictured_here() { CursorIcon::ZoomIn } else { CursorIcon::PointingHand }) } else { resp };
        resp.on_hover_text(tooltip).clicked()
    }
}

/// Pack previews and file cards into separate rows and align their right edge with the message bubble.
/// A click opens one large.
pub(super) fn sent_rows(st: &mut ChatState, ui: &Ui, items: &[Sent], id: u64, right: f32, y: f32, width: f32) -> f32 {
    let mut clicked = None;
    let shelf = &st.shelf;
    let media: Vec<_> = items.iter().map(|a| a.media(shelf.folder())).collect();
    // (It may be gone: see `storage::tidy`.)
    let how = |n: usize, r: Rect| (media[n].as_ref().is_some_and(|m| m.path.is_file()), media[n].as_ref().is_some_and(|m| shelf.away(&m.path, r)));
    let end = sent_each(ui, &items.iter().collect::<Vec<_>>(), id, right, y, width, how, |n, r, hit| {
        if hit {
            clicked = Some((n, r));
        }
    });
    if let Some((n, r)) = clicked
        && let Some(m) = media[n].clone()
    {
        st.shelf.open(ui.ctx(), m, None, r, 14.0);
    }
    end
}

/// The same, `how` each is (`Sent::show`), by its number and where it is, and what else there is to
/// it, and whether it was clicked.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sent_each(ui: &Ui, items: &[&Sent], id: u64, right: f32, mut y: f32, width: f32, how: impl Fn(usize, Rect) -> (bool, bool), mut each: impl FnMut(usize, Rect, bool)) -> f32 {
    let mut i = 0;
    while i < items.len() {
        let start = i;
        let mut w = 0f32;
        let mut h = 0f32;
        while i < items.len() {
            let s = items[i].size(width);
            let next = w + s.x + if i == start { 0. } else { 8. };
            if i > start && (next > width || items[i].visual() != items[start].visual()) {
                break;
            }
            w = next;
            h = h.max(s.y);
            i += 1;
        }
        let mut x = right - w;
        for (j, item) in items[start..i].iter().enumerate() {
            let s = item.size(width);
            let r = Rect::from_min_size(pos2(x, y + h - s.y), s);
            let (opens, away) = how(start + j, r);
            let hit = item.show(ui, r, gid(("sent", id, start + j)), opens, away);
            each(start + j, r, hit);
            x += s.x + 8.;
        }
        y += h + 8.;
    }
    y - 8.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_draft_round_trips_without_originals() {
        let mut chat = ChatState::default();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("arbitrary.data");
        std::fs::write(&file, b"\x00any data").unwrap();
        let tile = prepare(Source::File(file.clone())).unwrap();
        std::fs::remove_file(&file).unwrap();
        let paste = prepare(Source::Paste(Arc::new(egui::ColorImage::filled([8, 4], Color32::RED)))).unwrap();
        let mut removed = prepare(Source::Paste(Arc::new(egui::ColorImage::filled([8, 4], Color32::BLUE)))).unwrap();
        removed.removed = Some(0.);
        chat.drafts.entry((7, None)).or_default().tiles = vec![tile, paste, removed];
        assert!(chat.take_attachments((7, Some(1)), None).0.is_empty());
        let (items, uploads, files) = chat.take_attachments((7, None), Some(folder.path()));
        assert_eq!(items.len(), 2);
        assert_eq!(files.len(), 2);
        let path = Path::new(files[0]["path"].as_str().unwrap());
        assert_eq!(std::fs::read(path).unwrap(), b"\x00any data");
        let png = image::open(files[1]["preview"].as_str().unwrap()).unwrap();
        assert_eq!((png.width(), png.height()), (8, 4));
        drop(uploads);
        assert!(!path.exists());
        // A copy of each is kept with the chats, under its name.
        let kept: Vec<_> = items.iter().map(|a| a.media(folder.path()).unwrap()).collect();
        assert_eq!((kept[1].name.as_str(), std::fs::read(&kept[1].path).unwrap()), ("arbitrary.data", b"\x00any data".to_vec()));
        assert_eq!(image::open(&kept[0].path).unwrap().width(), 8);
        assert!(!ours("../a") && !ours(&format!("{}/../a", "a".repeat(40))) && !ours(&format!("{}/..", "a".repeat(40))));
        let thread = Thread {
            id: 1,
            title: "Test".into(),
            items: vec![Item::User { id: 2, text: "Test".into(), attachments: items, steer: None }],
            session: None,
            used: Some(1),
            ..Default::default()
        };
        let json = save_json(&[thread]);
        assert!(!json.to_string().contains("any data"));
        assert!(!json.to_string().contains("/original"));
        let loaded = load_json(&json);
        let Item::User { text, attachments, .. } = &loaded[0].items[0] else { panic!() };
        assert_eq!(text, "Test");
        assert_eq!(attachments[1].name, "arbitrary.data");
        assert_eq!(attachments[1].media(folder.path()).as_ref(), Some(&kept[1]));
        let thumb = attachments[0].thumbnail.as_ref().unwrap();
        let img = image::load_from_memory(&BASE64_STANDARD.decode(&thumb.png).unwrap()).unwrap();
        assert_eq!(img.to_rgba8().get_pixel(0, 0).0, [255, 0, 0, 255]);
    }
}
