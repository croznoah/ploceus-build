# aa13-bird-table-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**

- **Thumb screws ignored by `assembly_safety`.** This cost the most time. The digest said "thread 0.5 mm into `block3`, 12.5 mm of it past the mouth of the insert", so the build knew about the joint. The strength check then failed with "comes loose: nothing ends up holding it; fix: more screws, thicker ones". The only clue was "8 screws tightened" in the `--detail all` text. My reading is that screws in inserts aren't counted. It should say: "not counted: M6x25 thumb screw at bracket1.knob (held by an insert)". `ploceus-sims` says "It needs screws that hold", but I found nothing there about inserts.
- **Whole-table strength check skipped.** "did not finish within its budget (7.4 s…)" suggests `fine: true`, which also stopped at about 7 s. `ploceus-errors` says it "runs FEA for up to 20 s". The suggestion "ask it of a slice of the part" doesn't say how. For an assembly, I had to copy parts into scratch files by script.
- **`part bracket[1]`.** My instructions say "`blade[3]` names one", and I took that to work for declaring a part too. The E0101 message was clear and fixed it at once.
- **Two joints in one `for` in `assembly`, separated by `;`.** The error was "`rim2` is not a clause", plus a second error on the correct line after it. It should say: "one joint per `for` line here".
- **`for k in 1..n` with `n = floor(…)`.** "counts in whole numbers, got a plain number" is confusing, because `floor` gives a whole number. The fix it offered didn't fit. `for k in 1..12 if k <= n` worked, and the message could suggest that.
- **`||`.** I saw only "E0003 |" because I had filtered the output, so I can't judge the full message. The quick reference doesn't mention `or`.

**2. Would a view or digest line have shown it?**

- For the thumb screws, no render would have: the section view showed them correctly seated. A digest line listing which screws the strength check counts would have.
- The rest were syntax errors or timeouts, so no view would have helped.
- The hinge layout I dropped (screws landing in the 12 mm edge) I caught by arithmetic, before building it. A section view would have shown it.

**3. Other confusing or missing things**

- W0769 says a strip "warps or burns away" about a countersink near an edge. That describes laser cutting, not a drilled countersink.
- N0305 says `gable1` "tips over if tilted 2.2 deg", though it is screwed in place. That is noise.
- The same `cat` check passed in one build where the slots had failed, then skipped once they were fixed. A pass from a partial build could be marked as such.
- `--zoom` with `--style studio` cropped the table badly in both of my tries.
- The catalogue found nothing for "wing screw" or "hook eye". Suggesting "thumb screw" for the first would help.

**4. What I wanted to do but couldn't**

- Run a strength check on a few named parts of the real design, without copying them.
- Include the hook-and-eye catches from the catalogue.
- Declare one bracket and place it four times, turned about the post. I didn't find a way, though I didn't search the docs fully.
- Say that a joint is undone by hand, and have that checked. I could only write it in the hardware label.

**5. The single most helpful change**

Let `assembly_safety` take a list of parts, for example `check assembly_safety(tray, only: [tray, block3, bracket1])`, and always print which fasteners it counted and which it left out. That would have avoided the scratch copies and exposed the thumb screw problem immediately.
