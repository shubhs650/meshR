# Centrelines of straight members

Code: `crates/idealise` (`outline.rs`, `members.rs`, `joints.rs`). Input: solids that are each one straight member of a frame. Output: a wire for each,
whose edges have a profile, the direction of its first axis and an offset, and which share vertices where members meet.

## 1. A member and its section

- **Direction.** Every direction of a straight edge and of a cylinder's axis is tried. It is the member's if all faces that cross the plane half way are
  parallel to it, and of several such directions the one along which the solid is longest, compared with its section. A member has to be at least twice as
  long as wide.
- **Outline.** The faces that cross that plane are straight lines and arcs in it. They hang together where they share an edge along the member, and give
  closed loops. All other faces have to be close to the ends: cut at an angle, coped, or shaped like the member that they meet. A hole through a web is
  a face that is neither, so `remove-holes` comes first.
- **Sharp corners.** An arc between two straight lines is a fillet or a rounded corner. It is left out, and the lines go on until they cross.
- **Profile.** One circle, or two with one middle, is a bar or a pipe. A rectangle is one, and with another one in it at the same distance all around a
  box. Twelve corners at four heights and symmetric about a web are an I, whose flanges may differ. A strip with two ends, as wide everywhere as each of its
  walls is thick, is a path of walls: an angle, a channel or a Z. Everything else is refused with the number of its corners.
- **What was left out.** The profile's area is compared with that of the outline with its arcs, and area times length with the solid's volume. More than a
  tenth is refused.

The line of a member goes through the middle of the profile's area. It ends where it meets the surface of the largest face at each end, which goes on beyond that face: a pipe leg cut to a
head ends on the head, although nothing of the pipe is in its middle. For curved surfaces that is found by steps to the plane at the nearest place. If no face there crosses the member, the
line ends at the outermost point.

## 2. Where members meet

Each member is a box: its outline's rectangle along its length. Two members **touch** if no direction separates their boxes by more than a small gap. For two
boxes, it is enough to try their three axes each, and the cross products of one of each.

Members with a larger area come first, and each line that has its place stays. The next one moves sideways, as little as possible, until it crosses the lines
of all members that it touches and that have their place. Two lines with directions *d* and *e* cross if their distance along *d × e* is 0, which is one linear
equation for the shift. If the shift has to fulfil equations that contradict each other, or if two members touch side by side, there is no joint and the
frame is refused with both names. The section stays where it was: what the line moved is the element's **offset**.

Then each end goes to the member's outermost joint if that is beyond the end, or if the end is within the outline of a member that it meets: a beam that ends at a column's flange goes on to the column's line, and a column
whose top is above the beam's line ends there. Ends without a joint stay. Lines are cut at all joints.

## 3. Groups

The faces around a member and the edges along it become its edges, and everything at its ends becomes the vertex there.

## What it can't do

- Members that are one solid together, bent members, and tapered ones.
- Joints of members with a gap between them. The end of a member on a plate or a solid is a link: [links.md](links.md).
- Haunches, stiffeners and end plates are no members. Leave them out.
- Whether a joint is stiff or hinged. All are stiff.

## Sources

- S. Gottschalk, M. C. Lin, D. Manocha, *OBBTree: a hierarchical structure for rapid interference detection*, SIGGRAPH 1996, for the 15 axes that
  tell whether two boxes are apart. [The authors' copy](https://www.cs.unc.edu/~geom/OBB/paper.html)
- Everything else is our own.
