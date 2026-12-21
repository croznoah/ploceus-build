#!/usr/bin/env python3
"""Tests for the agent dev tools (docs/agent-dev.md): the one-test-binary-per-crate harness
(tools/testmods), scripts/check and scripts/warm-worktree.

    python3 scripts/tests/test_dev_tools.py          (about a minute: builds two tiny crates)

Each test builds a throwaway workspace under target/dev-tools-test/ (btrfs here, so the
reflink path of warm-worktree is the one tested), never the real target/.
"""

import importlib.machinery
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import textwrap
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def load_check():
    loader = importlib.machinery.SourceFileLoader("check", str(ROOT / "scripts" / "check"))
    spec = importlib.util.spec_from_loader("check", loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


check = load_check()


def clean_env(**extra):
    """The environment without the outer cargo's variables (this may run under cargo test)."""
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CARGO_", "RUST")) or k in ("CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN")}
    env.update(extra)
    return env


def sh(cmd, cwd, timeout=600, env=None, ok=True):
    p = subprocess.run(cmd, cwd=cwd, env=env or clean_env(), capture_output=True, text=True, timeout=timeout, stdin=subprocess.DEVNULL)
    if ok and p.returncode != 0:
        raise AssertionError(f"{cmd} failed ({p.returncode}):\n{p.stdout}\n{p.stderr}")
    return p


def scratch():
    base = ROOT / "target" / "dev-tools-test"
    base.mkdir(parents=True, exist_ok=True)
    return Path(tempfile.mkdtemp(dir=base))


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(textwrap.dedent(text).lstrip())


def fixture_workspace(dest):
    """A workspace like this one: crates/demo-lib, crates/demo-app (depends on it), the shared
    test-module generator, scripts/check, and an iter profile."""
    shutil.copytree(ROOT / "tools" / "testmods", dest / "tools" / "testmods")
    (dest / "scripts").mkdir()
    shutil.copy(ROOT / "scripts" / "check", dest / "scripts" / "check")
    write(dest / "Cargo.toml", """
        [workspace]
        resolver = "3"
        members = ["crates/*"]
        [workspace.package]
        edition = "2024"
        version = "0.1.0"
        license = "MIT"
        [profile.iter]
        inherits = "release"
        incremental = true
        codegen-units = 256
    """)
    for name, deps in (("demo-lib", ""), ("demo-app", 'demo-lib = { path = "../demo-lib" }\n')):
        d = dest / "crates" / name
        snake = name.replace("-", "_")
        write(d / "Cargo.toml", f"""
            [package]
            name = "{name}"
            edition.workspace = true
            version.workspace = true
            license.workspace = true
            autotests = false

            [dependencies]
            {deps}
            [[test]]
            name = "integration"
            path = "tests/harness/main.rs"

            [dev-dependencies]
            {name}-testmods = {{ path = "tests/harness" }}
        """)
        write(d / "src" / "lib.rs", "pub fn one() -> u32 {\n    1\n}\n")
        write(d / "tests" / "harness" / "Cargo.toml", f"""
            [package]
            name = "{name}-testmods"
            edition.workspace = true
            version.workspace = true
            license.workspace = true
            publish = false
            build = "../../../../tools/testmods/build.rs"

            [lib]
            path = "../../../../tools/testmods/lib.rs"
        """)
        write(d / "tests" / "harness" / "main.rs", f"{snake}_testmods::test_modules!();\n")
    lib = dest / "crates" / "demo-lib"
    write(lib / "tests" / "alpha.rs", """
        #[path = "support/helper.rs"]
        mod helper;

        #[test]
        fn adds() {
            assert_eq!(helper::two(), demo_lib::one() + 1);
        }
    """)
    write(lib / "tests" / "support" / "helper.rs", "pub fn two() -> u32 {\n    2\n}\n")
    write(lib / "tests" / "beta-two.rs", "#[test]\nfn passes() {}\n")
    write(dest / "crates" / "demo-app" / "tests" / "app.rs", "#[test]\nfn uses_the_lib() {\n    assert_eq!(demo_lib::one(), 1);\n}\n")
    (dest / ".gitignore").write_text("/target\n")
    sh(["cargo", "generate-lockfile", "--offline"], dest)
    sh(["git", "init", "-q", "-b", "master"], dest)
    sh(["git", "-c", "user.name=t", "-c", "user.email=t@t", "add", "-A"], dest)
    sh(["git", "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "fixture"], dest)
    return dest


def list_tests(ws, *args):
    env = clean_env(CARGO_TARGET_DIR=str(ws / "target"))
    p = sh(["cargo", "test", "-q", *args, "--", "--list"], ws, env=env)
    return sorted(l.split(": test")[0] for l in p.stdout.splitlines() if l.endswith(": test"))


class Parsing(unittest.TestCase):
    OUT = textwrap.dedent("""
        running 3 tests
        test speed::fast ... FAILED
        test plain::boom ... FAILED
        test plain::fine ... ok
        test plain::skip ... ignored

        failures:

        ---- speed::fast stdout ----

        thread 'speed::fast' (1234) panicked at crates/demo/tests/speed.rs:9:5:
        took 81 ms
          (limit 50 ms)
        note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

        ---- plain::boom stdout ----
        some printed line

        thread 'plain::boom' panicked at crates/demo/tests/plain.rs:3:5:
        assertion `left == right` failed: boom
          left: 1
         right: 2


        failures:
            speed::fast
            plain::boom

        test result: FAILED. 1 passed; 2 failed; 1 ignored; 0 measured; 0 filtered out
    """)

    def test_results_and_failure_text(self):
        results, failures = check.parse_libtest(self.OUT)
        self.assertEqual(results, {"speed::fast": "FAILED", "plain::boom": "FAILED", "plain::fine": "ok", "plain::skip": "ignored"})
        self.assertEqual(set(failures), {"speed::fast", "plain::boom"})

    def test_panic_location_and_trimmed_message(self):
        _, failures = check.parse_libtest(self.OUT)
        self.assertEqual(check.panic_of(failures["speed::fast"]), ("crates/demo/tests/speed.rs:9", "took 81 ms (limit 50 ms)"))
        loc, msg = check.panic_of(failures["plain::boom"])
        self.assertEqual(loc, "crates/demo/tests/plain.rs:3")
        self.assertEqual(msg, "assertion `left == right` failed: boom left: 1 right: 2")
        self.assertTrue(len(check.trim("x" * 1000)) <= 220)

    def test_wall_clock_tests_are_recognised(self):
        d = scratch()
        f = d / "t.rs"
        f.write_text("#[test]\nfn timed() {\n    let t = std::time::Instant::now();\n    assert!(t.elapsed().as_millis() < 50);\n}\n\n#[test]\nfn plain() {\n    assert_eq!(1, 2);\n}\n")
        self.assertTrue(check.reads_clock(f, "t::timed", "assertion failed"))
        self.assertFalse(check.reads_clock(f, "t::plain", "assertion `left == right` failed"))
        self.assertTrue(check.reads_clock(f, "t::plain", "took 81 ms"))
        # Simulations against the build's time budget count as wall-clock.
        g = d / "fea.rs"
        g.write_text("fn one() { ploceus_eval::sim::fea::test_turn(1.0); }\n#[test]\nfn agrees() {\n    assert_eq!(1, 2);\n}\n")
        self.assertTrue(check.reads_clock(g, "fea::agrees", "9.62 vs 33.5"))
        shutil.rmtree(d)

    def test_rerun_commands(self):
        exe = {"package": "ploceus-kernel", "kind": "test", "target": "integration"}
        self.assertEqual(check.rerun_cmd("iter", exe, "fuzz::a"), "cargo test --profile iter -p ploceus-kernel --test integration -- --exact fuzz::a")
        self.assertEqual(check.rerun_cmd("release", dict(exe, kind="lib"), "x::y"), "cargo test --release -p ploceus-kernel --lib -- --exact x::y")

    def test_changed_files_map_to_crates_and_their_dependents(self):
        meta = {"packages": [
            {"name": "ploceus-geom", "manifest_path": str(ROOT / "crates/ploceus-geom/Cargo.toml"), "dependencies": []},
            {"name": "ploceus-kernel", "manifest_path": str(ROOT / "crates/ploceus-kernel/Cargo.toml"), "dependencies": [{"name": "ploceus-geom", "kind": None}]},
            {"name": "ploceus-eval", "manifest_path": str(ROOT / "crates/ploceus-eval/Cargo.toml"), "dependencies": [{"name": "ploceus-kernel", "kind": None}]},
            {"name": "ploceus-cli", "manifest_path": str(ROOT / "crates/ploceus-cli/Cargo.toml"), "dependencies": [{"name": "ploceus-eval", "kind": None}, {"name": "ploceus-kernel-testmods", "kind": "dev"}]},
            {"name": "ploceus-kernel-testmods", "manifest_path": str(ROOT / "crates/ploceus-kernel/tests/harness/Cargo.toml"), "dependencies": []},
        ]}
        self.assertEqual(check.crates_for(["crates/ploceus-kernel/src/boolean.rs", "docs/agent-dev.md"], meta), {"ploceus-kernel"})
        self.assertEqual(check.crates_for(["crates/ploceus-kernel/tests/fuzz.rs"], meta), {"ploceus-kernel"})
        self.assertEqual(check.crates_for(["docs/agent-dev.md", "PLAN.md"], meta), set())
        # ploceus-cli's dev_tools test runs the scripts' own tests.
        self.assertEqual(check.crates_for(["scripts/check"], meta), {"ploceus-cli"})
        self.assertEqual(check.crates_for(["examples/hook.weave"], meta), {"ploceus-eval", "ploceus-cli"})
        # ploceus-eval's tests read the agent kit, fixtures and runs.
        self.assertEqual(check.crates_for(["agent-eval/kit/skills/x/SKILL.md"], meta), {"ploceus-eval", "ploceus-cli"})
        self.assertEqual(check.crates_for(["Cargo.lock"], meta), {"ploceus-geom", "ploceus-kernel", "ploceus-eval", "ploceus-cli"})
        self.assertEqual(check.dependents(meta, {"ploceus-kernel"}), {"ploceus-kernel", "ploceus-eval", "ploceus-cli"})
        self.assertEqual(check.dependents(meta, {"ploceus-cli"}), {"ploceus-cli"})


class OneBinaryPerCrate(unittest.TestCase):
    """The harness: every tests/*.rs a module of one binary, new files picked up, the library
    not rebuilt when a test file is added, own-binary files left out."""

    @classmethod
    def setUpClass(cls):
        cls.ws = fixture_workspace(scratch())

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.ws, ignore_errors=True)

    def test_every_file_is_a_module_named_after_it(self):
        self.assertEqual(list_tests(self.ws, "-p", "demo-lib"), ["alpha::adds", "beta_two::passes"])
        # One file's tests by its module path.
        self.assertEqual(list_tests(self.ws, "-p", "demo-lib", "--test", "integration", "alpha::"), ["alpha::adds"])
        env = clean_env(CARGO_TARGET_DIR=str(self.ws / "target"))
        p = sh(["cargo", "test", "-q", "-p", "demo-lib", "alpha::"], self.ws, env=env)
        self.assertIn("1 passed", p.stdout)
        self.assertIn("1 filtered out", p.stdout)

    def test_a_new_file_is_picked_up_without_rebuilding_the_library(self):
        lib = self.ws / "crates" / "demo-lib"
        env = clean_env(CARGO_TARGET_DIR=str(self.ws / "target"))
        sh(["cargo", "test", "-q", "-p", "demo-lib", "--no-run"], self.ws, env=env)
        time.sleep(1.1)  # mtime resolution
        write(lib / "tests" / "gamma.rs", "#[test]\nfn new_one() {}\n")
        try:
            p = sh(["cargo", "test", "-p", "demo-lib", "--no-run", "--message-format=json"], self.ws, env=env)
            fresh = {}
            for line in p.stdout.splitlines():
                m = json.loads(line)
                if m.get("reason") == "compiler-artifact":
                    fresh[(m["target"]["name"], m["profile"]["test"])] = m["fresh"]
            self.assertTrue(fresh[("demo_lib", False)], "the library was rebuilt for a new test file")
            self.assertFalse(fresh[("integration", True)], "the test binary was not rebuilt")
            self.assertIn("gamma::new_one", list_tests(self.ws, "-p", "demo-lib"))
        finally:
            (lib / "tests" / "gamma.rs").unlink()

    def test_a_file_with_its_own_test_target_is_left_out(self):
        lib = self.ws / "crates" / "demo-lib"
        manifest = lib / "Cargo.toml"
        before = manifest.read_text()
        write(lib / "tests" / "solo.rs", "#[test]\nfn alone() {}\n")
        manifest.write_text(before + '\n[[test]]\nname = "solo"\npath = "tests/solo.rs"\n')
        try:
            env = clean_env(CARGO_TARGET_DIR=str(self.ws / "target"))
            p = sh(["cargo", "test", "-q", "-p", "demo-lib", "--", "--list"], self.ws, env=env)
            self.assertIn("alone: test", p.stdout)
            self.assertNotIn("solo::alone", p.stdout)
        finally:
            manifest.write_text(before)
            (lib / "tests" / "solo.rs").unlink()


class Check(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.ws = fixture_workspace(scratch())
        lib = cls.ws / "crates" / "demo-lib" / "tests"
        # A plain failure, and a wall-clock test that fails only while its neighbour runs.
        write(lib / "broken.rs", """
            #[test]
            fn boom() {
                assert_eq!(1, 2, "boom");
            }
        """)
        write(lib / "timing.rs", """
            use std::sync::atomic::{AtomicBool, Ordering};
            static BUSY: AtomicBool = AtomicBool::new(false);

            #[test]
            fn neighbour() {
                BUSY.store(true, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(600));
                BUSY.store(false, Ordering::SeqCst);
            }

            #[test]
            fn quick_enough() {
                std::thread::sleep(std::time::Duration::from_millis(100));
                let t = std::time::Instant::now();
                let loaded = BUSY.load(Ordering::SeqCst);
                assert!(!loaded && t.elapsed().as_millis() < 50, "took too long under load");
            }
        """)
        sh(["git", "-c", "user.name=t", "-c", "user.email=t@t", "add", "-A"], cls.ws)
        sh(["git", "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "tests"], cls.ws)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.ws, ignore_errors=True)

    def check(self, *args):
        env = clean_env(CARGO_TARGET_DIR=str(self.ws / "target"))
        return sh([sys.executable, "scripts/check", *args], self.ws, env=env, ok=False, timeout=900)

    def test_failures_first_flaky_marked_summary_last(self):
        p = self.check("crate", "demo-lib", "--", "--test-threads=4")
        lines = p.stdout.strip().splitlines()
        self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
        fail = [l for l in lines if l.startswith("FAIL ")]
        self.assertEqual(len(fail), 1, p.stdout)
        self.assertIn("crates/demo-lib/tests/broken.rs:3 broken::boom: assertion `left == right` failed: boom", fail[0])
        self.assertIn("rerun: cargo test --profile iter -p demo-lib --test integration -- --exact broken::boom", fail[0])
        flaky = [l for l in lines if l.startswith("FLAKY")]
        self.assertEqual(len(flaky), 1, p.stdout)
        self.assertIn("timing::quick_enough", flaky[0])
        self.assertTrue(lines[-1].startswith("check crate (iter, 1 crates, 2 test binaries): FAIL — 4 passed, 1 failed, 0 timed out, 1 flaky under load"), lines[-1])
        self.assertTrue(lines.index(fail[0]) < lines.index(flaky[0]))
        self.assertIn("FAIL", (self.ws / "target" / "check" / "crate-demo-lib.summary").read_text())

    def test_a_filter_and_a_pass(self):
        p = self.check("crate", "demo-lib", "--", "alpha::")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn(": PASS — 1 passed, 0 failed", p.stdout.strip().splitlines()[-1])

    def test_quick_tests_the_changed_crate_and_its_dependents(self):
        p = self.check("quick", "--base", "master")
        self.assertEqual(p.returncode, 0, p.stdout)
        self.assertIn("no crate changed since master", p.stdout)
        sh(["git", "checkout", "-q", "-b", "work"], self.ws)
        try:
            app = self.ws / "crates" / "demo-lib" / "src" / "lib.rs"
            app.write_text(app.read_text() + "\npub fn three() -> u32 {\n    3\n}\n")
            p = self.check("quick", "--base", "master", "--", "alpha::")
            self.assertIn("changed since master", p.stdout)
            self.assertIn("demo-lib; with the crates above them: 2 crates", p.stdout)
            self.assertIn("(iter, 2 crates,", p.stdout.strip().splitlines()[-1])
            self.assertEqual(p.returncode, 0, p.stdout)
        finally:
            sh(["git", "checkout", "-q", "."], self.ws)
            sh(["git", "checkout", "-q", "master"], self.ws)

    def test_a_build_error_is_short_and_exits_3(self):
        lib = self.ws / "crates" / "demo-app" / "src" / "lib.rs"
        before = lib.read_text()
        lib.write_text(before + "\npub fn broken() -> u32 { \"no\" }\n")
        try:
            p = self.check("crate", "demo-app")
            self.assertEqual(p.returncode, 3, p.stdout)
            self.assertIn("error[E0308]: mismatched types", p.stdout)
            self.assertIn("BUILD FAILED (1 errors", p.stdout)
        finally:
            lib.write_text(before)

    def test_a_hung_binary_times_out(self):
        lib = self.ws / "crates" / "demo-app" / "tests"
        write(lib / "hang.rs", "#[test]\nfn forever() {\n    std::thread::sleep(std::time::Duration::from_secs(600));\n}\n")
        try:
            t = time.time()
            p = self.check("crate", "demo-app", "--timeout", "3")
            self.assertLess(time.time() - t, 300)
            self.assertEqual(p.returncode, 1, p.stdout)
            self.assertIn("TIMEOUT demo-app test integration", p.stdout)
        finally:
            (lib / "hang.rs").unlink()

    def test_bad_usage_exits_2(self):
        self.assertEqual(self.check("sometimes").returncode, 2)
        self.assertEqual(self.check("crate").returncode, 2)
        self.assertEqual(self.check("crate", "nope").returncode, 2)
        p = self.check("crate", "demo-lib", "--timeout", "ten")
        self.assertEqual(p.returncode, 2, p.stdout + p.stderr)
        self.assertNotIn("Traceback", p.stderr)
        # One line, not the whole help.
        self.assertEqual(len(p.stderr.strip().splitlines()), 1, p.stderr)

    def test_a_filter_without_the_dashes(self):
        p = self.check("crate", "demo-lib", "alpha::")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn(": PASS — 1 passed, 0 failed", p.stdout.strip().splitlines()[-1])

    def test_a_build_error_replaces_the_last_summary(self):
        summary = self.ws / "target" / "check" / "crate-demo-app.summary"
        summary.parent.mkdir(parents=True, exist_ok=True)
        summary.write_text("check crate (iter): PASS — an old run\n")
        lib = self.ws / "crates" / "demo-app" / "src" / "lib.rs"
        before = lib.read_text()
        lib.write_text(before + "\npub fn broken() -> u32 { \"no\" }\n")
        try:
            p = self.check("crate", "demo-app")
            self.assertEqual(p.returncode, 3, p.stdout)
            self.assertIn("BUILD FAILED", summary.read_text())
        finally:
            lib.write_text(before)

    def test_killing_check_kills_its_tests_and_leaves_no_stale_verdict(self):
        """A sandbox that kills the shell (SIGKILL, no cleanup) must not leave a test binary
        running, nor the previous run's PASS in the summary file."""
        tests = self.ws / "crates" / "demo-app" / "tests"
        write(tests / "hang_kill.rs", "#[test]\nfn sleeps_on() {\n    std::thread::sleep(std::time::Duration::from_secs(600));\n}\n")
        summary = self.ws / "target" / "check" / "crate-demo-app.summary"
        summary.parent.mkdir(parents=True, exist_ok=True)
        summary.write_text("check crate (iter): PASS — an old run\n")
        env = clean_env(CARGO_TARGET_DIR=str(self.ws / "target"))
        sh(["cargo", "test", "-q", "-p", "demo-app", "--profile", "iter", "--no-run"], self.ws, env=env)
        p = subprocess.Popen([sys.executable, "scripts/check", "crate", "demo-app", "--", "hang_kill::"], cwd=self.ws, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
        try:
            def running():
                out = subprocess.run(["pgrep", "-f", str(self.ws / "target")], capture_output=True, text=True).stdout.split()
                return [int(x) for x in out if int(x) != p.pid]
            deadline = time.time() + 300
            while not running() and time.time() < deadline:
                time.sleep(0.2)
            self.assertTrue(running(), "the test binary never started")
            self.assertIn("RUNNING", summary.read_text())
            p.kill()
            p.wait()
            deadline = time.time() + 10
            while running() and time.time() < deadline:
                time.sleep(0.2)
            left = running()
            for pid in left:
                os.kill(pid, 9)
            self.assertEqual(left, [], "check died and left its test binary running")
            self.assertNotIn("PASS", summary.read_text())
        finally:
            if p.poll() is None:
                p.kill()
            (tests / "hang_kill.rs").unlink()


class WarmWorktree(unittest.TestCase):
    def setUp(self):
        self.d = scratch()
        self.main = self.d / "main-target"
        for prof in ("iter", "release"):
            p = self.main / prof
            (p / ".fingerprint" / "serde-0123456789abcdef").mkdir(parents=True)
            (p / ".fingerprint" / "demo-lib-0123456789abcdef").mkdir(parents=True)
            (p / ".fingerprint" / "demo-lib-testmods-0123456789abcdef").mkdir(parents=True)
            (p / "build" / "demo-lib-testmods-fedcba9876543210").mkdir(parents=True)
            (p / "deps").mkdir()
            # Cargo's newer layout: build/<package>/<hash>/.
            (p / "build" / "demo-lib" / "0123456789abcdef" / "fingerprint").mkdir(parents=True)
            (p / "build" / "demo-lib" / "fedcba9876543210" / "out").mkdir(parents=True)
            (p / "build" / "libc" / "0123456789abcdef" / "fingerprint").mkdir(parents=True)
            (p / "deps" / "libserde-0123456789abcdef.rlib").write_bytes(b"x" * 100_000)
            (p / ".cargo-build-lock").touch()
            # The main checkout's finished outputs (its own code: never to be run from here).
            (p / "ploceus").write_bytes(b"main's binary")
            (p / "examples").mkdir()
            (p / "examples" / "fuzz_nightly").write_bytes(b"main's example")
        self.wt = self.d / "wt"
        (self.wt / "crates" / "demo-lib" / "tests" / "harness").mkdir(parents=True)
        (self.wt / "crates" / "demo-lib" / "Cargo.toml").write_text('[package]\nname = "demo-lib"\n')
        (self.wt / "crates" / "demo-lib" / "tests" / "harness" / "Cargo.toml").write_text('[package]\nname = "demo-lib-testmods"\n')
        sh(["git", "init", "-q"], self.wt)

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def warm(self, *args, env=None):
        return sh([str(ROOT / "scripts" / "warm-worktree"), "--from", str(self.main), *args], self.wt, env=env or clean_env(), ok=False, timeout=300)

    def test_copies_dependencies_and_marks_the_workspace_stale(self):
        p = self.warm()
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("warmed iter:", p.stdout)
        self.assertIn("warmed release:", p.stdout)
        self.assertIn("(5 workspace units left to rebuild)", p.stdout)
        it = self.wt / "target" / "iter"
        src = self.main / "iter" / "deps" / "libserde-0123456789abcdef.rlib"
        dst = it / "deps" / "libserde-0123456789abcdef.rlib"
        self.assertEqual(dst.read_bytes(), src.read_bytes())
        # Never a hardlink into the main checkout's build.
        self.assertNotEqual(os.stat(dst).st_ino, os.stat(src).st_ino)
        self.assertEqual(os.stat(src).st_nlink, 1)
        self.assertTrue((it / ".fingerprint" / "serde-0123456789abcdef").is_dir())
        self.assertFalse((it / ".fingerprint" / "demo-lib-0123456789abcdef").exists())
        self.assertFalse((it / ".fingerprint" / "demo-lib-testmods-0123456789abcdef").exists())
        self.assertFalse((it / "build" / "demo-lib-testmods-fedcba9876543210").exists())
        self.assertFalse((it / "build" / "demo-lib").exists())
        self.assertTrue((it / "build" / "libc" / "0123456789abcdef" / "fingerprint").is_dir())
        self.assertFalse((it / ".cargo-build-lock").exists())
        self.assertFalse((it / "ploceus").exists(), "the main checkout's binary would run in place of this worktree's")
        self.assertFalse((it / "examples").exists())
        # The main checkout's build is untouched.
        self.assertTrue((self.main / "iter" / ".fingerprint" / "demo-lib-0123456789abcdef").is_dir())
        # A second run leaves a warm worktree alone; --force replaces it.
        p = self.warm("--profiles", "iter")
        self.assertEqual(p.returncode, 0)
        self.assertIn("skip iter:", p.stdout)
        self.assertIn("already has a build", p.stdout)
        p = self.warm("--profiles", "iter", "--force")
        self.assertIn("warmed iter:", p.stdout)

    def test_a_running_build_is_waited_for_then_skipped(self):
        lock = self.main / "iter" / ".cargo-build-lock"
        holder = subprocess.Popen(["flock", "-x", str(lock), "sleep", "30"], stdin=subprocess.DEVNULL)
        try:
            time.sleep(0.5)
            p = self.warm("--profiles", "iter", env=clean_env(WARM_LOCK_WAIT="1"))
            self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
            self.assertIn("skip iter:", p.stderr)
            self.assertFalse((self.wt / "target" / "iter").exists())
        finally:
            holder.kill()
            holder.wait()

    def test_a_profile_the_main_checkout_lacks_is_a_skip(self):
        shutil.rmtree(self.main / "release")
        p = self.warm()
        self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
        self.assertIn("warmed iter:", p.stdout)
        self.assertIn("skip release:", p.stderr)

    def test_no_source_and_bad_usage(self):
        p = sh([str(ROOT / "scripts" / "warm-worktree"), "--from", str(self.d / "nothing")], self.wt, ok=False)
        self.assertEqual(p.returncode, 1)
        p = sh([str(ROOT / "scripts" / "warm-worktree"), "--bogus"], self.wt, ok=False)
        self.assertEqual(p.returncode, 2)


if __name__ == "__main__":
    unittest.main(verbosity=1)
