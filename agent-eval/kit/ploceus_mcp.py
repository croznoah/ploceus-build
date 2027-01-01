"""A minimal MCP server (stdio, JSON-RPC 2.0) giving the agent one `build` tool whose result holds
both the digest and a picture of the design, as the Ploceus app's own agent loop would: the model
sees the views every time it builds, without having to decide to open them.

Usage: python3 ploceus_mcp.py /path/to/ploceus

run.py now starts `ploceus mcp`, the Rust port of this script (same tools); this file stays as
the reference it was checked against. Its second tool, `edit`, changes a design by feature name
(`ploceus edit`) instead of rewriting the file, then builds it.
"""
import base64
import json
import subprocess
import sys
import tempfile
from pathlib import Path

PLOCEUS = sys.argv[1] if len(sys.argv) > 1 else "ploceus"

TOOL = {
    "name": "build",
    "description": (
        "Build a .weave design and see it: returns the digest (sizes, every feature's line, checks, "
        "problems with fixes) and a picture of the design in four labelled views (iso, front, right, top), "
        "or one large view. Use the options to cut it open or pick out features."
    ),
    "inputSchema": {
        "type": "object",
        "properties": {
            "file": {"type": "string", "description": "the design file (default design.weave)"},
            "test": {"type": "string", "description": "also solve simulated checks (strength, heat, motion, tipping), which a build only marks `wait`: 'all', or a check or part, e.g. 'safety_factor' or 'arm'. 'all' once after the last change"},
            "section": {"type": "string", "description": "cut the parts open on a plane, e.g. 'y=0' or 'z=12'; cut material is red; one large view unless `view` says"},
            "view": {"type": "string", "enum": ["iso", "front", "back", "left", "right", "top", "bottom"], "description": "one large view instead of four"},
            "highlight": {"type": "string", "description": "features to colour orange, comma separated, e.g. 'vents,posts'"},
            "part": {"type": "string", "description": "draw only this part"},
            "apart": {"type": "boolean", "description": "lay the parts side by side instead of assembled"},
            "pose": {"type": "string", "description": "draw jointed parts moved, e.g. \"lid=90,drawer=40\" (degrees for a hinge, mm for a slide)"},
        },
    },
}

EDIT_OPS = ["replace", "insert-after", "insert-before", "append", "delete", "rename", "set"]

EDIT_TOOL = {
    "name": "edit",
    "description": (
        "Change a .weave design by name instead of rewriting it, then build it: replace, insert-after, "
        "insert-before, append (to a block), delete, rename (every reference follows) or set (a value). "
        "Edits apply in order, all or none; comments and layout elsewhere stay as written. Returns what "
        "changed, then the digest and picture as `build` does."
    ),
    "inputSchema": {
        "type": "object",
        "properties": {
            "file": {"type": "string", "description": "the design file (default design.weave)"},
            "edits": {
                "type": "array",
                "description": "the edits, applied in order",
                "items": {
                    "type": "object",
                    "properties": {
                        "op": {"type": "string", "enum": EDIT_OPS},
                        "target": {"type": "string", "description": "`part.feature`, a param/let/part name, `check:<words>`, `line:<n>`; for set also `part.feature.arg`, `printer.nozzle`"},
                        "text": {"type": "string", "description": "the new line(s), new name or value (not for delete)"},
                    },
                    "required": ["op", "target"],
                },
            },
        },
        "required": ["edits"],
    },
}


def edit(args: dict) -> tuple[list[dict], bool]:
    """The content, and whether the edit was refused (the file unchanged)."""
    f = args.get("file") or "design.weave"
    if not Path(f).exists():
        return [{"type": "text", "text": f"not edited: no file {f}: write it first"}], True
    edits = args.get("edits") or ([args] if args.get("op") else [])
    if isinstance(edits, str):
        edits = json.loads(edits)
    cmd = [PLOCEUS, "edit", f]
    for i, e in enumerate(edits):
        if i:
            cmd.append("--then")
        cmd += [str(e.get("op", "")), str(e.get("target", ""))]
        text = e.get("text") or e.get("to") or e.get("value")
        if text is not None:
            cmd.append(str(text))
    r = subprocess.run(cmd + ["--dry-run"], capture_output=True, text=True)
    if r.returncode != 0:
        return [{"type": "text", "text": (r.stdout + r.stderr).strip()}], True
    r = subprocess.run(cmd, capture_output=True, text=True)
    said = "\n".join(l for l in r.stdout.splitlines() if l.startswith("edit: "))
    return [{"type": "text", "text": said}] + build({"file": f}), False


def build(args: dict) -> list[dict]:
    f = args.get("file") or "design.weave"
    if not Path(f).exists():
        return [{"type": "text", "text": f"no file {f}: write it first"}]
    digest = subprocess.run([PLOCEUS, "build", f], capture_output=True, text=True)
    content = [{"type": "text", "text": (digest.stdout + digest.stderr).strip()}]
    if args.get("test"):
        only = [] if args["test"] == "all" else str(args["test"]).split()
        t = subprocess.run([PLOCEUS, "test", f, *only], capture_output=True, text=True)
        content.append({"type": "text", "text": (t.stdout + t.stderr).strip()})
    with tempfile.TemporaryDirectory() as d:
        out = Path(d) / "view.png"
        cmd = [PLOCEUS, "render", f, str(out)]
        for k in ("section", "view", "highlight", "part"):
            if args.get(k):
                cmd += [f"--{k}", str(args[k])]
        if args.get("apart"):
            cmd.append("--apart")
        if args.get("pose"):
            cmd += ["--pose", str(args["pose"])]
        r = subprocess.run(cmd, capture_output=True, text=True)
        if out.exists():
            content.append({"type": "image", "data": base64.b64encode(out.read_bytes()).decode(), "mimeType": "image/png"})
        else:
            content.append({"type": "text", "text": "no picture: " + (r.stdout + r.stderr).strip()[-400:]})
    return content


def reply(id_, result=None, error=None):
    msg = {"jsonrpc": "2.0", "id": id_}
    if error is not None:
        msg["error"] = error
    else:
        msg["result"] = result
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        req = json.loads(line)
    except json.JSONDecodeError:
        continue
    method, id_ = req.get("method"), req.get("id")
    if id_ is None:
        continue  # a notification
    if method == "initialize":
        reply(id_, {"protocolVersion": req.get("params", {}).get("protocolVersion", "2025-06-18"),
                    "capabilities": {"tools": {}}, "serverInfo": {"name": "ploceus", "version": "0.1"}})
    elif method == "tools/list":
        reply(id_, {"tools": [TOOL, EDIT_TOOL]})
    elif method == "tools/call":
        p = req.get("params", {})
        if p.get("name") == "edit":
            try:
                content, refused = edit(p.get("arguments") or {})
                reply(id_, {"content": content, "isError": True} if refused else {"content": content})
            except Exception as e:  # report, do not die
                reply(id_, {"content": [{"type": "text", "text": f"edit failed: {e}"}], "isError": True})
            continue
        if p.get("name") != "build":
            reply(id_, error={"code": -32602, "message": f"unknown tool {p.get('name')}"})
            continue
        try:
            reply(id_, {"content": build(p.get("arguments") or {})})
        except Exception as e:  # report, do not die
            reply(id_, {"content": [{"type": "text", "text": f"build failed: {e}"}], "isError": True})
    elif method == "ping":
        reply(id_, {})
    else:
        reply(id_, error={"code": -32601, "message": f"no method {method}"})
