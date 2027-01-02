//! What a web address is called and looks like: "Noctua" and its icon for
//! `https://www.noctua.at/en/nf-a4x10`. The shops and makers most links go to are named here; any
//! other says its own name on its front page. Icons are each site's own, fetched from it once and
//! kept in Ploceus's data folder. A site that gives neither is its host and a globe.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use egui::{ColorImage, Context, TextureHandle};
use serde::{Deserialize, Serialize};

/// By the name in the address, in any country (`amazon.de`); or all of it, where that is short or
/// a word others use.
const KNOWN: &[(&str, &str)] = &[
    ("3m.com", "3M"),
    ("80-20", "80/20"),
    ("8020.net", "80/20"),
    ("adafruit", "Adafruit"),
    ("aliexpress", "AliExpress"),
    ("amazon", "Amazon"),
    ("andymark", "AndyMark"),
    ("apple", "Apple"),
    ("arduino", "Arduino"),
    ("bambulab", "Bambu Lab"),
    ("banggood", "Banggood"),
    ("bhphotovideo", "B&H"),
    ("boltdepot", "Bolt Depot"),
    ("bossard", "Bossard"),
    ("bourns", "Bourns"),
    ("cnckitchen", "CNC Kitchen"),
    ("conrad", "Conrad"),
    ("dfrobot", "DFRobot"),
    ("digikey", "DigiKey"),
    ("e3d-online", "E3D"),
    ("ebay", "eBay"),
    ("espressif", "Espressif"),
    ("etsy", "Etsy"),
    ("farnell", "Farnell"),
    ("fastenal", "Fastenal"),
    ("github", "GitHub"),
    ("gobilda", "goBILDA"),
    ("gorillatough", "Gorilla Glue"),
    ("grainger", "Grainger"),
    ("harborfreight", "Harbor Freight"),
    ("hobbyking", "HobbyKing"),
    ("homedepot", "Home Depot"),
    ("igus", "igus"),
    ("ikea", "IKEA"),
    ("iso.org", "ISO"),
    ("jbweld", "J-B Weld"),
    ("lcsc", "LCSC"),
    ("lego", "LEGO"),
    ("loctiteproducts", "Loctite"),
    ("lowes", "Lowe’s"),
    ("makerworld", "MakerWorld"),
    ("mcmaster", "McMaster-Carr"),
    ("microcenter", "Micro Center"),
    ("misumi-ec", "MISUMI"),
    ("molex", "Molex"),
    ("mouser", "Mouser"),
    ("newark", "Newark"),
    ("noctua", "Noctua"),
    ("openbuildspartstore", "OpenBuilds"),
    ("pimoroni", "Pimoroni"),
    ("pololu", "Pololu"),
    ("printables", "Printables"),
    ("prusa3d", "Prusa Research"),
    ("raspberrypi", "Raspberry Pi"),
    ("reichelt", "reichelt"),
    ("revrobotics", "REV Robotics"),
    ("rs-online", "RS"),
    ("ruthex", "ruthex"),
    ("seeedstudio", "Seeed Studio"),
    ("servocity", "ServoCity"),
    ("skf", "SKF"),
    ("sparkfun", "SparkFun"),
    ("st.com", "STMicroelectronics"),
    ("target.com", "Target"),
    ("thepihut", "The Pi Hut"),
    ("thingiverse", "Thingiverse"),
    ("ti.com", "Texas Instruments"),
    ("titebond", "Titebond"),
    ("tme.eu", "TME"),
    ("traxxas", "Traxxas"),
    ("uline", "Uline"),
    ("vexrobotics", "VEX Robotics"),
    ("walmart", "Walmart"),
    ("wikipedia", "Wikipedia"),
    ("wuerth", "Würth"),
    ("zoro", "Zoro"),
];

pub struct Site {
    pub name: String,
    pub icon: Option<TextureHandle>,
}

/// What a site says of itself, as it is kept.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Told {
    name: Option<String>,
    /// It has no icon that could be read.
    plain: bool,
}

enum State {
    Asking,
    Here(Told, Option<ColorImage>),
    Shown(Told, Option<TextureHandle>),
}

static SITES: LazyLock<Mutex<HashMap<String, State>>> = LazyLock::new(Mutex::default);

/// "www.noctua.at" → "noctua.at".
pub fn host(url: &str) -> Option<&str> {
    let h = url.split("://").nth(1)?.split(['/', '?', '#']).next()?.rsplit('@').next()?.split(':').next()?;
    let h = h.strip_prefix("www.").unwrap_or(h);
    // (A name on the web, not a computer on the desk.)
    (h.contains('.') && h.rsplit('.').next().is_some_and(|t| t.len() > 1 && t.chars().all(|c| c.is_ascii_alphabetic()) && !matches!(t, "local" | "localhost" | "internal" | "lan" | "test"))).then_some(h)
}

/// The name in a host: `shop.noctua.at`, `noctua.co.uk` → `noctua`.
fn label(host: &str) -> &str {
    let w: Vec<&str> = host.split('.').collect();
    let two = w.len() > 2 && w[w.len() - 1].len() == 2 && matches!(w[w.len() - 2], "co" | "com" | "org" | "net" | "ac" | "gov" | "edu");
    w[w.len().saturating_sub(if two { 3 } else { 2 })]
}

fn known(host: &str) -> Option<&'static str> {
    let l = label(host);
    KNOWN.iter().find(|(k, _)| if k.contains('.') { host == *k || host.ends_with(&format!(".{k}")) } else { l == *k }).map(|k| k.1)
}

/// What the site of `url` is called, and its icon once that is here.
pub fn of(ctx: &Context, url: &str) -> Site {
    let Some(host) = host(url) else { return Site { name: url.to_string(), icon: None } };
    let name = |t: Option<&Told>| known(host).map(String::from).or_else(|| t?.name.clone()).unwrap_or_else(|| host.to_string());
    let mut all = SITES.lock().unwrap();
    match all.get_mut(host) {
        None => {
            all.insert(host.to_string(), State::Asking);
            if !cfg!(test) {
                ask(ctx, host.to_string());
            }
            Site { name: name(None), icon: None }
        }
        Some(State::Asking) => Site { name: name(None), icon: None },
        Some(s) => {
            if let State::Here(told, img) = s {
                let tex = img.take().map(|i| ctx.load_texture(format!("site:{host}"), i, egui::TextureOptions::LINEAR));
                *s = State::Shown(told.clone(), tex);
            }
            let State::Shown(told, tex) = s else { unreachable!() };
            Site { name: name(Some(told)), icon: tex.clone() }
        }
    }
}

fn folder() -> PathBuf {
    crate::browser_setup::data().join("sites")
}

fn ask(ctx: &Context, host: String) {
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("ploceus-site".into()).spawn(move || {
        let (told, data) = kept(&host).unwrap_or_else(|| {
            let got = fetch(&host);
            if let Some((told, data)) = &got {
                keep(&host, told, data.as_deref());
            }
            got.unwrap_or_default()
        });
        let img = data.and_then(|d| picture(&d));
        SITES.lock().unwrap().insert(host, State::Here(told, img));
        ctx.request_repaint();
    });
}

/// What was fetched before, in the last three months.
fn kept(host: &str) -> Option<(Told, Option<Vec<u8>>)> {
    let f = folder().join(format!("{host}.json"));
    let age = std::fs::metadata(&f).ok()?.modified().ok()?.elapsed().ok()?;
    let told: Told = serde_json::from_str(&std::fs::read_to_string(&f).ok()?).ok()?;
    let days = if told.plain { 7 } else { 90 };
    (age < Duration::from_secs(days * 24 * 3600)).then(|| (told, std::fs::read(folder().join(format!("{host}.icon"))).ok()))
}

fn keep(host: &str, told: &Told, icon: Option<&[u8]>) {
    let d = folder();
    let _ = std::fs::create_dir_all(&d);
    if let Some(i) = icon {
        let _ = std::fs::write(d.join(format!("{host}.icon")), i);
    }
    if let Ok(s) = serde_json::to_string(told) {
        let _ = std::fs::write(d.join(format!("{host}.json")), s);
    }
}

/// What the site says it is called, and its icon. None when it could not be reached.
fn fetch(host: &str) -> Option<(Told, Option<Vec<u8>>)> {
    let agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(12))).user_agent("Mozilla/5.0 (compatible; Ploceus)").build().new_agent();
    let get = |url: &str, most: u64| agent.get(url).call().ok().and_then(|r| r.into_body().with_config().limit(most).read_to_vec().ok());
    let root = format!("https://{host}/");
    let page = get(&root, 3_000_000).or_else(|| get(&format!("https://www.{host}/"), 3_000_000)).map(|b| String::from_utf8_lossy(&b).into_owned());
    let name = page.as_deref().and_then(|p| said(p, host));
    let links = page.as_deref().map(icons).unwrap_or_default();
    let icon = links
        .iter()
        .filter_map(|l| absolute(&root, l))
        .chain([format!("{root}favicon.ico")])
        .take(4)
        .filter_map(|u| get(&u, 1_000_000))
        .find(|d| picture(d).is_some());
    (page.is_some() || icon.is_some()).then(|| (Told { name, plain: icon.is_none() }, icon))
}

fn absolute(root: &str, link: &str) -> Option<String> {
    let link = link.trim();
    if link.starts_with("https://") || link.starts_with("http://") {
        Some(link.to_string())
    } else if let Some(l) = link.strip_prefix("//") {
        Some(format!("https://{l}"))
    } else if link.contains(':') {
        None
    } else {
        Some(format!("{root}{}", link.trim_start_matches(['.', '/'])))
    }
}

/// The tags of a page called `name`, each with what it says.
fn tags<'p>(page: &'p str, name: &str) -> Vec<HashMap<String, &'p str>> {
    let low = page.to_ascii_lowercase();
    let open = format!("<{name}");
    let mut out = vec![];
    let mut at = 0;
    while let Some(i) = low[at..].find(&open) {
        let from = at + i + open.len();
        let Some(n) = low[from..].find('>') else { break };
        at = from + n;
        let mut of = HashMap::new();
        let mut rest = &page[from..at];
        while let Some(eq) = rest.find('=') {
            let key = rest[..eq].trim().rsplit(|c: char| c.is_whitespace()).next().unwrap_or("").to_ascii_lowercase();
            let v = rest[eq + 1..].trim_start();
            let (value, left) = match v.chars().next() {
                Some(q @ ('"' | '\'')) => v[1..].split_once(q).unwrap_or((&v[1..], "")),
                _ => v.split_once(|c: char| c.is_whitespace()).unwrap_or((v, "")),
            };
            of.insert(key, value);
            rest = left;
        }
        out.push(of);
    }
    out
}

/// Its icons, the one best drawn small first.
fn icons(page: &str) -> Vec<String> {
    let mut all: Vec<(u32, String)> = tags(page, "link")
        .into_iter()
        .filter_map(|t| {
            let rel = t.get("rel")?.to_ascii_lowercase();
            let href = plain(t.get("href")?);
            let side: u32 = t.get("sizes").and_then(|s| s.split(['x', 'X']).next()?.parse().ok()).unwrap_or(0);
            let words: Vec<&str> = rel.split_whitespace().collect();
            let far = match () {
                _ if words.contains(&"icon") && (href.contains(".svg") || (32..=96).contains(&side)) => 0,
                _ if words.contains(&"icon") && side == 0 => 1,
                _ if words.iter().any(|w| w.starts_with("apple-touch-icon")) => 2,
                _ if words.contains(&"icon") => 3,
                _ => return None,
            };
            Some((far, href))
        })
        .collect();
    all.sort_by_key(|a| a.0);
    all.into_iter().map(|a| a.1).collect()
}

/// What a page says its site is called, if that is a name and not a sentence; or the piece of its
/// title that is what its address says too.
fn said(page: &str, host: &str) -> Option<String> {
    let meta = tags(page, "meta");
    let of = |keys: &[&str]| meta.iter().find(|t| ["property", "name"].iter().any(|k| t.get(*k).is_some_and(|v| keys.contains(&v.to_ascii_lowercase().as_str())))).and_then(|t| t.get("content")).map(|c| plain(c));
    let short = |s: &String| !s.is_empty() && s.chars().count() <= 26 && !s.contains("://");
    if let Some(n) = [&["og:site_name"][..], &["application-name", "apple-mobile-web-app-title"]].into_iter().find_map(|k| of(k).filter(short)) {
        return Some(n);
    }
    let low = page.to_ascii_lowercase();
    let from = low.find("<title")?;
    let from = from + low[from..].find('>')? + 1;
    let title = plain(&page[from..from + low[from..].find('<')?]);
    let bare = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let label = bare(label(host));
    title.split(['|', '–', '—', ':', '·', '•']).flat_map(|p| p.split(" - ")).map(|p| p.trim().to_string()).find(|p| short(p) && bare(p) == label)
}

/// Text without a page's marks for signs.
fn plain(s: &str) -> String {
    let s = s.replace("&amp;", "&").replace("&#39;", "’").replace("&#x27;", "’").replace("&apos;", "’").replace("&quot;", "\"").replace("&nbsp;", " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A picture as it comes from a site, 32 to 64 across.
fn picture(data: &[u8]) -> Option<ColorImage> {
    const SIDE: u32 = 48;
    if let Ok(img) = image::load_from_memory(data) {
        let (w, h) = (img.width(), img.height());
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            return None;
        }
        let img = if w > SIDE || h > SIDE { img.resize(SIDE, SIDE, image::imageops::FilterType::CatmullRom) } else { img }.to_rgba8();
        let seen = img.pixels().any(|p| p.0[3] > 20);
        return seen.then(|| ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img));
    }
    // (It may name no files of this computer.)
    use resvg::usvg;
    let still = usvg::Resolvers { image_href: usvg::ImageHrefResolver { resolve_string: Box::new(|_, _, _| None), ..Default::default() }, ..Default::default() };
    let text = std::str::from_utf8(data).ok().filter(|t| t.contains("<svg"))?;
    let tree = usvg::Tree::from_str(text, &usvg::Options::default(), &still).ok()?;
    let size = tree.size();
    let k = SIDE as f32 / size.width().max(size.height());
    let mut map = resvg::tiny_skia::Pixmap::new((size.width() * k).ceil() as u32, (size.height() * k).ceil() as u32)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(k, k), &mut map.as_mut());
    map.data().chunks(4).any(|p| p[3] > 20).then(|| ColorImage::from_rgba_premultiplied([map.width() as usize, map.height() as usize], map.data()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_called_what_people_call_it() {
        let of = |u: &str| host(u).and_then(known);
        assert_eq!(of("https://www.amazon.co.uk/dp/B0"), Some("Amazon"));
        assert_eq!(of("https://shop.pololu.com/product/1"), Some("Pololu"));
        assert_eq!(of("https://www.ti.com/lit/ds"), Some("Texas Instruments"));
        assert_eq!(of("https://www.konti.com/a"), None);
        assert_eq!(host("https://user@www.noctua.at:443/en?x"), Some("noctua.at"));
        assert_eq!(host("http://127.0.0.1:8080/a").or(host("http://printer.local/")), None);
    }

    #[test]
    fn a_page_says_its_name_and_icon() {
        let page = r#"<head><TITLE>High-end fans &amp; more | Acme Bolts</TITLE>
<link rel="apple-touch-icon" href="/t.png"><link href='//cdn.acme.com/i.svg?v=1' rel='shortcut icon'><link rel=icon sizes="16x16" href=/s.ico>"#;
        assert_eq!(said(page, "acmebolts.com").as_deref(), Some("Acme Bolts"));
        assert_eq!(said(page, "other.com"), None);
        assert_eq!(said(&format!(r#"{page}<meta property="og:site_name" content="Acme&#39;s">"#), "other.com").as_deref(), Some("Acme’s"));
        let i = icons(page);
        assert_eq!(absolute("https://acme.com/", &i[0]).as_deref(), Some("https://cdn.acme.com/i.svg?v=1"));
        assert_eq!(absolute("https://acme.com/", &i[1]).as_deref(), Some("https://acme.com/t.png"));
        assert!(picture(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#f00"/></svg>"##).is_some());
        assert!(picture(b"<html>not found</html>").is_none());
    }
}
