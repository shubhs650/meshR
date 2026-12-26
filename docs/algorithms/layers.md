# Cutting solids into layers

Cuts a solid whose faces lie square to one direction or along it, as most plates, covers and machined blocks do, and lets the outline of every pocket, hole
and boss go through all layers above and below it. Used by `cut layers` in a job, and by `cut corners` where cuts at inner corners aren't enough. Crate
`partition`, file `layers.rs`.

**Input** a solid and a direction. **Output** solids that are all straight prisms along the direction, with the same lines on both ends, so that each can be
swept ([sweep.md](sweep.md)) and all share their faces.

## Why cuts alone don't do it

A sweep needs a source and a target that look alike. Take a plate with a pocket in it and cut it at the floor of the pocket. The upper layer has a hole and
is fine. The lower one has the outline of the pocket on its top and nothing on its bottom. Cutting along the walls of the pocket would help, but where such a
wall goes over into a rounded corner, its plane only touches the cylinder of the corner, and there is no safe cut (`cut-unclear`).

So nothing is cut there. The lines are drawn on the other end instead. This is what Blacker's Cooper tool does with the nodes of a mesh [1], and what
White, Saigal and Owen do with volumes that have several sources and targets [2]. Here it is done to the solid itself, before there is a mesh, so that the rest of
meshR sees ordinary solids that share faces.

## Method

1. **Levels.** A flat face is an end if its normal is along the direction. From each end with an inner corner on its outline, the solid is cut along the end's
   plane, by [cut.md](cut.md) and only from those edges. This is repeated in the pieces until no end has an inner corner. A piece in which all other faces
   are along the direction is then a straight prism with one top and one bottom. Each may be in several faces.
2. **Down.** From the highest piece to the lowest, the lines between the faces of its top are moved to its bottom and drawn there. The bottom is shared
   with the next pieces, which therefore have them on their tops. An outline may also have a corner where no line ends, because the layer next to it sticks out
   further there. Such a corner is given to the other end as well, since a face at the side needs as many edges below as above.
3. **Up.** The same from the lowest piece to the highest. Now both ends of all pieces have the same lines: whatever is anywhere in a column is
   everywhere in it.

**Drawing lines on faces** is what solids that touch need as well, so it is the same code ([touching.md](touching.md)): vertices and edges that lie on
each other within the tolerance become one, lines are cut where they cross, and each face is divided along those within it.

**Slopes.** A piece may also have cones or other faces that lead from one end to the other, as in a countersunk hole. Its lines are carried over as
well. If one of them ends at a slope, its copy doesn't end where the slope does, and the piece can't be swept. The sweep notices that.

**Which direction.** `cut corners` tries the normals of all flat faces with an inner corner on their outline, and keeps the one that leaves the least that can't be
swept, by the same measure as for its other cuts. If there are many inner corners, layers come first, since one search through single cuts takes minutes there.

## What can go wrong

- Outlines that nearly lie on each other, like circles of radius 18 and 18.5 around one axis, leave narrow strips. These get fine elements. If two lines
  are closer than ten tolerances and don't lie on each other, that is refused as `touch-unclear`.
- Two outlines that cross at a small angle leave sharp corners. The strain of the sweep counts them, and the checker judges the elements.
- Every line goes through the whole column, so a part with many small holes at many levels gets many small faces.
- A cross hole, or a fillet around a horizontal edge, isn't along the direction. Its piece is left for other cuts, or the solid is refused.

## Sources

1. Blacker, *The Cooper Tool* (1996): barrels between caps, and caps that are divided until each has a partner.
2. White, Saigal, Owen, *CCSweep: automatic decomposition of multi-sweep volumes*, Engineering with Computers 20 (2004) 222-236.
