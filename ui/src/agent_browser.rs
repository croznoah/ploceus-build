//! The agent's browser tools, ported from the old app's `agent-browser.js`:
//! `browser_open`, `browser_read`, `browser_action`, `web_search` and
//! `download`. Each returns what the agent sees: a text digest of the page
//! (product data, specs, lines with measurements, images, PDF links, clickable
//! elements, page text) and a screenshot.
//!
//! Calls block, so the agent loop runs them on its own thread. Input is sent
//! as real mouse and key events; nothing here solves bot checks (see
//! `BLOCKED_NOTE`).

use crate::browser_engine::{Engine, engine};
use crate::browser_proto::{self as proto, Cmd, KeyKind, MouseKind, Nav};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What one tool call returns to the agent.
pub struct PageView {
    pub text: String,
    /// JPEG, at most 1280 px on a side.
    pub image: Option<Vec<u8>>,
    pub blocked: bool,
}

impl PageView {
    fn text(text: impl Into<String>) -> Self {
        Self { text: text.into(), image: None, blocked: false }
    }
}

const BLOCKED_NOTE: &str = "POSSIBLY BLOCKED: the page looks like a bot check or access-denied page. Do not try to solve challenges. Find the same information elsewhere (manufacturer site, other retailers, search). Only if it exists nowhere else, end your turn with a reply asking the user to complete the check in the Browser panel.";

fn looks_blocked(title: &str, text: &str) -> bool {
    let head: String = text.chars().take(2500).collect();
    let s = format!("{title}\n{head}").to_lowercase();
    const PATTERNS: &[&str] = &[
        "access denied",
        "verify you are human",
        "verify that you are human",
        "verify you are a human",
        "verify that you are a human",
        "are you a robot",
        "are you a human",
        "unusual traffic",
        "captcha",
        "press & hold",
        "press and hold",
        "request blocked",
        "attention required",
        "pardon our interruption",
        "bot detection",
    ];
    PATTERNS.iter().any(|p| s.contains(p))
}

/// Runs in the page. Indexes clickable elements with data-ploceus-id and returns a
/// structured digest. Reads visible content only: no form values or cookies.
const EXTRACT: &str = r#"(() => {
  const clean = (s) => (s || "").replace(/\s+/g, " ").trim();
  document.querySelectorAll("[data-ploceus-id]").forEach((e) => e.removeAttribute("data-ploceus-id"));
  const root = document.querySelector("main") || document.body;
  const shown = (el) => {
    const r = el.getBoundingClientRect();
    const cs = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && cs.visibility !== "hidden" && cs.display !== "none";
  };
  let product = null;
  for (const s of document.querySelectorAll('script[type="application/ld+json"]')) {
    try {
      const walk = (o) => {
        if (!o || typeof o !== "object") return;
        if (Array.isArray(o)) return o.forEach(walk);
        const t = [].concat(o["@type"] || []);
        if (t.includes("Product") && !product)
          product = {
            name: o.name, brand: o.brand?.name || o.brand, model: o.model || o.mpn, sku: o.sku,
            description: clean(o.description).slice(0, 800),
            images: [].concat(o.image || []).slice(0, 12).map((i) => (typeof i === "string" ? i : i?.url)).filter(Boolean),
          };
        Object.values(o).forEach(walk);
      };
      walk(JSON.parse(s.textContent));
    } catch {}
  }
  const specs = [];
  for (const row of document.querySelectorAll("tr, dt")) {
    const cells = row.matches("tr") ? [...row.cells] : [row, row.nextElementSibling];
    if (cells.length !== 2) continue;
    const [a, b] = cells.map((el) => clean(el?.innerText));
    if (a && b && a.length < 80 && b.length < 160) specs.push(a + ": " + b);
    if (specs.length >= 80) break;
  }
  const lines = ((root && root.innerText) || "").split("\n").map(clean).filter(Boolean);
  const dims = [...new Set(lines.filter((s) => s.length < 180 && /\d\s*(?:mm|cm|in\b|inch|ft\b|"|”|°|gauge|lb)/i.test(s)))].slice(0, 50);
  const best = (img) => {
    const set = img.getAttribute("srcset") || img.getAttribute("data-srcset") || "";
    let top = img.currentSrc || img.src || img.getAttribute("data-src") || "", w = 0;
    for (const part of set.split(",")) {
      const [u, d] = part.trim().split(/\s+/);
      const n = parseFloat(d) || 0;
      if (u && n > w) { w = n; top = new URL(u, location.href).href; }
    }
    return top;
  };
  const seen = new Set(), images = [];
  for (const img of document.querySelectorAll("img")) {
    const src = best(img);
    if (!/^https?:/.test(src) || /\.svg(\?|$)/i.test(src) || seen.has(src)) continue;
    const r = img.getBoundingClientRect();
    if ((img.naturalWidth && img.naturalWidth < 50) || (r.width && r.width < 30)) continue;
    seen.add(src);
    images.push({ src, alt: clean(img.alt).slice(0, 100), w: img.naturalWidth, h: img.naturalHeight, shown: Math.round(r.width) + "x" + Math.round(r.height) });
    if (images.length >= 40) break;
  }
  for (const u of product?.images || []) if (!seen.has(u)) { seen.add(u); images.push({ src: u, alt: "product data", w: 0, h: 0, shown: "-" }); }
  const links = [], pdfs = [], hrefs = new Set();
  for (const a of document.querySelectorAll("a[href]")) {
    const href = a.href;
    if (!/^https?:/.test(href) || hrefs.has(href)) continue;
    hrefs.add(href);
    const text = clean(a.innerText || a.getAttribute("aria-label")).slice(0, 90);
    if (/\.pdf(\?|#|$)/i.test(href)) pdfs.push({ text, href });
    else if (text && shown(a) && links.length < 60) links.push({ text, href });
  }
  const clickables = [];
  const sel = 'button, [role="button"], [role="tab"], summary, a[href], input:not([type="hidden"]), textarea, select, [onclick]';
  for (const el of document.querySelectorAll(sel)) {
    if (!shown(el)) continue;
    const label = clean(el.innerText || el.getAttribute("aria-label") || el.getAttribute("placeholder") || el.getAttribute("title") || el.value || "").slice(0, 70);
    const typeable = el.matches("input, textarea") && !/^(submit|button|checkbox|radio|file|image|reset)$/i.test(el.type || "");
    if (!label && !typeable) continue;
    const id = clickables.length;
    el.setAttribute("data-ploceus-id", String(id));
    clickables.push({ id, tag: el.tagName.toLowerCase(), label: label || "(text field)", typeable });
    if (clickables.length >= 90) break;
  }
  return {
    url: location.href, title: document.title, product, specs, dims, images, links, pdfs, clickables,
    text: lines.join("\n").slice(0, 9000),
    scroll: { y: Math.round(scrollY), h: document.documentElement.scrollHeight, vh: innerHeight },
  };
})()"#;

pub struct AgentBrowser {
    last_digest: Option<Value>,
}

impl Default for AgentBrowser {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentBrowser {
    pub fn new() -> Self {
        Self { last_digest: None }
    }

    fn engine(&self) -> Result<&'static Engine, String> {
        let e = engine();
        e.touch_agent();
        e.start_and_wait(Duration::from_secs(20))?;
        Ok(e)
    }

    /// Wait for the page to finish loading, then a moment for client-side rendering.
    fn settle(&self, e: &Engine, max: Duration) {
        let start = Instant::now();
        while e.state().loading && start.elapsed() < max {
            std::thread::sleep(Duration::from_millis(200));
        }
        std::thread::sleep(Duration::from_millis(900));
    }

    /// Wait until a navigation has begun (or `max` passed).
    fn await_navigation(&self, e: &Engine, before_url: &str, max: Duration) {
        let start = Instant::now();
        while start.elapsed() < max {
            let s = e.state();
            if s.loading || s.url != before_url {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn eval(&self, e: &Engine, code: &str) -> Result<Value, String> {
        let raw = e.eval(code, Duration::from_secs(10))?;
        serde_json::from_str(&raw).map_err(|err| err.to_string())
    }

    pub fn open(&mut self, url: &str) -> PageView {
        let e = match self.engine() {
            Ok(e) => e,
            Err(err) => return PageView::text(format!("Could not open {url}: {err}")),
        };
        let url = if url.starts_with("http://") || url.starts_with("https://") { url.to_string() } else { format!("https://{url}") };
        let before = e.state().url;
        e.send(Cmd::Open { url: url.clone() });
        self.await_navigation(e, &before, Duration::from_secs(5));
        self.settle(e, Duration::from_secs(20));
        let s = e.state();
        if !s.error.is_empty() && !s.url.starts_with("http") {
            return PageView::text(format!("Could not open {url}: {}", s.error));
        }
        self.describe(true)
    }

    pub fn read(&mut self) -> PageView {
        if self.engine().is_err() {
            return PageView::text("The browser has no page open. Use browser_open first.");
        }
        self.describe(true)
    }

    fn digest(&mut self) -> Value {
        let e = engine();
        let d = self.eval(e, EXTRACT).unwrap_or_else(|err| {
            let s = e.state();
            serde_json::json!({ "url": s.url, "title": s.title, "text": "", "error": err })
        });
        self.last_digest = Some(d.clone());
        d
    }

    /// Many bot checks (Cloudflare's "Just a moment...", eBay's interruption
    /// page) pass by themselves after their script has run for a few seconds
    /// in a real browser. Give them that time before calling the page blocked.
    fn let_check_pass(&self, e: &Engine) {
        let start = Instant::now();
        let mut was_blocked = false;
        while start.elapsed() < Duration::from_secs(15) {
            let s = e.state();
            let blocked = s.status >= 400 || looks_blocked(&s.title, "");
            if !blocked && !s.loading {
                if was_blocked {
                    self.settle(e, Duration::from_secs(10));
                }
                return;
            }
            was_blocked = true;
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    pub fn describe(&mut self, with_shot: bool) -> PageView {
        self.let_check_pass(engine());
        let d = self.digest();
        let st = engine().state();
        let s = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let arr = |k: &str| d.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        let text = s("text");
        let blocked = (st.status >= 400 || looks_blocked(&s("title"), &text)) && text.chars().count() < 4000;
        let mut out = vec![format!("URL: {}", s("url")), format!("Title: {}", s("title"))];
        if st.status != 0 {
            out.push(format!("HTTP {}", st.status));
        }
        if blocked {
            out.push(BLOCKED_NOTE.into());
        }
        if let Some(p) = d.get("product").filter(|p| !p.is_null()) {
            out.push(format!("PRODUCT DATA: {p}"));
        }
        let lines = |k: &str| arr(k).iter().filter_map(|v| v.as_str().map(String::from)).collect::<Vec<_>>();
        let specs = lines("specs");
        if !specs.is_empty() {
            out.push(format!("SPECS:\n{}", specs.join("\n")));
        }
        let dims = lines("dims");
        if !dims.is_empty() {
            out.push(format!("LINES WITH MEASUREMENTS:\n{}", dims.join("\n")));
        }
        let images = arr("images");
        if !images.is_empty() {
            let rows: Vec<String> = images
                .iter()
                .enumerate()
                .map(|(i, im)| {
                    let g = |k: &str| im.get(k).cloned().unwrap_or(Value::Null);
                    let alt = g("alt").as_str().unwrap_or("").to_string();
                    let w = g("w").as_u64().unwrap_or(0);
                    format!(
                        "[{i}] {}{} shown {} | {}",
                        if alt.is_empty() { String::new() } else { format!("{alt} | ") },
                        if w > 0 { format!("{w}x{}", g("h").as_u64().unwrap_or(0)) } else { String::new() },
                        g("shown").as_str().unwrap_or(""),
                        g("src").as_str().unwrap_or("")
                    )
                })
                .collect();
            out.push(format!("IMAGES (download with download, by index or URL):\n{}", rows.join("\n")));
        }
        let pdfs = arr("pdfs");
        if !pdfs.is_empty() {
            let rows: Vec<String> = pdfs
                .iter()
                .map(|p| {
                    let t = p.get("text").and_then(Value::as_str).filter(|t| !t.is_empty()).unwrap_or("(pdf)");
                    format!("{t} | {}", p.get("href").and_then(Value::as_str).unwrap_or(""))
                })
                .collect();
            out.push(format!("PDF LINKS:\n{}", rows.join("\n")));
        }
        let clickables = arr("clickables");
        if !clickables.is_empty() {
            let rows: Vec<String> = clickables
                .iter()
                .map(|c| {
                    format!(
                        "#{} {}{}: {}",
                        c.get("id").and_then(Value::as_u64).unwrap_or(0),
                        c.get("tag").and_then(Value::as_str).unwrap_or(""),
                        if c.get("typeable").and_then(Value::as_bool).unwrap_or(false) { " [typeable]" } else { "" },
                        c.get("label").and_then(Value::as_str).unwrap_or("")
                    )
                })
                .collect();
            out.push(format!("CLICKABLE (browser_action click/type by id):\n{}", rows.join("\n")));
        }
        let links = arr("links");
        if !links.is_empty() {
            let rows: Vec<String> = links
                .iter()
                .take(40)
                .map(|l| format!("{} | {}", l.get("text").and_then(Value::as_str).unwrap_or(""), l.get("href").and_then(Value::as_str).unwrap_or("")))
                .collect();
            out.push(format!("LINKS:\n{}", rows.join("\n")));
        }
        if let Some(sc) = d.get("scroll") {
            let n = |k: &str| sc.get(k).and_then(Value::as_i64).unwrap_or(0);
            out.push(format!("Scroll position {}/{} (viewport {})", n("y"), n("h"), n("vh")));
        }
        if let Some(err) = d.get("error").and_then(Value::as_str) {
            out.push(format!("(Could not read the page: {err})"));
        }
        out.push(format!("PAGE TEXT:\n{text}"));
        let mut text = out.join("\n\n");
        if text.len() > 24000 {
            let mut cut = 24000;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
        }
        let image = if with_shot { self.screenshot() } else { None };
        PageView { text, image, blocked }
    }

    /// The page as the agent sees it: JPEG, at most 1280 px on a side.
    pub fn screenshot(&self) -> Option<Vec<u8>> {
        let f = engine().frame()?;
        let img = image::RgbaImage::from_raw(f.w as u32, f.h as u32, f.rgba.clone())?;
        let img = image::DynamicImage::ImageRgba8(img);
        let img = if f.w > 1280 || f.h > 1280 { img.resize(1280, 1280, image::imageops::FilterType::Triangle) } else { img };
        let mut out = Vec::new();
        let rgb = img.to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 78).encode_image(&rgb).ok()?;
        Some(out)
    }

    fn center(&self, e: &Engine, id: u64) -> Option<(i32, i32)> {
        let code = format!(
            r#"(() => {{ const el = document.querySelector('[data-ploceus-id="{id}"]');
              if (!el) return null; el.scrollIntoView({{ block: "center", inline: "center" }});
              const r = el.getBoundingClientRect(); return {{ x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }}; }})()"#
        );
        let v = self.eval(e, &code).ok()?;
        Some((v.get("x")?.as_i64()? as i32, v.get("y")?.as_i64()? as i32))
    }

    fn press_enter(&self, e: &Engine) {
        e.send(Cmd::Focus { on: true });
        let k = proto::keys::enter();
        e.send(Cmd::Key { kind: KeyKind::Down, vk: k.vk, native: k.native, ch: 13, mods: 0 });
        e.send(Cmd::Key { kind: KeyKind::Char, vk: k.vk, native: k.native, ch: 13, mods: 0 });
        e.send(Cmd::Key { kind: KeyKind::Up, vk: k.vk, native: k.native, ch: 13, mods: 0 });
    }

    /// `action`: click, type, enter, scroll, back or forward.
    pub fn action(&mut self, action: &str, id: Option<u64>, text: &str, amount: Option<i64>, submit: bool) -> PageView {
        let e = match self.engine() {
            Ok(e) => e,
            Err(err) => return PageView::text(err),
        };
        let before = e.state();
        match action {
            "back" => {
                if before.can_back {
                    e.send(Cmd::Nav { action: Nav::Back });
                }
            }
            "forward" => {
                if before.can_forward {
                    e.send(Cmd::Nav { action: Nav::Forward });
                }
            }
            "scroll" => {
                let dy = amount.filter(|a| *a != 0).unwrap_or(800);
                let y0 = self.eval(e, "scrollY").ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
                e.send(Cmd::Mouse { kind: MouseKind::Move, x: 400, y: 300, button: Default::default(), clicks: 0, mods: 0, dx: 0, dy: 0 });
                e.send(Cmd::Mouse { kind: MouseKind::Wheel, x: 400, y: 300, button: Default::default(), clicks: 0, mods: 0, dx: 0, dy: -dy as i32 });
                std::thread::sleep(Duration::from_millis(500));
                // Wheel events need a painted view; fall back to script scrolling.
                let y1 = self.eval(e, "scrollY").ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
                if y1 == y0 {
                    let _ = self.eval(e, &format!("window.scrollBy(0, {dy})"));
                }
            }
            "click" | "type" => {
                if self.last_digest.is_none() {
                    self.digest();
                }
                let Some(id) = id else { return PageView::text("click and type need an element id from CLICKABLE.") };
                let Some((x, y)) = self.center(e, id) else {
                    return PageView::text(format!("No element #{id} on this page. Call browser_read to refresh the element list."));
                };
                std::thread::sleep(Duration::from_millis(250));
                let m = |kind| Cmd::Mouse { kind, x, y, button: Default::default(), clicks: 1, mods: 0, dx: 0, dy: 0 };
                e.send(m(MouseKind::Move));
                e.send(m(MouseKind::Down));
                e.send(m(MouseKind::Up));
                if action == "type" {
                    // An offscreen page takes text only while it has keyboard focus.
                    e.send(Cmd::Focus { on: true });
                    std::thread::sleep(Duration::from_millis(150));
                    let _ = self.eval(
                        e,
                        &format!(r#"(() => {{ const el = document.querySelector('[data-ploceus-id="{id}"]'); if (el) {{ el.focus(); if ("value" in el) el.value = ""; }} }})()"#),
                    );
                    type_text(e, text);
                    if submit {
                        self.press_enter(e);
                    }
                }
            }
            "enter" => self.press_enter(e),
            _ => return PageView::text("Unknown action. Use click, type, enter, scroll, back or forward."),
        }
        std::thread::sleep(Duration::from_millis(700));
        self.settle(e, Duration::from_secs(15));
        self.describe(true)
    }

    pub fn search(&mut self, query: &str) -> PageView {
        let e = match self.engine() {
            Ok(e) => e,
            Err(err) => return PageView::text(err),
        };
        let q = encode(query);
        let engines = [
            (
                format!("https://html.duckduckgo.com/html/?q={q}"),
                r#"[...document.querySelectorAll(".result")].slice(0, 10).map((r) => ({ title: r.querySelector(".result__a")?.innerText?.trim(), url: (() => { const a = r.querySelector(".result__a"); if (!a) return ""; try { const u = new URL(a.href); return u.searchParams.get("uddg") || a.href; } catch { return a.href; } })(), snippet: r.querySelector(".result__snippet")?.innerText?.trim() })).filter((r) => r.title && r.url)"#,
            ),
            (
                format!("https://www.bing.com/search?q={q}"),
                r#"[...document.querySelectorAll("li.b_algo")].slice(0, 10).map((r) => ({ title: r.querySelector("h2")?.innerText?.trim(), url: r.querySelector("h2 a")?.href, snippet: r.querySelector("p, .b_caption")?.innerText?.trim() })).filter((r) => r.title && r.url)"#,
            ),
        ];
        for (url, pick) in engines {
            let before = e.state().url;
            e.send(Cmd::Open { url });
            self.await_navigation(e, &before, Duration::from_secs(5));
            self.settle(e, Duration::from_secs(10));
            let results = self.eval(e, pick).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
            if !results.is_empty() {
                let rows: Vec<String> = results
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        let g = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or("");
                        let snippet: String = g("snippet").chars().take(240).collect();
                        format!("{}. {}\n   {}\n   {snippet}", i + 1, g("title"), g("url"))
                    })
                    .collect();
                return PageView::text(format!("Search results for \"{query}\":\n{}", rows.join("\n")));
            }
        }
        PageView::text(format!("No search results for \"{query}\". Try different words, or open a site directly."))
    }

    /// Download URLs (or image indices from the last digest) into `dir` with the
    /// browser's cookies. PDFs are saved as they are; images become PNG or JPEG.
    pub fn download(&mut self, refs: &[String], dir: &Path) -> (Vec<Saved>, Vec<String>) {
        let mut saved = Vec::new();
        let mut failures = Vec::new();
        let e = match self.engine() {
            Ok(e) => e,
            Err(err) => return (saved, vec![err]),
        };
        if let Err(err) = std::fs::create_dir_all(dir) {
            return (saved, vec![err.to_string()]);
        }
        let referer = e.state().url;
        let mut n = std::fs::read_dir(dir).map(|d| d.count()).unwrap_or(0);
        for r in refs.iter().take(8) {
            let url = if r.chars().all(|c| c.is_ascii_digit()) {
                let i: usize = r.parse().unwrap_or(usize::MAX);
                self.last_digest.as_ref().and_then(|d| d.get("images")?.get(i)?.get("src")?.as_str().map(String::from))
            } else {
                Some(r.clone())
            }
            .map(|u| u.replace("&amp;", "&"));
            let Some(url) = url.filter(|u| u.starts_with("http://") || u.starts_with("https://")) else {
                failures.push(format!("{r}: not a URL or image index"));
                continue;
            };
            let same_origin = origin(&referer).is_some_and(|o| Some(o) == origin(&url));
            let base: String = url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("file").chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).take(60).collect();
            let base = if base.is_empty() { "file".to_string() } else { base };
            n += 1;
            let stem = format!("{n:02}-{}", base.rsplit_once('.').map(|(a, _)| a).unwrap_or(&base));
            let tmp = dir.join(format!(".{stem}.part"));
            let got = e.fetch(&url, if same_origin { &referer } else { "" }, &tmp, 40_000_000, Duration::from_secs(60));
            let result = got.and_then(|(mime, _)| finish_download(&tmp, dir, &stem, &mime, &url));
            let _ = std::fs::remove_file(&tmp);
            match result {
                Ok(s) => saved.push(s),
                Err(err) => failures.push(format!("{url}: {err}")),
            }
        }
        (saved, failures)
    }
}

pub struct Saved {
    pub url: String,
    pub file: PathBuf,
    pub kind: &'static str,
    pub size: Option<(u32, u32)>,
}

fn finish_download(tmp: &Path, dir: &Path, stem: &str, mime: &str, url: &str) -> Result<Saved, String> {
    let bytes = std::fs::read(tmp).map_err(|e| e.to_string())?;
    if mime.contains("pdf") || bytes.starts_with(b"%PDF") {
        let file = dir.join(format!("{stem}.pdf"));
        std::fs::write(&file, &bytes).map_err(|e| e.to_string())?;
        return Ok(Saved { url: url.into(), file, kind: "pdf", size: None });
    }
    let lower = url.to_lowercase();
    let looks_image = mime.starts_with("image/") || [".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif"].iter().any(|x| lower.split('?').next().unwrap_or("").ends_with(x));
    if !looks_image {
        return Err(format!("unsupported type {}", if mime.is_empty() { "unknown" } else { mime }));
    }
    // Normalize to PNG/JPEG so every tool can read it, on white like a page.
    let format = image::guess_format(&bytes).map_err(|_| format!("unsupported image type {mime}"))?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("could not read the image: {e}"))?;
    let (w, h) = (img.width(), img.height());
    let file = if format == image::ImageFormat::Png {
        let file = dir.join(format!("{stem}.png"));
        img.save_with_format(&file, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        file
    } else {
        let mut rgb = image::RgbImage::new(w, h);
        for (x, y, p) in img.to_rgba8().enumerate_pixels() {
            let a = p[3] as u32;
            let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
            rgb.put_pixel(x, y, image::Rgb([mix(p[0]), mix(p[1]), mix(p[2])]));
        }
        let file = dir.join(format!("{stem}.jpg"));
        let mut out = std::fs::File::create(&file).map_err(|e| e.to_string())?;
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(&rgb).map_err(|e| e.to_string())?;
        file
    };
    Ok(Saved { url: url.into(), file, kind: "image", size: Some((w, h)) })
}

fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    Some(format!("{scheme}://{host}").to_lowercase())
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Type text as a person would: key down, character, key up for each one,
/// with Shift held where needed and a short, uneven pause between keys.
/// Characters a US keyboard has no key for go in as character events alone.
fn type_text(e: &Engine, text: &str) {
    let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(7) | 1;
    let mut pause = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        std::thread::sleep(Duration::from_millis(18 + (seed % 40) as u64));
    };
    let shift = proto::keys::shift();
    for c in text.chars() {
        let mut units = [0u16; 2];
        let units = c.encode_utf16(&mut units);
        match proto::key_for_char(c) {
            Some((k, shifted)) => {
                let mods = if shifted { proto::mods::SHIFT } else { 0 };
                if shifted {
                    e.send(Cmd::Key { kind: KeyKind::Down, vk: shift.vk, native: shift.native, ch: 0, mods });
                }
                e.send(Cmd::Key { kind: KeyKind::Down, vk: k.vk, native: k.native, ch: 0, mods });
                e.send(Cmd::Key { kind: KeyKind::Char, vk: k.vk, native: k.native, ch: units[0], mods });
                e.send(Cmd::Key { kind: KeyKind::Up, vk: k.vk, native: k.native, ch: 0, mods });
                if shifted {
                    e.send(Cmd::Key { kind: KeyKind::Up, vk: shift.vk, native: shift.native, ch: 0, mods: 0 });
                }
            }
            None => {
                for u in units.iter() {
                    e.send(Cmd::Key { kind: KeyKind::Char, vk: 0, native: 0, ch: *u, mods: 0 });
                }
            }
        }
        pause();
    }
}

/// Test hook: `ploceus-build --browse "open example.com ;; read ;; shot /tmp/a.jpg"`.
/// Runs the agent's browser tools without the window and prints what the
/// agent would get back. Steps: `open URL`, `read`, `search WORDS`, `click ID`,
/// `type ID TEXT` (`type! ID TEXT` submits), `enter`, `scroll [PX]`, `back`,
/// `forward`, `download DIR REF...`, `shot FILE`, `wait SECONDS`.
pub fn cli(script: &str) -> i32 {
    crate::browser_setup::start_headless();
    let mut b = AgentBrowser::new();
    let print = |label: &str, v: &PageView| {
        println!("===== {label}{}", if v.blocked { " [blocked]" } else { "" });
        println!("{}", v.text);
        if let Some(img) = &v.image {
            println!("(screenshot {} KB)", img.len() / 1024);
        }
    };
    for step in script.split(";;").map(str::trim).filter(|s| !s.is_empty()) {
        let (cmd, arg) = step.split_once(' ').map(|(a, b)| (a, b.trim())).unwrap_or((step, ""));
        let t = Instant::now();
        match cmd {
            "open" => print(step, &b.open(arg)),
            "read" => print(step, &b.read()),
            "search" => print(step, &b.search(arg)),
            "click" => print(step, &b.action("click", arg.parse().ok(), "", None, false)),
            "type" | "type!" => {
                let (id, text) = arg.split_once(' ').unwrap_or((arg, ""));
                print(step, &b.action("type", id.parse().ok(), text, None, cmd == "type!"));
            }
            "enter" | "back" | "forward" => print(step, &b.action(cmd, None, "", None, false)),
            "scroll" => print(step, &b.action("scroll", None, "", arg.parse().ok(), false)),
            "download" => {
                let mut parts = arg.split_whitespace();
                let dir = PathBuf::from(parts.next().unwrap_or("."));
                let refs: Vec<String> = parts.map(String::from).collect();
                let (saved, failed) = b.download(&refs, &dir);
                println!("===== {step}");
                for s in saved {
                    println!("saved {} {} {:?} <- {}", s.kind, s.file.display(), s.size, s.url);
                }
                for f in failed {
                    println!("failed {f}");
                }
            }
            "shot" => {
                let ok = b.screenshot().map(|j| std::fs::write(arg, j).is_ok()).unwrap_or(false);
                println!("===== {step}: {}", if ok { "saved" } else { "no frame" });
            }
            "wait" => std::thread::sleep(Duration::from_secs_f64(arg.parse().unwrap_or(1.0))),
            _ => println!("===== unknown step: {step}"),
        }
        eprintln!("[{cmd}: {:.2}s]", t.elapsed().as_secs_f64());
    }
    engine().stop();
    std::thread::sleep(Duration::from_millis(600));
    0
}
