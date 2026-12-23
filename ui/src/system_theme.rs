//! Whether the desktop is dark, for the System theme. macOS and Windows tell the window; on Linux
//! nobody does (winit has no word of it on Wayland), so the desktop's settings portal is asked,
//! and listened to for as long as Ploceus runs.

#[cfg(target_os = "linux")]
mod portal {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc;
    use zbus::zvariant::{OwnedValue, Value};

    const SPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "color-scheme";
    /// The portal's own numbers: 1 is dark, 2 light, 0 no preference (or nothing heard yet).
    static SCHEME: AtomicU32 = AtomicU32::new(0);

    pub fn dark() -> bool {
        SCHEME.load(Ordering::Relaxed) == 1
    }

    /// (`Read` wraps the value in one variant more than the signal does.)
    pub(super) fn number(v: &Value) -> Option<u32> {
        match v {
            Value::U32(n) => Some(*n),
            Value::Value(v) => number(v),
            _ => None,
        }
    }

    fn listen(ctx: &egui::Context, first: &mpsc::Sender<()>) -> zbus::Result<()> {
        let bus = zbus::blocking::Connection::session()?;
        let portal = zbus::blocking::Proxy::new(&bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings")?;
        let hear = |v: &Value| {
            if let Some(n) = number(v)
                && SCHEME.swap(n, Ordering::Relaxed) != n
            {
                ctx.request_repaint();
            }
        };
        // Listening first, so no change falls between the two.
        let changes = portal.receive_signal("SettingChanged")?;
        if let Ok(v) = portal.call::<_, _, OwnedValue>("Read", &(SPACE, KEY)) {
            hear(&v);
        }
        let _ = first.send(());
        for change in changes {
            let body = change.body();
            if let Ok((space, key, v)) = body.deserialize::<(&str, &str, Value)>()
                && (space, key) == (SPACE, KEY)
            {
                hear(&v);
            }
        }
        Ok(())
    }

    /// `wait`: until the first answer, or as long as the window can be held up for it.
    pub fn watch(ctx: &egui::Context, wait: bool) {
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        // (With no portal there is no answer, and System is light.)
        let started = std::thread::Builder::new().name("system-theme".into()).spawn(move || listen(&ctx, &tx));
        if wait && started.is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_millis(250));
        }
    }
}

/// Start following the desktop. `wait`: the first frame needs the answer.
pub fn watch(ctx: &egui::Context, wait: bool) {
    #[cfg(target_os = "linux")]
    portal::watch(ctx, wait);
    #[cfg(not(target_os = "linux"))]
    let _ = (ctx, wait);
}

pub fn dark(ctx: &egui::Context) -> bool {
    #[cfg(target_os = "linux")]
    if portal::dark() {
        return true;
    }
    ctx.system_theme() == Some(egui::Theme::Dark)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use zbus::zvariant::Value;

    #[test]
    fn the_scheme_is_read_through_its_variants() {
        let n = || Value::U32(1);
        assert_eq!(super::portal::number(&n()), Some(1));
        assert_eq!(super::portal::number(&Value::Value(Box::new(Value::Value(Box::new(n()))))), Some(1));
        assert_eq!(super::portal::number(&Value::from("dark")), None);
    }
}
