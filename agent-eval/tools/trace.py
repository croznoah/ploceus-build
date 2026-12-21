#!/usr/bin/env python3
"""Compact timeline of an agent run: reasoning, tool calls, and what each build reported.

    python3 tools/trace.py runs/<label>/<task>.jsonl [--full]
"""
import json, re, sys

def short(s, n):
    s = re.sub(r"\s+", " ", s).strip()
    return s if len(s) <= n else s[: n - 1] + "…"

def main():
    path = sys.argv[1]
    full = "--full" in sys.argv
    n = 100000 if full else 600
    turn = 0
    for line in open(path):
        e = json.loads(line)
        t = e.get("type")
        if t == "assistant":
            for c in e["message"]["content"]:
                k = c.get("type")
                if k == "thinking" and c.get("thinking"):
                    print(f"  ~ think: {short(c['thinking'], n)}")
                elif k == "text" and c.get("text", "").strip():
                    print(f"  > say: {short(c['text'], n)}")
                elif k == "tool_use":
                    turn += 1
                    i = c["input"]
                    name = c["name"].replace("mcp__ploceus__", "")
                    if name in ("Write", "Edit"):
                        body = i.get("content") or i.get("new_string", "")
                        arg = f"{i.get('file_path', '').split('/')[-1]} ({len(body.splitlines())} lines)"
                        if name == "Edit":
                            arg += f": {short(i.get('old_string', ''), 120)} => {short(body, 200 if not full else n)}"
                    elif name == "Bash":
                        arg = i.get("command", "")
                    elif name == "Read":
                        arg = i.get("file_path", "").split("/")[-1]
                    else:
                        arg = json.dumps(i)
                    print(f"[{turn}] {name}: {short(arg, 300 if not full else n)}")
        elif t == "user":
            content = e["message"].get("content")
            if isinstance(content, str):
                print(f"=== USER: {short(content, 400)}")
                continue
            for c in content or []:
                if c.get("type") != "tool_result":
                    if c.get("type") == "text":
                        print(f"=== USER: {short(c['text'], 400)}")
                    continue
                body = c.get("content")
                if isinstance(body, list):
                    body = " ".join(x.get("text", "") for x in body if isinstance(x, dict))
                body = body or ""
                m = re.search(r"built in [^\n]*", body)
                codes = re.findall(r"(?:error|warning)\[([EW]\d{4})\][^\n]*", body)
                lines = re.findall(r"(?:error|warning)\[[EW]\d{4}\][^\n]*", body)
                if m or codes:
                    print(f"    <- {m.group(0) if m else ''} {' '.join(codes)}")
                    for l in lines[:6]:
                        print(f"       {short(l, 220)}")
                elif c.get("is_error"):
                    print(f"    <- ERROR {short(body, 300)}")
        elif t == "result":
            print(f"=== result: {e.get('subtype')} turns={e.get('num_turns')} cost={e.get('total_cost_usd')}")

main()
