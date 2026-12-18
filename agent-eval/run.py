#!/usr/bin/env python3
"""Run Panda design tasks against a real Claude model and grade the results.

Each task runs in a fresh workspace holding only the Panda kit (system prompt + skills), an
optional starting file, and the `panda` binary. The agent is Claude Code in headless mode
(`claude -p`), the same engine the Claude Agent SDK drives, signed in with the subscription
token from `claude setup-token`. It is fully isolated from your own Claude Code setup: its
own HOME and config dir, no MCP servers, no user settings, and Bash limited to `panda`.

    python3 agent-eval/run.py --tasks plate                 # pilot one task
    python3 agent-eval/run.py --label v1                     # all tasks
    python3 agent-eval/run.py --label v1 --repeat 2 --tasks bracket,edit

Token: put the output of `claude setup-token` in ~/.config/panda-eval/oauth-token (chmod 600),
or export CLAUDE_CODE_OAUTH_TOKEN. The script never prints it.
"""

import argparse
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parent
PANDA = REPO / "target" / "release" / "panda"
WORK = Path(os.environ.get("PANDA_EVAL_WORK", "/tmp/panda-eval"))


def claude_bin() -> str:
    if os.environ.get("CLAUDE_BIN"):
        return os.environ["CLAUDE_BIN"]
    found = shutil.which("claude")
    if found:
        return found
    cands = glob.glob(os.path.expanduser("~/.config/Claude/claude-code/*/*/claude"))
    if not cands:
        sys.exit("no claude binary: set CLAUDE_BIN")
    return max(cands, key=os.path.getmtime)


def token() -> str:
    t = os.environ.get("CLAUDE_CODE_OAUTH_TOKEN")
    p = Path(os.path.expanduser("~/.config/panda-eval/oauth-token"))
    if not t and p.exists():
        t = p.read_text().strip()
    if not t:
        sys.exit("no token: run `claude setup-token` and save it to ~/.config/panda-eval/oauth-token")
    return t


def workspace(task: dict, run_dir: Path) -> Path:
    ws = run_dir / task["id"]
    if ws.exists():
        shutil.rmtree(ws)
    (ws / ".claude").mkdir(parents=True)
    shutil.copytree(ROOT / "kit" / "skills", ws / ".claude" / "skills")
    (ws / "bin").mkdir()
    (ws / "bin" / "panda").symlink_to(PANDA)
    if task.get("start"):
        shutil.copy(ROOT / task["start"], ws / "design.panda")
    return ws


def run_agent(task: dict, ws: Path, args) -> tuple[list[dict], float]:
    home = ROOT / ".home"  # the agent's own HOME and config: nothing of yours leaks in
    home.mkdir(exist_ok=True)
    env = {
        "PATH": f"{ws / 'bin'}:/usr/local/bin:/usr/bin:/bin",
        "HOME": str(home),
        "CLAUDE_CONFIG_DIR": str(home / ".claude"),
        "CLAUDE_CODE_OAUTH_TOKEN": token(),
        "LANG": "C.UTF-8",
        "DISABLE_AUTOUPDATER": "1",
        "DISABLE_TELEMETRY": "1",
        "DISABLE_ERROR_REPORTING": "1",
        "CLAUDE_CODE_DISABLE_BUNDLED_SKILLS": "1",
    }
    cmd = [
        claude_bin(), "-p", task["prompt"],
        "--model", args.model,
        "--effort", args.effort,
        "--output-format", "stream-json", "--verbose",
        "--system-prompt-file", str(ROOT / "kit" / "system.md"),
        "--tools", "Read,Write,Edit,Glob,Bash,Skill",
        "--allowedTools", "Read", "Write", "Edit", "Glob", "Skill", "Bash(panda:*)",
        "--permission-mode", "dontAsk",
        "--setting-sources", "project",
        "--strict-mcp-config",
        "--no-session-persistence",
        "--max-budget-usd", str(args.budget),
    ]
    t0 = time.time()
    p = subprocess.run(cmd, cwd=ws, env=env, capture_output=True, text=True, timeout=args.timeout)
    secs = time.time() - t0
    events = []
    for line in p.stdout.splitlines():
        try:
            events.append(json.loads(line))
        except json.JSONDecodeError:
            pass
    if p.returncode != 0 and not any(e.get("type") == "result" for e in events):
        events.append({"type": "harness_error", "code": p.returncode, "stderr": p.stderr[-2000:]})
    return events, secs


def summarize(events: list[dict]) -> dict:
    s = {"tools": {}, "skills": [], "builds": 0, "build_errors": [], "renders": 0, "denied": [], "model": None,
         "turns": None, "cost": None, "api_ms": None, "in": 0, "out": 0, "cache_read": 0, "cache_write": 0, "reply": ""}
    pending = {}
    for e in events:
        t = e.get("type")
        if t == "system" and e.get("subtype") == "init":
            s["model"] = e.get("model")
            s["skills_available"] = e.get("skills")
        elif t == "assistant":
            for c in e["message"].get("content", []):
                if c.get("type") == "tool_use":
                    s["tools"][c["name"]] = s["tools"].get(c["name"], 0) + 1
                    pending[c["id"]] = c
                    if c["name"] == "Skill":
                        s["skills"].append(c["input"].get("skill") or c["input"].get("name"))
        elif t == "user":
            content = e.get("message", {}).get("content", [])
            for c in content if isinstance(content, list) else []:
                if c.get("type") != "tool_result":
                    continue
                use = pending.get(c.get("tool_use_id"), {})
                cmd = use.get("input", {}).get("command", "") if use.get("name") == "Bash" else ""
                text = c.get("content")
                if isinstance(text, list):
                    text = " ".join(x.get("text", "") for x in text if isinstance(x, dict))
                text = text or ""
                if "panda build" in cmd or "panda check" in cmd:
                    s["builds"] += 1
                    m = re.search(r"(\d+) errors?, (\d+) warnings?", text)
                    s["build_errors"].append(int(m.group(1)) if m else None)
                if "panda render" in cmd:
                    s["renders"] += 1
        elif t == "result":
            s["turns"] = e.get("num_turns")
            s["cost"] = e.get("total_cost_usd")
            s["api_ms"] = e.get("duration_api_ms")
            u = e.get("usage") or {}
            s["in"] = u.get("input_tokens", 0)
            s["out"] = u.get("output_tokens", 0)
            s["cache_read"] = u.get("cache_read_input_tokens", 0)
            s["cache_write"] = u.get("cache_creation_input_tokens", 0)
            s["denied"] = [d.get("tool_name") + ":" + json.dumps(d.get("tool_input", {}))[:120] for d in e.get("permission_denials") or []]
            s["reply"] = e.get("result") or ""
            s["subtype"] = e.get("subtype")
        elif t == "harness_error":
            s["harness_error"] = e
    return s


def grade(task: dict, ws: Path, summary: dict) -> dict:
    g = {"file": False, "errors": None, "warnings": None, "parts_ok": False, "notes": []}
    f = ws / "design.panda"
    if not f.exists():
        g["notes"].append("no design.panda")
        return g
    g["file"] = True
    out = subprocess.run([str(PANDA), "build", str(f), "--json"], capture_output=True, text=True)
    try:
        d = json.loads(out.stdout)
    except json.JSONDecodeError:
        g["notes"].append("build output not JSON")
        return g
    g["errors"], g["warnings"] = d["errors"], d["warnings"]
    g["diags"] = [x["code"] for x in d["diags"]]
    got = [(sorted(p.get("size", [0, 0, 0])), p.get("volume") or 0.0, p.get("solids")) for p in d["parts"]]
    g["got"] = [{"size": s_, "volume": round(v, 2), "solids": n} for s_, v, n in got]
    want = task["parts"]
    ok = len(got) == len(want)
    remaining = list(got)
    for w in want:
        ws_ = sorted(w["size"])
        hit = None
        for cand in remaining:
            size_ok = all(abs(a - b) <= 0.05 for a, b in zip(cand[0], ws_))
            vol_ok = abs(cand[1] - w["volume"]) <= 0.005 * w["volume"]
            if size_ok and vol_ok and cand[2] == 1:
                hit = cand
                break
        if hit:
            remaining.remove(hit)
        else:
            ok = False
            g["notes"].append(f"no part matches size {w['size']} volume {w['volume']}")
    g["parts_ok"] = ok and (d["errors"] == 0 or task.get("allow_errors", False))
    for word in task.get("reply_mentions", []):
        if word.lower() not in summary["reply"].lower():
            g["notes"].append(f"reply does not mention {word!r}")
            g["parts_ok"] = False
    return g


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tasks", default="")
    ap.add_argument("--tier", type=int, default=0, help="only tasks of this tier")
    ap.add_argument("--label", default=time.strftime("run-%Y%m%d-%H%M%S"))
    ap.add_argument("--model", default="sonnet")
    ap.add_argument("--effort", default="medium")
    ap.add_argument("--repeat", type=int, default=1)
    ap.add_argument("--budget", type=float, default=1.5, help="max USD-equivalent per task")
    ap.add_argument("--timeout", type=int, default=900)
    args = ap.parse_args()

    if not PANDA.exists():
        sys.exit("build panda first: cargo build --release")
    tasks = json.loads((ROOT / "tasks.json").read_text())
    if args.tier:
        tasks = [t for t in tasks if t.get("tier") == args.tier]
    if args.tasks:
        want = args.tasks.split(",")
        tasks = [t for t in tasks if t["id"] in want]
    out_dir = ROOT / "runs" / args.label
    out_dir.mkdir(parents=True, exist_ok=True)
    rows = []
    for rep in range(args.repeat):
        for task in tasks:
            tag = task["id"] if args.repeat == 1 else f"{task['id']}.{rep + 1}"
            ws = workspace(task, WORK / args.label / tag)
            print(f"-> {tag} ...", flush=True)
            events, secs = run_agent(task, ws, args)
            (out_dir / f"{tag}.jsonl").write_text("".join(json.dumps(e) + "\n" for e in events))
            s = summarize(events)
            g = grade(task, ws, s)
            if (ws / "design.panda").exists():
                shutil.copy(ws / "design.panda", out_dir / f"{tag}.panda")
            row = {"task": tag, "pass": g["parts_ok"], "secs": round(secs, 1), **{k: s[k] for k in
                   ("model", "turns", "cost", "api_ms", "in", "out", "cache_read", "cache_write", "tools", "skills",
                    "builds", "build_errors", "renders", "denied", "reply")}, "grade": g}
            if "harness_error" in s:
                row["harness_error"] = s["harness_error"]
            rows.append(row)
            print(f"   {'PASS' if g['parts_ok'] else 'FAIL'}  {secs:5.0f}s  turns {s['turns']}  "
                  f"${s['cost'] or 0:.3f}  builds {s['build_errors']}  skills {s['skills']}  {'; '.join(g['notes'])}", flush=True)
            if "harness_error" in s:
                print("   harness error:", s["harness_error"].get("stderr", "")[-600:])
    (out_dir / "results.json").write_text(json.dumps(rows, indent=1))
    n = len(rows)
    passed = sum(r["pass"] for r in rows)
    cost = sum(r["cost"] or 0 for r in rows)
    print(f"\n{passed}/{n} passed, ${cost:.2f} total (API-equivalent), results in {out_dir}")


if __name__ == "__main__":
    main()
