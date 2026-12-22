"""Antigravity: the user's own `agy`, through the Agent Client Protocol (`agy acp`, JSON-RPC on stdio).

Google's terms allow another program's window on the unmodified CLI through this protocol, and not
the use of its sign-in anywhere else. Protocol: https://agentclientprotocol.com. Sign-in is the
CLI's own (`agy login`).
"""

from __future__ import annotations

import asyncio
import hashlib
import json
import re
from pathlib import Path

import workbench

from .common import (VERSION, Agent, CliLogin, Refused, Rpc, RpcError, at_least, cli_env, find_cli, ignore_end, ignore_event, no_requests,
                     result_text, run, start, version)

ID, NAME = "antigravity", "Antigravity"
INSTALL = "https://antigravity.google/docs/getting-started"
NEEDS = "1.5.26"  # the first that shows the model our tools directly (`eagerMcpServers`)
NOT_INSTALLED = "The Antigravity CLI (`agy`) isn't installed. Install it from antigravity.google, then try again."
TOO_OLD = f"Your Antigravity CLI is too old for Ploceus, which needs {NEEDS} or newer. Run `agy update`, then try again."
NOT_SIGNED_IN = "You're not signed in to Antigravity. Sign in from Settings, or run `agy login`, then send your message again."
HOSTS = ("google.com", "antigravity.google")
OWN_TOOL = re.compile(r"^mcp_(ploceus|app)_(\w+)$")


def cli() -> str | None:
    return find_cli("agy", "PLOCEUS_AGY")


async def connect(on_event=ignore_event, on_request=no_requests, on_end=ignore_end, cwd: str | None = None) -> Rpc:
    path = cli()
    if not path:
        raise Refused("not_installed", NOT_INSTALLED)
    env = cli_env(path)
    if not at_least(await version(path, env), NEEDS):
        raise Refused("not_installed", TOO_OLD)
    rpc = Rpc(await start([path, "acp"], env, cwd), on_event, on_request, on_end)
    try:
        await rpc.call("initialize", {"protocolVersion": 1, "clientInfo": {"name": "ploceus", "title": "Ploceus", "version": VERSION},
                                      "clientCapabilities": {"fs": {"readTextFile": False, "writeTextFile": False}, "terminal": False}}, 30)
    except BaseException:
        await rpc.close()
        raise
    return rpc


async def signed_in(path: str) -> bool:
    return (await run([path, "login", "--status"], cli_env(path)))[0] == 0


def families(listing: str) -> list[dict]:
    """`agy models` lists each model once per thinking level ("gemini-x-high<tab>Gemini X (High)");
    a session has the model and the level apart."""
    out: dict[str, dict] = {}
    for line in listing.splitlines():
        id_, tab, label = line.strip().partition("\t")
        if not tab:
            continue
        m = re.match(r"^(.*)-(none|low|medium|high|xhigh|max)$", id_)
        fam, level = (m.group(1), m.group(2)) if m and re.search(r"\([^()]*\)$", label) else (id_, None)
        f = out.setdefault(fam, {"id": fam, "label": re.sub(r"\s*\([^()]*\)$", "", label) if level else label, "default": not out, "efforts": []})
        if level:
            f["efforts"].append(level)
    return list(out.values())


async def status() -> dict:
    path = cli()
    if not path:
        return {"installed": False}
    env = cli_env(path)
    v = await version(path, env)
    if not at_least(v, NEEDS):
        return {"installed": True, "version": v, "signed_in": False, "problem": TOO_OLD}
    if not await signed_in(path):
        return {"installed": True, "version": v, "signed_in": False}
    _, listing = await run([path, "models"], env)
    return {"installed": True, "version": v, "signed_in": True, "account": "Google account", "models": families(listing)}


def Login() -> CliLogin:
    path = cli()
    if not path:
        raise Refused("not_installed", NOT_INSTALLED)
    return CliLogin([path, "login"], cli_env(path), HOSTS, takes_code=False)


class Antigravity(Agent):
    id, name = ID, NAME

    def __init__(self, *a, **kw):
        super().__init__(*a, **kw)
        self.rpc: Rpc | None = None
        self.text = self.thought = ""
        self.done: set[str] = set()
        self.turns: set[asyncio.Task] = set()
        self.open_prompts = 0
        self.usual: str | None = None  # the thinking level a session starts with

    def plain(self, text: str) -> str:
        low = text.lower()
        if any(w in low for w in ("authentication required", "auth_required", "unauthenticated", "not logged in", "sign in")):
            return NOT_SIGNED_IN
        if "subscription_required" in low:
            return "Your Google account's plan doesn't include Antigravity. See antigravity.google/docs/plans."
        return text

    def folder(self, cwd: str) -> Path:
        """Where its session runs: a folder of ours, the same each time for a design. It makes
        folders of its own where it runs, and its own file tools are not for the design."""
        d = self.kit.home / "antigravity" / hashlib.sha256(str(Path(cwd).resolve()).encode()).hexdigest()[:16]
        d.mkdir(parents=True, exist_ok=True)
        return d

    async def open(self, cfg: dict) -> None:
        where = str(self.folder(cfg["cwd"]))
        self.rpc = await connect(self.event, self.request, self.died, where)
        servers = []
        for name, s in cfg["servers"].items():
            if s.get("type") == "http":
                servers.append({"type": "http", "name": name, "url": s["url"], "headers": [{"name": k, "value": v} for k, v in s["headers"].items()]})
            else:
                servers.append({"name": name, "command": s["command"], "args": s["args"], "env": []})
        note = ("\n\nIn this session the shell tool is named `mcp_ploceus_shell`. Your own tools for running commands and editing files do not see the "
                "design and are turned down: use `mcp_ploceus_shell`.\n")
        params = {"cwd": where, "mcpServers": servers,
                  "_meta": {"antigravity": {"systemPrompt": {"append": cfg["prompt"] + note}, "eagerMcpServers": [s["name"] for s in servers]}}}
        try:
            if cfg.get("resume"):
                try:
                    r = await self.rpc.call("session/resume", {"sessionId": cfg["resume"], **params})
                    r["sessionId"] = cfg["resume"]
                except RpcError as e:
                    if self.plain(str(e)) == NOT_SIGNED_IN:
                        raise
                    raise LookupError(str(e))
            else:
                r = await self.rpc.call("session/new", params)
        except RpcError as e:
            if e.code == -32000 or self.plain(str(e)) == NOT_SIGNED_IN:
                raise Refused("not_signed_in", NOT_SIGNED_IN)
            raise
        self.session_id = r["sessionId"]
        self.options = {o["id"]: o for o in r.get("configOptions") or []}
        self.usual = self.current("thought_level")
        await self.choose(cfg)
        self.session(self.current("model"))

    def current(self, option: str) -> str | None:
        return self.options.get(option, {}).get("currentValue")

    async def choose(self, cfg: dict) -> None:
        for option, value in (("model", cfg.get("model")), ("thought_level", self.usual if cfg.get("effort") == "default" else cfg.get("effort"))):
            offered = [v.get("value") for v in self.options.get(option, {}).get("options") or []]
            if value and value != self.current(option):
                if value in offered:
                    r = await self.rpc.call("session/set_config_option", {"sessionId": self.session_id, "configId": option, "value": value})
                    # (A model has its own thinking levels.)
                    self.options.update({o["id"]: o for o in r.get("configOptions") or []})
                elif option == "model":
                    raise Refused("model", f"Antigravity doesn't offer {value} on this account now. Pick another model.")

    async def adopt(self, msg: dict) -> None:
        await self.choose({**self.cfg, **{k: msg[k] for k in ("model", "effort") if msg.get(k)}})

    async def close(self) -> None:
        for t in self.turns:
            t.cancel()
        self.turns.clear()
        rpc, self.rpc = self.rpc, None
        if rpc:
            await rpc.close()

    @staticmethod
    def prompt(blocks: list) -> list:
        return [{"type": "image", "mimeType": b["mimeType"], "data": b["data"]} if b["type"] == "image" else {"type": "text", "text": b["text"]} for b in blocks]

    def send(self, blocks: list) -> asyncio.Future:
        self.open_prompts += 1
        return self.rpc.ask("session/prompt", {"sessionId": self.session_id, "prompt": self.prompt(blocks)})

    async def begin(self, blocks: list, mid: str) -> None:
        self.text = self.thought = ""
        self.open_prompts = 0
        answer = self.send(blocks)
        self.take([mid])
        self._keep(self.watch(answer))

    def _keep(self, coro) -> None:
        t = asyncio.create_task(coro)
        self.turns.add(t)
        t.add_done_callback(self.turns.discard)

    async def watch(self, answer: asyncio.Future, steer: tuple[str, list] | None = None) -> None:
        """A prompt's answer comes when it is over. One sent while another runs joins its turn: the
        first is then answered at once and the work goes on under the second, so the turn is over
        with the last answer."""
        error, why = "", None
        try:
            why = (await answer).get("stopReason")
        except ConnectionError:
            return  # `died` says so
        except RpcError as e:
            if steer:
                # (It takes none while it waits for an answer to a question of its own.)
                self.later.append(steer)
            else:
                error = self.plain(str(e))
        else:
            if steer:
                self.take([steer[0]])
        self.open_prompts -= 1
        if self.open_prompts > 0:
            if why:  # what was sent since has joined the turn
                waiting = [m for m, _ in self.later]
                self.take([p for p in self.pending if p not in waiting])
            return
        self.flush()
        error = error or {"refusal": "Antigravity declined to continue with this.",
                          "max_tokens": "The reply grew past the model's limit. Send another message to carry on."}.get(why, "")
        if why == "cancelled":
            self.stopped = True
        model = self.current("model")
        await self.turn_over("success" if not error else "error_during_execution", error, models=[model] if model else [])

    async def steer(self, blocks: list, mid: str) -> None:
        if self.running and self.open_prompts > 0:
            self._keep(self.watch(self.send(blocks), (mid, blocks)))
        elif self.running:  # the turn is over but for Ploceus's own check of the design
            self.later.append((mid, blocks))
        else:
            self.running = True
            await self.begin(blocks, mid)

    async def cancel(self) -> None:
        self.rpc.notify("session/cancel", {"sessionId": self.session_id})

    async def request(self, method: str, p: dict) -> dict:
        """Its tools ask before they run. Ploceus's own are allowed; the rest are turned down."""
        if method != "session/request_permission":
            raise RuntimeError(f"Ploceus does not answer {method}")
        ours = bool(OWN_TOOL.match(str((p.get("toolCall") or {}).get("name", ""))))
        want = "allow_once" if ours else "reject_once"
        pick = next((o for o in p.get("options") or [] if o.get("kind") == want), None)
        return {"outcome": {"outcome": "selected", "optionId": pick["optionId"]} if pick else {"outcome": "cancelled"}}

    def flush(self) -> None:
        """The reply and the thinking come in pieces only: whole once something else begins."""
        if self.thought.strip():
            self.out("thinking", text=self.thought)
        self.thought = ""
        text, self.text = self.text, ""
        self.say(text)

    async def event(self, method: str, p: dict) -> None:
        if method != "session/update" or p.get("sessionId") != self.session_id or not self.running:
            return
        u = p.get("update") or {}
        kind = u.get("sessionUpdate")
        if kind == "agent_message_chunk":
            if self.thought:
                self.flush()
            t = (u.get("content") or {}).get("text", "")
            self.text += t
            if t:
                self.out("text_delta", text=t)
        elif kind == "agent_thought_chunk":
            if self.text:
                self.flush()
            t = (u.get("content") or {}).get("text", "")
            self.thought += t
            if t:
                self.out("thinking_delta", text=t)
        elif kind in ("tool_call", "tool_call_update"):
            id_ = u.get("toolCallId", "")
            if id_ not in self.tools:
                self.flush()
                own = OWN_TOOL.match(str(u.get("name") or ""))
                args = u.get("rawInput")
                args = {k: v for k, v in args.items() if k != "toolSummary"} if isinstance(args, dict) else {}
                self.tool_use(id_, f"mcp__{own[1]}__{own[2]}" if own else str(u.get("name") or u.get("title") or "tool"), args)
            if u.get("status") in ("completed", "failed") and id_ not in self.done:
                self.done.add(id_)
                text, images = result_text([c.get("content") for c in u.get("content") or [] if c.get("type") == "content"])
                if not text and u.get("rawOutput") is not None:
                    raw = u["rawOutput"]
                    text = raw if isinstance(raw, str) else json.dumps(raw)
                self.tool_result(id_, text, images, u["status"] == "failed")
        elif kind == "config_option_update":
            self.options.update({o["id"]: o for o in u.get("configOptions") or []})
