"""Codex: the user's own `codex`, through its app server (`codex app-server`, JSON-RPC on stdio).

Protocol: https://learn.chatgpt.com/docs/app-server; `codex app-server generate-ts` writes the
types of the version installed. Sign-in is Codex's own (`account/login/start`).
"""

from __future__ import annotations

import asyncio
from pathlib import Path

import workbench

from .common import (VERSION, Agent, Refused, Rpc, RpcError, cli_env, find_cli, ignore_end, ignore_event, no_requests, result_text, start,
                     version)

ID, NAME = "codex", "Codex"
INSTALL = "https://learn.chatgpt.com/docs/codex/cli"
NOT_INSTALLED = "Codex isn't installed. Install it, then try again: npm install -g @openai/codex"
NOT_SIGNED_IN = "You're not signed in to Codex. Sign in from Settings, or run `codex login`, then send your message again."

# Codex's own tools that Ploceus's agent does without: it works through the `ploceus` shell and the
# app's tools. (A feature this version does not know is ignored.)
FEATURES_OFF = ("shell_tool", "unified_exec", "apps", "plugins", "remote_plugin", "multi_agent", "browser_use", "browser_use_external",
                "in_app_browser", "computer_use", "image_generation", "goals", "sleep_tool", "view_image", "tool_suggest", "hooks")


def cli() -> str | None:
    return find_cli("codex", "PLOCEUS_CODEX")


async def connect(on_event=ignore_event, on_request=no_requests, on_end=ignore_end, cwd: str | None = None,
                  args: list[str] | None = None, env: dict[str, str] | None = None) -> Rpc:
    path = cli()
    if not path:
        raise Refused("not_installed", NOT_INSTALLED)
    rpc = Rpc(await start([path, "app-server", *(args or [])], env or cli_env(path), cwd), on_event, on_request, on_end, header=False)
    try:
        await rpc.call("initialize", {"clientInfo": {"name": "ploceus", "title": "Ploceus", "version": VERSION},
                                      "capabilities": {"experimentalApi": True}}, 30)
        rpc.notify("initialized")
    except BaseException:
        await rpc.close()
        raise
    return rpc


async def account(rpc: Rpc) -> tuple[bool, str]:
    """Whether Codex can be used, and with what."""
    r = await rpc.call("account/read", {"refreshToken": False}, 30)
    a = r.get("account") or {}
    if a.get("type") == "chatgpt":
        return True, "ChatGPT " + str(a.get("planType") or "").replace("_", " ").title()
    if a:
        return True, {"apiKey": "OpenAI API key"}.get(a.get("type"), str(a.get("type")))
    return not r.get("requiresOpenaiAuth", True), ""


async def status() -> dict:
    path = cli()
    if not path:
        return {"installed": False}
    rpc = await connect()
    try:
        signed_in, who = await account(rpc)
        models = []
        if signed_in:
            for m in (await rpc.call("model/list", {}, 30)).get("data") or []:
                if not m.get("hidden"):
                    models.append({"id": m["model"], "label": m.get("displayName") or m["model"], "default": bool(m.get("isDefault")),
                                   "efforts": [e["reasoningEffort"] for e in m.get("supportedReasoningEfforts") or []],
                                   "default_effort": m.get("defaultReasoningEffort")})
        return {"installed": True, "version": await version(path, cli_env(path)), "signed_in": signed_in, "account": who, "models": models}
    finally:
        await rpc.close()


class Login:
    """Sign in with ChatGPT: Codex gives the link and hears back on its own local address."""

    async def run(self, show) -> None:
        done: asyncio.Future = asyncio.get_running_loop().create_future()

        async def event(method, params):
            if method == "account/login/completed" and not done.done():
                done.set_result(params)

        async def ended():
            if not done.done():
                done.set_result({"success": False})

        rpc = await connect(event, on_end=ended)
        try:
            r = await rpc.call("account/login/start", {"type": "chatgpt"}, 30)
            if not str(r.get("authUrl", "")).startswith("https://"):
                raise Refused("login", "Codex gave no sign-in link. Try again.")
            show(url=r["authUrl"], takes_code=False, open=True)
            got = await done
            if not got.get("success"):
                raise Refused("login", got.get("error") or "The sign-in did not finish. Try again.")
        finally:
            await rpc.close()

    async def code(self, text: str) -> None:
        pass


class Codex(Agent):
    id, name = ID, NAME
    signed_out = NOT_SIGNED_IN

    def __init__(self, *a, **kw):
        super().__init__(*a, **kw)
        self.rpc: Rpc | None = None
        self.turn: str | None = None
        self.model: str | None = None
        self.error = ""

    def plain(self, text: str) -> str:
        low = text.lower()
        if any(w in low for w in ("unauthorized", "401", "not logged in", "token_expired", "refresh token")):
            return self.signed_out
        return text

    def launch(self) -> tuple[list[str], dict[str, str] | None]:
        """What `codex app-server` is started with: more arguments, and its environment."""
        return [], None

    async def config(self, cfg: dict) -> dict:
        """This thread's settings, over the user's own: Ploceus's MCP servers and no others."""
        have = (await self.rpc.call("config/read", {"cwd": cfg["cwd"]}, 30)).get("config") or {}
        c = {f"features.{f}": False for f in FEATURES_OFF}
        c.update({f"mcp_servers.{n}.enabled": False for n in have.get("mcp_servers") or {} if n not in cfg["servers"]})
        c.update({"web_search": "disabled", "project_doc_max_bytes": 0, "model_reasoning_summary": "auto"})
        for name, s in cfg["servers"].items():
            where = {"url": s["url"], "http_headers": s["headers"]} if s.get("type") == "http" else {"command": s["command"], "args": s["args"]}
            c[f"mcp_servers.{name}"] = {**where, "default_tools_approval_mode": "approve", "tool_timeout_sec": workbench.WALL_LIMIT + 60,
                                        "required": name == "ploceus"}
        return c

    async def open(self, cfg: dict) -> None:
        if not cli():
            raise Refused("not_installed", NOT_INSTALLED)
        self.rpc = await connect(self.event, self.request, self.died, cfg["cwd"], *self.launch())
        if not (await account(self.rpc))[0]:
            raise Refused("not_signed_in", self.signed_out)
        # Codex's own file edits are off (read-only); the design is changed through the shell.
        params = {"cwd": cfg["cwd"], "approvalPolicy": "never", "sandbox": "read-only", "baseInstructions": cfg["prompt"], "config": await self.config(cfg)}
        if cfg.get("model"):
            params["model"] = cfg["model"]
        if cfg.get("resume"):
            try:
                r = await self.rpc.call("thread/resume", {"threadId": cfg["resume"], "excludeTurns": True, **params})
            except RpcError as e:
                raise LookupError(str(e))
        else:
            r = await self.rpc.call("thread/start", params)
        self.session_id, self.model = r["thread"]["id"], r.get("model")
        self.session(self.model)

    async def close(self) -> None:
        rpc, self.rpc, self.turn = self.rpc, None, None
        if rpc:
            await rpc.close()

    async def adopt(self, msg: dict) -> None:
        pass  # each turn says its model and effort

    @staticmethod
    def input(blocks: list) -> list:
        return [{"type": "image", "url": f"data:{b['mimeType']};base64,{b['data']}"} if b["type"] == "image"
                else {"type": "text", "text": b["text"], "text_elements": []} for b in blocks]

    async def begin(self, blocks: list, mid: str) -> None:
        self.error = ""
        p = {"threadId": self.session_id, "clientUserMessageId": mid, "input": self.input(blocks)}
        if self.cfg.get("model"):
            p["model"] = self.model = self.cfg["model"]
        if self.cfg.get("effort") not in (None, "default"):
            p["effort"] = self.cfg["effort"]
        self.turn = (await self.rpc.call("turn/start", p))["turn"]["id"]

    async def steer(self, blocks: list, mid: str) -> None:
        if self.turn:
            try:
                await self.rpc.call("turn/steer", {"threadId": self.session_id, "clientUserMessageId": mid, "expectedTurnId": self.turn,
                                                   "input": self.input(blocks)})
                return
            except RpcError:
                pass  # the turn just ended, or takes nothing now
        if self.running:
            self.later.append((mid, blocks))
        else:
            self.running = True
            await self.begin(blocks, mid)

    async def cancel(self) -> None:
        if self.turn:
            await self.rpc.call("turn/interrupt", {"threadId": self.session_id, "turnId": self.turn})

    async def request(self, method: str, p: dict) -> dict:
        """Nothing is asked of the user: Ploceus's own tools are approved in `config`, and the rest
        is refused."""
        if method == "mcpServer/elicitation/request":
            return {"action": "decline", "content": None, "_meta": None}
        if method in ("item/commandExecution/requestApproval", "item/fileChange/requestApproval"):
            return {"decision": "decline"}
        raise RuntimeError(f"Ploceus does not answer {method}")

    async def event(self, method: str, p: dict) -> None:
        if p.get("threadId") not in (None, self.session_id):
            return  # a sub-agent's
        item = p.get("item") or {}
        kind = item.get("type")
        if method == "turn/started":
            self.turn = p["turn"]["id"]
        elif method == "item/agentMessage/delta":
            self.out("text_delta", text=p.get("delta", ""))
        elif method in ("item/reasoning/summaryTextDelta", "item/reasoning/textDelta"):
            self.out("thinking_delta", text=p.get("delta", ""))
        elif method == "item/reasoning/summaryPartAdded" and p.get("summaryIndex"):
            self.out("thinking_delta", text="\n\n")
        elif method == "item/started":
            if kind == "userMessage":
                self.take([item.get("clientId")])
            elif kind == "mcpToolCall":
                args = item.get("arguments")
                self.tool_use(item["id"], f"mcp__{item['server']}__{item['tool']}", args if isinstance(args, dict) else {})
        elif method == "item/completed":
            if kind == "agentMessage":
                self.say(item.get("text", ""))
            elif kind == "reasoning":
                text = "\n\n".join(item.get("summary") or item.get("content") or [])
                if text.strip():
                    self.out("thinking", text=text)
            elif kind == "mcpToolCall":
                if item["id"] not in self.tools:
                    self.tool_use(item["id"], f"mcp__{item['server']}__{item['tool']}", item.get("arguments") or {})
                r, e = item.get("result") or {}, item.get("error") or {}
                text, images = result_text(r.get("content"))
                self.tool_result(item["id"], e.get("message") or text, images, item.get("status") == "failed")
        elif method == "error" and not p.get("willRetry"):
            self.error = (p.get("error") or {}).get("message", "")
        elif method == "turn/completed":
            t = p["turn"]
            if self.turn not in (None, t["id"]):
                return
            self.turn = None
            error = ""
            if t.get("status") == "failed":
                e = t.get("error") or {}
                info = e.get("codexErrorInfo") if isinstance(e.get("codexErrorInfo"), str) else ""
                error = (self.signed_out if info == "unauthorized" else self.NICER.get(info)) \
                    or self.plain(e.get("message") or self.error or "Codex could not finish this.")
            # Off this reader: what follows waits for Codex's answers.
            asyncio.create_task(self.turn_over("success" if not error else "error_during_execution", error, models=[self.model] if self.model else []))

    NICER = {
        "usageLimitExceeded": "You've reached your Codex usage limit. Codex says when it resets with `/status`; another model provider can carry on meanwhile.",
        "contextWindowExceeded": "This chat has grown too long for the model. Start a new chat to carry on.",
    }
