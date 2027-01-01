"""Ploceus's shell for the agent: one MCP tool, `shell`, served over stdio.

Each connection has a private copy of the design folder (the mirror) that commands run in. Changed
`.weave` files are saved back to the design; everything else stays there as scratch. Commands run as
the user, with no sandbox: time and memory limits stop runaway builds, and the environment is
cut down to the basics so that API keys and sign-in tokens do not reach the shell.
"""
from __future__ import annotations

import base64
import codecs
import contextlib
import functools
import json
import os
from pathlib import Path
import queue
import re
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib

SHELL = "mcp__ploceus__shell"
MAX_FILE = 8 << 20
MAX_IMAGE = 6 << 20
FREEHAND_MAX_DIM = (672, 476)
INPUTS = {".weave", ".step", ".stp", ".ttf", ".otf"}

# Per-call limits of the shell (named in the tool description and the kill message).
# (A build takes as long as its checks do: this only ends what is stuck.)
WALL_LIMIT = 3600
# How long a command that ran out of time gets to say what it was doing.
TELL = 3
def _memory_limit_gb():
    """Half of what the computer has: a large part takes several GB to be solved exactly."""
    try:
        have = os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES") // 2**30
    except (AttributeError, OSError, ValueError):
        return 4
    return max(4, have // 2)


MEMORY_LIMIT_GB = _memory_limit_gb()

SHELL_TOOL = {
    "name": "shell",
    "description": (
        "Run Bash/Python in a working copy of the design folder. Only .weave files outside ideas/ and scratch/ are saved; "
        "other files persist while you work. Test designs go in scratch/ (/tmp is shared with other agents). `ploceus` CLI is in PATH; topic docs are at $PLOCEUS_DOCS/ploceus-*/SKILL.md. "
        "Pass `image` (relative PNG path, or array of up to 3) to inspect rendered images in the tool result. "
        f"Each call is limited to {WALL_LIMIT} s wall clock and {MEMORY_LIMIT_GB} GB of memory, and is killed past either. `ploceus build` is quick; `ploceus test` solves the simulated checks until each has its answer: "
        "seconds for a plain part, minutes for a large or detailed one or one that bends, so let it finish; background jobs (`&`, `nohup`, `sleep` loops) are killed when the call returns, "
        "so run long tests in the foreground, one per call."
        + (" This is macOS: `sed -i` needs a suffix (`sed -i '' 's/a/b/' design.weave`)." if sys.platform == "darwin" else "")
    ),
    "inputSchema": {
        "type": "object",
        "required": ["command"],
        "properties": {
            "command": {"type": "string"},
            "image": {
                "oneOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}, "maxItems": 3}],
                "description": "Optional relative PNG path (or array of up to 3) to view right after command",
            },
            "full_res": {
                "type": "boolean",
                "description": "Set true only to inspect fine details at full native resolution instead of 672x476.",
            },
        },
    },
}


# In the app, where people read along: what each command is for. (It comes first, so that it is
# there while the command is still being written.)
TITLE = {"type": "string", "description": (
    "What this command is for, in two to six plain words for a person who does not code, starting with a verb: "
    "\"Read the caster's drawing\", \"Thicken the motor walls\". Never name files, tools or commands.")}


def shell_tool(titles=False):
    if not titles:
        return SHELL_TOOL
    schema = SHELL_TOOL["inputSchema"]
    return {**SHELL_TOOL, "inputSchema": {**schema, "required": ["title", *schema["required"]], "properties": {"title": TITLE, **schema["properties"]}}}


def message(blocks):
    if isinstance(blocks, str):
        return blocks
    return [
        {"type": "image", "source": {"type": "base64", "media_type": b["mimeType"], "data": b["data"]}}
        if b["type"] == "image" else b
        for b in blocks
    ]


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
        dirs[:] = [
            n for n in dirs
            if not n.startswith(".") and n not in ("node_modules", "target", "ideas", "scratch")
            and not (parent / n).is_symlink()
        ]
        for n in sorted(names):
            f = parent / n
            if not n.startswith(".") and f.suffix.lower() in INPUTS and not f.is_symlink() and f.is_file():
                yield f.relative_to(root)


def copy_refs(root, mirror):
    """The design's refs/ (pictures and PDFs the app's download tool keeps with the design) into
    the mirror, where a file of that name is not there yet. One way: the shell's changes to them
    stay scratch."""
    refs = Path(root) / "refs"
    if not refs.is_dir() or refs.is_symlink():
        return
    for f in refs.iterdir():
        target = Path(mirror) / "refs" / f.name
        if f.name.startswith(".") or f.is_symlink() or not f.is_file() or target.exists() or f.stat().st_size > MAX_IMAGE * 4:
            continue
        target.parent.mkdir(exist_ok=True)
        shutil.copyfile(f, target)


def revision(root):
    import hashlib
    digest = hashlib.sha256()
    for f in sorted(files(root)):
        digest.update(os.fsencode(f) + b"\0")
        with (root / f).open("rb") as fp:
            digest.update(hashlib.file_digest(fp, "sha256").digest())
    return digest.hexdigest()


# ------------------------------------------------------------ captured attempts


def attempt_hash(named):
    """FNV-1a (64 bits) of [(relative name, bytes)] in name order: the same folder name
    `ploceus` gives an attempt (crates/ploceus-cli/src/validation/attempts.rs)."""
    h = 0xCBF29CE484222325
    for name, data in sorted(named, key=lambda x: x[0]):
        for b in name.encode() + b"\0" + data + b"\0":
            h ^= b
            h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def nameless(text: str) -> str:
    """Shell output to keep in the repo: without the home folder's path or the user's name."""
    home = Path.home()
    text = text.replace(str(home), "~")
    return re.sub(rf"\b{re.escape(home.name)}\b", "user", text) if len(home.name) > 2 else text


def capture_attempt(dest, root, main, digest, source="workbench"):
    """Keep a design that built with an error or refusal: its .weave files as built, its
    digest and meta.tsv, in dest/<hash>/ (once per distinct design). `ploceus cluster` and
    `ploceus dashboard` read the folder; `ploceus` classifies it there (record.tsv).
    Returns the attempt's folder, or None when it was already kept or nothing could be."""
    named = []
    for f in files(root):
        if f.suffix == ".weave":
            data = (root / f).read_bytes()
            if len(data) <= MAX_FILE:
                named.append((f.as_posix(), data))
    if not named:
        return None
    at = Path(dest) / attempt_hash(named)
    if (at / "meta.tsv").exists():
        return None
    try:
        for name, data in named:
            (at / name).parent.mkdir(parents=True, exist_ok=True)
            (at / name).write_bytes(data)
        (at / "digest.txt").write_text(nameless(digest))
        # Written last: an attempt with meta.tsv is complete.
        (at / "meta.tsv").write_text(f"main\t{main}\nsource\t{source}\nwhen\t{time.strftime('%Y-%m-%d')}\n")
    except OSError:
        return None
    return at


# ------------------------------------------------------------ pure-stdlib PNG resize


def _paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def _decode_png_rgb(data):
    """Decode non-interlaced 8-bit RGB/RGBA PNGs using stdlib only; return (w, h, rgb_rows) or None."""
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        return None
    pos, idat = 8, bytearray()
    w = h = depth = ctype = interlace = 0
    while pos + 8 <= len(data):
        length = struct.unpack(">I", data[pos:pos + 4])[0]
        kind = data[pos + 4:pos + 8]
        chunk = data[pos + 8:pos + 8 + length]
        pos += 12 + length
        if kind == b"IHDR":
            w, h, depth, ctype, _, _, interlace = struct.unpack(">IIBBBBB", chunk)
            if depth != 8 or ctype not in (2, 6) or interlace != 0:
                return None
        elif kind == b"IDAT":
            idat.extend(chunk)
        elif kind == b"IEND":
            break
    if w == 0 or h == 0:
        return None
    bpp = 3 if ctype == 2 else 4
    stride = w * bpp
    raw = zlib.decompress(bytes(idat))
    if len(raw) != h * (stride + 1):
        return None
    rows = []
    prev = bytearray(stride)
    idx = 0
    for _ in range(h):
        flt = raw[idx]
        idx += 1
        row = bytearray(raw[idx:idx + stride])
        idx += stride
        if flt == 1:
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 255
        elif flt == 2:
            for i in range(stride):
                row[i] = (row[i] + prev[i]) & 255
        elif flt == 3:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((a + prev[i]) >> 1)) & 255
        elif flt == 4:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                c = prev[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + _paeth(a, prev[i], c)) & 255
        elif flt != 0:
            return None
        prev = row
        if bpp == 4:
            # Drop alpha channel into packed RGB.
            rgb = bytearray(w * 3)
            rgb[0::3] = row[0::4]
            rgb[1::3] = row[1::4]
            rgb[2::3] = row[2::4]
            rows.append(rgb)
        else:
            rows.append(row)
    return w, h, rows


def _encode_png_rgb(w, h, rows):
    raw = bytearray()
    for row in rows:
        raw.append(0)
        raw.extend(row)

    def chunk(kind, payload):
        crc = zlib.crc32(kind + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + kind + payload + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + chunk(b"IEND", b"")


def fit_png(png, binary, max_dim=FREEHAND_MAX_DIM):
    """resize_png's result from `ploceus png-fit` (Rust: milliseconds instead of a few hundred);
    resize_png itself when the binary cannot, or the picture already fits (exit 2)."""
    try:
        r = subprocess.run([str(binary), "png-fit", str(max_dim[0]), str(max_dim[1])], input=png,
                           capture_output=True, timeout=20)
        if r.returncode == 0 and r.stdout.startswith(b"\x89PNG"):
            return r.stdout
        if r.returncode == 2:
            return resize_png(png, max_dim) if png.startswith(b"\x89PNG") and not _fits(png, max_dim) else png
    except (OSError, subprocess.TimeoutExpired):
        pass
    return resize_png(png, max_dim)


def _fits(png, max_dim):
    """True when the PNG's IHDR says it already fits max_dim (nothing to shrink)."""
    try:
        w, h = struct.unpack(">II", png[16:24])
    except struct.error:
        return False
    return min(1.0, max_dim[0] / w, max_dim[1] / h) >= 0.99


def resize_png(png, max_dim=FREEHAND_MAX_DIM):
    """Area-average downscale PNG bytes to fit max_dim (snapped to 28 px patches) using stdlib only."""
    if not max_dim:
        return png
    try:
        dec = _decode_png_rgb(png)
        if dec is None:
            return png
        w, h, rows = dec
        scale = min(1.0, max_dim[0] / w, max_dim[1] / h)
        if scale >= 0.99:
            return png
        nw = max(28, min(w, int(round(w * scale / 28)) * 28))
        nh = max(28, min(h, int(round(h * scale / 28)) * 28))
        sx, sy = w / nw, h / nh
        out = []
        for y in range(nh):
            y0 = int(y * sy)
            y1 = max(y0 + 1, min(h, int((y + 1) * sy + 0.9999)))
            src_rows = rows[y0:y1]
            dst = bytearray(nw * 3)
            for x in range(nw):
                x0 = int(x * sx)
                x1 = max(x0 + 1, min(w, int((x + 1) * sx + 0.9999)))
                r = g = b = 0
                cnt = (y1 - y0) * (x1 - x0)
                x0b, x1b = x0 * 3, x1 * 3
                for sr in src_rows:
                    r += sum(sr[x0b:x1b:3])
                    g += sum(sr[x0b + 1:x1b:3])
                    b += sum(sr[x0b + 2:x1b:3])
                o = x * 3
                dst[o] = r // cnt
                dst[o + 1] = g // cnt
                dst[o + 2] = b // cnt
            out.append(dst)
        return _encode_png_rgb(nw, nh, out)
    except Exception:
        return png


# ------------------------------------------------------------ diff-digest pruning


def _parse_parts(digest):
    parts, cur, buf = {}, None, []
    for line in digest.splitlines():
        m = re.match(r"^part\s+(\S+)", line)
        if m:
            if cur is not None:
                parts[cur] = "\n".join(buf)
            cur, buf = m.group(1), [line]
        elif cur is not None:
            if re.match(r"^(checks|note:|note\[|warning\[|error\[|untested:|partial:|problems|end: |built in )", line):
                parts[cur] = "\n".join(buf)
                cur, buf = None, []
            else:
                buf.append(line)
    if cur is not None:
        parts[cur] = "\n".join(buf)
    return parts


def compact_digest(digest, prev_parts):
    """Collapse unchanged part feature lists and repeated boilerplate notes after the first build.
    Never hides errors, warnings, checks, snaps, gaps, or changed parts."""
    cur_parts = _parse_parts(digest)
    if prev_parts is None:
        return digest, cur_parts
    out, in_part, skip = [], None, False
    for line in digest.splitlines():
        m = re.match(r"^part\s+(\S+)", line)
        if m:
            name = m.group(1)
            in_part = name
            if prev_parts.get(name) == cur_parts.get(name):
                out.append(line + "  [unchanged]")
                skip = True
            else:
                out.append(line)
                skip = False
            continue
        if in_part is not None:
            if re.match(r"^(checks|note:|note\[|warning\[|error\[|untested:|partial:|problems|end: |built in )", line):
                in_part, skip = None, False
            elif skip:
                continue
        # Notes read `note[N0100] checked: …` (older digests: `note: checked: …`).
        if re.match(r"^note(\[N\d+\]|:) (checked|bill of materials):", line) or line.startswith("Form (advisory)"):
            continue
        out.append(line)
    return "\n".join(out), cur_parts


PROBLEM = re.compile(r"^(error|warning)\[[EW]\d+\]")


def once(output):
    """A command that builds, tests and renders one design prints its problems each time: say each
    of them once. Only a problem already told word for word in this output is left out, and how
    many were is said where they stood."""
    out, told, skipped, lines, i = [], set(), 0, output.splitlines(), 0

    def flush():
        nonlocal skipped
        if skipped:
            out.append(f"({skipped} problem{'s' if skipped > 1 else ''} as above)")
            skipped = 0

    while i < len(lines):
        if not PROBLEM.match(lines[i]):
            flush()
            out.append(lines[i])
            i += 1
            continue
        end = i + 1
        while end < len(lines) and re.match(r"^\s+(\||-->|=|\^)", lines[end]):
            end += 1
        # (Its fix may be tried in one run and not in the next: the problem is the same.)
        if lines[i] in told:
            skipped += 1
        else:
            flush()
            told.add(lines[i])
            out += lines[i:end]
        i = end
    flush()
    return "\n".join(out) + ("\n" if output.endswith("\n") else "")


def extract_counts(output):
    """Return (errors, warnings, failed_checks, built_flag) from a ploceus digest."""
    m = re.search(r"built in [^\n]*?(\d+) errors?, (\d+) warnings?", output)
    # A build cut short by `tail` still ends with its counts.
    m = m or re.search(r"^end: (\d+) errors?, (\d+) warnings?", output, re.M)
    if not m:
        return 0, 0, 0, 0
    fails = len(re.findall(r"^\s*FAIL\b", output, re.M))
    return int(m.group(1)), int(m.group(2)), fails, 1


# Exit codes of a command the system killed.
KILLED = (-9, 128 + 9)


def limit_message(command, returncode, timed_out, output=""):
    """What to say when a call was killed by a limit (None when it was not): which limit, what was
    running, and what to do instead."""
    if timed_out:
        why = f"killed after {WALL_LIMIT} s (the per-call wall-clock limit)"
    elif returncode and re.search(r"memory allocation of \d+ bytes failed|MemoryError|Cannot allocate memory|std::bad_alloc", output or ""):
        why = f"ran out of memory (exit {returncode}): the per-call limit is {MEMORY_LIMIT_GB} GB"
    elif returncode in KILLED:
        why = f"killed by a limit (exit {returncode}): most likely it ran out of memory; the per-call limit is {MEMORY_LIMIT_GB} GB"
    else:
        return None
    running = " ".join(command.split())
    if len(running) > 160:
        running = running[:157] + "..."
    advice = "Split the work into shorter calls, one command per call."
    if re.search(r"\bploceus\s+(build|check)\b", command):
        advice = "Build in the foreground with one design per call: a build simulates nothing. What takes long is one feature or a pattern of very many: build that part alone."
    elif re.search(r"\bploceus\s+test\b", command):
        advice = "Test one check per call (`ploceus test design.weave 'safety_factor(arm)'`): each answer is kept, so the next call goes on from there."
    elif re.search(r"\bploceus\s+(sweep|optimize)\b", command):
        advice = "Sample fewer values per call (a coarser step, or fewer params), then refine around the best."
    bg = " Background jobs (`&`, `nohup`) do not outlive the call either." if re.search(r"(?<![&>|])&(?![&>])|\bnohup\b", command) else ""
    return f"Shell {why}; it was running: {running}. Output so far is below. {advice}{bg}"


# ------------------------------------------------------------ running commands


# What a command gets of our environment. Everything else (keys, tokens) stays out.
ENV_KEPT = ("PLOCEUS_SIMULATION", "HOME", "XDG_CACHE_HOME", "USER", "LOGNAME", "LANG", "LC_ALL", "LC_CTYPE", "TMPDIR", "TZ",
            "SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP")


# Where `ploceus` notes what it simulates, for the app to show. (Read here: the sidecar clears its
# environment before any command runs.)
RUNNING = os.environ.get("PLOCEUS_RUNNING")


@functools.lru_cache(maxsize=1)
def bash():
    """Bash on this computer, or None. On Windows, Git's: the `bash` on PATH there can be WSL's,
    which sees other paths."""
    if os.name != "nt":
        return shutil.which("bash")
    git = shutil.which("git")
    roots = [Path(git).resolve().parent.parent] if git else []
    roots += [Path(os.environ[k]) / d for k, d in (("ProgramFiles", "Git"), ("LOCALAPPDATA", "Programs/Git")) if os.environ.get(k)]
    return next((str(r / "bin" / "bash.exe") for r in roots if (r / "bin" / "bash.exe").is_file()), None)


NO_BASH = ("Ploceus's agent needs Bash, and none was found. "
           + ("Install Git for Windows, which includes it, and try again." if os.name == "nt" else "Install the `bash` package and try again."))


def shell_env(binary, docs=None):
    env = {k: os.environ[k] for k in ENV_KEPT if os.environ.get(k)}
    env["PATH"] = str(Path(binary).parent) + os.pathsep + os.environ.get("PATH", os.defpath)
    env.update({
        # A graphics driver's shared memory counts towards the limits below. The CPU draws the same frame.
        "PLOCEUS_RENDER": "cpu",
        # A helper started here would live on under one call's limits.
        "PLOCEUS_WARM": "off",
        # The working copy's folder is new each time: nothing worth remembering about it.
        "PLOCEUS_NO_HISTORY": "1",
        # What a script prints shows as it prints it, not when it ends.
        "PYTHONUNBUFFERED": "1",
    })
    if docs:
        env["PLOCEUS_DOCS"] = Path(docs).as_posix()
    if RUNNING:
        env["PLOCEUS_RUNNING"] = RUNNING
    return env


def limits():
    """Set in the child before the command starts (POSIX only)."""
    import resource
    for key, n in (("RLIMIT_FSIZE", 64 << 20), ("RLIMIT_NOFILE", 256), ("RLIMIT_AS", MEMORY_LIMIT_GB << 30)):
        try:
            resource.setrlimit(getattr(resource, key), (n, n))
        except (AttributeError, OSError, ValueError):
            pass  # macOS does not limit address space


def alive(p):
    """Whether anything of the command's process group still runs (POSIX only)."""
    p.poll()
    try:
        os.killpg(p.pid, 0)
        return True
    except (ProcessLookupError, PermissionError):
        return False


def run_command(command, cwd, env, log, stopped=lambda: False):
    """Run `command` in Bash with its output in `log`: (exit code, whether it ran out of time).
    It ends early, with no exit code, once `stopped()`. Whatever it left running is stopped too."""
    own = {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP} if os.name == "nt" else {"start_new_session": True, "preexec_fn": limits}
    p = subprocess.Popen([bash(), "--noprofile", "--norc", "-c", command], cwd=cwd, env=env,
                         stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT, **own)
    end = time.monotonic() + WALL_LIMIT
    try:
        while True:
            try:
                return p.wait(max(0, min(0.1, end - time.monotonic()))), False
            except subprocess.TimeoutExpired:
                if stopped():
                    return None, False
                if time.monotonic() >= end:
                    return None, True
    finally:
        if os.name == "nt":
            if p.poll() is None:
                subprocess.run(["taskkill", "/T", "/F", "/PID", str(p.pid)], capture_output=True)
        else:
            try:
                # Out of time: a build still running says what it knows when asked to end. (Only
                # the build is asked: what reads its output through a pipe has to stay.)
                if p.poll() is None and time.monotonic() >= end and shutil.which("pkill"):
                    asked = subprocess.run(["pkill", "-TERM", "-g", str(p.pid), "-x", "ploceus"], capture_output=True).returncode == 0
                    last = time.monotonic() + (TELL if asked else 0)
                    while time.monotonic() < last and alive(p):
                        time.sleep(0.05)
                os.killpg(p.pid, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                pass
        p.wait()


# ------------------------------------------------------------ session & MCP bridge


class Session:
    def __init__(self, binary, cwd, state, file=None, docs=None, capture=None, titles=False, home=None):
        self.binary = Path(binary).resolve()
        self.root = Path(cwd).resolve()
        self.state = Path(state).resolve()
        self.state.mkdir(mode=0o700, parents=True, exist_ok=True)
        self.file = file or "design.weave"
        self.docs = str(Path(docs).resolve()) if docs and Path(docs).is_dir() else None
        # Where every design built with an error or refusal is kept (None: not kept).
        self.capture = str(Path(capture).resolve()) if capture else None
        # Whether the agent says what each command is for.
        self.titles = titles
        # The agent's HOME, where it is not ours: `ploceus` keeps the answers of simulated checks
        # there, and `check` has to find those the agent's shell worked out.
        self.home = str(home) if home else None
        self.path = self.root / self.file
        self.cfg = self.state / "turn.json"
        self.receipt = self.state / "receipt.json"
        self.attachments = self.state / "attachments"
        self.mirror = self.state / "work"
        self.mirror.mkdir(exist_ok=True)
        # For test designs: other agents work at the same time, so not `/tmp`.
        (self.mirror / "scratch").mkdir(exist_ok=True)
        # The command that runs now and the file its output goes to, for `running`.
        self.now = self.state / "running.json"
        # When the user last stopped the agent, for `stopped`.
        self.halt = self.state / "stop.json"

    def stop(self):
        """End the shell command that runs now, and turn down those that wait behind it. The CLIs
        only stop listening to a call; its command would go on, and hold up the next one."""
        for _ in range(5):
            try:
                return save(self.halt, time.time())
            except OSError:  # Windows: the other process is reading it
                time.sleep(0.02)

    def stopped(self, since):
        """Whether the user stopped the agent after `since`."""
        try:
            return json.loads(self.halt.read_text()) >= since
        except (OSError, ValueError):
            return False

    def running(self, tail=4000):
        """The shell command that runs now and the end of its output so far, or None. (Another
        process runs it: the one `server` starts.)"""
        try:
            now = json.loads(self.now.read_text())
            with (self.state / now["log"]).open("rb") as log:
                size = log.seek(0, 2)
                log.seek(max(0, size - tail))
                output = log.read(tail)
        except (OSError, ValueError, KeyError):
            return None
        if size > tail:  # from the start of a line, or at least of a character
            output = output.partition(b"\n")[2] or output.lstrip(bytes(range(0x80, 0xC0)))
        # (A character may be half written.)
        return now["command"], codecs.getincrementaldecoder("utf-8")("replace").decode(output)

    def server(self):
        args = ["-I", str(Path(__file__).resolve()), str(self.binary), str(self.root), str(self.state), self.file]
        if self.docs:
            args += ["--docs", self.docs]
        if self.capture:
            args += ["--capture", self.capture]
        if self.titles:
            args += ["--titles"]
        # (Claude Code gives up on a call that has been silent for half an hour unless told to wait
        # longer: a long solve is ended by our own limit, which says what it found.)
        said = {"command": sys.executable, "args": args, "timeout": (WALL_LIMIT + 60) * 1000}
        if os.environ.get("PLOCEUS_SIMULATION"):
            said["env"] = {"PLOCEUS_SIMULATION": os.environ["PLOCEUS_SIMULATION"]}
        return said

    def start(self, request, attachments=None):
        save(self.cfg, {"initial": revision(self.root), "file": self.file})
        save(self.receipt, {})
        if not attachments:
            return request
        # Copies, so the agent never works on the sender's own files. Each gets a folder of its
        # own, so files of the same name stay apart.
        self.attachments.mkdir(exist_ok=True)
        blocks = [text(request)] if request.strip() else []
        for item in attachments:
            name = Path(item["name"]).name
            if name in ("", ".", ".."):
                raise ValueError("Invalid attachment name")
            folder = Path(tempfile.mkdtemp(dir=self.attachments, prefix="file-"))
            shutil.copyfile(item["path"], folder / name)
            path = (folder / name).as_posix()
            blocks.append(text(f"Attached file {json.dumps(path, ensure_ascii=False)}"))
            if item.get("note"):
                blocks.append(text(item["note"]))
            if item.get("preview"):
                blocks.append(image(Path(item["preview"]).read_bytes()))
        return blocks

    def imports(self):
        """Whether parts of the design are the user's own, brought in from CAD files."""
        lines = (line.split("//")[0] for line in self.path.read_text(errors="replace").splitlines())
        parts, bought = [], False
        for line in lines:
            if re.match(r"\s*part\s", line):
                bought = bool(re.search(r"\b(bought|reference)\b", line.split('"')[0]))
            if re.search(r"\bimport\s*\(", line):
                parts.append(not bought)
        return any(parts)

    def check(self):
        """Lightweight universal clean-gate: zero cost when clean, one nudge on errors/warnings/failed checks."""
        if not self.cfg.exists():
            return []
        cfg = json.loads(self.cfg.read_text())
        now = revision(self.root)
        if now == cfg["initial"]:
            return []
        if not self.path.is_file():
            return [text(f"No {self.file} to verify. If creating a model, finish the requested file.")]
        try:
            r = subprocess.run([self.binary, "build", self.file, "--json"], cwd=self.root,
                               env={**os.environ, "HOME": self.home} if self.home else None, text=True, capture_output=True, timeout=120)
        except subprocess.TimeoutExpired:
            save(self.receipt, {"revision": now, "clean": False})
            return [text(f"{self.file} took over 120 s to build, so it was not verified. Make the build faster "
                         "(fewer or simpler repeated features) and verify before finishing.")]
        try:
            data = json.loads(r.stdout)
        except json.JSONDecodeError:
            return [text(f"{self.file} did not build cleanly. Fix and verify before finishing.\n{(r.stdout + r.stderr)[-2000:]}")]
        errs = data.get("errors", 0)
        warns = data.get("warnings", 0)
        parts = [p for p in data.get("parts", []) if not p.get("reference") and not p.get("bought")]
        failed = [c.get("text", "") for c in data.get("checks", []) if c.get("pass") is False]
        # (A simulated check nobody ran says nothing yet: it may fail.)
        # (With simulation switched off nobody can run it.)
        waits = [c.get("text", "") for c in data.get("checks", []) if c.get("waits") and os.environ.get("PLOCEUS_SIMULATION") != "off"]
        # (One that ran and has no answer, `not proven` too, is no pass. How it looks is for the person to say.)
        # (Nor is an estimate, but there is nothing more to find out about it.)
        unsure = [c.get("text", "") for c in data.get("checks", [])
                  if c.get("pass") is None and not c.get("estimate") and not c.get("waits") and not c.get("text", "").startswith("looks(")]
        codes = [d.get("code", "") for d in data.get("diags", [])]
        if errs == 0 and warns == 0 and parts and not failed and waits:
            save(self.receipt, {"revision": now, "clean": False})
            return [text(f"{len(waits)} simulated check{'s' if len(waits) > 1 else ''} of {self.file} not run since the last change "
                         f"({'; '.join(waits[:4])}{'; …' if len(waits) > 4 else ''}). Run `ploceus test {self.file}` before finishing, and fix what fails.")]
        if errs == 0 and warns == 0 and parts and not failed and unsure:
            save(self.receipt, {"revision": now, "clean": False})
            return [text(f"{len(unsure)} check{'s' if len(unsure) > 1 else ''} of {self.file} ran and {'have' if len(unsure) > 1 else 'has'} no answer "
                         f"({'; '.join(unsure[:4])}{'; …' if len(unsure) > 4 else ''}): that is no pass. `ploceus test {self.file}` says why. Give the part "
                         "more room, or make simpler what could not be solved, without removing anything the request asked for. "
                         "If it stays so, say in your reply which checks are not proven.")]
        if errs == 0 and warns == 0 and parts and not failed:
            save(self.receipt, {"revision": now, "clean": True})
            return []
        save(self.receipt, {"revision": now, "clean": False})
        found = f"{self.file} has {errs} errors, {warns} warnings, {len(failed)} failed checks ({codes}). "
        if self.imports():
            return [text(
                f"{found}Fix what your own lines cause: a missing material, a wrong axis, range or place. The imported parts' shapes "
                "are the user's own: do not cut, trim, fill or redraw one to clear a warning, and do not `accept` it, unless the user "
                "asked for that change. If an imported shape causes a warning (a thin wall, parts that run into each other), leave both "
                "as they are and tell the user in your reply, with the numbers. Then build again to verify before finishing."
            )]
        return [text(
            f"{found}"
            "Fix them without removing anything the request asked for. If a warning cannot be cleared without "
            "breaking a requirement, accept it with the reason (`accept W0752 part.feature \"why\"`) and say so in "
            "your reply. Then build again to verify before finishing."
        )]


class Bridge:
    def __init__(self, session):
        self.s = session
        self.prev_parts = None
        self.t0 = time.monotonic()
        self.calls = 0
        self.builds = 0
        self.last_err = 0
        self.last_warn = 0
        self.last_stale = False
        self.closed = False  # the CLI has gone: nobody waits for an answer
        self.made: dict[Path, bytes] = {}  # the design files this shell added, as it left them

    def _meter(self):
        elapsed = time.monotonic() - self.t0
        note = " (of an earlier build: the last one printed no result)" if self.last_stale else ""
        return text(f"[meter: call {self.calls} | {elapsed:.1f}s elapsed | {self.builds} builds | last build: {self.last_err} err, {self.last_warn} warn{note}]")

    @contextlib.contextmanager
    def log(self, command):
        """The file for a command's output, which `Session.running` can read meanwhile. (A file of
        its own for each call, so one call's output is never taken for another's. Windows refuses
        to replace or remove a file while it is read: then the output is not shown live.)"""
        path = self.s.state / f"output-{self.calls}.log"
        try:
            with path.open("w+b") as f:
                with contextlib.suppress(OSError):
                    save(self.s.now, {"command": command, "log": path.name})
                yield f
        finally:
            for p in (self.s.now, path):
                with contextlib.suppress(OSError):
                    p.unlink()

    def shell(self, args, arrived=None):
        s = self.s
        since = arrived or time.time()

        def stopped():
            return self.closed or s.stopped(since)

        if stopped():
            raise ValueError("The user stopped this before it ran.")
        if bash() is None:
            raise ValueError(NO_BASH)
        # Refresh mirror from project so scripts cannot write through stale symlinks.
        src = set(files(s.root))
        for f in set(files(s.mirror)) - src:
            (s.mirror / f).unlink()
        original = {}
        for f in src:
            target = s.mirror / f
            if target.resolve() != target or target.is_symlink():
                raise ValueError("Symlinks are not supported in the design mirror")
            target.parent.mkdir(parents=True, exist_ok=True)
            if target.exists():
                target.unlink()
            shutil.copyfile(s.root / f, target)
            if f.suffix == ".weave":
                original[f] = target.read_bytes()

        copy_refs(s.root, s.mirror)
        (s.mirror / "scratch").mkdir(exist_ok=True)  # (a command may have removed it)
        self.calls += 1
        began = time.time()
        with self.log(args["command"]) as log:
            returncode, timed_out = run_command(args["command"], s.mirror, shell_env(s.binary, s.docs), log, stopped)
            log.seek(0, 2)
            size = log.tell()
            # A build says what matters last; a guide being read starts with it, so what is cut
            # there is the end, and where to read on is said.
            building = re.search(r"\bploceus\s+build\b", args["command"]) is not None
            limit = 20000 if building else 36000
            log.seek(max(0, size - limit) if building else 0)
            output = log.read(limit).decode(errors="replace")

        errs, warns, _, built = extract_counts(output)
        if built and errs and s.capture:
            # An intermediate attempt that refused: kept, not only the final design.
            capture_attempt(s.capture, s.mirror, s.file, output)
        if built:
            self.builds += 1
            self.last_err = errs
            self.last_warn = warns
            self.last_stale = False
            m_pos = re.search(r"^(?:[^\n]+\n)?built in [^\n]*", output, re.M)
            if m_pos:
                pruned, cur_parts = compact_digest(output[m_pos.start():], self.prev_parts)
                self.prev_parts = cur_parts
                output = output[:m_pos.start()] + pruned
        elif re.search(r"\bploceus\s+build\b", args.get("command", "")):
            self.last_stale = True

        output = once(output)
        killed = limit_message(args.get("command", ""), returncode, timed_out, output)
        if returncode is None and not timed_out:
            killed = "The user stopped this command. Output so far is below."
        # (Each `ploceus` command ends so where a check fails, though all it was to do is done.)
        why = " (a check fails)" if returncode == 1 and re.search(r"^\s*FAIL ", output, re.M) else ""
        head = killed if killed else f"Shell exit {returncode}{why}"
        if size > limit and building:
            output = "…truncated…\n" + output
        elif size > limit:
            output += f"\n…cut here: {size - limit} more bytes. Read on with `sed -n`, or grep for what you need."
        content = [text(head + "\n" + output)]

        # A design file this shell added and has now removed goes from the design too, unless
        # someone changed it since. (The user's own files are never removed.)
        for f in [f for f in self.made if f in original and not (s.mirror / f).exists()]:
            kept = self.made.pop(f)
            if f != Path(s.file) and (s.root / f).is_file() and (s.root / f).read_bytes() == kept:
                (s.root / f).unlink()

        changes = []
        for f in files(s.mirror):
            if f.suffix != ".weave":
                continue
            source = s.mirror / f
            if source.stat().st_size > MAX_FILE:
                raise ValueError(f"{f} exceeds 8 MiB")
            data = source.read_bytes()
            if original.get(f) == data:
                continue
            target = s.root / f
            if target.resolve() != target or target.is_symlink() or (target.read_bytes() if target.exists() else None) != original.get(f):
                raise ValueError(f"{f} changed outside shell. Re-read it first.")
            changes.append((target, data))
            if f not in original or f in self.made:
                self.made[f] = data
        for path, data in changes:
            path.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as tmp:
                tmp.write(data)
            Path(tmp.name).replace(path)
        if changes:
            content.append(text("Saved " + ", ".join(str(path.relative_to(s.root)) for path, _ in changes)))

        if args.get("image"):
            raw_img = args["image"]
            img_list = [raw_img] if isinstance(raw_img, str) else list(raw_img)
            for rel in img_list[:3]:
                path = (s.mirror / rel).resolve()
                if not path.is_relative_to(s.mirror) or not path.is_file() or path.stat().st_size > MAX_IMAGE:
                    why = ("over the size limit" if path.is_file() and path.is_relative_to(s.mirror)
                           else "was not drawn: the command stopped before it (see the output above)" if returncode
                           else "is not there: this command wrote no such file")
                    content.append(text(f"({rel} {why})"))
                    continue
                # Drawn by an earlier call although this one was to draw it: it shows the design before.
                if path.stat().st_mtime < began - 1 and re.search(r"\bploceus\s+render\b|--look\b", args["command"]) and path.name in args["command"]:
                    content.append(text(f"({rel} was not drawn by this command, which says why above: the file is an earlier picture)"))
                    continue
                png = path.read_bytes()
                if not png.startswith(b"\x89PNG\r\n\x1a\n"):
                    content.append(text(f"(not a PNG: {rel})"))
                    continue
                content.append(image(png if args.get("full_res") else fit_png(png, s.binary)))

        content.append(self._meter())
        return content

    def handle(self, req, arrived=None):
        if "id" not in req:
            return None
        method = req["method"]
        if method == "initialize":
            pv = (req.get("params") or {}).get("protocolVersion") or "2025-06-18"
            return {
                "jsonrpc": "2.0", "id": req["id"],
                "result": {
                    "protocolVersion": pv,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "ploceus", "version": "0.3"},
                },
            }
        if method == "tools/list":
            return {"jsonrpc": "2.0", "id": req["id"], "result": {"tools": [shell_tool(self.s.titles)]}}
        if method == "tools/call":
            call = req["params"]
            try:
                if call["name"] != "shell":
                    raise ValueError(f"Unknown tool: {call['name']}")
                result = {"content": self.shell(call.get("arguments", {}), arrived)}
            except Exception as e:
                result = {"content": [text(str(e))], "isError": True}
            return {"jsonrpc": "2.0", "id": req["id"], "result": result}
        if method == "ping":
            return {"jsonrpc": "2.0", "id": req["id"], "result": {}}
        return {"jsonrpc": "2.0", "id": req["id"], "error": {"code": -32601, "message": f"no method {method}"}}


if __name__ == "__main__":
    argv = sys.argv[1:]
    docs = None
    capture = None
    titles = False
    pos = []
    i = 0
    while i < len(argv):
        if argv[i] == "--docs" and i + 1 < len(argv):
            docs = argv[i + 1]
            i += 2
        elif argv[i] == "--capture" and i + 1 < len(argv):
            capture = argv[i + 1]
            i += 2
        elif argv[i] == "--titles":
            titles = True
            i += 1
        else:
            pos.append(argv[i])
            i += 1
    bridge = Bridge(Session(*pos, docs=docs, capture=capture, titles=titles))
    # Read on while a command runs, to know when each call came and when the CLI goes away.
    lines = queue.SimpleQueue()

    def read():
        for line in sys.stdin:
            lines.put((line, time.time()))
        bridge.closed = True
        lines.put(None)

    threading.Thread(target=read, daemon=True).start()
    while got := lines.get():
        response = bridge.handle(json.loads(got[0]), got[1])
        if response:
            print(json.dumps(response), flush=True)
