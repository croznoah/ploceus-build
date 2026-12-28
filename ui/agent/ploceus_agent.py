#!/usr/bin/env python3
"""Ploceus's agent sidecar: the user's own Claude Code, Codex or Antigravity, talking to the app in
JSON lines.

The app starts one of these per chat, and one for Settings, and talks to it over stdin/stdout, one
JSON object per line. Each provider (`providers/`) runs the CLI the user installed, unmodified, on
the user's own sign-in, with Ploceus's system prompt (agent-eval/kit/system_freehand.md), its
`shell` tool (`workbench.py`) and the app's tools.

App -> sidecar
    {"type": "user", "text": "...", "uuid": "...", "cwd": "/design/folder", "file": "design.weave",
     "model": "codex:gpt-6.2-sol", "effort": "medium", "resume": "codex:<session>", "history": "...",
     "attachments": [{"name": "...", "path": "...", "preview": null}], "chat": "1/2"}
        A message. `model` is "<provider>:<model>" ("codex:" is that provider's own default). The
        first one (or one after the settings changed) connects; `effort` is one the model
        lists, or "default" for one that lists none; one sent while the agent works
        steers it. `history` is what the chat said so far, for a session that starts new: another
        provider's, or in place of one that is gone. `chat` is the app's name for the chat, which
        goes back to its tools.
    {"type": "interrupt"}      stop the turn
    {"type": "providers", "only": "codex"}    which CLIs are there and signed in, and their models
        (no model call; without `only`, all of them)
    {"type": "login", "provider": "claude", "method": "claudeai"}   run that CLI's own sign-in
    {"type": "login_code", "code": "..."}     the one-time code its site showed
    {"type": "login_cancel"}
    {"type": "quit"}           disconnect and exit (closing stdin does the same)

Sidecar -> app
    {"type": "hello"}                                               it started
    {"type": "provider", "id": "codex", "name": "Codex", "install": "https://...", "installed": true,
     "version": "0.179.0", "signed_in": true, "account": "ChatGPT Plus", "problem": null,
     "models": [{"id": "gpt-6.2-sol", "label": "GPT-6.2-Sol", "default": false, "efforts": ["low"], "default_effort": "low"}]}
        (efforts: null where the CLI does not say; [] where the model has none to choose)
    {"type": "login", "provider": "claude", "state": "started"}
    {"type": "login", "provider": "claude", "state": "waiting", "url": "https://...",
     "takes_code": true, "open": false}     (open: the app is to open it; else the CLI did)
    {"type": "login", "provider": "claude", "state": "done" | "cancelled" | "failed", "message": "..."}
    {"type": "status", "state": "connecting" | "ready"}
    {"type": "session", "session_id": "codex:...", "model": "..."}  the CLI's session (for resume)
    {"type": "taken", "uuids": [...]}                               messages the agent has taken in
    {"type": "text_delta", "text": "..."} / {"type": "text", "text": "..."}       reply text: live
        pieces, then the whole block (which replaces the pieces)
    {"type": "thinking_delta", "text": "..."} / {"type": "thinking", "text": "..."}
    {"type": "tool_use", "id": "...", "name": "mcp__ploceus__shell", "input": {...}}
        with "partial": true, the input so far, while the model writes it (only Claude Code says);
        the whole follows under the same id, or
    {"type": "tool_dropped", "id": "..."}                           it was never finished
    {"type": "tool_output", "id": "...", "text": "..."}             the end of what a shell call has
        printed so far (each replaces the one before)
    {"type": "tool_result", "id": "...", "is_error": false, "text": "...", "pictures": ["<sha1>.png"]}
    {"type": "wrote", "file": "/abs/design.weave"} {"type": "built", "file": "/abs/design.weave"}
        a shell call saved this file
    {"type": "result", "subtype": "success", "is_error": false, "text": "...", "cost_usd": 0.01,
     "models": ["claude-sonnet-5-5"], "duration_ms": 1234, "num_turns": 3, "session_id": "claude:...",
     "terminal_reason": "completed", "idle": true, "time": "3:58 PM"}
        a turn ended (idle: none queued; cost_usd: null where the CLI does not say)
    {"type": "resume_lost", "session_id": "..."}                  that session is gone: this one starts
        afresh, with `history`
    {"type": "error", "kind": "...", "message": "..."}              in plain words, for the user

Usage: ploceus_agent.py --ploceus /path/to/ploceus --kit /path/to/agent-eval/kit --home /app/data/agent
"""

from __future__ import annotations

import argparse
import asyncio
import json
import os
import sys
import threading
from pathlib import Path

from providers import AGENTS, MODULES, claude
from providers.common import Kit, Out, Refused, cli_env

DEFAULT = "claude"


def split(model: str | None) -> tuple[str, str]:
    """(provider, its model). A name with no provider is Claude's, from before there were others."""
    head, colon, rest = (model or "").partition(":")
    return (head, rest) if colon and head in AGENTS else (DEFAULT, model or "")


class Sidecar:
    def __init__(self, kit: Kit, out: Out, env: dict[str, str] | None = None, agents: dict | None = None):
        self.kit, self.out, self.env = kit, out, env
        self.agents = agents or AGENTS
        self.agent = None
        self.login = None
        self.login_task: asyncio.Task | None = None
        self.tasks: set[asyncio.Task] = set()

    async def handle(self, msg: dict) -> bool:
        """Do one command; False to stop."""
        kind = msg.get("type")
        if kind == "user":
            await self.user(msg)
        elif kind == "interrupt":
            if self.agent:
                await self.agent.interrupt()
        elif kind == "providers":
            for id_ in MODULES:
                if msg.get("only") in (None, id_):
                    t = asyncio.create_task(self.provider(id_))
                    self.tasks.add(t)
                    t.add_done_callback(self.tasks.discard)
        elif kind == "login" and msg.get("provider") in MODULES:
            await self.cancel_login()
            self.login_task = asyncio.create_task(self.sign_in(msg["provider"], msg.get("method")))
        elif kind == "login_code":
            if self.login:
                await self.login.code(msg.get("code") or "")
        elif kind == "login_cancel":
            await self.cancel_login()
        elif kind == "quit":
            return False
        else:
            self.out("error", kind="protocol", message=f"unknown command {kind!r}")
        return True

    async def user(self, msg: dict) -> None:
        provider, model = split(msg.get("model"))
        if self.agent and self.agent.busy:
            provider = self.agent.id  # it joins the turn that runs, whatever is picked now
        elif self.agent and self.agent.id != provider:
            await self.agent.disconnect()
            self.agent = None
        if self.agent is None:
            try:
                self.agent = self.agents[provider](self.kit, self.out, env=self.env)
            except Refused as e:
                self.out("error", kind=e.kind, message=str(e))
                return
        whose, session = split(msg.get("resume"))
        await self.agent.user({**msg, "model": model, "resume": session if whose == provider else None})

    async def provider(self, id_: str) -> None:
        m = MODULES[id_]
        try:
            s = await asyncio.wait_for(m.status(), 60)
        except asyncio.TimeoutError:
            s = {"installed": True, "problem": f"{m.NAME} did not answer. Try again."}
        except Exception as e:
            s = {"installed": True, "problem": f"Couldn't ask {m.NAME}: {e}"}
        base = {"version": "", "signed_in": False, "account": "", "problem": None, "models": []}
        self.out("provider", id=id_, name=m.NAME, install=m.INSTALL, **{**base, **s})

    async def sign_in(self, id_: str, method: str | None) -> None:
        def say(state: str, **more):
            self.out("login", provider=id_, state=state, **more)

        try:
            say("started")
            self.login = MODULES[id_].Login(method) if method else MODULES[id_].Login()
            await self.login.run(lambda **where: say("waiting", **where))
            await self.provider(id_)
            say("done")
        except asyncio.CancelledError:
            say("cancelled")
            raise
        except Refused as e:
            say("failed", message=str(e))
        except Exception as e:
            say("failed", message=f"The sign-in did not work: {e}")
        finally:
            self.login = None

    async def cancel_login(self) -> None:
        if self.login_task and not self.login_task.done():
            self.login_task.cancel()
            await asyncio.gather(self.login_task, return_exceptions=True)
        self.login_task = None

    async def close(self) -> None:
        await self.cancel_login()
        for t in list(self.tasks):
            t.cancel()
        await asyncio.gather(*self.tasks, return_exceptions=True)
        if self.agent:
            await self.agent.disconnect()
        # (What is left when the app has waited long enough ends with this.)
        if claude.LEAVING:
            await asyncio.wait(claude.LEAVING, timeout=2)


def read_stdin(loop: asyncio.AbstractEventLoop, q: asyncio.Queue, stream=None) -> None:
    for line in stream or sys.stdin:
        line = line.strip()
        if line:
            loop.call_soon_threadsafe(q.put_nowait, line)
    loop.call_soon_threadsafe(q.put_nowait, None)


async def serve(sidecar: Sidecar, lines: asyncio.Queue) -> None:
    while (line := await lines.get()) is not None:
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            sidecar.out("error", kind="protocol", message="a line that is not JSON")
            continue
        if not await sidecar.handle(msg):
            break
    await sidecar.close()


async def amain(args) -> int:
    out = Out()
    env = dict(os.environ)
    # The Claude SDK starts its CLI with this process's environment under the one it is given, so
    # what `cli_env` leaves out has to go from here too.
    keep = cli_env()
    for k in list(os.environ):
        if k not in keep:
            del os.environ[k]
    sidecar = Sidecar(Kit(Path(args.kit), Path(args.ploceus), Path(args.home)), out, env)
    out("hello")
    q: asyncio.Queue = asyncio.Queue()
    threading.Thread(target=read_stdin, args=(asyncio.get_running_loop(), q), daemon=True).start()
    await serve(sidecar, q)
    return 0


def main() -> int:
    for s in (sys.stdin, sys.stdout):
        s.reconfigure(encoding="utf-8")
    ap = argparse.ArgumentParser()
    ap.add_argument("--ploceus", required=True, help="the ploceus binary, for the agent's shell")
    ap.add_argument("--kit", required=True, help="agent-eval/kit: the system prompt and skills/")
    ap.add_argument("--home", required=True, help="the app's data folder for the agent")
    return asyncio.run(amain(ap.parse_args()))


if __name__ == "__main__":
    sys.exit(main())
