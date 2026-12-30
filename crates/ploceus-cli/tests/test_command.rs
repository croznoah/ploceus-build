//! `ploceus check`, `build` and `test` one after the other: what reads wrong is told before anything is
//! built, a build solves nothing, and `test` solves what it is asked and says what is left.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A folder of its own, with what is kept of answers in it.
struct Desk(PathBuf);

impl Desk {
    fn new(name: &str) -> Desk {
        let d = std::env::temp_dir().join(format!("ploceus-test-command-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Desk(d)
    }

    fn file(&self, src: &str) -> String {
        let f = self.0.join("arm.weave");
        std::fs::write(&f, src).unwrap();
        f.to_string_lossy().into_owned()
    }

    fn run(&self, args: &[&str]) -> (i32, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(args).env("PLOCEUS_NO_HISTORY", "1").env("PLOCEUS_WARM", "off").env("PLOCEUS_SIM_CACHE", Path::new(&self.0).join("kept")).output().unwrap();
        (out.status.code().unwrap_or(-1), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const ARM: &str = "part arm material PETG {\n  body = box(80, 20, h: 8)\n}\nfixed arm.body.side(-x)\nload 10 N on arm.body.side(+x) toward -z\ncheck height(arm) == 8\ncheck safety_factor(arm) >= 2\ncheck deflection(arm) <= 0.01 mm\n";

/// The lines a check is told on, by how they begin.
fn told<'a>(text: &'a str, check: &str) -> &'a str {
    text.lines().find(|l| l.contains(&format!("  {check}"))).unwrap_or_else(|| panic!("no line of {check}: {text}")).trim_start()
}

#[test]
fn a_build_solves_nothing_and_says_what_waits() {
    let d = Desk::new("build");
    let f = d.file(ARM);
    let (code, text) = d.run(&["build", &f]);
    assert_eq!(code, 0, "{text}");
    assert!(told(&text, "height(arm)").starts_with("pass"), "{text}");
    for c in ["safety_factor(arm)", "deflection(arm)"] {
        assert!(told(&text, c).starts_with("wait") && told(&text, c).contains("not run"), "{text}");
    }
}

#[test]
fn one_check_is_solved_by_itself_and_the_rest_is_counted() {
    let d = Desk::new("one");
    let f = d.file(ARM);
    let (code, text) = d.run(&["test", &f, "safety_factor(arm)"]);
    assert_eq!(code, 0, "{text}");
    assert!(told(&text, "safety_factor(arm)").starts_with("pass"), "{text}");
    assert!(!text.contains("deflection(arm) is") && text.contains("1 other simulated check not run"), "{text}");
    // A later build tells it again, with the other still open.
    let (_, text) = d.run(&["build", &f]);
    assert!(told(&text, "safety_factor(arm)").starts_with("pass") && told(&text, "deflection(arm)").starts_with("wait"), "{text}");
    // Of a part that changed it is no answer any more.
    let f = d.file(&ARM.replace("h: 8)", "h: 7)").replace("== 8", "== 7"));
    let (_, text) = d.run(&["build", &f]);
    assert!(told(&text, "safety_factor(arm)").starts_with("wait") && text.contains("not run since the design changed"), "{text}");
}

#[test]
fn all_of_them_are_solved_where_none_is_named_and_one_that_fails_fails_the_command() {
    let d = Desk::new("all");
    let f = d.file(ARM);
    let (code, text) = d.run(&["test", &f]);
    assert_eq!(code, 1, "{text}");
    assert!(told(&text, "safety_factor(arm)").starts_with("pass") && told(&text, "deflection(arm)").starts_with("FAIL"), "{text}");
    assert!(!text.contains("every check of the design passes"), "{text}");
}

#[test]
fn a_word_that_names_no_check_is_told_and_fails() {
    let d = Desk::new("word");
    let f = d.file(ARM);
    let (code, text) = d.run(&["test", &f, "safety_facto(arm)"]);
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("safety_facto(arm)") && text.contains("safety_factor(arm)"), "{text}");
}

#[test]
fn what_does_not_read_is_told_before_anything_is_built_or_solved() {
    let d = Desk::new("reads");
    let f = d.file(&ARM.replace("box(80", "bax(80"));
    for cmd in ["check", "build", "test"] {
        let (code, text) = d.run(&[cmd, &f]);
        assert_eq!(code, 1, "{cmd}: {text}");
        assert!(text.contains("error[") && text.contains("bax"), "{cmd}: {text}");
        assert!(!text.contains("built in") && !text.contains("safety_factor(arm) is"), "{cmd}: {text}");
    }
    // One that reads and does not build is not tested: what a check says of half a design is of another.
    let f = d.file(&ARM.replace("h: 8)\n}", "h: 8)\n  soft = fillet body.top.edges 30\n}"));
    let (code, text) = d.run(&["test", &f]);
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("no check was run") && !text.contains("safety_factor(arm) is"), "{text}");
}

/// What is waiting, kept by a hair or only estimated is told as such: none of it reads as a pass, and only
/// the estimate lets the command succeed.
#[test]
fn what_is_not_proven_is_no_pass() {
    let d = Desk::new("unproven");
    let with = |checks: &str| d.file(&format!("{}{checks}\n", &ARM[..ARM.find("check ").unwrap()]));
    let (_, built) = d.run(&["build", &with("check stress(arm) <= 90 MPa")]);
    assert!(told(&built, "stress(arm)").starts_with("wait") && !built.contains("every check of the design passes"), "{built}");
    let (_, easy) = d.run(&["test", &with("check stress(arm) <= 90 MPa")]);
    let v: f64 = told(&easy, "stress(arm)").split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or_else(|| panic!("{easy}"));
    let (code, near) = d.run(&["test", &with(&format!("check stress(arm) <= {} MPa", 1.01 * v))]);
    assert!(code != 0 && !told(&near, "stress(arm)").starts_with("pass") && near.contains("not proven") && !near.contains("every check of the design passes"), "{near}");
    let (code, est) = d.run(&["test", &with("check fatigue(arm, cycles: 1000) >= 1")]);
    assert!(code == 0 && told(&est, "fatigue(arm").starts_with("est.") && est.contains("only an estimate"), "{est}");
}

/// A variant is solved with the design, and one that fails fails the command: a test that said nothing of it
/// ended in "every check of the design passes" with a hook of 1 mm that breaks at a third of its load.
#[test]
fn a_variant_that_fails_fails_the_test() {
    let d = Desk::new("variant");
    let hook = |thin: f64| d.file(&format!("param t = 6 in 1..8\npart hook material al6061 {{ body = box(30, 10, h: t) }}\nfixed hook.body.side(-x)\nload 40 N on hook.body.side(+x) toward -z\nvariant thin {{ t: {thin} }}\ncheck safety_factor(hook) >= 2\n"));
    let (code, text) = d.run(&["test", &hook(1.0)]);
    assert_eq!(code, 1, "{text}");
    assert!(told(&text, "safety_factor(hook)").starts_with("pass") && told(&text, "safety_factor(hook) >= 2 of variant `thin`").starts_with("FAIL"), "{text}");
    assert!(text.contains("end: 1 pass, 1 FAIL, 0 without an answer") && !text.contains("passes as it is now"), "{text}");
    let (code, text) = d.run(&["test", &hook(5.0)]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("end: 2 pass, 0 FAIL") && text.contains("every check of the design and its variants passes"), "{text}");
}
