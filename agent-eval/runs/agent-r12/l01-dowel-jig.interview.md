# l01-dowel-jig

## Problems

A reviewer passed the design.

## Answer

**1. Problems**

There was one error, and it was partly my doing. I chamfered the guide holes, then wrote `chamfer body.top.edges 1.2`. That also picked up the hole rims I had just chamfered, giving E0520: "a chamfer of 1.2 mm does not fit on the edge between lead.face and body.top".
- The message found the exact place, but its only fix, "use a smaller chamfer", was the wrong advice for what I wanted. I wanted the outer edge only.
- It should say something like: "`body.top.edges` includes the rims of `guides`, already chamfered by `lead`. For the outline only, write `edges(body.top, body)`, or put this line before `guides`."
- The quick reference does say "`edges(base.top, base)` skips holes", but in a trailing comment that I overlooked. I fixed it by moving the line up.

**2. Would a view or digest line have shown it?**

The error itself was enough. A render only shows the chamfer missing. A list of the edges selected by the failed line would have made the cause plain, as the digest does for `lead`: "4 edges (2 along `body`, 1 along `window1`, 1 along `window2`)".

**3. Confusing or missing**
- "Round last, but a fillet before a cut that would break its edge" is hard to apply. It doesn't mention hole rims.
- N0604 says the load path "crosses the layers, where a printed part is about half as strong", and suggests `print: -x`. It doesn't weigh that against round bores and support-free printing, and I didn't pass this trade-off on to the user.
- The check line "fine FEA: the quick one could not answer" doesn't say why, or whether I should care.
- The first build's digest was long for such a small part. I filtered out the notes on the second build, so I didn't reread them there.

**4. What I couldn't write**

Nothing was blocked. I didn't look for a way to check two things, so these may already exist: how far off-centre the hole can be given the slack, and whether the drill bit is long enough for guide plus hole depth. I worked both out by hand.

**5. Most useful single change**

Have E0520 list the edges the line selected and which feature made each. When some are hole rims, it should offer `edges(face, body)` or reordering before "use a smaller chamfer".
