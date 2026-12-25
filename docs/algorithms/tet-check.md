# Checking a tetrahedral mesh

`meshcheck` reads a file in our native format and either accepts it or names what is wrong and where. It shares the
exact sign tests with the engine, and nothing else. This page is about elements with straight edges. A second-order mesh passes
all of this for its corners first, and then the steps in [curved-tets.md](curved-tets.md).

## What is established

Take a file that passes. Then, exactly and without tolerances, in the coordinates that the file states:

1. Every element is a tetrahedron with positive volume.
2. The elements' interiors are disjoint, and they fit together face to face.
3. The boundary is a closed surface that doesn't cross or touch itself, except where its triangles share nodes.
4. Each body has material on the side that the facets say, and each face between two bodies is listed as a facet.

Volumes and areas are then compared with what the file says the geometry has, within the allowance that it states.

## Method

Each step relies on the ones before it, so a file is refused at the first step that finds something, with all that this
step found.

1. **Reading.** Every index is in range, every count is met, and nothing follows the end.
2. **Elements.** `orient > 0` for each, and no two nodes have the same place.
3. **Faces.** Sort the faces of all tetrahedra by their nodes. A face has one element or two, and two are on opposite
   sides of it. Each facet of the file is one of these faces and names the bodies on its two sides. A face with one
   element, or with elements of two bodies, has exactly one facet.
4. **Boundary.** Among the facets with one element, each edge is passed as often in one direction as in the other. No two
   of these triangles meet, except in the nodes that they share. A tree of boxes finds the pairs that could, and exact
   tests decide.
   Then the CAD edges and vertices, on which groups rely. A side where facets of different faces meet, or more than two facets, is one segment, and
   each segment is a side of facets. The segments of an edge form one path or one ring. A path ends at two points, and neither has a point
   in between, except for the one at which a ring may start. No two points share a node or a vertex.
5. **Cover.** In front of one facet of each piece of the boundary, no tetrahedron covers the space.
6. **Agreement.** The proved rules below say yes too. If they don't, the reason is `internal-disagreement`, which means a
   bug in the checker.

## Why this is enough

For a point that lies on no face, let W be the number of tetrahedra that cover it. Along a path that avoids all edges, W
changes only where the path goes through a face. Two elements on opposite sides of a face replace each other there, so
(3) leaves W as it is, and W changes only through the boundary: by one more from the front to the back of a facet.

Take a region that the boundary encloses. W is the same in all of it. Boundary triangles meet only along shared edges (4),
so the region's own border consists of whole facets, and all facets of one piece have the region on the same side. If one
piece has its front there, step 5 showed that W is 0. Otherwise all have their back there. Then W is one more than on the
other side of such a facet, which is in front of its piece, where W is 0. So W is 0 or 1 everywhere, and no two elements
overlap.

A piece is a set of facets connected through edges that have exactly two boundary facets. Where four or more meet, as where
two cubes share an edge, the pieces are kept apart. That costs another point to test and is always right.

Without step 5, a ball inside a solid block would pass if it is meshed twice, once by the block and once by itself: each
surface is closed and they don't touch.

## The point in front of a facet

For a facet (a, b, c) with normal n, take p = a + e(b - a) + e²(c - a) + e³n, for e as small as we like. A tetrahedron
covers p if p is on the inner side of its four faces F. `orient(F, p)` is linear in p, so its sign is the first of these
that isn't zero: `orient(F, a)`, `orient(F, b)`, `orient(F, c)`, and if F lies in the facet's plane, 1 or -1 as the
normals of F and of the facet agree or not. No number e is ever chosen, and p never lies on a face.

## Whether two triangles meet

| Shared nodes | They meet elsewhere if |
|---|---|
| 3 | always |
| 2 | they lie in one plane, with their third nodes on the same side of the shared edge |
| 1 | the edge opposite the shared node, of either triangle, touches the other triangle |
| 0 | one of the six edges touches the other triangle |

With one shared node v: if they meet in another point q, follow the ray from v through q until it leaves the first of the
two triangles. It leaves through the edge opposite v, inside the other triangle.

A closed segment touches a triangle if its ends aren't strictly on one side of the plane, and the line through them passes
the triangle's three edges in the same sense. If all lies in one plane, the same is decided in two dimensions, after
dropping an axis along which the normal isn't zero.

## What is proved

`crates/tet_rules` has steps 2 and 3 once more, as plain checks with proved contracts. `specs/Mesh.antt` there states the
claims over plain lists, and is all that one has to read. No axiom is used.

- `all_positive` says yes if and only if each element's four nodes exist and `orient` of them, the polynomial that
  `crates/exact` is proved to compute, is above 0.
- `fit_together` says yes only if all of this holds, where triangles are the same if they are equal up to rotation:
  - no two different faces of elements are the same triangle, so no two elements are on one side of a face;
  - each face of an element has its reverse among them, or is an outer facet;
  - each outer facet is a face of an element, and its reverse is not;
  - no outer facet is listed twice.

The method treats the outside as one more cell: take the faces of all elements and the reversed outer facets, turn each
so that its least node is first, and then all of them are different, and each one's reverse is there. Sorting isn't
proved. The unproved `find_hints` sorts, and passes the order, its inverse and each triangle's partner as hints. The
proved code passes over them once and checks that the order ascends strictly, that each triangle has a place in it, and
that partners are reverses. A wrong hint can only turn a yes into a no.

Not proved, and tested instead:

- that the file is read as it is written, and that the outer facets are passed on with the right side in front;
- the bodies on the two sides of a facet, and that interfaces have facets;
- that the boundary doesn't cross itself, including the tree of boxes (4), and the cover test (5);
- the argument in "Why this is enough", which is on paper;
- volumes, areas and quality.

The proofs are about the source. `tools/rt build` compiles the same source without them.

## What it doesn't cover

- That the geometry was read or idealised correctly. The file's own volumes, areas and allowances are the reference. The
  report prints how far the mesh is from them and what was allowed, so a generous allowance is visible.
- How far the boundary nodes and facets are from the true surfaces. The engine measures that, and the file doesn't hold
  the surfaces.
- Whether a segment, a facet or a point has the number of the right CAD entity. Exchanged numbers would show as a wrong area for faces, and not
  at all for edges and vertices.
- Whether the elements are good for a solver. The report has quality figures. They decide nothing but one case: an element whose least height is below a
  millionth of its longest side is refused as `flat-element`. By the exact signs it has a volume, and no solver can use it. Triangles and quadrilaterals have the same rule.
- Touching bodies that don't share nodes. They are refused unless a tie joins them, see [joined-check.md](joined-check.md).

## Cost

Sorting faces takes linear time by the smallest node and then in small groups. The tree takes n log n for n boundary
triangles. Step 6 took 0.23 s of 0.87 s for 1.3 million elements. Step 5 passes over all tetrahedra once for each piece, which is fine for a few pieces and slow for thousands.

## Sources

The steps are ours, from the standard facts that the boundary of a boundary is zero and that the covering number of a cycle
is constant away from it. The exact signs are in `crates/exact`.
