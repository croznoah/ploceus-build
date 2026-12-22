"""Running the agent evals on other models through OpenRouter's Anthropic-compatible endpoint
(`--model openrouter:openai/gpt-6.2-sol`), with the key in OPENROUTER_API_KEY or
~/.config/ploceus-eval/openrouter-key. OpenRouter guarantees this endpoint only for Claude, so
another model may handle the tools badly. For the evals only: the app runs each provider's own CLI.
"""

from __future__ import annotations

import json
import os
from pathlib import Path

OPENROUTER = "openrouter:"
OPENROUTER_URL = "https://openrouter.ai/api"
KEY_FILE = Path(os.path.expanduser("~/.config/ploceus-eval/openrouter-key"))
NO_KEY = "no OpenRouter key: save it in ~/.config/ploceus-eval/openrouter-key (chmod 600), or set OPENROUTER_API_KEY"


def model(model: str | None) -> str | None:
    """The OpenRouter model id in `openrouter:<id>`; None for Claude's own models."""
    return model[len(OPENROUTER):] if model and model.startswith(OPENROUTER) else None


def env(env: dict[str, str], model: str, key_file: Path = KEY_FILE) -> bool:
    """Point the CLI at OpenRouter for `model`: its key and nothing of the Claude login, every
    model slot (main, background, subagents) on this model. False, env untouched, with no key."""
    key = env.get("OPENROUTER_API_KEY") or ""
    if not key and key_file.is_file():
        key = key_file.read_text().strip()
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


def prices() -> dict[str, dict]:
    """OpenRouter's prices per token by model id (its public model list; no key needed)."""
    import urllib.request
    with urllib.request.urlopen("https://openrouter.ai/api/v1/models", timeout=15) as r:
        data = json.load(r).get("data") or []
    return {m["id"]: m.get("pricing") or {} for m in data if m.get("id")}


def cost(usage: dict, price: dict) -> float:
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
