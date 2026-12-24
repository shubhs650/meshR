# Diagnosis and preparation

Code: `crates/prep`. The methods are our own. That fillets can go before anything else looks at a model, as blending in
reverse, is also the subject of H. Zhu and C. Menq, "B-Rep model simplification by automatic fillet/round suppressing for efficient
automatic feature recognition", Computer-Aided Design 34(2), 109-123, 2002.

## Steps

`Work` holds a model, its groups and the steps so far. A step copies the model into a draft, edits it, and finishes it. If anything is wrong,
nothing has changed. A step on many things leaves out those with which it can't be done and names each with its reason:

1. All are done one after the other. One that fails is tried again after the others, which may have been in its way.
2. If the whole doesn't fit together, the same is done with a look after each one.
3. If each one fits but all of them don't, halves of the list tell which one is in the way.

Every step records the volume and area before and after, how far something moved and where, and what was joined, removed and added.
`undo` takes the last one back, with the groups as they were.

**Groups** hold faces, edges, vertices and bodies under a name. A step carries them on to what now stands for their members. It is refused if
a member would be gone (`group-lost`), or joined with something outside of the group (`group-mixed`), since a load would then act on more
than it should. A vertex has no extent, so it may take in others.

## Diagnosis

`diagnose` changes nothing. Each finding has a reason, a place and a size.

| Reason | What it means |
|---|---|
| `odd-size` | the model is smaller than 1 mm or larger than 1 km, so its unit may be wrong |
| `open-shell` | an edge of a solid isn't between two faces that agree on what is outside |
| `inside-out` | a solid has less than no volume |
| `gap` | an edge is off its surface, or a vertex off its curve, by more than a limit |
| `short-edge`, `small-face`, `sliver-face` | smaller than elements can follow. A face's width is twice its area over the length around it |
| `duplicate-vertex`, `-edge`, `-face` | two that lie on each other |
| `creased-surface` | the surface folds back at once, along a line or from a single point. Cells of a grid whose normals differ by more than 90 degrees are cut in four 18 times. On a surface that bends the turn goes away. It stays along a crease, and around a point like that of [Whitney's umbrella](https://en.wikipedia.org/wiki/Whitney_umbrella), from which a surface goes through itself. If some direction still shows the front of the whole cell, it is only a sharp ridge. That is no fault by itself, but `job` names it if such a face can't be meshed. A fold that is smaller than the grid's cells isn't found |
| `faces-cross` | two faces of a body go through each other away from their edges. Places on a grid that are on both sides of the other face lead there by halving. A crossing that passes between the places isn't found |

Thin walls are found with the sizes (`sizes.md`).

## Repair

**Sewing** joins the faces of a body where their free edges lie on each other up to a tolerance. Vertices within the tolerance become one,
edges are cut where a vertex of another one lies on them, and then each edge takes the nearest one with the same ends as its twin: 25 places
on each are within the tolerance of the other. Then all faces are made to agree on what is outside, edge by edge. If the volume comes
out negative, all of them are turned. A sheet that is closed then becomes a solid. A solid that still is open is refused (`not-sewn`).

No surface and no curve moves. Of two edges that become one, one curve stays, and the faces beside it may now be up to the tolerance away
from it. The mesher knows that as looseness.

**Short edges** go by making one vertex of their ends. **Slivers** go by sewing the edges around them. This is refused if

- the neighbours don't come together,
- they are the two sides of a thin wall, whose normals look apart: then the sliver is the wall's end and no mistake, or
- the volume changes by more than four times the sliver's area times its width. Only its neighbours' edges move, so more than that means
  that a loop now goes around something else.

**Merging** what is on one surface, or goes on smoothly, uses `virtual-topology.md`.

## Removing features

**Holes, pockets, bosses, engraved and raised marks.** An inner loop of a face leads to other faces. Going from face to face over their
edges, one either comes only to inner loops of other faces, and then has all faces of the feature, or back to the face itself by its outer
loop, and then it is none. The feature's faces are taken out and so are the inner loops. The surfaces around it stay, so that the result
is exact. Whether it is a hole or a boss, the first wall tells: it goes into the body or out of it.

A loop is an inner one if what it goes around is on its right. A loop around the pole of a sphere or a head counts too, as long as the
normals on it are within 60 degrees of the pole's.

*How wide* a loop is mustn't depend on how the model lies. It is seen along the way around which it runs, which is its area as a vector. There the box
with the least diagonal is laid around it, at any angle, and the width is that diagonal over the square root of 2: the diameter of a circle, the side of a square.
A hole across a shaft is as wide as its drill, however deep the shaft dips under its rim. The angle is tried in 32 places over a quarter of a turn and
then narrowed down. A loop within a millionth of the limit is within it, since a hole exactly as wide as that has to go in every position.

*A hole may lead through another one.* The narrow part of a counterbore ends at an inner loop of the step, so it is a hole of its own, and from the other side
the whole is one too. Both are found and both are taken in the same step. If the wide part has to stay, because a group needs it, the
narrow one still goes.

*A small hole may lead into a vessel.* Its walls then are those of the whole inside, and filling it would make a block of steel. So the
size of a hole isn't only that of its mouth. Four times its volume over the area of its walls is the diameter of a long round hole and less
for a flat one, and that has to be within the limit as well. The volume comes from the faces' shares and flat lids over the loops. If the
inside is a single ball that is much larger than the mouth, the hole ends where the ball starts, and a closed cavity stays.

**Fillets and chamfers.** Such a face is a strip between two others, the rails. It goes, and the two faces go on until they meet:

1. A strip has one loop of four runs, or two loops that lead to one face each. Its rails are the two opposite runs at which it goes on
   smoothly, or for chamfers those at which it turns by 10 to 80 degrees. If both pairs are alike, the longer runs are the rails, and a
   slanted square is no strip. A fillet whose ends go on smoothly into others is one of these, and the others go away with it, so they
   can't be its rails.
2. Faces between strips, such as the ball at a corner of three fillets, go along with them.
3. All vertices at one end of a strip become one. It lies where the faces that stay there meet: three of them in a point, found by Newton's
   method, or two and an edge that goes on.
4. The new edge is the crossing of both surfaces, with one rail as its guide, or a line between two planes. The edges that end at the strip go
   on to the new vertices along their own curve, or along the crossing of their faces.

It is refused (`not-removable`) if the surfaces don't meet all along the strip, or not in one point at its end.

## Tests

`tests/prep_test.rs`, `tests/repair_test.rs` and `tests/topology_test.rs` have models with one flaw or feature each, with volumes from
formulas. `tests/outside/try_files.py` does every step with all real files. Nobody has written down what should come of those, so it only
looks for what is wrong for certain. One rule is noticed there alone: that a crossing of two faces counts only where they really touch, since
beyond the tip of a cone and beside the end of a surface a point can seem to change sides.

## What can go wrong

- A step makes the model simpler, and whether that is good engineering isn't for the program to say. The report has the volume, and how far
  things moved.
- Letters that reach into the outer edge of a face aren't found as features, and neither are holes that open into another hole's side:
  both lie together behind one loop, and go together.
- Faces that lie on each other are found and not repaired.
