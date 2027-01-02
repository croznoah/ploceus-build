---
name: ploceus-errors
description: How to read the ploceus build digest, what each diagnostic code means and how to fix it, and which features are not built yet. Load when a build reports an error or warning you do not immediately understand.
---

# Reading the digest

```
built in 64 ms, 2 parts, 1 error, 0 warnings
part box (PETG): 50 x 40 x 18 mm, 9,683.4 mm³, 40 faces
  body    rounded_box 50x40x18 r3          35,860.9 mm³     <- part volume after this feature
  posts   cylinder d6 h4 on cavity.floor x4   9,831.1 mm³   <- x4: four copies
  cable   slot 10x5                         FAILED (see problems)
  lid_cut box 20x10                         skipped (needs cable)
problems
error[E0514] box.cable: `body` has no face `sid(-x)`
  --> design.weave:9:30
   = fix: did you mean `body.side(-x)` (tried: it builds)?
```

- The build keeps going past a failed feature, so one build shows every problem. Fix them all in one edit.
- A feature marked `skipped` uses a failed one. Fix the failed feature first.
- Each problem gives its line and column, and what to do about it, by what is known of that:
  - `= fix:` was made on a copy of your design first, as written, clears the problem and breaks nothing else: `(tried: it builds)`. It is a way out, not always the one you want: it knows the shape, not what the part is for. `(tried: it clears this; then …)`: right, and the next problem shows.
  - `= idea:` was not tried, or was and spoils something else: `(tried: it clears this, but then …)`. Weigh it; it may not suit this design. Code with `<face>` or `…` in it is a pattern to fill in.
  - `= tried:` lists what was tried and does not work: do not write that, think of something else.
- Check that the volume changes on every feature line. If a cut leaves the volume unchanged, it missed the part.
- Clear warnings without removing anything the request asked for. When a warning cannot be cleared without breaking a requirement (a requested slot whose roof bridges too far), keep it and say why on its own line, at the top level or inside the part: `accept W0752 platform.track "the slot was asked for; print with supports"` (a part, or `part.feature`, narrows it). The warning then shows as `note[N0590] accepted W0752 …` with your reason, still listed but not counted (`0 warnings (1 accepted)`); say so in your reply. A reason covers what it names: where a part runs into two others, name each one that is meant (`accept W0570 bolt "clicks over ridges, the padlock comes off first"`), or the other is asked about (W0593). An `accept` of a warning the build does not give is a note (leave it or remove it); one that names the wrong place is a warning (W0591), and errors cannot be accepted (W0592): fix them.

## One shape for every result

Everything the build says has a stable code and the same shape: `level[CODE] where: message`, then `--> file:line:col`, the line with a caret, and `= fix:` or `= idea:`.

- Levels: `error` (not built), `warning` (built, but probably not what you meant), `FAIL` / `pass` / `skip` / `look` / `wait` (simulated: `ploceus test` runs it) / `est.` (an estimate that keeps the limit: never a pass) (a `check` line; its code ends the line, `[C0201]`), `note` (a fact the build measured or simulated, `note[N0200] screws: …`).
- A `skip` is a check the build could not answer, never for want of time in a strength or heat check; it says why and what answers it. Keep the check in the design: it is tried again on every build, a simulated one by `ploceus test`. Deleting it only hides the question; if it stays skipped, tell the user it was not checked.
- Letters: E refusals, W warnings, C checks, N facts. Codes never change number. `ploceus docs codes` lists every one; `--json` gives each result as `findings` with part, feature, face, file, line and the point it is at.
- `= downstream:` under an error lists what it took with it (skipped features, parts standing on them, checks not run). Everything else was built: fix the error and they come back.
- `note[N0501] recovery:` after an edit broke the build: which change since the last build that worked did it (a number: the value nearest yours that still builds; a line: its old and new text). Take the smallest of those changes.
- A long digest is summarised past its budget (about 2,000 tokens): feature tables of parts with nothing wrong, long notes and warning excerpts are shortened, and it ends with `summarised: …`. Errors, failed checks and each part's size line are never cut. Ask for the rest by name: `detail: "box"` (`--detail box` on the command line), `box.vents`, a code like `W0530`, `notes`, or `all`.

## Faces that split or merge

A face keeps its name when later features trim it or merge it with a flush neighbour (the merged face answers to both names). When a later cut splits it into pieces, `on body.top at {x: 20}` still works (the point says which piece). `on body.top` alone is refused with E0545, naming the pieces with their extents: write `on body.top.piece(+x)` (the piece furthest toward +x) or `piece(2)` (the second along the way they spread). A face covered or cut away (E0515) names the face now over its middle: `write on riser.top`.

# Codes

| code | meaning | usual fix |
|---|---|---|
| E01xx | syntax: unexpected token, unmatched bracket | one feature per line; continuation lines indented deeper |
| E0201 | a name is defined twice | rename one |
| E0203 | first feature has `add`/`cut` | drop the keyword on the first feature |
| E0204 | a later feature has no `add`/`cut`/`intersect` | add the keyword |
| E0206 | unknown name | use the suggested name; define it with `param`/`let` first |
| E03xx | a wrong value: unknown or missing argument, wrong type, negative size, radius too big, a count that is not a whole number | follow the fix line; see `ploceus-shapes` for arguments |
| E0304 | `posts[3]` when `posts` has fewer copies, or `[k]` on what is not a feature | copies count from 1 in the order written; the digest's `x3` says how many |
| E0401 | param outside its range | change the value or widen the range |
| E0402 | a param set (by a `variant`, `--set` or `use`) to another kind of quantity than its own value | give it in the param's own kind (a length for a length) |
| E0110 | a word that does not go in a `load`/`pressure`/`torque`/`fixed`/`gravity` line or `loadcase` | `load 20 N at hook.tip toward -z`: `at`, `on`, `toward`, `around` |
| E0620, E0621, W0621 | a `printer` key, unit, value or material it does not know; `drawing` in anything but `inch` or `mm`; a second `printer`; a layer over 80% of the nozzle | follow the fix line: `printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG }` |
| W0620 | a made part larger than the printer's bed as it lies when printed | turn it with `print:`, split it, or a larger printer |
| W0750–W0754 | lying the way it prints (with a `printer` block or `print:` on any part; N0610 names parts judged as modelled): an island in mid-air, faces past 50 degrees or ledges more than four lines wide that need support (45 is a safe slope to draw), a bridge longer than the material spans, a level round hole too big, a small foot on the bed. Each names the face and where it is | the fix turns the part (`print: -y`, `print: auto`, or a flat face of a part modelled leaning, `print: tie.bottom`) where that helps; else it gives a line built and checked to print (a chamfer or `rib(…) between` brace under a ledge or slope, a post under an island, ribs splitting a long bridge, `print: teardrop` on a level hole): add it as written. A slot a part slides along is never narrowed: turn or split the part so the slot stands upright |
| W0755, W0756 | a sharp bottom edge on the bed beside another part (closer than the ~0.2 mm flare), or a fit hole opening on the bed: the first layer flares into the fit (elephant foot) | add the chamfer the fix line gives (one line for every edge listed); a looser fit helps only past the gap it names |
| W0757, W0758 | `print: auto` picked another side than the part is modelled on: a fit hole sized lying one way prints the other way, or a teardrop hole pointed +z no longer has its point on top | write the side it picked (`part bar print: -y {`) so the holes are made for it |
| E0750 | `fit:` with an unknown class, on a screw hole, head or flat, or with a `print:` shape; `clearance(…)` without a fit class (`clearance(a, b)` between two parts is a check) | `hole(d: 8, fit: slide)`: press, snug, slide or loose |
| E0630, E0631 | a `variant` sets a name that is not a param (or is a `let`); two variants with one name | set params only; the error is on the variant's line. A variant value outside the range is E0401 |
| E0640–E0643, W0640 | a load line with no unit or the wrong kind of amount (a pressure in `load`), a face the part does not have left, a point far from every part, a direction that is not one, a load case named twice (or `main`, the name of the lines outside any `loadcase`), two `gravity` lines in one case; loads with nothing `fixed` | follow the fix line; faces are named as anywhere else, and the error says which way each points |
| E0644, W0644 | `cycles` that is not a count or `for` that is not a time on a load line; a sharp inside corner where a loaded part's section steps, raising the stress by Kt | `cycles: 10000`, `for: 1 year`; add the fillet line the fix gives as the part's last line |
| W0643 | a loaded column buckles in a case, long before the material gives | thicker across its thinnest way, shorter, or held at its loaded end too |
| W0642 | a `rests` face with nothing at it, and the loads go away from it: it holds nothing | rest the face the message names, the one a part lies against |
| W0647 | a load on the faces that are `fixed`: it goes straight into what holds the part | hold it where it is screwed or clamped, load the face that is pushed on |
| W0691, W0692 | a line of the `assembly`: a name it cannot use, or a step that cannot be done | the message names an order that works: reorder, or `make` the parts that only go in together (ploceus-assembly) |
| W0693 | `glue … with` a glue it does not know | one of those it names, or the product in quotes |
| W0648 | two loads of one case on the same face pull against each other: together they do nothing | put each on its own side, or in a `loadcase` of its own |
| W0649 | a clip, a hinge or a bent part is stretched past what its material takes, though the check may hold | a longer or thinner arm, less travel, or a material that stretches further |
| E0505 | `pocket` without `on` | pockets are cut into a face |
| E0507 | cut without depth | add `depth:`, `through` or `through wall` |
| E0509 | add without height | add `h:` or `up_to <face>` |
| E0508 | `up_to` face is below the start | pick a face above |
| E0513 | face of another part | place features on faces of their own part |
| E0514 | the feature has no face with that name | use the suggested name; see `ploceus-shapes` for face names |
| E0515 | that face no longer exists | a later feature cut it away; or it is an added feature's `bottom`, the face it stands on, which is inside the part (use its `top`, or the face it was placed on) |
| E0516 | `up_to` a curved face (or one with no area left) | `up_to` a flat face |
| E0517 | `at` got something that is not points | `{x: .., y: ..}`, `[..]`, `corners(w, d)` or a feature |
| E0519 | `through wall` found no wall | the point is off the face: move it onto it |
| E0520 | the geometry kernel could not build it | follow the hint. If it says the case is not built yet, leave that feature out and tell the user: reordering does not help. "zero thickness": a cut stops exactly on another surface; make it a little shorter, or longer so it breaks through |
| E0597 | a line did not finish in ten minutes and was not built; the part is as it was before it | give it less to do: fewer edges or copies, a larger size where faces nearly touch, or split it into several lines |
| E0598 | the part is not a valid solid after that line: faces pass through each other (a helix pitch under its outline's size, a sweep or path folding on itself, a solid wholly inside another), or an open or tangled boundary | follow the fix: make the shape smaller or move it so it does not cross itself; for a broken boundary change a size there a little. A part with E0598 is not exported |
| W0593 | an `accept W0570` whose reason does not name every part it would accept running into | fix the collision that is not meant; name the ones that are in the reason |
| W0594 | an O-ring is pressed too little or too much, stretched, too long or fills its groove: it does not seal, or the lid does not close | the ring size, groove depth or width the fix line gives |
| W0598 | a sliver: a face narrower or an edge shorter than 0.001 mm, where two faces nearly line up or graze | give them the same value so they meet exactly, or move one 0.05 mm or more |
| E0600 | `text(…)`: missing words or `size`, no `h:`/`depth:`, a bad `align`, a font that cannot be read | follow the fix line; see `ploceus-shapes` |
| W0600 | lettering with strokes or gaps under two nozzle lines, 0.8 mm for 0.4 mm (where, along the text) | a larger `size`, `bold: true`, or `spacing:` for gaps |
| W0603 | lettering runs off its face | the `size` it gives, `fit: <mm>` for the largest that goes in, or two lines with `\n` |
| W0601 | characters the font does not have (left out) | other characters, or a `font:` that has them |
| E0610 | `import(…)`: the file is missing, or is of a kind Ploceus does not read (a program's own, like `.sldprt`: the fix says how to export it there) | the path is relative to the design; export as STEP (AP214/AP242) |
| E0611 | the CAD file uses something Ploceus cannot read yet (named, with its `#` number) | export the part again as a solid; or model its outline with boxes |
| E0612 | the STEP file has no solids (only surfaces, wires or a mesh) | export a solid body |
| E0613 | a solid in the STEP file is not closed or its edges miss its faces | repair or re-export it in its CAD program |
| E0614 | `import(…, solid: …)`: the file has no solid of that number | the numbers are in the digest of `include "file.step"` |
| W0614 | the CAD file needed mending on the way in, and the shape may not be quite its own: what (gaps joined, faces turned over, splines refitted, open surfaces left out) and by how much | nothing if the part measures right; else re-export it as a solid |
| W0615 | a solid of an included CAD file could not be read, so it is not in the design: which, and why | tell the user; export that part again as a solid (see `ploceus-import`) |
| E0534 | `pocket` on a round face | cut a `box` or `slot` instead |
| E0535 | `angle`, `lat` or `tube` on a flat face, or a bad key in a round-face `at` | `angle` is only for round faces, `lat` for spheres, `tube` for tori; use x, y, z |
| E0536 | the spot is past the end of the round face | the hint gives the face's range along its axis |
| E0538 | `tilt` without `toward`, a direction straight out of the face, or an angle past 75 | `tilt 30 toward +x`, with the direction along the face |
| E0539 | `spin` is not an angle, or used on a pocket | `spin 45` turns the feature about its own axis, counter-clockwise seen from outside the face |
| E0906 | warning: tilted countersink, counterbore, cone, revolve or pocket on a face | place it by coordinates, `at {x: …, y: …, z: …} along [0.5, 0, 1]`; or tilt a plain hole or shape |
| E0540 | `along` with `on`, `through wall` or a pocket, or not a direction | `along` places freely: drop `on` and give `at {x, y, z}` |
| E0541 | `repeat` without a count and an axis | `repeat 6 around z`; rows, grids and circles of copies are point sets: `at row(4, 20)` |
| E0541 | `shell` given something other than faces of the part | `shell body.top 2` (open faces, then the wall thickness), or `shell 2` for a closed hollow |
| E0329 | a `gear` that cannot be made (fewer than 6 teeth, module too big, pressure angle outside 5–35deg) | more teeth or a smaller module |
| E0537 | the round-face spot gives no direction (a point on the axis), or both `angle` and across-axis coordinates | give one of them |
| E0545 | a face was split by a later feature and named alone, so the feature would stand in the gap | `on body.top.piece(+x)` (the fix names each piece), or keep the name and give `at` a point on the piece you mean |
| E0514 / E0532 in a fillet or chamfer | the edge selector names a missing face, or matches no sharp edges | see `ploceus-edges`; `body.top.edges`, `body.edges(along: z)`, `edges(a, b)` |
| E0700 | a fillet or chamfer that would leave a fin or slit (a wall under half the printable minimum) | the largest smaller size the fix gives, or leave out the edges there |
| E0520 "does not fit" | a fillet or chamfer is bigger than the face beside the edge, or a chamfer than the corner it runs round | use a size under the largest one the hint gives |
| E0520 "the inside would fold over itself" | `shell` walls thicker than a curved (loft, sweep) side bends at some point; the message gives the point and the bend radius | walls thinner than that radius, or a gentler curve there |
| E0543 | `fillet outside` (or `chamfer outside`) given a size range `lo..hi` | give one size, or pick the edges to vary along: `fillet body.top.edges 1..4 along x` |
| E0530 / E0540 on `along` | `fillet … along x` without a size range, or a direction that is not `x`, `-y`, `[1, 1, 0]` | `fillet <edges> lo..hi along x`; see `ploceus-edges`, Sizes that follow position |
| E0544 | `fillet <face> full` on something it cannot round fully: edges instead of a face, a chamfer, `along`, a face without four straight sides, sides too shallow for the round, or sides going opposite ways | pick the face between two sides (`fillet rib.top full`); otherwise fillet its edges; see `ploceus-edges`, Full rounds |
| E0550 | a shell's `with` names a face with no wall (not on the part, opened by the shell, or 0 thick), or one that runs on smoothly into a face of another thickness | `walls = shell body.top 2 with body.bottom: 5`: name faces the shell keeps; see `ploceus-shell` |
| E0551 | `blend a to b` where they do not meet in a sharp edge, a feature into itself, `continuity` not G1/G2, or on a chamfer or shape | name two features that meet: `blend head to neck 3`; `continuity: G2` goes on fillets and blends; see `ploceus-edges`, Smooth blends |
| W0510 | feature does not change the part | a cut that misses, or an add inside the body: check `on`, `at` and the depth |
| W0511 | the part is in separate pieces | what was added floats, or a cut parted it: place it on a face of the part |
| W0536 | solids touch only along a line or at a point (zero thickness there): an added shape that just meets the part, or a cut that just reaches a face or another cut. It builds, touching with zero thickness there | apply the move in the fix (tried: it joins soundly, or leaves no zero wall), or leave a 1 mm gap |
| W0516 | an added shape joins the part only along an edge or over a sliver (narrower than a third of its thickness): a tilted plate whose corner only just reaches a wall | sink it into what it joins by its thickness or more, or place it `on` that face so it sits flat against it; a tilted plate meets a wall along an edge unless it reaches into the wall |
| W0526 | an added shape placed by coordinates touches nothing and stops just short of another feature, or leaves a slit under 0.2 mm beside one: usually an off-by-half in a worked-out coordinate | close the gap, or place it `on` that feature's face; a gap on purpose (a slot for a slat or card) is not warned about once what goes in it is a `bought` or `reference` part written above |
| W0537 | a hole breaks out along its side: only part of its wall is left to hold a pin or a screw; or it runs on `through` past the wall it is for and notches something further along (`through wall` stops at the first) | move it at least its radius plus 2 mm inside the edge, or make the part reach further round it; an open notch on purpose is `cut cylinder(…)` or `cut slot(…)` |
| W0517 | a blind cut breaks into a boss, post or rib that was added on its own (a cable hole nicking a corner boss) | move or shrink the cut until it clears (compare the two features' [x … y … z …] ranges); a cut meant to go into it is placed on its face |
| W0518 | an added feature covers part of an opening cut earlier (a mounting tab over the lower half of a cable hole) | move the opening or the feature clear of the other; cut the opening after the feature only if it should go through both |
| W0519 | an opening cut through a part (a drain, a vent, a cable hole) comes out flat against another part's material, so nothing gets through as assembled (a pot's drain on its saucer's floor) | raise the part on feet or ribs, cut a matching hole or channel in the other part, or move the opening clear |
| W0543 | a passage from the underside the part stands on up to a bought or reference part (a cable route to a device's port) is walled in all round at the floor: the table shuts it | a groove from it out to an edge of the underside, feet under the part, or a way out through a side wall |
| W0544 | a bought or reference part set down in a hollow open above it cannot be lifted out: its top is below the rim (or less than 10 mm above it) with under 15 mm beside it, on every pair of opposite sides | finger notches in two opposite walls down past its top, a shallower hollow, or more room beside it; ignore it if a lid or screws hold it in on purpose |
| E0323 | `port(…, plug: N)` shorter than a plug with the first bend of its cable (30 mm) | leave `plug:` out or make it longer; make room for the plug instead |
| W0545 | a made part is in the way of a plug going into a `port` (it needs about 3 mm round the port and 30 mm straight out, or the port's `plug:`; the table counts) | cut room for the plug (`plug_room = cut fit(board.usb)` in the part in the way: as wide and long as the check needs) and a way out for its cable, or raise or turn what holds it so the port faces open space; the table is not there for something on a wall or a pole: write `mounted on wall` at the top level |
| W0548 | a bought or reference part is modelled hovering above where it would rest: nothing holds it there | model it resting where it really sits (stand it on the face under it), or add the ledge that holds it up |
| W0549 | a held `reference` part is a phone, tablet or earbuds case (by its name) and has no `port`: charging in place is untested | make it `std.phone(w:, h:, t:)` (or `std.tablet`, `std.earbuds_case`), which carries its socket, or cut the socket as a `port` where it really is; the build then checks the plug and its cable |
| W0550 | a cut gives a depth and `through`: the depth is dropped and it cuts on through the material behind | keep one: the depth for a blind cut, or `through` (or `through wall`) with no depth |
| W0551 | `x.facing(dir)` matched several faces, so a copy went on each | name the one face you mean, `on x.<face>` |
| W0552 | parts touch the table only along a line (wheels, rollers) while another rests flat beside them: it drags, they carry nothing | raise the flat part clear by more than the axle play; print it on a side if it then floats on the bed |
| W0559 | a param nothing uses: its slider does nothing | write it where its size is meant, or take the line out |
| W0599 | the `//` requirements or the `design` title ask for a look ("cute", "sleek", "looks like …", a gift) and no `check looks(…)` states it | write the look as the plain shapes each view should show, `check looks("front: …; side: …")`; render with the studio style, then add `seen:` |
| W0554 | the cable from a `port`'s plug has no way out of the design, or only through a passage closed all round that a plug cannot pass (a cable has a plug at its other end too) | make that stretch a groove open on one side (from below or behind) so the cable is pressed in, or wide enough for a plug (about 13 x 9 mm) |
| W0558 | the cable's way out is wide enough for a plug's cross-section, but a rigid plug (25 mm long) cannot turn one of its corners (the place and the distance along it are given) | widen the passage at that corner (a square turn needs each leg about 18 mm across), round the corner, or open it on one side so the cable is pressed in |
| W0555 | a `reference` reads as part of the design: it turns on an axle in it, is named for a wheel, a shock or a bearing and touches it, or is from the catalogue | write `bought` instead: it is then on the list to buy, weighed and in the assembly. Is it only what the design goes on or is for: `accept W0555 rail "the rail it clamps to"` |
| W0556 | a made part is modelled hovering above what it would rest on (it falls 0.8–15 mm straight down when let go, touching nothing): a lid modelled above its rim | move it down by the amount given so it rests where it sits, or add what holds it up |
| W0557 | `check gap(a, b) >= 0` fails only where the two overlap, which every build tells anyway | `check seated(a, b)` where they are meant to touch, `check clearance(a, b) >= 0.2` for the play beside it, `gap(a, b) >= 0.2` if they are nowhere to touch |
| W0586 | a snap hook would crack going on: its root strains past what the material takes once (the snap hooks note gives the numbers) | the fix gives a longer arm (`l:`), a thinner one (`t:`), less `overlap:`, or a print side that runs the arm along the layers |
| W0529 | screw holes leave the part through a sloped face: no nut, head or wall can sit flat there (fan screw holes coming out through the side of a funnel) | move the holes clear of the slope, or give them a flat seat: a counterbore down to flat material, or a boss |
| W0512 | an `at` coordinate is off the face the feature is placed on, so it was dropped | on a face give only the coordinates across it; to start away from a face, leave out `on` and give x, y and z |
| W0513 | a feature after the first has no `on`, `at` or `along`, so it stands at the origin | place it: `on face at …`, or `at {x, y, z}` (check a placement did not end up inside a `//` comment) |
| W0514 | some copies of a cut (one per point or face) cut nothing: they are in the air | move those points onto the body or drop them |
| W0515 | copies of a feature land exactly on other copies: points you write are used on every face the feature is placed on | leave out `at` to put one in the middle of each face, or write a feature per face |
| W0522 | the part itself stands straight out from a screw hole, so no screwdriver reaches it | move the hole, or cut an access hole in front of it |
| W0523 | a pocket breaks out through a side: its face's outline taken straight down leaves the body where the sides lean in | hollow a tapered or domed body with `shell <open face> <wall>`; or a larger inset or shallower depth |
| W0524 | `fillet outside` or `chamfer outside` left some edges sharp; each group says where and why | `no room`: a smaller size, or a thicker wall; `not built yet` along a loft or sweep: `ploceus-edges`, Not built yet, gives the way round each; `not built yet: the outline turns a sharp corner between curved side faces`: give the outline's corners a radius (beside a `spline(…)` run: list the point inside the run); `not tried in the time budget`: round those edges in a line of their own after it; `where the rounds of two groups … meet`: short edges the line, short of time, rounded around: more time (`PLOCEUS_ROUND_BUDGET_S`) or leave them |
| W0520 | two parts fill the same space (where and how much is given) | parts are placed where they are assembled: move one, add clearance, `spin` a gear half a tooth, give one of two modelled threads `mates: other.thread`, or write the part that is meant to be squeezed as `part tube reference soft {` |
| W0521 | screws joining parts cross an air gap before they reach material to thread into, or miss the tap holes meant for them (it says how far off) | a post or boss under each hole, reaching the other part, with a tap hole |
| W0540 | a reference part modelled touching nothing, let go inside a made part (a die in a tower), stops still inside it: on a flat stretch, or wedged in a gap | slope every floor it meets down to the way out, all the way; make gaps wider than its diagonal; then `check lands(die, in: tray)`. Meant to stay inside (a coin bank)? Model it resting where it ends up |
| W0541 | a made part held up by another (on pegs, pins, a rim), let go with the bought and reference parts resting on it, comes loose: it turns about an edge or slides off | a lip or hook behind the board (straight pegs lever out), pin holes as deep as the pins, a lip past the edge it clips on; or keep the load over its support. Screwed on? Model the screw holes so the build knows. Press and crush fits give no grip force in the model (friction counts only where weight presses faces together), so on a vertical rod or bundle only shape holds it: a lip, hook or shoulder |
| W0530 | a wall thinner than two lines of the printer's nozzle (0.8 mm for the assumed 0.4 mm) between two opposite faces, with where and which faces | thicken it to three lines (1.2 mm) or more; often a hole or pocket placed too close to an outside face or too deep for the floor under it |
| W0531 | threads on two parts share an axis but will not screw together: different pitches, or one modelled and one cosmetic | same pitch on both; `real: true` on both when both are printed |
| W0533 | a fillet meets an earlier one of another size in a visible step (the earlier one's flat end cap stays as a notch) | replace both with one fillet round the whole outline whose size follows position: `fillet body.top.edges 1..4 along x`; or give the later fillet the size it meets. Do not leave it: the step shows. Where it says `small flat notch`, one fillet took an inside edge and an outside one that meet: fillet the inside edge it names alone. Where it says `stops and starts again`, the edges taken leave out the corners between them (the feet of rounds made earlier belong to that round): `edges(base.top, [wall, wall_rounds])` |
| W0532 | mating threads with the wrong clearance: internal smaller than external, too tight to print (under 0.3 mm on the diameter), or so loose the flanks barely overlap | for printed threads make the internal one 0.4 to 0.8 mm larger in diameter |
| E0570–E0576 | a `sweep`, `loft`, `spline`, `path`, `helix` or `thread` given the wrong things (a 3D point where a 2D one goes, a path that is not one, too few outlines or points, a sharp path corner, an unknown thread size) | follow the fix line; see `ploceus-freeform` |
| E0577 | `draft` not an angle, or outside 0–30 degrees | `draft 3` |
| W0602 | lettering shallower than one printed layer | make `h:` at least the layer height |
| E0907 | warning: `draft` on a shape that cannot take one yet (a revolve, sphere, hole, component, sweep) | leave out the draft, or build the shape as a loft |
| E0657, W0653 | a rib's draft so steep its sides meet before the tip (E0657), or leave the tip under the minimum wall (W0653) | the `draft` angle in the fix line, `draft auto`, or a thicker `t:` |
| E0646 | a `datum`, `tolerance` or `finish` line that cannot be read or meant (a hole given a shaft's fit, a datum not there) | the line the fix gives; see `ploceus-drawings` |
| W0774 | a bent sheet part laps over itself laid flat, so it cannot be cut from one sheet | cut back or shorten one of the two faces it names, or make it two parts |
| W0773, W0646 | a tolerance or finish finer than the way the part is made holds; W0646 for a printed part | loosen it to what the fix gives; a printed hole takes `fit: slide` instead |
| E09xx | warning: written correctly but not built yet | tell the user; the part is built without it |

# Not built yet

Fillets and chamfers along some loft and sweep outlines (E0904; `ploceus-edges` gives the way round each), a cone, countersink, counterbore, revolve or pocket with `tilt` on a face (E0906: place it `at {…} along [0.5, 0, -1]`), a smooth (spline) side that touches a revolve's axis, a curved edge that runs into the crease between two earlier fillets (E0904: blend in the other order), a G2 fillet where its edges meet in a sharp corner (E0904: round the corners first, or G1), and a fillet along a crease that turns back on itself, as where a ball meets a cylinder's side (E0904). Build what you can and tell the user what is missing.
