"""Offline Freehand harness integration tests. Run after cargo build --release."""
import argparse
import json
import base64
import os
import struct
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock
import run
import workbench as wb

BOX = """param high = 20 in 10..30
part base material PLA {
    x = box(12,12,h: high)
}
check height(base) >= 20
"""
HELD = """printer { nozzle: 0.4 mm, layer: 0.2 mm }
part arm material PETG {
  body = box(80, 20, h: 8)
}
fixed arm.body.side(-x)
load 10 N on arm.body.side(+x) toward -z
check safety_factor(arm) >= 2
"""


class WorkbenchTests(unittest.TestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.root = Path(d.name) / "project"
        self.root.mkdir()
        self.docs = Path(__file__).resolve().parent / "kit" / "skills"
        self.s = wb.Session(run.PLOCEUS, self.root, Path(d.name) / "state", docs=self.docs)
        self.b = wb.Bridge(self.s)
        self.s.start("A 20 mm cube")

    def cli(self, *args, success=True):
        r = subprocess.run([run.PLOCEUS, *args], cwd=self.root, text=True, capture_output=True, timeout=180)
        self.assertEqual(r.returncode == 0, success, r.stdout + r.stderr)
        return r.stdout + r.stderr

    def test_counts_and_parts_read_from_a_cut_short_build(self):
        tail = "   = fix: did you mean `b.top`\nend: 1 error, 2 warnings; first error[E0514] base.c; fix: did you mean `b.top`\n"
        self.assertEqual(wb.extract_counts(tail)[:2], (1, 2))
        full = "t\nbuilt in 3 ms, 1 part, 0 errors, 0 warnings\n\npart p: 1 x 1 x 1 mm\n  b  box\nend: 0 errors, 0 warnings\n"
        out, parts = wb.compact_digest(full, None)
        again, _ = wb.compact_digest(full, parts)
        self.assertIn("[unchanged]", again)
        self.assertTrue(again.rstrip().endswith("end: 0 errors, 0 warnings"), again)

    def test_a_problem_told_twice_in_one_call_is_told_once(self):
        one = "error[E0514] base.c: no such face\n  --> design.weave:3:5\n   = fix: did you mean `b.top`\n"
        said = wb.once("built\n" + one + "end: 1 error\nno check was run\n" + one + "wrote a.png\n")
        self.assertEqual(said, "built\n" + one + "end: 1 error\nno check was run\n(1 problem as above)\nwrote a.png\n")
        self.assertEqual(wb.once(one + one.replace("base.c", "base.d")), one + one.replace("base.c", "base.d"))

    def test_the_gate_finds_the_answers_the_agents_shell_kept(self):
        home = self.s.state / "home"
        s = wb.Session(run.PLOCEUS, self.root, self.s.state / "2", docs=self.docs, home=home)
        s.start("A 20 mm cube")
        with mock.patch.object(wb.subprocess, "run", side_effect=lambda *a, **k: self.assertEqual(k["env"]["HOME"], str(home)) or mock.DEFAULT) as ran:
            ran.return_value = subprocess.CompletedProcess([], 1, "{}", "")
            s.path.write_text(BOX)
            s.check()
        self.assertTrue(ran.called)

    def test_exploration(self):
        self.s.path.write_text(BOX)
        self.assertIn("12 x 12 x 24", self.cli("build", "design.weave", "--set", "high=24"))
        self.cli("build", "design.weave", "--strict", "--set", "high=12", success=False)
        self.cli("build", "design.weave", "--strict")
        rows = self.cli("sweep", "design.weave", "--param", "high=10:30:10", "--require", "checks")
        self.assertIn("reject high=10", rows)
        self.assertIn("pass high=20", rows)
        self.assertIn("best: high=20", self.cli("optimize", "design.weave", "--vary", "high", "--require", "checks"))
        for value in ("high=10:30:0", "high=1:500:1", "unknown=1:3:1", "high=1:3:-1"):
            self.cli("sweep", "design.weave", "--param", value, success=False)
        self.assertEqual(BOX, self.s.path.read_text())

    def test_resumed_cost(self):
        events = [
            {"type": "result", "session_id": "a", "total_cost_usd": 0.15},
            {"type": "result", "session_id": "a", "total_cost_usd": 0.18},
            {"type": "result", "session_id": "b", "total_cost_usd": 0.05},
        ]
        self.assertAlmostEqual(run.spent(events), 0.23)

    def test_mcp_exposes_only_shell(self):
        init = self.b.handle({"jsonrpc": "2.0", "id": 1, "method": "initialize"})
        self.assertEqual(init["result"]["serverInfo"]["name"], "ploceus")
        tools = self.b.handle({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})["result"]["tools"]
        self.assertEqual([t["name"] for t in tools], ["shell"])
        err = self.b.handle({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "build", "arguments": {}}})
        self.assertTrue(err["result"]["isError"])

    def test_stdlib_png_resize(self):
        # 1300x860 solid RGB PNG must shrink to multiples of 28 within (672, 476) with no Pillow.
        row = bytearray([100, 150, 200] * 1300)
        raw = wb._encode_png_rgb(1300, 860, [row] * 860)
        out = wb.resize_png(raw, (672, 476))
        w, h = struct.unpack(">II", out[16:24])
        self.assertLessEqual(w, 672)
        self.assertLessEqual(h, 476)
        self.assertEqual(w % 28, 0)
        self.assertEqual(h % 28, 0)
        dec = wb._decode_png_rgb(out)
        self.assertIsNotNone(dec)
        self.assertEqual(dec[2][0][:3], bytearray([100, 150, 200]))

    @unittest.skipUnless(wb.bash(), "requires Bash")
    def test_freehand_shell_docs_and_gate(self):
        (self.root / "secret.txt").write_text("private")
        r1 = self.b.shell({
            "command": f"""set -e
test ! -e secret.txt
test -z "$CLAUDE_CODE_OAUTH_TOKEN"
test -f "$PLOCEUS_DOCS"/ploceus-assembly/SKILL.md
python3 -c 'print("hello")' | tr a-z A-Z > scratch/said
cat >design.weave <<'END'
{BOX}
END
ploceus render design.weave a.png --view iso --max-dim 672x476 --then b.png --view front,right""",
            "image": ["a.png", "b.png", "missing.png", "../secret.txt"],
        })
        txt = "\n".join(x["text"] for x in r1 if x["type"] == "text")
        imgs = [x for x in r1 if x["type"] == "image"]
        self.assertIn("Shell exit 0", txt)
        self.assertIn("Saved design.weave", txt)
        self.assertIn("[meter: call 1", txt)
        self.assertIn("missing.png", txt)
        self.assertEqual(len(imgs), 2)
        for im in imgs:
            raw = base64.b64decode(im["data"])
            w, h = struct.unpack(">II", raw[16:24])
            self.assertLessEqual(w, 672)
            self.assertLessEqual(h, 476)
            self.assertEqual(w % 28, 0)
            self.assertEqual(h % 28, 0)
        self.assertFalse((self.root / "scratch").exists())
        self.assertNotIn("Saved", self.b.shell({"command": "cp design.weave scratch/try.weave"})[0]["text"])
        self.assertFalse((self.root / "scratch").exists())
        self.assertIn("HELLO", self.b.shell({"command": "cat scratch/said"})[0]["text"])
        self.assertEqual(self.s.check(), [])
        # Identical second build collapses unchanged part feature lists.
        # (The render printed the short digest, without them.)
        self.b.shell({"command": "ploceus build design.weave"})
        r2 = self.b.shell({"command": "ploceus build design.weave"})
        txt2 = "\n".join(x["text"] for x in r2 if x["type"] == "text")
        self.assertIn("[unchanged]", txt2)
        # Verify native 3D zoom (--at/--zoom) and opt-in full_res: true bypasses downscaling.
        r3 = self.b.shell({
            "command": "ploceus render design.weave zoom.png --view right --section x=0 --at 0,0,18 --zoom 4",
            "image": "zoom.png",
            "full_res": True,
        })
        z_img = [x for x in r3 if x["type"] == "image"][0]
        zw, zh = struct.unpack(">II", base64.b64decode(z_img["data"])[16:24])
        self.assertGreater(zw, 672)
        self.assertGreater(zh, 476)
        # Failing check triggers clean-gate retry.
        self.s.path.write_text(BOX.replace(">= 20", ">= 30"))
        self.assertTrue(self.s.check())

    def test_a_design_is_not_done_before_its_simulated_checks_ran(self):
        self.s.path.write_text(HELD)
        with mock.patch.dict(os.environ, {"PLOCEUS_SIM_CACHE": str(self.s.state / "kept")}):
            said = self.s.check()[0]["text"]
            self.assertIn("safety_factor(arm) >= 2", said)
            self.assertIn("ploceus test design.weave", said)
            self.cli("test", "design.weave")
            self.assertEqual(self.s.check(), [])

    @unittest.skipUnless(wb.bash(), "requires Bash")
    def test_simulation_switched_off_reaches_the_agents_shell_and_the_gate(self):
        """From `run.py` down: what it gives Claude Code, what that gives the tool server, and its shell."""
        fake = self.root.parent / "claude"
        fake.write_text(f"""#!{sys.executable}
import json, os, sys
servers = json.loads(sys.argv[sys.argv.index("--mcp-config") + 1])["mcpServers"]
print(json.dumps({{"type": "seen", "own": os.environ.get("PLOCEUS_SIMULATION"), "server": servers["ploceus"].get("env")}}))
""")
        fake.chmod(0o755)
        args = argparse.Namespace(model="m", effort="medium", budget=1, build_tool=True, variant="H", timeout=60, capture="")
        for value in ("off", None):
            given = {"CLAUDE_BIN": str(fake), "PLOCEUS_EVAL_TOKEN": "test", **({"PLOCEUS_SIMULATION": value} if value else {})}
            with mock.patch.dict(os.environ, given):
                if value is None:
                    os.environ.pop("PLOCEUS_SIMULATION", None)
                events, _ = run.run_agent({"id": "t", "prompt": "p"}, self.root, args)
                self.assertEqual((events[0]["own"], events[0]["server"]), (value, {"PLOCEUS_SIMULATION": value} if value else None))
                self.assertIn(f"={value or ''}=", self.b.shell({"command": "echo =${PLOCEUS_SIMULATION}="})[0]["text"])
                self.s.path.write_text(HELD)
                self.assertEqual("not run since" in "".join(b["text"] for b in self.s.check()), value is None)

    def test_a_check_that_is_not_proven_is_no_pass(self):
        self.s.path.write_text("part arm material al6061 {\n  a = box(100, 20, h: 10)\n}\nfixed arm.a.side(-x)\nload 240 N on arm.a.side(+x) toward -z\n"
                               "check safety_factor(arm) >= 3.6\n")
        with mock.patch.dict(os.environ, {"PLOCEUS_SIM_CACHE": str(self.s.state / "kept")}):
            self.assertIn("not proven", self.cli("test", "design.weave", success=False))
            said = self.s.check()[0]["text"]
            self.assertIn("safety_factor(arm) >= 3.6", said)
            self.assertIn("no pass", said)
            self.assertIs(json.loads(self.s.receipt.read_text())["clean"], False)

    def test_an_estimate_that_keeps_its_limit_is_told_and_does_not_hold_it_up(self):
        self.s.path.write_text("printer { nozzle: 0.4 mm, layer: 0.2 mm }\npart arm material PETG {\n  body = box(80, 20, h: 8)\n}\nfixed arm.body.side(-x)\n"
                               "load 5 N on arm.body.side(+x) toward -z\ncheck fatigue(arm, cycles: 1000) >= 1\n")
        with mock.patch.dict(os.environ, {"PLOCEUS_SIM_CACHE": str(self.s.state / "kept")}):
            said = self.cli("test", "design.weave")
            self.assertIn("only an estimate", said)
            self.assertNotIn("pass  fatigue", said)
            self.assertEqual(self.s.check(), [])

    def test_shell_limits_are_documented_and_named_when_hit(self):
        desc = wb.SHELL_TOOL["description"]
        self.assertIn(f"{wb.WALL_LIMIT} s wall clock", desc)
        self.assertIn("background jobs", desc)
        said = wb.limit_message("ploceus build design.weave & sleep 90", None, True)
        self.assertTrue(said.startswith(f"Shell killed after {wb.WALL_LIMIT} s"), said)
        self.assertIn("it was running: ploceus build design.weave & sleep 90", said)
        self.assertIn("simulates nothing", said)
        self.assertIn("one check per call", wb.limit_message("ploceus test design.weave", None, True))
        self.assertIn("Background jobs", said)
        self.assertIn("out of memory", wb.limit_message("ploceus sweep d.weave", 128 + 9, False))
        self.assertIsNone(wb.limit_message("ploceus build a.weave 2>&1 && ls", 1, False))
        self.assertNotIn("Background", wb.limit_message("ploceus build a.weave 2>&1 && ls", None, True))
        # The memory limit is named too, and a Rust allocation failure (an abort) is read as it.
        self.assertIn(f"{wb.MEMORY_LIMIT_GB} GB of memory", desc)
        said = wb.limit_message("ploceus build d.weave", 134, False, "memory allocation of 8589934592 bytes failed\n")
        self.assertIn(f"ran out of memory (exit 134): the per-call limit is {wb.MEMORY_LIMIT_GB} GB", said)
        self.assertIsNone(wb.limit_message("python3 a.py", 1, False, "ValueError: no\n"))

    @unittest.skipUnless(wb.bash(), "requires Bash")
    def test_shell_timeout_returns_a_message(self):
        old = wb.WALL_LIMIT
        wb.WALL_LIMIT = 1
        try:
            out = self.b.shell({"command": "echo started; sleep 5"})
        finally:
            wb.WALL_LIMIT = old
        txt = out[0]["text"]
        self.assertTrue(txt.startswith("Shell killed after 1 s"), txt)
        self.assertIn("it was running: echo started; sleep 5", txt)
        self.assertIn("started", txt)

    @unittest.skipUnless(wb.bash() and os.name != "nt" and wb.shutil.which("cc"), "requires POSIX and a C compiler")
    def test_a_command_out_of_time_gets_a_last_word(self):
        old = wb.WALL_LIMIT
        wb.WALL_LIMIT = 1
        try:
            # Something called `ploceus`, its output through a pipe. (A program, not a script:
            # macOS knows a running script by its interpreter's name, not its own.)
            src = self.s.mirror / "said.c"
            src.write_text('#include <signal.h>\n#include <unistd.h>\n'
                           'void end(int s) { write(1, "last word\\n", 10); _exit(0); }\n'
                           'int main(void) { signal(SIGTERM, end); for (;;) pause(); }\n')
            subprocess.run(["cc", "-o", str(src.with_name("ploceus")), str(src)], check=True)
            out = self.b.shell({"command": "./ploceus build d.weave | cat"})
        finally:
            wb.WALL_LIMIT = old
        self.assertRegex(out[0]["text"], r"(?m)^last word$")

    @unittest.skipUnless(wb.bash() and os.name != "nt", "requires POSIX")
    def test_background_jobs_end_with_the_call(self):
        t = time.monotonic()
        out = self.b.shell({"command": "sleep 60 & echo $!"})[0]["text"]
        self.assertLess(time.monotonic() - t, 10)
        pid = int(out.split()[-1])
        for _ in range(50):
            if not Path(f"/proc/{pid}").exists() and subprocess.run(["ps", "-p", str(pid)], capture_output=True).returncode:
                return
            time.sleep(0.05)
        self.fail("the background job outlived its call")

    @unittest.skipUnless(wb.bash(), "requires Bash")
    def test_keys_stay_out_of_the_shell(self):
        with mock.patch.dict(os.environ, {"ANTHROPIC_API_KEY": "k1", "PLOCEUS_TOOLS_TOKEN": "k2"}):
            out = self.b.shell({"command": "env"})[0]["text"]
        self.assertNotIn("k1", out)
        self.assertNotIn("PLOCEUS_TOOLS_TOKEN", out)

    def test_clean_gate_keeps_the_request_binding_and_counts_no_accepted_warning(self):
        self.s.path.write_text(SLOT)
        said = self.s.check()[0]["text"]
        self.assertIn("1 warnings", said)
        self.assertIn("without removing anything the request asked for", said)
        self.assertIn("accept it with the reason", said)
        self.assertIn("say so in your reply", said)
        self.s.path.write_text(SLOT + 'accept W0752 flipped.track "the slot was asked for; print with supports"\n')
        self.assertEqual(self.s.check(), [])
        acc = run.measure(self._ws(SLOT + 'accept W0752 flipped "kept"\n'))["accepted"]
        self.assertEqual([(a["code"], a["path"], a["reason"]) for a in acc], [("W0752", "flipped", "kept")])

    def test_judge_sees_accepted_warnings_with_reasons(self):
        ws = self._ws(SLOT + 'accept W0752 flipped "the slot was asked for; print with supports"\n')
        said = run.accepted_text(ws / "design.weave")
        self.assertIn("W0752 flipped: `flipped` lying on its +z side bridges too far", said)
        self.assertIn("reason given: the slot was asked for; print with supports", said)
        prompt = run.JUDGE.format(requests="1. a slot", reply="", accepted=said)
        self.assertIn("Warnings the designer accepted", prompt)
        self.assertEqual(run.accepted_text(self._ws(BOX) / "design.weave"), "")

    def _ws(self, src):
        d = tempfile.mkdtemp(dir=self.root.parent)
        (Path(d) / "design.weave").write_text(src)
        return Path(d)


SLOT = """design s "slot bridge"
part flipped material PLA print: flipped {
  plate  = box(78, 20, h: 3) at {x: 0, y: 40, z: 14.5}
  cheek  = add box(67, 3, h: 8.5) at {x: 0, y: 45, z: 6}
  track  = cut slot(42.6, 3.4) on cheek.side(+y) at {x: 7, z: 10} through
}
"""


class CapturedAttemptsTests(unittest.TestCase):
    """Designs that built with an error are kept once each, in the layout `ploceus` reads."""

    def test_hash_matches_ploceus_and_a_design_is_kept_once(self):
        # The same value crates/ploceus-cli/src/validation/attempts.rs gives.
        self.assertEqual(wb.attempt_hash([("design.weave", b"x")]), "7529c107f754bb85")
        with tempfile.TemporaryDirectory() as d:
            root, dest = Path(d) / "work", Path(d) / "attempts"
            (root / "parts").mkdir(parents=True)
            (root / "design.weave").write_text(BOX)
            (root / "parts" / "lid.weave").write_text("part lid material PLA {\n  b = box(5, 5, h: 1)\n}\n")
            (root / "notes.txt").write_text("scratch")
            at = wb.capture_attempt(dest, root, "design.weave", "error[E0520] ...")
            self.assertIsNotNone(at)
            self.assertEqual(sorted(p.relative_to(at).as_posix() for p in at.rglob("*") if p.is_file()),
                             ["design.weave", "digest.txt", "meta.tsv", "parts/lid.weave"])
            self.assertIn("main\tdesign.weave", (at / "meta.tsv").read_text())
            # What the shell printed is kept without the user's name or home folder.
            home = Path.home()
            self.assertEqual(wb.nameless(f"{home}/x.md"), "~/x.md")
            self.assertNotIn(str(home), wb.nameless(f"1 {home.name} {home.name} .\n{home}/y"))
            # Built again unchanged: not kept twice. Changed: a second attempt.
            self.assertIsNone(wb.capture_attempt(dest, root, "design.weave", "again"))
            (root / "design.weave").write_text(BOX.replace("12,12", "14,12"))
            self.assertIsNotNone(wb.capture_attempt(dest, root, "design.weave", "x"))
            self.assertEqual(len(list(dest.iterdir())), 2)

    def test_server_passes_the_capture_folder(self):
        with tempfile.TemporaryDirectory() as d:
            s = wb.Session(run.PLOCEUS, d, Path(d) / "state", capture=Path(d) / "attempts")
            args = s.server()["args"]
            self.assertEqual(args[args.index("--capture") + 1], str((Path(d) / "attempts").resolve()))


if __name__ == "__main__":
    unittest.main()
