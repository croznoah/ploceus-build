"""A custom endpoint: OpenRouter, a company gateway, or a model server on this computer.

It needs a program to do the agent's work, so it runs through Claude Code (an endpoint that speaks
Anthropic's Messages API) or Codex (OpenAI's Responses API), whichever Settings says. That program
gets a folder of its own for settings and sessions and none of the user's sign-ins, so a Claude or
ChatGPT login never goes to someone else's server, and the endpoint's key goes nowhere else.

The app keeps the address, key and models in the file `PLOCEUS_ENDPOINT` names (`ui/src/endpoint.rs`).
"""

from __future__ import annotations

import asyncio
import json
import os
import re
import urllib.error
import urllib.request
from pathlib import Path
from urllib.parse import urlsplit

from . import claude, codex
from .common import Refused, cli_env

ID, NAME = "endpoint", "Custom endpoint"
INSTALL = ""
NOT_SET = "The custom endpoint isn't set up. Add it in Settings, then send your message again."
REFUSED = "The endpoint didn't accept the key. Check it in Settings."
KEY_VAR = "PLOCEUS_ENDPOINT_KEY"
LISTED = 20  # with no models named, a server's own list is used when it is no longer than this


def load() -> dict | None:
    try:
        c = json.loads(Path(os.environ.get("PLOCEUS_ENDPOINT") or "").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    return c if isinstance(c, dict) and c.get("url") else None


def addresses(url: str) -> tuple[str, str]:
    """The address as Claude Code takes it (it adds `/v1/messages`) and as Codex does (it adds
    `/responses`), from whichever form the user pasted."""
    url = re.sub(r"/(messages|responses|chat/completions|models)$", "", url.strip().rstrip("/")).rstrip("/")
    versioned = re.search(r"/v\d+[a-z0-9]*(/|$)", urlsplit(url).path)
    return re.sub(r"/v1$", "", url), url if versioned else url + "/v1"


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """The key is for this address only."""

    def redirect_request(self, *a, **kw):
        return None


def get(url: str, key: str) -> dict:
    headers = {"User-Agent": "ploceus", "Accept": "application/json"}
    if key:
        headers.update({"Authorization": f"Bearer {key}", "x-api-key": key, "anthropic-version": "2023-06-01"})
    with urllib.request.build_opener(NoRedirect).open(urllib.request.Request(url, headers=headers), timeout=15) as r:
        d = json.loads(r.read(16 << 20))
        return d if isinstance(d, dict) else {}


def check(c: dict) -> tuple[str | None, list[dict]]:
    """What is wrong with the endpoint, if anything, and the models it lists (many list none)."""
    base, key = addresses(c["url"])[1], c.get("key") or ""
    try:
        if urlsplit(base).hostname == "openrouter.ai":
            get(base + "/key", key)  # (its list of models is open to all, and says nothing of the key)
        found = get(base + "/models", key).get("data") or []
    except urllib.error.HTTPError as e:
        e.close()
        return (REFUSED if e.code in (401, 403) else None if e.code < 500 else f"The endpoint answered with an error ({e.code})."), []
    except ValueError:
        return None, []  # no list there
    except OSError as e:
        return f"Couldn't reach the endpoint: {getattr(e, 'reason', e)}", []
    return None, [m for m in found if isinstance(m, dict) and m.get("id")]


def via(c: dict):
    return codex if c.get("via") == "codex" else claude


async def status() -> dict:
    c = load()
    if not c:
        return {"installed": False}
    m = via(c)
    out = {"installed": True, "signed_in": False, "account": urlsplit(c["url"]).hostname or ""}
    if not m.cli():
        return {**out, "problem": m.NOT_INSTALLED}
    problem, listed = await asyncio.to_thread(check, c)
    if problem:
        return {**out, "problem": problem}
    names = {x["id"]: x.get("name") or x.get("display_name") or x["id"] for x in listed}
    ids = c.get("models") or (list(names) if len(names) <= LISTED else [])
    if not ids:
        return {**out, "problem": "Name at least one model to use from this endpoint."}
    if names and (gone := [i for i in ids if i not in names and not i.startswith("~")]):
        return {**out, "problem": f"The endpoint doesn't list {gone[0]}. Check the model's name."}
    return {**out, "signed_in": True, "models": [{"id": i, "label": names.get(i, i), "default": n == 0, "efforts": None} for n, i in enumerate(ids)]}


def Login():
    raise Refused("login", NOT_SET)


def without_logins(env: dict[str, str]) -> dict[str, str]:
    """No other key or sign-in for a model, and no setting that would send the work elsewhere."""
    return {k: v for k, v in env.items() if not k.startswith(("ANTHROPIC_", "CLAUDE_CODE_", "OPENAI_", "CODEX_", "GEMINI_", "GOOGLE_API_", "OPENROUTER_"))}


async def ready(c: dict) -> None:
    """Said at once: with a wrong key the programs try again and again before they give up."""
    problem, _ = await asyncio.to_thread(check, c)
    if problem:
        raise Refused("not_signed_in" if problem == REFUSED else "connect", problem)


class ViaClaude(claude.Claude):
    id, name = ID, NAME
    signed_out = REFUSED

    def __init__(self, *a, conf: dict, **kw):
        kw.setdefault("session_exists", self.has_session)
        super().__init__(*a, **kw)
        self.conf = conf

    def folder(self) -> Path:
        return self.kit.home / "endpoint" / "claude"

    def has_session(self, session: str, cwd: str) -> bool:
        return any((self.folder() / "projects").glob(f"*/{session}.jsonl"))

    def cli_env(self, path: str) -> dict[str, str]:
        env = without_logins(super().cli_env(path))
        self.folder().mkdir(parents=True, exist_ok=True)
        model = self.cfg.get("model") or (self.conf.get("models") or [""])[0]
        env.update({
            "CLAUDE_CONFIG_DIR": str(self.folder()),
            "ANTHROPIC_BASE_URL": addresses(self.conf["url"])[0],
            # (Empty, not missing: else it looks for a login. A server with no key ignores this one.)
            "ANTHROPIC_AUTH_TOKEN": self.conf.get("key") or "none",
            "ANTHROPIC_API_KEY": "",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1",
        })
        # Every job it gives a model, small ones too, goes to one the endpoint has.
        if model:
            env.update({k: model for k in ("ANTHROPIC_MODEL", "ANTHROPIC_DEFAULT_OPUS_MODEL", "ANTHROPIC_DEFAULT_SONNET_MODEL",
                                           "ANTHROPIC_DEFAULT_HAIKU_MODEL", "ANTHROPIC_SMALL_FAST_MODEL", "CLAUDE_CODE_SUBAGENT_MODEL")})
        return env

    async def open(self, cfg: dict) -> None:
        await ready(self.conf)
        self.cfg = cfg  # (`cli_env` needs the model)
        await super().open(cfg)

    def reconnects(self, msg: dict) -> bool:
        return super().reconnects(msg) or bool(msg.get("model") and msg["model"] != self.cfg.get("model"))

    def turn_usage(self, m):
        return None, super().turn_usage(m)[1]  # it prices everything as Anthropic does


class ViaCodex(codex.Codex):
    id, name = ID, NAME
    signed_out = REFUSED

    def __init__(self, *a, conf: dict, **kw):
        super().__init__(*a, **kw)
        self.conf = conf

    def launch(self) -> tuple[list[str], dict[str, str]]:
        home = self.kit.home / "endpoint" / "codex"
        home.mkdir(parents=True, exist_ok=True)
        env = without_logins(cli_env(codex.cli()))
        env.update({"CODEX_HOME": str(home), KEY_VAR: self.conf.get("key") or "none"})
        p = "model_providers.ploceus_endpoint"
        settings = {"model_provider": "ploceus_endpoint", f"{p}.name": "Custom endpoint", f"{p}.base_url": addresses(self.conf["url"])[1],
                    f"{p}.env_key": KEY_VAR, f"{p}.wire_api": "responses"}
        return [x for k, v in settings.items() for x in ("-c", f"{k}={json.dumps(v)}")], env


    async def open(self, cfg: dict) -> None:
        await ready(self.conf)
        await super().open(cfg)


def make(*a, **kw):
    """The agent for a chat, as the endpoint is set up now."""
    c = load()
    if not c:
        raise Refused("not_signed_in", NOT_SET)
    return (ViaCodex if via(c) is codex else ViaClaude)(*a, conf=c, **kw)


make.id = ID
