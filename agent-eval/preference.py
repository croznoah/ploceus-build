"""Build a blind pairwise gallery and score exported votes. Standard library only."""
import argparse
import base64
import html
import json
import random
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
PLOCEUS = ROOT.parent / "target/release/ploceus"


def rows(folder):
    return {r["task"]: r for r in json.loads((folder / "results.json").read_text())}


def stats(run):
    return [{
        "task": name, "passed": r["pass"], "engineering_pass": r["grade"].get("engineering_pass"),
        "seconds": r["secs"],
        "cost": round(r["cost"] or 0, 4),
        "generator_tokens": sum(r[k] for k in ("in", "out", "cache_read", "cache_write")),
        "builds_with_errors": sum(bool(n) for n in r["build_errors"]),
        "volume_cm3": round(sum(p["volume"] for p in ((r["grade"]["measure"][-1] or {}).get("parts", []))) / 1000, 2),
        "views": r.get("design_views", {}),
    } for name, r in run.items()]


def gallery(left, right, dest, tasks, seed):
    runs = [rows(left), rows(right)]
    briefs = {t["id"]: " ".join(t.get("steps") or [t["prompt"]]) for t in json.loads(tasks.read_text())}
    common = sorted(runs[0].keys() & runs[1].keys())
    rng = random.Random(seed)
    rng.shuffle(common)
    dest.mkdir(exist_ok=True, parents=True)
    key, cards, skipped = {}, [], []
    for name in common:
        task = name.split(".")[0]
        if task not in briefs:
            raise ValueError(f"missing brief for {task}")
        order = [left, right]
        rng.shuffle(order)
        # Missing or invalid candidates count in engineering results, never as preference wins.
        with tempfile.TemporaryDirectory() as tmp:
            files = []
            for i, folder in enumerate(order):
                path = folder / f"{name}.weave"
                if (folder / f"{name}.files").exists():
                    parent = Path(tmp) / str(i)
                    shutil.copytree(folder / f"{name}.files", parent)
                    path = Path(shutil.copy(path, parent / "design.weave"))
                files.append(path)
            img = Path(tmp) / "pair.png"
            proc = subprocess.run([PLOCEUS, "compare", img, *files], capture_output=True)
            if proc.returncode:
                skipped.append(name)
                continue
            data = base64.b64encode(img.read_bytes()).decode()
        key[name] = [f.name for f in order]
        cards.append(f'<section><h2>{html.escape(briefs[task])}</h2><img alt="A and B" src="data:image/png;base64,{data}">'
                     + "".join(f'<label><input required type="radio" name="{html.escape(name)}" value="{i}">{v}</label>'
                               for i, v in enumerate(["A", "B", "Tie"])) + "</section>")
    report = {"key": key, "skipped": skipped, "runs": {left.name: stats(runs[0]), right.name: stats(runs[1])}}
    (dest / "key.json").write_text(json.dumps(report, indent=2))
    if not cards:
        raise ValueError("no comparable models")
    (dest / "vote.html").write_text("""<!doctype html><meta charset="utf-8"><title>Ploceus · Design review</title>
<style>body{margin:4% auto;max-width:850px;font:18px system-ui;color:#193343;background:#f8f8f6}
section{margin:3em 0;padding:3%;background:white;border-radius:16px}h2{font-size:1.15em}
img{width:100%;display:block;margin-bottom:16px}label,button{display:inline-block;padding:14px 6%;cursor:pointer}
label:has(:checked),button{background:#174953;color:white;border:0;border-radius:7px}button{font:inherit}</style>
<h1>Which would you choose?</h1><p>Compare the silhouettes, proportions and finish. Each view fits independently.
Functional checks are scored separately. Choose a tie if neither stands out.</p><form>""" + "".join(cards) + """
<button>Download votes</button></form><script>
document.querySelector('form').onsubmit=e=>{
 e.preventDefault();
 const a=document.createElement('a');
 a.href=URL.createObjectURL(new Blob([JSON.stringify(Object.fromEntries(new FormData(e.target)))],{type:'application/json'}));
 a.download='votes.json';a.click();
};
</script>""")


def score(key, votes):
    if set(votes) != set(key["key"]):
        raise ValueError("votes must cover exactly the pairs in this gallery")
    wins = dict.fromkeys(key["runs"], 0)
    ties = 0
    for task, vote in votes.items():
        if vote == "2":
            ties += 1
        elif vote in ("0", "1"):
            wins[key["key"][task][int(vote)]] += 1
        else:
            raise ValueError("invalid vote")
    summary = {}
    for label, rows in key["runs"].items():
        graded = [r["engineering_pass"] for r in rows if r.get("engineering_pass") is not None]
        summary[label] = {"attempts": len(rows), "passed": sum(r["passed"] for r in rows),
                          "engineering_pass_rate": sum(graded) / len(graded) if graded else None,
                          "means": {k: round(sum(r[k] for r in rows) / len(rows), 3) for k in
                                    ("seconds", "cost", "generator_tokens", "builds_with_errors", "volume_cm3")}}
    return {"wins": wins, "ties": ties, "win_rate": {k: n / len(votes) for k, n in wins.items()}, "runs": summary}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--runs", nargs=2, type=Path)
    parser.add_argument("--tasks", type=Path, default=ROOT / "tasks_design.json")
    parser.add_argument("--seed", type=int)
    parser.add_argument("--votes", type=Path)
    args = parser.parse_args()
    if args.votes:
        print(json.dumps(score(json.loads((args.output / "key.json").read_text()), json.loads(args.votes.read_text())), indent=2))
    elif args.runs and args.runs[0].name != args.runs[1].name:
        gallery(*args.runs, args.output, args.tasks, args.seed)
    else:
        parser.error("give --runs with two distinct run names, or --votes")
