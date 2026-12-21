//! Headless rendering of Ploceus's pictures.
//!
//! A [`Frame`] is one picture panel, already projected to pixels: the triangles of the parts
//! (screen x, y and depth, their world points for a section cut, and their shaded colour),
//! the exact edges as thick lines, a millimetre grid, reference parts drawn as a see-through
//! ghost, a soft ground shadow, screen-space contact shading and, for silhouettes, inner
//! contours where one surface passes in front of another. [`render`] draws it at its
//! supersampled size and box-filters it down by `ss`.
//!
//! Two backends draw the same frame:
//! - **GPU** (feature `gpu`, on by default): wgpu, offscreen, no window. One device per
//!   process, made on first use; a frame is a handful of render passes and one read-back.
//! - **CPU**: the same passes in plain Rust (threads for the contact shading). Used when
//!   there is no hardware adapter (a software one, llvmpipe or WARP, is slower than this and
//!   only used with `PLOCEUS_RENDER=gpu`), when the GPU fails, or when `PLOCEUS_RENDER=cpu`.
//!
//! The choice is automatic ([`backend`]); `PLOCEUS_RENDER=cpu|gpu` forces one. Both give the
//! same picture to within a few levels of 255 (rasterisation rules at triangle borders and
//! line caps differ slightly), which the tests check.
//!
//! The app (`ui/`, its own workspace on the same wgpu version) can draw frames on the device
//! it already has: [`gpu::Gpu::from_device`].

pub mod cpu;
pub mod outline;
#[cfg(feature = "gpu")]
pub mod gpu;

/// Depth of a pixel nothing covers.
pub const FAR: f64 = f64::INFINITY;

/// A triangle in pixels: `px` is (x, y, depth) at each corner (depth grows away from the
/// viewer, any unit), `world` its corners in the model (for the section cut), `colors` the
/// linear RGB (0..1) at each corner, blended across it (smooth shading).
#[derive(Clone, Copy, Debug)]
pub struct Tri {
    pub px: [[f64; 3]; 3],
    pub world: [[f64; 3]; 3],
    pub colors: [[f32; 3]; 3],
}

impl Tri {
    /// One colour all over.
    pub fn flat(px: [[f64; 3]; 3], world: [[f64; 3]; 3], color: [f32; 3]) -> Tri {
        Tri { px, world, colors: [color; 3] }
    }
}

/// A thick line in pixels, drawn where it is not behind a surface by more than `bias`.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub color: [f32; 3],
    /// Width in (supersampled) pixels.
    pub thick: f64,
    pub bias: f64,
}

/// A one-pixel grid line across the whole frame, under everything else.
#[derive(Clone, Copy, Debug)]
pub struct GridLine {
    /// A column (`true`) or a row.
    pub vertical: bool,
    pub at: usize,
    pub color: [f32; 3],
}

/// A soft shadow on the ground: the parts' footprint (triangles in pixels), blurred three
/// times by a box of `radius`, darkening the background by up to `strength`.
#[derive(Clone, Debug)]
pub struct Shadow {
    pub tris: Vec<[[f64; 2]; 3]>,
    pub radius: usize,
    pub strength: f32,
}

/// The half of the model a section takes away: points whose coordinate `axis` is above `at`
/// (or below, when `above` is false).
#[derive(Clone, Copy, Debug)]
pub struct Clip {
    pub axis: usize,
    pub at: f64,
    pub above: bool,
}

impl Clip {
    pub fn removed(&self, p: [f64; 3]) -> bool {
        let c = p[self.axis];
        if self.above { c > self.at } else { c < self.at }
    }
}

/// One panel, before it is drawn.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    /// Supersampled size in pixels; the result is `w / ss` x `h / ss`.
    pub w: usize,
    pub h: usize,
    pub ss: usize,
    pub background: [f32; 3],
    pub shadow: Option<Shadow>,
    pub grid: Vec<GridLine>,
    pub solid: Vec<Tri>,
    pub solid_lines: Vec<Line>,
    /// Reference parts: drawn on their own, blended over the solid parts where nearer.
    pub ghost: Vec<Tri>,
    pub ghost_alpha: f32,
    /// The ghosts' edges, tested against the nearer of solid and ghost surfaces.
    pub ghost_lines: Vec<Line>,
    pub clip: Option<Clip>,
    /// Screen-space contact shading (creases darken, depth steps get a thin line), with the
    /// frame's pixels per depth unit.
    pub contact: Option<f64>,
    /// Inner contours for a silhouette: where one surface passes in front of another (an ear
    /// in front of a head, a leg in front of the body) a line of this colour is drawn on the
    /// far side of the step, so overlapping shapes stay readable inside a solid fill.
    pub outline: Option<Outline>,
}

/// The inner-contour pass of a silhouette (see [`Frame::outline`]).
#[derive(Clone, Copy, Debug)]
pub struct Outline {
    /// The frame's pixels per depth unit.
    pub scale: f64,
    pub color: [f32; 3],
}

/// A drawn panel: `w x h` linear RGB.
#[derive(Clone, Debug)]
pub struct Rendered {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<[f32; 3]>,
    pub backend: Backend,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Gpu,
    Cpu,
}

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Backend::Gpu => "gpu",
            Backend::Cpu => "cpu",
        }
    }
}

thread_local! {
    static ON: std::cell::Cell<Option<Backend>> = const { std::cell::Cell::new(None) };
}

/// Run `f` with this thread's frames drawn on `backend` (the GPU only if there is one): for
/// comparing the two, and for callers that know better than the automatic choice.
pub fn with_backend<R>(backend: Backend, f: impl FnOnce() -> R) -> R {
    let before = ON.with(|c| c.replace(Some(backend)));
    let r = f();
    ON.with(|c| c.set(before));
    r
}

/// Which backend [`render`] uses: the GPU when an adapter was found (and `PLOCEUS_RENDER` is not
/// `cpu`), else the CPU.
pub fn backend() -> Backend {
    match ON.with(|c| c.get()) {
        Some(Backend::Cpu) => return Backend::Cpu,
        Some(Backend::Gpu) => {
            #[cfg(feature = "gpu")]
            if gpu::shared().is_some() {
                return Backend::Gpu;
            }
            return Backend::Cpu;
        }
        None => {}
    }
    #[cfg(feature = "gpu")]
    if forced() != Some(Backend::Cpu) && gpu::shared().is_some() {
        return Backend::Gpu;
    }
    Backend::Cpu
}

/// The GPU adapter in use, as "name (backend, type)", if any.
pub fn adapter() -> Option<String> {
    #[cfg(feature = "gpu")]
    if forced() != Some(Backend::Cpu) {
        return gpu::shared().map(|g| g.describe());
    }
    None
}

/// Start making the GPU device on another thread (it takes tens of milliseconds, mostly
/// driver start-up), so it is ready by the time the first frame is drawn. Call it before
/// slow work that comes first, like building the model.
pub fn warm_up() {
    #[cfg(feature = "gpu")]
    if forced() != Some(Backend::Cpu) {
        std::thread::spawn(|| {
            let _ = gpu::shared();
        });
    }
}

pub(crate) fn forced() -> Option<Backend> {
    match std::env::var("PLOCEUS_RENDER").ok()?.to_ascii_lowercase().as_str() {
        "cpu" => Some(Backend::Cpu),
        "gpu" => Some(Backend::Gpu),
        _ => None,
    }
}

/// Draw one frame on the chosen backend (falling back to the CPU if the GPU fails).
pub fn render(frame: &Frame) -> Rendered {
    render_all(std::slice::from_ref(frame)).pop().unwrap()
}

thread_local! {
    static USED: std::cell::Cell<Option<Backend>> = const { std::cell::Cell::new(None) };
}

/// The backend that actually drew this thread's last frames (the CPU when the GPU was chosen
/// but failed), if it has drawn any.
pub fn last_used() -> Option<Backend> {
    USED.with(|c| c.get())
}

/// Draw several frames; on the GPU they go in one submission with one wait.
pub fn render_all(frames: &[Frame]) -> Vec<Rendered> {
    let out = draw_all(frames);
    if let Some(r) = out.first() {
        USED.with(|c| c.set(Some(r.backend)));
    }
    out
}

fn draw_all(frames: &[Frame]) -> Vec<Rendered> {
    #[cfg(feature = "gpu")]
    if backend() == Backend::Gpu
        && let Some(g) = gpu::shared()
    {
        match g.render_all(frames) {
            Ok(out) => return out,
            Err(e) => eprintln!("note: GPU render failed ({e}); drawing on the CPU"),
        }
    }
    // On the CPU the frames are drawn side by side, one thread each.
    if frames.len() == 1 {
        return vec![cpu::render(&frames[0])];
    }
    std::thread::scope(|sc| {
        let handles: Vec<_> = frames.iter().map(|f| sc.spawn(move || cpu::render(f))).collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    })
}
