//! The agent's tools that live in the app: the research browser (`web_search`,
//! `browser_open`, `browser_read`, `browser_action`, `download`), pictures
//! (`view_image`, `compare`, `rectify`, in `agent_tools/images.rs`) and
//! `plan_parts`, the boxes drawn on the model canvas before the parts exist.
//!
//! The agent (Claude Code, run by the sidecar in `ui/agent/`) reaches them as the
//! MCP server `app` (tools `mcp__app__<name>`) over HTTP on 127.0.0.1, beside its shell. The app starts
//! the server once, on a free port, with a random token; `agent::Session::start`
//! hands both to the sidecar (`PLOCEUS_TOOLS_URL`, `PLOCEUS_TOOLS_TOKEN`), and the
//! sidecar gives them to Claude Code only as the server's URL and headers. Every
//! request must carry the token. The sidecar also names, in headers, the chat's
//! design folder and file and the shell's folders (its working copy
//! of the design, attachments, `$PLOCEUS_DOCS`), so paths the agent gives mean what they mean in its
//! shell.
//!
//! Only the browser and pictures are here: files, builds and renders stay in the
//! shell (`ploceus` in its working copy), as the agent evaluations settled on.
//!
//! Each connection has its own thread and a call blocks it; the one browser is
//! shared, so browser calls take turns.

mod images;

use crate::agent_browser::{AgentBrowser, PageView};
use base64::Engine as _;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime};

pub struct Server {
    pub url: String,
    pub token: String,
}

/// The running server, started on first use (None if it could not bind).
pub fn server() -> Option<&'static Server> {
    static S: OnceLock<Option<Server>> = OnceLock::new();
    S.get_or_init(|| match start() {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("[agent tools] could not start: {e}");
            None
        }
    })
    .as_ref()
}

/// `ploceus-build --tools-server`: the server with no window. Prints its URL and token as one
/// JSON line, then serves until stdin closes (the caller's end of the pipe).
pub fn serve_headless() -> i32 {
    crate::browser_setup::start_headless();
    let Some(s) = server() else { return 1 };
    println!("{}", json!({"url": s.url, "token": s.token}));
    let _ = std::io::stdout().flush();
    let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
    crate::browser_engine::engine().stop();
    0
}

fn start() -> std::io::Result<Server> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://127.0.0.1:{}/mcp", listener.local_addr()?.port());
    let token = random_token();
    let expected = format!("Bearer {token}");
    std::thread::Builder::new().name("agent-tools".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let expected = expected.clone();
            let _ = std::thread::Builder::new().name("agent-tools-conn".into()).spawn(move || serve(stream, &expected));
        }
    })?;
    Ok(Server { url, token })
}

fn random_token() -> String {
    let mut bytes = [0u8; 24];
    let read = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
    if read.is_err() {
        // No /dev/urandom (Windows): the std hasher's per-process random keys.
        use std::hash::{BuildHasher, Hasher};
        for (i, chunk) in bytes.chunks_mut(8).enumerate() {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_usize(i);
            h.write_u128(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
            chunk.copy_from_slice(&h.finish().to_le_bytes()[..chunk.len()]);
        }
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ------------------------------------------------------------------ HTTP

/// One connection: HTTP/1.1 requests, kept alive, each a JSON-RPC message
/// (MCP's streamable HTTP transport, answered with plain JSON, never a stream).
fn serve(stream: TcpStream, expected: &str) {
    let Ok(write) = stream.try_clone() else { return };
    let mut reader = BufReader::new(stream);
    let mut writer = write;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let mut parts = line.split_whitespace();
        let (method, path) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
        let mut headers = HashMap::new();
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h).unwrap_or(0) == 0 {
                return;
            }
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
        if len > 16 << 20 {
            let _ = respond(&mut writer, 413, "", b"");
            return;
        }
        let mut body = vec![0; len];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let close = headers.get("connection").is_some_and(|v| v.eq_ignore_ascii_case("close"));
        let ok = if path.split('?').next() != Some("/mcp") {
            respond(&mut writer, 404, "", b"")
        } else if headers.get("authorization").map(String::as_str) != Some(expected) {
            respond(&mut writer, 401, "", b"")
        } else if method != "POST" {
            // No server-to-client stream: Claude Code then only POSTs.
            respond(&mut writer, 405, "", b"")
        } else {
            match serde_json::from_slice::<Value>(&body) {
                Err(_) => respond(&mut writer, 400, "", b""),
                Ok(msg) => {
                    let ctx = Ctx::from_headers(&headers);
                    let reply = match msg {
                        Value::Array(batch) => {
                            let out: Vec<Value> = batch.into_iter().filter_map(|m| handle(&ctx, m)).collect();
                            (!out.is_empty()).then(|| Value::Array(out))
                        }
                        m => handle(&ctx, m),
                    };
                    match reply {
                        Some(v) => respond(&mut writer, 200, "application/json", v.to_string().as_bytes()),
                        None => respond(&mut writer, 202, "", b""),
                    }
                }
            }
        };
        if !ok || close {
            return;
        }
    }
}

fn respond(w: &mut TcpStream, status: u16, mime: &str, body: &[u8]) -> bool {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Payload Too Large",
    };
    let mut head = format!("HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\n", body.len());
    if !mime.is_empty() {
        head += &format!("Content-Type: {mime}\r\n");
    }
    if status == 405 {
        head += "Allow: POST\r\n";
    }
    head += "\r\n";
    w.write_all(head.as_bytes()).and_then(|_| w.write_all(body)).and_then(|_| w.flush()).is_ok()
}

// ------------------------------------------------------------------ MCP

/// Where one chat's agent works, as its sidecar says in the request headers.
pub struct Ctx {
    /// The shell's working copy of the design, with the agent's scratch files.
    work: Option<PathBuf>,
    /// The real design folder, and the design file in it.
    design: Option<PathBuf>,
    file: String,
    attachments: Option<PathBuf>,
    docs: Option<PathBuf>,
}

impl Ctx {
    fn from_headers(h: &HashMap<String, String>) -> Ctx {
        let dir = |k: &str| h.get(k).filter(|v| !v.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute() && p.is_dir());
        Ctx {
            work: dir("x-ploceus-work"),
            design: dir("x-ploceus-design"),
            file: h.get("x-ploceus-file").filter(|f| !f.is_empty()).cloned().unwrap_or_else(|| "design.weave".into()),
            attachments: dir("x-ploceus-attachments"),
            docs: dir("x-ploceus-docs"),
        }
    }

    /// A path as the agent's shell sees it (`a.png`, `$PLOCEUS_DOCS/…`, or a whole path inside
    /// one of this chat's folders) on this computer. Relative paths are looked for in the
    /// working copy, then in the design folder (a `refs/` file from an earlier chat).
    fn resolve(&self, p: &str) -> Result<PathBuf, String> {
        let p = p.trim();
        let rel = |s: &str| -> Result<PathBuf, String> {
            let path = Path::new(s);
            if s.is_empty() || path.components().any(|c| !matches!(c, Component::Normal(_))) {
                return Err(format!("{p:?} is not a path in the workspace."));
            }
            Ok(path.to_path_buf())
        };
        let under = |base: &Option<PathBuf>, rest: &str, what: &str| -> Result<PathBuf, String> {
            let base = base.as_ref().ok_or(format!("No {what} in this chat."))?;
            Ok(base.join(rel(rest)?))
        };
        let found = if let Some(rest) = p.strip_prefix("$PLOCEUS_DOCS/") {
            under(&self.docs, rest, "docs")?
        } else if Path::new(p).is_absolute() {
            let whole = Path::new(p);
            let base = [&self.work, &self.attachments, &self.docs, &self.design].into_iter().flatten().find(|b| whole.starts_with(b));
            let base = base.ok_or(format!("{p} is outside this chat's folders."))?;
            base.join(rel(&whole.strip_prefix(base).unwrap_or(whole).to_string_lossy())?)
        } else {
            let r = rel(p.trim_start_matches("./"))?;
            let in_work = self.work.as_ref().map(|w| w.join(&r));
            let in_design = self.design.as_ref().map(|d| d.join(&r));
            match (in_work, in_design) {
                (Some(w), _) if w.exists() => w,
                (_, Some(d)) if d.exists() => d,
                (Some(w), _) => w,
                (None, Some(d)) => d,
                (None, None) => return Err("No workspace in this chat.".into()),
            }
        };
        if found.is_symlink() {
            return Err(format!("{p} is a link; give the file itself."));
        }
        Ok(found)
    }

    /// Where a new file the agent should see in its shell goes: its working copy, and
    /// for `refs/` also the design folder, so references stay with the design.
    fn save(&self, rel: &str, data: &[u8]) -> Result<(), String> {
        let rel_path = Path::new(rel);
        let mut wrote = false;
        if let Some(w) = &self.work {
            write_new(&w.join(rel_path), data)?;
            wrote = true;
        }
        if rel.starts_with("refs/")
            && let Some(d) = &self.design
        {
            write_new(&d.join(rel_path), data)?;
            wrote = true;
        }
        if wrote { Ok(()) } else { Err("No workspace in this chat.".into()) }
    }

    /// `rel` as a shell path, for messages.
    fn shell_path(&self, file: &Path) -> String {
        for (base, prefix) in [(&self.work, ""), (&self.design, ""), (&self.docs, "$PLOCEUS_DOCS/")] {
            if let Some(rest) = base.as_ref().and_then(|b| file.strip_prefix(b).ok()) {
                return format!("{prefix}{}", rest.to_string_lossy());
            }
        }
        file.to_string_lossy().into_owned()
    }
}

fn write_new(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()))
}

/// What a tool call gives back: text, pictures (JPEG or PNG bytes), and whether it failed.
#[derive(Default)]
pub struct Reply {
    pub text: String,
    pub images: Vec<Vec<u8>>,
    pub error: bool,
}

impl Reply {
    pub fn text(s: impl Into<String>) -> Reply {
        Reply { text: s.into(), ..Default::default() }
    }
    pub fn error(s: impl Into<String>) -> Reply {
        Reply { text: s.into(), error: true, ..Default::default() }
    }
    fn page(v: PageView) -> Reply {
        Reply { text: v.text, images: v.image.into_iter().collect(), error: false }
    }
}

fn handle(ctx: &Ctx, msg: Value) -> Option<Value> {
    let id = msg.get("id")?.clone();
    let method = msg["method"].as_str().unwrap_or("");
    let result = match method {
        "initialize" => json!({
            "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "ploceus-app", "version": env!("CARGO_PKG_VERSION")},
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let name = msg["params"]["name"].as_str().unwrap_or("");
            let args = &msg["params"]["arguments"];
            let t = Instant::now();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(ctx, name, args))).unwrap_or_else(|_| Reply::error(format!("{name} failed inside Ploceus.")));
            eprintln!("[agent tools] {name}: {:.2}s", t.elapsed().as_secs_f64());
            let mut content = vec![json!({"type": "text", "text": r.text})];
            for img in r.images {
                let mime = if img.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
                content.push(json!({"type": "image", "mimeType": mime, "data": base64::engine::general_purpose::STANDARD.encode(img)}));
            }
            json!({"content": content, "isError": r.error})
        }
        _ => return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("no method {method}")}})),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn browser() -> std::sync::MutexGuard<'static, AgentBrowser> {
    static B: OnceLock<Mutex<AgentBrowser>> = OnceLock::new();
    B.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn call(ctx: &Ctx, name: &str, a: &Value) -> Reply {
    let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
    match name {
        "web_search" => Reply::page(browser().search(&s("query"))),
        "browser_open" => {
            let v = browser().open(&s("url"));
            let blocked = v.blocked;
            Reply { error: blocked && v.image.is_none(), ..Reply::page(v) }
        }
        "browser_read" => Reply::page(browser().read()),
        "browser_action" => Reply::page(browser().action(&s("action"), a["id"].as_u64(), &s("text"), a["amount"].as_i64(), a["submit"].as_bool() == Some(true))),
        "download" => download(ctx, a),
        "view_image" => images::view_image(ctx, a),
        "compare" => images::compare(ctx, a),
        "rectify" => images::rectify(ctx, a),
        "plan_parts" => plan_parts(ctx, a),
        _ => Reply::error(format!("Unknown tool {name}")),
    }
}

fn download(ctx: &Ctx, a: &Value) -> Reply {
    let items: Vec<String> = a["items"].as_array().map(|v| v.iter().filter_map(|i| i.as_str().map(String::from).or_else(|| i.as_u64().map(|n| n.to_string()))).collect()).unwrap_or_default();
    if items.is_empty() {
        return Reply::error("download needs items: image indexes from the page's IMAGES list, or URLs.");
    }
    // Into a folder of our own first; then each file to the working copy's refs/ and the design's refs/.
    let Ok(tmp) = tempfile::tempdir() else { return Reply::error("Could not make a folder to download into.") };
    let (saved, failures) = browser().download(&items, tmp.path());
    let mut lines = vec![];
    let mut images = vec![];
    let pdf_tools = which("pdftotext") && which("pdftoppm");
    for s in saved {
        let name = unique_name(ctx, s.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into()));
        let rel = format!("refs/{name}");
        let data = match std::fs::read(&s.file) {
            Ok(d) => d,
            Err(e) => {
                lines.push(format!("{}: {e}", s.url));
                continue;
            }
        };
        if let Err(e) = ctx.save(&rel, &data) {
            lines.push(format!("{}: {e}", s.url));
            continue;
        }
        if s.kind == "image" {
            let size = s.size.map(|(w, h)| format!(" ({w}x{h})")).unwrap_or_default();
            lines.push(format!("{rel}{size} from {}", s.url));
            if images.len() < 5
                && let Ok(img) = image::load_from_memory(&data)
            {
                images.push(images::for_model(&img, 1100));
            }
        } else {
            let how = if pdf_tools {
                format!(" Look at a page with view_image (path, page; crop and grid to read dimensions); its text in the shell: `pdftotext -layout {rel} - | head -200`.")
            } else {
                " Open its URL with browser_open to see it (pdftoppm is not installed, so view_image cannot draw its pages).".to_string()
            };
            lines.push(format!("{rel} (PDF) from {}.{how}", s.url));
        }
    }
    if !failures.is_empty() {
        lines.push(format!("Failed:\n{}", failures.join("\n")));
    }
    let error = lines.is_empty() || images.is_empty() && lines.iter().all(|l| l.starts_with("Failed"));
    Reply { text: if lines.is_empty() { "Nothing downloaded.".into() } else { lines.join("\n") }, images, error }
}

/// `name`, or `name-2`… if a file of that name is already in refs/.
fn unique_name(ctx: &Ctx, name: String) -> String {
    let taken = |n: &str| [&ctx.work, &ctx.design].iter().any(|b| b.as_ref().is_some_and(|b| b.join("refs").join(n).exists()));
    if !taken(&name) {
        return name;
    }
    let (stem, ext) = name.rsplit_once('.').map(|(s, e)| (s.to_string(), format!(".{e}"))).unwrap_or((name.clone(), String::new()));
    (2..).map(|i| format!("{stem}-{i}{ext}")).find(|n| !taken(n)).unwrap()
}

pub fn which(tool: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(tool).is_file()))
}

// ------------------------------------------------------------------ plan_parts

/// A part the agent plans: a labelled box until a part of that name is built.
#[derive(Clone, Debug)]
pub struct Planned {
    pub name: String,
    pub label: String,
    pub size: [f32; 3],
    pub center: [f32; 3],
    pub reference: bool,
}

/// Plans by design file (the design folder joined with its file).
fn plans() -> std::sync::MutexGuard<'static, HashMap<PathBuf, Vec<Planned>>> {
    static P: OnceLock<Mutex<HashMap<PathBuf, Vec<Planned>>>> = OnceLock::new();
    P.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The plan for this design file, if the agent made one.
pub fn plan_for(file: &Path) -> Vec<Planned> {
    let plans = plans();
    if plans.is_empty() {
        return vec![];
    }
    plans.get(&key(file)).cloned().unwrap_or_default()
}

/// The sidecar names the design folder resolved: the app may hold it through a link.
fn key(file: &Path) -> PathBuf {
    file.parent().and_then(|d| d.canonicalize().ok()).zip(file.file_name()).map_or_else(|| file.to_path_buf(), |(d, n)| d.join(n))
}

fn plan_parts(ctx: &Ctx, a: &Value) -> Reply {
    let Some(design) = &ctx.design else { return Reply::error("Planning needs the chat's design folder.") };
    set_plan(&design.join(&ctx.file), &a["parts"])
}

/// Show `parts` (plan_parts' list) as the plan of the design `file`; an empty list clears it.
/// Also the screenshot hook `PLOCEUS_ACT=plan:<parts.json>`.
pub fn set_plan(file: &Path, parts: &Value) -> Reply {
    let num3 = |v: &Value| -> Option<[f32; 3]> {
        let a = v.as_array()?;
        (a.len() == 3).then(|| [0, 1, 2].map(|i| a[i].as_f64().unwrap_or(0.0) as f32))
    };
    let mut planned = vec![];
    for p in parts.as_array().into_iter().flatten().take(24) {
        let name = p["name"].as_str().unwrap_or("").trim().to_string();
        let (Some(size), Some(center)) = (num3(&p["size"]), num3(&p["center"])) else {
            return Reply::error(format!("Part {name:?} needs size and center, each [x, y, z] in mm."));
        };
        if name.is_empty() || size.iter().any(|v| !v.is_finite() || *v <= 0.0) || center.iter().any(|v| !v.is_finite()) {
            return Reply::error(format!("Part {name:?} needs a name and a positive size."));
        }
        let label = p["label"].as_str().filter(|l| !l.trim().is_empty()).map(String::from).unwrap_or_else(|| name.replace('_', " "));
        planned.push(Planned { name, label, size, center, reference: p["reference"].as_bool() == Some(true) });
    }
    if planned.is_empty() {
        plans().remove(&key(file));
        return Reply::text("Plan cleared from the canvas.");
    }
    let summary: Vec<String> = planned.iter().map(|p| format!("{} {} x {} x {} mm", p.name, fmt(p.size[0]), fmt(p.size[1]), fmt(p.size[2]))).collect();
    plans().insert(key(file), planned);
    if let Some(c) = CONTEXT.get() {
        c.request_repaint();
    }
    Reply::text(format!("Shown on the canvas: {}. Each box gives way to the part of that name once it is built.", summary.join(", ")))
}

fn fmt(v: f32) -> String {
    let r = (v * 10.0).round() / 10.0;
    if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r}") }
}

static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

/// Let tool calls repaint the window (a new plan to draw).
pub fn set_context(ctx: &egui::Context) {
    let _ = CONTEXT.set(ctx.clone());
}

// ------------------------------------------------------------------ the tool list

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name": name, "description": description, "inputSchema": {"type": "object", "properties": properties, "required": required}})
}

fn tools() -> Vec<Value> {
    let point = json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3});
    let rect = json!({"type": "array", "items": {"type": "number"}, "minItems": 4, "maxItems": 4});
    vec![
        tool("web_search", "Search the web in your browser (the one the user sees in the Browser tab). Returns titles, URLs and snippets. Use it for the real sizes of things a design must fit (datasheets, product pages, standards) instead of remembering them.", json!({"query": {"type": "string"}}), &["query"]),
        tool("browser_open", "Open a URL in your browser. Returns product data, specs, lines with measurements, an indexed IMAGES list, PDF links, CLICKABLE elements, page text and a screenshot.", json!({"url": {"type": "string"}}), &["url"]),
        tool("browser_read", "Read the current page again (after it changes, or to refresh element ids). Includes a screenshot.", json!({}), &[]),
        tool(
            "browser_action",
            "Use the current page with real input: click or type into an element by its CLICKABLE id, press enter, scroll (amount in px, negative scrolls up), or go back/forward. Returns the updated page.",
            json!({
                "action": {"type": "string", "enum": ["click", "type", "enter", "scroll", "back", "forward"]},
                "id": {"type": "integer", "description": "Element id for click/type."},
                "text": {"type": "string", "description": "Text to type."},
                "submit": {"type": "boolean", "description": "Press Enter after typing."},
                "amount": {"type": "integer", "description": "Scroll distance in px."}
            }),
            &["action"],
        ),
        tool(
            "download",
            "Download images (an index from the current page's IMAGES list, or a full URL) and PDFs with your browser's session into refs/ (in your shell's folder, and kept with the design). Images are shown to you. At most 8 per call.",
            json!({"items": {"type": "array", "items": {"type": "string"}, "maxItems": 8}}),
            &["items"],
        ),
        tool(
            "view_image",
            "Look at an image in the workspace (a path as in your shell: refs/photo.jpg, an attached file's path, look.png): PNG, JPEG, WebP, GIF, or a page of a PDF. Optionally crop to a pixel region [x, y, width, height] of the original and overlay a labelled pixel grid, to read positions and measure.",
            json!({
                "path": {"type": "string"},
                "crop": rect,
                "grid": {"type": "boolean"},
                "page": {"type": "integer", "description": "PDF page, from 1 (default 1)."}
            }),
            &["path"],
        ),
        tool(
            "compare",
            "Overlay the design's edges on a straight-on reference image (a dimensioned drawing, or a photo taken square to a face, or one made true-scale with rectify), fitted to the image's own scale: red lines are the model's edges, so every difference in outline, hole position or proportion shows as an offset. Calibrate with two or more points you can locate exactly in both: px = pixel position in the original image (read it with view_image and grid), at = the same feature's model position in mm, as the design places it. Pick points far apart. Uses the design file as last saved. Returns the overlay, the fitted scale and rotation, and each point's residual.",
            json!({
                "image": {"type": "string", "description": "Workspace image path."},
                "view": {"type": "string", "enum": ["front", "back", "left", "right", "top", "bottom"], "description": "The view the image shows. front looks along +Y (X right, Z up), back along -Y, right along -X (Y right, Z up), left along +X, top looks down (X right, Y up), bottom looks up."},
                "points": {
                    "type": "array", "minItems": 2, "maxItems": 8,
                    "items": {"type": "object", "properties": {"px": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "at": point}, "required": ["px", "at"]}
                },
                "crop": {"type": "array", "items": {"type": "number"}, "minItems": 4, "maxItems": 4, "description": "Optional pixel region [x, y, width, height] of the original image to zoom into. Points stay in original-image pixels."},
                "parts": {"type": "array", "items": {"type": "string"}, "description": "Part names to draw (default all)."}
            }),
            &["image", "view", "points"],
        ),
        tool(
            "rectify",
            "Turn a photo into a true-scale, square-on image (default 10 px/mm) so you can measure it in mm and use it with compare. Give the four image-pixel corners (top-left, top-right, bottom-right, bottom-left) of a rectangle of known size lying in the plane you want to measure, such as a credit card (85.6 x 53.98 mm), a sheet of A4 (210 x 297 mm) or a ruler segment. Only things in that plane are true scale. Writes <image>-true.png beside the image.",
            json!({
                "image": {"type": "string", "description": "Workspace image path."},
                "corners": {"type": "array", "minItems": 4, "maxItems": 4, "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "description": "Four [x, y] image pixels: top-left, top-right, bottom-right, bottom-left of the known rectangle."},
                "size_mm": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "The rectangle's [width, height] in mm (width = its top edge)."},
                "px_per_mm": {"type": "number", "description": "Output resolution, default 10."}
            }),
            &["image", "corners", "size_mm"],
        ),
        tool(
            "plan_parts",
            "Show the user your plan on the model canvas before the geometry exists: each part as a labelled box at its planned size and place. Call it once the plan is settled, before writing the parts, and again if parts are added, removed or resized a lot. Use the part names you will write in the design, so each box gives way to its part once it is built. An empty list clears the plan.",
            json!({
                "parts": {
                    "type": "array", "maxItems": 24,
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string", "description": "The part's name in the design, e.g. clamp_body."},
                            "label": {"type": "string", "description": "Readable name, e.g. Clamp body."},
                            "size": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Rough bounding box [x, y, z] in mm."},
                            "center": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Box centre [x, y, z] in mm, where the design will place it."},
                            "reference": {"type": "boolean", "description": "True for a bought or existing object the design fits (a board, a phone, a desk)."}
                        },
                        "required": ["name", "size", "center"]
                    }
                }
            }),
            &["parts"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(url: &str, token: &str, body: &Value) -> (u16, Value) {
        let addr = url.trim_start_matches("http://").split('/').next().unwrap();
        let mut s = TcpStream::connect(addr).unwrap();
        let body = body.to_string();
        write!(s, "POST /mcp HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        let status = out[9..12].parse().unwrap();
        let json = out.split_once("\r\n\r\n").map(|(_, b)| b).filter(|b| !b.is_empty()).map(|b| serde_json::from_str(b).unwrap()).unwrap_or(Value::Null);
        (status, json)
    }

    #[test]
    fn serves_mcp_with_the_token_only() {
        let s = server().unwrap();
        let (status, _) = post(&s.url, "wrong", &json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}));
        assert_eq!(status, 401);
        let (status, r) = post(&s.url, &s.token, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}));
        assert_eq!(status, 200);
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        let (status, _) = post(&s.url, &s.token, &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        assert_eq!(status, 202);
        let (_, r) = post(&s.url, &s.token, &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
        let names: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["web_search", "browser_open", "browser_read", "browser_action", "download", "view_image", "compare", "rectify", "plan_parts"]);
    }

    #[test]
    fn paths_stay_in_the_workspace() {
        let work = tempfile::tempdir().unwrap();
        let design = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(design.path().join("refs")).unwrap();
        std::fs::write(design.path().join("refs/a.png"), b"x").unwrap();
        let ctx = Ctx { work: Some(work.path().into()), design: Some(design.path().into()), file: "design.weave".into(), attachments: None, docs: None };
        assert_eq!(ctx.resolve("refs/a.png").unwrap(), design.path().join("refs/a.png"));
        let whole = work.path().join("b.png");
        assert_eq!(ctx.resolve(&whole.to_string_lossy()).unwrap(), whole);
        assert!(ctx.resolve(&work.path().join("../b.png").to_string_lossy()).is_err());
        assert!(ctx.resolve("../etc/passwd").is_err());
        assert!(ctx.resolve("/etc/passwd").is_err());
        assert!(ctx.resolve("$PLOCEUS_DOCS/x.png").is_err());
        ctx.save("refs/c.jpg", b"y").unwrap();
        assert!(work.path().join("refs/c.jpg").is_file() && design.path().join("refs/c.jpg").is_file());
        assert_eq!(unique_name(&ctx, "c.jpg".into()), "c-2.jpg");
    }

    #[test]
    fn plans_by_design_file() {
        let design = tempfile::tempdir().unwrap();
        let ctx = Ctx { work: None, design: Some(design.path().into()), file: "design.weave".into(), attachments: None, docs: None };
        let r = plan_parts(&ctx, &json!({"parts": [{"name": "base", "size": [80, 60, 4], "center": [0, 0, 2]}]}));
        assert!(!r.error, "{}", r.text);
        assert_eq!(plan_for(&design.path().join("design.weave"))[0].label, "base");
        assert!(plan_parts(&ctx, &json!({"parts": [{"name": "x", "size": [0, 1, 1], "center": [0, 0, 0]}]})).error);
        plan_parts(&ctx, &json!({"parts": []}));
        assert!(plan_for(&design.path().join("design.weave")).is_empty());
    }
}
