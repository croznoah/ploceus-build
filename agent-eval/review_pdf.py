#!/usr/bin/env python3
"""Make a PDF for a person to review eval rounds: every prompt, and the model it produced.

    python3 review_pdf.py u5-round1 u6-round2 ... [-o review.pdf]

For each task in each run (agent-eval/runs/<label>/) it shows the prompts in order and, after
each step, renders of the design as it stood then (runs saved by run.py keep <task>.steps/N/).
Older runs without step snapshots show the final design after the last prompt. It also shows the
verdict, the judge's problems, cost and turns, and the agent's closing reply.

Renders use `ploceus render` (studio style); a design that does not build is shown with its errors.
The PDF is printed by headless Chrome from an HTML page written next to it.
"""
import argparse
import html
import json
import re
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent
PLOCEUS = ROOT.parent / "target" / "release" / "ploceus"
VIEWS = [("iso", []), ("iso-back", ["--view", "iso-back"])]


def chrome() -> str:
    for name in ("google-chrome", "chromium", "chromium-browser", "google-chrome-stable"):
        if shutil.which(name):
            return shutil.which(name)
    sys.exit("needs Chrome or Chromium to print the PDF")


def render(design: Path, out: Path, extra: list[str]) -> str | None:
    """Render one view; returns None, or the reason it could not be rendered."""
    if out.exists():
        return None
    try:
        r = subprocess.run([str(PLOCEUS), "render", str(design), str(out), "--style", "studio", *extra],
                           capture_output=True, text=True, timeout=180, cwd=design.parent)
    except subprocess.TimeoutExpired:
        return "render timed out"
    if r.returncode != 0 or not out.exists():
        tail = (r.stdout + r.stderr).strip().splitlines()
        errs = [l for l in tail if l.lstrip().startswith(("E", "error", "FAIL"))] or tail
        return "\n".join(errs[-8:]) or "render failed"
    return None


def parts_of(design: Path) -> int:
    """How many parts the design builds, reference parts included (more than one: show them apart)."""
    try:
        r = subprocess.run([str(PLOCEUS), "build", str(design)], capture_output=True, text=True, timeout=180,
                           cwd=design.parent)
    except subprocess.TimeoutExpired:
        return 1
    m = re.search(r"built in .*?, (\d+) parts?", r.stdout + r.stderr)
    return int(m.group(1)) if m else 1


def stages(run: Path, tag: str, n_steps: int) -> list[tuple[int, Path | None]]:
    """(step number, design file) for each step that has a design to show."""
    snaps = run / f"{tag}.steps"
    out = []
    if snaps.is_dir():
        for i in range(1, n_steps + 1):
            f = snaps / str(i) / "design.weave"
            out.append((i, f if f.exists() else None))
        return out
    final = run / f"{tag}.weave"
    files = run / f"{tag}.files"
    if final.exists() and files.is_dir():
        # A multi-file design: put the main file beside its imports so they resolve.
        merged = run / ".review" / tag / "final"
        if not merged.exists():
            shutil.copytree(files, merged, dirs_exist_ok=True)
            shutil.copy(final, merged / "design.weave")
        final = merged / "design.weave"
    return [(n_steps, final if final.exists() else None)]


def esc(s) -> str:
    return html.escape(str(s or ""))


def para(s: str) -> str:
    """The agent's markdown as HTML (pandoc when installed, else plain paragraphs)."""
    s = str(s or "")
    if shutil.which("pandoc"):
        r = subprocess.run(["pandoc", "-f", "gfm", "-t", "html", "--no-highlight"], input=s,
                           capture_output=True, text=True)
        if r.returncode == 0:
            return r.stdout
    return "".join(f"<p>{esc(p)}</p>" for p in s.split("\n\n") if p.strip())


def task_list(run: Path) -> dict:
    f = run / "tasks.json"
    if f.exists():
        return {t["id"]: t for t in json.loads(f.read_text())}
    # Older runs: find the tasks by id in the task files beside run.py.
    found = {}
    for tf in ROOT.glob("tasks*.json"):
        try:
            for t in json.loads(tf.read_text()):
                found.setdefault(t["id"], t)
        except Exception:
            pass
    return found


def build(labels: list[str], out_pdf: Path, jobs: int):
    img_dir = out_pdf.with_suffix("")
    img_dir = img_dir.parent / (img_dir.name + "_files")
    img_dir.mkdir(parents=True, exist_ok=True)
    work = []   # (key, design, png, extra)
    sections = []
    for label in labels:
        run = ROOT / "runs" / label
        rows = json.loads((run / "results.json").read_text())
        tasks = task_list(run)
        for row in rows:
            tag = row["task"]
            base = tag.rsplit(".", 1)[0] if tag not in tasks else tag
            task = tasks.get(base, {})
            steps = task.get("steps") or ([task["prompt"]] if task.get("prompt") else ["(prompt not found)"])
            st = []
            for i, design in stages(run, tag, len(steps)):
                shots = []
                if design is not None:
                    views = list(VIEWS)
                    if parts_of(design) > 1:
                        views.append(("apart", ["--apart"]))
                    for vname, extra in views:
                        png = img_dir / f"{label}__{tag}__s{i}__{vname}.png"
                        work.append((png, design, extra))
                        shots.append((vname, png))
                st.append((i, design, shots))
            sections.append((label, tag, task, steps, row, st))

    errors = {}
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        for (png, design, extra), err in zip(work, pool.map(lambda w: render(w[1], w[0], w[2]), work)):
            if err:
                errors[png] = err

    toc, body = [], []
    for n, (label, tag, task, steps, row, st) in enumerate(sections, 1):
        g = row.get("grade", {})
        verdict = "PASS" if row.get("pass") else "FAIL"
        anchor = f"t{n}"
        toc.append(f'<tr><td><a href="#{anchor}">{esc(tag)}</a></td><td>{esc(label)}</td>'
                   f'<td class="{verdict.lower()}">{verdict}</td><td>{esc(task.get("kind", ""))}</td></tr>')
        shown = {i: shots for i, _, shots in st}
        designs = {i: d for i, d, _ in st}
        parts = [f'<section class="task" id="{anchor}"><h2>{esc(tag)} <span class="{verdict.lower()}">{verdict}</span></h2>',
                 f'<div class="meta">round {esc(label)} · {esc(task.get("kind", ""))} · model {esc(row.get("model"))} · '
                 f'{row.get("turns")} turns · ${(row.get("cost") or 0):.2f} · {row.get("secs")} s · '
                 f'{row.get("builds")} builds, {row.get("renders")} renders</div>']
        for i, prompt in enumerate(steps, 1):
            parts.append(f'<div class="step"><h3>Prompt {i} of {len(steps)}</h3><blockquote>{esc(prompt)}</blockquote>')
            if i in shown:
                if designs.get(i) is None:
                    parts.append('<div class="err">No design file after this step.</div>')
                imgs = []
                for vname, png in shown[i]:
                    if png in errors:
                        imgs.append(f'<figure><pre class="err">{esc(errors[png])}</pre><figcaption>{vname}: not rendered</figcaption></figure>')
                    else:
                        imgs.append(f'<figure><img src="{img_dir.name}/{png.name}"><figcaption>{vname}</figcaption></figure>')
                parts.append(f'<div class="shots">{"".join(imgs)}</div>')
            elif i < len(steps):
                parts.append('<div class="note">(this run kept only the final design; see the last prompt)</div>')
            parts.append("</div>")
        j = g.get("judge") or {}
        notes = g.get("notes") or []
        parts.append('<div class="grade"><h3>Grading</h3>')
        if j:
            parts.append(f'<p><b>Judge:</b> {esc(j.get("verdict"))}</p>')
            if j.get("problems"):
                parts.append("<ul>" + "".join(f"<li>{esc(p)}</li>" for p in j["problems"]) + "</ul>")
        if notes:
            parts.append("<p><b>Notes:</b></p><ul>" + "".join(f"<li>{esc(x)}</li>" for x in notes) + "</ul>")
        if g.get("interview"):
            parts.append(f'<details open><summary><b>Agent interview</b></summary>{para(g["interview"])}</details>')
        parts.append("</div>")
        parts.append(f'<div class="reply"><h3>Agent\'s final reply</h3>{para(row.get("reply"))}</div></section>')
        body.append("".join(parts))

    passed = sum(1 for s in sections if s[4].get("pass"))
    page = f"""<!DOCTYPE html><html><head><meta charset="utf-8"><title>Ploceus eval review</title>
<style>
@page {{ size: A4; margin: 14mm; }}
body {{ font: 10.5pt/1.45 -apple-system, "Segoe UI", Helvetica, Arial, sans-serif; color: #1d1d1f; }}
h1 {{ font-size: 20pt; margin: 0 0 4pt; }}
h2 {{ font-size: 14pt; margin: 0 0 2pt; }}
h3 {{ font-size: 10.5pt; margin: 10pt 0 4pt; color: #444; text-transform: uppercase; letter-spacing: .04em; }}
.task {{ break-before: page; }}
.meta {{ color: #666; font-size: 9pt; margin-bottom: 6pt; }}
blockquote {{ margin: 0; padding: 6pt 10pt; background: #f4f4f6; border-left: 3px solid #888; }}
.shots {{ display: flex; flex-wrap: wrap; gap: 6pt; margin-top: 6pt; }}
figure {{ margin: 0; flex: 1 1 30%; break-inside: avoid; }}
figure img {{ width: 100%; border: 1px solid #ddd; border-radius: 3pt; }}
figcaption {{ font-size: 8pt; color: #777; text-align: center; }}
.step {{ break-inside: avoid; }}
pre.err, .err {{ color: #a00; font-size: 8pt; white-space: pre-wrap; background: #fff4f4; padding: 4pt; }}
.note {{ color: #888; font-size: 8.5pt; font-style: italic; }}
.pass {{ color: #0a7a2f; }} .fail {{ color: #b3261e; }}
h2 span {{ font-size: 10pt; vertical-align: middle; }}
.reply, .grade {{ font-size: 9.5pt; }}
table {{ border-collapse: collapse; width: 100%; font-size: 9.5pt; }}
td, th {{ border-bottom: 1px solid #eee; padding: 3pt 6pt; text-align: left; }}
a {{ color: inherit; }}
</style></head><body>
<h1>Ploceus agent eval review</h1>
<p>{len(sections)} tasks across {len(labels)} round(s): {esc(", ".join(labels))}. {passed} passed, {len(sections) - passed} failed.
Each task shows every prompt in order, with renders of the design as it stood after that prompt.</p>
<table><tr><th>Task</th><th>Round</th><th>Result</th><th>Kind</th></tr>{"".join(toc)}</table>
{"".join(body)}
</body></html>"""
    html_file = out_pdf.with_suffix(".html")
    html_file.write_text(page)
    subprocess.run([chrome(), "--headless=new", "--disable-gpu", "--no-pdf-header-footer",
                    f"--print-to-pdf={out_pdf}", html_file.as_uri()],
                   check=True, capture_output=True, timeout=600)
    print(f"{out_pdf}  ({len(sections)} tasks, {len(work)} renders, {len(errors)} not rendered)")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("labels", nargs="+", help="run labels under agent-eval/runs/")
    ap.add_argument("-o", "--out", default=str(ROOT / "review" / "review.pdf"))
    ap.add_argument("--jobs", type=int, default=4)
    args = ap.parse_args()
    if not PLOCEUS.exists():
        sys.exit("build ploceus first: cargo build --release")
    out = Path(args.out).resolve()
    out.parent.mkdir(parents=True, exist_ok=True)
    build(args.labels, out, args.jobs)


if __name__ == "__main__":
    main()
