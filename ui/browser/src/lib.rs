//! ploceus-browser: the agent's research browser. One Chromium (CEF) page drawn
//! offscreen, driven by the app over stdin/stdout (see `proto.rs`).
//!
//! It is a real browser on purpose. Sites that check for bots look at whether
//! the network stack, the JavaScript engine and the input are a real Chrome's,
//! and whether automation is switched on. So: Chromium's own network stack and
//! a persistent profile (cookies survive restarts), no DevTools protocol and no
//! automation switches, and clicks and keys sent as input events through the
//! same path as a user's. Page scripts run in the renderer through V8, like
//! Electron's `executeJavaScript` did in the old app.
//!
//! The same executable is Chromium's renderer, GPU and utility process: CEF
//! starts it again with `--type=...`.
//!
//! Chromium's sandbox confines those other processes (renderers above all) so a
//! hostile page cannot reach the user's files:
//! - Linux: Chromium's namespace sandbox, nothing extra needed.
//! - Windows: CEF's `bootstrap.exe`, renamed `ploceus_browser.exe`, loads this
//!   crate built as `ploceus_browser.dll` and calls [`RunWinMain`] with the
//!   sandbox it set up. Setup puts the two together (`browser_setup.rs`).
//! - macOS: each helper process loads `libcef_sandbox.dylib` from the framework
//!   and enters the sandbox before anything else ([`run_browser`]).
//!
//! `main.rs` is the plain executable (Linux and macOS, and Windows without the
//! sandbox).

mod blocker;
#[cfg(target_os = "macos")]
mod mac;
mod proto;
mod shm;

use cef::*;
use proto::{Cmd, Event, PageState};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock, mpsc};

// ------------------------------------------------------------------ output

static OUT: OnceLock<Mutex<mpsc::Sender<Event>>> = OnceLock::new();

/// Send an event to the app. Callable from any thread.
fn emit(ev: Event) {
    if let Some(tx) = OUT.get() {
        let _ = tx.lock().unwrap().send(ev);
    }
}

fn log(msg: impl Into<String>) {
    emit(Event::Log { msg: msg.into() });
}

/// The native cursor `on_cursor_change` passes (unused: the app draws its own).
#[cfg(windows)]
type CursorHandle = cef::CursorHandle;
#[cfg(target_os = "macos")]
type CursorHandle = *mut u8;
#[cfg(target_os = "linux")]
type CursorHandle = std::os::raw::c_ulong;

// ------------------------------------------------------------------ UI-thread state

/// The view size in points and the pixel scale. Read by CEF while painting, so
/// kept apart from `UI` (no borrow is ever held across a CEF call).
#[derive(Clone, Copy)]
struct View {
    w: u32,
    h: u32,
    scale: f32,
}

#[derive(Default)]
struct UiState {
    state: PageState,
    sent: Option<PageState>,
    cursor: String,
    /// The last painted page, BGRA, and its size in pixels.
    page: Vec<u8>,
    page_w: u32,
    page_h: u32,
    /// An open `<select>` list or other popup: where (points) and its pixels.
    popup_rect: Option<Rect>,
    popup: Option<(Vec<u8>, u32, u32)>,
    /// Commands that arrived before the page existed.
    pending: Vec<Cmd>,
    fetches: HashMap<u64, Urlrequest>,
    composite: Vec<u8>,
}

thread_local! {
    static VIEW: Cell<View> = const { Cell::new(View { w: 1280, h: 860, scale: 1.0 }) };
    static UI: RefCell<UiState> = RefCell::new(UiState::default());
    static BROWSER: RefCell<Option<Browser>> = const { RefCell::new(None) };
    static SHM: RefCell<Option<shm::FrameFile>> = const { RefCell::new(None) };
}

fn browser() -> Option<Browser> {
    BROWSER.with_borrow(|b| b.clone())
}

fn host() -> Option<BrowserHost> {
    browser().and_then(|b| b.host())
}

fn cef_str(s: &str) -> CefString {
    CefString::from(s)
}

fn to_string(s: &CefStringUserfree) -> String {
    CefString::from(s).to_string()
}

/// A state change for the app; sent only if something changed.
fn update_state(f: impl FnOnce(&mut PageState)) {
    let ev = UI.with_borrow_mut(|ui| {
        f(&mut ui.state);
        ui.state.blocked = blocker::blocked();
        ui.state.adblock = blocker::enabled();
        if ui.sent.as_ref() == Some(&ui.state) {
            return None;
        }
        ui.sent = Some(ui.state.clone());
        Some(Event::State(ui.state.clone()))
    });
    if let Some(ev) = ev {
        emit(ev);
    }
}

/// Run `f` on the CEF UI thread.
fn on_ui(f: impl FnOnce() + Send + 'static) {
    let mut task = OnceTask::new(Arc::new(Mutex::new(Some(Box::new(f)))));
    post_task(ThreadId::UI, Some(&mut task));
}

type Once = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

wrap_task! {
    struct OnceTask {
        f: Once,
    }

    impl Task {
        fn execute(&self) {
            if let Some(f) = self.f.lock().unwrap().take() {
                f();
            }
        }
    }
}

// ------------------------------------------------------------------ painting

/// The page with any open popup drawn over it, into the frame file.
fn present() {
    let View { scale, .. } = VIEW.get();
    UI.with_borrow_mut(|ui| {
        let (w, h) = (ui.page_w, ui.page_h);
        if w == 0 || h == 0 {
            return;
        }
        let pixels: &[u8] = match (&ui.popup, ui.popup_rect.clone()) {
            (Some((pop, pw, ph)), Some(r)) => {
                let mut out = std::mem::take(&mut ui.composite);
                out.clear();
                out.extend_from_slice(&ui.page);
                let x0 = (r.x as f32 * scale).round() as i64;
                let y0 = (r.y as f32 * scale).round() as i64;
                for row in 0..*ph as i64 {
                    let y = y0 + row;
                    if y < 0 || y >= h as i64 {
                        continue;
                    }
                    let a = x0.max(0);
                    let b = (x0 + *pw as i64).min(w as i64);
                    if b <= a {
                        continue;
                    }
                    let src = ((row * *pw as i64 + (a - x0)) * 4) as usize;
                    let dst = ((y * w as i64 + a) * 4) as usize;
                    let n = ((b - a) * 4) as usize;
                    out[dst..dst + n].copy_from_slice(&pop[src..src + n]);
                }
                ui.composite = out;
                &ui.composite
            }
            _ => &ui.page,
        };
        SHM.with_borrow_mut(|f| {
            let f = f.get_or_insert_with(shm::FrameFile::new);
            match f.write(w, h, scale, pixels) {
                Ok(seq) => emit(Event::Frame { path: f.path().to_string_lossy().into_owned(), seq }),
                Err(e) => log(format!("frame file: {e}")),
            }
        });
    });
}

wrap_render_handler! {
    struct Painter;

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                let v = VIEW.get();
                rect.x = 0;
                rect.y = 0;
                rect.width = v.w.max(1) as _;
                rect.height = v.h.max(1) as _;
            }
        }

        fn screen_info(&self, _browser: Option<&mut Browser>, info: Option<&mut ScreenInfo>) -> std::os::raw::c_int {
            let Some(info) = info else { return 0 };
            let v = VIEW.get();
            info.device_scale_factor = v.scale;
            let r = Rect { x: 0, y: 0, width: v.w.max(1) as _, height: v.h.max(1) as _ };
            info.rect = r.clone();
            info.available_rect = r;
            info.depth = 24;
            info.depth_per_component = 8;
            1
        }

        fn on_popup_show(&self, _browser: Option<&mut Browser>, show: std::os::raw::c_int) {
            if show == 0 {
                UI.with_borrow_mut(|ui| {
                    ui.popup = None;
                    ui.popup_rect = None;
                });
                present();
            }
        }

        fn on_popup_size(&self, _browser: Option<&mut Browser>, rect: Option<&Rect>) {
            if let Some(r) = rect {
                let r = r.clone();
                UI.with_borrow_mut(|ui| ui.popup_rect = Some(r));
            }
        }

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: std::os::raw::c_int,
            height: std::os::raw::c_int,
        ) {
            if buffer.is_null() || width <= 0 || height <= 0 {
                return;
            }
            let (w, h) = (width as u32, height as u32);
            let src = unsafe { std::slice::from_raw_parts(buffer, (w * h * 4) as usize) };
            UI.with_borrow_mut(|ui| {
                if type_ == PaintElementType::POPUP {
                    ui.popup = Some((src.to_vec(), w, h));
                } else {
                    ui.page.clear();
                    ui.page.extend_from_slice(src);
                    ui.page_w = w;
                    ui.page_h = h;
                }
            });
            present();
        }
    }
}

// ------------------------------------------------------------------ the page's handlers

wrap_display_handler! {
    struct Display;

    impl DisplayHandler {
        fn on_address_change(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if frame.is_some_and(|f| f.is_main() == 1) {
                let url = url.map(|u| u.to_string()).unwrap_or_default();
                blocker::set_page(&url);
                update_state(|s| s.url = url);
            }
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title = title.map(|t| t.to_string()).unwrap_or_default();
            update_state(|s| s.title = title);
        }

        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: CursorHandle,
            type_: CursorType,
            _custom_cursor_info: Option<&CursorInfo>,
        ) -> std::os::raw::c_int {
            let kind = cursor_name(type_).to_string();
            let changed = UI.with_borrow_mut(|ui| {
                let changed = ui.cursor != kind;
                ui.cursor = kind.clone();
                changed
            });
            if changed {
                emit(Event::Cursor { kind });
            }
            1
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            _message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: std::os::raw::c_int,
        ) -> std::os::raw::c_int {
            1 // keep page console noise out of the log
        }
    }
}

fn cursor_name(t: CursorType) -> &'static str {
    match t {
        CursorType::HAND => "pointer",
        CursorType::IBEAM | CursorType::VERTICALTEXT => "text",
        CursorType::CROSS => "crosshair",
        CursorType::WAIT => "wait",
        CursorType::PROGRESS => "progress",
        CursorType::HELP => "help",
        CursorType::MOVE => "move",
        CursorType::GRAB => "grab",
        CursorType::GRABBING => "grabbing",
        CursorType::NOTALLOWED | CursorType::NODROP => "not-allowed",
        CursorType::EASTWESTRESIZE | CursorType::EASTRESIZE | CursorType::WESTRESIZE | CursorType::COLUMNRESIZE => "ew-resize",
        CursorType::NORTHSOUTHRESIZE | CursorType::NORTHRESIZE | CursorType::SOUTHRESIZE | CursorType::ROWRESIZE => "ns-resize",
        CursorType::NORTHEASTSOUTHWESTRESIZE | CursorType::NORTHEASTRESIZE | CursorType::SOUTHWESTRESIZE => "nesw-resize",
        CursorType::NORTHWESTSOUTHEASTRESIZE | CursorType::NORTHWESTRESIZE | CursorType::SOUTHEASTRESIZE => "nwse-resize",
        CursorType::ZOOMIN => "zoom-in",
        CursorType::ZOOMOUT => "zoom-out",
        CursorType::NONE => "none",
        _ => "default",
    }
}

wrap_load_handler! {
    struct Loads;

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            _browser: Option<&mut Browser>,
            is_loading: std::os::raw::c_int,
            can_go_back: std::os::raw::c_int,
            can_go_forward: std::os::raw::c_int,
        ) {
            update_state(|s| {
                s.loading = is_loading == 1;
                s.can_back = can_go_back == 1;
                s.can_forward = can_go_forward == 1;
            });
        }

        fn on_load_start(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _transition_type: TransitionType) {
            if frame.is_some_and(|f| f.is_main() == 1) {
                blocker::reset_count();
                update_state(|s| {
                    s.status = 0;
                    s.error.clear();
                });
            }
        }

        fn on_load_end(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, http_status_code: std::os::raw::c_int) {
            if frame.is_some_and(|f| f.is_main() == 1) {
                update_state(|s| s.status = http_status_code);
            }
        }

        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            error_text: Option<&CefString>,
            _failed_url: Option<&CefString>,
        ) {
            // ERR_ABORTED: a navigation replaced by another, or a download.
            if error_code == Errorcode::ABORTED || !frame.is_some_and(|f| f.is_main() == 1) {
                return;
            }
            let text = error_text.map(|t| t.to_string()).unwrap_or_default();
            update_state(|s| s.error = text);
        }
    }
}

wrap_life_span_handler! {
    struct Life;

    impl LifeSpanHandler {
        /// Popups open in the same page, so the agent never loses track of it.
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut std::os::raw::c_int>,
        ) -> std::os::raw::c_int {
            if let (Some(b), Some(url)) = (browser, target_url)
                && let Some(f) = b.main_frame()
            {
                f.load_url(Some(url));
            }
            1
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            BROWSER.with_borrow_mut(|b| *b = None);
            quit_message_loop();
        }
    }
}

wrap_jsdialog_handler! {
    struct Dialogs;

    impl JsdialogHandler {
        /// alert/confirm/prompt: nobody is there to answer, so they are dismissed.
        fn on_jsdialog(
            &self,
            _browser: Option<&mut Browser>,
            _origin_url: Option<&CefString>,
            _dialog_type: JsdialogType,
            _message_text: Option<&CefString>,
            _default_prompt_text: Option<&CefString>,
            _callback: Option<&mut JsdialogCallback>,
            suppress_message: Option<&mut std::os::raw::c_int>,
        ) -> std::os::raw::c_int {
            if let Some(s) = suppress_message {
                *s = 1;
            }
            0
        }

        /// "Leave site?": always leave.
        fn on_before_unload_dialog(
            &self,
            _browser: Option<&mut Browser>,
            _message_text: Option<&CefString>,
            _is_reload: std::os::raw::c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> std::os::raw::c_int {
            if let Some(cb) = callback {
                cb.cont(1, None);
            }
            1
        }
    }
}

wrap_request_handler! {
    struct Requests;

    impl RequestHandler {
        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: std::os::raw::c_int,
            _is_download: std::os::raw::c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            Some(Blocker::new())
        }
    }
}

wrap_resource_request_handler! {
    struct Blocker;

    impl ResourceRequestHandler {
        /// The ad and tracker blocker. Runs on Chromium's IO thread.
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let Some(r) = request else { return ReturnValue::CONTINUE };
            let kind = match r.resource_type() {
                ResourceType::MAIN_FRAME => return ReturnValue::CONTINUE,
                ResourceType::SUB_FRAME => "subdocument",
                ResourceType::STYLESHEET => "stylesheet",
                ResourceType::SCRIPT => "script",
                ResourceType::IMAGE | ResourceType::FAVICON => "image",
                ResourceType::FONT_RESOURCE => "font",
                ResourceType::OBJECT | ResourceType::PLUGIN_RESOURCE => "object",
                ResourceType::MEDIA => "media",
                ResourceType::XHR => "xmlhttprequest",
                ResourceType::PING => "ping",
                ResourceType::CSP_REPORT => "csp_report",
                _ => "other",
            };
            let url = to_string(&r.url());
            if blocker::should_block(&url, kind) {
                on_ui(|| update_state(|_| {}));
                ReturnValue::CANCEL
            } else {
                ReturnValue::CONTINUE
            }
        }
    }
}

wrap_client! {
    struct PageClient;

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(Painter::new())
        }
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(Display::new())
        }
        fn load_handler(&self) -> Option<LoadHandler> {
            Some(Loads::new())
        }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(Life::new())
        }
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(Dialogs::new())
        }
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(Requests::new())
        }

        /// Script results coming back from the renderer.
        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> std::os::raw::c_int {
            let Some(msg) = message else { return 0 };
            if to_string(&msg.name()) != EVAL_REPLY {
                return 0;
            }
            let Some(args) = msg.argument_list() else { return 0 };
            let id = to_string(&args.string(0)).parse().unwrap_or(0);
            emit(Event::Eval { id, ok: args.bool(1) == 1, value: to_string(&args.string(2)) });
            1
        }
    }
}

// ------------------------------------------------------------------ scripts in the renderer

const EVAL: &str = "ploceus-eval";
const EVAL_REPLY: &str = "ploceus-eval-reply";

wrap_render_process_handler! {
    struct Renderer;

    impl RenderProcessHandler {
        /// Evaluate the app's script in the page's main world and send back its
        /// value as JSON.
        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> std::os::raw::c_int {
            let (Some(frame), Some(msg)) = (frame, message) else { return 0 };
            if to_string(&msg.name()) != EVAL {
                return 0;
            }
            let Some(args) = msg.argument_list() else { return 0 };
            let id = to_string(&args.string(0));
            let code = to_string(&args.string(1));
            let (ok, value) = match frame.v8_context() {
                Some(ctx) if ctx.enter() == 1 => {
                    let wrapped = format!("(() => {{ const v = ({code}\n); return v === undefined ? 'null' : JSON.stringify(v); }})()");
                    let mut ret = None;
                    let mut exc = None;
                    let done = ctx.eval(Some(&cef_str(&wrapped)), Some(&cef_str("")), 0, Some(&mut ret), Some(&mut exc)) == 1;
                    let out = match (done, ret, exc) {
                        (true, Some(v), _) if v.is_string() == 1 => (true, to_string(&v.string_value())),
                        (true, _, _) => (true, "null".to_string()),
                        (false, _, Some(e)) => (false, to_string(&e.message())),
                        (false, _, None) => (false, "script failed".to_string()),
                    };
                    ctx.exit();
                    out
                }
                _ => (false, "the page has no script context".to_string()),
            };
            if let Some(mut reply) = process_message_create(Some(&cef_str(EVAL_REPLY)))
                && let Some(out) = reply.argument_list()
            {
                out.set_string(0, Some(&cef_str(&id)));
                out.set_bool(1, ok as _);
                out.set_string(2, Some(&cef_str(&value)));
                frame.send_process_message(ProcessId::BROWSER, Some(&mut reply));
            }
            1
        }
    }
}

// ------------------------------------------------------------------ downloads

wrap_urlrequest_client! {
    struct Fetcher {
        id: u64,
        max: u64,
        file: Arc<Mutex<Option<std::fs::File>>>,
        bytes: Arc<std::sync::atomic::AtomicU64>,
        error: Arc<Mutex<String>>,
    }

    impl UrlrequestClient {
        fn on_download_data(&self, request: Option<&mut Urlrequest>, data: *const u8, data_length: usize) {
            if data.is_null() {
                return;
            }
            let total = self.bytes.fetch_add(data_length as u64, Ordering::Relaxed) + data_length as u64;
            if total > self.max {
                *self.error.lock().unwrap() = format!("larger than {} MB", self.max / 1_000_000);
                if let Some(r) = request {
                    r.cancel();
                }
                return;
            }
            let chunk = unsafe { std::slice::from_raw_parts(data, data_length) };
            if let Some(f) = self.file.lock().unwrap().as_mut()
                && let Err(e) = f.write_all(chunk)
            {
                *self.error.lock().unwrap() = e.to_string();
            }
        }

        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            self.file.lock().unwrap().take();
            let id = self.id;
            let mut error = self.error.lock().unwrap().clone();
            let (mut status, mut mime) = (0, String::new());
            if let Some(r) = request {
                if let Some(resp) = r.response() {
                    status = resp.status();
                    mime = to_string(&resp.mime_type());
                }
                if r.request_status() != UrlrequestStatus::SUCCESS && error.is_empty() {
                    error = format!("network error {:?}", r.request_error());
                }
            }
            let ok = error.is_empty() && (200..300).contains(&status);
            if error.is_empty() && !ok {
                error = format!("HTTP {status}");
            }
            UI.with_borrow_mut(|ui| ui.fetches.remove(&id));
            emit(Event::Fetch { id, ok, status, mime, bytes: self.bytes.load(Ordering::Relaxed), error });
        }
    }
}

fn fetch(id: u64, url: &str, referer: &str, path: &str, max: u64) {
    let fail = |error: String| emit(Event::Fetch { id, ok: false, status: 0, mime: String::new(), bytes: 0, error });
    let file = match std::fs::File::create(path) {
        Ok(f) => f,
        Err(e) => return fail(e.to_string()),
    };
    let Some(mut req) = request_create() else { return fail("could not make a request".into()) };
    req.set_url(Some(&cef_str(url)));
    req.set_method(Some(&cef_str("GET")));
    if !referer.is_empty() {
        req.set_referrer(Some(&cef_str(referer)), ReferrerPolicy::default());
    }
    // Send the profile's cookies, as the page itself would.
    req.set_flags(sys::cef_urlrequest_flags_t::UR_FLAG_ALLOW_STORED_CREDENTIALS.0 as _);
    let mut client = Fetcher::new(id, max, Arc::new(Mutex::new(Some(file))), Arc::default(), Arc::default());
    let mut ctx = browser().and_then(|b| b.host()).and_then(|h| h.request_context());
    match urlrequest_create(Some(&mut req), Some(&mut client), ctx.as_mut()) {
        Some(r) => {
            UI.with_borrow_mut(|ui| ui.fetches.insert(id, r));
        }
        None => fail("could not start the download".into()),
    }
}

// ------------------------------------------------------------------ commands

fn run(cmd: Cmd) {
    let Some(b) = browser() else {
        UI.with_borrow_mut(|ui| ui.pending.push(cmd));
        return;
    };
    let Some(host) = b.host() else { return };
    let mouse = |x: i32, y: i32, mods: u32| MouseEvent { x, y, modifiers: mods };
    match cmd {
        Cmd::Open { url } => {
            if let Some(f) = b.main_frame() {
                f.load_url(Some(&cef_str(&url)));
            }
        }
        Cmd::Nav { action } => match action {
            proto::Nav::Back => b.go_back(),
            proto::Nav::Forward => b.go_forward(),
            proto::Nav::Reload => b.reload(),
            proto::Nav::Stop => b.stop_load(),
        },
        Cmd::Resize { w, h, scale } => {
            let old = VIEW.get();
            VIEW.set(View { w: w.max(1), h: h.max(1), scale: scale.max(0.5) });
            if (old.scale - scale).abs() > f32::EPSILON {
                host.notify_screen_info_changed();
            }
            host.was_resized();
        }
        Cmd::Show { visible } => host.was_hidden((!visible) as _),
        Cmd::Focus { on } => host.set_focus(on as _),
        Cmd::Mouse { kind, x, y, button, clicks, mods, dx, dy } => {
            let ev = mouse(x, y, mods);
            let btn = match button {
                proto::Button::Left => MouseButtonType::LEFT,
                proto::Button::Middle => MouseButtonType::MIDDLE,
                proto::Button::Right => MouseButtonType::RIGHT,
            };
            match kind {
                proto::MouseKind::Move => host.send_mouse_move_event(Some(&ev), 0),
                proto::MouseKind::Leave => host.send_mouse_move_event(Some(&ev), 1),
                proto::MouseKind::Down => host.send_mouse_click_event(Some(&ev), btn, 0, clicks.max(1)),
                proto::MouseKind::Up => host.send_mouse_click_event(Some(&ev), btn, 1, clicks.max(1)),
                proto::MouseKind::Wheel => host.send_mouse_wheel_event(Some(&ev), dx, dy),
            }
        }
        Cmd::Key { kind, vk, native, ch, mods } => {
            let ev = KeyEvent {
                size: std::mem::size_of::<KeyEvent>(),
                type_: match kind {
                    proto::KeyKind::Down => KeyEventType::RAWKEYDOWN,
                    proto::KeyKind::Up => KeyEventType::KEYUP,
                    proto::KeyKind::Char => KeyEventType::CHAR,
                },
                modifiers: mods,
                windows_key_code: vk,
                native_key_code: native,
                is_system_key: 0,
                character: ch,
                unmodified_character: ch,
                focus_on_editable_field: 0,
            };
            host.send_key_event(Some(&ev));
        }
        Cmd::Text { text } => host.ime_commit_text(Some(&cef_str(&text)), None, 0),
        Cmd::Eval { id, code } => {
            let sent = b.main_frame().is_some_and(|f| {
                let Some(mut msg) = process_message_create(Some(&cef_str(EVAL))) else { return false };
                let Some(args) = msg.argument_list() else { return false };
                args.set_string(0, Some(&cef_str(&id.to_string())));
                args.set_string(1, Some(&cef_str(&code)));
                f.send_process_message(ProcessId::RENDERER, Some(&mut msg));
                true
            });
            if !sent {
                emit(Event::Eval { id, ok: false, value: "no page".into() });
            }
        }
        Cmd::Fetch { id, url, referer, path, max } => fetch(id, &url, &referer, &path, max),
        Cmd::Adblock { on } => {
            blocker::set_enabled(on);
            update_state(|_| {});
        }
        Cmd::Quit => host.close_browser(1),
    }
}

fn create_page() {
    let window = WindowInfo { windowless_rendering_enabled: 1, runtime_style: RuntimeStyle::ALLOY, ..Default::default() };
    let settings = BrowserSettings { windowless_frame_rate: 60, background_color: 0xFFFF_FFFF, ..Default::default() };
    let mut client = PageClient::new();
    let b = browser_host_create_browser_sync(Some(&window), Some(&mut client), Some(&cef_str("about:blank")), Some(&settings), None, None);
    let Some(b) = b else {
        log("could not create the page");
        quit_message_loop();
        return;
    };
    BROWSER.with_borrow_mut(|slot| *slot = Some(b));
    update_state(|s| s.adblock = blocker::enabled());
    emit(Event::Ready { cef: proto::CEF_VERSION.into() });
    for cmd in UI.with_borrow_mut(|ui| std::mem::take(&mut ui.pending)) {
        run(cmd);
    }
}

// ------------------------------------------------------------------ app

wrap_browser_process_handler! {
    struct BrowserProcess;

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            create_page();
        }
    }
}

wrap_app! {
    struct PloceusApp;

    impl App {
        fn on_before_command_line_processing(&self, process_type: Option<&CefString>, command_line: Option<&mut CommandLine>) {
            // Only the main process: switches here are passed on to the others.
            let (None, Some(cl)) = (process_type.filter(|t| !t.to_string().is_empty()), command_line) else { return };
            // Keep Chromium away from the OS keychain (it would prompt for a password).
            #[cfg(target_os = "linux")]
            cl.append_switch_with_value(Some(&cef_str("password-store")), Some(&cef_str("basic")));
            #[cfg(target_os = "macos")]
            cl.append_switch(Some(&cef_str("use-mock-keychain")));
            cl.append_switch(Some(&cef_str("hide-crash-restore-bubble")));
            cl.append_switch(Some(&cef_str("noerrdialogs")));
            // Wayland's backend ignores the scale `screen_info` reports, so
            // pages render through X11 (XWayland on Wayland desktops, which also
            // carries the clipboard) or, with no display at all, headless. Both
            // keep the real GPU.
            #[cfg(target_os = "linux")]
            {
                let x11 = std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty());
                cl.append_switch_with_value(Some(&cef_str("ozone-platform")), Some(&cef_str(if x11 { "x11" } else { "headless" })));
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(BrowserProcess::new())
        }

        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(Renderer::new())
        }
    }
}

/// Commands from the app, posted to the UI thread in order. When the app goes
/// away (stdin closes), the browser closes too.
fn read_commands() {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Cmd>(&line) {
            Ok(cmd) => on_ui(move || run(cmd)),
            Err(e) => log(format!("bad command: {e}")),
        }
    }
    on_ui(|| match host() {
        Some(h) => h.close_browser(1),
        None => quit_message_loop(),
    });
}

/// Windows, under `bootstrap.exe` (see the top of this file).
#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn RunWinMain(_instance: sys::HINSTANCE, _command_line: *const u16, _show: i32, sandbox_info: *mut u8, _version: *mut std::ffi::c_void) -> i32 {
    run_browser(sandbox_info)
}

/// Runs any of the browser's processes; returns the exit code. `sandbox_info`
/// is Windows' sandbox from `bootstrap.exe`, null elsewhere (or for no sandbox).
pub fn run_browser(sandbox_info: *mut u8) -> i32 {
    let _ = sandbox_info;
    // Before any other CEF call: the sandbox and the framework (macOS), then the
    // API version.
    let is_main = !std::env::args().any(|a| a.starts_with("--type="));
    #[cfg(target_os = "macos")]
    let _sandbox = (!is_main && mac::sandboxed()).then(|| {
        let mut sandbox = cef::sandbox::Sandbox::new();
        sandbox.initialize(cef::args::Args::new().as_main_args());
        sandbox
    });
    #[cfg(target_os = "macos")]
    let _library = {
        let loader = library_loader::LibraryLoader::new(&std::env::current_exe().unwrap(), !is_main);
        if !loader.load() {
            eprintln!("ploceus-browser: could not load the Chromium framework");
            return 1;
        }
        loader
    };
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = cef::args::Args::new();

    // The first view size, before `execute_process`: the command line
    // (`on_before_command_line_processing`) takes its scale.
    if let Ok(size) = std::env::var(proto::ENV_SIZE) {
        let v: Vec<f32> = size.split(',').filter_map(|s| s.trim().parse().ok()).collect();
        if let [w, h, scale] = v[..] {
            VIEW.set(View { w: w as u32, h: h as u32, scale });
        }
    }
    let mut app = PloceusApp::new();
    let code = execute_process(Some(args.as_main_args()), Some(&mut app), sandbox_info);
    if !is_main {
        return code;
    }

    #[cfg(target_os = "macos")]
    mac::init_application();

    // Events go out on their own thread, so CEF's threads never wait on the pipe.
    let (tx, rx) = mpsc::channel::<Event>();
    let _ = OUT.set(Mutex::new(tx));
    std::thread::spawn(move || {
        let mut out = std::io::BufWriter::new(std::io::stdout().lock());
        let put = |ev: Event, out: &mut std::io::BufWriter<std::io::StdoutLock>| {
            let mut line = serde_json::to_string(&ev).unwrap_or_default();
            line.push('\n');
            out.write_all(line.as_bytes())
        };
        while let Ok(ev) = rx.recv() {
            if put(ev, &mut out).is_err() {
                break;
            }
            // Write whatever else is waiting, then flush once.
            while let Ok(ev) = rx.try_recv() {
                let _ = put(ev, &mut out);
            }
            if out.flush().is_err() {
                break;
            }
        }
    });

    let profile = std::env::var_os(proto::ENV_PROFILE).map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("ploceus-browser-profile"));
    let _ = std::fs::create_dir_all(&profile);
    if let Some(lists) = std::env::var_os(proto::ENV_LISTS) {
        blocker::load_in_background(std::path::PathBuf::from(lists));
    }

    let path = |p: &std::path::Path| cef_str(&p.to_string_lossy());
    let settings = Settings {
        windowless_rendering_enabled: 1,
        // See the top of this file. Without its pieces (a dev build on Windows
        // run without `bootstrap.exe`, or macOS outside the app bundle) the
        // browser still runs, unsandboxed.
        no_sandbox: !sandboxed(sandbox_info) as _,
        root_cache_path: path(&profile),
        cache_path: path(&profile.join("Default")),
        persist_session_cookies: 1,
        locale: cef_str("en-US"),
        accept_language_list: cef_str("en-US,en"),
        log_file: path(&profile.join("chromium.log")),
        log_severity: LogSeverity::WARNING,
        background_color: 0xFFFF_FFFF,
        ..Default::default()
    };
    if !sandboxed(sandbox_info) {
        log("running without Chromium's sandbox");
    }
    if initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), sandbox_info) != 1 {
        eprintln!("ploceus-browser: Chromium did not start");
        return 1;
    }
    std::thread::spawn(read_commands);
    run_message_loop();
    shutdown();
    SHM.with_borrow_mut(|f| f.take());
    0
}

/// Whether Chromium's other processes will run sandboxed.
fn sandboxed(sandbox_info: *mut u8) -> bool {
    if cfg!(target_os = "linux") {
        true
    } else if cfg!(windows) {
        !sandbox_info.is_null()
    } else {
        #[cfg(target_os = "macos")]
        return mac::sandboxed();
        #[allow(unreachable_code)]
        false
    }
}
