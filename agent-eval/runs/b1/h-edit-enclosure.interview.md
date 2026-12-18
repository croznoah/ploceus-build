# h-edit-enclosure

## Problems

A reviewer found these problems:
- judge: Lid M2 screw holes line up with board posts only 4 mm tall on the floor, leaving a 12 mm gap, so the lid cannot be screwed down; Lid is a flat plate with no lip or rim to hold it in place; on a wall-mounted box it will slide or fall off; No screw posts under the lid at lid height

## Answer

**1. What I assumed**

- **Screws that can't reach (12 mm gap):** The file already had M2 clearance holes in the lid at the same x/y as the post pilots. I took that as "the lid screws into the posts" and never compared heights. The posts are 4 mm tall on a 2 mm floor and the lid is at z = 18, so they stop at z = 6. I didn't consider the alternative of posts or bosses that reach up to the lid. When I resized the board and rounded the edges, I only checked that the posts fit inside the cavity.
- **No lip or rim:** I treated the lid as a flat plate that sits on the rim, because that is how the file was written. For a wall-mounted box I never asked what holds the lid in place or what stops it sliding sideways. I did think about the top rim, but only as a cosmetic edge (I left it sharp "because the lid sits flat on it"), not as a locating feature.
- **No posts at lid height:** This is the same problem as the first one. I was reviewing the changes I made, not whether the original design worked.

**2. Did I see it?**
No. The digest says the lid holes go "through" and the box has "pilots", but it never says whether a screw would actually reach anything. The renders were top and iso views. The top view shows a screw hole sitting over a post, which looks like a good fit. I never took a `--section x=29.5` view, which would have shown the 12 mm gap at once. A check that reports whether each lid hole has material beneath it, or a warning about a hole with nothing under it, would have made it visible.

**3. Confusing or missing**
- Nothing is wrong in the docs, but nothing prompts a check of whether fasteners engage. The workflow says "every screw needs a straight, clear path for the screwdriver", and I stopped at that. It says nothing about the screw reaching something to bite into, or about lids needing a locating lip.
- The digest line "5 holes or loops through" counts holes but doesn't say what is under them.
- `slot(2.5, 20)` gave "slot width 20 is more than its length 2.5". That was clear and I fixed it quickly, but the docs for placement don't spell out the (length, width) order next to the example.
- `ears ... on body.side(-x, +x) x2` combined with a two-point `at` list produced "x4" holes, with two of them landing on empty space. The digest didn't make that obvious.

**4. One change**
Add a build-time check, or a digest line, that every `cut hole` meant as a fastener reports what it engages. For example, "lid.screws: nothing within 6 mm below" would be a warning like W0520. Failing that, add a line to the workflow: "for each screw, name the part and feature it threads into, and check with a `--section` view through it."
