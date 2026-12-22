#!/usr/bin/env python3
"""Tests for scripts/dev, against a fake worktree with a fake cargo and a fake ploceus (so they
take seconds and never touch the real target dir). Run: python3 scripts/test_dev.py
(also run by `cargo test -p ploceus-cli dev_tool::`)."""

import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import textwrap
import time
import unittest

DEV = os.path.join(os.path.dirname(os.path.realpath(__file__)), "dev")

# The fake cargo: `build` "compiles" crates/k/src/lib.rs (a line with SYNTAX_ERROR is an error)
# and points at the fake ploceus; `test` passes unless lib.rs says FAILTEST.
FAKE_CARGO = r'''
import json, os, sys, time
root = os.getcwd()
lib = open(os.path.join(root, "crates/k/src/lib.rs")).read()
with open(os.path.join(root, "cargo_pids.txt"), "a") as f:
    f.write(f"{os.getpid()}\n")
time.sleep(float(os.environ.get("FAKE_SLEEP", "0")))
with open(os.path.join(root, "cargo_calls.txt"), "a") as f:
    f.write(" ".join(sys.argv[1:]) + "\n")
def msg(level, text):
    print(json.dumps({"reason": "compiler-message", "message": {"level": level, "rendered": text}}))
if "SYNTAX_ERROR" in lib:
    n = lib.splitlines().index("SYNTAX_ERROR") + 1
    msg("error", f"crates/k/src/lib.rs:{n}:1: error[E0425]: cannot find value `SYNTAX_ERROR` in this scope")
    msg("error", "error: aborting due to 1 previous error")
    print("error: could not compile `k`")
    sys.exit(101)
if "WARN" in lib:
    msg("warning", "crates/k/src/lib.rs:1:1: warning: unused variable")
if sys.argv[1] == "build":
    print(json.dumps({"reason": "compiler-artifact", "target": {"name": "ploceus"}, "executable": os.environ["FAKE_PLOCEUS"]}))
    if "fuzz_nightly" in sys.argv:
        print(json.dumps({"reason": "compiler-artifact", "target": {"name": "fuzz_nightly"}, "executable": os.environ["FAKE_FUZZ"]}))
    sys.exit(0)
if sys.argv[1] == "test":
    if "FAILTEST" in lib:
        print("test fillet::edge ... FAILED\n\nfailures:\n\n---- fillet::edge stdout ----\n")
        print("thread 'fillet::edge' panicked at crates/k/tests/fillet.rs:12:5:\nassertion failed: ok")
        print("test result: FAILED. 3 passed; 1 failed; 0 ignored; finished in 0.50s")
        sys.exit(101)
    print("test fillet::edge ... ok\ntest result: ok. 4 passed; 0 failed; 0 ignored; finished in 0.40s")
'''

# The fake ploceus: the kernel's lib.rs decides what a build gives.
FAKE_PLOCEUS = r'''
import os, sys, time
root = os.environ["DEV_ROOT"]
lib = open(os.path.join(root, "crates/k/src/lib.rs")).read()
src = open(sys.argv[2]).read()
if "PANIC" in lib:
    print("thread 'main' panicked at crates/k/src/lib.rs:7:9:\nindex out of bounds")
    sys.exit(101)
if "SLOWDESIGN" in lib:
    t = time.process_time()
    while time.process_time() - t < 0.8:
        pass
name = sys.argv[2].removesuffix(".weave")
if "REFUSE" in lib and "refusable" in src:
    print(f"{name}: a test design\nbuilt in 12 ms, 1 part, 1 error, 0 warnings\n")
    print("error[E0904]: the round does not fit on body.edge")
    sys.exit(1)
print(f"{name}: a test design\nbuilt in 9 ms, 1 part, 0 errors, 0 warnings\n")
print(f"part p (PLA): {src.strip()}")
print("note[N0100] checked")
'''

FAKE_FUZZ = r'''
import sys
print("case", sys.argv)
sys.exit(1 if sys.argv[-1].endswith(":13") else 0)
'''


def alive(pid):
    if sys.platform != "linux":
        return subprocess.run(["ps", "-o", "stat=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()[:1] not in ("", "Z")
    try:
        with open(f"/proc/{pid}/stat") as f:
            return f.read().split(") ")[1][0] != "Z"
    except OSError:
        return False


class DevTest(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="devtest-")
        os.makedirs(os.path.join(self.root, "crates/k/src"))
        os.makedirs(os.path.join(self.root, "crates/ploceus-cli"))
        os.makedirs(os.path.join(self.root, "designs/a"))
        os.makedirs(os.path.join(self.root, "designs/b"))
        os.makedirs(os.path.join(self.root, "bin"))
        self.write("Cargo.toml", "[workspace]\n")
        self.write("crates/k/src/lib.rs", "fine\n")
        self.write("designs/a/one.weave", "box 10 refusable\n")
        self.write("designs/b/two.weave", "box 20\n")
        for name, body in (("cargo", FAKE_CARGO), ("ploceus", FAKE_PLOCEUS), ("fuzz", FAKE_FUZZ)):
            p = os.path.join(self.root, "bin", name)
            with open(p, "w") as f:
                f.write(f"#!{sys.executable}\n" + textwrap.dedent(body))
            os.chmod(p, 0o755)
        self.env = dict(os.environ, DEV_ROOT=self.root, DEV_CARGO=os.path.join(self.root, "bin/cargo"),
                        FAKE_PLOCEUS=os.path.join(self.root, "bin/ploceus"), FAKE_FUZZ=os.path.join(self.root, "bin/fuzz"),
                        DEV_POLL="0.05", DEV_DEBOUNCE="0.05")
        for k in [k for k in self.env if k.startswith("DEV_") and k not in ("DEV_ROOT", "DEV_CARGO", "DEV_POLL", "DEV_DEBOUNCE")]:
            self.env.pop(k)  # the caller's DEV_PROFILE, DEV_STATE_DIR, ... must not leak in

    def tearDown(self):
        self.dev("stop")
        shutil.rmtree(self.root, ignore_errors=True)

    def write(self, path, text):
        p = os.path.join(self.root, path)
        with open(p, "w") as f:
            f.write(text)
        # Make sure the change is visible even on a coarse clock.
        st = os.stat(p)
        os.utime(p, ns=(st.st_atime_ns, st.st_mtime_ns + 1_000_000))

    def dev(self, *args, timeout=60, env=None):
        r = subprocess.run([DEV, *args], cwd=self.root, env=env or self.env, capture_output=True, text=True, timeout=timeout)
        return r.returncode, r.stdout + r.stderr

    def state(self):
        with open(os.path.join(self.root, "target/dev/state.json")) as f:
            return json.load(f)

    def cargo_pids(self):
        try:
            with open(os.path.join(self.root, "cargo_pids.txt")) as f:
                return [int(x) for x in f.read().split()]
        except OSError:
            return []

    def cargo_calls(self):
        try:
            with open(os.path.join(self.root, "cargo_calls.txt")) as f:
                return f.read().splitlines()
        except OSError:
            return []

    # ------------------------------------------------------------------

    def test_add_validates_and_lists(self):
        self.assertEqual(self.dev("add", "designs/a/one.weave")[0], 0)
        self.assertEqual(self.dev("add", "designs/a/one.weave")[0], 0)  # twice is fine
        self.assertEqual(self.dev("add", "nope.weave")[0], 2)
        self.assertEqual(self.dev("add", "fuzz:round:1")[0], 2)
        self.assertEqual(self.dev("add", "fuzz:round:0x12:17", "test:-p k edge")[0], 0)
        code, out = self.dev("list")
        self.assertEqual(out.split("\n")[:3], ["designs/a/one.weave", "fuzz:round:0x12:17", "test:-p k edge"])
        self.dev("rm", "designs/a/one.weave")
        self.assertNotIn("one.weave", self.dev("list")[1])
        self.assertEqual(self.dev("frobnicate")[0], 2)

    def test_run_reports_changes_since_last_look(self):
        self.dev("add", "designs/a/one.weave", "designs/b/two.weave")
        code, out = self.dev("run")
        self.assertEqual(code, 0, out)
        self.assertIn("rebuilt in", out)
        # Nothing changed: no rebuild, nothing rerun, everything unchanged.
        code, out = self.dev("run")
        self.assertEqual(code, 0, out)
        self.assertIn("no rebuild needed", out)
        self.assertIn("unchanged: designs/a/one.weave ok", out)
        self.assertEqual(len(self.cargo_calls()), 1)
        # A kernel edit makes one design refuse: reported first, with the new code and the
        # digest against its last good run.
        self.write("crates/k/src/lib.rs", "REFUSE\n")
        code, out = self.dev("run")
        self.assertEqual(code, 1, out)
        lines = out.splitlines()
        self.assertEqual(lines[1], "not ok:")
        self.assertIn("designs/a/one.weave: refused E0904", out)
        self.assertIn("now refuses (was ok)", out)
        self.assertIn("new E0904", out)
        self.assertIn("+error[E0904]: the round does not fit on body.edge", out)
        self.assertIn("-part p (PLA): box 10 refusable", out)
        self.assertIn("unchanged: designs/b/two.weave ok", out)
        # Fixed again: now builds.
        self.write("crates/k/src/lib.rs", "fine again\n")
        code, out = self.dev("run")
        self.assertEqual(code, 0, out)
        self.assertIn("now builds (was refused)", out)
        self.assertIn("gone E0904", out)

    def test_build_errors_come_first_with_file_line(self):
        self.dev("add", "designs/b/two.weave")
        self.dev("run")
        self.write("crates/k/src/lib.rs", "fine\nSYNTAX_ERROR\n")
        code, out = self.dev("run")
        self.assertEqual(code, 1, out)
        lines = out.splitlines()
        self.assertTrue(lines[1].startswith("BUILD FAILED (1 error)"), out)
        self.assertEqual(lines[2], "  crates/k/src/lib.rs:2:1: error[E0425]: cannot find value `SYNTAX_ERROR` in this scope")
        self.assertNotIn("aborting", out)
        # status agrees and does not rebuild.
        code, out2 = self.dev("status")
        self.assertEqual(code, 1)
        self.assertIn("BUILD FAILED", out2)

    def test_design_edit_reruns_only_that_design(self):
        self.dev("add", "designs/a/one.weave", "designs/b/two.weave")
        self.dev("run")
        st = self.state()
        at_a = st["results"]["designs/a/one.weave"]["at"]
        self.write("designs/b/two.weave", "box 30\n")
        code, out = self.dev("run")
        self.assertEqual(code, 0, out)
        self.assertIn("digest changed", out)
        self.assertIn("+part p (PLA): box 30", out)
        st = self.state()
        self.assertEqual(st["results"]["designs/a/one.weave"]["at"], at_a)
        self.assertEqual(len(self.cargo_calls()), 1)  # the crates did not change: no cargo

    def test_crash_test_and_fuzz_targets(self):
        self.dev("add", "designs/b/two.weave", "test:-p k --test fillet edge", "fuzz:round:7:12", "fuzz:round:7:13")
        code, out = self.dev("run")
        self.assertEqual(code, 1, out)  # fuzz case 13 fails
        self.assertIn("test:-p k --test fillet edge ok: 4 passed, 0 failed", out)
        self.assertIn("fuzz:round:7:13: fail", out)
        self.assertIn("fuzz:round:7:12 ok", out)
        self.assertTrue(any("fuzz_nightly" in c for c in self.cargo_calls()))
        self.assertTrue(any(c.startswith("test --profile iter") and c.endswith("-p k --test fillet edge") for c in self.cargo_calls()))
        self.dev("rm", "fuzz:round:7:13")
        self.write("crates/k/src/lib.rs", "PANIC FAILTEST\n")
        code, out = self.dev("run")
        self.assertEqual(code, 1, out)
        self.assertIn("designs/b/two.weave: crash", out)
        self.assertIn("panicked at crates/k/src/lib.rs:7:9: index out of bounds", out)
        self.assertIn("now crashes (was ok)", out)
        self.assertIn("test:-p k --test fillet edge: fail: 3 passed, 1 failed", out)
        self.assertIn("crates/k/tests/fillet.rs:12:5: assertion failed: ok", out)

    def test_time_change_is_reported(self):
        self.dev("add", "designs/b/two.weave")
        self.dev("run")
        self.write("crates/k/src/lib.rs", "SLOWDESIGN\n")
        code, out = self.dev("run")
        self.assertIn("time ", out)
        self.assertIn("cpu", out)

    def test_test_time_ignores_compile_time(self):
        self.dev("add", "test:-p k edge")
        self.dev("run")
        self.write("crates/k/src/lib.rs", "slow compile\n")
        code, out = self.dev("run", env=dict(self.env, FAKE_SLEEP="1.5"))
        self.assertEqual(code, 0, out)
        self.assertNotIn("time", out.split("\n", 1)[1])
        self.assertIn("unchanged: test:-p k edge ok: 4 passed", out)

    def test_wait_without_daemon_starts_one(self):
        self.dev("add", "designs/b/two.weave")
        code, out = self.dev("wait", "--timeout", "30")
        self.assertEqual(code, 0, out)
        self.assertIn("designs/b/two.weave", out)
        # Current already: returns at once, without cargo.
        n = len(self.cargo_calls())
        code, out = self.dev("wait")
        self.assertEqual(code, 0)
        self.assertEqual(len(self.cargo_calls()), n)
        self.assertIn("watching (pid", self.dev("status")[1])

    def test_wait_timeout_holds_without_daemon(self):
        # No daemon and a slow build: wait still returns at its timeout (the build goes on in
        # the daemon it started) and a later wait gets the result.
        self.dev("add", "designs/b/two.weave")
        env = dict(self.env, FAKE_SLEEP="4")
        t = time.time()
        code, out = self.dev("wait", "1", env=env)
        self.assertEqual(code, 124, out)
        self.assertLess(time.time() - t, 4)
        code, out = self.dev("wait", "--timeout", "30", env=env)
        self.assertEqual(code, 0, out)
        self.assertEqual(len(self.cargo_calls()), 1)

    def test_bad_arguments_are_usage_errors(self):
        self.dev("add", "designs/b/two.weave")
        for args in (["wait", "--timeout"], ["wait", "soon"], ["wait", "0"], ["log", "abc"], ["run", "--release"],
                     ["status", "bogus"], ["status", "--full"], ["rm", "nothing"], ["add"], ["rm"],
                     ["add", "crates/k/src/lib.rs"], ["watch", "--idle", "x"], ["stop", "now"]):
            code, out = self.dev(*args)
            self.assertEqual(code, 2, f"{args}: {out}")
            self.assertNotIn("Traceback", out)
        code, out = self.dev("add", "test:edge")
        self.assertEqual(code, 0)
        self.assertIn("no -p", out)
        self.assertEqual(self.cargo_calls(), [])

    def test_status_full_prints_the_digest(self):
        self.dev("add", "designs/b/two.weave")
        self.dev("run")
        code, out = self.dev("status", "--full", "./designs/b/two.weave")
        self.assertEqual(code, 0, out)
        self.assertIn("part p (PLA): box 20", out)

    def test_hung_build_times_out(self):
        self.dev("add", "designs/b/two.weave")
        t = time.time()
        code, out = self.dev("run", env=dict(self.env, FAKE_SLEEP="30", DEV_BUILD_TIMEOUT="1"))
        self.assertEqual(code, 1, out)
        self.assertLess(time.time() - t, 10)
        self.assertIn("cargo timed out after 1 s", out)
        self.assertFalse(any(alive(p) for p in self.cargo_pids()))

    def test_stop_kills_the_build_and_records_nothing(self):
        self.dev("add", "designs/b/two.weave")
        env = dict(self.env, FAKE_SLEEP="30")
        self.dev("watch", env=env)
        for _ in range(100):
            if self.cargo_pids():
                break
            time.sleep(0.05)
        t = time.time()
        code, out = self.dev("stop")
        self.assertIn("stopped", out)
        self.assertLess(time.time() - t, 5)
        time.sleep(0.2)
        self.assertFalse(any(alive(p) for p in self.cargo_pids()), "cargo outlived the daemon")
        # The cut-off build is not a result: the next wait builds again and succeeds.
        code, out = self.dev("wait", "--timeout", "30")
        self.assertEqual(code, 0, out)
        self.assertNotIn("BUILD FAILED", out)

    def test_two_worktrees_at_once(self):
        other = tempfile.mkdtemp(prefix="devtest2-")
        try:
            shutil.copytree(self.root, other, dirs_exist_ok=True)
            env2 = dict(self.env, DEV_ROOT=other)
            for env in (self.env, env2):
                subprocess.run([DEV, "add", "designs/a/one.weave"], cwd=env["DEV_ROOT"], env=env, capture_output=True)
                self.assertEqual(subprocess.run([DEV, "watch"], cwd=env["DEV_ROOT"], env=env, capture_output=True).returncode, 0)
            pids = []
            for r in (self.root, other):
                with open(os.path.join(r, "target/dev/daemon.pid")) as f:
                    pids.append(f.read().split()[0])
            self.assertNotEqual(pids[0], pids[1])
            self.write("crates/k/src/lib.rs", "REFUSE\n")
            self.assertEqual(self.dev("wait", "--timeout", "30")[0], 1)
            r = subprocess.run([DEV, "wait", "--timeout", "30"], cwd=other, env=env2, capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            subprocess.run([DEV, "stop"], cwd=other, env=env2, capture_output=True)
            self.assertIn("watching (pid", self.dev("status")[1])
        finally:
            subprocess.run([DEV, "stop"], cwd=other, env=dict(self.env, DEV_ROOT=other), capture_output=True)
            shutil.rmtree(other, ignore_errors=True)

    def test_root_is_the_worktree_you_are_in(self):
        # Another checkout's scripts/dev run from inside this worktree works on this worktree.
        other = tempfile.mkdtemp(prefix="devtest-script-")
        try:
            os.makedirs(os.path.join(other, "scripts"))
            shutil.copy(DEV, os.path.join(other, "scripts/dev"))
            env = dict(self.env)
            env.pop("DEV_ROOT")
            r = subprocess.run([os.path.join(other, "scripts/dev"), "add", "b/two.weave"], cwd=os.path.join(self.root, "designs"),
                               env=env, capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertTrue(os.path.exists(os.path.join(self.root, "target/dev/targets.json")))
            self.assertFalse(os.path.exists(os.path.join(other, "target")))
        finally:
            shutil.rmtree(other, ignore_errors=True)

    def test_watch_wait_stop(self):
        self.dev("add", "designs/a/one.weave")
        code, out = self.dev("watch")
        self.assertEqual(code, 0, out)
        self.assertIn("watching", out)
        code, out = self.dev("watch")
        self.assertIn("already watching", out)
        code, out = self.dev("wait", "--timeout", "30")
        self.assertEqual(code, 0, out)
        self.write("crates/k/src/lib.rs", "REFUSE\n")
        code, out = self.dev("wait", "--timeout", "30")
        self.assertEqual(code, 1, out)
        self.assertIn("now refuses (was ok)", out)
        # The daemon did the work, not the waiting process: status shows it is current.
        code, out = self.dev("status")
        self.assertIn("watching (pid", out)
        self.assertIn("results current", out)
        # Adding a target counts as a change.
        self.dev("add", "designs/b/two.weave")
        code, out = self.dev("wait", "--timeout", "30")
        self.assertIn("designs/b/two.weave", out)
        self.assertIn("new target", out)
        code, out = self.dev("stop")
        self.assertIn("stopped", out)
        self.assertIn("not watching", self.dev("status")[1])

    def test_daemon_survives_its_shell_being_killed(self):
        # A shell in its own process group starts the daemon then lingers; killing that
        # whole group (what a sandbox does to a finished call's jobs) leaves the daemon.
        sh = subprocess.Popen(["bash", "-c", f"'{DEV}' watch; sleep 60"], cwd=self.root, env=self.env,
                              start_new_session=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        pidfile = os.path.join(self.root, "target/dev/daemon.pid")
        for _ in range(100):
            if os.path.exists(pidfile):
                break
            time.sleep(0.05)
        time.sleep(0.3)
        os.killpg(sh.pid, signal.SIGKILL)
        sh.wait()
        sh.stdout.close()
        time.sleep(0.3)
        code, out = self.dev("status")
        self.assertIn("watching (pid", out)
        with open(pidfile) as f:
            pid = int(f.read())
        self.assertNotEqual(os.getpgid(pid), sh.pid)

    def test_wait_times_out(self):
        self.dev("add", "designs/b/two.weave")
        env = dict(self.env, FAKE_SLEEP="20")
        subprocess.run([DEV, "watch"], cwd=self.root, env=env, capture_output=True)
        t = time.time()
        code, out = self.dev("wait", "--timeout", "1", env=env)
        self.assertEqual(code, 124, out)
        self.assertLess(time.time() - t, 8)
        self.assertIn("timed out after 1 s; now: building", out)

    def test_editing_during_a_run_is_picked_up(self):
        self.dev("add", "designs/b/two.weave")
        env = dict(self.env, FAKE_SLEEP="1")
        subprocess.run([DEV, "watch"], cwd=self.root, env=env, capture_output=True)
        time.sleep(0.4)  # the daemon is now building
        self.write("crates/k/src/lib.rs", "PANIC\n")
        code, out = self.dev("wait", "--timeout", "30", env=env)
        self.assertEqual(code, 1, out)
        self.assertIn("crash", out)


if __name__ == "__main__":
    unittest.main(verbosity=1)
