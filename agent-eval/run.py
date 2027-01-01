#!/usr/bin/env python3
"""Run Ploceus design tasks against a real Claude model and grade the results.

Each task runs in a fresh workspace holding only the Ploceus kit (system prompt + skills), an
optional starting file, and the `ploceus` binary. The agent is Claude Code in headless mode
(`claude -p`), the same engine the Claude Agent SDK drives, signed in with the subscription
token from `claude setup-token`. It is fully isolated from your own Claude Code setup: its
own HOME and config dir, no MCP servers, no user settings, and Bash limited to `ploceus`.

    python3 agent-eval/run.py --tasks plate                 # pilot one task
    python3 agent-eval/run.py --label v1                     # all tasks
    python3 agent-eval/run.py --label v1 --repeat 2 --tasks bracket,edit

Token: put the output of `claude setup-token` in ~/.config/ploceus-eval/oauth-token (chmod 600),
or export PLOCEUS_EVAL_TOKEN or CLAUDE_CODE_OAUTH_TOKEN. The script never prints it.
"""

import argparse
import glob
import concurrent.futures
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parent
# A round can run on a frozen copy of both, so the source can be worked on meanwhile.
PLOCEUS = Path(os.environ.get("PLOCEUS_EVAL_BIN", REPO / "target" / "release" / "ploceus"))
KIT = Path(os.environ.get("PLOCEUS_EVAL_KIT", ROOT / "kit"))
sys.path.insert(0, str(REPO / "ui" / "agent"))
import workbench
import openrouter  # noqa: E402
_PRICES: dict | None = None
WORK = Path(os.environ.get("PLOCEUS_EVAL_WORK", "/tmp/ploceus-eval"))
# Every design an agent builds with an error or refusal during a run, not only its final one,
# kept once per distinct design with its digest (`ploceus cluster` and `ploceus dashboard` read it).
ATTEMPTS = REPO / "corpus" / "attempts"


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
    # (A name of its own in a cloud environment, so the session there does not sign in with it.)
    t = os.environ.get("PLOCEUS_EVAL_TOKEN") or os.environ.get("CLAUDE_CODE_OAUTH_TOKEN")
    p = Path(os.path.expanduser("~/.config/ploceus-eval/oauth-token"))
    if not t and p.exists():
        t = p.read_text().strip()
    if not t:
        sys.exit("no token: run `claude setup-token` and save it to ~/.config/ploceus-eval/oauth-token")
    return t


def workspace(task: dict, run_dir: Path) -> Path:
    ws = run_dir / task["id"]
    if ws.exists():
        shutil.rmtree(ws)
    (ws / ".claude").mkdir(parents=True)
    shutil.copytree(KIT / "skills", ws / ".claude" / "skills")
    (ws / "bin").mkdir()
    (ws / "bin" / "ploceus").symlink_to(PLOCEUS)
    if task.get("start"):
        shutil.copy(ROOT / task["start"], ws / "design.weave")
    # A design in several files: the folder's contents, with its main file as design.weave.
    if task.get("start_dir"):
        shutil.copytree(ROOT / task["start_dir"], ws, dirs_exist_ok=True)
    return ws


def run_agent(task: dict, ws: Path, args, prompt: str | None = None, session: str | None = None, resume: bool = False,
              system: Path | None = None, tools: str = "Read,Write,Edit,Glob,Bash,Skill", model: str | None = None,
              effort: str | None = None, budget: float | None = None) -> tuple[list[dict], float]:
    home = ROOT / ".home"  # the agent's own HOME and config: nothing of yours leaks in
    home.mkdir(exist_ok=True)
    env = {
        "PATH": f"{ws / 'bin'}:/usr/local/bin:/usr/bin:/bin",
        "HOME": str(home),
        "CLAUDE_CONFIG_DIR": str(home / ".claude"),
        **({"XDG_CACHE_HOME": os.environ["XDG_CACHE_HOME"]} if os.environ.get("XDG_CACHE_HOME") else {}),
        "CLAUDE_CODE_OAUTH_TOKEN": token(),
        "LANG": "C.UTF-8",
        "DISABLE_AUTOUPDATER": "1",
        "DISABLE_TELEMETRY": "1",
        "DISABLE_ERROR_REPORTING": "1",
        "CLAUDE_CODE_DISABLE_BUNDLED_SKILLS": "1",
    }
    # (`ploceus test` in the agent's shell answers "not solved": see round.sh.)
    if os.environ.get("PLOCEUS_SIMULATION"):
        env["PLOCEUS_SIMULATION"] = os.environ["PLOCEUS_SIMULATION"]
    capture = getattr(args, "capture", "")
    if capture:
        # `ploceus build` / `render` from Bash and the `ploceus mcp` tool keep failed attempts there.
        env["PLOCEUS_CAPTURE_ATTEMPTS"] = str(Path(capture).resolve())
    model = model or args.model
    orm = openrouter.model(model)
    if orm is not None:
        # Another model through OpenRouter: its key, never the Claude login.
        if not openrouter.env(env, orm):
            sys.exit(openrouter.NO_KEY)
        model = orm
    prompt_path = system or KIT / ("system.md" if args.build_tool else "system_cli.md")
    freehand = system is None and args.variant == "H" and args.build_tool
    if freehand:
        tools = ""
        prompt_path = KIT / "system_freehand.md"
        if os.environ.get("PLOCEUS_SIMULATION") == "off":
            # (Known from the start, not from the first build.)
            off = Path(tempfile.mkdtemp(prefix="ploceus-prompt-")) / "system.md"
            off.write_text(prompt_path.read_text() + "\nSimulation is switched off in this session: `ploceus test` cannot solve strength, heat or motion here. Leave such checks in the design, size by hand, and say in your reply that they were not solved.\n")
            prompt_path = off
    allowed = [workbench.SHELL] if freehand else ([t for t in tools.split(",") if t != "Bash"] + ["Bash(ploceus:*)"])
    cmd = [
        claude_bin(), "-p", prompt if prompt is not None else task["prompt"],
        "--model", model,
        "--effort", effort or args.effort,
        "--output-format", "stream-json", "--verbose",
        "--system-prompt-file", str(prompt_path),
        "--tools", tools,
        "--allowedTools", *allowed,
        "--permission-mode", "dontAsk",
        "--setting-sources", "project",
        "--strict-mcp-config",
        "--max-budget-usd", str(budget or args.budget),
        # Summaries of the model's reasoning in the transcript, to see why it did things.
        "--settings", json.dumps({"showThinkingSummaries": True}),
    ]
    if system is None and getattr(args, "build_tool", True):
        # The agent's `build` tool: digest and views in one result (`ploceus mcp`, the Rust port of
        # kit/ploceus_mcp.py; its results are the same bytes).
        cfg = {"mcpServers": {"ploceus": {"command": str(PLOCEUS), "args": ["mcp"]}}}
        if capture:
            cfg["mcpServers"]["ploceus"]["env"] = {"PLOCEUS_CAPTURE_ATTEMPTS": str(Path(capture).resolve())}
        if freehand:
            cfg["mcpServers"]["ploceus"] = workbench.Session(
                PLOCEUS, ws, ws.parent / f".workbench-{ws.name}", docs=KIT / "skills", capture=capture or None
            ).server()
        cmd += ["--mcp-config", json.dumps(cfg)]
        if not freehand:
            i = cmd.index("--allowedTools")
            cmd.insert(i + 1, "mcp__ploceus__build")
            cmd.insert(i + 2, "mcp__ploceus__edit")
    if session and resume:
        cmd += ["--resume", session]
    elif session:
        cmd += ["--session-id", session]
    else:
        cmd += ["--no-session-persistence"]
    stdin = None
    if isinstance(prompt, list):
        del cmd[2]
        cmd += ["--input-format", "stream-json"]
        stdin = json.dumps({"type":"user", "message":{"role":"user","content":workbench.message(prompt)}})+"\n"
    t0 = time.time()
    p = subprocess.Popen(cmd, stdin=subprocess.PIPE if stdin else subprocess.DEVNULL, cwd=ws, env=env,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    late = threading.Timer(args.timeout, p.kill)
    late.start()
    err = []
    reader = threading.Thread(target=lambda: err.append(p.stderr.read()), daemon=True)
    reader.start()
    if stdin:
        p.stdin.write(stdin)
        p.stdin.close()
    events = []
    for line in p.stdout:
        try:
            # `at`: seconds since the start, to tell the model's time from the tools'.
            events.append({**json.loads(line), "at": round(time.time() - t0, 2)})
        except (json.JSONDecodeError, TypeError):
            pass
    p.wait()
    timed_out = not late.is_alive()
    late.cancel()
    reader.join(5)
    p.stderr_text = f"timed out after {args.timeout} s" if timed_out else "".join(err)
    secs = time.time() - t0
    if orm is not None:
        # The CLI prices by Claude's table; these models cost what OpenRouter charges.
        global _PRICES
        if _PRICES is None:
            try:
                _PRICES = openrouter.prices()
            except Exception:
                _PRICES = {}
        for e in events:
            if e.get("type") == "result":
                usage = e.get("modelUsage") or {}
                prices = [_PRICES.get(mid.split("[")[0]) for mid in usage]
                e["cli_cost_usd"] = e.get("total_cost_usd")
                e["total_cost_usd"] = None if None in prices else sum(
                    openrouter.cost(u or {}, pr) for u, pr in zip(usage.values(), prices))
    if p.returncode != 0 and not any(e.get("type") == "result" for e in events):
        events.append({"type": "harness_error", "code": p.returncode, "stderr": p.stderr_text[-2000:]})
    return events, secs


def summarize(events: list[dict]) -> dict:
    s = {"design_views": {}, "tools": {}, "skills": [], "builds": 0, "build_errors": [], "renders": 0, "probes": 0, "looks": 0, "denied": [], "model": None,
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
                    if c["name"] == "Read" and str(c["input"].get("file_path", "")).endswith(".png"):
                        s["looks"] += 1
                    if c["name"] == "Skill":
                        s["skills"].append(c["input"].get("skill") or c["input"].get("name"))
        elif t == "user":
            content = e.get("message", {}).get("content", [])
            for c in content if isinstance(content, list) else []:
                if c.get("type") != "tool_result":
                    continue
                use = pending.get(c.get("tool_use_id"), {})
                cmd = use.get("input", {}).get("command", "") if use.get("name") in ("Bash", workbench.SHELL) else ""
                text = c.get("content")
                if use.get("name") == workbench.SHELL and isinstance(text, list):
                    n = sum(x.get("type") == "image" for x in text)
                    s["looks"] += n
                    s["renders"] += n
                    s["builds"] += sum(x.get("text","").startswith("Saved ") for x in text)
                if isinstance(text, list):
                    text = " ".join(x.get("text", "") for x in text if isinstance(x, dict))
                text = text or ""
                if use.get("name") == "mcp__ploceus__build":
                    opts = use.get("input", {})
                    mode = next((k for k in ("inspire", "concepts") if k in opts), opts.get("style"))
                    if mode:
                        s["design_views"][mode] = s["design_views"].get(mode, 0) + 1
                    if mode in ("inspire", "concepts"):
                        s["renders"] += 1
                        s["looks"] += 1
                        continue
                    # One call: digest and views in the result, so it is a build, a render and a look.
                    s["builds"] += 1
                    s["renders"] += 1
                    s["looks"] += 1
                    m = re.search(r"(\d+) errors?, (\d+) warnings?", text)
                    s["build_errors"].append(int(m.group(1)) if m else None)
                if "ploceus build" in cmd or "ploceus check" in cmd:
                    s["builds"] += 1
                    m = re.search(r"(\d+) errors?, (\d+) warnings?", text)
                    s["build_errors"].append(int(m.group(1)) if m else None)
                if "ploceus render" in cmd or "--look" in cmd:
                    s["renders"] += 1
                if "ploceus probe" in cmd:
                    s["probes"] += 1
        elif t == "result":
            s["turns"] = e.get("num_turns")
            s["cost"] = e.get("total_cost_usd")
            s["api_ms"] = (s["api_ms"] or 0) + (e.get("duration_api_ms") or 0)
            u = e.get("usage") or {}
            s["in"] += u.get("input_tokens", 0)
            s["out"] += u.get("output_tokens", 0)
            s["cache_read"] += u.get("cache_read_input_tokens", 0)
            s["cache_write"] += u.get("cache_creation_input_tokens", 0)
            s["denied"] = [d.get("tool_name") + ":" + json.dumps(d.get("tool_input", {}))[:120] for d in e.get("permission_denials") or []]
            s["reply"] = e.get("result") or ""
            s["subtype"] = e.get("subtype")
        elif t == "harness_error":
            s["harness_error"] = e
    return s


def grade(task: dict, ws: Path, summary: dict) -> dict:
    g = {"file": False, "errors": None, "warnings": None, "parts_ok": False, "notes": []}
    f = ws / "design.weave"
    if not f.exists():
        g["notes"].append("no design.weave")
        return g
    g["file"] = True
    out = subprocess.run([str(PLOCEUS), "build", str(f), "--json"], capture_output=True, text=True, env=agent_env())
    try:
        d = json.loads(out.stdout)
    except json.JSONDecodeError:
        g["notes"].append("build output not JSON")
        return g
    g["errors"], g["warnings"] = d["errors"], d["warnings"]
    g["diags"] = [x["code"] for x in d["diags"]]
    # Warnings the agent kept with an `accept` line: not counted above, recorded with the reasons.
    g["accepted"] = [{"code": a["code"], "path": a.get("path"), "reason": a["reason"]} for a in d.get("accepted", [])]
    g["notes"] += [f"accepted {a['code']}{' ' + a['path'] if a['path'] else ''}: {a['reason']}" for a in g["accepted"]]
    # Graded on what is made: not on what is bought, nor on references (the shaft a collar goes on).
    got = [(sorted(p.get("size", [0, 0, 0])), p.get("volume") or 0.0, p.get("solids")) for p in d["parts"] if not (p.get("reference") or p.get("bought"))]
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


def agent_env() -> dict:
    """Our environment with the agent's HOME: `ploceus` keeps the answers of simulated checks there."""
    return {**os.environ, "HOME": str(ROOT / ".home")}


def measure(ws: Path) -> dict | None:
    """The built design as numbers: per part size, volume, topology; None without a file."""
    f = ws / "design.weave"
    if not f.exists():
        return None
    out = subprocess.run([str(PLOCEUS), "build", str(f), "--json"], capture_output=True, text=True, env=agent_env())
    try:
        d = json.loads(out.stdout)
    except json.JSONDecodeError:
        return {"errors": 999, "parts": []}
    parts = []
    for p in d["parts"]:
        if p.get("volume") is None or p.get("reference") or p.get("bought"):
            continue  # not made here
        size = p["size"]
        parts.append({"name": p["name"], "size": size, "lo": p["lo"], "hi": p["hi"], "volume": p["volume"],
                      "solids": p.get("solids"), "voids": p.get("voids"), "holes": p.get("through_holes"),
                      "fill": p["volume"] / max(size[0] * size[1] * size[2], 1e-9)})
    return {"errors": d["errors"], "checks": d.get("checks", []), "warnings": d["warnings"], "parts": parts, "codes": [x["code"] for x in d.get("diags", [])],
            "accepted": d.get("accepted", [])}


def pick(m: dict, sel) -> list[dict]:
    ps = sorted(m["parts"], key=lambda p: -p["volume"])
    if sel in (None, "all", "any"):
        return ps
    if sel == "largest":
        return ps[:1]
    if sel == "smallest":
        return ps[-1:]
    if isinstance(sel, int):
        return ps[sel:sel + 1]
    return [p for p in ps if sel.lower() in p["name"].lower()]


def metric(p: dict, what: str) -> float:
    if what.startswith("size_sorted"):
        return sorted(p["size"])[int(what[-1])]
    if what in ("size_x", "size_y", "size_z"):
        return p["size"]["xyz".index(what[-1])]
    return p[what]


def check(c: dict, ms: list[dict], ws: Path) -> str | None:
    """None if the check holds, else what is wrong."""
    m = ms[c.get("step", -1)]
    if m is None:
        return "no design.weave"
    lo, hi = c.get("range", [float("-inf"), float("inf")])
    what = c.get("what")
    if what == "verified":
        if m["errors"] or m.get("warnings") or not m["parts"]:
            return f"unfinished geometry ({m['errors']} errors, {m.get('warnings')} warnings)"
        failed = [x["text"] for x in m["checks"] if x["pass"] is not True and not x["text"].startswith("looks(")]
        if failed:
            return f"unverified checks {failed}"
        for prefix, count in c.get("required", {}).items():
            if len({x["text"] for x in m["checks"] if x["text"].startswith(prefix+"(") and x["pass"]}) < count:
                return f"missing {count} verified {prefix} checks"
        return None
    if what == "errors":
        return None if m["errors"] == 0 else f"{m['errors']} build errors"
    if what == "no_code":
        n = m.get("codes", []).count(c["code"])
        return None if n == 0 else f"{n}x {c['code']}"
    if what == "parts":
        n = len(m["parts"])
        return None if lo <= n <= hi else f"{n} parts, want {lo}..{hi}"
    if "probe" in c:
        args = [",".join(str(v) for v in pt) for pt in c["probe"]]
        out = subprocess.run([str(PLOCEUS), "probe", str(ws / "design.weave"), *args], capture_output=True, text=True).stdout
        lines = [l for l in out.splitlines() if ":" in l and not l.startswith("note")]
        want = c["expect"]
        ok = [("inside" in l) == (want == "inside") and "surface" not in l for l in lines]
        good = any(ok) if c.get("any") else all(ok) and ok
        return None if good else f"probe {c['probe']} want {want}: {lines}"
    parts = pick(m, c.get("part", "all"))
    if not parts:
        return f"no part matches {c.get('part')}"
    vals = []
    for p in parts:
        v = metric(p, what)
        if "ratio_to_step" in c:
            ref = pick(ms[c["ratio_to_step"]], c.get("part", "all"))
            if not ref:
                return "no reference part"
            v = v / max(metric(ref[0], what), 1e-9)
        vals.append(v)
    hit = [lo <= v <= hi for v in vals]
    good = any(hit) if c.get("part") == "any" else all(hit)
    return None if good else f"{c.get('part', 'all')} {what}{' ratio' if 'ratio_to_step' in c else ''} = {[round(v, 3) for v in vals]}, want {lo}..{hi}"


JUDGE = """You review CAD designs made by another agent from a user's requests, written in the Ploceus language. You
have the `ploceus` tool: `ploceus build design.weave` prints a digest (add `--look` to also draw the views to look.png) (sizes, coordinates, volumes, holes through),
`ploceus render design.weave out.png` draws four labelled views you then look at with Read (add `--section y=0`
to cut it open, cut material shows red; `--highlight feature` to colour one feature; `--view front` for one big
view), and `ploceus probe design.weave x,y,z` tells whether a point is inside the material. Run each `ploceus` command
on its own from the current folder: commands joined with `;`, `&&`, pipes or loops, and other programs, are refused.
Read and list files with the Read and Glob tools (a design may include files under parts/). Load the
`ploceus-shapes` skill only if you need to understand the language.

Requests the user made, in order:
{requests}
{reply}{accepted}
Inspect the final design.weave: render it, cut it open where it matters, probe if useful. Judge it as the user would
when they print or use it:
- every explicit requirement is met (dimensions within about 5%, counts, positions, features present and where they
  would work);
- it is recognisably the object asked for and would do its job (a handle can be held, a lid fits its box, holes go
  where screws would go, nothing floats unattached unless parts are separate on purpose);
- trace the force path of every fastener, nut, strap, clamp or latch: when tightened or loaded, does a real bar,
  wall or seat resist it, or can it lift off or slide out an open side?
- loose requests ("a mug") may be met by any sensible design; do not fail it for choices the user left open;
- parts marked `reference` stand in for bought objects (a board, a phone): they are not made, but the design must fit them;
- where the designer departed from a request and told the user why, check the reason yourself: if the request as
  written really could not work and the change keeps what it was for, that is not a problem; if it could have been met,
  or the reason is wrong, it is.

Answer with only a JSON object on the last line, nothing after it:
{{"verdict": "pass" or "fail", "problems": ["each concrete problem, short"]}}"""


INTERVIEW = """Thank you. This was a test of the Ploceus language, its tools and its docs, not of you: we want to find
what in them led to problems, so be candid. {found}

Do not change the design. Answer briefly, in plain words, about the language, tools and docs:
1. For each problem: which message, doc or tool result was missing, unclear or wrong there, and what should it say?
2. Would a render, view or line in the digest have shown the problem? Which one?
3. What else in the instructions, skills, error messages, digest or tools was confusing, misleading or missing?
   Quote the words if you can.
4. What did you want to write or do that the language or tools would not let you?
5. What single change to the language, tools or docs would help most?"""

def ploceus_files(ws: Path) -> list[Path]:
    """Other .weave files the agent wrote (libraries), relative to the workspace."""
    return [f.relative_to(ws) for f in ws.rglob("*.weave") if f.name != "design.weave" and ".claude" not in f.parts]


def accepted_text(design: Path) -> str:
    """The warnings the designer kept with `accept` lines, with their reasons, for the judge to weigh."""
    out = subprocess.run([str(PLOCEUS), "build", str(design), "--json"], capture_output=True, text=True, cwd=design.parent, env=agent_env())
    try:
        acc = json.loads(out.stdout).get("accepted", [])
    except json.JSONDecodeError:
        return ""
    if not acc:
        return ""
    lines = "\n".join(f"- {a['code']}{' ' + a['path'] if a.get('path') else ''}: {a['message'].splitlines()[0]}\n  reason given: {a['reason']}" for a in acc)
    return ("\nWarnings the designer accepted instead of clearing (the build lists them as `note[N0590] accepted`, not as warnings). "
            "Weigh each reason as you would a departure from the request: is the warning really unavoidable without breaking "
            "a requirement, and will the part still work as the user needs?\n" + lines + "\n")


def judge(task: dict, ws: Path, args, steps: list[str] | None = None, model: str | None = None, kind: str = "judge", reply: str = "") -> dict:
    """An independent grader: renders, cuts open and probes the finished design, returns a verdict."""
    if not (ws / "design.weave").exists():
        return {"verdict": "fail", "problems": ["no design"]}
    steps = steps or task.get("steps") or [task["prompt"]]
    jws = ws.parent / (ws.name + "." + kind)
    if jws.exists():
        shutil.rmtree(jws)
    (jws / ".claude").mkdir(parents=True)
    shutil.copytree(KIT / "skills", jws / ".claude" / "skills")
    (jws / "bin").mkdir()
    (jws / "bin" / "ploceus").symlink_to(PLOCEUS)
    shutil.copy(ws / "design.weave", jws / "design.weave")
    for f in ploceus_files(ws):  # libraries the design uses
        (jws / f).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(ws / f, jws / f)
    sysf = jws / "judge.md"
    sysf.write_text("You are a careful, fair CAD design reviewer.")
    reqs = "\n".join(f"{i + 1}. {s}" for i, s in enumerate(steps))
    said = f"\nThe designer's last reply to the user (its claims are to be checked, not trusted):\n{reply.strip()[-3000:]}\n" if reply.strip() else ""
    events, secs = run_agent(task, jws, args, prompt=JUDGE.format(requests=reqs, reply=said, accepted=accepted_text(jws / "design.weave")), system=sysf, tools="Read,Glob,Bash,Skill",
                             model=model or args.judge_model, effort="medium", budget=2.0)
    s = summarize(events)
    reply = s.get("reply", "")  # the judge's own
    verdict = {"verdict": "fail", "problems": ["judge gave no verdict"], "raw": reply[-500:]}
    for line in reversed(reply.strip().splitlines()):
        line = line.strip().strip("`")
        if line.startswith("{"):
            try:
                verdict = json.loads(line)
                break
            except json.JSONDecodeError:
                pass
    if not reply.strip() and (s.get("cost") or 0) >= 2.0:
        verdict["problems"] = ["not judged: the judge's budget ran out before its verdict"]
    verdict["cost"] = s.get("cost")
    verdict["renders"] = s.get("renders")
    if s.get("denied"):
        verdict["denied"] = s["denied"]
    return verdict


def spent(events: list[dict]) -> float:
    """Cost of these results. A resumed session reports its running total, so count only the increase."""
    total, seen = 0.0, {}
    for e in events:
        if e.get("type") == "result" and e.get("total_cost_usd") is not None:
            sid = e.get("session_id")
            total += max(0.0, e["total_cost_usd"] - seen.get(sid, 0.0))
            seen[sid] = e["total_cost_usd"]
    return total


def snapshot(ws: Path, dest: Path):
    """Keep the design as it stood after one step, every .weave file in place, for review_pdf.py."""
    for f in ws.rglob("*.weave"):
        rel = f.relative_to(ws)
        if rel.parts[0].startswith("."):
            continue
        (dest / rel).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(f, dest / rel)


def run_one(task, rep, args, out_dir):
    tag = task["id"] if args.repeat == 1 else f"{task['id']}.{rep + 1}"
    ws = workspace(task, WORK / args.label / tag)
    steps = task.get("steps") or [task["prompt"]]
    session = str(uuid.uuid4())  # kept, so the agent can be interviewed afterwards
    # ms[0] is the starting file (None without one), ms[i] the design after step i.
    events, secs, ms = [], 0.0, [measure(ws)]
    bench = (workbench.Session(PLOCEUS, ws, ws.parent / f".workbench-{ws.name}", docs=KIT / "skills", home=ROOT / ".home")
             if args.variant == "H" and args.build_tool else None)
    workflow = []
    for i, prompt in enumerate(steps):
        first = len(events)
        if bench:
            start = time.monotonic()
            prompt = bench.start(prompt)
            secs += time.monotonic() - start
        ev, sec = run_agent(task, ws, args, prompt=prompt, session=session, resume=i > 0)
        events += ev
        secs += sec
        if bench:
            start = time.monotonic()
            missing = bench.check()
            remaining = args.budget - (spent(events) - spent(events[:first]))
            retry = bool(missing and remaining > 0.01)
            if retry:
                ev, _ = run_agent(task, ws, args, prompt=missing, session=session, resume=True, budget=remaining)
                events += ev
                missing = bench.check()
            secs += time.monotonic() - start
            workflow.append({"retry": retry,
                             "unresolved": missing[0]["text"] if missing else "",
                             **json.loads(bench.receipt.read_text())})
        ms.append(measure(ws))
        snapshot(ws, out_dir / f"{tag}.steps" / str(i + 1))
    (out_dir / f"{tag}.jsonl").write_text("".join(json.dumps(e) + "\n" for e in events))
    s = summarize(events)
    results = [e for e in events if e.get("type") == "result"]
    s["turns"] = sum(e.get("num_turns") or 0 for e in results)
    s["cost"] = spent(results)
    if "parts" in task:
        g = grade(task, ws, s)
    else:
        g = {"file": ms[-1] is not None, "notes": [], "parts_ok": True}
    g["measure"] = ms
    for c in task.get("checks", []):
        why = check(c, ms, ws)
        if why:
            g["notes"].append(why)
            g["parts_ok"] = False
    # Keep deterministic checks distinct from the judge and human preferences.
    g["engineering_pass"] = g["parts_ok"] and bool(ms[-1] and ms[-1]["parts"] and not ms[-1]["errors"])
    if workflow:
        g["workflow"] = workflow
        for step in workflow:
            if step.get("unresolved"):
                g["notes"].append(step["unresolved"])
                g["parts_ok"] = False
    if task.get("judge") and not args.no_judge:
        v = judge(task, ws, args, reply=s.get("reply", ""))
        g["judge"] = v
        if v.get("verdict") != "pass":
            g["parts_ok"] = False
            g["notes"].append("judge: " + "; ".join(v.get("problems", []))[:400])
    if args.interview == "all" or (args.interview == "fail" and not g["parts_ok"]):
        found = ("A reviewer found these problems:\n" + "\n".join(f"- {n}" for n in g["notes"])) if g["notes"] else \
            "A reviewer passed the design."
        iev, _ = run_agent(task, ws, args, prompt=INTERVIEW.format(found=found), session=session, resume=True,
                           tools="Read,Glob,Bash,Skill", budget=0.5)
        g["interview"] = summarize(iev).get("reply", "")
        (out_dir / f"{tag}.interview.md").write_text(f"# {tag}\n\n## Problems\n\n{found}\n\n## Answer\n\n{g['interview']}\n")
    if (ws / "design.weave").exists():
        shutil.copy(ws / "design.weave", out_dir / f"{tag}.weave")
    for f in ploceus_files(ws):
        (out_dir / f"{tag}.files" / f).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(ws / f, out_dir / f"{tag}.files" / f)
    row = {"task": tag, "variant": args.variant, "design_views": s["design_views"], "pass": g["parts_ok"], "secs": round(secs, 1), **{k: s[k] for k in
           ("model", "turns", "cost", "api_ms", "in", "out", "cache_read", "cache_write", "tools", "skills",
            "builds", "build_errors", "renders", "probes", "looks", "denied", "reply")}, "grade": g}
    if "harness_error" in s:
        row["harness_error"] = s["harness_error"]
    row["files"] = sorted(str(f) for f in ploceus_files(ws))
    row["step_costs"] = [r_.get("total_cost_usd") for r_ in results]
    out = f"-> {tag}\n" + (f"   {'PASS' if g['parts_ok'] else 'FAIL'}  {secs:5.0f}s  turns {s['turns']}  "
          f"${s['cost'] or 0:.3f}  builds {s['build_errors']}  renders {s['renders']} looks {s['looks']} probes {s['probes']}  skills {s['skills']}  {'; '.join(g['notes'])}")
    if "harness_error" in s:
        out += "\n   harness error: " + s["harness_error"].get("stderr", "")[-600:]
    print(out, flush=True)
    return row


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--variant", choices=["E", "H"], default="H", help="H: Freehand v4 (default; single shell, topic docs, diff digests, 672x476 PNGs, clean-gate); E: kit prompt + ploceus-only Bash")
    ap.add_argument("--tasks", default="")
    ap.add_argument("--tasks-file", default="tasks.json", help="task list, relative to agent-eval/ (explore.json: ungraded probes)")
    ap.add_argument("--tier", type=int, default=0, help="only tasks of this tier")
    ap.add_argument("--label", default=time.strftime("run-%Y%m%d-%H%M%S"))
    ap.add_argument("--model", default="sonnet")
    ap.add_argument("--effort", default="medium")
    ap.add_argument("--repeat", type=int, default=1)
    ap.add_argument("--budget", type=float, default=1.5, help="max USD-equivalent per task")
    ap.add_argument("--timeout", type=int, default=3600)
    ap.add_argument("--judge-model", default="opus")
    ap.add_argument("--no-judge", action="store_true")
    ap.add_argument("--no-build-tool", dest="build_tool", action="store_false",
                    help="no MCP build tool: the agent builds and renders with the ploceus CLI only (and kit/system_cli.md)")
    ap.add_argument("--jobs", type=int, default=4, help="tasks run at the same time")
    ap.add_argument("--capture", default=str(ATTEMPTS),
                    help="keep every design built with an error or refusal during the run here, deduplicated, with its digest "
                         "('' to keep none); `ploceus cluster` groups them")
    ap.add_argument("--interview", choices=["off", "fail", "all"], default="fail",
                    help="afterwards, resume the agent's session and ask why it did what it did (read-only)")
    args = ap.parse_args()

    if not PLOCEUS.exists():
        sys.exit("build ploceus first: cargo build --release")
    tasks = [t for f in args.tasks_file.split(",") for t in json.loads((ROOT / f).read_text())]
    if args.tier:
        tasks = [t for t in tasks if t.get("tier") == args.tier]
    if args.tasks:
        want = args.tasks.split(",")
        tasks = [t for t in tasks if t["id"] in want]
    out_dir = ROOT / "runs" / args.label
    # What `ploceus` keeps of earlier answers, for this round alone: an agent asked the same once
    # more would be told what the one before it found.
    kept = (WORK / args.label / ".cache").resolve()
    shutil.rmtree(kept, ignore_errors=True)
    os.environ["XDG_CACHE_HOME"] = str(kept)
    out_dir.mkdir(parents=True, exist_ok=True)
    # The prompts as run, so review_pdf.py can show them beside each render.
    (out_dir / "tasks.json").write_text(json.dumps(tasks, indent=1))
    jobs = [(task, rep) for rep in range(args.repeat) for task in tasks]
    print(f"{len(jobs)} tasks, {args.jobs} at a time", flush=True)
    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, args.jobs)) as pool:
        rows = list(pool.map(lambda j: run_one(j[0], j[1], args, out_dir), jobs))
    (out_dir / "results.json").write_text(json.dumps(rows, indent=1))
    n = len(rows)
    passed = sum(r["pass"] for r in rows)
    cost = sum(r["cost"] or 0 for r in rows)
    jcost = sum((r["grade"].get("judge") or {}).get("cost") or 0 for r in rows)
    print(f"\n{passed}/{n} passed, ${cost:.2f} agent + ${jcost:.2f} judge (API-equivalent), results in {out_dir}")


if __name__ == "__main__":
    main()
