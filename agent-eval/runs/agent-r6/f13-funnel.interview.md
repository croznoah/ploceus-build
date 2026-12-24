# f13-funnel

## Problems

A reviewer passed the design.

## Answer

**1. Problems**

- **E0598 on the funnel (cost the most).** It said "the shape runs through itself there: make `body` smaller… an outline's points must not cross". The outline was fine, and `body` had built cleanly before I changed the handle. The fault appeared only when the handle's slanted sides crossed the lip cone, and straighter sides cleared it. I don't know the true cause; it may be a kernel or faceting fault. The message should say: "`body` was valid until `handle` was added; the fault is where `handle.side(1)` crosses `body.side(8)`; try changing that crossing." It blamed `body`, then `bowl`, never `handle`. I wrongly blamed the coincident cut and reordered the features, which didn't fix it.
- **Mesh holes all landed in the centre.** I wrote `at circle(6*n, d: …) at {z: …}`. It seems the second `at` silently replaced the first. I got only W0510 on `mesh3`: "`mesh3` does not change the part". It should be an error: "two `at` on one feature; only the last is used".
- **Handle rounding.** E0341, E0520 and E0904 came one after another. E0904's advice to use `edges(face, feature)` led to another corner error. `chamfer handle.bottom.edges 1.5` worked in the end. E0904 could try a chamfer and suggest it.
- **Strength never solved.** The skip said "a larger radius there (wider facets), or a chamfer, meshes far coarser", but named large bowl cones, where that advice doesn't apply. `fine: true` didn't help. Estimates also swung widely between similar shapes, from about 127,000 to 869,000 tetrahedra.
- **Misleading strength pass.** `fixed strainer.basket.side(-z)` held four faces, apparently including the floor. A test variant then passed with a safety factor of 225. The load list did say "4 faces, facing -z", but a warning that the support includes the loaded region would help.

One mistake was mine: a test loop kept rebuilding an old scratch file.

**2. What would have shown it**

- The section view showed the single centre hole clearly, and the strainer's "14 faces" was a clue.
- The top and section renders showed odd slivers in the bowl for the first E0598, but not the cause.
- A picture of the held and loaded faces would have exposed the support mistake.

**3. Other confusing things**

- The instructions name the topic docs as `$PLOCEUS_DOCS/ploceus-<topic>/SKILL.md`. I guessed `ploceus-cli`, since `ploceus docs` lists `cli`, and got "No such file". The two topic lists should match.
- The digest repeats long skip text on every build, so I kept filtering it, which risks hiding something useful.
- "`fine: true` asks for up to 20 s" doesn't say it may still refuse to run.

**4. What I couldn't do**

- Round the handle's lower edge where it meets the bowl.
- Get a strength result for a plain funnel with a handle.
- Fillet the handle before joining it to the bowl. I didn't find a way, though I didn't search the docs for one.

**5. Most helpful single change**

Make strength checks work on ordinary thin, round parts, for example with a shell model or an automatically simplified shape. Both strength checks were still unanswered at the end. Better blame in E0598 would come second.
