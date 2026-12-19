"""Offline workbench integration tests. Run after cargo build --release."""
import json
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
        self.s = wb.Session(run.PANDA, self.root, Path(d.name) / "state")
        self.b = wb.Bridge(self.s)
        self.s.start("A 20 mm cube")

    def tearDown(self):
        if self.b.child:
            self.b.child.stdin.close()
            self.b.child.wait(timeout=4)
            self.b.child.stdout.close()

    def cli(self, *args, success=True):
        r = subprocess.run([run.PANDA, *args], cwd=self.root, text=True, capture_output=True, timeout=15)
        self.assertEqual(r.returncode == 0, success, r.stdout + r.stderr)
        return r.stdout + r.stderr

    def test_exploration(self):
        self.s.path.write_text(BOX)
        self.assertIn("12 x 12 x 24", self.cli("inspect","design.panda","--set","high=24"))
        self.cli("verify","design.panda","--set","high=12",success=False)
        self.cli("verify","design.panda")
        rows = self.cli("sweep","design.panda","--param","high=10:30:10")
        self.assertIn("reject high=10",rows)
        self.assertIn("pass high=20",rows)
        self.assertIn("Best sampled volume: high=20", self.cli("optimize","design.panda","--vary","high","--require","checks"))
        for value in ("high=10:30:0","high=1:500:1","unknown=1:3:1","high=1:3:-1"):
            self.cli("sweep","design.panda","--param",value,success=False)
        self.assertEqual(BOX,self.s.path.read_text())
        self.s.path.write_text(BOX.split("check")[0])
        self.cli("optimize","design.panda","--vary","high","--require","checks",success=False)

    def test_review_and_stale_edits(self):
        self.assertFalse(self.s.check())
        self.s.path.write_text(BOX)
        self.assertTrue(any(x["type"]=="image" for x in self.b.build({})))
        self.assertFalse(self.s.check())
        self.assertFalse(any(x["type"]=="image" for x in self.b.build({})))
        self.assertTrue(any(x["type"]=="image" for x in self.b.build({"view":"top"})))
        self.s.path.write_text(BOX.replace(">= 20",">= 30"))
        self.assertTrue(any(x["type"]=="image" for x in self.s.check()))
        self.assertTrue(self.s.check())
        self.b.build({})
        self.assertTrue(self.s.check())
        self.s.path.write_text(BOX)
        self.assertTrue(self.s.check())
        self.assertFalse(self.s.check())

    def test_comparison(self):
        blocks = self.s.start("a sculpted decorative lamp")
        self.assertEqual(wb.message(blocks)[2]["source"]["media_type"],"image/png")
        self.s.path.write_text(BOX)
        self.b.build({})
        self.b.build({"concepts":[BOX,BOX]})
        self.assertTrue(self.s.check())
        self.b.build({"concepts":[BOX,BOX.replace("12,12","60,12")]})
        self.assertFalse(self.s.check())
        self.assertIn("built", self.b.build({"file":"design.panda","concepts":"null"})[0]["text"])
        quoted = json.dumps([BOX,BOX.replace("12,12","60,12")])
        self.assertIn("Compared distinct", self.b.build({"concepts":quoted})[0]["text"])
        self.assertEqual(wb.classify("a sculpted lamp",True),0)

    @unittest.skipUnless(wb.available(str(run.PANDA)), "requires Linux and Bubblewrap")
    def test_shell(self):
        (self.root / "secret.txt").write_text("private")
        reply = self.b.shell({"command":f"""set -e
test ! -e secret.txt
test ! -e {self.root}/secret.txt
test -z "$CLAUDE_CODE_OAUTH_TOKEN"
python3 -c 'print("hello")' | tr a-z A-Z > scratch
mkdir ideas
cat >design.panda <<'END'
{BOX}
END
cp design.panda ideas/one.panda
sed s/12,12/70,12/ design.panda >ideas/two.panda"""})
        self.assertIn("exit 0",reply[0]["text"])
        self.assertTrue(self.s.path.is_file())
        self.assertEqual(len([x for x in reply if x["type"]=="image"]),2)
        self.assertTrue(json.loads(self.s.receipt.read_text())["alternatives"])
        self.assertFalse(self.s.check())
        self.assertFalse((self.root/"scratch").exists())
        self.assertFalse((self.root/"ideas").exists())
        self.assertIn("HELLO",self.b.shell({"command":"cat scratch"})[0]["text"])
        with self.assertRaises(ValueError):
            self.b.shell({"command":"true","image":"../receipt.json"})

    def test_resumed_cost(self):
        events = [{"type": "result", "session_id": "a", "total_cost_usd": 0.15},
                  {"type": "result", "session_id": "a", "total_cost_usd": 0.18},
                  {"type": "result", "session_id": "b", "total_cost_usd": 0.05}]
        self.assertAlmostEqual(run.spent(events), 0.23)

    def test_path_escape(self):
        with self.assertRaises(ValueError):
            self.b.build({"file":"../other.panda"})


if __name__ == "__main__":
    unittest.main()
