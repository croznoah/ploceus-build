#!/usr/bin/env python3
"""brief.py run.jsonl [cmd-chars]: reasoning, commands and only the problem lines of each result."""
import json,re,sys
C=int(sys.argv[2]) if len(sys.argv)>2 else 900
last=0;model=tool=0;n=0
def cut(s,k): return s if len(s)<=k else s[:k*2//3]+" …["+str(len(s)-k)+"]… "+s[-k//3:]
K=re.compile(r"^(error|warning)\[|^\s+= fix|FAIL|^\s+skip |built in|killed|Traceback|^no |not found|E0\d\d\d|partial:|fine FEA|not drawn")
for l in open(sys.argv[1]):
    e=json.loads(l); t=e.get("type"); at=e.get("at",0)
    if t=="assistant":
        for c in e["message"]["content"]:
            k=c.get("type")
            if k=="thinking" and c.get("thinking"): print(f"~~ [{at-last:.0f}s] {cut(re.sub(r'\s*\n\s*',' ',c['thinking']),1500)}")
            elif k=="text" and c["text"].strip(): print(f"## [{at-last:.0f}s] SAY: {cut(c['text'],1500)}")
            elif k=="tool_use":
                n+=1; i=c["input"]; print(f">> #{n} [{at-last:.0f}s] {cut(i.get('command') or json.dumps(i),C)}")
        model+=at-last; last=at
    elif t=="user":
        cs=e["message"]["content"]
        if isinstance(cs,str): print("== USER",cs[:500]); last=at; continue
        for c in cs:
            if c.get("type")=="text": print("== USER",c["text"][:500])
            elif c.get("type")=="tool_result":
                b=c.get("content"); b=b if isinstance(b,str) else "\n".join(x.get("text","") for x in b or [])
                seen=[]
                for x in b.splitlines():
                    x=x[:260]
                    if K.search(x) and x not in seen: seen.append(x)
                print(f"<< [{at-last:.0f}s tool, {len(b)} chars]"); [print("     ",x) for x in seen[:14]]
        tool+=at-last; last=at
    elif t=="result": print(f"== RESULT turns {e.get('num_turns')} cost {e.get('total_cost_usd')}")
print(f"== model {model:.0f}s tools {tool:.0f}s")
