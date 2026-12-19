"""Panda's shared desktop/eval design session and MCP transport.

One private directory per connection. Only the design mirror is exposed to
Bash. Receipts, credentials and the real design folder stay outside it.
"""
from __future__ import annotations

import base64
import functools
import hashlib
import itertools
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib

BUILD = "mcp__panda__build"
SHELL = "mcp__panda__shell"
MAX_FILE = 8 << 20
INPUTS = {".panda", ".step", ".stp", ".ttf", ".otf"}
SHEET = ("Product at upper left, front and right silhouettes at upper right, "
         "assembled front and central section below. Check interfaces and the visible shape.")
SHELL_TOOL = {"name": "shell", "description": (
    "Free-form Bash and Python in a private design workspace. Write design.panda with a heredoc, "
    "run Python, pipes or loops. Changed designs build automatically with pictures. "
    "Put 2 or 3 standalone concepts in ideas/*.panda for automatic comparison. "
    "Only .panda designs outside ideas/ are saved to the project. Other files are scratch. "
    "No network. Optional image is a relative PNG path from panda render or compare."),
    "inputSchema": {"type": "object", "required": ["command"], "properties": {
        "command": {"type": "string"}, "image": {"type": "string"}}}}


def prompt(source):
    head, tail = source.split("# Tools", 1)
    brief = tail.split("## Form brief", 1)[1].split("## References", 1)[0]
    workflow = tail[tail.index("# Workflow"):]
    workflow = re.sub(r"- `build` draws four .*", "- Default build sheet. " + SHEET, workflow)
    return head + """# Tools

Use the shell tool (mcp__panda__shell) for free-form Bash, Python, loops, pipes and heredocs in /work. Only .panda edits outside ideas/ are saved. Scratch files persist between commands. No network. A change to the main design automatically returns a build digest and review image. No separate build needed. Alternatively use Write/Edit then build. Use build with options for close inspection.
Optional CLI commands include panda probe, panda split design.panda (one file per part, when the user wants separate files), panda search KEYWORDS, panda inspect design.panda --json --set width=25, panda verify design.panda, panda sweep design.panda --param width=20:40:5, panda optimize design.panda --vary width,height --minimize volume --require checks.

# Form
""" + brief + """Use any supplied examples for technique, derive interfaces independently. When asked to compare forms, write two simple complete single-solid scripts in ideas/*.panda together in one shell command, or call build with concepts. Review the comparison and choose the stronger feasible silhouette before detailing. Keep functional checks during refinement. Inspect the final review sheet and fix visible problems.

""" + workflow


def message(blocks):
    if isinstance(blocks, str):
        return blocks
    return [dict(type="image", source=dict(type="base64", media_type=b["mimeType"], data=b["data"]))
            if b["type"]=="image" else b for b in blocks]


def text(s):
    return {"type": "text", "text": s}


def image(png):
    return {"type": "image", "data": base64.b64encode(png).decode(), "mimeType": "image/png"}


def save(path, data):
    tmp = path.with_suffix(".pending")
    tmp.write_text(json.dumps(data))
    tmp.replace(path)


def files(root):
    """Exclude control files, symlinks and hidden directories from both directions."""
    for folder, dirs, names in os.walk(root):
        parent = Path(folder)
        dirs[:] = [n for n in dirs if not n.startswith(".") and n not in ("node_modules", "target", "ideas")
                   and not (parent / n).is_symlink()]
        for n in sorted(names):
            f = parent / n
            if not n.startswith(".") and f.suffix.lower() in INPUTS and not f.is_symlink() and f.is_file():
                yield f.relative_to(root)


def revision(root):
    digest = hashlib.sha256()
    for f in sorted(files(root)):
        digest.update(os.fsencode(f) + b"\0")
        with (root / f).open("rb") as fp:
            digest.update(hashlib.file_digest(fp, "sha256").digest())
    return digest.hexdigest()


def classify(request, existing):
    s = request.lower()
    if existing or re.search(r"\b(spacer|washer|shim|bushing|bolt|nut|adapter|replica|exact copy|calibration|coupon)\b", s):
        return 0
    if re.search(r"\b(design|make|model|build|create|draw|print|prototype|mockup)\b", s) is None and len(s.split()) < 3:
        return 0
    if re.search(r"\b(cute|sculpt\w*|styl\w*|organic|sleek|decorative|character|inspired|asymmetric|ergonomic|elegant|playful|fairing|lamp|vase|stand|dock|kettle|trophy|planter|toy|housing|enclosure|crown|finial)\b", s):
        return 2
    if re.search(r"\b(cube|cylinder|plate|block|box|disc|disk|ring)\b", s) and re.search(r"\d", s):
        return 0
    return 1


@functools.lru_cache(maxsize=48)
def references(binary, stamp, query):
    with tempfile.TemporaryDirectory() as d:
        png = Path(d) / "refs.png"
        r = subprocess.run([binary, "inspire", query, png], capture_output=True, timeout=30, check=True)
        return r.stdout.decode(), png.read_bytes()


def keywords(s):
    words = re.findall(r"[a-z]+", s.lower())
    mapping = {
        "swept": "sweep", "wings": "spline", "spine": "loft", "flared": "revolve",
        "belly": "revolve", "arched": "sweep", "flowing": "spline", "rounded": "fillet",
        "asymmetric": "spline", "tapered": "draft", "sculpted": "curved", "crown": "waist",
        "cradle": "support", "sliding": "lid", "handheld": "grip", "thumb": "ergonomic",
        "threaded": "mounting", "slotted": "slots", "curvature": "spline", "playful": "character"}
    return " ".join(sorted(set(mapping.get(w, w) for w in words if len(w) >= 3)))[:900]


def sandbox_args(mirror, binary, library):
    return ["/usr/bin/bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--cap-drop", "ALL",
            "--clearenv", "--setenv", "PATH", "/tools:/usr/bin:/bin", "--setenv", "LANG", "C.UTF-8",
            "--setenv", "HOME", "/tmp", "--ro-bind", "/usr", "/usr",
            "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
            "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--ro-bind", str(binary), "/tools/panda",
            "--ro-bind", str(library), "/references", "--bind", str(mirror), "/work", "--chdir", "/work",
            "/bin/bash", "--noprofile", "--norc", "-c"]


@functools.lru_cache(maxsize=4)
def available(binary):
    if not sys.platform.startswith("linux") or not Path("/usr/bin/bwrap").is_file():
        return False
    try:
        with tempfile.TemporaryDirectory() as d:
            r = subprocess.run(sandbox_args(d, binary, d) + ["python3 -V"], env={}, capture_output=True, timeout=5)
            return r.returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


class Session:
    def __init__(self, binary, cwd, state, file=None):
        self.binary = Path(binary).resolve()
        self.root = Path(cwd).resolve()
        self.state = Path(state).resolve()
        self.state.mkdir(mode=0o700, parents=True, exist_ok=True)
        self.file = file or "design.panda"
        self.path = self.root / self.file
        self.cfg = self.state / "turn.json"
        self.receipt = self.state / "receipt.json"
        self.library = self.state / "references"
        self.library.mkdir(exist_ok=True)
        self.mirror = self.state / "work"
        self.mirror.mkdir(exist_ok=True)

    def server(self):
        return {"command": sys.executable, "args": ["-I", str(Path(__file__).resolve()),
                str(self.binary), str(self.root), str(self.state), self.file]}

    def start(self, request):
        level = classify(request, self.path.is_file())
        initial = revision(self.root)
        save(self.cfg, {"level": level, "initial": initial, "file": self.file})
        save(self.receipt, {})
        blocks = [text(request)]
        if level:
            try:
                src, png = references(str(self.binary), self.binary.stat().st_mtime_ns, keywords(request))
                (self.library / "examples.txt").write_text(src)
                blocks += [text("Local form references. Borrow a technique only if useful.\n"+src), image(png)]
            except (OSError, subprocess.SubprocessError):
                blocks.append(text("Reference preview unavailable. Continue using the brief."))
        if level == 2:
            blocks.append(text("Explore at least two different silhouettes in this turn. Use build(concepts) "
                               "or create ideas/a.panda and ideas/b.panda together with shell. "
                               "Review the comparison before settling on the final form."))
        if not available(str(self.binary)):
            blocks.append(text("The private shell is unavailable here. Use Write, Edit and build."))
        return blocks if len(blocks)>1 else request

    def check(self):
        """Run only on a changed project. Return a bounded correction or accept."""
        if not self.cfg.exists():
            return []
        cfg = json.loads(self.cfg.read_text())
        now = revision(self.root)
        if now == cfg["initial"]:
            return []
        if not self.path.is_file():
            return [text(f"No {self.file} to verify. If creating a model, finish the requested file.")]
        evidence = json.loads(self.receipt.read_text())
        missing = []
        blocks = []
        if cfg["level"] == 2 and not evidence.get("alternatives"):
            missing.append("Compare two distinct forms using build(concepts) or ideas/*.panda, then retain the stronger feasible design.")
        if evidence.get("revision") != now or not evidence.get("view"):
            with tempfile.TemporaryDirectory() as d:
                png = Path(d) / "review.png"
                r = subprocess.run([self.binary, "render", self.file, png, "--review"], cwd=self.root,
                                   text=True, capture_output=True, timeout=120)
                blocks.append(text((r.stdout+r.stderr)[-6000:]))
                if png.exists():
                    blocks.append(image(png.read_bytes()))
                evidence.update(revision=now, clean=r.returncode==0, view=png.exists())
                save(self.receipt, evidence)
                missing.append("Inspect the current revision below. Keep it if it meets the brief.")
        if not evidence.get("clean"):
            missing.append("Address remaining diagnostics or failed checks. Preserve functional checks. Disclose unresolved issues.")
        if not missing:
            return []
        return [text("Final review. "+" ".join(missing))]+blocks


def pixels(block):
    """Decode only Panda's own unfiltered RGB8 PNGs."""
    png = base64.b64decode(block["data"])
    w,h = struct.unpack(">II",png[16:24])
    raw = zlib.decompress(png[41:41+int.from_bytes(png[33:37],"big")])
    return w,h,raw


def distinct(block, threshold=0.08):
    """At least two columns whose ink differs by `threshold` of their combined ink.

    The product render is included, so flat objects that differ only in plan
    still count. Measured on real sheets: identical 0.00, near-duplicate 0.07,
    deliberate alternatives 0.12 to 0.29."""
    w,h,raw = pixels(block)
    stride = 3*w+1
    cols = []
    for x in range(0,w-459,460):
        # Skip the column letter. Background is near white; models and silhouettes are darker.
        mask = [min(raw[p:p+3])<200 for y in range(60,h,3) for i in range(0,460,3) for p in (y*stride+1+3*(x+i),)]
        def apart(c):
            union = sum(a or b for a,b in zip(mask,c))
            return sum(a!=b for a,b in zip(mask,c)) > threshold*union
        if any(mask) and all(apart(c) for c in cols):
            cols.append(mask)
    return len(cols)>=2


def clean_digest(digest):
    return bool(re.search(r"built in [^\n]*, 0 errors?, 0 warnings?",digest)) and not re.search(r"FAILED|\d+ not run",digest)


class Bridge:
    def __init__(self, session):
        self.s = session
        self.child = None
        self.fingerprint = None
        self.last_revision = None

    def native(self, request):
        if not self.child or self.child.poll() is not None:
            self.child = subprocess.Popen([self.s.binary,"mcp"],cwd=self.s.root,env={"LANG":"C.UTF-8"},
                                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.child.stdin.write(json.dumps(request,ensure_ascii=False)+"\n")
        self.child.stdin.flush()
        return json.loads(self.child.stdout.readline())

    def build(self, args):
        s = self.s
        evidence = json.loads(s.receipt.read_text())
        # Drop empty options; models sometimes send concepts as "null" or as a JSON string.
        args = {k: v for k, v in args.items() if v not in (None, "", "null", [])}
        if isinstance(args.get("concepts"), str):
            try:
                args["concepts"] = json.loads(args["concepts"])
            except ValueError:
                pass
        study = "concepts" in args or "inspire" in args
        review = not study and not any(k in args for k in ("view","part","section","highlight","pose","style","apart"))
        if not study:
            file = args.get("file") or s.file
            path = (s.root/file).resolve()
            if not path.is_relative_to(s.root) or path.suffix!=".panda":
                raise ValueError("Choose a .panda file in the design folder")
            args = {**args,"file":str(path.relative_to(s.root)),"review":review}
            before = revision(s.root)
        request = {"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"build","arguments":args}}
        result = self.native(request)["result"]
        content = result["content"]
        if result.get("isError"):
            return content
        pic = next((c for c in content if c["type"]=="image"),None)
        digest = content[0]["text"]
        if study:
            if "concepts" in args and pic:
                if distinct(pic) and "error[" not in digest:
                    evidence["alternatives"] = True
                    save(s.receipt,evidence)
                    content.insert(0,text("Compared distinct silhouettes. Choose one and develop it."))
                else:
                    content.insert(0,text("Comparison incomplete. Use two valid, visibly different silhouettes."))
            return content
        if review and path==(s.root/s.file).resolve() and revision(s.root)==before:
            clean = clean_digest(digest)
            if pic:
                _,_,raw = pixels(pic)
                sample=raw[::97]
                if self.fingerprint and len(sample)==len(self.fingerprint):
                    changed=sum(abs(a-b)>22 for a,b in zip(sample,self.fingerprint))/len(sample)
                    if changed<0.006 and clean and evidence.get("view"):
                        content.remove(pic)
                        content.append(text("View nearly unchanged. Reusing previous sheet. Request view or style for a close look."))
                    else:
                        self.fingerprint=sample
                else:
                    self.fingerprint=sample
                if pic in content:
                    content.insert(0,text(SHEET))
            evidence.update(revision=before,clean=clean,view=bool(pic))
            save(s.receipt,evidence)
        return content

    def shell(self, args):
        import resource
        s = self.s
        if not available(str(s.binary)):
            raise ValueError("Private shell unavailable. Use Write, Edit and build.")
        # A fresh copy prevents an untrusted script from writing through a symlink
        # in a scratch tree retained from a previous command.
        src = set(files(s.root))
        for f in set(files(s.mirror))-src:
            (s.mirror/f).unlink()
        original={}
        for f in src:
            target=s.mirror/f
            if target.resolve()!=target or target.is_symlink():
                raise ValueError("Symlinks are not supported in the design mirror")
            target.parent.mkdir(parents=True,exist_ok=True)
            if target.exists():
                target.unlink()
            shutil.copyfile(s.root/f,target)
            if f.suffix==".panda":
                original[f]=target.read_bytes()
        cmd=sandbox_args(s.mirror,s.binary,s.library)+[args["command"]]
        def limits():
            for key,n in [(resource.RLIMIT_FSIZE,64<<20),(resource.RLIMIT_CPU,90),
                          (resource.RLIMIT_NOFILE,256),(resource.RLIMIT_AS,4<<30)]:
                resource.setrlimit(key,(n,n))
        with tempfile.TemporaryFile() as log:
            proc=subprocess.run(cmd,env={},stdin=subprocess.DEVNULL,stdout=log,stderr=subprocess.STDOUT,
                                preexec_fn=limits,timeout=100)
            size=log.tell()
            log.seek(max(0,size-14000))
            output=log.read().decode(errors="replace")
        content=[text(f"Shell exit {proc.returncode}\n"+("…truncated…\n" if size>14000 else "")+output)]
        changes=[]
        for f in files(s.mirror):
            if f.suffix!=".panda":
                continue
            source=s.mirror/f
            if source.stat().st_size>MAX_FILE:
                raise ValueError(f"{f} exceeds 8 MiB")
            data=source.read_bytes()
            if original.get(f)==data:
                continue
            target=s.root/f
            if target.resolve()!=target or target.is_symlink() or (target.read_bytes() if target.exists() else None)!=original.get(f):
                raise ValueError(f"{f} changed outside shell. Re-read it first.")
            changes.append((target,data))
        for path,data in changes:
            path.parent.mkdir(parents=True,exist_ok=True)
            with tempfile.NamedTemporaryFile(dir=path.parent,delete=False) as tmp:
                tmp.write(data)
            Path(tmp.name).replace(path)
        ideas=s.mirror/"ideas"
        scripts=[]
        if ideas.is_dir() and not ideas.is_symlink():
            for f in sorted(ideas.glob("*.panda"))[:3]:
                if not f.is_symlink() and f.is_file() and f.stat().st_size<=32000:
                    scripts.append(f.read_text())
        if len(scripts)>=2 and scripts!=getattr(self,"previous_ideas",None):
            content.extend(self.build({"concepts":scripts}))
            self.previous_ideas=scripts
        if changes:
            content.append(text("Saved "+", ".join(str(path.relative_to(s.root)) for path,_ in changes)))
            if s.path.is_file():
                content.extend(self.build({}))
        if args.get("image"):
            path=(s.mirror/args["image"]).resolve()
            if not path.is_relative_to(s.mirror) or not path.is_file() or path.stat().st_size>3<<20:
                raise ValueError("Choose a workspace PNG under 3 MiB.")
            png=path.read_bytes()
            if not png.startswith(b"\x89PNG\r\n\x1a\n"):
                raise ValueError("Expected a PNG")
            content.append(image(png))
        return content

    def handle(self,req):
        if "id" not in req:
            return None
        if req["method"]=="tools/call":
            call=req["params"]
            try:
                fn={"shell":self.shell,"build":self.build}[call["name"]]
                result={"content":fn(call.get("arguments",{}))}
            except Exception as e:
                result={"content":[text(str(e))],"isError":True}
            return {"jsonrpc":"2.0","id":req["id"],"result":result}
        resp=self.native(req)
        if req["method"]=="tools/list" and available(str(self.s.binary)):
            resp["result"]["tools"].append(SHELL_TOOL)
        return resp


if __name__=="__main__":
    bridge=Bridge(Session(*sys.argv[1:]))
    try:
        for line in sys.stdin:
            response=bridge.handle(json.loads(line))
            if response:
                print(json.dumps(response),flush=True)
    finally:
        if bridge.child:
            bridge.child.stdin.close()
            bridge.child.wait()

