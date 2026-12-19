# x-desk-files

## Problems

A reviewer found these problems:
- no design.panda
- no design.panda
- judge: no design

## Answer

1. **Why there was no `design.panda`.** The system prompt says "Keep the design in `design.panda` unless the user names another file." I read the user's "keep each module in its own file" as permission to use any layout, and I named the assembly `desk.panda`. I never weighed the default against that. The user didn't name a file, so the default applied, and I should have written the assembly as `design.panda`. I did notice that the skill's example calls its assembly `enclosure.panda`, and I copied that pattern instead of the prompt's rule. All three reviewer lines are one mistake.

2. **Did I see it in the renders or digest?** No. I built `desk.panda` explicitly each time. The build never complained, and nothing in the digest or images shows what the file is called. A fixed filename is not something a build can check. What would have helped: a build with no `file` argument that fails visibly when `design.panda` is missing, or a final checklist line in the prompt: "does `design.panda` exist?"

3. **What was confusing or missing?**
   - The `panda-files` skill says "`enclosure.panda` // the assembly". That reads as a model to copy and conflicts with the `design.panda` default. It never says the top-level assembly should be `design.panda`.
   - The build tool's description says "the design file (default design.panda)". That reads as a convenience, not a requirement, so I overrode it.
   - Smaller point: the digest said `no_overlap ... is not evaluated yet`, but the skill's own example uses `check no_overlap(...)`. That is misleading.

4. **The single change that would help most.** Make `panda-files` say plainly: "The assembly file is `design.panda` unless the user names another file. Part files go in `parts/`." Also change the example's `enclosure.panda` to `design.panda`.
