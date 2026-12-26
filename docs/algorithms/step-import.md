# From STEP entities to a model

Code: `crates/geom_source` takes the entities of `step_file` and fills a draft. `crates/geom_model` measures and checks that, and makes the
model that answers as `geom_api` asks. Repairs use the same way (`virtual-topology.md`).

1. **Units.** Each representation has a context with units of length and angle. Lengths come out in the unit of the first solid's
   context. Other contexts are converted to it, and the report names it.
2. **Bodies.** The walk starts at representations that nothing else places. It follows assembly links and mapped items, and
   multiplies their placements. A part that is used twice becomes two bodies, and one that several representations hold at the same place
   becomes one. If there are solids, loose surfaces and wires are left out,
   and the report says so.
3. **Edges.** An edge's parameters come from the nearest points of its vertices. They always grow along our edge. A file's edge against its
   curve is turned around, and with it all its uses. A circle is cut to one turn at most. A B-spline of degree 1 between two points is
   a line. An edge with one vertex whose curve doesn't quite close is a closed one with a gap, if both ends are near enough to the vertex.
4. **Splines with too many equal knots.** A curve of degree p uses p + 1 equal knots at most. With more, some functions are zero everywhere, and
   their control points count for nothing: they are left out. Where p + 1 equal knots are inside, the curve may jump. If it doesn't by more than
   the file's uncertainty or a millionth of its size, one of the two points there goes, and otherwise it is `step-content`. If all knots are equal and there are
   p + 1 points, it is one piece from 0 to 1. Knots that go down by rounding count as equal. Files have all of these where a piece was too short for the digits that were written.
5. **Offset surfaces** are another surface moved along its normal. A plane, a cylinder, a sphere, a torus and a cone give one of their own kind. If that would
   turn it inside out, it is `not-supported`. All others are followed point by point, with the curvature that comes from the base.
6. **Faces.** Loops are turned until they keep the face on their left, as seen with the surface's own normal, whatever flags say it.
7. **Seams.** An edge that one face uses twice, in opposite directions, on a surface that closes smoothly there is only a cut of the
   file. It is taken out: what came before one use now leads to what came after the other. That turns the one loop of a cylinder's
   side into two circles. A vertex that is left alone becomes an inner point of the face if the surface has a tip there, and disappears
   if not. So does a vertex at which only one closed edge starts and ends.
8. **Parameters without bad places.** A sphere is turned until its poles are far from all loops. A cone with a loop through its tip is
   unrolled, and a vertex within a ten-thousandth of the shortest edge from that tip moves onto it, since a cone bends without end
   there. A B-spline surface that closes only along v gets u and v in each other's place. An ellipse that turns around an axis through
   its centre makes the whole surface with either half, but with opposite normals, and the standard doesn't say which one counts. We take
   the half that has most of the loops' points on it, since files put their edges on the curve as it is drawn. A small face may touch
   that curve nowhere. Then the half counts in which the file draws the edges on the surface: a `PCURVE` that is a line along u or v, or
   the ends of a B-spline, is where its edge is on one half and not on the other. Without these it is `not-supported`.
   A torus whose tube is wider than its ring crosses itself, and is two surfaces that meet on the axis. The face's edges tell which one it
   is on, and that part is read as an arc that turns. A face with edges on both is `not-supported`.
9. **Integrals** for areas, volumes and lengths, and the checks below.

## Areas and volumes

By Green's theorem, the integral of f over the inside of loops in the plane of u and v is minus the integral of F du along them, where F
is the integral of f along v from a fixed line up to the loop. With `|Su × Sv|` as f, that is the area, and with `S · (Su × Sv) / 3` it
is the face's share of the volume (Gauss). Both integrals use Gauss's rule with eight points on pieces that end where the surface or the
curve isn't smooth, and pieces are halved until halves and whole agree.

Loops may run around a surface that closes. Then the result holds up to a multiple of the integral over the whole surface, because
the loops look the same from both sides. The face's area lies between 0 and that of the whole surface, and that settles it. On a
torus, loops that run around the tube need u and v in each other's place. On a spline that closes in no way, both directions will do, and the one in which the
lines cross fewer pieces is faster. But if a side at an end of u is a single point, v runs along it at once, and no rule follows that. Then the lines go along v.

- **Inner integrals** get more breaks at the start, until halves agree with the whole at six places across the face.
- **Unrolled cones** need no inner integral. All normals change at once at the tip, which no rule likes. But along each line of the cone
  `S · n` is the same as at the tip, so the triangle between the tip and a piece of a loop has a share that is its area times that.
- **Loops with gaps.** Where the ends of two edges don't quite meet in u and v, a straight step joins them. Otherwise the area would
  depend on where the surface has its origin. Such steps may go back a little, and there the face seems to be on the wrong side. So
  whether a point is within the face is asked on the way to three places that are chosen by length along the loops, which these steps don't
  have.
- **Edges beside their surface.** The volume includes the strip between an edge and its nearest points on the surface. The strips of both
  faces end at the edge, so the faces close there. Without them, a gap of g would change the volume by its area times the distance from
  the centre. The nearest point moves along the surface as the edge does, corrected for the surface's curvature. Where the surface ends, it
  stays at the end: near a side that is drawn together to a point, it would otherwise seem to run far along u. At vertices, holes of about g²
  stay open.

The error says how much the last halving changed, plus the strips between edges and surfaces that don't meet exactly in the file, and
those between edges and their vertices.

## Refusals

| Reason | When |
|---|---|
| `step-content` | an entity is missing, or has other values than its place asks for, or a number above 1e15, whose squares may run over |
| `not-supported` | a kind of curve, surface or solid that nobody has written |
| `no-bodies` | the file has no solid and no sheet |
| `edge-off-curve` | a vertex is far from the curve of its edge |
| `edge-off-surface` | an edge is far from the surface of its face |
| `open-face` | loops run around a surface but bound nothing |
| `loops-reversed` | the loops say that the face is everything but its inside |
| `open-shell` | the faces of a solid don't close |

"Far" is more than a hundred times what the file promises (its uncertainty), and more than a thousandth of the entity's size.
Smaller gaps are kept, measured and reported: nodes on an edge then lie off the surface by that much, and `looseness` of a face says how
much that may be. A job with `sew TOLERANCE` lets vertices be that far from their edges, and edges from their faces, as nobody who allows such gaps between faces
minds them within one. `inspect` says how far off they are.

## What this doesn't see

A file that was written wrong but fits together, such as one with the wrong unit. The report has the size of the model, its volume and its
unit for the user to compare.

## Sources

- ISO 10303-42 for geometry and topology, and ISO 10303-41 and -43 for units and representations.
- L. Piegl and W. Tiller, *The NURBS Book*, 2nd edition, Springer, 1997, for what a knot does that counts more than once. From general knowledge.
- D. Gunderman, K. Weiss and J. A. Evans, "High-accuracy mesh-free quadrature for trimmed parametric surfaces and volumes", 2021.
  [arXiv:2101.06497](https://arxiv.org/pdf/2101.06497). It has the integrals along loops with the inner one found by Gauss's rule. What to do on closed
  surfaces is ours.
