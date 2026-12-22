"""The coding agents Ploceus can work with, each through the CLI its user installed and signed in to,
and a custom endpoint through one of them.

A new one needs a module here with `ID`, `NAME`, `INSTALL`, `status()` and `Login()`, an `Agent`
(see `common.Agent`), a line below, and its mark in `ui/src/providers.rs`.
"""

from . import antigravity, claude, codex, endpoint

MODULES = {m.ID: m for m in (claude, codex, antigravity, endpoint)}
AGENTS = {claude.ID: claude.Claude, codex.ID: codex.Codex, antigravity.ID: antigravity.Antigravity, endpoint.ID: endpoint.make}
