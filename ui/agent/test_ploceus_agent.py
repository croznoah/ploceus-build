"""The sidecar's protocol, against a fake SDK client (no CLI, no network, no cost).

    "<venv>/bin/python" -m unittest ui/agent/test_ploceus_agent.py

Messages are the SDK's own types, so a change in their shape shows here.
"""

import asyncio
import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import ploceus_agent as pa  # noqa: E402
from claude_agent_sdk import (  # noqa: E402
    AssistantMessage,
    ResultMessage,
    SystemMessage,
    TextBlock,
    ThinkingBlock,
    ToolResultBlock,
    ToolUseBlock,
    UserMessage,
)
from claude_agent_sdk.types import StreamEvent  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
KIT = REPO / "agent-eval" / "kit"
SECRET = "sk-ant-oat01-NOT-A-REAL-TOKEN-0123456789"


class FakeClient:
    def __init__(self, opts, account=None):
        self.opts = opts
        self.account = account or {"tokenSource": "CLAUDE_CODE_OAUTH_TOKEN", "apiProvider": "firstParty"}
        self.inbox: asyncio.Queue = asyncio.Queue()
        self.sent: list[dict] = []
        self.calls: list[str] = []
        self.connected = False

    async def connect(self):
        self.connected = True
        self.calls.append("connect")

    async def get_server_info(self):
        return {"account": self.account}

    async def query(self, prompt, session_id="default"):
        async for m in prompt:
            self.sent.append(m)

    async def receive_messages(self):
        while True:
            m = await self.inbox.get()
            if m is None:
                return
            yield m

    async def interrupt(self):
        self.calls.append("interrupt")

    async def set_model(self, model=None):
        self.calls.append(f"set_model:{model}")

    async def disconnect(self):
        self.connected = False
        self.calls.append("disconnect")
        await self.inbox.put(None)


def result(uuids, session="sess-1", reason="completed", **kw):
    base = dict(subtype="success", duration_ms=1200, duration_api_ms=1000, is_error=False, num_turns=2, session_id=session,
                total_cost_usd=0.0123, result="Done.", terminal_reason=reason, user_message_uuids=uuids)
    base.update(kw)
    return ResultMessage(**base)


class SidecarTest(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        tmp = Path(self.tmp.name)
        self.design = tmp / "design"
        self.design.mkdir()
        self.token = tmp / "oauth-token"
        self.token.write_text(SECRET + "\n")
        ploceus = tmp / "ploceus"
        ploceus.write_text("#!/bin/sh\n")
        self.kit = pa.Kit(KIT, ploceus, tmp / "home")
        self.buf = io.StringIO()
        self.out = pa.Out(self.buf)
        self.clients: list[FakeClient] = []
        self.account = None
        from unittest.mock import patch
        available = patch.object(pa.workbench, "available", return_value=True)
        available.start()
        self.addCleanup(available.stop)

        def make(opts):
            c = FakeClient(opts, self.account)
            self.clients.append(c)
            return c

        self.known_sessions = {"sess-old", "sess-1"}
        self.agent = pa.Agent(self.kit, self.out, make_client=make, env={"PATH": "/usr/bin", "HOME": str(tmp)}, token_file=self.token,
                              session_exists=lambda sid, cwd: sid in self.known_sessions)

    async def asyncTearDown(self):
        await self.agent.disconnect()
        self.tmp.cleanup()

    def lines(self):
        return [json.loads(l) for l in self.buf.getvalue().splitlines()]

    def of(self, kind):
        return [l for l in self.lines() if l["type"] == kind]

    async def settle(self):
        await asyncio.sleep(0.02)
        for _ in range(5):
            await asyncio.sleep(0)

    async def send(self, text, uuid, **kw):
        msg = {"type": "user", "text": text, "uuid": uuid, "cwd": str(self.design), "model": "sonnet", "effort": "low"}
        msg.update(kw)
        await self.agent.handle(msg)

    async def test_attachments(self):
        source = Path(self.tmp.name) / "sample"
        source.write_bytes(b"\x00binary")
        file = {"name": "../test.data", "path": str(source)}
        await self.send("", "u1", attachments=[file, dict(file, preview=str(source), camera="Camera eye and crop")])
        blocks = self.clients[0].sent[0]["message"]["content"]
        self.assertEqual([b["type"] for b in blocks], ["text", "text", "text", "image"])
        self.assertEqual(blocks[2]["text"], "Camera eye and crop")
        self.assertEqual(blocks[3]["source"]["media_type"], "image/png")
        bench = self.agent.cfg["bench"]
        copies = list(bench.attachments.glob("*/test.data"))
        self.assertEqual(len(copies), 2)
        for copy in copies:
            self.assertEqual(copy.read_bytes(), source.read_bytes())
            self.assertIn(f"/attachments/{copy.parent.name}/test.data", str(blocks))
        self.assertFalse(list(self.design.iterdir()))

    async def test_connects_like_the_harness(self):
        await self.send("a 20 mm cube", "u1")
        self.assertEqual(len(self.clients), 1)
        o = self.clients[0].opts
        self.assertEqual(o.tools, [])
        self.assertEqual(o.allowed_tools, ["mcp__ploceus__shell"])
        self.assertEqual(o.permission_mode, "dontAsk")
        self.assertEqual(o.mcp_servers, {"ploceus": self.agent.cfg["bench"].server()})
        self.assertTrue(o.strict_mcp_config)
        self.assertEqual(o.setting_sources, ["project"])
        self.assertEqual(o.system_prompt, (KIT / "system_freehand.md").read_text())
        self.assertEqual(o.cwd, str(self.design))
        self.assertEqual((o.model, o.effort), ("sonnet", "low"))
        self.assertEqual(o.env["CLAUDE_CODE_OAUTH_TOKEN"], SECRET)
        self.assertTrue(o.env["PATH"].startswith(str(self.kit.bin)))
        self.assertFalse((self.design / ".claude").exists())
        self.assertEqual(self.clients[0].sent[0]["message"]["content"], "a 20 mm cube")
        self.assertEqual(self.clients[0].sent[0]["uuid"], "u1")
        self.assertEqual([l["state"] for l in self.of("status")], ["connecting", "ready"])
        self.assertNotIn(SECRET, self.buf.getvalue())

    async def test_errors_cleanly_when_sandbox_unavailable(self):
        from unittest.mock import patch
        with patch.object(pa.workbench, "available", return_value=False):
            await self.send("a 20 mm cube", "u1")
        self.assertEqual(self.clients, [])
        self.assertTrue(self.of("error"))
        self.assertIn("sandbox", self.of("error")[0]["message"].lower())

    async def test_one_review_then_disclose(self):
        await self.send("a cube", "u1")
        c = self.clients[0]
        self.agent.cfg["bench"].check = lambda: [pa.workbench.text("missing comparison")]
        await c.inbox.put(result(["u1"]))
        await self.settle()
        self.assertEqual(len(c.sent), 2)
        self.assertFalse(self.of("result"))
        await c.inbox.put(result([c.sent[-1]["uuid"]]))
        await self.settle()
        self.assertEqual(len(c.sent), 2)
        self.assertIn("incomplete", self.of("result")[0]["text"])
        self.assertTrue(self.of("result")[0]["idle"])

    async def test_another_file_is_named_in_the_prompt(self):
        await self.send("hi", "u1", file="bracket.weave")
        self.assertTrue(self.clients[0].opts.system_prompt.startswith(self.kit.system))
        self.assertIn("`bracket.weave`", self.clients[0].opts.system_prompt)

    async def test_streams_a_turn(self):
        await self.send("a 20 mm cube with a 5 mm hole", "u1")
        c = self.clients[0]
        for m in [
            SystemMessage(subtype="init", data={"session_id": "sess-1", "model": "claude-sonnet-5"}),
            StreamEvent(uuid="e1", session_id="sess-1", event={"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "Plan"}}, user_message_uuids=["u1"]),
            AssistantMessage(content=[ThinkingBlock(thinking="Plan it", signature="s")], model="m"),
            StreamEvent(uuid="e2", session_id="sess-1", event={"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Writ"}}),
            AssistantMessage(content=[TextBlock(text="Writing it.")], model="m"),
            AssistantMessage(content=[ToolUseBlock(id="t1", name="Write", input={"file_path": "design.weave", "content": "part a {}"})], model="m"),
            UserMessage(content=[ToolResultBlock(tool_use_id="t1", content="File created", is_error=None)]),
            AssistantMessage(content=[ToolUseBlock(id="t2", name=pa.workbench.SHELL, input={})], model="m"),
            UserMessage(content=[ToolResultBlock(tool_use_id="t2", content=[{"type": "text", "text": "built in 3 ms, 1 part\nSaved design.weave"}, {"type": "image", "data": "AAAA", "mimeType": "image/png"}])]),
            # A sub-agent's messages stay out of the chat.
            AssistantMessage(content=[TextBlock(text="inner")], model="m", parent_tool_use_id="t9"),
            AssistantMessage(content=[TextBlock(text="Done: a 20 mm cube.")], model="m"),
            result(["u1"]),
        ]:
            await c.inbox.put(m)
        await self.settle()
        kinds = [l["type"] for l in self.lines() if l["type"] != "status"]
        self.assertEqual(kinds, ["session", "taken", "thinking_delta", "thinking", "text_delta", "text", "tool_use", "tool_result",
                                 "tool_use", "tool_result", "wrote", "built", "text", "result"])
        self.assertEqual(self.of("session")[0]["session_id"], "sess-1")
        tr = self.of("tool_result")[1]
        self.assertEqual((tr["text"], tr["images"]), ("built in 3 ms, 1 part\nSaved design.weave", 1))
        self.assertNotIn("AAAA", self.buf.getvalue())
        self.assertEqual(self.of("built")[0]["file"], str((self.design / "design.weave").resolve()))
        r = self.of("result")[0]
        self.assertTrue(r["idle"])
        self.assertEqual((r["cost_usd"], r["session_id"]), (0.0123, "sess-1"))
        self.assertNotIn("inner", [l.get("text") for l in self.lines()])

    async def test_steering_and_stop(self):
        await self.send("make a box", "u1")
        c = self.clients[0]
        await c.inbox.put(SystemMessage(subtype="init", data={"session_id": "sess-1"}))
        await self.settle()
        # Sent while the agent works: same session, no reconnect, even with other settings.
        await self.send("make it taller", "u2", effort="high")
        self.assertEqual(len(self.clients), 1)
        self.assertEqual([m["uuid"] for m in c.sent], ["u1", "u2"])
        # The first turn ends without having taken in the second message: still busy.
        await c.inbox.put(result(["u1"]))
        await self.settle()
        self.assertFalse(self.of("result")[-1]["idle"])
        await c.inbox.put(StreamEvent(uuid="e", session_id="sess-1", event={"type": "message_start"}, user_message_uuids=["u2"]))
        await self.settle()
        self.assertEqual(self.of("taken")[-1]["uuids"], ["u2"])
        await self.agent.handle({"type": "interrupt"})
        self.assertIn("interrupt", c.calls)
        await c.inbox.put(result([], reason="aborted_streaming", subtype="error_during_execution", is_error=True, errors=["interrupted"]))
        await self.settle()
        self.assertTrue(self.of("result")[-1]["idle"])
        # Idle: stop does nothing.
        await self.agent.handle({"type": "interrupt"})
        self.assertEqual(c.calls.count("interrupt"), 1)

    async def test_model_and_effort_changes(self):
        await self.send("one", "u1")
        c = self.clients[0]
        await c.inbox.put(SystemMessage(subtype="init", data={"session_id": "sess-1"}))
        await c.inbox.put(result(["u1"]))
        await self.settle()
        await self.send("two", "u2", model="opus")
        self.assertIn("set_model:opus", c.calls)
        self.assertEqual(len(self.clients), 1)
        await c.inbox.put(result(["u2"]))
        await self.settle()
        # Effort is fixed per connection: reconnect, resuming the session.
        await self.send("three", "u3", model="opus", effort="xhigh")
        self.assertEqual(len(self.clients), 2)
        self.assertIn("disconnect", c.calls)
        o = self.clients[1].opts
        self.assertEqual((o.resume, o.effort, o.model), ("sess-1", "xhigh", "opus"))

    async def test_resume_from_the_app(self):
        await self.send("again", "u1", resume="sess-old")
        self.assertEqual(self.clients[0].opts.resume, "sess-old")

    async def test_resume_lost(self):
        await self.send("again", "u1", resume="sess-gone")
        self.assertEqual(self.of("resume_lost")[0]["session_id"], "sess-gone")
        self.assertIsNone(self.clients[0].opts.resume)
        self.assertEqual(self.clients[0].sent[0]["uuid"], "u1")

    async def test_resume_refused_by_the_cli(self):
        made = []

        def make(opts):
            c = FakeClient(opts)
            made.append(c)
            if opts.resume:
                async def fail():
                    raise RuntimeError("No conversation found")
                c.connect = fail
            return c

        self.agent.make_client = make
        await self.send("again", "u1", resume="sess-old")
        self.assertEqual([c.opts.resume for c in made], ["sess-old", None])
        self.assertEqual(len(self.of("resume_lost")), 1)
        self.assertEqual(self.of("error"), [])
        self.assertEqual(made[1].sent[0]["uuid"], "u1")

    async def test_turn_cost_and_models(self):
        await self.send("one", "u1")
        c = self.clients[0]
        await c.inbox.put(result(["u1"], total_cost_usd=0.05, model_usage={"claude-sonnet-5-5": {"costUSD": 0.049}, "claude-haiku-5-5": {"costUSD": 0.001}}))
        await self.settle()
        await self.send("two", "u2")
        # The SDK's totals add up over the connection: each turn is the difference.
        await c.inbox.put(result(["u2"], total_cost_usd=0.08, model_usage={"claude-sonnet-5-5": {"costUSD": 0.079}, "claude-haiku-5-5": {"costUSD": 0.001}}))
        await self.settle()
        r1, r2 = self.of("result")
        self.assertAlmostEqual(r1["cost_usd"], 0.05)
        self.assertEqual(r1["models"], ["claude-sonnet-5-5", "claude-haiku-5-5"])
        self.assertAlmostEqual(r2["cost_usd"], 0.03)
        self.assertEqual(r2["models"], ["claude-sonnet-5-5"])

    async def test_models(self):
        class Listed(FakeClient):
            async def get_server_info(self):
                return {"models": [{"value": "sonnet", "resolvedModel": "claude-sonnet-5-5"}, {"value": "opus", "resolvedModel": "claude-opus-5-5"}, {"value": "default"}]}

        made = []
        self.agent.make_client = lambda opts: made.append(Listed(opts)) or made[-1]
        await self.agent.handle({"type": "models"})
        self.assertEqual(self.of("models")[0]["models"], [{"alias": "sonnet", "id": "claude-sonnet-5-5"}, {"alias": "opus", "id": "claude-opus-5-5"}])
        self.assertEqual(made[0].calls, ["connect", "disconnect"])
        self.assertEqual(made[0].sent, [])

    async def test_check(self):
        class Checked(FakeClient):
            async def get_server_info(self):
                return {"account": {"tokenSource": "CLAUDE_CODE_OAUTH_TOKEN"}, "commands": [{"name": "ploceus-shapes"}, {"name": "compact"}]}

            async def get_mcp_status(self):
                return {"mcpServers": [{"name": "ploceus", "status": "connected", "tools": [{"name": "build"}]}]}

        self.agent.make_client = lambda opts: Checked(opts)
        await self.agent.handle({"type": "check", "cwd": str(self.design)})
        c = self.of("check")[0]
        self.assertEqual(c["skills"], ["ploceus-shapes"])
        self.assertEqual(c["mcp"], {"ploceus": {"status": "connected", "tools": ["build"]}})
        self.assertEqual(c["token_source"], "CLAUDE_CODE_OAUTH_TOKEN")
        self.assertIsNone(self.agent.client)
        self.assertNotIn(SECRET, self.buf.getvalue())

    async def test_not_signed_in(self):
        self.token.unlink()
        self.account = {"tokenSource": "none", "apiProvider": "firstParty"}
        await self.send("hello", "u1")
        err = self.of("error")
        self.assertEqual(err[0]["kind"], "not_signed_in")
        self.assertIn("not signed in", err[0]["message"])
        self.assertIsNone(self.agent.client)
        self.assertEqual(self.clients[0].sent, [])

    def openrouter_agent(self, key: str | None):
        """The agent with an OpenRouter key file (or none) and a fixed price list."""
        f = Path(self.tmp.name) / "openrouter-key"
        if key:
            f.write_text(key + "\n")
        self.agent.openrouter_key_file = f
        self.agent.fetch_prices = lambda: {"openai/gpt-6.2-sol": {"prompt": "0.000002", "completion": "0.00001", "input_cache_read": "0.0000002"}}

    async def test_openrouter_gets_its_key_and_never_the_claude_login(self):
        self.openrouter_agent("sk-or-NOT-REAL")
        await self.send("a 20 mm cube", "u1", model="openrouter:openai/gpt-6.2-sol")
        o = self.clients[0].opts
        self.assertEqual(o.model, "openai/gpt-6.2-sol")
        self.assertEqual(o.env["ANTHROPIC_BASE_URL"], "https://openrouter.ai/api")
        self.assertEqual(o.env["ANTHROPIC_AUTH_TOKEN"], "sk-or-NOT-REAL")
        self.assertEqual(o.env["ANTHROPIC_API_KEY"], "")
        self.assertEqual(o.env["ANTHROPIC_SMALL_FAST_MODEL"], "openai/gpt-6.2-sol")
        self.assertNotIn("CLAUDE_CODE_OAUTH_TOKEN", o.env)
        self.assertNotIn(SECRET, json.dumps(o.env))
        self.assertNotIn("sk-or-NOT-REAL", self.buf.getvalue())

    async def test_openrouter_without_a_key_says_where_it_goes(self):
        self.openrouter_agent(None)
        await self.send("hello", "u1", model="openrouter:openai/gpt-6.2-sol")
        err = self.of("error")
        self.assertEqual(err[0]["kind"], "no_openrouter_key")
        self.assertIn("openrouter-key", err[0]["message"])
        self.assertEqual(self.clients, [])

    async def test_switching_to_openrouter_reconnects(self):
        self.openrouter_agent("sk-or-NOT-REAL")
        await self.send("hello", "u1")
        c = self.clients[0]
        await c.inbox.put(SystemMessage(subtype="init", data={"session_id": "sess-1"}))
        await c.inbox.put(result(["u1"]))
        await self.settle()
        await self.send("now you", "u2", model="openrouter:openai/gpt-6.2-sol")
        self.assertEqual(len(self.clients), 2)
        self.assertNotIn("set_model:openrouter:openai/gpt-6.2-sol", c.calls)
        self.assertEqual(self.clients[1].opts.resume, "sess-1")
        self.assertEqual(self.clients[1].opts.env["ANTHROPIC_BASE_URL"], "https://openrouter.ai/api")

    async def test_openrouter_cost_from_its_prices(self):
        self.openrouter_agent("sk-or-NOT-REAL")
        await self.send("hello", "u1", model="openrouter:openai/gpt-6.2-sol")
        c = self.clients[0]
        usage = {"openai/gpt-6.2-sol": {"inputTokens": 1000, "outputTokens": 2000, "cacheReadInputTokens": 10000, "cacheCreationInputTokens": 0, "costUSD": 9.99}}
        await c.inbox.put(result(["u1"], total_cost_usd=9.99, model_usage=usage))
        await self.settle()
        r = self.of("result")[-1]
        self.assertAlmostEqual(r["cost_usd"], 1000 * 2e-6 + 2000 * 1e-5 + 10000 * 2e-7)
        self.assertEqual(r["models"], ["openai/gpt-6.2-sol"])

    async def test_cli_dies_mid_turn(self):
        await self.send("hello", "u1")
        c = self.clients[0]
        await c.inbox.put(None)  # the stream ends
        await self.settle()
        r = self.of("result")[-1]
        self.assertTrue(r["is_error"] and r["idle"])
        self.assertIsNone(self.agent.client)

    async def test_serve_reads_lines(self):
        q: asyncio.Queue = asyncio.Queue()
        for line in ['not json', json.dumps({"type": "nope"}), json.dumps({"type": "quit"})]:
            q.put_nowait(line)
        await pa.serve(self.agent, q)
        self.assertEqual([e["kind"] for e in self.of("error")], ["protocol", "protocol"])


class EnvTest(unittest.TestCase):
    def test_clean_env_drops_a_host_sessions_vars(self):
        old = dict(os.environ)
        try:
            os.environ.update({"CLAUDECODE": "1", "CLAUDE_CODE_ENTRYPOINT": "x", "ANTHROPIC_BASE_URL": "http://proxy", "CLAUDE_CODE_OAUTH_TOKEN": "t", "KEEP": "1"})
            env = pa.clean_env()
        finally:
            os.environ.clear()
            os.environ.update(old)
        self.assertNotIn("CLAUDECODE", env)
        self.assertNotIn("CLAUDE_CODE_ENTRYPOINT", env)
        self.assertNotIn("ANTHROPIC_BASE_URL", env)
        self.assertEqual((env["CLAUDE_CODE_OAUTH_TOKEN"], env["KEEP"]), ("t", "1"))

    def test_auth_order(self):
        with tempfile.TemporaryDirectory() as d:
            f = Path(d) / "tok"
            self.assertEqual(pa.auth_env({}, f), "login")
            f.write_text("abc\n")
            env = {}
            self.assertEqual(pa.auth_env(env, f), "token_file")
            self.assertEqual(env["CLAUDE_CODE_OAUTH_TOKEN"], "abc")
            self.assertEqual(pa.auth_env({"CLAUDE_CODE_OAUTH_TOKEN": "x"}, f), "env")
            self.assertEqual(pa.auth_env({"ANTHROPIC_API_KEY": "x"}, f), "api_key")


if __name__ == "__main__":
    unittest.main()


class AppToolsTest(unittest.TestCase):
    """The app's tool server (ui/src/agent_tools.rs) joins the shell only when the app is there."""

    def test_app_server_takes_the_token_out_of_the_environment(self):
        bench = pa.workbench.Session(sys.executable, tempfile.mkdtemp(), tempfile.mkdtemp(), "box.weave", docs=str(KIT / "skills"))
        env = {"PLOCEUS_TOOLS_URL": "http://127.0.0.1:9/mcp", "PLOCEUS_TOOLS_TOKEN": "t0k", "PATH": "/bin"}
        server = pa.app_server(env, bench, bench.root, "box.weave")
        self.assertEqual(env, {"PATH": "/bin"})
        self.assertEqual(server["type"], "http")
        self.assertEqual(server["headers"]["Authorization"], "Bearer t0k")
        self.assertEqual(server["headers"]["X-Ploceus-Work"], str(bench.mirror))
        self.assertEqual(server["headers"]["X-Ploceus-File"], "box.weave")
        self.assertIsNone(pa.app_server({"PATH": "/bin"}, bench, bench.root, None))

    def test_prompt_names_the_tools_only_with_the_app(self):
        kit = pa.Kit(KIT, Path(sys.executable), Path(tempfile.mkdtemp()))
        self.assertIn("web_search", pa.system_prompt(kit, None, True))
        self.assertNotIn("web_search", pa.system_prompt(kit, None, False))
