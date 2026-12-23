# d02-plant-sign

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **`ignore: [name, date]` gave two E0206 errors.** I copied the form from the params doc, `check safety_factor(cage, ignore: [heads, label]) >= 2`, which uses bare feature names. The message said "define it first with `param name = …`", which is the wrong fix. It should say: "`name` is a feature of `stake`; write `stake.name`". The doc example should be `[cage.heads, cage.label]`, or bare names should work there. I haven't checked whether the doc form works in some other context.
- **W0600 on the date text.** I chose size 6.5 bold because the shapes doc says "about `size: 6` for plain text, 5 for bold". The build then found strokes of 0.73 mm and gaps of 0.57 mm. The doc and the check disagree. The fix, "size: 9.5 or more (86 mm wide then…)", ignores the 90 mm sign. Size 7.5 with `spacing: 0.3` cleared it, so the message could have offered a combination like that.

2. **Would a view have shown them?** Neither, really. The first is a naming error, and the build caught it straight away. For the second, the W0600 line was the only useful sign, and it was clear about where the thin spots were. The renders didn't reveal thin strokes to me.

3. **Other confusing points**
- The engineering render shows raised text of the same colour as dark outlines on dark green, so legibility is hard to judge. The studio view was better.
- "partial: what failed… is missing below" appeared though only a check's argument had failed and all the geometry was there. The `safety_factor` check was also listed as a pass, with `ignore: …`, so I couldn't tell whether anything had been ignored.
- For `polygon … along -y`, it is easy to forget that `.top` is the front face. The digest's "facing -y" helped.

4. **What I couldn't do**
- I know of no check for how well a spike holds in soil. I used `fixed … within z`, which assumes perfect grip. I didn't search the docs for a soil support.
- I'd have liked to give the letters a second colour at a layer height. I didn't look for a way, so it may exist.

5. **Single most helpful change:** make bare feature names work in `ignore:` when the check already names the part, or at least have E0206 suggest `stake.name`. That was the only thing that stopped the build.
