# bb12-balcony-planter

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message should say**
- **`if` inside a part:** `expected = after the feature name, found 1`, with the fix "every feature line is `if = <shape or operation> …`". It took `if` for a feature name. It should say: "`if` cannot stand round lines in a part; write `for k in [1] if cond { … }`".
- **Loop with two name pairs:** `for i, s in [-1, 1], j, q in [-1, 1] { part post[i][j]` gave "is for a part made in a `for`", though it was in one. The likely cause was the loop header, because `for i in 1..2, j in 1..2` with `let`s worked. I wrongly suspected a name clash and lost builds. It should point at the header.
- **Bracket too weak:** my mistake. I put tapped holes where bending was highest. The message was good: it named the hole and the stress.
- **Railing overlap:** my mistake. I placed balusters at the bracket positions. W0520 was clear.
- **W0556:** it said the overflow pipe sat "1 mm above where it comes to rest", but my hole left only 0.1 mm a side. I couldn't tell where 1 mm came from.

**2. What would have shown them**
- The failed check line showed the weak bracket, and W0520 showed the overlap. A front section also shows balusters against brackets.
- No view would help with the syntax errors.

**3. Confusing or missing**
- "load case `full` is defined twice": the docs I read don't say a case must be one block.
- The sheet docs say threads are "named as left for after cutting", yet W0768 and W0769 warn about them.
- `water_held` gave 10,706 ml and the water note 10,867 ml, with no explanation.
- The digest was about 36,000 characters against its own "budget of 8000".

**4. What I could not do**
- Describe a tub welded from PVC sheets as one watertight part with a cutting pattern per panel. It was treated as machined.
- Check the whole assembly: "more than are solved at once (32)". My nine-part frame test also ran out of time. I did not try the suggested `fine: true`.
- Keep the platform strength check in the design. It passed in a scratch file only, which I should have told the user.
- Choose a colour by condition.

**5. The one change**
Make syntax errors name the unsupported construct and show a working line, starting with `if` in a part and multi-name loops. Those cost me three failed builds in a row after the first one.
