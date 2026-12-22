# Industrial design workflow

The desktop agent and the default evaluation share [the workbench](../ui/agent/workbench.py) and its prompt, built from [kit/system.md](kit/system.md). Start a fresh chat after rebuilding the CLI. A packaged app also needs its new kit and binary. For open-ended consumer products the agent gets a form brief, two worked examples, a comparison of rough concepts and a final visual review. Small edits, constrained reproductions and standard components can skip exploration. This is model guidance. The agent can still skip a step. Inspect `design_views` in results to see the MCP modes requested.

## Local tools

Run from the repository root. These commands make no model calls.

```sh
cargo build --release -p ploceus-cli
target/release/ploceus inspire "phone stand cat" refs.png
target/release/ploceus compare study.png examples/designs/ribbon.weave examples/designs/kitten.weave
target/release/ploceus render examples/designs/kitten.weave product.png --style studio --view iso
target/release/ploceus render examples/designs/kitten.weave outline.png --style silhouette --view front
target/release/ploceus render examples/designs/kitten.weave fit.png --section x=0
python3 -B agent-eval/test_design.py
```

The MCP `build` tool accepts `inspire` with keywords or `concepts` with two or three complete source strings. These calls work before a file exists and leave the design and its diagnostic history alone. Each column fits its own object. Compare proportion, not absolute scale. References come from a [small local catalog](../examples/designs/README.md) ranked by object and technique keywords. Rebuild after changing a study.

Ordinary builds keep the engineering views. The optional `style` values `studio` and `silhouette` hide reference parts by default. Studio uses a perspective isometric view, orthographic elevations, soft projected shadows and screen-space shading. Silhouettes show the filled projection, including visible through openings. The form report measures solid volume, bounding-box occupancy, centroid height, largest planar face and approximate projected coverage on a 144 × 144 grid per axis. These figures depend on orientation. They never fail a design. Volume is solid CAD volume, not slicer material usage.

For a leaning product, `loft(rect(40,24,r: 6),rect(25,16,r: 5),at: [[0,0,0],[0,12,48]])` shifts the top along local y. Heights must increase. Scalar height lists still work. Feature dimension checks use the world bounds at the feature's construction step, including all copies. A tilted or repeated cut can occupy a wider span than a single local opening. Model the object that goes inside to verify fit.

## Compare two runs by preference

[24 briefs](tasks_design.json) cover consumer products, character design and mechanical parts; [8 transfer briefs](tasks_transfer.json) test how well the examples carry over. Use the same model, effort, tasks and repeat count for both runs. These make live calls with the usual evaluation credentials.

```sh
python3 agent-eval/run.py --tasks-file tasks_transfer.json --model opus --variant E --label pref-E --interview off
python3 agent-eval/run.py --tasks-file tasks_transfer.json --model opus --variant F --label pref-F --interview off
python3 agent-eval/preference.py out/review --runs agent-eval/runs/pref-E agent-eval/runs/pref-F
```

`--variant E` runs the kit prompt as written, with Bash limited to `ploceus`. `--variant F` (the default) runs the workbench below, the way the app does.

Open `out/review/vote.html` locally. Each pair has randomized order. The page embeds the images and exports votes locally. Keep `key.json` separate from voters. Score the downloaded file with `python3 agent-eval/preference.py out/review --votes votes.json`. The score reports wins and ties, plus for each run: engineering results, task outcomes, time, generator tokens, cost, builds with errors and solid volume. Costs exclude the grading judge. Missing or unbuildable pairs get no preference vote, so check the skipped list and all engineering failures before interpreting wins.

## Workbench (the desktop agent, `--variant F`)

[`ui/agent/workbench.py`](../ui/agent/workbench.py) is shared by the desktop agent and `run.py --variant F`. It wraps `ploceus mcp` and adds a second tool, `shell`.

- **Shell.** Bash and Python run in a private copy of the design folder, with CPU, memory and file-size limits and no credentials in the environment. Only changed `.weave` files outside `ideas/` are copied back. Since 22 December 2026 there is no sandbox (it was Bubblewrap, with no network): an agent under test could reach this repository, its reference answers included, so read a surprising result's transcript before trusting it.
- **Before the first inference.** The harness classifies the request with deterministic rules: 0 for edits, standard parts and dimensioned primitives, 1 for ordinary products, 2 for open styling words such as sculpted, stand, dock, lamp or kettle. Levels 1 and 2 attach two catalog references and their render. Level 2 also asks for two silhouettes.
- **Every build.** Each change to the main design returns the digest, the advisory form report and one review sheet: studio view, front and right silhouettes, assembled front and a central section. A sheet that is almost unchanged from the last one is replaced by a note. Two or more files in `ideas/` are compared automatically.
- **Completion gate.** When the agent stops, the harness checks the files on disk. The current revision must have been seen and be clean (0 errors, 0 warnings, no failed or skipped checks). At level 2 a comparison must show at least two different silhouettes: at least 8% of their combined ink differs and neither has errors. If something is missing, the harness sends the evidence back once. The desktop app shows any remaining gap with the reply.
- **CLI.** `ploceus search`, `inspect` and `verify` (`--set name=value`), `sweep --param name=a:b:step` and `optimize --vary a,b --minimize volume --require checks`. These only read the design.

```sh
python3 agent-eval/run.py --tasks-file tasks_transfer.json --model sonnet --variant F --label bench-F --interview off
python3 -B agent-eval/test_workbench.py
```

`total_cost_usd` from a resumed session is the session's running total. `run.py` counts only the increase.
