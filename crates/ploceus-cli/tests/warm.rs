//! The helper that keeps builds warm between commands (`src/warm.rs`): the same output as a
//! build by itself, nothing lost when it is busy, killed or interrupted, and no more than one.
#![cfg(any(target_os = "linux", target_os = "macos", windows))]

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const BOX: &str = "part tray material PLA {\n  body = box(60, 40, h: 12)\n  hollow = cut pocket(inset: 2, depth: 10) on body.top\n  soft = fillet body.top.edges 0.5\n}\npart lid material PLA {\n  plate = box(60, 40, h: 2) at {x: 0, y: 0, z: 12}\n}\ncheck gap(tray, lid) <= 0.1\n";

/// A folder with a design in it and a helper of its own, ended with the test.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let d = std::env::temp_dir().join(format!("ploceus-warm-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.weave"), BOX).unwrap();
        Place(d)
    }
    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ploceus"));
        for (k, _) in std::env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("PLOCEUS_")) {
            c.env_remove(k);
        }
        c.current_dir(&self.0).args(args).env("PLOCEUS_WARM_DIR", self.0.join("run")).env("PLOCEUS_HISTORY_DIR", self.0.join("history"));
        // (What an earlier run of these tests solved is not known here.)
        c.env("PLOCEUS_SIM_CACHE", self.0.join("sim"));
        c
    }
    /// Exit code, stdout (without how long it took) and stderr.
    fn run(&self, args: &[&str], alone: bool) -> (Option<i32>, String, String) {
        let mut c = self.command(args);
        if alone {
            c.env("PLOCEUS_WARM", "off");
        }
        let out = c.output().unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        let text = text.lines().map(|l| if l.starts_with("built in ") { l.split_once(" ms").map_or(l, |x| x.1) } else { l }).filter(|l| !l.starts_with("summarised:")).collect::<Vec<_>>().join("\n");
        (out.status.code(), text, String::from_utf8(out.stderr).unwrap())
    }
    /// The process ids of the helpers running.
    fn helpers(&self) -> Vec<String> {
        let out = self.command(&["warm", "status"]).output().unwrap();
        String::from_utf8(out.stdout).unwrap().lines().filter_map(|l| Some(l.strip_prefix("helper ")?.split(':').next()?.to_string())).collect()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = self.command(&["warm", "stop"]).output();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let t = Instant::now();
    while !ok() {
        assert!(t.elapsed() < Duration::from_secs(20), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(windows)]
fn kill(_: &str, pid: &str) {
    assert!(Command::new("taskkill").args(["/F", "/PID", pid]).stdout(Stdio::null()).status().unwrap().success());
}

#[cfg(unix)]
fn kill(signal: &str, pid: &str) {
    assert!(Command::new("kill").args([signal, pid]).status().unwrap().success());
}

#[test]
fn prints_what_a_build_by_itself_prints() {
    let p = Place::new("same");
    let versions = [BOX.to_string(), BOX.replace("depth: 10", "depth: 9"), BOX.replace("edges 0.5", "edges 300"), BOX.replace("box(60", "bxo(60"), BOX.replace("z: 12}", "z: 11}"), BOX.to_string()];
    for v in &versions {
        std::fs::write(p.0.join("a.weave"), v).unwrap();
        for args in [&["build", "a.weave"][..], &["build", "a.weave", "--json"], &["build", "a.weave", "--strict"], &["probe", "a.weave", "0,0,1"], &["build", "a.weave", "--stl"]] {
            let (warm, alone) = (p.run(args, false), p.run(args, true));
            if args.contains(&"--json") {
                assert_eq!((warm.0, warm.2), (alone.0, alone.2));
            } else {
                assert_eq!(warm, alone, "{args:?} of {v}");
            }
        }
    }
    assert_eq!(p.helpers().len(), 1);
    // Files go where the command was run.
    std::fs::write(p.0.join("a.weave"), BOX).unwrap();
    assert_eq!(p.run(&["build", "a.weave", "--stl", "out", "--step", "a.step"], false).0, Some(0));
    assert!(p.0.join("out").is_dir() && p.0.join("a.step").is_file());
}

#[test]
fn an_edited_import_and_a_finer_sim_are_not_answered_from_before() {
    let p = Place::new("stale");
    assert_eq!(p.run(&["build", "a.weave", "--step", "in.step"], false).0, Some(0));
    std::fs::write(p.0.join("b.weave"), "part got material PLA {\n  body = import(\"in.step\")\n}\n").unwrap();
    let first = p.run(&["build", "b.weave"], false).1;
    std::fs::write(p.0.join("a.weave"), BOX.replace("h: 12)", "h: 20)")).unwrap();
    assert_eq!(p.run(&["build", "a.weave", "--step", "in.step"], false).0, Some(0));
    let second = p.run(&["build", "b.weave"], false).1;
    assert_ne!(first, second);
    assert_eq!(second, p.run(&["build", "b.weave"], true).1);
    // What a test solved, the next build knows, and nothing before it.
    std::fs::write(p.0.join("c.weave"), "part arm material PLA {\n  body = box(80, 12, h: 6)\n  hole = cut hole(d: 5) on body.top through\n}\nfixed arm.body.side(-x)\nload 5 N at arm.body.side(+x) toward -z\ncheck deflection(arm) <= 5 mm\n").unwrap();
    let before = p.run(&["build", "c.weave"], false).1;
    let tested = p.run(&["test", "c.weave"], false).1;
    let after = p.run(&["build", "c.weave"], false).1;
    assert!(before.contains("wait  deflection(arm)") && tested.contains("pass  deflection(arm)") && after.contains("pass  deflection(arm)"), "{before}\n{tested}\n{after}");
}

#[test]
fn an_unchanged_design_is_answered_by_the_helper() {
    // The helper answers and closes faster than the command can look: still its answer is used.
    // (Built in the command itself it would take as long as the first time.)
    let p = Place::new("quick");
    std::fs::write(p.0.join("slow.weave"), "part bolt material PLA {\n  head = cylinder(d: 30, h: 5)\n  thread = add thread(d: 20, pitch: 1.5, l: 40, real: true) on head.top\n}\n").unwrap();
    let time = || {
        let t = Instant::now();
        assert_eq!(p.run(&["build", "slow.weave"], false).0, Some(0));
        t.elapsed()
    };
    let first = time();
    for _ in 0..20 {
        let again = time();
        assert!(again < first / 3, "{again:?} after {first:?}");
    }
}

#[test]
fn a_new_version_can_be_put_in_its_place_while_a_helper_runs() {
    // (Windows does not let a running program be replaced.)
    let p = Place::new("replaced");
    let exe = p.0.join(format!("mine{}", std::env::consts::EXE_SUFFIX));
    let build = || {
        std::fs::copy(env!("CARGO_BIN_EXE_ploceus"), p.0.join("next")).unwrap();
        // (Windows can hold on to a program for a moment after it ends; a helper would for good.)
        let put = || std::fs::rename(p.0.join("next"), &exe);
        let done = (0..50).any(|_| put().is_ok() || { std::thread::sleep(Duration::from_millis(100)); false });
        assert!(done, "the program can be replaced: {:?}", put());
        let mut c = Command::new(&exe);
        c.current_dir(&p.0).args(["build", "a.weave"]).env("PLOCEUS_WARM_DIR", p.0.join("run")).env("PLOCEUS_HISTORY_DIR", p.0.join("history"));
        assert!(c.output().unwrap().status.success());
    };
    build();
    assert_eq!(p.helpers().len(), 1);
    build();
    // The new one has a helper of its own.
    assert_eq!(p.helpers().len(), 2);
}

#[test]
fn a_folder_others_can_open_is_not_used() {
    let p = Place::new("open");
    let run = p.0.join("run");
    std::fs::create_dir(&run).unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&run, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    #[cfg(windows)]
    assert!(Command::new("icacls").arg(&run).args(["/grant", "*S-1-1-0:(OI)(CI)R"]).stdout(Stdio::null()).status().unwrap().success());
    assert_eq!(p.run(&["build", "a.weave"], false).0, Some(0));
    assert!(p.helpers().is_empty() && std::fs::read_dir(&run).unwrap().next().is_none());
}

#[test]
fn off_or_debugging_starts_none() {
    let p = Place::new("off");
    for (k, v) in [("PLOCEUS_WARM", "off"), ("PLOCEUS_NO_CACHE", "1"), ("PLOCEUS_TIMES", "1")] {
        let out = p.command(&["build", "a.weave"]).env(k, v).output().unwrap();
        assert!(out.status.success());
        assert!(p.helpers().is_empty(), "{k}");
    }
}

#[test]
fn killed_busy_or_interrupted_nothing_is_lost() {
    let p = Place::new("killed");
    let good = p.run(&["build", "a.weave"], false);
    assert_eq!(good.0, Some(0));
    let first = p.helpers();
    assert_eq!(first.len(), 1);
    // Killed between commands: its socket is left, and the next command starts another.
    kill("-KILL", &first[0]);
    wait("it to end", || p.helpers().is_empty());
    assert_eq!(p.run(&["build", "a.weave"], false), good);
    let second = p.helpers();
    assert!(second.len() == 1 && second != first);
    // Stopped, so it answers nobody: the command does its own work.
    #[cfg(unix)]
    {
        kill("-STOP", &second[0]);
        assert_eq!(p.run(&["build", "a.weave"], false), good);
        kill("-CONT", &second[0]);
    }
    // Several at once: one is taken, the others build by themselves.
    let all: Vec<_> = (0..4).map(|_| p.command(&["build", "a.weave"]).stdout(Stdio::null()).spawn().unwrap()).collect();
    for mut c in all {
        assert!(c.wait().unwrap().success());
    }
    assert_eq!(p.helpers().len(), 1);
    // Interrupted: the helper does not go on with work nobody waits for.
    std::fs::write(p.0.join("slow.weave"), "part bolt material PLA {\n  head = cylinder(d: 30, h: 5)\n  thread = add thread(d: 20, pitch: 1.5, l: 120, real: true) on head.top\n}\n").unwrap();
    let mut c = p.command(&["build", "slow.weave"]).stdout(Stdio::null()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(250));
    if c.try_wait().unwrap().is_none() {
        c.kill().unwrap();
        c.wait().unwrap();
        wait("it to stop", || p.helpers().is_empty());
    }
    assert_eq!(p.run(&["build", "a.weave"], false), good);
}
