# h08-sensor-case

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **USB port on an imported board:** this cost me the most tries.
  - W0551 said `usb` goes on 4 faces and advised "name that face (`on board.face(2)`)". Doing that gave E0311: "`board` has no `.face(…)`". The fix it suggests is not valid syntax.
  - `facing(+x)[1]` was refused too (E0304), and a free `at … along +x` cut nothing (W0510).
  - I worked around it by adding a 0.1 mm box to the socket and putting the port on that. W0551 should list each face's position and give a selector that works.
- **Port copied onto 4 faces:** I had given `at {y: 3, z: 3.25}`, which lies on only one of them. `plugs_in` then failed with "`body` is in the way 0.5 mm out", probably because of a copy on another face. It should say which copy failed.
- **Snap clip:** E0577 set the limit at 2% strain. When I met that, W0586 said 1.84% "cracks the first time it snaps in". E0577 should use the material and print direction from the start.
- **My own snap limit:** my check `snap_strain <= 0.03` passed on that same clip. That limit was my mistake, but a pass beside a "cracks" warning is misleading.
- **Strength check:** W0740 suggested `assembly_safety`, which timed out. `safety_factor` then failed in meshing. It passed only after I left out the board posts, made the rim a support and asked for `fine: true`. The 9.5 therefore says nothing about the posts.

**2. Would a view or digest line have shown it?**
- **Port:** the `usb` line under `--detail head` gives its x, y and z range, but I filtered that output and didn't look at it for the first build. A count such as "x4" in the short digest would have shown it at once.
- **Clip:** no render would show it. The `snap_strain` line did, with "PETG allows 0.75% over and over across the layers".
- **Strength:** no view would have helped; the skip messages were clear about the cause.

**3. Other confusing or missing things**
- W0513 said the imported lens "is not placed", though the docs say an import lands "where the file puts them". Adding `at {x: 0, y: 0, z: 0}` silenced it.
- The quick reference doesn't mention `import` or `include` for STEP files. I found them by searching the assembly skill.
- "length not checked" for the board screws: the clearance holes are in the imported board, and I found no obvious way to point at them. I worked out the M3×8 length by hand.

**4. What I wanted but couldn't do**
- Pick one face of an imported part by position, for example `board.facing(+x) near {y: 3, z: 3.25}`.
- Mark an existing socket as a port without cutting it or adding geometry.

I also wanted a listing of an imported part's holes and connectors with their positions. I didn't find one, so I wrote a Python script to read the STEP file.

**5. The single most useful change**

Make faces and holes of imported STEP parts selectable by position, and list them with coordinates in the digest. That would have avoided the port trouble and the Python script, and might have let the screw length be checked.
