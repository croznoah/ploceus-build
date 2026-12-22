//! Telling the user something when they may not be looking: a desktop notification and a soft
//! chime. Both go through what the system already has (`notify-send` and PipeWire, PulseAudio or
//! ALSA's player on Linux, `osascript` and `afplay` on macOS, PowerShell and Windows' own player),
//! so nothing has to be running or built in; where that is missing, nothing happens.

use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chime {
    /// An agent finished.
    Done,
    /// It needs the user: signed out, or out of its plan's allowance.
    Needed,
    /// It ran into an error.
    Error,
}

/// Run a program to its end in the background. True when it could be started.
fn background(mut c: Command) -> bool {
    match c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(mut child) => {
            // (Waited for, so it does not stay behind as a zombie.)
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}

/// A file of ours the system's programs can read, written the first time.
fn kept(name: &str, data: impl FnOnce() -> Vec<u8>) -> Option<PathBuf> {
    let dir = crate::browser_setup::root().parent()?.join("alerts");
    let f = dir.join(name);
    if !f.is_file() {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&f, data()).ok()?;
    }
    Some(f)
}

// ------------------------------------------------------------------ notifications

/// Show a desktop notification.
pub fn notify(title: &str, body: &str) {
    background(notification(title, body));
}

#[cfg(target_os = "linux")]
fn notification(title: &str, body: &str) -> Command {
    let mut c = Command::new("notify-send");
    c.args(["--app-name", "Ploceus"]);
    if let Some(icon) = kept("icon.png", || include_bytes!("../assets/icon.png").to_vec()) {
        c.arg("--icon").arg(icon);
    }
    // (The body is read as markup.)
    c.arg("--").arg(title).arg(body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
    c
}

#[cfg(target_os = "macos")]
fn notification(title: &str, body: &str) -> Command {
    let mut c = Command::new("osascript");
    c.args(["-e", "on run argv", "-e", "display notification (item 2 of argv) with title \"Ploceus\" subtitle (item 1 of argv)", "-e", "end run"]).arg(title).arg(body);
    c
}

#[cfg(windows)]
fn notification(title: &str, body: &str) -> Command {
    use std::os::windows::process::CommandExt;
    // The words go in the environment, not in the script.
    const SCRIPT: &str = r#"
$m = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
$x = $m::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)
$t = $x.GetElementsByTagName('text')
$t.Item(0).AppendChild($x.CreateTextNode($env:PLOCEUS_TITLE)) | Out-Null
$t.Item(1).AppendChild($x.CreateTextNode($env:PLOCEUS_BODY)) | Out-Null
$id = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
$m::CreateToastNotifier($id).Show([Windows.UI.Notifications.ToastNotification]::new($x))
"#;
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT]).env("PLOCEUS_TITLE", title).env("PLOCEUS_BODY", body);
    c.creation_flags(0x0800_0000); // no console window
    c
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn notification(_: &str, _: &str) -> Command {
    Command::new("true")
}

/// A reply as a notification shows it: its first lines of words, without Markdown's marks.
pub fn summary(text: &str) -> String {
    let words = text.split_whitespace().map(|w| w.trim_matches(['*', '`', '#', '_'])).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let mut s: String = words.chars().take(160).collect();
    if s.len() < words.len() {
        s = s.trim_end().to_string() + "…";
    }
    s
}

// ------------------------------------------------------------------ chimes

const RATE: f32 = 44_100.0;

/// Notes as (start, pitch in Hz, how loud): soft bells, each fading out over what follows.
fn notes(c: Chime) -> &'static [(f32, f32, f32)] {
    match c {
        // A fifth and an octave up.
        Chime::Done => &[(0.0, 523.25, 0.8), (0.11, 783.99, 0.8), (0.22, 1046.5, 0.65)],
        // Two notes that wait for an answer.
        Chime::Needed => &[(0.0, 659.25, 0.8), (0.17, 880.0, 0.8)],
        // Down, and low.
        Chime::Error => &[(0.0, 392.0, 0.85), (0.18, 311.13, 0.85)],
    }
}

/// A chime as a WAV file: 16-bit mono.
fn wav(c: Chime) -> Vec<u8> {
    let notes = notes(c);
    let secs = notes.last().map_or(0.0, |n| n.0) + 1.1;
    let count = (secs * RATE) as usize;
    let samples: Vec<i16> = (0..count)
        .map(|i| {
            let at = i as f32 / RATE;
            let v: f32 = notes
                .iter()
                .filter(|n| at >= n.0)
                .map(|&(start, hz, gain)| {
                    let t = at - start;
                    // In over 6 ms so it does not click, then out like a struck bell; its
                    // overtones go first.
                    let env = (t / 0.006).min(1.0) * (-t * 5.0).exp();
                    let w = std::f32::consts::TAU * hz * t;
                    gain * env * (w.sin() + 0.28 * (-t * 7.0).exp() * (2.0 * w).sin() + 0.12 * (-t * 12.0).exp() * (3.01 * w).sin())
                })
                .sum();
            let end = ((secs - at) / 0.05).min(1.0);
            (v * end * 0.16 * i16::MAX as f32) as i16
        })
        .collect();
    let bytes = samples.len() as u32 * 2;
    let mut f = Vec::with_capacity(44 + bytes as usize);
    f.extend(b"RIFF");
    f.extend((36 + bytes).to_le_bytes());
    f.extend(b"WAVEfmt ");
    f.extend(16u32.to_le_bytes());
    f.extend(1u16.to_le_bytes()); // PCM
    f.extend(1u16.to_le_bytes()); // mono
    f.extend((RATE as u32).to_le_bytes());
    f.extend((RATE as u32 * 2).to_le_bytes());
    f.extend(2u16.to_le_bytes());
    f.extend(16u16.to_le_bytes());
    f.extend(b"data");
    f.extend(bytes.to_le_bytes());
    f.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    f
}

/// Play a chime. (`v1`: a new name when the sounds change, since the files are kept.)
pub fn play(c: Chime) {
    let name = match c {
        Chime::Done => "done-v1.wav",
        Chime::Needed => "needed-v1.wav",
        Chime::Error => "error-v1.wav",
    };
    let Some(f) = kept(name, || wav(c)) else { return };
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
        let path: Vec<u16> = f.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a zero-terminated path, copied before the call returns.
        unsafe { PlaySoundW(path.as_ptr(), std::ptr::null_mut(), SND_FILENAME | SND_ASYNC | SND_NODEFAULT) };
    }
    #[cfg(not(windows))]
    {
        let players: &[&str] = if cfg!(target_os = "macos") { &["afplay"] } else { &["pw-play", "paplay", "aplay"] };
        for p in players {
            let mut cmd = Command::new(p);
            cmd.arg(&f);
            if background(cmd) {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chimes_are_whole_and_soft() {
        for c in [Chime::Done, Chime::Needed, Chime::Error] {
            let w = wav(c);
            assert_eq!(&w[..4], b"RIFF");
            assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize, w.len() - 44);
            let s: Vec<i16> = w[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            let peak = s.iter().map(|v| v.unsigned_abs()).max().unwrap();
            assert!((3_000..14_000).contains(&peak), "{c:?} {peak}");
            // No click at either end.
            assert!(s[0].abs() < 50 && s.last().unwrap().abs() < 50);
        }
    }

    #[test]
    fn a_reply_in_a_few_words() {
        assert_eq!(summary("**Done.** Made `lid`\n\n- 20 mm"), "Done. Made lid - 20 mm");
        assert!(summary(&"word ".repeat(90)).ends_with('…'));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn words_are_not_options_or_markup() {
        let c = notification("--hint=x", "a <b>&");
        let a: Vec<_> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(a[a.len() - 3..], ["--", "--hint=x", "a &lt;b&gt;&amp;"]);
    }
}
