"""Claude: the user's own Claude Code, through the official Claude Agent SDK.

The SDK is only the wire: it runs the `claude` the user installed (`cli_path`), which signs in by
itself (`claude auth login`). Ploceus passes on the one-time code the site shows, if it shows one,
and nothing else.
"""

from __future__ import annotations

import asyncio
import json
import os
import time
import uuid as uuidlib
from typing import Any, Callable

import workbench

from .common import APP_SERVER, APP_TOOLS, Agent, CliLogin, Refused, cli_env, find_cli, partial_json, result_text, run, version

ID, NAME = "claude", "Claude"
INSTALL = "https://code.claude.com/docs/en/setup"
NOT_INSTALLED = "Claude Code isn't installed. Install it from code.claude.com, then try again."
NOT_SIGNED_IN = "You're not signed in to Claude. Sign in from Settings, or run `claude auth login`, then send your message again."
HOSTS = ("claude.ai", "claude.com", "anthropic.com")
# What Claude Code offers whatever the account, until it says itself.
MODELS = [{"id": "sonnet", "label": "Sonnet", "default": True, "efforts": None}, {"id": "opus", "label": "Opus", "default": False, "efforts": None}]


def cli() -> str | None:
    return find_cli("claude", "PLOCEUS_CLAUDE")


def quiet(env: dict[str, str]) -> dict[str, str]:
    return {**env, "DISABLE_AUTOUPDATER": "1", "CLAUDE_CODE_DISABLE_BUNDLED_SKILLS": "1"}


async def auth(path: str) -> dict:
    code, text = await run([path, "auth", "status", "--json"], cli_env(path))
    try:
        return json.loads(text[text.index("{"):])
    except ValueError:
        return {}


async def status() -> dict:
    path = cli()
    if not path:
        return {"installed": False}
    a, v = await asyncio.gather(auth(path), version(path, cli_env(path)))
    out = {"installed": True, "version": v, "signed_in": bool(a.get("loggedIn")), "models": MODELS}
    if out["signed_in"]:
        plan = a.get("subscriptionType")
        out["account"] = f"Claude {str(plan).title()}" if plan else {"api_key": "Anthropic API key"}.get(a.get("authMethod"), "Claude account")
        try:
            out["models"] = await asyncio.wait_for(models(path), 25) or MODELS
        except Exception:
            pass  # the plain names will do
    return out


# Clients that are being let go.
LEAVING: set[asyncio.Task] = set()


async def first_answer(c) -> dict:
    """What a client says of itself, without waiting for it to end: that can take seconds. (It has
    to end in the task that started it.)"""
    got = asyncio.get_running_loop().create_future()

    async def ask():
        try:
            await c.connect()
            try:
                info = await c.get_server_info() or {}
                if not got.done():
                    got.set_result(info)
            finally:
                await c.disconnect()
        except Exception as e:
            if not got.done():
                got.set_exception(e)

    t = asyncio.create_task(ask())
    LEAVING.add(t)
    t.add_done_callback(LEAVING.discard)
    try:
        return await got
    except asyncio.CancelledError:
        t.cancel()
        raise


async def models(path: str) -> list[dict]:
    """The models Claude Code offers this account (it starts, and no request goes to a model)."""
    from claude_agent_sdk import ClaudeAgentOptions, ClaudeSDKClient

    c = ClaudeSDKClient(ClaudeAgentOptions(cli_path=path, tools=[], setting_sources=[], strict_mcp_config=True, env=quiet(cli_env(path))))
    info = await first_answer(c)
    found = [m for m in info.get("models") or [] if m.get("value") and m["value"] != "default"]
    return [{"id": m["value"], "label": m.get("displayName") or m["value"], "resolved": m.get("resolvedModel"), "default": m["value"] == "sonnet",
             "efforts": m.get("supportedEffortLevels") or []} for m in found]


def Login(method: str = "claudeai") -> CliLogin:
    path = cli()
    if not path:
        raise Refused("not_installed", NOT_INSTALLED)
    return CliLogin([path, "auth", "login", "--console" if method == "console" else "--claudeai"], cli_env(path), HOSTS, takes_code=True)


class Claude(Agent):
    id, name = ID, NAME
    signed_out = NOT_SIGNED_IN

    def __init__(self, *a, make_client: Callable[[Any], Any] | None = None, session_exists: Callable[[str, str], bool] | None = None, **kw):
        super().__init__(*a, **kw)
        self.make_client = make_client or default_client
        self.session_exists = session_exists or default_session_exists
        self.client = None
        self.pump_task: asyncio.Task | None = None
        self.stderr_tail: list[str] = []
        self.cost_seen = 0.0
        self.model_seen: dict[str, float] = {}
        self.model_seen_any = False
        self.writing: dict[int, dict] = {}  # calls whose input is being written, by their place in the message
        self.halted: list[str] = []  # the messages the last stop was for
        self.unread: list[str] = []  # those of them it had not read: it would answer them next
        self.muted = False  # it does, and was stopped again
        self.due: list[str] = []  # messages that were waiting when a step's results came

    def plain(self, text: str) -> str:
        low = (text + " " + " ".join(self.stderr_tail)).lower()
        if any(w in low for w in ("not logged in", "invalid api key", "please run /login", "authentication_failed", "oauth token has expired", "401")):
            return self.signed_out
        return text

    def cli_env(self, path: str) -> dict[str, str]:
        return cli_env(path)

    def options(self, cfg: dict, path: str):
        from claude_agent_sdk import ClaudeAgentOptions

        env = quiet(self.cli_env(path))
        env["PATH"] = str(self.kit.bin) + os.pathsep + env.get("PATH", "")
        allowed = [workbench.SHELL] + ([f"mcp__{APP_SERVER}__{t}" for t in APP_TOOLS] if APP_SERVER in cfg["servers"] else [])
        return ClaudeAgentOptions(
            cli_path=path,
            system_prompt=cfg["prompt"],
            tools=[],
            allowed_tools=allowed,
            permission_mode="dontAsk",
            mcp_servers=cfg["servers"],
            strict_mcp_config=True,
            setting_sources=["project"],
            cwd=cfg["cwd"],
            model=cfg.get("model") or "sonnet",
            effort=None if cfg.get("effort") in (None, "default") else cfg["effort"],
            resume=cfg.get("resume") or None,
            include_partial_messages=True,
            # Summaries of the model's reasoning, as the tests record them.
            settings=json.dumps({"showThinkingSummaries": True}),
            env=env,
            stderr=self.on_stderr,
            client_app="ploceus-build",
        )

    async def open(self, cfg: dict) -> None:
        path = cli()
        if not path:
            raise Refused("not_installed", NOT_INSTALLED)
        if cfg.get("resume") and not self.session_exists(cfg["resume"], cfg["cwd"]):
            raise LookupError(cfg["resume"])
        self.stderr_tail = []
        self.client = self.make_client(self.options(cfg, path))
        try:
            await self.client.connect()
        except Exception as e:
            if cfg.get("resume"):
                raise LookupError(str(e))  # it could not resume it after all
            raise
        # Not signed in shows before any request: the CLI finds no credentials.
        try:
            info = await self.client.get_server_info() or {}
        except Exception:
            info = {}
        acct = info.get("account") or {}
        if acct.get("tokenSource") == "none" and acct.get("apiProvider", "firstParty") == "firstParty" and not acct.get("apiKeySource"):
            raise Refused("not_signed_in", self.signed_out)
        self.cost_seen, self.model_seen, self.model_seen_any = 0.0, {}, False
        self.writing.clear()
        self.halted, self.unread, self.due, self.muted = [], [], [], False
        self.pump_task = asyncio.create_task(self.pump(self.client))

    async def close(self) -> None:
        client, self.client = self.client, None
        if client is not None:
            try:
                await client.disconnect()
            except Exception:
                pass
        task, self.pump_task = self.pump_task, None
        if task is not None and task is not asyncio.current_task():
            task.cancel()
            try:
                await task
            except (asyncio.CancelledError, Exception):
                pass

    def on_stderr(self, line: str) -> None:
        self.stderr_tail = (self.stderr_tail + [line.rstrip()])[-20:]

    def reconnects(self, msg: dict) -> bool:
        return super().reconnects(msg) or (msg.get("effort") is not None and msg["effort"] != self.cfg.get("effort"))

    async def adopt(self, msg: dict) -> None:
        if msg.get("model") and msg["model"] != self.cfg.get("model"):
            await self.client.set_model(msg["model"])

    async def begin(self, blocks: list, mid: str) -> None:
        content = blocks[0]["text"] if len(blocks) == 1 and blocks[0]["type"] == "text" else workbench.message(blocks)

        async def one():
            yield {"type": "user", "message": {"role": "user", "content": content}, "parent_tool_use_id": None, "uuid": mid}

        await self.client.query(one(), session_id=self.session_id or "default")

    # Claude Code takes a message in at its next step, or runs it next.
    steer = begin

    async def cancel(self) -> None:
        self.halted = list(self.pending)
        await self.client.interrupt()

    # -------------------------------------------------- messages from Claude

    async def pump(self, client) -> None:
        why = "The agent stopped unexpectedly."
        try:
            async for m in client.receive_messages():
                if self.goes_on(m):
                    continue
                if type(m).__name__ == "ResultMessage" and await self.sent_back(m):
                    continue
                self.emit(m)
        except asyncio.CancelledError:
            raise
        except Exception as e:
            why = self.plain(f"The agent stopped: {e}")
        if self.client is client:
            await self.died(why)

    def goes_on(self, m) -> bool:
        """Whether this is of a turn that should not be. After a stop Claude Code goes on to the
        messages it had not read by then, and they were stopped too: that turn is stopped as it
        begins, before it does anything, and stays out of the chat."""
        if self.unread and type(m).__name__ == "StreamEvent" and (m.event or {}).get("type") == "message_start" and (got := self.answers(m)):
            self.muted = set(got) <= set(self.unread)  # (else a new message is among them)
            self.unread = []
            if self.muted:
                asyncio.create_task(self.hush(self.client))
        if self.muted and type(m).__name__ == "ResultMessage":
            self.muted = False
            return True
        return self.muted

    async def hush(self, client) -> None:
        try:
            await client.interrupt()
        except Exception:
            pass  # it just ended

    @staticmethod
    def answers(m) -> list[str] | None:
        got = getattr(m, "user_message_uuids", None)
        one = getattr(m, "user_message_uuid", None)
        return got if got is not None else [one] if one else None

    async def sent_back(self, m) -> bool:
        """The design has problems after the last of the user's messages was answered: they went
        back to Claude, and this result is not the turn's end."""
        def last() -> bool:
            return bool(self.pending) and set(self.pending) <= set(self.answers(m) or self.pending[:1])
        if m.is_error or self.stopped or m.terminal_reason in ("aborted_streaming", "aborted_tools") or not last():
            return False
        found = await self.missing()
        if not found:
            return False
        if self.stopped or not last():  # changed while the design was checked
            self.retry = False
            return False
        self.take(self.pending)
        uid = str(uuidlib.uuid4())
        self.taken.add(uid)
        before = list(self.pending)
        try:
            await self.begin(found, uid)
        except Exception as e:
            self.warning = f"Could not verify this revision. {e}"
            return False
        self.pending = [uid] + [i for i in self.pending if i not in before]
        return True

    def emit(self, m: Any) -> None:
        name = type(m).__name__
        if getattr(m, "parent_tool_use_id", None):
            return  # a sub-agent's
        if name == "StreamEvent":
            self.take(getattr(m, "user_message_uuids", None))
            e = m.event or {}
            d = e.get("delta") or {}
            if e.get("type") == "message_start":
                self.drop_unwritten()  # (the message before broke off, and is written again)
                # A message sent meanwhile goes along with a step's results. Claude Code names it
                # only when the turn is over.
                self.take(self.due)
                self.due = []
            elif e.get("type") == "content_block_start" and (e.get("content_block") or {}).get("type") == "tool_use":
                b = e["content_block"]
                self.writing[e.get("index")] = {"id": b["id"], "name": b["name"], "json": "", "shown": time.monotonic()}
                self.out("tool_use", id=b["id"], name=b["name"], input={}, partial=True)
            if e.get("type") != "content_block_delta":
                return
            if d.get("type") == "text_delta" and d.get("text"):
                self.out("text_delta", text=d["text"])
            elif d.get("type") == "thinking_delta" and d.get("thinking"):
                self.out("thinking_delta", text=d["thinking"])
            elif d.get("type") == "input_json_delta" and (w := self.writing.get(e.get("index"))):
                w["json"] += d.get("partial_json") or ""
                # A few times a second: each says all of the input so far.
                if time.monotonic() - w["shown"] >= 0.08 and (got := partial_json(w["json"])):
                    w["shown"] = time.monotonic()
                    self.out("tool_use", id=w["id"], name=w["name"], input=got, partial=True)
        elif name == "AssistantMessage":
            if getattr(m, "error", None):
                self.out("error", kind=m.error, message=self.signed_out if m.error == "authentication_failed" else
                         f"Claude returned an error ({m.error.replace('_', ' ')}).")
            for b in m.content:
                bn = type(b).__name__
                if bn == "TextBlock":
                    self.out("text", text=b.text)
                elif bn == "ThinkingBlock":
                    self.out("thinking", text=b.thinking)
                elif bn in ("ToolUseBlock", "ServerToolUseBlock"):
                    self.writing = {i: w for i, w in self.writing.items() if w["id"] != b.id}
                    self.tool_use(b.id, b.name, b.input or {})
        elif name == "UserMessage":
            for b in m.content if not isinstance(m.content, str) else []:
                if type(b).__name__ == "ToolResultBlock":
                    self.due = list(self.pending)
                    self.tool_result(b.tool_use_id, *result_text(b.content), bool(b.is_error))
        elif name == "ResultMessage":
            self.drop_unwritten()
            self.session_id = m.session_id or self.session_id
            got = self.answers(m)
            self.take(got)
            if m.terminal_reason in ("aborted_streaming", "aborted_tools"):
                # One sent since the stop is answered next.
                halted = self.halted or self.pending
                self.unread = [p for p in halted if p not in (got or [])]
                self.pending = [p for p in self.pending if p not in halted]
                self.halted, self.due = [], []
                if self.pending:
                    self.stopped = self.retry = False
            elif got:
                self.pending = [p for p in self.pending if p not in got]
            elif self.pending:
                self.pending.pop(0)
            text = m.result or ""
            if m.is_error:
                text = self.plain("; ".join(m.errors or []) or text or m.subtype)
            cost, used = self.turn_usage(m)
            self.result(m.subtype, text, bool(m.is_error), m.terminal_reason, used, cost_usd=cost, duration_ms=m.duration_ms, num_turns=m.num_turns)
        elif getattr(m, "subtype", None) == "init" and hasattr(m, "data"):
            data = m.data or {}
            self.session_id = data.get("session_id") or self.session_id
            self.session(data.get("model"))

    def drop_unwritten(self) -> None:
        for w in self.writing.values():
            self.out("tool_dropped", id=w["id"])
        self.writing.clear()

    def turn_usage(self, m) -> tuple[float | None, list[str]]:
        """This turn's cost and the models it used, most costly first. The SDK's figures add up
        over a connection's turns, so each turn is the difference from the one before."""
        total, cost = m.total_cost_usd, None
        if total is not None:
            cost = total - self.cost_seen if total >= self.cost_seen else total
            self.cost_seen = total
        spent = []
        for mid, u in (m.model_usage or {}).items():
            c = (u or {}).get("costUSD") or 0.0
            prev = self.model_seen.get(mid, 0.0)
            d = c - prev if c >= prev else c
            self.model_seen[mid] = c
            if d > 0 or not self.model_seen_any:
                spent.append((d, mid))
        self.model_seen_any = True
        return cost, [mid for _, mid in sorted(spent, key=lambda x: -x[0])]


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
