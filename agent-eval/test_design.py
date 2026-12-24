"""Offline tests for the design tools and the preference gallery. Build the release CLI first."""
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

import preference
import run


class DesignTests(unittest.TestCase):
    def test_passes_are_separate(self):
        rule = {"what": "verified", "required": {"plugs_in": 2}}
        measured = {"errors": 0, "warnings": 0, "parts": [{}],
                    "checks": [{"text": "looks(...)", "pass": None}]}
        for device in ("phone", "case"):
            self.assertTrue(run.check(rule, [measured], None))
            measured["checks"].append({"text": f"plugs_in({device}.port)", "pass": True})
        self.assertIsNone(run.check(rule, [measured], None))
        measured["warnings"] = 1
        self.assertTrue(run.check(rule, [measured], None))

    def test_board(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            script = "part base material PLA {\n a = box(30,20,h: 10)\n}\n"
            runs = [folder / "one", folder / "two"]
            for d in runs:
                d.mkdir()
                (d / "form-grip.weave").write_text(script)
                row = dict(task="form-grip", cost=0, secs=1, build_errors=[], grade={"measure": [None]},
                           **{"pass": True, "in": 1, "out": 0, "cache_read": 0, "cache_write": 0})
                (d / "results.json").write_text(json.dumps([row]))
            dest = folder / "gallery"
            preference.gallery(*runs, dest, run.ROOT / "tasks_design.json", 12)
            key = json.loads((dest / "key.json").read_text())
            self.assertIn("data:image/png;base64,", (dest / "vote.html").read_text())
            self.assertEqual(preference.score(key, {"form-grip": "2"})["ties"], 1)
            winner = key["key"]["form-grip"][0]
            self.assertEqual(preference.score(key, {"form-grip": "0"})["wins"][winner], 1)

    def test_catalog_parameter_limits(self):
        import re
        with tempfile.TemporaryDirectory() as tmp:
            for example in (run.REPO / "examples/designs").glob("*.weave"):
                src = example.read_text()
                for value in re.search(r"in (\d+)\.\.(\d+)", src).groups():
                    with self.subTest(example=example.name, value=value):
                        path = Path(tmp) / "design.weave"
                        path.write_text(re.sub(r"(param \w+ = )\d+", lambda m: m[1] + value, src, count=1))
                        self.assertIsNone(run.check({"what": "verified"}, [run.measure(path.parent)], path.parent))

    def test_mcp_studies_and_styles(self):
        with tempfile.TemporaryDirectory() as tmp:
            script = "part base material PLA {\n a = box(30,20,h: 10)\n}\n"
            (Path(tmp) / "design.weave").write_text(script)
            cases = [{"concepts": [script, script]}, {"inspire": "charging dock"}, {"style": "silhouette"},
                     {"style": "studio"}, {"view": "front"}]
            requests = [json.dumps(dict(jsonrpc="2.0", id=i, method="tools/call",
                                        params=dict(name="build", arguments=case))) for i, case in enumerate(cases)]
            proc = subprocess.run([run.PLOCEUS, "mcp"], cwd=tmp, text=True, input="\n".join(requests)+"\n",
                                  check=True, capture_output=True)
            outputs = [json.loads(line)["result"]["content"] for line in proc.stdout.splitlines()]
            self.assertEqual(len(outputs), len(cases))
            for result in outputs:
                self.assertEqual(result[-1]["type"], "image")
            self.assertIn("part island", outputs[1][0]["text"])
            self.assertIn("Form (advisory)", outputs[3][1]["text"])
            self.assertEqual(len(outputs[4]), 2)
            self.assertEqual(list(Path(tmp).iterdir()), [Path(tmp) / "design.weave"])


if __name__ == "__main__":
    unittest.main()
