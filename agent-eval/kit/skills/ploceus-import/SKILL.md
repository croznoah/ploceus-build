---
name: ploceus-import
description: Finishing a design imported from another CAD program (STEP, IGES, BREP, FreeCAD, STL, 3MF, OBJ, DXF - each solid a part, `body = import("crane.step", solid: 2)`): what the files leave out (`ploceus import crane.step` lists it), giving each part a good name and its material, which parts are bought, turning round-in-round fits into joints, changing an imported part, and solids that could not be read. Load when a design has `import(…)` parts, or the request says it was imported.
---

# What there is

Each solid of the files is a `part`, where its file puts it, with the name and colour it has there; the words after `//` are the file's own (its name, and what it says of the material). The files are next to `design.weave`: leave them there. Screws, nuts, washers and bearings the names give away are `bought` already.

```
ploceus import design.weave            // the files the design has, in its order: what they leave out
```

prints the parts with no material, the solids that could not be read and why, and every round part in a round hole about one line, with the axis and the faces: those are the joints there may be. Then look at it: `ploceus render design.weave out.png --view iso,front,right,top`, and `--part name` for one you cannot place. A picture, a data sheet or notes that came with the files say more than a guess: read them first.

In the app, Import asked the user what the files leave out before you began, one question at a time: those answers come first, over anything below and over what the design has (a size they say is in inches is in inches). "You choose" and "I'm not sure" are yours to decide; say what you decided.

# What to fill in, in this order

An import is described, not tested: write no `load`, `fixed` or `check` line and do not run `ploceus test`, unless the user asks for that. A build is enough: it says what is still missing and what the parts run into as they move.

1. **Names.** A part is called what it is or does: `rename harley_part_2` to `clutch_lever`, `solid_3` to `left_bracket`. Go by its shape, where it sits, what it touches and the words after `//`; parts alike get a number or their side (`wheel_left`). A name that already says it stays, and one you cannot place keeps its own rather than a guess.
   `group` lines at the end are the file's own assemblies, those of a large one inside it, for finding the parts by: keep them, `rename` changes the names in them, and give one a title that says what it is (`group asm_2 "Rear axle" { … }`).
2. **Materials.** Every made part needs one (E0622), and the ones that are there may be a look rather than a material (a black plastic arm called "Perlite"): the words after `//` say which. Go by the part's name, shape and wall (thin and ribbed: a moulded or printed plastic; a plate or a turned pin: metal), and by how the user will make it if they say. Write it on the part's line: `part arm material PETG color "#…" {`. Parts alike get the same.
3. **Bought parts** the names did not give away (a motor, a shock, a tyre, a board): `part motor bought "Brushless motor, 2212" material … {`. Say the product only when a name or a document gives it. The imported screws are on the list to buy as they are: a `hardware` line for the same screw buys it twice.
4. **What moves.** One line per real joint in `motion { }`, its axis from the fits: `arm hinge +z at {x: 0, y: 0, z: 10} range [-90, 90]`. A pin, its clips and the screws in it ride along: `pin with arm`. A bolt in a hole is a fit too and turns in nothing: choose by what the thing does. Parts that slide are `slide`, driven ones `gear`, `follows` or `on` (`ploceus docs assembly`). Set each range so that it ends where the parts would meet; the build sweeps it and says what they run into.

```
design crane "Crane"

part post material steel {
  body = import("crane.step", solid: 1)
}
part arm material al6061 {
  body = import("crane.step", solid: 2)
}
motion {
  arm hinge +z at {x: 0, y: 0, z: 13} range [-90, 90]   "the arm swings round the post"
}
```

To cut or add on an imported part, or for a load the user asks for, its flat faces are picked by where they look: `arm.body.facing(+x)`; of several, `arm.body.facing(+z)[2]` in the order the build lists them. A round one, or any other, by its number: `arm.body.face(7)`, as `ploceus import` and the build's messages give it (`arm.body.side` and the like are of drawn shapes).

# What to leave as it is

The shapes are the user's own: do not draw a part again to clear a warning. To change one because the user asks, add to it below its `body` line: `slot = cut box(…) at {…}`, `boss = add cylinder(…) at {…}`. A thin wall (W0530) or two parts that run into each other (W0520) in the file are findings: tell them with the numbers, and mend them only if asked. Mend what your own lines cause.

A solid that could not be read is not in the design. When the design needs it, say which it is and ask for the file exported again (STEP AP214 or AP242, as a solid); draw a stand-in only for something that just takes up room, and say so.

STL, OBJ and PLY do not say their unit: `scale: 25.4` reads one in inches; check the size of one part against what it is. Their round faces are many flat ones. A DXF is an outline, `h: 3` its thickness.

# In the reply

What you filled in and from where (the file, a document, or your assumption), what moves, and what the user should look over: names and materials you assumed first.
