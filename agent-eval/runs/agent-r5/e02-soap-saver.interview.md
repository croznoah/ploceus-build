# e02-soap-saver

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Corner radius in points.** I wrote `[x, y, r: 12]`, but it must be `[x, y, 12]`. This was partly my fault: I wrote the file in the same call that printed the outlines doc. The quick reference shows only `r:` for all bends. E0101's fix talked about naming points, which was the wrong guess. It should say: "corner radius is the third number: `[sx, -28, 12]`".
- **Loop inside a part.** The reference says `for` works "at the top level, in a part or in `assembly`", but its examples only index parts. I wrote `rib[i] = add …` and got "every feature line is `rib = <shape or operation> …`". It should say whether features can be indexed, and suggest `at [for i in …: {…}]`, which worked.
- **Face names with `along +x`.** `dish.base.bottom` failed because that face points to -x. The reference explains this for `along -y`, and I missed that it applies here. E0641 lists the faces left, but not their directions. "side(1) faces -z" would have saved me working it out.
- **Strength check.** With `rests`, the check was skipped. The message gave two reasons: contact that only pushes, and meshing that timed out on my rib fillets. I changed both at once (`fixed`, and chamfers), so I don't know which one mattered. `fixed` is also not quite true, since the dish only stands on the counter. The message should name the one blocking cause.
- **Rim rounding.** Rounding only the top face left a visible step where the rim dips. Rounding the whole rim gave E0904. I left it square and told the user.

**2. What would have shown them**
- The digest line "1.07 mm short of `rimwall`" caught a dirt-trapping gap that I hadn't noticed in the render. That was very useful.
- The studio iso view showed the rim step, and N0111 listed its location.
- The syntax and face-name errors needed better messages, not views. Facing directions in the digest would have helped with the face name.

**3. Other confusing points**
- W0541's advice, "a peg needs a lip or a hook behind the board", doesn't suit a dish on a counter. My load also pushed sideways there, because I had picked the whole `base`.
- W0541 went away when I moved the load, yet the dish can still slide or tip if someone leans on the spout. No check in the final file covers that.
- N0604 suggested printing on the +y side because of the load path, even though the safety factor was 578. That's a distraction.
- Errors were printed twice when I ran build and then render.

**4. What I couldn't do**
- Round the whole swooping rim in one line.
- Index features in a loop.
- I also didn't find a way to check that water runs out of the spout. I judged drainage from the slope and a section view, and I didn't open the sims doc, which covers water.

**5. Most helpful single change**
Make the error fixes recognise near-miss syntax and print the user's own line corrected. That would have fixed all three errors in my first build.
