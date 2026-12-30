# A core along an axis

Cuts solids that turn around an axis and have material there: shafts and pins with grooves, bars with a round pit in their end, thermowells, plugs. The same is done for a part of a solid, such as a round pit in a plate. Code: `crates/partition/src/core.rs`. Tests: `tests/core_test.rs`.

A solid that turns around an axis but has none of its material there is a ring. Halved by a plane through the axis, it can be swept around, whatever its section looks like ([cut.md](cut.md)). With material on the axis that doesn't work, since all layers would meet there. The guide of Abaqus advises to part such a solid into a core around the axis and
what is around it, and to mesh both by sweeps. This is done here without being asked.

**Input** a solid. **Output** the solid cut along one or two cylinders and a plane, for each axis on which that is possible.

## 1. Which axes

Each circle among its edges has an axis, and those that are the same count once. The search gets the first six ways that can be cut.

A face turns around an axis if it is a plane square to it, a cylinder, a cone or a torus around it, a ball with its centre on it, or any other surface whose normals all meet the axis, to a millionth. An edge does if it is a part of a circle around it.

## 2. The outside of a part

If all faces and edges turn around the axis, nothing is cut here. If not, let `d` be the distance from the axis to the nearest face or edge that doesn't turn, and `r` the radius of the widest circle around the axis that is less than `d` by a tenth or more. A cylinder with the radius `(d + r) / 2`, but at most `1.5 r`, parts what is around the axis from the rest. The rest keeps a
round hole, which a sweep along the axis goes past.

## 3. The core

The axis goes through each face with a single loop, and twice through a ball without any, such as a hollow. If there are such faces, let `r` be the smallest radius of all edges, of whole balls, and of all faces with two loops, which are looked at in a grid of 8 by 8 places. The core has the radius `r / 2`. It meets a ball at 60 degrees or more, and a cone of 118 degrees, as drills leave it, at 59. It is swept from end to end.

## 4. The halves around it

What is left turns around the axis and has no material there. A plane through the axis cuts it into halves, which are swept around it. Of 24 planes, the one is taken that is the furthest from the points where edges begin, since a plane through such a point can't always be followed.

Next to the axis the elements of the halves are shorter than outside, as many as go around there too. They don't lean, so a ratio of 30 between the outside and the core counts as good enough, where other sweeps may have layers of 5 thicknesses at most. How long they may be around the axis, and
what the ends of the core look like if they are short there, is in [sweep.md](sweep.md).

## Where it is used

In the search for cuts ([cut.md](cut.md)):

1. before all others for a solid that turns around one axis as a whole, if everything can be swept then. On random shafts the other cuts take two to ten times as long to come to the same pieces or to none. Rings are left out, since other cuts leave them with right angles everywhere.
   So is a solid that one cut parts into pieces which lean less than half as much as a core and its halves would: a short pin in the middle of a wide disc is cut off, as halves of the disc would have layers that are 20 times as thick at the rim as at the core;
2. after the cuts at inner corners, if they leave something and cores along everything that is turned leave nothing. They don't come first here, since a pin on a plate needs one cut and not four;
3. when layers and planes between crossing features have left something as well, for a piece that no other cut helps, nor lines across from others;
4. if even that leaves something: what turns around an axis comes out first, and the rest is cut as always. If that leaves something too, the rest gets planes between its features first ([cut.md](cut.md)). A socket with wings and a blind, rounded bottom needs both: the bottom gets a core and halves, and a plane on
   each side parts the wings with their holes from it. Without the core those planes end at the rounded corner of the bottom, and without the planes the wings stay.

Walls that are thinner than a fifth of their radius get a core only in steps 3 and 4. A head on a skirt would have ten times the elements with a core that layers through its wall need.

Within step 3 a core is the last thing to be tried. The planner lets a search take only so many steps, and with cores before the lines, the block of `manifold` with its six bores that cross used them up: it got 32,062 elements, a third of its volume in tetrahedra, in place of 1,537 hexahedra
and wedges.

## What it costs

A machine part may have a hundred axes, and the search asks for cores again after each cut. The edges say no to most axes: nothing turns around them that has room. Only for the others the faces are looked at, in the same places for every axis. So these places, and the directions square to the
faces there, are worked out once for each solid. A first version did it for each axis. `00010329` of ABC, which can't be cut, was refused after 237 s of processor time with that, after 22 s now, and after 17 s before there were cores.

## What it can't do

- **An axis that something else crosses**, such as a cross hole through a shaft, or a slot in the head of a screw. The part of the shaft beside it can be cut off first.
- **Ends that are steep near the axis**, such as a needle. The core has less than 20 degrees between its side and its end there. Beyond 50 degrees from flat, other cuts are tried first, which takes longer.

## Sources

- *Abaqus/CAE User's Guide*, "Sweep meshing a solid, revolved region whose profile touches the axis of revolution", [2017](https://abaqus-docs.mit.edu/2017/English/SIMACAECAERefMap/simacae-t-mgnattributesprofileaxis.htm): such a region has to be partitioned into two.
- *Decomposition and hex meshing of quasi-axisymmetric models*, ECCOMAS 2018, [record](https://pure.qub.ac.uk/en/publications/decomposition-and-hex-meshing-of-quasi-axisymmetric-models/): regions that turn around an axis get quadrilaterals on their section, which are turned to hexahedra. The abstract was read.

How the radii are chosen, and what is parted from the rest, is ours.
