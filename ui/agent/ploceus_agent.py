#!/usr/bin/env python3
"""Ploceus's agent sidecar: Claude, through the Claude Agent SDK, talking to the app in JSON lines.

The app starts one of these per chat and talks to it over stdin/stdout, one JSON object per line.
The agent is set up as agent-eval/run.py sets it up for the tests: the kit's system prompt
(agent-eval/kit/system.md) and skills (agent-eval/kit/skills/), the `ploceus mcp` build tool, the
same tools and permissions, and the design's folder as its working directory.

App -> sidecar
    {"type": "user", "text": "...", "uuid": "...", "cwd": "/design/folder", "file": "design.weave",
     "model": "sonnet", "effort": "medium", "resume": null, "attachments": [{"name": "...", "path": "...", "preview": null}]}
        A message. The first one (or one after the settings changed) connects; one sent while
        the agent works steers it (Claude Code takes it in at the next step, or runs it next).
    {"type": "interrupt"}      stop the turn
    {"type": "check", "cwd": "..."}   connect, report what the agent has, disconnect (no model call)
    {"type": "models"}         which model each alias is now (no model call)
    {"type": "quit"}           disconnect and exit (closing stdin does the same)

Sidecar -> app
    {"type": "hello", "sdk": "0.2.200", "cli": "2.1.353"}        it started and the SDK imports
    {"type": "status", "state": "connecting" | "ready"}
    {"type": "session", "session_id": "...", "model": "..."}       the CLI's session (for resume)
    {"type": "taken", "uuids": [...]}                               messages the agent has taken in
    {"type": "text_delta", "text": "..."} / {"type": "text", "text": "..."}       reply text: live
        pieces, then the whole block (which replaces the pieces)
    {"type": "thinking_delta", "text": "..."} / {"type": "thinking", "text": "..."}
    {"type": "tool_use", "id": "...", "name": "Write", "input": {...}}
    {"type": "tool_result", "id": "...", "is_error": false, "text": "...", "images": 1}
    {"type": "built", "file": "/abs/design.weave"}                 a shell call saved this file, which built it
    {"type": "wrote", "file": "/abs/design.weave"}                 (sent just before it) the file changed
    {"type": "result", "subtype": "success", "is_error": false, "text": "...", "cost_usd": 0.01,
     "models": ["claude-sonnet-5-5"], "duration_ms": 1234, "num_turns": 3, "session_id": "...",
     "terminal_reason": "completed",
     "idle": true, "time": "3:58 PM"}                               a turn ended (idle: none queued)
    {"type": "models", "models": [{"alias": "sonnet", "id": "claude-sonnet-5-5"}, ...]}
    {"type": "resume_lost", "session_id": "..."}                  Claude no longer has that session:
        this one starts afresh
    {"type": "check", "skills": [...], "mcp": {...}, "token_source": "..."}   the answer to check
    {"type": "error", "kind": "...", "message": "..."}              in plain words, for the user

Other models (`"model": "openrouter:openai/gpt-6.2-sol"`) go through OpenRouter's
Anthropic-compatible endpoint, with the key in OPENROUTER_API_KEY or
~/.config/ploceus-build/openrouter-key. That connection gets only the OpenRouter key: the Claude
login is left out of its environment. OpenRouter guarantees this endpoint only for Claude, so
another model may handle the tools badly. Costs are worked out from OpenRouter's prices.

Auth: the user's Claude login, as the claude CLI finds it; or CLAUDE_CODE_OAUTH_TOKEN /
ANTHROPIC_API_KEY in the environment; or a token in ~/.config/ploceus-eval/oauth-token (what
agent-eval/run.py uses). Tokens are passed to the CLI in its environment and never printed.

Usage: ploceus_agent.py --ploceus /path/to/ploceus --kit /path/to/agent-eval/kit --home /app/data/agent
"""

from __future__ import annotations

import argparse
import tempfile
import workbench
import asyncio
import json
import os
import shutil
import sys
import threading
import time
import uuid as uuidlib
from pathlib import Path
from typing import Any, Callable

TOKEN_FILE = Path(os.path.expanduser("~/.config/ploceus-eval/oauth-token"))
OPENROUTER = "openrouter:"
OPENROUTER_URL = "https://openrouter.ai/api"
OPENROUTER_KEY_FILE = Path(os.path.expanduser("~/.config/ploceus-build/openrouter-key"))
NO_OPENROUTER_KEY = (
    "This model runs through OpenRouter, and there's no OpenRouter key yet. Save your key in "
    "~/.config/ploceus-build/openrouter-key (one line, readable only by you), or set OPENROUTER_API_KEY "
    "before starting Ploceus, then send the message again."
)

# Freehand harness: single sandboxed `shell` tool, compact prompt with inline example,
# read-only /docs mount, diff-pruned digests, pure-stdlib 672x476 PNG downscaling,
# status meter, and one-shot clean-gate retry.
TOOLS: list[str] = []
ALLOWED = [workbench.SHELL]

# The app's own tools (ui/src/agent_tools.rs), served over HTTP on 127.0.0.1 when the app
# started this sidecar: the research browser, pictures and the canvas plan.
APP_SERVER = "app"
APP_TOOLS = ["web_search", "browser_open", "browser_read", "browser_action", "download",
             "view_image", "compare", "rectify", "plan_parts"]


def app_server(env: dict[str, str], bench, cwd: str, file: str | None):
    """The app's tool server for one connection, or None (run without the app, as in the tests).
    Its token goes only into the server's headers: it is taken out of the CLI's environment."""
    url, token = env.pop("PLOCEUS_TOOLS_URL", ""), env.pop("PLOCEUS_TOOLS_TOKEN", "")
    if not url or not token:
        return None
    return {
        "type": "http",
        "url": url,
        "headers": {
            "Authorization": f"Bearer {token}",
            "X-Ploceus-Design": str(Path(cwd).resolve()),
            "X-Ploceus-File": file or "design.weave",
            "X-Ploceus-Work": str(bench.mirror),
            "X-Ploceus-Attachments": str(bench.attachments),
            "X-Ploceus-Docs": bench.docs or "",
        },
    }
EFFORTS = {"low", "medium", "high", "xhigh", "max"}

NOT_SIGNED_IN = (
    "Ploceus can't reach Claude because you're not signed in. Sign in with the Claude CLI "
    "(`claude auth login`), or save a token from `claude setup-token` in "
    "~/.config/ploceus-eval/oauth-token, then send your message again."
)


# ------------------------------------------------------------------ output


class Out:
    """JSON lines to the app; one writer at a time."""

    def __init__(self, stream=None):
        self.stream = stream or sys.stdout
        self.lock = threading.Lock()

    def __call__(self, type_: str, /, **fields: Any) -> None:
        line = json.dumps({"type": type_, **fields}, ensure_ascii=False)
        with self.lock:
            self.stream.write(line + "\n")
            self.stream.flush()


# ------------------------------------------------------------------ setup


def clean_env() -> dict[str, str]:
    """The environment for the CLI: ours, minus what a Claude session that started the app put
    there (it would point the CLI at that session's own proxy or settings)."""
    env = dict(os.environ)
    hosted = "CLAUDECODE" in env or "CLAUDE_CODE_ENTRYPOINT" in env
    for k in list(env):
        if k in ("CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CONFIG_DIR"):
            continue
        if k == "CLAUDECODE" or k.startswith(("CLAUDE_CODE_", "CLAUDE_AGENT_SDK_", "CLAUDE_DESKTOP_", "CLAUDE_PREVIEW_")):
            del env[k]
        elif hosted and k in ("ANTHROPIC_BASE_URL", "CLAUDE_PID", "CLAUDE_EFFORT"):
            del env[k]
    return env


def auth_env(env: dict[str, str], token_file: Path = TOKEN_FILE) -> str:
    """Add the token file's token if nothing else signs in; say where sign-in comes from."""
    if env.get("CLAUDE_CODE_OAUTH_TOKEN"):
        return "env"
    if env.get("ANTHROPIC_API_KEY"):
        return "api_key"
    try:
        tok = token_file.read_text().strip()
    except OSError:
        tok = ""
    if tok:
        env["CLAUDE_CODE_OAUTH_TOKEN"] = tok
        return "token_file"
    return "login"


def openrouter_model(model: str | None) -> str | None:
    """The OpenRouter model id in `openrouter:<id>`; None for Claude's own models."""
    return model[len(OPENROUTER):] if model and model.startswith(OPENROUTER) else None


def openrouter_env(env: dict[str, str], model: str, key_file: Path = OPENROUTER_KEY_FILE) -> bool:
    """Point the CLI at OpenRouter for `model`: its key and nothing of the Claude login, every
    model slot (main, background, subagents) on this model. False, env untouched, with no key."""
    key = env.get("OPENROUTER_API_KEY") or ""
    if not key:
        try:
            key = key_file.read_text().strip()
        except OSError:
            key = ""
    if not key:
        return False
    for k in ("CLAUDE_CODE_OAUTH_TOKEN", "OPENROUTER_API_KEY"):
        env.pop(k, None)
    env.update({
        "ANTHROPIC_BASE_URL": OPENROUTER_URL,
        "ANTHROPIC_AUTH_TOKEN": key,
        "ANTHROPIC_API_KEY": "",
        "ANTHROPIC_MODEL": model,
        "ANTHROPIC_DEFAULT_OPUS_MODEL": model,
        "ANTHROPIC_DEFAULT_SONNET_MODEL": model,
        "ANTHROPIC_DEFAULT_HAIKU_MODEL": model,
        "ANTHROPIC_SMALL_FAST_MODEL": model,
        "CLAUDE_CODE_SUBAGENT_MODEL": model,
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1",
    })
    return True


def openrouter_prices() -> dict[str, dict]:
    """OpenRouter's prices per token by model id (its public model list; no key needed)."""
    import urllib.request
    with urllib.request.urlopen("https://openrouter.ai/api/v1/models", timeout=15) as r:
        data = json.load(r).get("data") or []
    return {m["id"]: m.get("pricing") or {} for m in data if m.get("id")}


def openrouter_cost(usage: dict, price: dict) -> float:
    """What a model's token counts cost at OpenRouter's prices (cache reads and writes at their
    own price where it lists one, else the input price)."""
    def p(k: str, fallback: str = "prompt") -> float:
        try:
            return float(price.get(k) or price.get(fallback) or 0)
        except (TypeError, ValueError):
            return 0.0
    return (usage.get("inputTokens", 0) * p("prompt") + usage.get("outputTokens", 0) * p("completion")
            + usage.get("cacheReadInputTokens", 0) * p("input_cache_read")
            + usage.get("cacheCreationInputTokens", 0) * p("input_cache_write"))


def link(src: Path, dst: Path) -> None:
    """Point dst at src (a symlink; a copy where links are not allowed)."""
    if dst.is_symlink() or dst.exists():
        if dst.is_symlink() and Path(os.readlink(dst)) == src:
            return
        if dst.is_dir() and not dst.is_symlink():
            shutil.rmtree(dst)
        else:
            dst.unlink()
    dst.parent.mkdir(parents=True, exist_ok=True)
    try:
        dst.symlink_to(src, target_is_directory=src.is_dir())
    except OSError:
        if src.is_dir():
            shutil.copytree(src, dst)
        else:
            shutil.copy2(src, dst)


class Kit:
    """What the agent gets from the kit: the Freehand system prompt, topic docs mounted read-only
    at `/docs` inside the sandbox, and `bin/ploceus` first on PATH."""

    def __init__(self, kit: Path, ploceus: Path, home: Path):
        self.kit, self.ploceus, self.home = kit, ploceus, home
        self.system = (kit / "system_freehand.md").read_text()
        self.docs = kit / "skills"
        # The topic docs' names (what `check` reports as the agent's skills).
        self.skills = sorted(p.name for p in self.docs.iterdir() if p.is_dir()) if self.docs.is_dir() else []
        self.bin = home / "bin"

    def stage(self) -> None:
        link(self.ploceus, self.bin / ("ploceus.exe" if os.name == "nt" else "ploceus"))


APP_PROMPT = """

# Browser and pictures

Besides the shell you have a web browser (web_search, browser_open, browser_read, browser_action,
download) and picture tools (view_image, compare, rectify), and plan_parts to show your plan on the
canvas. Look up the real sizes of anything a design must fit (a board, a phone, a connector, a
standard part) from its datasheet or product page instead of remembering them, and say where each
size came from. download keeps files in refs/, which the shell sees. Measure from pictures with
view_image (grid), make photos true-scale with rectify, and check the design against a drawing or
photo with compare.
"""


def system_prompt(kit: Kit, file: str | None, app: bool = False) -> str:
    """The kit's system prompt, plus the app's tools when they are there, plus which file the user
    has open when it is not design.weave."""
    text = kit.system + (APP_PROMPT if app else "")
    if file and file != "design.weave":
        return text + f"\n\n# This design\n\nThe user has `{file}` open: it is the design file here.\n"
    return text


def options(kit: Kit, cfg: dict, env: dict[str, str], stderr: Callable[[str], None] | None = None):
    from claude_agent_sdk import ClaudeAgentOptions

    if not workbench.available(str(kit.ploceus)):
        raise RuntimeError(workbench.unavailable_reason())
    env = dict(env)
    env["PATH"] = str(kit.bin) + os.pathsep + env.get("PATH", "")
    env.update({
        "DISABLE_AUTOUPDATER": "1",
        "DISABLE_TELEMETRY": "1",
        "DISABLE_ERROR_REPORTING": "1",
        "CLAUDE_CODE_DISABLE_BUNDLED_SKILLS": "1",
    })
    effort = cfg.get("effort") or "medium"
    cfg["sandbox"] = tempfile.TemporaryDirectory(prefix="ploceus-workbench-")
    cfg["bench"] = workbench.Session(kit.ploceus, cfg["cwd"], cfg["sandbox"].name, cfg.get("file"), docs=kit.docs)
    servers = {"ploceus": cfg["bench"].server()}
    allowed = list(ALLOWED)
    app = app_server(env, cfg["bench"], cfg["cwd"], cfg.get("file"))
    if app:
        servers[APP_SERVER] = app
        allowed += [f"mcp__{APP_SERVER}__{t}" for t in APP_TOOLS]
    return ClaudeAgentOptions(
        system_prompt=system_prompt(kit, cfg.get("file"), bool(app)),
        tools=list(TOOLS),
        allowed_tools=allowed,
        permission_mode="dontAsk",
        mcp_servers=servers,
        strict_mcp_config=True,
        setting_sources=["project"],
        cwd=cfg["cwd"],
        model=openrouter_model(cfg.get("model")) or cfg.get("model") or "sonnet",
        effort=effort if effort in EFFORTS else "medium",
        resume=cfg.get("resume") or None,
        include_partial_messages=True,
        # Summaries of the model's reasoning, as the tests record them.
        settings=json.dumps({"showThinkingSummaries": True}),
        env=env,
        stderr=stderr,
        client_app="ploceus-build",
    )


# ------------------------------------------------------------------ the session


def result_text(content: Any) -> tuple[str, int]:
    """A tool result's text, and how many images it held (those stay out of the app's stream)."""
    if content is None:
        return "", 0
    if isinstance(content, str):
        return content, 0
    texts, images = [], 0
    for c in content:
        if isinstance(c, dict) and c.get("type") == "text":
            texts.append(c.get("text", ""))
        elif isinstance(c, dict) and c.get("type") == "image":
            images += 1
    return "\n".join(texts), images


class Agent:
    """One chat: a ClaudeSDKClient, connected on the first message, and the pump that turns its
    messages into lines for the app."""

    def __init__(self, kit: Kit, out: Out, make_client: Callable[[Any], Any] | None = None,
                 env: dict[str, str] | None = None, token_file: Path = TOKEN_FILE,
                 session_exists: Callable[[str, str], bool] | None = None,
                 openrouter_key_file: Path = OPENROUTER_KEY_FILE, prices: Callable[[], dict] | None = None):
        self.kit, self.out = kit, out
        self.make_client = make_client or default_client
        self.session_exists = session_exists or default_session_exists
        self.base_env = clean_env() if env is None else dict(env)
        self.token_file = token_file
        self.openrouter_key_file = openrouter_key_file
        self.fetch_prices = prices or openrouter_prices
        self.prices: dict[str, dict] | None = None
        self.client = None
        self.cfg: dict = {}
        self.session_id: str | None = None
        self.pump_task: asyncio.Task | None = None
        self.pending: list[str] = []  # messages sent and not yet answered by a result
        self.retry = self.stopped = False
        self.warning = ""
        self.taken: set[str] = set()
        self.tools: dict[str, tuple[str, dict]] = {}
        self.stderr_tail: list[str] = []
        self.auth = "login"
        self.cost_seen: float = 0.0
        self.model_seen: dict[str, float] = {}
        self.model_seen_any = False

    # -------------------------------------------------- commands

    async def handle(self, msg: dict) -> bool:
        """Do one command; False to stop."""
        kind = msg.get("type")
        if kind == "user":
            await self.user(msg)
        elif kind == "check":
            await self.check(msg)
        elif kind == "models":
            await self.models(msg)
        elif kind == "interrupt":
            if self.client is not None and self.pending:
                try:
                    self.stopped = True
                    await self.client.interrupt()
                except Exception as e:  # the turn may have just ended
                    self.out("error", kind="interrupt", message=f"Couldn't stop the agent: {e}")
        elif kind == "quit":
            return False
        else:
            self.out("error", kind="protocol", message=f"unknown command {kind!r}")
        return True

    def wants_reconnect(self, msg: dict) -> bool:
        """The folder, file or effort changed, or the model moved to or from OpenRouter (another
        endpoint); a Claude model can change on a live session."""
        if any(msg.get(k) is not None and msg.get(k) != self.cfg.get(k) for k in ("cwd", "file", "effort")):
            return True
        new, old = msg.get("model"), self.cfg.get("model")
        return bool(new) and new != old and (openrouter_model(new) is not None or openrouter_model(old) is not None)

    async def user(self, msg: dict) -> None:
        text = msg.get("text") or ""
        mid = msg.get("uuid") or str(uuidlib.uuid4())
        busy = bool(self.pending)
        if busy and msg.get("attachments"):
            self.out("error", kind="send", message="Attach files after the current turn finishes.")
            return
        if self.client is not None and not busy and self.wants_reconnect(msg):
            await self.disconnect()
        if self.client is None:
            cfg = {k: msg.get(k, self.cfg.get(k)) for k in ("cwd", "file", "model", "effort")}
            cfg["resume"] = msg.get("resume") or self.session_id
            if not cfg.get("cwd"):
                self.out("error", kind="protocol", message="no design folder (cwd) given")
                return
            if not await self.connect_resuming(cfg):
                return
        elif msg.get("model") and msg["model"] != self.cfg.get("model") and not self.wants_reconnect(msg):
            try:
                await self.client.set_model(msg["model"])
                self.cfg["model"] = msg["model"]
            except Exception as e:
                self.out("error", kind="model", message=f"Couldn't switch the model: {e}")
        self.pending.append(mid)
        frame = {"type": "user", "message": {"role": "user", "content": text}, "parent_tool_use_id": None, "uuid": mid}

        async def one():
            yield frame

        try:
            if not busy:
                self.retry = self.stopped = False
                self.warning = ""
                blocks = await asyncio.to_thread(self.cfg["bench"].start, text, msg.get("attachments"))
                frame["message"]["content"] = workbench.message(blocks)
            await self.client.query(one(), session_id=self.session_id or "default")
        except Exception as e:
            self.pending.remove(mid)
            self.out("error", kind="send", message=self.plain(f"Couldn't send the message: {e}"))

    async def connect_resuming(self, cfg: dict) -> bool:
        """Connect, resuming the session asked for if Claude still has it; else start a new one
        and say so (the app tells the user the agent no longer remembers the chat)."""
        sid = cfg.get("resume")
        if sid and not self.session_exists(sid, cfg["cwd"]):
            self.out("resume_lost", session_id=sid)
            cfg["resume"], self.session_id = None, None
            sid = None
        if await self.connect(cfg, quiet=bool(sid)):
            return True
        if not sid:
            return False
        # The CLI could not resume it after all: start afresh.
        self.out("resume_lost", session_id=sid)
        cfg["resume"], self.session_id = None, None
        return await self.connect(cfg)

    async def check(self, msg: dict) -> None:
        """Connect as for a message and report what the agent would have (skills, the build tool,
        where sign-in comes from), then disconnect. No request goes to the model."""
        cfg = {"cwd": msg.get("cwd"), "file": msg.get("file"), "model": msg.get("model") or "sonnet", "effort": msg.get("effort") or "low", "resume": None}
        if not cfg["cwd"]:
            self.out("error", kind="protocol", message="no design folder (cwd) given")
            return
        if not await self.connect(cfg):
            return
        info = {}
        try:
            info = await self.client.get_server_info() or {}
        except Exception:
            pass
        mcp: dict = {}
        for _ in range(40):
            try:
                st = await self.client.get_mcp_status()
            except Exception:
                break
            servers = st.get("mcpServers", []) if isinstance(st, dict) else []
            mcp = {x.get("name"): {"status": x.get("status"), "tools": [t.get("name") for t in x.get("tools") or []]} for x in servers}
            if all(v["status"] != "pending" for v in mcp.values()):
                break
            await asyncio.sleep(0.25)
        skills = [c.get("name") for c in info.get("commands", []) if c.get("name") in self.kit.skills]
        self.out("check", skills=skills, mcp=mcp, token_source=(info.get("account") or {}).get("tokenSource"), auth=self.auth,
                 ploceus=str(self.kit.ploceus), kit=str(self.kit.kit))
        await self.disconnect()

    async def models(self, msg: dict) -> None:
        """Which model each alias resolves to now, as the CLI lists them (no model call). Sent
        once when the app starts a sidecar, to label its picker. Skipped while connected."""
        if self.client is not None:
            return
        cwd = msg.get("cwd") or str(self.kit.home)
        env = dict(self.base_env)
        auth_env(env, self.token_file)
        config = {}
        try:
            self.kit.stage()
            Path(cwd).mkdir(parents=True, exist_ok=True)
            config = {"cwd": cwd, "model": "sonnet", "effort": "low"}
            client = self.make_client(options(self.kit, config, env, self.on_stderr))
            await client.connect()
            try:
                info = await client.get_server_info() or {}
            finally:
                await client.disconnect()
        except Exception:
            return  # the picker keeps its plain names
        finally:
            if "sandbox" in config:
                config["sandbox"].cleanup()
        found = [{"alias": x.get("value"), "id": x.get("resolvedModel")} for x in info.get("models") or [] if x.get("value") and x.get("resolvedModel")]
        self.out("models", models=found)

    async def connect(self, cfg: dict, quiet: bool = False) -> bool:
        self.out("status", state="connecting")
        env = dict(self.base_env)
        orm = openrouter_model(cfg.get("model"))
        if orm is not None:
            if not openrouter_env(env, orm, self.openrouter_key_file):
                self.out("error", kind="no_openrouter_key", message=NO_OPENROUTER_KEY)
                return False
            self.auth = "openrouter"
            if self.prices is None:
                try:
                    self.prices = await asyncio.to_thread(self.fetch_prices)
                except Exception:
                    self.prices = {}  # costs show as unknown
        else:
            self.auth = auth_env(env, self.token_file)
        self.stderr_tail = []
        try:
            self.kit.stage()
            Path(cfg["cwd"]).mkdir(parents=True, exist_ok=True)
            client = self.make_client(options(self.kit, cfg, env, self.on_stderr))
            await client.connect()
        except Exception as e:
            if "sandbox" in cfg:
                cfg["sandbox"].cleanup()
            if not quiet:
                self.out("error", kind="connect", message=self.plain(f"Couldn't start Claude: {e}"))
            return False
        # Not signed in shows before any request: the CLI finds no credentials.
        try:
            info = await client.get_server_info() or {}
        except Exception:
            info = {}
        acct = info.get("account") or {}
        if acct.get("tokenSource") == "none" and acct.get("apiProvider", "firstParty") == "firstParty" and self.auth == "login" \
                and not acct.get("apiKeySource"):
            self.out("error", kind="not_signed_in", message=NOT_SIGNED_IN)
            try:
                await client.disconnect()
            except Exception:
                pass
            cfg["sandbox"].cleanup()
            return False
        self.client, self.cfg = client, cfg
        self.cost_seen, self.model_seen, self.model_seen_any = 0.0, {}, False
        self.pump_task = asyncio.create_task(self.pump(client))
        self.out("status", state="ready")
        return True

    async def disconnect(self) -> None:
        client, self.client = self.client, None
        if client is not None:
            try:
                await client.disconnect()
            except Exception:
                pass
        if self.pump_task is not None:
            self.pump_task.cancel()
            try:
                await self.pump_task
            except (asyncio.CancelledError, Exception):
                pass
            self.pump_task = None
        self.pending.clear()
        if "sandbox" in self.cfg:
            self.cfg["sandbox"].cleanup()

    def on_stderr(self, line: str) -> None:
        # Kept for error messages only; the CLI's stderr never holds the token.
        self.stderr_tail = (self.stderr_tail + [line.rstrip()])[-20:]

    def plain(self, text: str) -> str:
        """An error in words a user can act on."""
        low = (text + " " + " ".join(self.stderr_tail)).lower()
        if any(w in low for w in ("not logged in", "invalid api key", "please run /login", "authentication_failed", "oauth token has expired", "401")):
            return NOT_SIGNED_IN
        return text

    # -------------------------------------------------- messages from Claude

    async def pump(self, client) -> None:
        try:
            async for m in client.receive_messages():
                if (type(m).__name__ == "ResultMessage" and not m.is_error and not self.stopped
                        and m.terminal_reason not in ("aborted_streaming", "aborted_tools") and self.pending):
                    ids = getattr(m, "user_message_uuids", None) or [getattr(m, "user_message_uuid", None)]
                    answered = set(ids) if ids and ids[0] else set(self.pending[:1])
                    if set(self.pending).issubset(answered):
                        try:
                            missing = await asyncio.to_thread(self.cfg["bench"].check)
                            if missing and not self.retry and not self.stopped and set(self.pending).issubset(answered):
                                self.retry = True
                                self.take(self.pending)
                                uid = str(uuidlib.uuid4())
                                self.taken.add(uid)
                                async def correction():
                                    yield {"type":"user", "message":{"role":"user","content":workbench.message(missing)},
                                           "parent_tool_use_id":None, "uuid":uid}
                                previous = list(self.pending)
                                await client.query(correction(), session_id=m.session_id or "default")
                                self.pending = [uid] + [i for i in self.pending if i not in previous]
                                continue
                            if missing and self.retry:
                                self.warning = "Verification incomplete. " + missing[0]["text"]
                        except Exception as e:
                            self.warning = f"Could not verify this revision. {e}"
                self.emit(m)
        except asyncio.CancelledError:
            raise
        except Exception as e:
            self.out("error", kind="stream", message=self.plain(f"The agent stopped: {e}"))
        if self.client is client:
            self.cfg["sandbox"].cleanup()
            # The CLI went away: the next message connects again and resumes the session.
            self.client = None
            if self.pending:
                self.pending.clear()
                self.out("result", subtype="error_during_execution", is_error=True, text="The agent stopped unexpectedly.",
                         cost_usd=None, duration_ms=0, num_turns=0, session_id=self.session_id, terminal_reason="died", idle=True)

    def take(self, uuids: list[str] | None) -> None:
        new = [u for u in uuids or [] if u not in self.taken]
        if new:
            self.taken.update(new)
            self.out("taken", uuids=new)

    def emit(self, m: Any) -> None:
        name = type(m).__name__
        if name == "StreamEvent":
            if getattr(m, "parent_tool_use_id", None):
                return
            self.take(getattr(m, "user_message_uuids", None))
            ev = m.event or {}
            if ev.get("type") == "content_block_delta":
                d = ev.get("delta") or {}
                if d.get("type") == "text_delta" and d.get("text"):
                    self.out("text_delta", text=d["text"])
                elif d.get("type") == "thinking_delta" and d.get("thinking"):
                    self.out("thinking_delta", text=d["thinking"])
        elif name == "AssistantMessage":
            if getattr(m, "parent_tool_use_id", None):
                return
            if getattr(m, "error", None):
                self.out("error", kind=m.error, message=NOT_SIGNED_IN if m.error == "authentication_failed" else
                         f"Claude returned an error ({m.error.replace('_', ' ')}).")
            for b in m.content:
                bn = type(b).__name__
                if bn == "TextBlock":
                    self.out("text", text=b.text)
                elif bn == "ThinkingBlock":
                    self.out("thinking", text=b.thinking)
                elif bn in ("ToolUseBlock", "ServerToolUseBlock"):
                    self.tools[b.id] = (b.name, b.input or {})
                    self.out("tool_use", id=b.id, name=b.name, input=b.input or {})
        elif name == "UserMessage":
            if getattr(m, "parent_tool_use_id", None) or isinstance(m.content, str):
                return
            for b in m.content:
                if type(b).__name__ != "ToolResultBlock":
                    continue
                text, images = result_text(b.content)
                self.out("tool_result", id=b.tool_use_id, is_error=bool(b.is_error), text=text, images=images)
                tool, args = self.tools.get(b.tool_use_id, ("", {}))
                cwd = Path(self.cfg.get("cwd") or ".")
                if tool == workbench.SHELL and not b.is_error and "\nSaved " in text:
                    self.out("wrote", file=str(self.cfg["bench"].path))
                    self.out("built", file=str(self.cfg["bench"].path))
        elif name != "ResultMessage" and hasattr(m, "subtype") and hasattr(m, "data"):  # SystemMessage and its kinds
            if getattr(m, "subtype", None) == "init":
                data = m.data or {}
                self.session_id = data.get("session_id") or self.session_id
                self.out("session", session_id=self.session_id, model=data.get("model"))
        elif name == "ResultMessage":
            self.session_id = m.session_id or self.session_id
            got = getattr(m, "user_message_uuids", None)
            if got is None and getattr(m, "user_message_uuid", None):
                got = [m.user_message_uuid]
            self.take(got)
            if m.terminal_reason in ("aborted_streaming", "aborted_tools"):
                self.pending.clear()
            elif got:
                self.pending = [p for p in self.pending if p not in got]
            elif self.pending:
                self.pending.pop(0)
            text = m.result or ""
            if self.warning:
                text = text + "\n\n" + self.warning
                self.out("text", text=self.warning)
                self.warning = ""
            if m.is_error:
                text = self.plain("; ".join(m.errors or []) or text or m.subtype)
            cost, models = self.turn_usage(m)
            self.out("result", subtype=m.subtype, is_error=bool(m.is_error), text=text, cost_usd=cost,
                     total_cost_usd=m.total_cost_usd, models=models, duration_ms=m.duration_ms, num_turns=m.num_turns,
                     session_id=m.session_id, terminal_reason=m.terminal_reason, idle=not self.pending,
                     time=time.strftime("%I:%M %p").lstrip("0"))

    def turn_usage(self, m) -> tuple[float | None, list[str]]:
        """This turn's cost and the models it used, most costly first. The SDK's figures add up
        over a connection's turns, so each turn is the difference from the one before."""
        total = m.total_cost_usd
        if self.auth == "openrouter":
            # The CLI prices by Claude's table; these models cost what OpenRouter charges.
            total = self.openrouter_total(m.model_usage or {})
        cost = None
        if total is not None:
            cost = total - self.cost_seen if total >= self.cost_seen else total
            self.cost_seen = total
        spent = []
        for mid, u in (m.model_usage or {}).items():
            c = (u or {}).get("costUSD") or 0.0
            if self.auth == "openrouter":
                c = self.openrouter_total({mid: u}) or 0.0
            prev = self.model_seen.get(mid, 0.0)
            d = c - prev if c >= prev else c
            self.model_seen[mid] = c
            if d > 0 or not self.model_seen_any:
                spent.append((d, mid))
        self.model_seen_any = True
        return cost, [mid for _, mid in sorted(spent, key=lambda x: -x[0])]

    def openrouter_total(self, usage: dict) -> float | None:
        """These models' cost so far at OpenRouter's prices; None when a price is unknown."""
        total = 0.0
        for mid, u in usage.items():
            price = (self.prices or {}).get(mid.split("[")[0])
            if price is None:
                return None
            total += openrouter_cost(u or {}, price)
        return total


def default_session_exists(session_id: str, cwd: str) -> bool:
    """Whether Claude's session store still has this session for this folder."""
    try:
        from claude_agent_sdk import get_session_info

        return get_session_info(session_id, directory=cwd) is not None
    except Exception:
        return True  # can't tell: let the CLI try


def default_client(opts):
    from claude_agent_sdk import ClaudeSDKClient

    return ClaudeSDKClient(opts)


# ------------------------------------------------------------------ main


def read_stdin(loop: asyncio.AbstractEventLoop, q: asyncio.Queue, stream=None) -> None:
    for line in stream or sys.stdin:
        line = line.strip()
        if line:
            loop.call_soon_threadsafe(q.put_nowait, line)
    loop.call_soon_threadsafe(q.put_nowait, None)


async def serve(agent: Agent, lines: asyncio.Queue) -> None:
    while True:
        line = await lines.get()
        if line is None:
            break
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            agent.out("error", kind="protocol", message="a line that is not JSON")
            continue
        if not await agent.handle(msg):
            break
    await agent.disconnect()


async def amain(args) -> int:
    out = Out()
    # The SDK starts the CLI with this process's environment under the options' env, so what
    # clean_env drops has to go from here too.
    keep = clean_env()
    for k in list(os.environ):
        if k not in keep:
            del os.environ[k]
    try:
        import claude_agent_sdk
        from claude_agent_sdk._cli_version import __cli_version__
    except Exception as e:  # the app's setup installs it; say so plainly if it is missing
        out("error", kind="sdk_missing", message=f"The Claude Agent SDK isn't installed for Ploceus's agent ({e}).")
        return 3
    kit = Kit(Path(args.kit), Path(args.ploceus), Path(args.home))
    out("hello", sdk=claude_agent_sdk.__version__, cli=__cli_version__)
    agent = Agent(kit, out)
    q: asyncio.Queue = asyncio.Queue()
    threading.Thread(target=read_stdin, args=(asyncio.get_running_loop(), q), daemon=True).start()
    await serve(agent, q)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--ploceus", required=True, help="the ploceus binary (its `ploceus mcp` is the build tool)")
    ap.add_argument("--kit", required=True, help="agent-eval/kit: system.md and skills/")
    ap.add_argument("--home", required=True, help="the app's data folder for the agent")
    return asyncio.run(amain(ap.parse_args()))


if __name__ == "__main__":
    sys.exit(main())
