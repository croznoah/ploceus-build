# l04-monitor-riser-sheet

## Problems

A reviewer passed the design.

## Answer

**1. Problems**

- **The strength checks never ran.** This was the main problem: both `deflection` and `safety_factor` stayed `skip` on a plain 3 mm folded sheet.
  - The message said "FEA would need about 296,378 tetrahedra" and blamed "the small facets of `riser.lip_f.round(5)`". That looks wrong or incomplete: my stand-in with sharp corners and no rounds got no result either. It should say "the part is thin sheet over a long span; solid elements don't suit it".
  - Its suggested fix, `ignore: [lip_f, lip_b]`, would remove the folded edges that make the riser stiff. My calculation gave 4.3 mm without them and 0.29 mm with them. The message should warn when an ignored feature carries load. I didn't try it.
  - "or give them a larger radius" barely helped: going from 3 to 4.5 mm only cut the estimate from 364,294 to 296,378.
- **The stand-in's skip reason was misleading.** It said "not worked out: the build stopped before it came to the loads", but the digest listed the loads and stderr said "fine FEA … gave no result (16.2 s)". It should say the solver ran out of time, if that is what happened.
- **Bend radius.** The sheet doc says `r` is "about `t`; 2 to 3 times `t` for hard aluminium", without saying which grades are hard. I used 3 mm and W0766 asked for 4.5 mm. The warning was clear, but its fix says "or a softer grade (5052 for aluminium)" when the part already was 5052.

**2. Would a view or digest line have shown it?**

- **Sag:** no render would show it. The `structural:` note gave only a bound, "safety factor at most 284544", which is useless and could falsely reassure. A deflection estimate there would have helped.
- **Bend radius:** the digest did show it, through W0766 and the failed `makeable` check.

**3. Other confusing or missing things**

- The params doc says "a check it cannot answer quickly gets a finer run by itself" and "`fine: true` asks for up to 20 s". Neither says that thin sheet may get no answer at all.
- The sheet doc has no example with flanges on all four sides of a top, or of the relief slot where two bends meet at a corner. I worked that out myself.
- N0101 reported my edge notches as "hollows open to the top with nothing modelled in them", which was noise.
- The summary says "0 errors, 0 warnings" while both strength checks are unproven. It does add "2 checks NOT RUN", but that is easy to miss.

**4. What I couldn't do**

- Solve the part as a shell, or as a half or quarter model using symmetry.
- Record an outside calculation as evidence for a skipped check. I could only put it in a comment, which goes stale if a parameter changes.
- Write a flange as one feature, such as "bend this edge down 25 mm, with relief". I had to cut a strip and add a `stroke`.
- Use SciPy: it isn't installed, so I wrote the solver in plain Python.

**5. The one change that would help most**

Add a shell solver for `made: sheet` parts. The build already knows the thickness and the bends, and my rough shell model ran six cases in about 12 seconds in plain Python. Sag and strength would then be checked on every build.
