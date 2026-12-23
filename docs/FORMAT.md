# The native mesh file, version 2

Text in ASCII, except that names may be any UTF-8. It is what `meshcheck` reads, so it holds all that a check needs:
the mesh, its tags, its surface, and what the geometry says of volumes and areas.

Items are separated by spaces and line ends. Only a name's line matters as a line. Everything is numbered from 0, in
the order of the file, and elements count through all their sections. Files have to be the same for the same mesh, so
a writer has no choice in how it writes a number: integers have no leading zero or plus sign, and floats are the
shortest text that reads back as the same `f64`, with an exponent, as in `1.5e0`.

```
meshr-mesh 2
frame OX OY OZ STEP             node (i, j, k) is at (OX, OY, OZ) + STEP * (i, j, k); STEP is a power of two
nodes COUNT
I J K                           integers from -2^40 to 2^40
sections COUNT
solid | shell THICKNESS OFFSET | plane-stress THICKNESS | plane-strain THICKNESS | axisymmetric
      | beam DX DY DZ OY OZ PROFILE
regions COUNT
BODY KIND ENTITY MATERIAL SECTION      KIND is body, face, edge or vertex
elements SHAPE COUNT            once for each shape that the mesh has
REGION NODE...                  in the order that crates/mesh_core/src/shape.rs defines
facets COUNT
FACE FRONT BACK CORNERS NODE... FRONT and BACK are bodies or `-`; the nodes turn counterclockwise seen from the front
measures COUNT
KIND ENTITY VALUE DIFFERENCE ALLOWANCE     a volume, area or length by the geometry, what the mesh should have more
                                because its elements are flat, and how far it may be from the sum of both
groups COUNT
NAME                            on a line of its own
COUNT KIND ENTITY...
end
```

The parts come in this order, and each is there even if it is empty, except for `elements`.

A second-order mesh has facets with corners only. Its middle nodes are those of the elements. Its elements follow the true surface,
so its DIFFERENCE is 0.

Version 1 had no DIFFERENCE. Nothing reads it any more.
