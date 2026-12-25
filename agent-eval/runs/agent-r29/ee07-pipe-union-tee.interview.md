# ee07-pipe-union-tee

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the tools should have said**
- **Drawing leaves out the G threads.** The holes were written as `hole(G1/2x16 bsp thread, depth: 18)`, but the drawing gives only `Ø19.1`, `CBORE Ø8.8 x 11 DEEP` and `CBORE Ø11.8 x 16 DEEP`. M6 does get `2x M6 TAP`. It should say "G1/2 x 16 deep, drill Ø19.1 x 18 deep". The drawings doc says "gears, threads, knurls and lettering are in the notes", but I found no G thread in the drawing's text apart from the title.
- **Wrong inlet depth.** The drawing says `Ø19.1 x 35.5 DEEP`, but the hole is Ø19.1 x 18, then Ø15 to 35.5. Starting the gallery on `inlet.floor` didn't change this. The stepped gauge and outlet holes came out right. The command gave no warning in either case.
- **W0762 was misleading.** It said "no straight cutter reaches `gauge_feed.bore` from any side", though the hole was drilled straight down from the open top. It went away when I made the block taller. I don't know what triggered it. The real fault was the 0.5 mm wall beside it, which was my layout mistake; W0764 and `min_wall` described that well.

**2. What would have shown them**
- **Thin wall:** the `x=0` section and the `min_wall` line both showed it.
- **Drawing errors:** no build view or digest line showed them. The digest has the right sizes, so comparing it with the callouts would catch both. I found them by searching the SVG text, and never viewed the sheet as an image.

**3. Other confusing or missing things**
- My search for G1/2, G1/4 and BSP in the topic docs found nothing. `ploceus hardware G1/4` gave the syntax.
- Nothing I read says what the `16` in `G1/2x16` does when `depth: 18` is also given. I assumed it was thread length.
- `pressure` on open ports leaves out the push on the fittings that close them. The digest reported a net 439 N but didn't flag this. My reply should have mentioned it too.
- `ploceus drawing design.weave scratch/d.png` wrote `d.png.svg`. It should point to `--png`.

**4. What I couldn't do**
- I found no way to add or correct a drawing callout from the `.weave` file, so the user has to edit the drawing by hand.
- I also found no simple way to say "this port is plugged and under pressure". I didn't search the docs thoroughly for either.

**5. The most helpful single change**
Make the drawing build its hole callouts from the hole features, including thread name, thread depth, drill depth and each coaxial step. It should warn when a callout differs from the model.
