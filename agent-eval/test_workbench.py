"""Offline Freehand harness integration tests. Run after cargo build --release."""
import base64
import struct
import subprocess
import tempfile
import unittest
from pathlib import Path
import run
import workbench as wb

BOX = """param high = 20 in 10..30
part base {
    x = box(12,12,h: high)
}
check height(base) >= 20
"""


class WorkbenchTests(unittest.TestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.root = Path(d.name) / "project"
        self.root.mkdir()
        self.docs = Path(__file__).resolve().parent / "kit" / "skills"
        self.s = wb.Session(run.PANDA, self.root, Path(d.name) / "state", docs=self.docs)
        self.b = wb.Bridge(self.s)
        self.s.start("A 20 mm cube")

    def cli(self, *args, success=True):
        r = subprocess.run([run.PANDA, *args], cwd=self.root, text=True, capture_output=True, timeout=15)
        self.assertEqual(r.returncode == 0, success, r.stdout + r.stderr)
        return r.stdout + r.stderr

    def test_exploration(self):
        self.s.path.write_text(BOX)
        self.assertIn("12 x 12 x 24", self.cli("inspect", "design.panda", "--set", "high=24"))
        self.cli("verify", "design.panda", "--set", "high=12", success=False)
        self.cli("verify", "design.panda")
        rows = self.cli("sweep", "design.panda", "--param", "high=10:30:10")
        self.assertIn("reject high=10", rows)
        self.assertIn("pass high=20", rows)
        self.assertIn("Best sampled volume: high=20", self.cli("optimize", "design.panda", "--vary", "high", "--require", "checks"))
        for value in ("high=10:30:0", "high=1:500:1", "unknown=1:3:1", "high=1:3:-1"):
            self.cli("sweep", "design.panda", "--param", value, success=False)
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
        self.assertEqual(init["result"]["serverInfo"]["name"], "panda")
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

    @unittest.skipUnless(wb.available(str(run.PANDA)), "requires Linux and Bubblewrap")
    def test_freehand_shell_sandbox_docs_and_gate(self):
        (self.root / "secret.txt").write_text("private")
        r1 = self.b.shell({
            "command": f"""set -e
test ! -e secret.txt
test ! -e {self.root}/secret.txt
test -z "$CLAUDE_CODE_OAUTH_TOKEN"
test -f /docs/panda-assembly/SKILL.md
python3 -c 'print("hello")' | tr a-z A-Z > scratch
cat >design.panda <<'END'
{BOX}
END
panda render design.panda a.png --view iso --max-dim 672x476 --then b.png --view front,right""",
            "image": ["a.png", "b.png", "missing.png", "../secret.txt"],
        })
        txt = "\n".join(x["text"] for x in r1 if x["type"] == "text")
        imgs = [x for x in r1 if x["type"] == "image"]
        self.assertIn("Shell exit 0", txt)
        self.assertIn("Saved design.panda", txt)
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
        self.assertIn("HELLO", self.b.shell({"command": "cat scratch"})[0]["text"])
        self.assertEqual(self.s.check(), [])
        # Identical second build collapses unchanged part feature lists.
        r2 = self.b.shell({"command": "panda build design.panda"})
        txt2 = "\n".join(x["text"] for x in r2 if x["type"] == "text")
        self.assertIn("[unchanged]", txt2)
        # Verify native 3D zoom (--at/--zoom) and opt-in full_res: true bypasses downscaling.
        r3 = self.b.shell({
            "command": "panda render design.panda zoom.png --view right --section x=0 --at 0,0,18 --zoom 4",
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


if __name__ == "__main__":
    unittest.main()
