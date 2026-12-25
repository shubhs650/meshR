# Mid-surfaces of thin solids

Code: `crates/idealise`. Input: a solid whose walls are thin. Output: a sheet, whose faces have a thickness and an offset and share an edge
wherever walls meet, or the reason why there is none. This is the way by pairs of faces of Rezayat 1996: two faces across the material become one face
between them, and these go on until they meet.

## 1. Walls

- **Sides.** Points on a grid within each face look for the nearest face across the material, whose normal points the other way. Two faces that
  see each other form a **wall** if they are closer than either face is wide. A face is as wide as the largest circle in it.
- **One thickness.** The distances of a wall's points may differ by a part (`taper`, 0.1) of their mean, which becomes the thickness. The outside of a 2:1 head whose inside
  and outside are both ellipses is 6 % closer to the inside at the knuckle than elsewhere. Walls with more taper are refused, unless the
  job allows more.
- **Laps.** Where two walls lie flat on each other for a short way, as a skirt that laps over a shell or two plates that are welded over each other, what is there is a
  third wall. It is small beside both of its faces, so few points of a grid see it. But the two walls have faces on one surface there, with the material on opposite
  sides, and the third wall begins at an edge of such a face. So points beside the middles of those edges are asked, and the outer faces have to see
  each other there from both sides.
- **Ends.** Any other face is the end of a wall, a step between two, or the inside of a hole. It has to be about as narrow as the walls beside it are thick.
  An end that leans, as that of a pipe under a ball, is wider for that reason, up to three times the wall. If it is wider still, the solid isn't thin there and is refused with that face.

## 2. One surface for walls that go on into each other

Each wall gets a **reference surface**, parallel to one of its sides. It lies in the middle where that is possible. If a shell of 10 goes on smoothly
into a head of 14 and both are flush inside, their middles are 2 apart, and a mesh can't have a step. So one reference surface goes through both,
at the same distance from the flush side, and the head records how far that is from its middle: its offset.

Starting from the wall with the largest area, which gets its middle, the distance passes on

1. to walls that have a side in common with it, such as a pad and the shell below it, which are both walls with the inside of the shell,
2. over edges at which the sides go on smoothly, with a turn of up to 20 degrees,
3. over steps, whose height adds to the distance,
4. between sides that only have the end of a wall in common, such as those of a plate that goes on behind another one. They have to be parallel, and their walls
   partly as high as each other. Walls that hang together by the first three ways already get no such link.

A **step** is an end with two sides on opposite edges of it: no further apart than the end is wide. The front of a bent plate has edges with both of its parts as
well, but the middles of those edges are far from each other. How high one part is there above the plane of the other one says nothing, and taking
that for a step refuses plates that are bent by a few degrees, and joggles.

The height of a step is measured from both sides, as each goes on straight over the other one's edge. If they differ, the side that turns less between the two edges
counts more. Over a small bend, one side is as much below the plane of the other as that is below its own, so the height is 0. The difference is how much
the height depends on where it is measured, and two ways to a wall may differ by that much.

A wall whose thickness varies is parallel to its reference surface on one side only: the side by which the distance came. Its distance from the other
side, where the next wall begins, is measured there and isn't taken from the mean thickness. For a head of 9 between two ellipses that is 0.25 of a
difference at its rim.

Then the whole surface moves as little as it has to, so that it is within all walls that share it. Where two plates lap over each other there is only one such
place, which is where they touch. Rounding must not take that away, so if there is none, the walls may be thicker by how much their thickness varies
and by 10^-9 of it.

Two ways to a wall that lead to different distances are refused, and so is a reference surface outside of its wall. Walls that meet at a larger
angle don't share anything but the line where their surfaces cross, so each starts again with its middle.

Reference surfaces that are the same, as those on both sides of a skirt are, are one **leaf**.

## 3. Where edges and vertices go

| An edge between | becomes |
|---|---|
| two sides of different leaves at an angle | the line in which the leaves cross |
| two sides that go on smoothly | the nearest line on the leaf |
| a side and an end or step of the same leaf | the line in which the leaf crosses that face |
| a side and the end of another wall, which stands on it | nothing: only the thickness of that wall was there |
| two ends | nothing |

So both edges at the foot of a skirt become one line, in which three faces meet: a joint. The foot of a plate that ends on a shell becomes a slit in the
shell's face: an edge with that face on both sides.

A vertex becomes the point where the leaves and ends around it meet. Three of them that cross well give it, and all others have to pass it. If no three do,
as where two walls meet at 2 degrees, those that cross a little are asked.

Then lines are cut where vertices of others lie on them and where they cross on a leaf, which happens if something is attached to the outside of a wall and
something else to the inside. Lines with the same ends and middle are one.

## 4. Cells

On each leaf, the lines bound cells. At each vertex, the lines around it are sorted by direction, so that each side of each line knows the next one with the
cell on its left. That gives closed walks. Walks that bound the same cell are found by going down in v, from the middle of each step that has the cell below it,
to the first line. A cell belongs to the sheet if most points in it have a side of the leaf in front of them and one behind them, and to nothing if
neither is there, as in a hole. Those two sides are its wall, and give thickness and offset. A whole ball or a whole ring of tube has no line, and is one cell.

Lines are drawn in u and v in straight steps. Those of a large circle are further away from it than a thin wall is thick, and could cross those of the circle
beside it. So steps are halved until their distance from the edge is a tenth of that to any other edge. Next to an edge, the side of the true curve decides
whether a place is in a cell or a face, and not the steps. In a cell so narrow that no place of a coarse grid is well inside, the middles of the
largest circles in it are looked at.

Where two leaves cross, each point of the line takes a search. So the line becomes a spline that is no further from it than 10^-8 of the thinnest wall: pieces of
degree 5 with the place, the direction and the bend of the line at their ends, and with its length as the parameter. Without this, a nozzle in a head
made the step five times as slow.

## 5. What is checked and reported

- The sheet's area times its thickness is compared with the solid's volume. They differ where walls meet, by about the thickness squared times the length of
  the joint. More than a tenth is refused.
- Every side of the solid has to be a side of some cell.
- The step reports the thicknesses, the offsets, the largest distance of a reference surface from the middle, and how much thicknesses vary.
- Groups go on: a side becomes the front or the back of the faces that stand for it, and an end becomes the edge there.

## What it can't do

- Fillets and chamfers at joints aren't walls. `remove-fillets` and `remove-chamfers` come first. The same goes for a bend whose round faces are
  narrower than the wall is thick, and it is refused as that. The end of a plate may be flat, and not half round.
- Solid parts in a thin body, such as thick lugs: refused. If they are cut off or drawn as a body of their own, `link` joins them (`links.md`).
- Walls of separate bodies that touch are joined if `unite` makes one solid of them first (`touching.md`), or by links (`links.md`).
- Whether a shell is good engineering for the part. The ratio of thickness to width is reported, and no more.

## Sources

- M. Rezayat, *Midsurface abstraction from 3D solid models: general theory and applications*, Computer-Aided Design 28 (1996),
  905-915. [doi:10.1016/0010-4485(96)00018-8](https://doi.org/10.1016/0010-4485(96)00018-8)
