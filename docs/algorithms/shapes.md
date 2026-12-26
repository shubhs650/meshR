# Curves and surfaces

Code: `crates/geom_shape`. Each kind gives points with first and second derivatives, and the nearest point to another one.

| Kind | Parameters |
|---|---|
| Line, ellipse, parabola, hyperbola; plane, cylinder, cone, sphere, torus | as ISO 10303-42 has them, with angles in radians |
| B-spline curves and surfaces, with weights or not | those of their knots |
| Swept surfaces | u along the curve, v along the direction |
| Turned surfaces | u is the angle, v runs along the curve |
| Developed cone | the plane that a cut cone unrolls to |
| Chains of curves | piece k runs from k to k + 1 |

## B-splines

The recurrence of Cox and de Boor gives the basis functions of the degrees p - 2, p - 1 and p at a parameter. The derivatives are
differences of those of a lower degree. With weights, the same sums run over (wx, wy, wz, w), and the quotient rule follows. Outside of
the knots, a surface goes on along its tangents, since a mesh generator puts helper points there. If it closes, it starts again.

## Nearest points

Planes, cylinders, cones, spheres, tori, lines and circles have formulas. For the others:

**Curves.** Samples are laid so that the curve turns by at most 15 degrees between two. Each sample that is no farther than its
neighbours is a start, and so is each corner, where the distance may fall on both sides. Between a start and each neighbour, Newton's
method looks for the zero of the distance's slope, and halves the stretch where a step leads out of it. On the side where the distance
rises, at the start and halfway to the neighbour, there is nothing to look for, unless the curve bends sharply between the two: at a cusp the
distance can rise at both and fall between them.

**Turned and swept surfaces.** The distance from a turned surface is that from its profile in the plane of radius and height, and the
distance from a swept one is that from its curve seen along the direction. So the same search along a curve does.

**B-spline surfaces.** A grid of samples is laid by the same rule. For each sample, the distance to its part of the tangent plane is
found. The best sample of the block of 4 by 4 that is nearest is followed first, and what it leads to leaves out all samples whose part of the
surface is farther away. Of the rest, one whose neighbours are all farther, by the distance to the tangent plane or by its own, is a start.
The best twelve are followed with Newton's method within the ranges. Where the distance has no bowl, a step leaves out the part of the bend,
which always goes down, and each step is halved until the distance falls. A step that would gain less than the distance is rounded by isn't
halved, and after one of less than 1e-9 of the range there is no other, since each leaves about the square of what it corrected.

**Where two surfaces meet.** The curve has a guide that runs beside it, and each of its points takes Newton's method on both surfaces. If one of them is a
B-spline surface, the nearest places to 33 points of the guide are kept, and a search starts from the one beside it. If what it finds is farther than the way
from there allows, all of the surface is searched.

**What can go wrong.** A nearest point can be missed where a surface comes back close to itself or has a crease. On 600 random
surfaces that fold wildly, 84 of 1,200,000 points of the surface weren't found from themselves, and 421 of 120,000 others had a nearer
point. What comes out is still a point of the surface, and only its distance is too large. So nothing wrong is accepted: a node that seems too far from its face is
refused.

## A cone that is cut through its tip

All values of the angle meet at the tip, so a boundary that passes through it has no good place in the parameters. Unrolled to a plane, the
cone's tip is a point like others. The cut of the plane is where the face isn't.

## Poles of a sphere

The same would happen if a boundary passed through a pole. A sphere has no axis of its own, so `geom_source` turns it until both poles are
far from the face's boundary.

## Sources

- C. de Boor, "On calculating with B-splines", Journal of Approximation Theory 6(1), 50-62, 1972.
  [scilit](https://scilit.com/publications/da67e5e897bed7d8b18946c658c52a87). M. G. Cox found the recurrence at the same time ("The
  numerical evaluation of B-splines").
- Y. L. Ma and W. T. Hewitt, "Point inversion and projection for NURBS curve and surface: Control polygon approach", Computer Aided
  Geometric Design 20(2), 79-99, 2003. [dblp](https://dblp.dagstuhl.de/rec/journals/cagd/MaH03.html). From it comes the plan of a start
  followed by Newton's method, but not the way to find the start.
- ISO 10303-42:2021, for the parameters. [The schema's text](https://steptools.com/stds/smrl/data/resource_docs/geometric_and_topological_representation/sys/4_schema.htm)
