"""The sidecar's protocol, against a fake SDK client and fake CLIs (no network, no cost).

    "<venv>/bin/python" -m unittest ui/agent/test_ploceus_agent.py

Claude's messages are the SDK's own types, so a change in their shape shows here. Codex's and
Antigravity's are as their CLIs sent them (0.179.0 and 1.6.2).
"""

import asyncio
import base64
import hashlib
import io
import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

import ploceus_agent as pa  # noqa: E402
import workbench  # noqa: E402
from providers import antigravity, claude, codex, common, endpoint  # noqa: E402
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
PNG = base64.b64encode(b"\x89PNG\r\n\x1a\nwhat the agent saw").decode()
PNG_NAME = hashlib.sha1(base64.b64decode(PNG)).hexdigest() + ".png"


class FakeClient:
    def __init__(self, opts, account=None):
        self.opts = opts
        self.account = account or {"tokenSource": "claude.ai", "apiProvider": "firstParty"}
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
        ploceus = tmp / "ploceus"
        ploceus.write_text("#!/bin/sh\n")
        self.kit = common.Kit(KIT, ploceus, tmp / "home")
        self.buf = io.StringIO()
        self.out = common.Out(self.buf)
        self.clients: list[FakeClient] = []
        self.account = None
        there = patch.object(claude, "cli", return_value="/opt/claude")
        there.start()
        self.addCleanup(there.stop)

        def make(opts):
            c = FakeClient(opts, self.account)
            self.clients.append(c)
            return c

        self.known_sessions = {"sess-old", "sess-1"}
        self.agent = claude.Claude(self.kit, self.out, env={}, make_client=make, session_exists=lambda sid, cwd: sid in self.known_sessions)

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
        await self.agent.user(msg)

    async def test_attachments(self):
        source = Path(self.tmp.name) / "sample"
        source.write_bytes(b"\x00binary")
        file = {"name": "../test.data", "path": str(source)}
        await self.send("", "u1", attachments=[file, dict(file, preview=str(source), note="Camera eye and crop")])
        blocks = self.clients[0].sent[0]["message"]["content"]
        self.assertEqual([b["type"] for b in blocks], ["text", "text", "text", "image"])
        self.assertEqual(blocks[2]["text"], "Camera eye and crop")
        self.assertEqual(blocks[3]["source"]["media_type"], "image/png")
        bench = self.agent.cfg["bench"]
        copies = list(bench.attachments.glob("*/test.data"))
        self.assertEqual(len(copies), 2)
        for copy in copies:
            self.assertEqual(copy.read_bytes(), source.read_bytes())
            self.assertIn(copy.as_posix(), str(blocks))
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
        self.assertEqual(o.cli_path, "/opt/claude")
        self.assertTrue(o.env["PATH"].startswith(str(self.kit.bin)))
        self.assertFalse((self.design / ".claude").exists())
        self.assertEqual(self.clients[0].sent[0]["message"]["content"], "a 20 mm cube")
        self.assertEqual(self.clients[0].sent[0]["uuid"], "u1")
        self.assertEqual([l["state"] for l in self.of("status")], ["connecting", "ready"])

    async def test_says_what_is_missing(self):
        with patch.object(workbench, "bash", return_value=None):
            await self.send("a 20 mm cube", "u1")
        with patch.object(claude, "cli", return_value=None):
            await self.send("a 20 mm cube", "u2")
        self.assertEqual(self.clients, [])
        self.assertEqual([(e["kind"], w in e["message"]) for e, w in zip(self.of("error"), ("Bash", "Claude Code"))], [("connect", True), ("not_installed", True)])

    async def test_a_new_session_hears_the_chat_so_far_once(self):
        await self.send("and taller", "u1", history="User: a box", resume="sess-gone")
        await self.clients[0].inbox.put(result(["u1"]))
        await self.settle()
        await self.send("wider", "u2", history="User: a box")
        first, second = (m["message"]["content"] for m in self.clients[0].sent)
        self.assertIn("User: a box", str(first))
        self.assertIn("and taller", str(first))
        self.assertEqual(second, "wider")

    async def test_one_review_then_disclose(self):
        await self.send("a cube", "u1")
        c = self.clients[0]
        self.agent.cfg["bench"].check = lambda: [workbench.text("missing comparison")]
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
            AssistantMessage(content=[ToolUseBlock(id="t1", name="Write", input={"file_path": "design.weave", "content": "part a material PLA {}"})], model="m"),
            UserMessage(content=[ToolResultBlock(tool_use_id="t1", content="File created", is_error=None)]),
            AssistantMessage(content=[ToolUseBlock(id="t2", name=workbench.SHELL, input={})], model="m"),
            UserMessage(content=[ToolResultBlock(tool_use_id="t2", content=[{"type": "text", "text": "built in 3 ms, 1 part\nSaved design.weave"}, {"type": "image", "data": PNG, "mimeType": "image/png"}])]),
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
        self.assertEqual(self.of("session")[0]["session_id"], "claude:sess-1")
        tr = self.of("tool_result")[1]
        self.assertEqual((tr["text"], tr["pictures"]), ("built in 3 ms, 1 part\nSaved design.weave", [PNG_NAME]))
        self.assertNotIn(PNG, self.buf.getvalue())
        self.assertTrue((self.design / ".ploceus/pictures" / PNG_NAME).is_file())
        self.assertEqual(self.of("built")[0]["file"], str((self.design / "design.weave").resolve()))
        r = self.of("result")[0]
        self.assertTrue(r["idle"])
        self.assertEqual((r["cost_usd"], r["session_id"]), (0.0123, "claude:sess-1"))
        self.assertNotIn("inner", [l.get("text") for l in self.lines()])

    async def test_a_calls_input_streams_in(self):
        await self.send("a cube", "u1")
        c = self.clients[0]

        async def event(**e):
            await c.inbox.put(StreamEvent(uuid="e", session_id="sess-1", event=e))
            await self.settle()

        async def write(id_, *pieces):
            await event(type="message_start")
            await event(type="content_block_start", index=1, content_block={"type": "tool_use", "id": id_, "name": workbench.SHELL, "input": {}})
            for p in pieces:
                await asyncio.sleep(0.08)
                await event(type="content_block_delta", index=1, delta={"type": "input_json_delta", "partial_json": p})

        # The first message breaks off and is written again.
        await write("t1", '{"command": "ec')
        await write("t2", '{"command": "echo', ' \\"a\\"\\', 'necho b"}')
        await c.inbox.put(AssistantMessage(content=[ToolUseBlock(id="t2", name=workbench.SHELL, input={"command": 'echo "a"\necho b'})], model="m"))
        await self.settle()
        self.assertEqual([(l["id"], l.get("partial"), l["input"].get("command")) for l in self.of("tool_use")],
                         [("t1", True, None), ("t1", True, "ec"), ("t2", True, None), ("t2", True, "echo"), ("t2", True, 'echo "a"'),
                          ("t2", True, 'echo "a"\necho b'), ("t2", None, 'echo "a"\necho b')])
        self.assertEqual([l["id"] for l in self.of("tool_dropped")], ["t1"])
        await c.inbox.put(result(["u1"]))
        await self.settle()
        self.assertEqual(len(self.of("tool_dropped")), 1)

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
        await self.agent.interrupt()
        self.assertIn("interrupt", c.calls)
        await c.inbox.put(result([], reason="aborted_streaming", subtype="error_during_execution", is_error=True, errors=["interrupted"]))
        await self.settle()
        self.assertTrue(self.of("result")[-1]["idle"])
        # Idle: stop does nothing.
        await self.agent.interrupt()
        self.assertEqual(c.calls.count("interrupt"), 1)

    async def test_a_stop_is_for_what_was_sent_before_it(self):
        aborted = dict(reason="aborted_tools", subtype="error_during_execution", is_error=True)

        def starts(*uuids):
            return StreamEvent(uuid="e", session_id="sess-1", event={"type": "message_start"}, user_message_uuids=list(uuids) or None)

        await self.send("make a box", "u1")
        c = self.clients[0]
        # Steered while a tool ran: read with the tool's result.
        await self.send("taller", "u2")
        for m in (starts("u1"), UserMessage(content=[ToolResultBlock(tool_use_id="t", content="ok")]), starts()):
            await c.inbox.put(m)
        await self.settle()
        self.assertEqual([l["uuids"] for l in self.of("taken")], [["u1"], ["u2"]])
        # Not read when the stop came: Claude Code goes on to it, and is stopped again unseen.
        await self.send("wider", "u3")
        await self.agent.interrupt()
        await c.inbox.put(result(["u1", "u2"], **aborted))
        await self.settle()
        self.assertTrue(self.of("result")[-1]["idle"])
        for m in (starts("u3"), AssistantMessage(content=[TextBlock(text="unseen")], model="m")):
            await c.inbox.put(m)
        await self.settle()
        self.assertEqual(c.calls.count("interrupt"), 2)
        await c.inbox.put(result(["u3"], **aborted))
        await self.settle()
        self.assertEqual(len(self.of("result")), 1)
        self.assertNotIn("unseen", self.buf.getvalue())
        # Sent right after a stop, before the stopped turn's end is heard: it is answered, and
        # can be stopped too.
        await self.send("a ball", "u4")
        await self.agent.interrupt()
        await self.send("a cone", "u5")
        await c.inbox.put(result(["u4"], **aborted))
        await self.settle()
        self.assertFalse(self.of("result")[-1]["idle"])
        self.assertTrue(self.agent.busy and not self.agent.stopped)
        for m in (starts("u5"), AssistantMessage(content=[TextBlock(text="A cone.")], model="m"), result(["u5"])):
            await c.inbox.put(m)
        await self.settle()
        self.assertEqual((self.of("text")[-1]["text"], self.of("result")[-1]["idle"]), ("A cone.", True))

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

    async def test_default_effort_is_the_clis_own(self):
        await self.send("one", "u1", effort="default")
        self.assertIsNone(self.clients[0].opts.effort)
        await self.clients[0].inbox.put(result(["u1"]))
        await self.settle()
        await self.send("two", "u2", effort="max")
        self.assertEqual(self.clients[1].opts.effort, "max")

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

    async def test_not_signed_in(self):
        self.account = {"tokenSource": "none", "apiProvider": "firstParty"}
        await self.send("hello", "u1")
        err = self.of("error")
        self.assertEqual(err[0]["kind"], "not_signed_in")
        self.assertIn("not signed in", err[0]["message"])
        self.assertIsNone(self.agent.client)
        self.assertEqual(self.clients[0].sent, [])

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
        await pa.serve(pa.Sidecar(self.kit, self.out), q)
        self.assertEqual([e["kind"] for e in self.of("error")], ["protocol", "protocol"])


class EnvTest(unittest.TestCase):
    def test_what_the_agent_sees_is_kept_once(self):
        api = {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": base64.b64encode(b"\xff\xd8\xffphoto").decode()}}
        said, images = common.result_text([{"type": "text", "text": "Two views"}, {"type": "image", "data": PNG}, api])
        self.assertEqual((said, len(images)), ("Two views", 2))
        with tempfile.TemporaryDirectory() as folder:
            names = common.keep_pictures(folder, [*images, PNG, "not base64!", base64.b64encode(b"text").decode()])
            self.assertEqual([n.rsplit(".")[1] for n in names], ["png", "jpg", "png"])
            self.assertEqual(names[0], names[2])
            self.assertEqual(sorted(p.name for p in (Path(folder) / common.PICTURES).iterdir()), sorted(set(names)))

    def test_clean_env_drops_a_host_sessions_vars(self):
        old = dict(os.environ)
        try:
            os.environ.update({"CLAUDECODE": "1", "CLAUDE_CODE_ENTRYPOINT": "x", "ANTHROPIC_BASE_URL": "http://proxy", "PLOCEUS_TOOLS_TOKEN": "x", "KEEP": "1"})
            env = common.cli_env()
        finally:
            os.environ.clear()
            os.environ.update(old)
        self.assertNotIn("CLAUDECODE", env)
        self.assertNotIn("CLAUDE_CODE_ENTRYPOINT", env)
        self.assertNotIn("ANTHROPIC_BASE_URL", env)
        self.assertNotIn("PLOCEUS_TOOLS_TOKEN", env)
        self.assertEqual(env["KEEP"], "1")

    def test_a_link_lands_whole_while_others_make_it(self):
        with tempfile.TemporaryDirectory() as d:
            src, dst = Path(d) / "ploceus", Path(d) / "bin" / "ploceus"
            src.write_text("x")
            from concurrent.futures import ThreadPoolExecutor
            with ThreadPoolExecutor(8) as ex:
                list(ex.map(lambda _: common.link(src, dst), range(40)))
            self.assertEqual(dst.read_text(), "x")
            self.assertEqual([p.name for p in dst.parent.iterdir()], ["ploceus"])

    def test_sign_in_links_are_the_companys_own(self):
        said = "\x1b[1mOpen https://claude.ai.evil.com/x or\nhttps://claude.ai/oauth?a=1&b=2.\n"
        self.assertEqual(common.sign_in_url(said, claude.HOSTS), "https://claude.ai/oauth?a=1&b=2")
        self.assertIsNone(common.sign_in_url("http://claude.ai/x https://notgoogle.com", ("claude.ai", "google.com")))

    def test_the_start_of_a_json_object(self):
        whole = {"command": 'a "b" \\ \n é 😀 {[', "image": ["x.png", "y.png"], "full_res": True, "o": {"n": 1.5, "z": None}}
        for ascii_ in (True, False):
            s = json.dumps(whole, ensure_ascii=ascii_)
            told = [got for i in range(1, len(s) + 1) if (got := common.partial_json(s[:i])) is not None]
            self.assertEqual(told[-1], whole)
            for got in told:
                self.assertTrue(whole["command"].startswith(got.get("command") or ""), got)
                json.dumps(got, ensure_ascii=False).encode()  # no half characters
        self.assertIsNone(common.partial_json(""))
        self.assertIsNone(common.partial_json("[1"))

    def test_models_by_family(self):
        got = antigravity.families("Fetching available models...\ngem-x-high\tGem X (High)\ngem-x-low\tGem X (Low)\nother\tOther One\n")
        self.assertEqual([(m["id"], m["label"], m["default"], m["efforts"]) for m in got], [("gem-x", "Gem X", True, ["high", "low"]), ("other", "Other One", False, [])])


# A CLI that speaks JSON-RPC: answers by method from ANSWERS (a list of lines to send; "$id" is
# the request's), and writes what it gets to a log.
FAKE_CLI = """import json, sys
ANSWERS = json.loads({answers!r})
if sys.argv[1:] == ["--version"]:
    print("9.9.9"); sys.exit()
for line in sys.stdin:
    m = json.loads(line)
    open({log!r}, "a").write(line)
    for out in ANSWERS.get(m.get("method") or "answer", [{{"id": "$id", "result": {{}}}}] if "id" in m and "method" in m else []):
        out = dict(out)
        if out.get("id") == "$id":
            out["id"] = m["id"]
        print(json.dumps(out), flush=True)
"""


@unittest.skipIf(os.name == "nt", "the fake CLI is a script")
class CliTest(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.dir = Path(d.name)
        (self.dir / "design").mkdir()
        (self.dir / "ploceus").write_text("#!/bin/sh\n")
        self.kit = common.Kit(KIT, self.dir / "ploceus", self.dir / "home")
        self.buf = io.StringIO()

    def agent(self, module, cls, answers):
        exe, self.log = self.dir / "cli", self.dir / "log"
        # (Started by the shell: a `#!` line can't name a Python whose path has a space, as the app's has.)
        (self.dir / "cli.py").write_text(FAKE_CLI.format(answers=json.dumps(answers), log=str(self.log)))
        exe.write_text(f'#!/bin/sh\nexec {shlex.quote(sys.executable)} {shlex.quote(str(self.dir / "cli.py"))} "$@"\n')
        exe.chmod(0o755)
        p = patch.object(module, "cli", return_value=str(exe))
        p.start()
        self.addCleanup(p.stop)
        a = cls(self.kit, common.Out(self.buf), env={})
        self.addAsyncCleanup(a.disconnect)
        return a

    def lines(self, kind=None):
        got = [json.loads(l) for l in self.buf.getvalue().splitlines()]
        return [l for l in got if kind in (None, l["type"])]

    def got(self, method):
        return [m["params"] for m in map(json.loads, self.log.read_text().splitlines()) if m.get("method") == method]

    async def until(self, kind, n=1):
        for _ in range(500):
            if len(self.lines(kind)) >= n:
                return
            await asyncio.sleep(0.01)
        self.fail(f"no {kind}: {self.buf.getvalue()}")

    async def send(self, a, text, uuid, **kw):
        await a.user({"text": text, "uuid": uuid, "cwd": str(self.dir / "design"), "file": "design.weave", "effort": "low", **kw})

    CODEX = {
        "account/read": [{"id": "$id", "result": {"account": {"type": "chatgpt", "planType": "plus"}, "requiresOpenaiAuth": True}}],
        "config/read": [{"id": "$id", "result": {"config": {"mcp_servers": {"mine": {"command": "x"}}}}}],
        "thread/start": [{"id": "$id", "result": {"thread": {"id": "T"}, "model": "gpt-a"}}],
        "turn/start": [
            {"id": "$id", "result": {"turn": {"id": "R"}}},
            {"method": "item/started", "params": {"threadId": "T", "item": {"type": "userMessage", "id": "i0", "clientId": "u1"}}},
            {"method": "item/started", "params": {"threadId": "T", "item": {"type": "mcpToolCall", "id": "i1", "server": "ploceus", "tool": "shell", "arguments": {"command": "ls"}}}},
            {"method": "item/completed", "params": {"threadId": "T", "item": {"type": "mcpToolCall", "id": "i1", "server": "ploceus", "tool": "shell", "status": "completed",
                                                    "result": {"content": [{"type": "text", "text": "Shell exit 0\n"}, {"type": "text", "text": "Saved design.weave"}, {"type": "image", "data": PNG}]}}}},
            {"method": "item/agentMessage/delta", "params": {"threadId": "another", "delta": "not this chat's"}},
            {"method": "item/agentMessage/delta", "params": {"threadId": "T", "delta": "Do"}},
            {"method": "item/completed", "params": {"threadId": "T", "item": {"type": "agentMessage", "id": "i2", "text": "Done."}}},
            {"method": "turn/completed", "params": {"threadId": "T", "turn": {"id": "R", "status": "completed"}}},
        ],
    }

    @unittest.skipIf(workbench.bash() is None, "needs Bash")
    async def test_what_the_shell_prints_streams_in(self):
        """The same for every provider: here Codex, whose shell call the test runs itself."""
        calls = [{"method": "item/started", "params": {"threadId": "T", "item": {"type": "mcpToolCall", "id": id_, "server": "ploceus", "tool": "shell",
                                                                                "arguments": {"command": command}}}}
                 for id_, command in (("i1", "echo one; sleep 0.5; echo two; sleep 0.5"), ("i2", "echo three; sleep 0.5"))]
        a = self.agent(codex, codex.Codex, {**self.CODEX, "turn/start": [*self.CODEX["turn/start"][:2], *calls]})
        await self.send(a, "a box", "u1")
        await self.until("tool_use", 2)
        bridge = workbench.Bridge(a.cfg["bench"])
        for id_, (_, args) in list(a.tools.items()):
            got = await asyncio.to_thread(bridge.shell, args)
            a.tool_result(id_, got[0]["text"])
        self.assertEqual([(l["id"], l["text"]) for l in self.lines("tool_output")], [("i1", "one\n"), ("i1", "one\ntwo\n"), ("i2", "three\n")])
        self.assertEqual([l["text"] for l in self.lines("tool_result")], ["Shell exit 0\none\ntwo\n", "Shell exit 0\nthree\n"])
        await asyncio.sleep(0.15)
        self.assertTrue(a.follower.done())
        self.assertFalse([f.name for f in a.cfg["bench"].state.iterdir() if f.name.startswith(("output", "running"))])

    @unittest.skipIf(workbench.bash() is None, "needs Bash")
    async def test_a_long_guide_keeps_its_start_and_a_long_build_its_end(self):
        a = self.agent(codex, codex.Codex, {**self.CODEX, "turn/start": self.CODEX["turn/start"][:2]})
        await self.send(a, "a box", "u1")
        await self.until("taken")
        bridge = workbench.Bridge(a.cfg["bench"])
        read = (await asyncio.to_thread(bridge.shell, {"command": "echo FIRST; seq 1 20000; echo LAST"}))[0]["text"]
        self.assertIn("FIRST", read)
        self.assertNotIn("LAST", read)
        self.assertIn("more bytes. Read on with", read)
        built = (await asyncio.to_thread(bridge.shell, {"command": "echo FIRST; seq 1 20000; echo LAST  # ploceus build"}))[0]["text"]
        self.assertNotIn("FIRST", built)
        self.assertTrue(built.rstrip().endswith("LAST"))

    @unittest.skipIf(workbench.bash() is None, "needs Bash")
    async def test_stop_ends_the_command_and_those_behind_it(self):
        a = self.agent(codex, codex.Codex, {**self.CODEX, "turn/start": self.CODEX["turn/start"][:2]})
        await self.send(a, "a box", "u1")
        await self.until("taken")
        bench, home = a.cfg["bench"], self.dir / "design"
        s = bench.server()
        tool = await common.start([s["command"], *s["args"]], dict(os.environ))
        self.addAsyncCleanup(common.stop, tool, 0)

        def call(n, command):
            tool.stdin.write((json.dumps({"jsonrpc": "2.0", "id": n, "method": "tools/call",
                                          "params": {"name": "shell", "arguments": {"command": command}}}) + "\n").encode())

        async def answer():
            r = json.loads(await asyncio.wait_for(tool.stdout.readline(), 10))
            return r["id"], r["result"]["content"][0]["text"], r["result"].get("isError", False)

        async def runs():
            for _ in range(200):
                if (now := bench.running()) and now[1]:
                    return now[1].strip()
                await asyncio.sleep(0.02)
            self.fail("it did not start")

        # (The command's own child goes too: `sleep` is given a length no other has.)
        call(1, "echo 'part a material PLA {}' > a.weave; echo on; sleep 61.25; echo late > b.weave")
        call(2, "echo 'part c material PLA {}' > c.weave")
        await runs()
        await a.interrupt()
        n, text, _ = await answer()
        self.assertEqual((n, text), (1, "The user stopped this command. Output so far is below.\non\n"))
        n, text, error = await answer()
        self.assertEqual((n, text, error), (2, "The user stopped this before it ran.", True))
        self.assertEqual([f.name for f in home.iterdir()], ["a.weave"])
        # What comes after the stop runs as ever.
        call(3, "echo again")
        self.assertIn("Shell exit 0\nagain", (await answer())[1])
        # And a command ends when its CLI goes away.
        call(4, "echo $$; sleep 61.25")
        pid = int(await runs())
        tool.stdin.close()
        await asyncio.wait_for(tool.wait(), 5)
        with self.assertRaises(ProcessLookupError):
            os.kill(pid, 0)

    async def test_codex_turn(self):
        a = self.agent(codex, codex.Codex, self.CODEX)
        await self.send(a, "a box", "u1", model="gpt-b")
        await self.until("result")
        self.assertEqual([l["type"] for l in self.lines() if l["type"] != "status"],
                         ["session", "taken", "tool_use", "tool_result", "wrote", "built", "text_delta", "text", "result"])
        r = self.lines("result")[0]
        self.assertEqual((r["text"], r["models"], r["idle"], r["session_id"], r["cost_usd"]), ("Done.", ["gpt-b"], True, "codex:T", None))
        self.assertEqual(self.lines("tool_use")[0]["name"], workbench.SHELL)
        self.assertEqual(self.lines("tool_result")[0]["pictures"], [PNG_NAME])
        p = self.got("thread/start")[0]
        # Its own tools are off, the user's other servers too, and nothing is asked.
        self.assertEqual((p["approvalPolicy"], p["sandbox"]), ("never", "read-only"))
        self.assertFalse(p["config"]["features.shell_tool"] or p["config"]["mcp_servers.mine.enabled"])
        self.assertIn("workbench.py", str(p["config"]["mcp_servers.ploceus"]["args"]))
        self.assertEqual((self.got("turn/start")[0]["model"], self.got("turn/start")[0]["effort"]), ("gpt-b", "low"))

    async def test_it_is_asked_once_to_commit(self):
        """Changes left uncommitted at the end of a turn go back to the agent, once; committed ones don't."""
        for own, commits, turns in ((True, False, 2), (True, True, 1), (False, False, 1)):
            self.buf.seek(0), self.buf.truncate()
            (self.dir / "log").unlink(missing_ok=True)
            shutil.rmtree(self.dir / "design", ignore_errors=True)
            (self.dir / "design" / (".git" if own else "")).mkdir(parents=True)
            steps = list(self.CODEX["turn/start"])
            if commits:
                call = {"type": "mcpToolCall", "id": "i9", "server": "app", "tool": "commit", "arguments": {"message": "Add a box"}}
                steps[4:4] = [{"method": "item/started", "params": {"threadId": "T", "item": call}},
                              {"method": "item/completed", "params": {"threadId": "T", "item": {**call, "status": "completed", "result": {"content": [{"type": "text", "text": "Committed"}]}}}}]
            a = self.agent(codex, codex.Codex, {**self.CODEX, "turn/start": steps})
            a.env = {"PLOCEUS_TOOLS_URL": "http://127.0.0.1:9/mcp", "PLOCEUS_TOOLS_TOKEN": "t"}
            with patch.object(workbench.Session, "check", return_value=[]):
                await self.send(a, "a box", "u1", chat="1/2")
                await self.until("result")
            sent = self.got("turn/start")
            self.assertEqual((len(sent), len(self.lines("result"))), (turns, 1), (own, commits))
            self.assertEqual(common.UNCOMMITTED in str(sent[-1]), turns == 2)
            await a.disconnect()

    async def test_codex_problems_in_plain_words(self):
        failed = {"id": "R", "status": "failed", "error": {"message": "429", "codexErrorInfo": "usageLimitExceeded"}}
        a = self.agent(codex, codex.Codex, {**self.CODEX, "turn/start": [{"id": "$id", "result": {"turn": {"id": "R"}}}, {"method": "turn/completed", "params": {"threadId": "T", "turn": failed}}]})
        await self.send(a, "a box", "u1")
        await self.until("result")
        self.assertTrue(self.lines("result")[0]["is_error"])
        self.assertIn("usage limit", self.lines("result")[0]["text"])
        await a.disconnect()
        a = self.agent(codex, codex.Codex, {**self.CODEX, "account/read": [{"id": "$id", "result": {"account": None, "requiresOpenaiAuth": True}}]})
        await self.send(a, "a box", "u2")
        self.assertEqual(self.lines("error")[-1]["kind"], "not_signed_in")

    async def test_a_message_too_late_to_steer_gets_its_own_turn(self):
        a = self.agent(codex, codex.Codex, {**self.CODEX, "turn/start": [{"id": "$id", "result": {"turn": {"id": "R"}}}],
                                            "turn/steer": [{"id": "$id", "error": {"code": -1, "message": "no active turn"}}]})
        await self.send(a, "a box", "u1")
        await self.send(a, "taller", "u2")
        self.assertEqual([m for m, _ in a.later], ["u2"])
        await a.event("turn/completed", {"threadId": "T", "turn": {"id": "R", "status": "completed"}})
        await self.until("result")
        self.assertFalse(self.lines("result")[0]["idle"])
        for _ in range(100):
            if len(self.got("turn/start")) == 2:
                break
            await asyncio.sleep(0.01)
        self.assertEqual(self.got("turn/start")[1]["input"][0]["text"], "taller")

    async def test_cli_dies_mid_turn(self):
        a = self.agent(codex, codex.Codex, {**self.CODEX, "turn/start": [{"id": "$id", "result": {"turn": {"id": "R"}}}]})
        await self.send(a, "a box", "u1")
        a.rpc.proc.kill()
        await self.until("result")
        r = self.lines("result")[0]
        self.assertEqual((r["is_error"], r["idle"], a.connected), (True, True, False))

    @staticmethod
    def update(**u):
        return {"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "S", "update": u}}

    def acp(self, **more):
        call = dict(toolCallId="c1", name="mcp_ploceus_shell", rawInput={"command": "ls", "toolSummary": "List"})
        opts = [{"optionId": "yes", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]
        return {
            "session/new": [{"id": "$id", "result": {"sessionId": "S", "configOptions": [
                {"id": "model", "currentValue": "gem", "options": [{"value": "gem"}, {"value": "gem2"}]},
                {"id": "thought_level", "currentValue": "high", "options": [{"value": "low"}, {"value": "high"}]}]}}],
            "session/prompt": [
                self.update(sessionUpdate="agent_thought_chunk", content={"type": "text", "text": "Hm."}),
                self.update(sessionUpdate="tool_call", status="pending", **call),
                {"jsonrpc": "2.0", "id": "p1", "method": "session/request_permission", "params": {"sessionId": "S", "toolCall": call, "options": opts}},
                {"jsonrpc": "2.0", "id": "p2", "method": "session/request_permission", "params": {"sessionId": "S", "toolCall": {"name": "run_command"}, "options": opts}},
                self.update(sessionUpdate="tool_call_update", status="completed", content=[{"type": "content", "content": {"type": "text", "text": "Shell exit 0\nSaved design.weave"}}], **call),
                self.update(sessionUpdate="agent_message_chunk", content={"type": "text", "text": "Do"}),
                self.update(sessionUpdate="agent_message_chunk", content={"type": "text", "text": "ne."}),
                {"id": "$id", "result": {"stopReason": "end_turn"}},
            ], **more}

    async def test_antigravity_turn(self):
        a = self.agent(antigravity, antigravity.Antigravity, self.acp())
        await self.send(a, "a box", "u1", model="gem2")
        await self.until("result")
        self.assertEqual([l["type"] for l in self.lines() if l["type"] != "status"],
                         ["session", "taken", "thinking_delta", "thinking", "tool_use", "tool_result", "wrote", "built", "text_delta", "text_delta", "text", "result"])
        self.assertEqual(self.lines("text")[0]["text"], "Done.")
        self.assertEqual((self.lines("tool_use")[0]["name"], self.lines("tool_use")[0]["input"]), (workbench.SHELL, {"command": "ls"}))
        self.assertEqual([(p["configId"], p["value"]) for p in self.got("session/set_config_option")], [("model", "gem2"), ("thought_level", "low")])
        # Ploceus's own tools run unasked; its commands and edits are turned down.
        answers = {m["id"]: m["result"]["outcome"]["optionId"] for m in map(json.loads, self.log.read_text().splitlines()) if m.get("id") in ("p1", "p2")}
        self.assertEqual(answers, {"p1": "yes", "p2": "no"})
        # It runs beside the design, not in it.
        self.assertFalse(Path(self.got("session/new")[0]["cwd"]).is_relative_to(self.dir / "design"))

    async def test_antigravity_goes_back_to_its_usual_effort(self):
        a = self.agent(antigravity, antigravity.Antigravity, self.acp())
        await self.send(a, "a box", "u1")
        await self.until("result")
        a.options["thought_level"]["currentValue"] = "low"  # (the fake does not answer with options)
        await a.adopt({"effort": "default"})
        self.assertEqual([p["value"] for p in self.got("session/set_config_option")], ["low", "high"])

    async def test_antigravity_goes_on_under_a_steering_message(self):
        a = self.agent(antigravity, antigravity.Antigravity, self.acp(**{"session/prompt": []}))
        await self.send(a, "a box", "u1")
        await self.send(a, "taller", "u2")
        first, second = a.rpc.waiting[a.rpc.last - 1], a.rpc.waiting[a.rpc.last]
        first.set_result({"stopReason": "end_turn"})
        await asyncio.sleep(0.05)
        self.assertEqual(self.lines("result"), [])
        second.set_result({"stopReason": "end_turn"})
        await self.until("result")
        self.assertTrue(self.lines("result")[0]["idle"])
        self.assertIn(["u2"], [t["uuids"] for t in self.lines("taken")])

    async def test_the_models_do_not_wait_for_the_cli_to_end(self):
        ends = asyncio.Event()

        class Slow:
            async def connect(self):
                pass

            async def get_server_info(self):
                return {"models": ["a"]}

            async def disconnect(self):
                await ends.wait()

        self.assertEqual(await asyncio.wait_for(pa.claude.first_answer(Slow()), 1), {"models": ["a"]})
        self.assertEqual(len(pa.claude.LEAVING), 1)
        ends.set()
        await asyncio.wait(pa.claude.LEAVING, timeout=1)
        await asyncio.sleep(0)
        self.assertFalse(pa.claude.LEAVING)

        class Broken(Slow):
            async def connect(self):
                raise OSError("gone")

        with self.assertRaises(OSError):
            await pa.claude.first_answer(Broken())

    async def test_sidecar_keeps_each_session_to_its_provider(self):
        made = []

        class Fake(common.Agent):
            async def user(self, msg):
                made.append((self.id, msg["model"], msg["resume"]))

            async def disconnect(self):
                made.append(self.id + " ends")

        agents = {k: type(k, (Fake,), {"id": k}) for k in ("claude", "codex")}
        with patch.object(pa, "AGENTS", agents):
            s = pa.Sidecar(self.kit, common.Out(self.buf), {}, agents)
            await s.handle({"type": "user", "model": "sonnet", "resume": "old-session"})
            await s.handle({"type": "user", "model": "codex:gpt-a", "resume": "claude:c1"})
            await s.handle({"type": "user", "model": "codex:", "resume": "codex:x1"})
        self.assertEqual(made, [("claude", "sonnet", "old-session"), "claude ends", ("codex", "gpt-a", None), ("codex", "", "x1")])

    async def test_a_sign_in_shows_its_page_and_takes_the_code(self):
        exe = self.dir / "login"
        exe.write_text("#!/bin/sh\necho 'Visit https://claude.ai/oauth?x=1'\nread code\n[ \"$code\" = 1234 ]\n")
        exe.chmod(0o755)
        for code, state in (("1234", "done"), ("9", "failed")):
            self.buf.truncate(0)
            self.buf.seek(0)
            s = pa.Sidecar(self.kit, common.Out(self.buf), {})
            with patch.object(claude, "cli", return_value=str(exe)), patch.object(claude, "Login", lambda: common.CliLogin([str(exe)], dict(os.environ), claude.HOSTS, True)):
                await s.handle({"type": "login", "provider": "claude"})
                await self.until("login", 2)
                self.assertEqual(self.lines("login")[1]["url"], "https://claude.ai/oauth?x=1")
                await s.handle({"type": "login_code", "code": code})
                await self.until("login", 3)
            self.assertEqual(self.lines("login")[2]["state"], state)
            self.assertNotIn('"code": "1234"', self.buf.getvalue())
            await s.close()


class EndpointTest(unittest.IsolatedAsyncioTestCase):
    """A custom endpoint: what it is sent, and what it never is."""

    def setUp(self):
        import http.server
        import threading
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.dir = Path(d.name)
        (self.dir / "ploceus").write_text("x")
        self.kit = common.Kit(KIT, self.dir / "ploceus", self.dir / "home")
        self.asked = asked = []

        class Server(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_GET(self):
                asked.append((self.path, self.headers.get("Authorization")))
                code = 302 if self.path.startswith("/moved") else 401 if self.headers.get("Authorization") != "Bearer good" else 200
                self.send_response(code)
                if code == 302:
                    self.send_header("Location", "/v1/models")
                self.end_headers()
                if code == 200:
                    self.wfile.write(json.dumps({"data": [{"id": "a/b:free", "name": "A B"}, {"id": "c"}]}).encode())

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        for m in (claude, codex):
            p = patch.object(m, "cli", return_value="/opt/cli")
            p.start()
            self.addCleanup(p.stop)

    def conf(self, **kw):
        c = {"url": self.url, "key": "good", "models": [], "via": "claude", **kw}
        f = self.dir / "endpoint.json"
        f.write_text(json.dumps(c))
        p = patch.dict(os.environ, {"PLOCEUS_ENDPOINT": str(f)})
        p.start()
        self.addCleanup(p.stop)
        return c

    def test_addresses_from_what_people_paste(self):
        for url, want in {
            "https://openrouter.ai/api": ("https://openrouter.ai/api", "https://openrouter.ai/api/v1"),
            "https://openrouter.ai/api/v1/": ("https://openrouter.ai/api", "https://openrouter.ai/api/v1"),
            "https://openrouter.ai/api/v1/messages": ("https://openrouter.ai/api", "https://openrouter.ai/api/v1"),
            "http://localhost:11434": ("http://localhost:11434", "http://localhost:11434/v1"),
            "https://g.co/v1beta/openai": ("https://g.co/v1beta/openai", "https://g.co/v1beta/openai"),
        }.items():
            self.assertEqual(endpoint.addresses(url), want, url)

    async def test_status(self):
        self.conf()
        s = await endpoint.status()
        self.assertEqual((s["signed_in"], [(m["id"], m["label"]) for m in s["models"]]), (True, [("a/b:free", "A B"), ("c", "c")]))
        self.conf(models=["a/b:free"])
        self.assertEqual(len((await endpoint.status())["models"]), 1)
        self.conf(models=["nope"])
        self.assertIn("nope", (await endpoint.status())["problem"])
        self.conf(key="bad")
        self.assertEqual((await endpoint.status())["problem"], endpoint.REFUSED)
        self.conf(url="http://127.0.0.1:1")
        self.assertIn("reach", (await endpoint.status())["problem"])
        with patch.dict(os.environ, {"PLOCEUS_ENDPOINT": str(self.dir / "none")}):
            self.assertFalse((await endpoint.status())["installed"])
            self.assertRaises(common.Refused, endpoint.make, self.kit, common.Out(io.StringIO()))

    def test_the_key_does_not_follow_a_redirect(self):
        endpoint.check({"url": self.url + "/moved/v1", "key": "good"})
        self.assertEqual([p for p, _ in self.asked], ["/moved/v1/models"])

    def test_no_login_goes_to_it(self):
        c = self.conf()
        theirs = {"CLAUDE_CODE_OAUTH_TOKEN": "secret-login", "ANTHROPIC_API_KEY": "secret-key", "ANTHROPIC_CUSTOM_HEADERS": "x: secret", "OPENAI_API_KEY": "secret-key"}
        with patch.dict(os.environ, theirs):
            a = endpoint.ViaClaude(self.kit, common.Out(io.StringIO()), conf=c)
            a.cfg = {"model": "a/b:free"}
            env = a.cli_env("/opt/cli")
            args, cx = endpoint.ViaCodex(self.kit, common.Out(io.StringIO()), conf=c).launch()
        # (Names only: a failure must not print the environment, which can hold real keys.)
        self.assertEqual([k for e in (env, cx) for k, v in e.items() if k in theirs and v], [])
        self.assertEqual((env["ANTHROPIC_BASE_URL"], env["ANTHROPIC_AUTH_TOKEN"], env["ANTHROPIC_API_KEY"], env["ANTHROPIC_SMALL_FAST_MODEL"]), (self.url, "good", "", "a/b:free"))
        # Folders of their own: the user's saved sign-ins are not there to be found.
        self.assertTrue(env["CLAUDE_CONFIG_DIR"].startswith(str(self.kit.home)) and cx["CODEX_HOME"].startswith(str(self.kit.home)))
        # The key is in the environment, not on the command line, where other users could read it.
        self.assertNotIn("good", str(args))
        self.assertIn(f'model_providers.ploceus_endpoint.base_url="{self.url}/v1"', args)

    async def test_a_wrong_key_is_said_at_once(self):
        self.conf(key="bad")
        buf = io.StringIO()
        s = pa.Sidecar(self.kit, common.Out(buf), {})
        await s.handle({"type": "user", "model": "endpoint:c", "text": "hi", "cwd": str(self.dir / "d")})
        await s.close()
        last = json.loads(buf.getvalue().splitlines()[-1])
        self.assertEqual((last["kind"], last["message"]), ("not_signed_in", endpoint.REFUSED))


class AppToolsTest(unittest.TestCase):
    """The app's tool server (ui/src/agent_tools.rs) joins the shell only when the app is there."""

    def test_app_server_is_told_where_the_chat_works(self):
        bench = workbench.Session(sys.executable, tempfile.mkdtemp(), tempfile.mkdtemp(), "box.weave", docs=str(KIT / "skills"))
        server = common.app_server({"PLOCEUS_TOOLS_URL": "http://127.0.0.1:9/mcp", "PLOCEUS_TOOLS_TOKEN": "t0k"}, bench, bench.root, "box.weave")
        self.assertEqual(server["type"], "http")
        self.assertEqual(server["headers"]["Authorization"], "Bearer t0k")
        self.assertEqual(server["headers"]["X-Ploceus-Work"], str(bench.mirror))
        self.assertEqual(server["headers"]["X-Ploceus-File"], "box.weave")
        self.assertEqual(common.app_server({"PLOCEUS_TOOLS_URL": "u", "PLOCEUS_TOOLS_TOKEN": "t"}, bench, bench.root, None, "3/7")["headers"]["X-Ploceus-Chat"], "3/7")
        self.assertIsNone(common.app_server({"PATH": "/bin"}, bench, bench.root, None))

    def test_the_shell_asks_what_a_command_is_for_only_in_the_app(self):
        def tool(**kw):
            server = workbench.Session(sys.executable, tempfile.mkdtemp(), tempfile.mkdtemp(), "box.weave", **kw).server()
            ask = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}) + "\n"
            out = subprocess.run([server["command"], *server["args"]], input=ask, capture_output=True, text=True, encoding="utf-8", timeout=30).stdout
            return json.loads(out.splitlines()[0])["result"]["tools"][0]["inputSchema"]
        self.assertEqual(tool()["required"], ["command"])
        self.assertNotIn("title", tool()["properties"])
        asked = tool(titles=True)
        self.assertEqual(asked["required"], ["title", "command"])
        self.assertEqual(list(asked["properties"])[:2], ["title", "command"])

    def follow_up(self, design):
        """What the agent is told of a design that built with two warnings."""
        root = Path(tempfile.mkdtemp())
        fake = root / "ploceus"
        fake.write_text("#!/bin/sh\necho '" + json.dumps({"errors": 0, "warnings": 2, "parts": [{"name": "arm"}], "diags": [{"code": "W0520"}, {"code": "W0530"}]}) + "'\n")
        fake.chmod(0o755)
        work = root / "work"
        work.mkdir()
        bench = workbench.Session(str(fake), work, tempfile.mkdtemp(), "box.weave", docs=str(KIT / "skills"))
        workbench.save(bench.cfg, {"initial": "before", "file": bench.file})
        bench.path.write_text(design)
        return bench.check()[0]["text"]

    @unittest.skipIf(os.name == "nt", "a shell script stands in for the CLI")
    def test_an_imported_shape_is_not_changed_to_clear_a_warning(self):
        yours = self.follow_up('part arm material steel { // the lever\n  body = import("arm.STEP", solid: 1)\n}\n')
        self.assertIn("do not cut, trim, fill or redraw", yours)
        self.assertIn("2 warnings", yours)
        self.assertNotIn("Fix them", yours)
        # Drawn here, or a bought part's own file beside what is drawn: the agent's to put right.
        for drawn in ('part arm material steel {\n  body = box(1, 2, 3) // import("arm.step")\n}\n',
                      'part arm { body = box(1, 2, 3) }\npart motor bought "Motor" {\n  body = import("motor.step")\n}\n'):
            self.assertIn("Fix them", self.follow_up(drawn))

    def test_prompt_names_the_tools_only_with_the_app(self):
        kit = common.Kit(KIT, Path(sys.executable), Path(tempfile.mkdtemp()))
        self.assertIn("web_search", common.system_prompt(kit, None, True))
        self.assertNotIn("web_search", common.system_prompt(kit, None, False))
        self.assertIn("Call commit", common.system_prompt(kit, None, True))
        self.assertIn("call plan before you start", common.system_prompt(kit, None, True))
        self.assertIn("plan", common.APP_TOOLS)
        self.assertIn("show takes them", common.system_prompt(kit, None, True))
        self.assertIn("show", common.APP_TOOLS)


if __name__ == "__main__":
    unittest.main()
