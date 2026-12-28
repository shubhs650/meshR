# Checking mixed and joined meshes

Code: `crates/meshcheck/src/{ties,joined,around,bricks,whole}.rs`. Tests: `tests/joined_test.rs`, samples in `crates/samples/src/{mixed,joined}.rs`.

A model may have solids of several shapes, shells and beams at once. They hang together in four ways: by shared nodes, by a **tie** that glues
faces onto others, by a **link** from one node to some, or by a **spring**. The native file states each ([FORMAT.md](../FORMAT.md)). Everything that isn't stated is an accident, and is refused.

## Solids of several shapes

Tetrahedra, pyramids, wedges and hexahedra are judged together as in [hex-check.md](hex-check.md): each inner face is in two elements with the same
corners, and all others are facets. A quadrilateral against two triangles therefore never passes. Tetrahedra alone go through
[tet-check.md](tet-check.md) unless there are ties.

**A pyramid** is a bilinear base that is drawn together towards the top. Its determinant is

  det(u, v, w) = (1 - w)² · (∂b/∂u × ∂b/∂v) · (top - b(u, v)),

where b is the base. The first factor is positive but at the top itself. The rest is of degree 2 in u and in v: a product of degree (0,1), (1,0) and (1,1).
Its nine Bernstein coefficients are bounds, and the base is halved up to three times if they don't decide. So the sign holds for all of the pyramid, and not at
corners only. In first order the corners do decide: with the top at the origin and P for a place in the base, the determinant is the triple product of P and
its two derivatives. In one direction P goes from A to B, so P and its derivative there span the same parallelogram as A and B, and what is left is linear in that direction. The same holds for the other one.
`brick_rules::is_whole_pyramid` proves the sign as it does for hexahedra. Second-order pyramids are `not-supported`: there is no common one.

## Ties

`Tie { first, second, tolerance }`: the nodes on the first faces follow the second ones.

1. Every node of the first side, with the middle ones, is within the tolerance of the second side's curved facets (`tie-gap`). The distance is found by steps
   towards the nearest place from ten starts, so it may come out too large, and never too small.
2. The tolerance is at most a quarter of the longest side of the second facets (`tie-too-loose`). It is there for chords of round faces, and not for gaps.
3. No node is on both sides, and none follows twice, in two ties or in a tie and a link (`bad-tie`, `held-twice`).
4. **Facets on opposite sides of a tie may meet**, since two meshes of one round face do. Facets beside a tie, with a corner on it, have to be apart
   from a quarter of their size on: they are cut back from the tie and compared again. All other pairs have to be apart as ever.
5. **Nothing of one part is inside the other.** Rule 4 leaves the tied faces out, so a node of the second side that is further than the tolerance from the first one
   has to be outside of all other parts. That is counted by how often the boundary turns around it (`overlapping-elements`). A part may be tied all around, as a plug
   in a hole. Then a place between the nodes of a facet does, and if all facets are tied, one in the material behind them that is further from them than twice the loosest tie.
   If there is none either, as in a plate thinner than that, nothing is known and the mesh is refused (`cover-not-shown`).

The second side may be larger than the first, as a shell is than the pad on it. How far the first side covers the second isn't judged, but the largest distance is reported.

## Links, springs and masses

A link has one node that holds others. The holding node belongs to a shell, a beam or nothing.

- What is held is in an element, once, and by one thing. What holds isn't held (`bad-link`, `held-twice`).
- The held nodes can't turn against the one that holds them: they aren't on one line, unless a shell's node holds them, since the shell's edge doesn't turn alone
  (`loose-link`).
- A side of a shell doesn't turn around itself: what its nodes and those of the next sides hold isn't all on one line along it, up to a quarter of the shell's thickness
  (`loose-link`). A wall that holds a single row of a solid's nodes would stand on a hinge.
- A wall doesn't slide along itself (`loose-link`). A shell doesn't resist turning around its normal, so a node of it can go around a row of a solid's nodes through the wall that is beside it. On each side
  of a shell with links, one of its nodes or of those of the next sides has to be steady: seen along the normal, what it holds is no further from it on the average than twice as far as it is spread, or not
  beside it at all. A node where shells meet at more than 37 degrees is steady, since one resists what the other doesn't. The normals come from the elements of the file.
- **Shells and beams share no nodes with solids** (`hinge`). A solid's nodes don't turn, so the beam would swing there, and solvers don't say so.
- Shells and beams touch no solid, but for elements at a joint, and those only in the first quarter of their length (`solid-pierced`). A node is at a joint if it holds something, or if
  a node on the same free side of a shell element does: where a shell's elements are smaller than the solid's, some have nothing left to hold. Everything thin is outside of the solids
  (`inside-solid`).
- A node in no element is allowed only if it holds others or is at the end of a spring. One with nothing but a mass would fly away.

## Parts

The file says how many parts the geometry has once bodies that share something, ties, links and springs are counted as joined. The mesh has to have as many (`wrong-parts`). This
is what notices a forgotten joint: a beam that ends a millimetre in front of a wall is a valid mesh of two parts.

## What this doesn't say

- That a tie or link is where the engineer wants it, or that a stiff link is a good model of a weld.
- That stresses beside a tie are right. They aren't, see [writers.md](writers.md).
- Whether a part can move as a whole. Supports aren't in the mesh.
- Rules 4 and 5 are argued here and tested, and not proved in Rattle.
