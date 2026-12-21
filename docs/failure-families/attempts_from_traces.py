#!/usr/bin/env python3
"""Rebuild every design an agent built during an eval run from its trace (agent-eval/runs/*/*.jsonl)
into the captured-attempts layout (`<out>/<hash>/` with the .weave files and meta.tsv), so
`ploceus cluster <out>` classifies each with today's binary.

File states are followed through Read results (whole-file reads), Write and Edit calls; each
`ploceus build|render|probe <file>` snapshots the .weave files known under the design's folder.
"""
import json, glob, os, re, sys

runs, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)

def fnv(files):
    h = 0xcbf29ce484222325
    for name, data in sorted(files):
        for b in name.encode() + b"\0" + data + b"\0":
            h ^= b
            h = (h * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"

def from_read(text):
    lines = []
    for l in text.split("\n"):
        m = re.match(r"^\s*(\d+)[\t→](.*)$", l)
        if not m:
            if l.strip() == "" or l.startswith("<system-reminder>"):
                break
            return None
        lines.append(m.group(2))
    return "\n".join(lines) + ("\n" if lines else "")

n_builds = n_new = 0
src = {}
for trace in sorted(glob.glob(os.path.join(runs, "*", "*.jsonl"))):
    files, cwd, pending = {}, None, {}
    for line in open(trace, errors="replace"):
        try:
            d = json.loads(line)
        except Exception:
            continue
        if d.get("type") == "system" and d.get("subtype") == "init":
            cwd = d.get("cwd")
        msg = d.get("message") if isinstance(d.get("message"), dict) else {}
        content = msg.get("content") if isinstance(msg.get("content"), list) else []
        if d.get("type") == "assistant":
            for b in content:
                if b.get("type") != "tool_use":
                    continue
                n, i = b["name"], b.get("input", {})
                if n == "Write" and i.get("file_path", "").endswith(".weave"):
                    files[i["file_path"]] = i.get("content", "")
                elif n == "Edit" and i.get("file_path") in files:
                    t = files[i["file_path"]]
                    if i.get("replace_all"):
                        t = t.replace(i.get("old_string", ""), i.get("new_string", ""))
                    else:
                        t = t.replace(i.get("old_string", ""), i.get("new_string", ""), 1)
                    files[i["file_path"]] = t
                elif n == "Read" and i.get("file_path", "").endswith(".weave") and not i.get("offset") and not i.get("limit"):
                    pending[b["id"]] = i["file_path"]
                elif n == "Bash" and cwd:
                    cmd = i.get("command", "")
                    here = cwd
                    for m in re.finditer(r"(?:^|&&|;)\s*cd\s+(\S+)", cmd):
                        here = os.path.normpath(os.path.join(here, m.group(1)))
                    for m in re.finditer(r"ploceus\s+(?:build|render|probe)\s+(?:[^|;&]*?\s)?(\S+\.weave)", cmd):
                        main = os.path.normpath(os.path.join(here, m.group(1)))
                        if main not in files:
                            continue
                        n_builds += 1
                        top = os.path.dirname(main)
                        snap = [(os.path.relpath(p, top), t.encode()) for p, t in files.items() if p.startswith(top + "/")]
                        h = fnv(snap)
                        at = os.path.join(out, h)
                        if os.path.exists(os.path.join(at, "meta.tsv")):
                            continue
                        n_new += 1
                        for rel, data in snap:
                            p = os.path.join(at, rel)
                            os.makedirs(os.path.dirname(p), exist_ok=True)
                            open(p, "wb").write(data)
                        rel_trace = os.path.relpath(trace, runs)
                        src[h] = rel_trace
                        open(os.path.join(at, "meta.tsv"), "w").write(f"main\t{os.path.basename(main)}\nsource\ttrace:{rel_trace}\nwhen\ttrace\n")
        elif d.get("type") == "user":
            for b in content:
                if b.get("type") == "tool_result" and b.get("tool_use_id") in pending:
                    p = pending.pop(b["tool_use_id"])
                    c = b.get("content")
                    if isinstance(c, list):
                        c = "".join(x.get("text", "") for x in c if isinstance(x, dict))
                    if isinstance(c, str):
                        t = from_read(c)
                        if t is not None and p not in files:
                            files[p] = t
print(f"{n_builds} builds in traces, {n_new} distinct designs written to {out}")
