# Hexahedra in rows, and other elements between them

Most parts have places where no sweep goes, and cuts don't always help. In such a body hexahedra are put wherever they fit, mostly in layers on its faces, and wedges, pyramids and
tetrahedra fill the rest. Meshers call such a mesh hex-dominant. Crate `combine`, between the filling of the skin and the refinement in [tet-mesh.md](tet-mesh.md).

**Input** a skin of quadrilaterals and some triangles, and the wanted sizes. **Output** a mesh of first order in which each face of an element fits its neighbour's. How much of the volume is
hexahedra isn't promised, and the checker reports it. A body that can be swept is swept instead, by the planner.

## Method

1. **Quadrilaterals on the faces**, as in [quad-mesh.md](quad-mesh.md). Each counts as two triangles for now, and tetrahedra fill the skin.
2. **Nodes in rows.** From each node of a face the first node goes inwards along the normal, as far as the size there says. Where the other side of a wall is near, the steps are parts of its thickness, so that
   rows from both sides meet. Each new node asks for six more, along its three directions, which come from the sides of the quadrilaterals at the start and are handed on. A node comes in only if no other
   one is within 0.7 of a step along all three directions, and no wall within half a step. First come, first served. (Carrier Baudouin et al. 2014 put nodes this
   way, with directions from a field.) Each goes into the tetrahedra at once, by the exact tests as always.
   - Through a wall of up to 4 rows with parallel sides the rows go all the way. In other places one row goes inwards from the faces.
   - Then comes **a regular grid** for each body, with the directions of its largest flat faces and spacings that divide the distance between two of them. Its nodes come in wherever the size there is within 1.4 times
     that of the grid. Without a grid, rows from different sides of a ball or a bar meet all over the inside, and each such place needs tetrahedra.
   - Last, rows again from what is there, where the grid doesn't reach.
   - **How many rows** go through a wall that is `x` sizes thick is the smallest `n` with `n(n + 1) >= x²`, and edges get their segments by the same rule. Elements are then too long by the same factor at most as too short,
     and no round number is between two answers. With the nearest whole number, a plate of 2.5 sizes got two rows at its rim and three inside.
3. **Which tetrahedra make a hexahedron?** Two triangles with a common edge that lie nearly in one plane could be a side. Six such sides that close around eight nodes could be a hexahedron, and three with two triangles a wedge.
   It counts if tetrahedra fill exactly the space between its sides: every triangle inside has two of them, and what is left are the two halves of each side. No list of patterns is needed, unlike in Meshkat and Talmor (2000),
   and Pellerin et al. (2018) show how many there would be. The scaled determinant has to be 0.4 at each corner, and the coefficients that bound it inside have to be above 0.
4. **Choice.** Hexahedra first and the best ones first, if they go together with all that were taken: no tetrahedron twice, no two sides that have only half in common, and no diagonal that is the edge of another one.
   A side lies on one face of the geometry as a whole or not at all, since otherwise the edge between two faces would be lost.
5. **Pyramids** where a side has tetrahedra behind it, by opening the ring around its diagonal as in [mixed.md](mixed.md). If a new node doesn't fit, one of the ring's nodes becomes the top. If that doesn't do either, the element gives
   way. Of several neighbours without room only one does, wedges before hexahedra, and then the tetrahedra are improved and all pyramids are placed again, up to 12 times. After that, one after another gives way until all have room, which
   always ends.
6. **The rest** is refined and improved like any mesh of tetrahedra. Nodes of hexahedra and wedges stay, and tops of pyramids move. A top stays too if its pyramids part the tetrahedra around it into groups that share no face,
   since the walk around a node finds only one of these.
7. **Flat tetrahedra in the end.** One with an angle whose sine is below 0.2 (11.5 degrees) makes one element beside it give way: of those that have two of its corners or more, counting the tops of their pyramids, the one with the most. Of
   neighbours only one goes, wedges first. Then step 6 starts again from the mesh of step 5 without these elements, up to 6 times. The try counts whose flat tetrahedra are the least bad together, by the sum of 0.2 / sine - 1. A sharp edge of
   the geometry adds the same to each try, so it doesn't hide what the others gain. A later try that needs too many elements ends the search and doesn't refuse the mesh.
   Each try costs as much as step 6. The second one always comes, and more only as long as all after the first have fewer than a million tetrahedra together.

**A flat tetrahedron on a side.** Nodes in rows lie on common spheres, so four corners of a side are often a tetrahedron without volume. It goes with the element, and then the other diagonal is what the volume has there. One that
would be left between elements, where nothing can move, makes one of them give way.

## What it can't do

- **Second order.** No solver has a pyramid with nodes on its sides, so that is `not-supported`. Bodies get tetrahedra there, or hexahedra by a sweep.
- **Where rows of different directions meet, there are tetrahedra.** In blocks with flat faces that is a seam, and in a ball nearly a half of the volume. About a quarter of the hexahedra that were chosen give way because no pyramid fits.
- **Pyramids are the worst elements.** Their dihedral angles go down to 7 degrees and their scaled determinants to 0.03 where a sweep would have none.
- **Tetrahedra between elements stay narrower than others.** They have three or four corners at hexahedra and mostly one at the top of a pyramid, so little can move. Step 7 takes a nozzle with a pad from 1.6 to 9.0 degrees and a manifold from
  3.4 to 8.5, for one hexahedron of 1,137 and one of 1,794. With tetrahedra alone the smallest angle of the nozzle is 17 degrees. The report names the element with the smallest angle.
- Where the quadrilaterals on a face don't run along its features, the rows behind them don't either.

## Results

What part of the volume each kind has in shapes of the corpus that can't be swept as they are, without cuts, on 2026-12-27:

| Shape | `size` | Hexahedra | Wedges | Pyramids | Tetrahedra | Smallest dihedral angle |
|---|---|---|---|---|---|---|
| Ball | 1/15 | 23% | 11% | 13% | 52% | 12.2 |
| Ball | 1/40 | 70% | 4% | 7% | 19% | 10.1 |
| Bracket with a fillet | 1/15 | 44% | 10% | 11% | 35% | 12.4 |
| Bracket with a fillet | 1/40 | 85% | 4% | 4% | 7% | 13.3 |
| Lug on a pad | 1/40 | 75% | 6% | 5% | 14% | 7.6 |
| Block with three bores | 1/40 | 64% | 5% | 9% | 23% | 9.9 |
| Nozzle with a pad | 1/40 | 57% | 7% | 9% | 27% | 9.0 |
| Tee of two pipes | 1/40 | 49% | 9% | 10% | 32% | 9.6 |
| Manifold | 1/40 | 41% | 11% | 12% | 37% | 8.5 |
| Torus | 1/40 | 24% | 11% | 13% | 52% | 10.3 |

All 279 small cases of the corpus have a valid mesh or the refusal that they should have (`tests/corpus/run.py --mostly`).

In CalculiX a ball of such elements has the exact stress everywhere if it is stretched or pressed (`patch_rows` in `tests/outside/solve_joined.py`).

## Sources

- T. Carrier Baudouin, J.-F. Remacle, E. Marchandise, F. Henrotte, C. Geuzaine, *A frontal approach to hex-dominant mesh generation*, Advanced Modeling and Simulation in Engineering Sciences 1, 2014, article 8,
  [text](https://link.springer.com/article/10.1186/2213-7467-1-8): the front, and the order of steps
- J. Pellerin, A. Johnen, K. Verhetsel, J.-F. Remacle, *Identifying combinations of tetrahedra into hexahedra: a vertex based strategy*, Computer-Aided Design, 2018, [text](https://arxiv.org/pdf/1705.02451): why to look for sides and not for patterns
- S. Meshkat, D. Talmor, *Generating a mixed mesh of hexahedra, pentahedra and tetrahedra from an underlying tetrahedral mesh*, International Journal for Numerical Methods in Engineering, 2000
- S. J. Owen, S. A. Canann, S. Saigal, 1997, for pyramids: see [mixed.md](mixed.md)

All were looked up on 2026-12-27. The test for a whole hexahedron, the rules for elements that give way and all limits are ours.
