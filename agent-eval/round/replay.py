#!/usr/bin/env python3
"""replay.py run.jsonl out-dir: every version of the design a run built, by running its own edits again
in an empty folder with a stand-in `ploceus` that only keeps a copy of the file."""
import json,os,re,subprocess,sys,tempfile,shutil
run,out=os.path.abspath(sys.argv[1]),os.path.abspath(sys.argv[2]); os.makedirs(out,exist_ok=True)
name=os.path.basename(run)[:-6]; w=tempfile.mkdtemp(prefix='replay'); b=tempfile.mkdtemp(prefix='replaybin')
open(b+'/ploceus','w').write(f'''#!/bin/bash
for a in "$@"; do case "$a" in *.weave) [ -f "$a" ] && s=$(md5sum < "$a" | cut -c1-8) && ! ls {out}/{name}-*-$s.weave >/dev/null 2>&1 && cp "$a" {out}/{name}-$(printf %02d $(cat {b}/n))-$s.weave;; esac; done; exit 0
'''); os.chmod(b+'/ploceus',0o755)
env={'PATH':b+':/usr/bin:/bin','HOME':w,'PLOCEUS_DOCS':w}
n=0
for l in open(run):
    e=json.loads(l)
    if e.get('type')!='assistant': continue
    for c in e['message']['content']:
        if c.get('type')=='tool_use' and c.get('input',{}).get('command'):
            n+=1; open(b+'/n','w').write(str(n))
            subprocess.run(['bash','-c',c['input']['command']],cwd=w,env=env,capture_output=True,timeout=20)
shutil.rmtree(w); shutil.rmtree(b)
