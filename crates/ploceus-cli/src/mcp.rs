//! `ploceus mcp`: an MCP server (stdio, JSON-RPC 2.0, one JSON object per line) giving an agent
//! one `build` tool whose result holds both the digest and a picture of the design, so the model
//! sees the views every time it builds without having to decide to open them.
//!
//! A second tool, `edit` (`crate::mcp_edit`), changes a design by feature name and builds it.
//!
//! Builds and renders run in process to reuse the kernel cache. Reference
//! and concept requests are read-only and do not change build history.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// Serve requests from stdin until it closes.
pub fn serve() -> std::process::ExitCode {
    // Renders run in this process: the GPU device starts now and stays warm.
    ploceus_render::warm_up();
    let ploceus = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ploceus"));
    // The design as it is before anything changes it: its problems are what a later build is
    // compared with (and its parts are in the rebuild cache by the first build).
    if Path::new("design.weave").exists() {
        std::thread::spawn(|| {
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            let digest = run(vec!["build".into(), "design.weave".into()]);
            last.insert(key_of("design.weave"), problems(&digest));
        });
    }
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if let Some(reply) = handle(&line, &ploceus) {
            if out.write_all(reply.as_bytes()).and_then(|_| out.write_all(b"\n")).and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
    std::process::ExitCode::SUCCESS
}

/// The reply to one request line (None for blank lines, bad JSON and notifications).
pub fn handle(line: &str, ploceus: &Path) -> Option<String> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let req = Json::parse(line)?;
    let id = match req.get("id") {
        None | Some(Json::Null) => return None, // a notification
        Some(id) => id.clone(),
    };
    let method = req.get("method").and_then(Json::as_str).unwrap_or("");
    let params = req.get("params");
    let result = match method {
        "initialize" => {
            let pv = params.and_then(|p| p.get("protocolVersion")).cloned().unwrap_or(Json::Str("2025-06-18".into()));
            Ok(obj(vec![
                ("protocolVersion", pv),
                ("capabilities", obj(vec![("tools", obj(vec![]))])),
                ("serverInfo", obj(vec![("name", s("ploceus")), ("version", s("0.1"))])),
            ]))
        }
        "tools/list" => Ok(obj(vec![("tools", Json::Arr(vec![tool(), crate::mcp_edit::tool()]))])),
        "tools/call" if params.and_then(|p| p.get("name")).and_then(Json::as_str) == Some("edit") => {
            let empty = obj(vec![]);
            let args = params.and_then(|p| p.get("arguments")).filter(|a| a.truthy()).unwrap_or(&empty);
            Ok(crate::mcp_edit::call(args, ploceus))
        }
        "tools/call" => {
            let name = params.and_then(|p| p.get("name"));
            if name.and_then(Json::as_str) != Some("build") {
                let shown = name.map_or("None".to_string(), Json::py_str);
                Err(obj(vec![("code", Json::Num("-32602".into())), ("message", s(&format!("unknown tool {shown}")))]))
            } else {
                let empty = obj(vec![]);
                let args = params.and_then(|p| p.get("arguments")).filter(|a| a.truthy()).unwrap_or(&empty);
                Ok(match build(args, ploceus) {
                    Ok(content) => obj(vec![("content", Json::Arr(content))]),
                    Err(e) => obj(vec![("content", Json::Arr(vec![text(&format!("build failed: {e}"))])), ("isError", Json::Bool(true))]),
                })
            }
        }
        "ping" => Ok(obj(vec![])),
        _ => Err(obj(vec![("code", Json::Num("-32601".into())), ("message", s(&format!("no method {method}")))])),
    };
    let mut msg = vec![("jsonrpc", s("2.0")), ("id", id)];
    match result {
        Ok(r) => msg.push(("result", r)),
        Err(e) => msg.push(("error", e)),
    }
    Some(obj(msg).dump())
}

fn tool() -> Json {
    let prop = |ty: &str, desc: &str| obj(vec![("type", s(ty)), ("description", s(desc))]);
    let views = ["iso", "iso-back", "front", "back", "left", "right", "top", "bottom"].iter().map(|v| s(v)).collect();
    obj(vec![
        ("name", s("build")),
        (
            "description",
            s("Build a .weave design and see it: returns the digest (sizes, every feature's line, checks, problems with fixes) and a picture of the design in four labelled views (iso, front, right, top), or one large view. Use the options to cut it open or pick out features."),
        ),
        (
            "inputSchema",
            obj(vec![
                ("type", s("object")),
                (
                    "properties",
                    obj(vec![
                        (
                            "file",
                            prop(
                                "string",
                                "the design file (default design.weave): a whole design, an assembly that includes part files, or one part file alone",
                            ),
                        ),
                        (
                            "style",
                            obj(vec![
                                ("type", s("string")),
                                ("enum", Json::Arr(vec![s("engineering"), s("studio"), s("silhouette")])),
                                (
                                    "description",
                                    s(
                                        "Default engineering. Studio and silhouette omit references, grids and annotations. No section or highlight in these modes.",
                                    ),
                                ),
                            ]),
                        ),
                        (
                            "inspire",
                            prop(
                                "string",
                                "Before writing, give object and technique keywords to see two example scripts and their comparison sheet. Use alone.",
                            ),
                        ),
                        (
                            "concepts",
                            obj(vec![
                                ("type", s("array")),
                                ("items", prop("string", "A complete self-contained Ploceus script for a rough form")),
                                ("minItems", Json::Num("2".into())),
                                ("maxItems", Json::Num("3".into())),
                                ("description", s("Two or three temporary scripts to compare side by side. Use alone. No files written.")),
                            ]),
                        ),
                        ("section", prop("string", "cut the parts open on a plane, e.g. 'y=0' or 'z=12'; cut material is red; one large view unless `view` says")),
                        ("view", obj(vec![("type", s("string")), ("enum", Json::Arr(views)), ("description", s("one large view instead of four"))])),
                        ("highlight", prop("string", "features to colour orange, comma separated, e.g. 'vents,posts'")),
                        ("part", prop("string", "draw only this part")),
                        ("detail", prop("string", "a long digest is summarised to fit its budget: name what to show whole, comma separated: a part, part.feature, a code like W0530, 'notes', or 'all'. 'steps': how it goes together, as the person building it reads it")),
                        ("apart", prop("boolean", "lay the parts side by side instead of assembled")),
                        ("pose", prop("string", "draw jointed parts moved, e.g. \"lid=90,drawer=40\" (degrees for a hinge, mm for a slide)")),
                    ]),
                ),
            ]),
        ),
    ])
}

/// The `build` tool: the digest as text, then the views as a PNG (or why there is none).
pub(crate) fn build(args: &Json, ploceus: &Path) -> Result<Vec<Json>, String> {
    // Models sometimes send `"null"`, an empty value, or the array as a JSON string.
    let given = |k: &str| args.get(k).filter(|v| v.truthy() && v.as_str() != Some("null"));
    let quoted = given("concepts").and_then(Json::as_str).and_then(Json::parse);
    let concepts = quoted.as_ref().or(given("concepts"));
    if given("inspire").is_some() || concepts.is_some() {
        let sources = if let Some(Json::Arr(items)) = concepts {
            items.iter().filter_map(Json::as_str).collect::<Vec<_>>()
        } else if let Some(query) = given("inspire").and_then(Json::as_str) {
            crate::design::references(query)
        } else {
            return Err("expected keywords or an array of scripts".into());
        };
        if !(2..=3).contains(&sources.len()) || sources.iter().any(|s| s.len() > 32000) {
            return Err("supply two or three short Ploceus scripts".into());
        }
        let (report, png) =
            std::panic::catch_unwind(|| crate::design::studies(&sources, given("inspire").is_some())).map_err(|_| "could not draw concepts")?;
        let picked = if concepts.is_none() { given("inspire").and_then(Json::as_str).map_or(String::new(), crate::design::closeness) } else { String::new() };
        return Ok(vec![text(&(picked + &report)), picture(&png)]);
    }
    let file = args.get("file").filter(|f| f.truthy()).map_or("design.weave".to_string(), Json::py_str);
    if !Path::new(&file).exists() {
        return Ok(vec![text(&format!("no file {file}: write it first"))]);
    }
    let _ = ploceus;
    let dir = TempDir::new()?;
    let out = dir.0.join("view.png");
    let mut cmd: Vec<String> = vec!["build".into(), file.clone(), "--look".into(), out.to_string_lossy().into_owned()];
    for k in ["section", "view", "highlight", "part", "style"] {
        if let Some(v) = args.get(k).filter(|v| v.truthy()) {
            cmd.extend([format!("--{k}"), v.py_str()]);
        }
    }
    if args.get("apart").is_some_and(Json::truthy) {
        cmd.push("--apart".into());
    }
    if let Some(v) = args.get("detail").filter(|v| v.truthy()) {
        cmd.extend(["--detail".into(), v.py_str()]);
    }
    if let Some(v) = args.get("pose").filter(|v| v.truthy()) {
        cmd.extend(["--pose".into(), v.py_str()]);
    }
    if args.get("review").is_some_and(Json::truthy){cmd.push("--review".into());}
    let r = run(cmd);
    let (digest, extra) = r.split_at(r.find("Form (advisory)").or_else(||r.rfind("\nwrote ")).unwrap_or(r.len()));
    let marked = {
        let mut last = LAST.lock().unwrap_or_else(|e|e.into_inner());
        let now = problems(digest);
        let result = match last.get(&key_of(&file)){
            Some(before)=>mark_changes(digest,before,&now),
            None=>digest.to_owned(),
        };
        last.insert(key_of(&file),now);
        result
    };
    let mut content=vec![text(py_strip(&marked))];
    for line in extra.lines().filter(|s|s.starts_with("Form (advisory)")) {content.push(text(line));}
    match std::fs::read(&out) {
        Ok(png) => content.push(picture(&png)),
        Err(_) => {
            let msg: Vec<char> = py_strip(&r).chars().collect();
            let tail: String = msg[msg.len().saturating_sub(400)..].iter().collect();
            content.push(text(&format!("no picture: {tail}")));
        }
    }
    Ok(content)
}

/// Each file's problems at its last build, to say which are new.
static LAST: std::sync::Mutex<std::collections::BTreeMap<PathBuf, Vec<String>>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

fn key_of(file: &str) -> PathBuf {
    std::fs::canonicalize(file).unwrap_or_else(|_| PathBuf::from(file))
}

/// A problem line of a digest without its numbers, so the same problem moved or resized a
/// little is still the same problem.
fn problem_key(line: &str) -> String {
    let mut out = String::new();
    let mut in_num = false;
    // Only the start of the line: a digest over its budget cuts a late warning's line after
    // about 180 characters (`ploceus_eval::budget`), and it is the same problem either way.
    for c in line.chars().take(150) {
        if c.is_ascii_digit() || (in_num && c == '.') {
            if !in_num {
                out.push('#');
            }
            in_num = true;
        } else {
            in_num = false;
            out.push(c);
        }
    }
    out
}

fn problems(digest: &str) -> Vec<String> {
    digest.lines().filter(|l| is_problem(l)).map(problem_key).collect()
}

/// A line that says something is wrong: a warning, an error, or a check that failed.
fn is_problem(l: &str) -> bool {
    l.starts_with("warning[") || l.starts_with("error[") || l.trim_start().starts_with("FAIL ")
}

/// Mark the problems not there at the last build `(new)`, and say on the first line how many
/// are new and how many have gone.
fn mark_changes(digest: &str, before: &[String], now: &[String]) -> String {
    let mut left: Vec<&String> = before.iter().collect();
    let mut new = 0;
    let mut lines: Vec<String> = Vec::new();
    for l in digest.lines() {
        if is_problem(l) {
            let k = problem_key(l);
            if let Some(i) = left.iter().position(|b| **b == k) {
                left.remove(i);
                lines.push(l.to_string());
            } else {
                new += 1;
                lines.push(match l.find("] ") {
                    Some(i) => format!("{} (new){}", &l[..=i], &l[i + 1..]),
                    None => l.to_string(),
                });
            }
        } else {
            lines.push(l.to_string());
        }
    }
    let gone = left.len();
    let _ = now;
    if new + gone > 0
        && let Some(h) = lines.iter_mut().find(|l| l.starts_with("built in "))
    {
        let mut said = Vec::new();
        if new > 0 {
            said.push(format!("{new} new"));
        }
        if gone > 0 {
            said.push(format!("{gone} gone"));
        }
        *h = format!("{h} ({} since the last build)", said.join(", "));
    }
    let mut out = lines.join("\n");
    if digest.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Run a `ploceus` command in this process, so parts built by one call are reused by the next
/// (the rebuild cache); its stdout then stderr, as text. A panic in the kernel is reported as
/// the command's output instead of ending the server.
fn run(args: Vec<String>) -> String {
    let (mut out, mut err) = (String::new(), String::new());
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::cli(args, &mut out, &mut err)));
    if let Err(p) = done {
        let why = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        err += &format!("internal error: {why}\n");
    }
    out + &err
}

/// Python's `str.strip()`: whitespace as `str.isspace` sees it.
fn py_strip(t: &str) -> &str {
    let ws = |c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c);
    t.trim_matches(ws)
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<Self, String> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        let d = std::env::temp_dir().join(format!("ploceus-mcp-{}-{}-{nanos}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        Ok(TempDir(d))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

pub(crate) fn s(v: &str) -> Json {
    Json::Str(v.to_string())
}

fn picture(png: &[u8]) -> Json {
    obj(vec![("type", s("image")), ("data", Json::Str(base64(png))), ("mimeType", s("image/png"))])
}

pub(crate) fn text(t: &str) -> Json {
    obj(vec![("type", s("text")), ("text", s(t))])
}

pub(crate) fn obj(fields: Vec<(&str, Json)>) -> Json {
    Json::Obj(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// A JSON value with object keys kept in order and numbers kept as written.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn parse(t: &str) -> Option<Json> {
        let mut p = Parser { b: t.as_bytes(), i: 0 };
        let v = p.value()?;
        p.ws();
        (p.i == p.b.len()).then_some(v)
    }

    /// A field of an object (the last one, as Python keeps for repeated keys).
    pub fn get(&self, k: &str) -> Option<&Json> {
        match self {
            Json::Obj(f) => f.iter().rev().find(|(n, _)| n == k).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    /// Python's truthiness.
    pub(crate) fn truthy(&self) -> bool {
        match self {
            Json::Null => false,
            Json::Bool(b) => *b,
            Json::Num(n) => n.parse::<f64>().is_ok_and(|x| x != 0.0),
            Json::Str(s) => !s.is_empty(),
            Json::Arr(a) => !a.is_empty(),
            Json::Obj(o) => !o.is_empty(),
        }
    }

    /// Python's `str()` of the value, for the scalars a tool argument holds.
    pub(crate) fn py_str(&self) -> String {
        match self {
            Json::Null => "None".into(),
            Json::Bool(b) => (if *b { "True" } else { "False" }).into(),
            Json::Num(n) => n.clone(),
            Json::Str(s) => s.clone(),
            _ => self.dump(),
        }
    }

    /// As Python's `json.dumps` writes it.
    pub fn dump(&self) -> String {
        let mut o = String::new();
        self.write(&mut o);
        o
    }

    fn write(&self, o: &mut String) {
        match self {
            Json::Null => o.push_str("null"),
            Json::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => o.push_str(n),
            Json::Str(s) => write_str(s, o),
            Json::Arr(a) => {
                o.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        o.push_str(", ");
                    }
                    v.write(o);
                }
                o.push(']');
            }
            Json::Obj(f) => {
                o.push('{');
                for (i, (k, v)) in f.iter().enumerate() {
                    if i > 0 {
                        o.push_str(", ");
                    }
                    write_str(k, o);
                    o.push_str(": ");
                    v.write(o);
                }
                o.push('}');
            }
        }
    }
}

/// A string with `ensure_ascii`: everything outside printable ASCII as `\uXXXX`.
fn write_str(s: &str, o: &mut String) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\x08' => o.push_str("\\b"),
            '\x0c' => o.push_str("\\f"),
            ' '..='~' => o.push(c),
            _ => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    o.push_str(&format!("\\u{u:04x}"));
                }
            }
        }
    }
    o.push('"');
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn eat(&mut self, lit: &str) -> bool {
        if self.b[self.i..].starts_with(lit.as_bytes()) {
            self.i += lit.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self) -> Option<Json> {
        self.ws();
        match *self.b.get(self.i)? {
            b'n' => self.eat("null").then_some(Json::Null),
            b't' => self.eat("true").then_some(Json::Bool(true)),
            b'f' => self.eat("false").then_some(Json::Bool(false)),
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.i += 1;
                let mut a = vec![];
                self.ws();
                if self.eat("]") {
                    return Some(Json::Arr(a));
                }
                loop {
                    a.push(self.value()?);
                    self.ws();
                    if self.eat("]") {
                        return Some(Json::Arr(a));
                    }
                    if !self.eat(",") {
                        return None;
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut f = vec![];
                self.ws();
                if self.eat("}") {
                    return Some(Json::Obj(f));
                }
                loop {
                    self.ws();
                    if self.b.get(self.i) != Some(&b'"') {
                        return None;
                    }
                    let k = self.string()?;
                    self.ws();
                    if !self.eat(":") {
                        return None;
                    }
                    f.push((k, self.value()?));
                    self.ws();
                    if self.eat("}") {
                        return Some(Json::Obj(f));
                    }
                    if !self.eat(",") {
                        return None;
                    }
                }
            }
            b'-' | b'0'..=b'9' => {
                let st = self.i;
                while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.i += 1;
                }
                let n = std::str::from_utf8(&self.b[st..self.i]).ok()?;
                n.parse::<f64>().ok()?;
                Some(Json::Num(n.to_string()))
            }
            _ => None,
        }
    }

    fn string(&mut self) -> Option<String> {
        self.i += 1; // the opening quote
        let mut out = String::new();
        let mut pending_high: Option<u16> = None;
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return Some(out),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\x08',
                        b'f' => '\x0c',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let h = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
                            let u = u16::from_str_radix(h, 16).ok()?;
                            self.i += 4;
                            if (0xD800..0xDC00).contains(&u) {
                                pending_high = Some(u);
                                continue;
                            }
                            if let (Some(hi), true) = (pending_high.take(), (0xDC00..0xE000).contains(&u)) {
                                out.push(char::decode_utf16([hi, u]).next()?.ok()?);
                                continue;
                            }
                            char::from_u32(u as u32).unwrap_or('\u{fffd}')
                        }
                        _ => return None,
                    };
                    out.push(ch);
                }
                _ => {
                    // Copy the rest of a UTF-8 sequence through.
                    let st = self.i - 1;
                    let len = match c {
                        0..=0x7f => 1,
                        0xc0..=0xdf => 2,
                        0xe0..=0xef => 3,
                        _ => 4,
                    };
                    self.i = st + len;
                    out.push_str(std::str::from_utf8(self.b.get(st..self.i)?).ok()?);
                }
            }
            if pending_high.take().is_some() {
                out.push('\u{fffd}');
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dumps_like_python() {
        // json.dumps(json.loads(src)) in Python gives `want`.
        let src = "{\"a\": [1, 2.5, true, null], \"b\": \"\u{e9}\\n\\\"x\\\"\\u00e9\u{1f600}\\/\"}";
        let want = r#"{"a": [1, 2.5, true, null], "b": "\u00e9\n\"x\"\u00e9\ud83d\ude00/"}"#;
        assert_eq!(Json::parse(src).unwrap().dump(), want);
    }

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
    }

    #[test]
    fn protocol() {
        let p = Path::new("ploceus");
        assert_eq!(handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, p), None);
        assert_eq!(handle("not json", p), None);
        assert_eq!(handle(r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#, p).unwrap(), r#"{"jsonrpc": "2.0", "id": 7, "result": {}}"#);
        assert_eq!(
            handle(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"x"}}"#, p).unwrap(),
            r#"{"jsonrpc": "2.0", "id": 1, "error": {"code": -32602, "message": "unknown tool x"}}"#
        );
        let init = handle(r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#, p).unwrap();
        assert!(init.contains(r#""serverInfo": {"name": "ploceus", "version": "0.1"}"#));
    }
}

#[cfg(test)]
mod changes {
    use super::*;

    #[test]
    fn problems_new_and_gone_since_the_last_build() {
        let before = "built in 5 ms, 2 parts, 0 errors, 2 warnings\nwarning[W0520] parts `a` and `b` overlap: 4.5 mm³\nwarning[W0510] `x` does not change the part\n";
        let after = "built in 6 ms, 2 parts, 0 errors, 2 warnings\nwarning[W0520] parts `a` and `b` overlap: 3.25 mm³\nwarning[W0577] `c` and `a` are locked together\n";
        let m = mark_changes(after, &problems(before), &problems(after));
        assert!(m.starts_with("built in 6 ms, 2 parts, 0 errors, 2 warnings (1 new, 1 gone since the last build)\n"), "{m}");
        // Moved or resized, the same problem is not new.
        assert!(m.contains("\nwarning[W0520] parts `a`"), "{m}");
        assert!(m.contains("\nwarning[W0577] (new) `c` and `a`"), "{m}");
        assert_eq!(mark_changes(before, &problems(before), &problems(before)), before);
    }
}
