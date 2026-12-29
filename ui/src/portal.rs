//! What the desktop's portal asks the user on Ploceus's behalf: a file, a place to save one, a color.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use serde::Serialize;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Value};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
static TURN: AtomicU32 = AtomicU32::new(0);

pub type Options = HashMap<&'static str, Value<'static>>;

/// Ask, and wait for the answer (none: it was given up). `body` has what the call takes, with the
/// options it adds to. An error where the desktop has none of it.
pub fn ask<B: Serialize + DynamicType>(interface: &str, method: &str, body: impl FnOnce(Options) -> B) -> zbus::Result<Option<HashMap<String, OwnedValue>>> {
    let bus = Connection::session()?;
    let token = format!("ploceus{}", TURN.fetch_add(1, Ordering::Relaxed));
    let me = bus.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    // (Listening first, so that the answer does not come before one does.)
    let request = Proxy::new(&bus, DESKTOP, format!("/org/freedesktop/portal/desktop/request/{me}/{token}"), "org.freedesktop.portal.Request")?;
    let mut answers = request.receive_signal("Response")?;
    let portal = Proxy::new(&bus, DESKTOP, "/org/freedesktop/portal/desktop", format!("org.freedesktop.portal.{interface}"))?;
    let _: OwnedObjectPath = portal.call(method, &body(HashMap::from([("handle_token", Value::from(token))])))?;
    let answer = answers.next().ok_or(zbus::Error::InvalidReply)?;
    let (how, got) = answer.body().deserialize::<(u32, HashMap<String, OwnedValue>)>()?;
    match how {
        0 => Ok(Some(got)),
        1 => Ok(None),
        _ => Err(zbus::Error::Failure("the desktop did not ask".into())),
    }
}

/// Pick a design to open, or, with the name it starts with, where one is saved.
pub fn pick_file(title: &str, folder: &std::path::Path, save: Option<&str>) -> zbus::Result<Option<PathBuf>> {
    let mut start = folder.as_os_str().as_encoded_bytes().to_vec();
    start.push(0);
    let got = ask("FileChooser", if save.is_some() { "SaveFile" } else { "OpenFile" }, |mut o| {
        o.insert("current_folder", Value::from(start));
        match save {
            Some(name) => o.insert("current_name", Value::from(name.to_string())),
            None => o.insert("filters", Value::from(vec![("Ploceus designs", vec![(0u32, "*.weave")])])),
        };
        ("", title, o)
    })?;
    let Some(got) = got else { return Ok(None) };
    let uris = <Vec<String>>::try_from(got.get("uris").ok_or(zbus::Error::InvalidReply)?.try_clone()?)?;
    uris.first().and_then(|u| path_of(u)).map(Some).ok_or(zbus::Error::InvalidReply)
}

/// The path in a `file://` address.
fn path_of(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < rest.len() {
        let hex = rest.get(i + 1..i + 3).filter(|_| rest[i] == b'%').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(rest[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    Some(std::os::unix::ffi::OsStringExt::from_vec(out)).map(|s: std::ffi::OsString| s.into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_picked_file_is_read_from_its_address() {
        assert_eq!(super::path_of("file:///a/Yarn%20winder%20%C3%A9").unwrap(), std::path::Path::new("/a/Yarn winder é"));
        assert_eq!(super::path_of("file:///a/100%").unwrap(), std::path::Path::new("/a/100%"));
        assert!(super::path_of("https://a").is_none());
    }
}
