# A round in a cloud session

You run one set of design prompts through the agent the Ploceus app uses, judge what comes out, and
report what went wrong and why. **Change nothing in the repository's code, docs or kit**: other
sessions run other sets at the same time, and all fixes are made once, later, from the reports.

## Run

1. `cargo build --release -p ploceus-cli` (some minutes: run it in the background and wait for it).
   Note how long it took, `nproc` and `free -g`.
2. The agent signs in with the token in `PLOCEUS_EVAL_TOKEN`. Check only that it is set (`[ -n
   "$PLOCEUS_EVAL_TOKEN" ]`); never print it, write it to a file or look for another way to sign in.
   If it is missing, do the rest that needs no token and say so in the report.
3. `JOBS=2 agent-eval/round/round.sh agent-eval/round/prompts/<set>.json <round>` in the background.
   Results: `agent-eval/runs/<round>/`: `results.json`, and for each prompt `<id>.weave` (or
   `<id>.files/`), `<id>.jsonl` (the transcript), `<id>.steps/`, `<id>.interview.md` (what the agent
   says confused it).

## Judge

- Pictures: `agent-eval/round/sheets.sh agent-eval/runs/<round> <dir>` (four views each) and
  `studio.sh` (one good picture each). Look at every design yourself. Is it what was asked for? Would
  it work, fit, print or be machinable, and look good? Do its sizes agree with the prompt?
- `agent-eval/round/brief.py agent-eval/runs/<round>/<id>.jsonl` shows its reasoning, its commands and
  the problem lines of each result, with times. Read all of them, and look for: errors that sent it
  the wrong way, guesses at syntax the language does not have, warnings that did not help or were
  wrong, documentation it looked for and did not find, checks that did not answer, checks that passed
  and should not have, slow commands, and features asked for that it never found.
- Rebuild a small example of each problem (`target/release/ploceus build x.weave`) to be sure it is
  real and to find the smallest design that shows it. A strength check that runs out of time may be
  this machine being slow: list it apart, with the design.

## Report

Write `agent-eval/round/reports/<round>/REPORT.md`:

- **Numbers:** build time, cores, minutes for the round; per prompt: seconds, turns, cost, errors and
  checks at the end, your verdict (good / flawed / wrong) in one line.
- **Problems**, the most important first. For each: what happened, in which prompts, why (the file and
  line in the kernel, language, checks or kit docs if you found it), the smallest design that shows it
  in a code block, what is said now and what should be, and how sure you are.
- **Ideas:** language features it reached for, warnings to drop or reword, docs to change.
- **Only slow here:** what ran out of time.

Beside it put each `<id>.weave` (with its files) and its studio picture, at most 300 KB each. No
transcripts, no tokens, no home paths: the repository is public.

Commit only that folder to a new branch `rounds/<round>` and push it. No pull request, no change to
`master`, and no co-author or "generated with" lines in the commit message.
