#!/usr/bin/env python3
"""Copy the final designs agents wrote in agent-eval/runs/*/ into corpus/runs/, deduplicated,
and add a manifest line for each new one (expect `new`; `ploceus corpus --update` then records
what each builds to and its time budget).

A run folder holds `<task>.weave` (the design as the agent left it) and, for a multi-file
design, `<task>.files/` (its other files: params.weave, parts/, lib/). A multi-file design is
copied as a folder, `corpus/runs/<run>/<task>/design.weave` beside its other files.

    python3 corpus/tools/import_runs.py            # from the repository root
"""
import hashlib, json, os, shutil, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
RUNS = os.path.join(ROOT, "agent-eval", "runs")
OUT = os.path.join(ROOT, "corpus", "runs")
MANIFEST = os.path.join(ROOT, "corpus", "manifest.tsv")


def tree_hash(paths):
    h = hashlib.sha1()
    for rel, full in sorted(paths):
        h.update(rel.encode())
        h.update(open(full, "rb").read())
    return h.hexdigest()


def files_under(d):
    out = []
    for dp, _, fs in os.walk(d):
        for f in fs:
            if f.endswith(".weave"):
                full = os.path.join(dp, f)
                out.append((os.path.relpath(full, d), full))
    return out


def models(run):
    try:
        rows = json.load(open(os.path.join(RUNS, run, "results.json")))
        return {r.get("task"): r.get("model", "") for r in rows if isinstance(r, dict)}
    except Exception:
        return {}


def main():
    existing = set()
    lines = []
    if os.path.exists(MANIFEST):
        lines = open(MANIFEST).read().splitlines()
        existing = {l.split("\t")[1] for l in lines if l and not l.startswith("#")}
    seen = {}
    new = []
    for run in sorted(os.listdir(RUNS)):
        rd = os.path.join(RUNS, run)
        if not os.path.isdir(rd):
            continue
        model = models(run)
        for f in sorted(os.listdir(rd)):
            if not f.endswith(".weave"):
                continue
            task = f[:-6]
            src = os.path.join(rd, f)
            extra = os.path.join(rd, task + ".files")
            if os.path.isdir(extra):
                files = [(r, p) for r, p in files_under(extra) if r != "design.weave"] + [("design.weave", src)]
                key = tree_hash(files)
                dest_dir = os.path.join(OUT, run, task)
                dest = os.path.join(dest_dir, "design.weave")
            else:
                files = [("design.weave", src)]
                key = tree_hash(files)
                dest_dir = os.path.join(OUT, run)
                dest = os.path.join(dest_dir, f)
            if key in seen:
                continue
            seen[key] = dest
            rel = os.path.relpath(dest, ROOT)
            if rel in existing:
                continue
            os.makedirs(dest_dir, exist_ok=True)
            for r, p in files:
                target = os.path.join(dest_dir, r) if os.path.isdir(extra) else dest
                os.makedirs(os.path.dirname(target), exist_ok=True)
                shutil.copy(p, target)
            name = os.path.relpath(dest, os.path.join(ROOT, "corpus"))[:-6]
            if name.endswith("/design"):
                name = name[:-7]
            who = model.get(task.split(".")[0]) or model.get(task) or ""
            source = f"agent-eval/runs/{run}/{f}" + (f" ({who})" if who else "")
            new.append(f"{name}\t{rel}\t{source}\t-\tnew\t0\t")
    if not lines:
        lines = ["# name\tpath\tsource\tparams\texpect\tbudget_ms\tnote"]
    open(MANIFEST, "w").write("\n".join(lines + new) + "\n")
    print(f"{len(new)} designs added ({len(seen)} unique in the runs)", file=sys.stderr)


if __name__ == "__main__":
    main()
