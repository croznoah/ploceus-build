# h13-number-lock

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the tools should have said**

- **Digits off by one, three edits.** This was mostly my misreading of the iso view: I took the face above the front one for the front. The digest did not say which digit faced -y. The docs I read list `side(i)` "per segment", but I saw nothing about which way side 1 faces after `along +x`. I'd want: "side(5) faces -y, carries `digit3`".
- **Wheels could not be dropped in.** W0577 caught this and was right. But its text is mostly about print-in-place: "They can only be printed together, already assembled". It should name the blocker: "`ring1` going +z hits `body.windows` above the wheel".
- **`tip.top` on a cylinder laid `along +x`.** I chose the wrong end. E0532 said it "matches no sharp edges of the part", with generic causes. Better: "`tip.top` is the +x end, buried in `rod`; the free end is `tip.bottom`".
- **Spring check.** `fixed spring.strip.side(+y)` probably also held the leaves, because their back faces lie in the same plane. I got "12.3%", "31748 N" and "it gives way", then a safety factor of 208 and 0 mm deflection. Nothing warned me. It should say: "`fixed` also covers `leaves.side(+y)`, the face you load is held from behind; use `within`".
- **`cut` cylinder in the lid ran too long** and removed most of a lug. W0530 and W0510 showed it, but W0510's "the cutter misses the body" did not say that `round` had already removed that material.

**2. Would a view or line have shown it?**

- Digits: yes, `--view front`, which I should have used at once.
- Lug: yes, the open-lid render showed it clearly.
- Spring: a line giving the held area by feature would have. The digest did this for `bar.fins`.
- Drop-in: a section at x=0 shows it if you think about the way in. W0577 was the better catch.

**3. Other confusing or missing things**

- "see W0570" on the ring motion lines, when the only contact was the accepted soft spring, reported as N0593.
- `accept W0570 lid` is needed with the bar in and reported as matching nothing (W0591) with it out.
- W0755 came up in several rounds as other fixes landed.
- W0526 suggests a `reference` part for a slot whose occupant is already a printed part in the design.
- The digest was cut at 8000 characters, so I filtered it with grep, which risks hiding things.

**4. What I could not write**

- "The lid opens only when the bar is out, and the bar moves only when all wheels are at the code." I found no way to say this, so I accepted a true collision and checked with temporary copies: one with the bar pulled, nine with a hub turned. Those nine covered one digit either way and halfway round for each wheel, not all 999 wrong codes.
- I tried `build --pose ring1=36` to test a wrong code. My filter showed no output, and I did not look into why, so I can't say whether it is supported.

**5. The one change that would help most**

Interlock checks between joints, for example `check blocked(bar, when: ring1=36)` and `check free(lid, when: bar=7.5)`. Locks, latches and catches all depend on this, and it would replace both the accepted warning and the test copies.
