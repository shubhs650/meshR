# Decisions

Newest last. Each says what was chosen, why, and what would make us think again.

1. **Two dialects.** `exact` and `tet_rules` are `.rt` with contracts. Everything else is `.rs`, the Rust dialect: it
   checks indices and overflow at run time even in builds without proofs, which plain `.rt` doesn't. So in the fast
   unproved builds, a bug in `.rs` code panics instead of corrupting memory. Its memory safety is proved as well.
2. **Development without Bazel.** `tools/rt` calls the compiler directly, which takes about 0.1 s, and Bazel only runs
   proofs. The library's interface files are copied out of one Bazel build by `tools/setup.sh`.
3. **Grid step is a power of two**, and the origin is a multiple of it. Positions are then exact in `f64`, and the
   checker's integers are the file's numbers. Costs up to one bit of resolution.
4. **`orient` has no filter.** The exact form takes 8 to 14 ns, less than the filtered one. `in_sphere` has one, which
   makes it 2 to 3 times as fast (`docs/algorithms/filter.md`).
5. **Ties by the highest rank.** In `in_sphere_moved`, each point is lifted by an amount that depends on its rank alone,
   and the highest dominates. It needs no sorting by coordinates, so moving or scaling a model doesn't change answers.
   Ranks must come from the model and not from the order in which threads finish.
6. **No seams in the topology.** See the architecture. The price is that every backend handles its own periods.
7. **Our own text format, version 1**, for the checker's input. One spelling for each number, so equal meshes give equal
   bytes. If size matters for tens of millions of elements, a binary twin can follow. Abaqus and VTK writers come in
   phase 1, and the checker will have to read `.inp` for "reads the written file" to hold for solver input as well.
8. **The checker works on facets with bodies on both sides**, not on closed surfaces for each body. An interface is stated
   once, and a cavity filled by mistake shows up as `facet-inside`.
9. **Coincident nodes and touching bodies are refused** unless a tie says that they belong together. Ties came in phase 5.
10. **Allowances come from the engine and are printed.** The checker can't know how coarse a mesh was meant to be. For thin
    walls an allowance made of distance times area can exceed the wall's whole volume (187% for a 1% wall with 24
    elements around), so the engine should state the expected difference with its sign. Phase 1.
11. **Proved rules check hints.** Sorting is ordinary code. Its result goes to a small proved function that needs no
    trust in it. The readable diagnosis stays beside it, since a proof says yes or no and never where.
12. **Tests carry a second opinion.** `meshcheck_random_test` judges random meshes by pairwise clipping in fractions,
    written apart from the checker. `tests/exact_fuzz.py` does the same for signs with Python's integers.
13. **No code of others**, and no benchmark files in the repository. They are fetched by script and used locally.
14. **The file states the difference, not only an allowance.** A mesh of flat elements has less volume than a round body, and the engine
    says by how much, by Richardson's extrapolation. This settles 10.
15. **Second-order meshes are shown valid on their whole surface**, not only in each element. Elements that are each valid can still
    cross a neighbour's curved face in a thin wall, or a facet can fold over an edge.
16. **The surface nodes of second-order meshes never move.** If an element would fold, only middle nodes inside give way, and else the
    mesh is refused. A straight edge in place of a curved one would be a silent loss of accuracy. Changed by 26.
17. **A side may turn by at most 60 degrees**, and 30 is the default. Beyond that, neither differences nor curved elements are reliable.
18. **The checker compares the solver's file with the native one.** The native file has what the check needs (bodies, measures, facets), and
    the Abaqus file has to hold exactly the same mesh. So both are covered, and the check exists once. This settles 7.
19. **Input files have no materials.** Until a job file can state them, a file without them is honest: a solver stops, where invented
    values would give a result.
20. **CalculiX and VTK are in the gate**, as programs that only tests start. They are the only judges of our tables of node orders.
21. **Our own reader for STEP**, with no geometry kernel behind it. The mission calls the backend `solidcore`, and its table of fixed inputs
    says "build from first principles". So `geom_source` is ours, and Gmsh's kernel is only a second opinion in tests.
22. **The file's gaps stay as they are and are measured.** STEP edges often miss their surfaces a little. The nodes of an edge lie on its
    curve, both faces share them, and `looseness` says how far off that may be. So no gap can open, and nothing is moved in silence.
23. **Loops decide what a face is, not flags.** Files get orientation flags wrong more often than the order of points in a loop.
24. **Volumes come from the exact boundary**, by integrals along the loops, never from a mesh. That makes the checker's comparison of
    volumes independent of the mesher.
25. **`smallest` yields where the mesh would be wrong.** Fillets smaller than that get one element across, so a user's limit makes a mesh
    coarse and never invalid.
26. **Middle nodes may leave the surface where nothing else gives a valid element**, up to a stated part of the side's length, and each is
    listed. This replaces 16. Where two faces touch without an angle, no second-order element that follows both is valid, at any size, and
    37 of 170 real parts have such a place or a fillet too small to follow. Refusing them all would help nobody, and saying so is no
    silent loss. `give = 0` brings the strict rule back.
27. **The checker's refusals lead the engine.** `checked` writes the file, lets `meshcheck` read it, and mends the places that it names. The
    checker still knows nothing of the engine, and its last word stands.
28. **Preparation changes a `geom_model`, not any `Geometry`.** The trait stays small and only answers questions. A backend that wants to be
    repaired gives a `geom_model::Draft`.
29. **Every step is a copy.** Undo keeps the models before each step instead of inverse operations, which are one more place for mistakes.
    Models are small beside meshes.
30. **Groups hold a step back.** A step that would lose a member of a group, or let a load act on more than it did, is refused for that
    entity, and the others go on.
31. **A hole is as large as what is behind it.** A nozzle's bore leads into the vessel, and filling "holes up to 400 mm" mustn't fill that
    with steel. So the mean width counts, and not only the mouth.
32. **A sliver goes only if the volume hardly changes**, since the surfaces stay where they are.
33. **Volumes count the strips between surfaces and edges.** With them the faces of a loose model close, and its volume no longer depends on
    where it is seen from. The error stated with a volume still contains all gaps.
34. **The vessel parts come from Gmsh's CAD kernel**, by a script that writes STEP files outside of the repository. A second kernel's files
    test the reader as well. Volumes by formulas judge, where Gmsh reads its own files wrongly.
35. **Four of the first 20 vessel parts were held back** and first looked at in the gate, to see whether the engine was tuned to the rest.
36. **The file holds CAD edges and vertices, and not only faces.** Loads and supports attach to them, and what isn't in the file nobody checks.
    That made version 3 of the format.
37. **A job file has one statement on a line**, in words a user would say. A format such as JSON has no comments and asks for quotes and
    brackets around every number.
38. **A selection that picks nothing is an error**, and so is a place with two entities that are nearly as close. A guess would put a load on the
    wrong face without a word.
39. **Groups are named before the steps** and are carried through them, since numbers change with each step and names don't.
40. **`mesh` writes only what the checker accepted.** A refused mesh is told by its reasons and places, and no file is left behind that someone
    might use anyway.
41. **A reason has to be the cause.** A surface that folds over itself made the mesher give up with another reason somewhere near. `job` looks for
    the fold when a mesh fails, and names it.
42. **Mid-surfaces come from opposite faces and not from a medial axis.** So thickness and offset are known exactly wherever they are constant. A medial
    axis has branches at every corner that somebody has to remove.
43. **The offset is kept.** Where a plate goes on in a thicker one, both stay on one surface, and the thicker one says by how much its middle is
    beside it. Moving the surface would bend a load path that is straight in the vessel, and hiding the step would lose its bending moment.
44. **A wall may vary by 10 % and has its mean thickness.** Heads between two ellipses vary by about 6 %. What varies more, as the hub of a weld neck flange,
    is refused as `tapered`, since S8R has one thickness in each element here.
45. **A wall that varies is parallel to its surface on one side only**, the one from which the surface was reached. The other side is measured where the
    next wall begins. A file that was held back showed this.
46. **A member's line moves to the joint, and its section stays.** Beams have to share a node, but the middles of members that touch seldom cross. So the
    lighter member's line moves sideways until it does, its offset says how far, and its ends go on to the joint. Members whose joints
    contradict each other are refused as `no-joint`.
47. **Quadrilaterals first by a map, then by rows and pairs**, and `quad` alone by halving every side. Halving is a sure way to all quadrilaterals, and it
    settles the parity of edge counts for the whole model at once. The usual choice is mostly quadrilaterals with a few triangles.
48. **The file states joints**, since a checker can't tell a free edge that was meant from a gap. Version 4 of the format has them.
49. **CalculiX gets no I sections.** Version 2.21 has pipes and boxes for beams and nothing for an I. So its file is `not-supported`, and the Abaqus file has them.
50. **Frames are judged with CalculiX's user element U1**, whose stiffness is that of beam theory. Its B32R is solid elements inside, and is itself up to a few
    per cent off, which would hide mistakes of ours.
51. **Walls are judged by forces for each width and not by stresses.** They have to balance the pressure whatever the thickness is, and a shell with a wrong offset
    or a gap doesn't pass.
52. **Lines where walls cross become splines** along their length, no further from the true line than 10^-8 of the thinnest wall. A search for each point
    took four fifths of the time.
53. **`plan` advises and never acts.** It tries `idealise` on a thin solid and says how many elements would be left. The user decides, since a shell isn't always
    what one wants.
54. **One generator for all hexahedra: the sweep.** Mapped and revolved bodies, walls, elbows and flanges are cases of it. So recipes are cuts and not meshers,
    and a part that nobody named gets the same treatment as a nozzle.
55. **Recipes are what the search finds, and their ranges are tested.** A rule for each kind of part would have to recognise the part first, and fails without a word on
    the next one. The search judges by what the sweep can do, and `recipes.md` states for which dimensions it has been tried. Outside of these a part is
    judged and not refused outright, which is more than the gate asks: what comes out is a checked mesh or a refusal with a place.
56. **The search has a fixed amount of work and no clock**, so that the same job gives the same mesh on a slow machine.
57. **Counts fit over the whole model at once and only ever grow.** Integer programs give fewer elements, and need a solver that we would have to write and trust.
58. **The least determinant decides on validity and the scaled Jacobian on quality.** The first is bounded in the whole element, the second is measured at corners. A thin
    wall has a good scaled Jacobian and a bad aspect ratio, so the report gives both.
59. **An element flatter than a millionth is refused**, although the exact signs say that it has a volume. That is the only figure of quality that decides. The synthetic
    collection had a needle whose elements nobody could have used.
60. **`hex20` is written as C3D20R.** With full integration thin walls lock. `writers.md` has the comparison in CalculiX.
61. **No silent mixing.** Asking for hexahedra where a body can't be swept is refused, with a hint what would work.
62. **Folds inside a body are opened by moving all nodes together.** Two rounds with one node at a time got stuck in the same groove, so the method was changed for one with a
    published proof that it ends without folds under stated conditions. The checker still decides.
63. **Joints are data of the mesh and of its file**, and not something that a writer adds. So the checker judges them, and both solvers get the same ones.
64. **A link becomes stiff beams in CalculiX.** All of its own ways left a hinge at the joint without a warning. The price is a material that the user has to define.
65. **A pyramid becomes a folded C3D8 in CalculiX**, which passes the patch test. Refusing it would leave the program that we can test with without mixed meshes.
66. **Shells and beams share no nodes with solids.** It would be a hinge in every solver. Links are the only way.
67. **Solvers may move tied nodes**, as they do by default. Holding them off the surface strains a part that turns, and nothing would say so.
68. **The file says how many parts the model has.** A gap between bodies is a valid mesh, and only the geometry knows that it shouldn't be there.
69. **Touching bodies are cut along each other's edges first, whatever joins them.** Then `share` makes one face of two that are the same, and `tie` leaves both. So nothing depends on which
    body was meshed first, and what can't be cut that way is refused before any mesh exists.
70. **Welded parts become one solid before they become a shell.** Mid-surfaces of single plates don't meet, and someone would have to say how far each has to be moved. The mid-surface of the
    whole finds its joints by itself.
71. **The planner prints lines of a job, and does nothing that a user couldn't write.** So its choice can be read, copied and changed, and one test covers both ways.
72. **The planner goes down and never up**: from beam to shell to solid, with the refusal as the reason. A round that could go back might never end.
73. **Up to a fifth of its span, a plate that touches a shell is a shell too.** Otherwise the ribs of a saddle, 55 wide and 10 thick, made a whole drum solid, with 438,305 elements in place of 1,785.
74. **Edges share a number of segments only if none gets more than twice what it needs.** The foot of a skirt has small elements where it is linked to its base ring, and gave them to every shell above.
75. **Two shells that go on into each other aren't linked.** Nodes on a line hold no moment. `unite` before `idealise` is the way, and the refusal says so.
76. **Supports in our CalculiX tests are springs under short stiff beams.** Its printed reactions are up to 7% wrong at beams, and springs right at a shell's nodes 27%.
77. **Which half of an ellipse a file means is read from its own drawing of the edges**, if the edges themselves don't tell. A guess would turn a face around, and with it the inside and outside.
78. **A member's line ends on the surface that its end was cut to**, flat or curved. The outermost point of a pipe on a head is beside the head, by more than files are exact, so nothing would rest
    on it.
79. **A pipe around a hole is an end if all of its wall rests on something.** With a part of it there is no telling what holds it.
80. **The planner gives up all bodies that can't be joined at once.** One by one, an exchanger with 19 tubes took 50 s to plan and lost its beams.
81. **The checker measures with a table of 64 places.** Finding what the control points count there took longer than measuring a facet. The numbers of the rule are constants now and tests compare
    areas and volumes with known ones.
82. **Limits for time and memory belong to the command and not to the job.** They depend on the machine, and the same job has to give the same bytes. They are looked at from outside of the work, every
    20 ms, since a count of nodes inside would miss whatever nobody thought of. A run without a word on it stops before the system would kill it, for then nobody would know why.
83. **Within a flat face, the skin takes the triangles that the tetrahedra have.** Which ones a flat face has was only somebody's choice, and four nodes in one plane are off it by rounding, with flat
    elements between them. Forcing one's own choice there cost nodes on the surface, or failed. A curved face keeps its triangles, as they are its shape.
84. **Missing edges come back longest first.** A long edge crosses the most tetrahedra, and nodes that short ones got before are in its way. On 89 surfaces from Thingi10K that had failed, 47 mesh in this order and
    42 in the opposite one.
85. **A surface may get 1,000 nodes more, and a tenth of what it has, before the search for a crossing.** That search is exact and takes long, and a surface that crosses itself can swallow any number of nodes. One that
    doesn't cross itself may then have 5,000 more and three times what it has, up to 20,000.
86. **The optimiser takes a gain that hardly counts only where nothing else is left**, for elements that the checker would refuse. Taking such gains from the start led into corners: a model that had meshed before didn't any more.
87. **Curves, surfaces and measured faces are shared between copies of a model.** Each step of preparation works on a copy so that it can be undone, and most of a copy is what the step doesn't touch.
88. **The proved rule for the inside of an element stands beside the sums in `f64` and doesn't replace them.** It can't cut an element, and it says no more than yes. Asking it takes 3% of the checker's time.
89. **A number above 1e15 in a STEP file is refused.** Tolerances grow with a model's size. One coordinate of 1e300 made them infinite, and then every face fitted every edge and the file passed as a good one.
90. **The last rounds of the optimiser may try as many elements as there were at the start and 500,000 more**, and then only the worst ones. A limit in seconds would give other bytes on another machine. On a surface with
    173,000 triangles they took 140 s in place of 400 s, and 24,828 of 1.7 million elements have an angle below 10 degrees in place of 21,885.
91. **The end of a wall may lean, up to three thicknesses wide.** A pipe under a ball ends in a slope, and that says nothing against a shell. The slope of the end has to explain how wide it is, up to a tenth, so a wall that
    ends in something thicker still isn't one.
92. **Middle nodes on the surface of hexahedra give way like those of tetrahedra, and in all layers alike.** With circles of 60 degrees a side the elements between close holes fold otherwise. If only the ends gave way, the layers
    between them folded in their place.
93. **A ring is halved only if no other cut helps.** Swept around, it takes any section, but a section that is meshed freely is less regular than layers through a wall. Tried first, it would win wherever two cuts are needed.
94. **As many shells as go together become one, and only what touches something becomes a solid for it.** All or nothing made solids of every course of a column because of its skirt, and of a head because of a lug on the
    shell beside it.
95. **A search for a nearest point ends where the distance can't show a gain any more, and doesn't follow what can't be nearer.** On free-form faces most of the time went into halving steps that gained less than rounding, and along
    curves into the side on which the distance only rises. The first result bounds the rest. The searches miss no more points than before: on 400,000 points of surfaces that fold wildly and 40,000 beside them, 24 and 145 in
    place of 32 and 164.
96. **Gmsh is compared at as many elements, not at the same wishes.** It reads "12 elements to a turn" in another way, and time and angles depend on the number. `compare_files.py` changes its sizes until the numbers agree.
97. **`sew` also says how far vertices may be from their edges when the file is read.** The reader comes before all steps, and it refused files whose gaps the user had already allowed. The largest tolerance of the job counts.
    Without the word nothing changes.
98. **Elements in a gap between bodies follow the chords and nothing else.** Skins that cross are the only harm that a gap can do. As many elements as across a wall would cost millions for nothing.
99. **Bodies that touch without a common face are refused and not joined in a point.** `too-close` and `bodies-overlap` tell the user which of the two it is, as the way out differs: a contact or a gap for the first, and a cut or another
    drawing for the second.
100. **Outlines that run beside each other within ten tolerances stay `touch-unclear`.** In ten of 800 models of ABC they are a few thousandths of a millimetre apart. A guess would join faces that aren't alike, or leave slivers.
101. **Outlines are carried through a solid as lines on its layers, and nothing is cut along them.** A cut along the wall of a pocket would have to end where the wall goes over into a rounded corner, and there a plane only touches
     the cylinder. Lines need no such cut, and the sweep takes ends of several faces anyway.
102. **The search for cuts tries single cuts first, then layers, and planes between features last.** Single cuts give the fewest pieces and are what the vessel parts are tested with. Only where the first of them would take a
     twentieth of all the work do layers come first, and then they count only if every piece can be swept well.
103. **Before a search for cuts, two curved edges count as one if they turn by up to 5 degrees where they meet.** With 1 degree, as elsewhere, a bracket of ABC had a hole with a vertex on one rim only, and no sweep. Corners between straight edges
     stay from 1 degree on, since a user who draws one means it.
104. **The checker describes 20 findings and names all facets.** What can't be shown apart is made again, and with 20 at a time that never ended where two rounded surfaces touch along an edge. The report stays short.
105. **Hexahedra and tetrahedra share a body only in first order.** The solvers have no pyramid with nodes on its sides, and a tie inside a part would cut through where nobody expects it. `hex20 tet10` says so instead of giving something else.
106. **A hexahedron is found by its six sides and not by a list of patterns.** If tetrahedra fill the space between the sides exactly, it doesn't matter how. A list would be long and could miss some.
107. **Where no pyramid fits, the hexahedron goes.** The other way round, a bad pyramid that stays, would be the worst element of the mesh, right beside its best ones.
108. **A sweep comes before rows of hexahedra, also when the job asks for `hex8 tet4`.** It has no pyramids and no seams. The output says which of the two a body got.
109. **The planner cuts solids by itself, and takes the cuts back if they do harm.** People who mesh by hand cut first and fill the rest. On 28 parts, mostly of ABC, this raises the share of hexahedra and wedges from 59% to 70% of the volume on
     average. Harm is what can be counted: pieces that don't fit, more than twice the elements, a piece that ends with tetrahedra, an angle below 3 degrees, or more volume lost than the size of the elements explains.
110. **A regular grid fills the inside of a body, and rows only the layers near its faces.** With rows alone, a ball had 33% of its volume in hexahedra, and 51% with the grid.
111. **Two faces that a cut made of one don't touch, however close their edges run**, if both have the material on the same side. Without that, two cuts a little further apart than the tolerance were `touch-unclear`.
112. **Overlapping bodies stay a refusal until the job says what to do.** Shubham asked whether they can be resolved automatically, and agreed on 2026-12-27 that it has to be asked for: a small overlap is mostly a drawing error, but a larger
     one can be a press fit, and nobody but the user knows which body should lose it. `overlap cut`, `unite` and `keep` are the three ways, and the refusal names them.
113. **Of two overlapping solids the larger one loses the common part.** The smaller one is mostly the bolt, the pin or the weld, whose shape would suffer more. `by` turns it round.
114. **`overlap keep` names each pair in the native file.** The checker then accepts just those, and refuses every other overlap as before. A switch that turns the test for overlaps off would have been less work, and would have hidden the
     faults that the checker is there for.
115. **Solids with a named pair may not share a node.** They would hold on to each other in one point and go through each other beside it, which no solver can make sense of.
116. **A hexahedron gives way for a flat tetrahedron beside it, and everything after the rows is made again.** To mend it in place would need moves of nodes that belong to hexahedra, with a bound for each of these. Doing the last steps again costs
     little beside the rows themselves, and the loss is one element for each flat one.
117. **Walls that aren't round are cut around as a prism.** The steps for overlaps know what two solids have in common, so one that goes on along the walls does all of the work. Cutting along each wall in turn would need lines that end at the next one, which
     the cutter doesn't have.
118. **A solid gets a vertex before it gets another cut.** Vertices across from others cost nothing and change no shape. They come only where a side goes straight on, since a corner without a partner is a step, and rows of elements would fold there.
119. **The layer goes around the whole solid, and not only along the smooth edge.** A layer that ends somewhere has to come out at a side of the solid and divide the cells there, which the solid beside it would have to follow. One that is closed changes nothing on the surface.
     It costs elements, up to twice as many in a small body.
120. **A round end is parted from its side by an edge, not by a cut.** A ball cut into pieces has faces inside that all have to be meshed, with corners where three round pieces meet. An edge that isn't there in the drawing changes no shape, and one sweep fills the ball.
121. **Sides under the layer bend half as much as the surface.** With the whole bend, elements under a smooth edge have no angle there again. Straight ones are safe too, but worse on balls.
122. **The corpus's bound for the volume stays as it was derived, though a ball in quadrilaterals can't always meet it.** A quadrilateral with eight nodes has no term for bending both ways at once. With sides that turn by t it takes t^4 / 48 off a ball's volume, and the corpus allows t^4 / 60. One job
     is over that by a fifth and counts as failed: the box that is round all over, in second order with wedges.
123. **The planner takes tetrahedra where a sweep would need even more hexahedra.** Swept rows are as narrow as the tiniest rounding all the way through a solid. The count of elements is a crude price, since a hexahedron does more than a tetrahedron, but it only decides above 50,000. Who asks for hexahedra gets
     them. A finer price, by nodes or by the solver's work, waits for a case where it matters.
124. **A tip of a cone with less than 45 degrees across isn't swept.** Elements at the tip share its angle, and in our trials they turned over there with 40. The cone is refused while cuts are looked for, so the planner fills it with something else at once.
125. **Four planes make a block around a hole that goes across a round bar.** Planes at corners need edges to start from, and such a bar has none beside the hole. Halfway between the hole and the bar's side is a guess that leaves both the block and what is beside it wide enough. Holes for which
     it isn't, nearly as wide as the bar or two of them close together, are left for later.
126. **Two sweeps that don't agree on a face between them are refused, and no other way is tried.** Two ABC models ended with an internal error there. Trying the other ways to sweep each piece until all agree is a search over the whole model, which is worth writing when more files need it.
127. **The planner cuts solids before it makes shells and beams of others.** It did so afterwards, when nothing can be cut any more, so in a model with one shell no solid got hexahedra by a cut. The count of elements still is that of the whole model after all steps.
128. **A shell or beam that goes through a solid makes way for a solid, after the checker has found it.** Looking for that beforehand would need the shell's mesh, since most of these only touch where their sides bend. It costs one more mesh for each round, and only where the first one is refused.
129. **The plan that chose the elements is kept for the mesh.** Working out the sizes of a large model took up to a minute, and it was done for the choice, for the forecast and for the mesh. The plan goes along with the prepared model now, and is only made anew after the model changes. A test compares it with one made
     from the start.
130. **Tries of edges around round ends have a limit of their own, as large as that for cuts.** All pairs of round faces were tried without a limit, and an ABC model with 342 faces took over five minutes, where it had taken 40 s. If both shared one limit, solids that need many cuts would lose some. The tries stop at a count and not
     at a time, so the result doesn't depend on the machine.
131. **The nodes of a shell's edge trade followers where each would hold one row of a solid's nodes.** Such a wall slides along itself, since a shell doesn't resist turning around its normal. Making the shell's nodes
     meet the rows would hold as well, but the two meshes would no longer be free of each other. Letting each node hold two whole rows is stiffer, and leaves nodes without followers. The checker had an exception
     for shells that let such links pass, and it has a rule against them now. Meshes made before this with a shell that ends on hexahedra may have such links, and `check` finds them.
132. **Sides with steps are a second choice.** A solid that can be swept in rings of steps still is, and the search for cuts looks for such pieces first. Their layers are flat, and models that had cuts before keep the same ones, byte for byte. Only what is left goes to the sweep with
     steps at any height, whose layers may lean.
133. **The corners of all sides are chosen at once, by a flow.** To take each corner by its own angle fails where a side leans or edges meet askew, since one wrong corner leaves no net at all. The flow finds the choice nearest to the angles among those that make a net.
134. **A few pieces with tetrahedra don't undo the cuts of a solid.** One small piece did, and the solid lost all of its hexahedra. The limit of a third of its volume is a choice: below it most of the solid is still in rows, and above it the cuts mostly leave faces that tetrahedra
     have to follow for nothing.
135. **The search keeps what came out of its steps, and not only what was said of them.** It takes the same steps for each judge, and over half of its time went into cuts that failed before. A cut that failed counts for the same solid whatever its neighbours look like by then. Another
     neighbour could make it work in rare cases, and then the search misses it.
136. **Lengths of edges are summed in pieces that get shorter where the parameter's speed changes, and not between the knots of splines.** To stop at each knot is exact, but `geom_api` would have to tell the knots, also through merged and cut edges, and speed can
     change much within one span too. Halving needs only what an edge can say already.
137. **Hooks at the ends of curves are ignored by their length and not by the turn.** They turn by a right angle, so the rule for curvature can't tell them from a rounding. What tells them apart is that they end within a hundredth of the size beside them, where
     no segment could follow them and still be of use. The limit is a choice, far below the 6% by which a segment may leave a curve anyway.
138. **Stresses from CalculiX are compared at each integration point, along the direction that belongs there.** The mean over an element, seen along the direction in its middle, loses the square of the sine of half the angle between its points: 0.8% where an element
     spans 17 degrees, which was most of the 1% that `whole_files.py` allows. The limits are the same as before. A value that is no number counts as wrong. From PR 20 to PR 23 the heads of `closed_vessel_of_hexahedra` weren't compared, since an element on the axis gave
     such values and the script passed them. They are within 0.1% of theory.
139. **A nozzle nearly as wide as its pipe is cut along straight lines from the edge outside to the one inside.** Its own cylinder runs along in the wall there. A cone or a plane through both edges would do only for some angles and walls. A surface that is a spline costs time, since each later step follows it: a nozzle on a wall of half
     the pipe's radius takes 13 s to cut, and took 4 s, though its elements are nearly twice as good. The edge across has to be there already, so equal bores with different walls are left for later.
140. **Where a surface ends, distances tell and not a flag.** A first version told each cut whether its surface ends, and asked at each place whether it is beyond that. Planted bugs in most of that code changed no result, since places are never projected beyond the end of a spline surface. The one rule that
     mattered holds for all surfaces: no way through is shorter than the distances of both of its ends together.
141. **Of cuts that all leave pieces which can be swept, fewer pieces win unless more of them halve the volume with bad elements.** The search used to count only that volume, and gained little with thin pieces whose elements were worse than those that they replaced. A half is a choice. What decides between two bad
     elements isn't said by any theory that we know.
142. **On a bent face with a side that goes back, ways between two sides are straight in the parameters.** Straight in space and then onto the surface is right for a cap or a patch, and it doesn't depend on how the parameters run. On a strip around half a pipe, the middle between two places at both ends of
     the strip is as near to one end as to the other, so a way jumped from one to the other. The parameters of a strip run along it. Faces without such a side keep their ways, so their meshes are the same as before.
143. **Faces across a wall are put between the edges that are there, and no surface is followed for them.** This replaces the cut of 139 along an endless surface. Both of its edges are known, so to follow it through the solid only found them again, and it couldn't end at a corner that only one side has.
     The price is that what else is in the wall is looked for at some places and not everywhere. If a hole slips through, the cut is refused, or no mesh of the pieces is given out ([cut-from.md](algorithms/cut-from.md)). A search for cuts takes about half as long now on pipes with nozzles: 13 s became 5 s for the slowest one.
144. **A tee of equal pipes is cut in two pieces, and no longer in three.** The planes of both edges work as well, with a scaled Jacobian of 0.49 in place of 0.48, but fewer pieces win by 141.
145. **Which side of a wall is meshed first follows from the corners on both sides, but only if the first choice isn't mapped.** A mapped face has even rows, and half a leaning tee got five times as many elements when its other side came first. To count cells by the mean of both angles would be better still, and needs a mesher that can be told how many
     cells meet at a corner.
146. **Of the lines across a wall, only those at corners have a rule of their own.** At first each vertex had, and one on a straight side near a corner found its place around that corner, so the lines crossed and the cut was refused. A vertex where a row goes straight on now takes the place that the surface has there anyway.
     For the same reason the direction in which two closed rows run is a sum over six places, since a corner near one place says nothing.
147. **Cuts across a wall are tested with outlines drawn by chance.** The shapes that we thought of all passed, and then 22 of 199 models of ABC stopped the program, where lines across a wall with open ends would have crossed. At first none of the 120 outlines was cut. Lines were refused at corners because they lean there, though a
     square in a square leans by 45 degrees, and at short sides because the surface went on too far past them. Now 121 of 200 are. The others have corners with nothing across from them.
148. **What is welded on a wall leaves its outline on the wall's other side too, in place of cuts through the wall.** A rib on a base plate on a shell took 14 pieces with an element at 0.24, and takes 3 at 0.69 now. The lines change no shape, and other solids that share the face get them as well
     ([across.md](algorithms/across.md)). The lines are drawn after each cut that the search tries, and not only at its end. Otherwise a cut along a shell counts as worth nothing, since the shell can't be swept yet.
149. **A piece with lines from the other side has to be less strained than others, and the search is done twice where that isn't enough.** With the same bound as for cuts, two of 45 vessel parts lost more than half of their quality, since their pieces leaned as far as is allowed. Where the
     first search leaves something over, a second one without lines until its end says whether cuts do better.
150. **A line that leaves a corner of less than 30 degrees isn't drawn.** Lines of a lug and of its pad crossed at 7 degrees on a vessel part, and its worst element went from 0.62 to 0.12. Outlines at 40 degrees are drawn.
151. **Lines follow the walls beside them, and less so the further away they are.** At first a line was put at the nearest places of the other side. The outline of a nozzle that leans by 30 degrees then came within 0.1 of its bore, where its wall is 3. If all lines follow the edges in full, nozzles that are square to a round
     shell lose: 0.57 in place of 0.66 for three in a row. So no move at all has a share that grows with the distance ([across.md](algorithms/across.md)).
152. **The strain of a sweep also compares lines inside its ends, with a limit of 5.** Before, only its sides were compared, so an outline that nearly touches a bore at one end was as good as any other. With the limit of 2.2 that sides have, a plate of the ABC collection lost its hexahedra, though they had a
     scaled Jacobian of 0.70 at least: a line on it is 1.3 from a countersunk hole above and 5.2 below. In 25 trial meshes, elements were good up to 4 times and some folded from 7 times on ([sweep.md](algorithms/sweep.md)).
153. **The planner takes solids together if lines on one spoil the other.** It cut one solid after the other and looked only at that one. With lines, a plate between two blocks could be swept, but the blocks couldn't any more, as the lines had divided the faces that they share with it, and
     in second order all three got tetrahedra. Now the blocks join the search for the plate. Four blocks on each other, each smaller than the one below, get 432 hexahedra in this way, where they had 3,133 tetrahedra. The planner also looks for cuts where a sweep would lean too much, and
     not only where there is none. Before, such solids got tetrahedra without a search. In second order cuts that leave one piece
     which would lean too much are not taken, as all pieces would get tetrahedra then, and more of them: a round part of the corpus had 19,825 in place of 13,623.
154. **Cells that are folded are laid out anew by means of neighbours, and the way they were found first is kept wherever it works.** Tutte's theorem holds for flat convex faces only, so the new layout has to be better to be taken. It ignores sizes, and a source with fine places would lose them, so it isn't the first
     choice. An ABC model that was lost through larger pieces meshes again by this, and so does a long bar with two flat sides.
155. **A side of a sweep whose edges go straight on at a corner is refused.** Larger pieces brought such sides: a strip beside the source and the source itself in one plane. An element there has 180 degrees, whatever is done inside. The search then knows that it has to cut on. The angle is
     measured across one element: between edges alone, two ABC models that had meshed with elements of 170 degrees were refused, or searched for two minutes. For a while a wide corner also counted as strain. That changed nothing but the time, as the ends lean against the sides there anyway.
156. **What the search keeps is checked to the last bit before it is used again.** To know a piece by the cuts that led to it is right only if everything that is done to a piece is in that name. Lines from one solid on another one's faces once weren't, and an edge can come to be the same line with another range, which changes the last digit of what follows. The check costs little, and a miss costs only time. With it a slow search takes
     21 s, where it took 46 s, and 25 s before outlines were carried through walls.
157. **What a layer costs between two steps is how much it rises on the way to what is in front of it.** The strain took the angle with the nearest side, wherever that was. From the far side of a hole that was another hole behind it, so a plate with two countersunk holes next to each other had a strain of 3.6 and more, and was
     cut or got tetrahedra. On a long bar, the way to a hole goes along the side for the most part, which counted as a lean of 89 degrees. The nearest place is also looked for between the samples now, since 8 on an edge of 480 were too few. Each of these has a solid in `decompose_test` whose strain is worked out by hand.
158. **An outline within a side is fitted into the net of rows and columns, and the solid isn't cut around it.** A cut along a boss through a flange with bolt holes leaves pieces that meet other cuts, and commercial programs ask the user for just that. So the side is meshed as if nothing stood
     on it, a block of cells takes the shape of the outline, and a cap of elements under it lets three cells meet where a round outline would make one flat. Shepherd and Mitchell's Graft Tool (1999) does it like this. Their paper traces the outline over the net. A block chosen as a whole by its
     number of sides needs no repair of a traced path, and all its numbers are known before anything is meshed ([graft.md](algorithms/graft.md)).
159. **Solids are swept past outlines only where there is no other way.** So what could be swept before is swept as it was. The strain of outlines comes from 366 trial meshes. At first it had a third part, for gaps to an edge, and wanted more segments there. Trials with gaps down to 0.01 showed that
     neither helps once nodes on both sides of the gap are across from each other, and the rule for more segments was taken out again.
160. **The layers of a cap share the depth that is left, and a wall with an outline on each side needs three elements through it if the numbers of layers differ.** With layers of one size, those under a thick pipe were pressed together at the bottom, with a scaled Jacobian of 0.03 where it is 0.26 now.
     Between a pipe outside and a bar inside with one or two elements through the wall, no cap closes, and `outline-without-room` says how many are needed. The engine doesn't take three by itself, as layers are the user's choice.
161. **Corners of an outline may face a place where the next outline goes on smoothly.** A round hole in a square pipe has no vertices, so the ring between them can't be swept until some are put in, across from the corners. The search for cuts does that, as for other vertices that are missing (148).
     At first it also did for rings that no outline goes through, such as the print of a nozzle on a shell. Nothing came of these vertices, but two vessel parts took three times as long to cut.
162. **Before the search for cuts, only the solids that it is asked about get their faces merged.** The planner cuts one solid after the other, and each search first made one face of parts that lie on one surface, everywhere. Layers draw the foot of a boss on the other side of its plate too, and that line was gone again once the next solid was cut.
     Two of 96 ABC models with several bodies got tetrahedra for that, and tried again and again. `00003729` has 16,615 hexahedra and wedges now, where it had 82,068 elements, nearly all of them tetrahedra.
163. **Solids that turn around an axis get a core along it.** With material on the axis they can't be swept around it, and with a groove or a round pit not along it either. The core is half as wide as the narrowest thing around the axis, so that it meets a ball at 60 degrees.
     Where all of a solid turns around the axis, this is tried first, since the search for other cuts takes two to ten times as long there and comes to the same end or to none. A first version did it for everything that is turned. Then an older test noticed that a tube with a groove got halves with a free mesh on their
     section, where cuts square to the wall give right angles everywhere. A thin head on a skirt got 76,864 elements in place of 7,401, and pins on a plate were quartered. So rings, thin walls, and what is only a part of a solid are left to the other cuts, and get a core if those don't do it.
     One cut goes before a core if its pieces lean far less. The base of `00015634` of ABC got halves otherwise, and the shaft on it, which shares their faces, lost its hexahedra.
     Among the last resorts it is the last: with cores before lines across from others, `manifold` lost its hexahedra with the planner, whose searches are short.
164. **Sweeps around an axis may have layers that are 30 times as thick outside as inside**, where others count as poor above 5. The elements get narrow towards the axis, but nothing leans. A strain of 1 is where it was in all other ways.
165. **Around an axis elements may be four times as long as the sizes around them say.** With a groove of 0.4 mm on a shaft of 25 mm there would be 500 of them around it otherwise. Beside the groove they get a ratio of four, which is far from what solvers mind.
166. **Sizes grow inwards from a boundary that is three times finer than wanted, along half of it or more.** A first version did so where any segment was fine. Then faces with one small feature got up to five times as many cells, and worse ones, as sizes are small beside such a feature anyway.
167. **A ball is seen from the axis of the edges, also if a face has only one loop.** The reader turns the ball's own poles away from edges, so they may lie within the face. Half of the bottom of a round pit then had four times as many cells in a moved copy as in the drawn one, which a test with copies found.
     In the same way, a face that has both poles of its ball, as a ball on a neck, goes all around it, though its loop doesn't.
168. **The ends and the sides of a sweep are compared by their holes, and not only by their outlines.** An outline says nothing about a hole that a face goes around, like the surface of a ring with a small disk cut out of it. No older mesh was wrong for that, since a second fault hid
     it: the extent of such a face was too small. With that mended, a ring with almost no hole was swept from a disk on it to another one, and only the checker noticed. The number that is compared is Euler's: 1 for a disk and 0 for a ring, whatever they are made of.
169. **An end that is as steep as the sides is doubted, however long the body is.** Long bodies were taken to be good without a look at their ends, since their layers can turn on the way. A shaft that is drilled at its centres was swept lengthwise then, with the walls of the small bores as a part
     of its ends. It had a scaled Jacobian of 0.12 or was refused, depending on the size. The limit of 80 degrees comes from trial meshes of 22 shafts with conical holes. Now the search looks for a cut, and finds the one from bore to bore: 0.45 to 0.67 in all six sizes that were tried. A first version
     refused such sweeps. But `00026768` of ABC has one that no cut takes away, and it lost its hexahedra. With the doubt it gets other cuts, 1,204 elements for 1,860 before, and 0.32 for 0.09. Where the planner chooses, such a sweep is measured (170).
170. **The planner measures hexahedra where it doubts them.** It took tetrahedra for every solid whose sweeps lean by more than a limit that was set to be safe. Of 211 solids of the collection that `cut corners` fills with hexahedra, 14 got 3 to 670 times as many tetrahedra in that way, and nearly
     all of these had a worse element among them than the hexahedra had. A looser limit would let bad elements pass elsewhere, and a better forecast would still be one. Meshing such a part takes a second, so the elements themselves decide. A scaled Jacobian of 0.2 is what our tetrahedra
     of the same parts have at worst. Where only the number of elements had spoken against cuts, a poor measurement brings them back: the pieces then have to be compared with the tetrahedra that the solid would get, and not with a sweep that it can't have.
171. **Planes between features are tried after a core too.** Both ways to cut were there, one after the other: planes that part what stands beside each other, and a core with halves for what turns around an axis. A wall socket with a blind bore and wings needs both, so `00008939` of ABC was refused, and so were
     two sockets of our own with fillets at the wings and holes in them (`socket_filleted`, `socket_with_plate`). The new step comes last, and only if a piece is still left that can't be swept. So nothing that could be cut before gets more pieces.
     It also ran where all could be swept but something badly, at first. Of our collection that changed only `socket_chamfered`, from 0.29 to 0.38 with more pieces, and it went out again: a search shouldn't go on to its last step for all that is only shaped badly.
172. **A body's sides have their layers at the same heights.** One that has no steps let each edge follow its own sizes, as it seemed to be free ([sweep.md](algorithms/sweep.md)). In a thin wall between two of its sides the elements then lean. The first side
     leads, or the first one with the most steps. A version where the one that wants the most layers leads changed 6 of 167 meshes, by 0.015 in the scaled Jacobian at most, and went out again.
173. **Around an axis, elements are only as long as a narrow strip beside them lets them be.** A limit of the strip's own width would be simpler, and so would taking all edges out of the rule that borders on such an end. Both were tried. With the second, a bottle had 16,652 elements in place of 5,488 and was
     no better, since both sides of its ends may be coarse together. With the first, a socket kept a corner of 0.22. Now the length across from an edge counts, and half of the way to it on top.
174. **Small cuts first, if the best first cuts lead nowhere.** The search takes the cut that leaves the least, and looks back only at the first one. On a valve body with three flanges all of its first choices end at pieces that nothing cuts, though a cut at any one of the flanges leads on. Now it also takes, again and again, the cut with
     the least new area for what it frees ([cut.md](algorithms/cut.md)). The area alone was tried as well: it needs nine cuts where three do, and leaves slivers of a smaller valve. Going back to the cut that made a piece which can't be swept, and taking the next best one there, helped none of four models of ABC in up to 29 tries, and went out again.
175. **A mistake in the softness of the relaxation is mended.** The progress of a round was measured against the round before, which had another softness, and the first one against infinity. So where a first round turned everything the right way up, the softness fell from 1 to 0 at once, and the work ended after 40 steps in all. Most
     meshes were good enough by then. A turned copy of a block with three circles on it wasn't: one corner stayed at 0.04 when a rule for the layers changed by a little (172), and the gate noticed. With the rule as published ([sweep.md](algorithms/sweep.md)) it gets 0.36. After the
     next step (176) neither the tests nor 120 meshes of our solids show the difference any more. The rule stays, since folds that are harder to open are what it was made for. It needs more rounds than 40 for some: up to 200 while something is turned over.
176. **The worst corners count the most when nodes inside are moved.** The sum over all corners was least with one of 0.18 in a ball on a rod, and moved between 0.17 and 0.21 with the number of steps. With what each corner counts taken to the powers 2, 4 and 8 in the end, it is 0.43. Of 56 meshes of our solids whose worst scaled Jacobian was below
     0.6, 8 got better by more than 0.02, most of them balls, capsules and rounded boxes by 0.1 to 0.2, and none got worse by that much. It takes a quarter more time for the elements. A power of 16 gave 0.01 more on average and took twice as much on top. Beginning at corners below 0.5 in place of 0.3 helped only one solid, wavy sheets, for half as much time again.
177. **Elements count between their corners too, where they are turned over there.** In `00002695` of ABC, layers lean until 4 hexahedra are turned over halfway along their edges with all corners right, and the checker refused the mesh. Counting these places in all elements would pull each
     of them towards a parallelepiped, whether it needs that or not. So it is done only for those that are turned over when all corners are right. The model meshes with 0.07 at worst, where it had 0.05.
178. **The search for cuts asks whether its pieces fit each other.** With small cuts (174), `00002695` of ABC got other pieces than before, each of which can be swept. But two of them wanted the corners of the face between them at different vertices, and the mesher refused it. Before that, 3 of 800 models ended so. Taking small cuts
     only after all other searches would have kept this model too, but a valve then takes two and a half times as long, and pieces from other cuts can disagree as well. So the end of a search is checked by what the mesher checks, and the search goes on if that fails.
179. **Nodes on faces and edges slide where elements are bad.** The worst elements of most sweeps were at the surface, where the nodes of one edge aren't across from those of the next one: at the foot of a branch that leans, or between a boss and the edge of its side. Shifting whole edges against each other, or
     stretching the places along one edge to fit the next, was planned first. That needs a rule for each kind of side, while the relaxation of nodes inside ([sweep.md](algorithms/sweep.md)) already knows what is wrong, and only has to be let loose on the surface.
180. **Places where an element folds between its corners count as they are.** For 177 what the determinant depends on halfway along an edge counted, by pairs of sides, which only holds for straight sides. In second order the folds are elsewhere. Now each such place counts by its own determinant, and nothing else of the element does.
181. **In second order neither kind of corner may get worse.** With only the directions at the ends of bent sides counting, straight ones got worse, and with both in one, layers in a thin curved wall folded. So the worst corner of each kind is kept apart, and a round has to leave both at least as good. Once the
     middles are chosen anew, all nodes go back if the worse of the two is lower than it was. To ask that of each kind there too threw a tee (`tee_one_outside`) from 0.35 back to 0.32 for a loss of 0.0003 in the other one.
182. **A side without a length has none to keep.** The wished lengths are those at the start. In a shaft with a hole in each end, both rims of the straight wall in the hole are at the same places halfway between the ends if the number of layers is even, so a length was 0, all sums were infinite, and nothing moved: sizes of 1/10 and 1/11 meshed
     and 1/12 didn't. Such a side now gets a hundredth of the longest one beside it. As a least length for all sides that would spoil thin walls: a ring that is 2,000 times as wide as it is thick at one place went from 0.33 to 0.19.
183. **Cuts straight down through a wall.** For a branch that leans, a cut from the edge outside to the one inside leans with it, in the wall of the pipe at the sharp side. Of 28 branches between 30 and 75 degrees and 0.5 to 1 times as wide as their pipe, some had no cuts, and others had inverted elements. Drawing the other edge
     straight below the first one, in the wall of either pipe, gives all of them cuts. The offset of an edge on the far side of a wall that isn't even has no formula, so the edge is a curve through 25 places on the face.
184. **The number of elements has a say between ends of the search**, if one of them has more pieces. It is only asked for there, since a plan takes about as long as many tries of a cut. The rule has to say the same of two ends in either order. At first only the one
     with more pieces could be turned down for its number, and which of two ends won depended on which came first.
185. **Where the strain leaves doubts, the search meshes what it ended with.** Weighing the strain of leaning layers and of sharp rims anew was tried in thought first: any weight that is right for one wide nozzle of the corpus is wrong for the other. The planner has measured its hexahedra since decision 170 for the same reason. This
     also replaces refusals by other cuts, where a mesh of the chosen ones can't be made.
186. **Nodes that slide may take a twentieth more of the volume away from a solid, and no more, unless next to nothing is lost.** The first version only looked at the shape of the elements. An egg of the collection then lacked 0.136% of its volume in second order, where sides of 30 degrees explain 0.13%, and a double cone twice as much as before, for which the planner took its hexahedra
     back. Now they slide only where the worst corner gets better by 0.01, which helps the cone, whose tips are sharp anyway, but not the egg. A limit for each side would hold back all of them on an even ring. One for each place, of a tenth, held back a tube sheet (0.55 for 0.67) and slots in rods, although a body
     that is mostly flat loses almost nothing there. One for each piece of a solid that was cut held back a boss near an edge (0.24 for 0.49), where one piece gained what the next one lost. So all sides of a solid with its pieces count, and below what equal arcs of 25 degrees lose in second order there is no limit. The egg's worst corner now has 0.57 for 0.50, and 0.60 without any limit.
     A side whose middle gave way ([curved-tets.md](algorithms/curved-tets.md)) loses as much of what a straight one loses. Without that, nodes slid far along two sharp tips (`cusps`), whose sides are straight, and the solid had 0.96% too much volume.
187. **Small determinants hold a round back.** With the worst corner alone the middle of an arc came close to the side across from it. The least determinant counts where it is below a tenth of an element's mean one, since a corner that gets better usually costs the middle a little, and at 0.2 a plate with a hole that leans
     lost its better corner (0.27 for 0.31) for 0.19 in place of 0.22. Dropping such a place as a whole was tried and is worse than halving its rounds: a pipe on a block has 0.43 now, where it had 0.36 before any sliding and 0.47 without this rule, with a determinant of 0.10 in place of 0.08.
188. **What can be swept as a whole isn't left to tetrahedra for a small piece.** `cut corners partly` took the end that leaves the least volume, and counted solids whose layers lean by more than is good without a doubt as left. With the new cuts for branches the planner so left 0.8% of a tee
     (`tee_one_bore`) to tetrahedra, with 4,606 elements and a worst corner of 0.05, where a cut that leans 1.04 times as far makes 828 hexahedra and wedges with 0.29. The planner measures such hexahedra anyway (170).
189. **Four starts for the rows on a source, and the elements decide.** While the search for cuts was made faster, the crossing of two surfaces changed in its last digits, and a shell with two nozzles (`nozzles_near`) went from 0.67 to 0.59 in its worst corner: the rows on its source met in another way. So the number that
     one start gives is luck. Choosing by the cells on the source, or on all faces that get them, was tried first. It took the wrong one of ten for that shell (0.63 with 0.75 on the source, for 0.67 with 0.50 there), and made a pipe with holes worse (0.56 for 0.66). Filling the whole model again costs time, but takes a
     fifth of a second for 4,600 elements, and mostly the threads do it at once. The second start is asked alone, since it tells for half of the solids that all others are in vain. One that gives more than a tenth more elements isn't taken: a boss like an L got 1,181 in place of 941 for a corner of 0.50 in place of 0.48.
190. **The search tries many cuts at once, and nothing depends on who is first.** All starts of a lot are cut and measured by the threads, and one thread then keeps the results in the order of the starts, as if they had come one after the other. Lots of 32 are large enough for four threads and small enough that little is wasted
     where the work that is allowed runs out in the middle of one.
191. **Corners come first, but not at any price in determinants.** Whether nodes that slid stay there, and which start of the rows is best, was decided by the worst corner alone, as long as no determinant fell below a tenth. The search's new crossings moved the nodes of a pulley in their last digits, and the sliding ended elsewhere:
     a corner of 0.44 for 0.42, and a least determinant of 0.47 for 0.59. A test wants 0.56 there. Now the third power of the corner times the determinant has to keep 95%. With the square a rod with a leaning hole would have kept a corner of 0.36, where 0.51 is to be had for a determinant of 0.18 in place of 0.36. A corner is what
     solvers warn of first, so it weighs more.
192. **Halves that are swept past each other in different ways stay refused.** Giving each piece all of its ways and choosing those that agree was built and taken out again: it changed nothing on any solid. Of the three models of ABC with that refusal one is a gearbox in 41 pieces, and two are blocks with all edges rounded, whose halves can be swept in one way each. The
     corners of the face between them are at the one end of its roundings for the one half and at the other end for the other. What they need is a corner in the middle of a rounding, which splits the rounding's face, and that isn't built.
193. **A ring is halved also where its edges go around it in arcs, and whatever its section is.** O-rings come from CAD programs in an inner and an outer face, with the highest and the lowest circle in two arcs each, and the section as a rational spline. The plane through the axis was only offered where all edges close, and only for
     cylinders, cones, balls and tori.
194. **A narrow corner is carried across where the solid beside already makes it.** No line was drawn that gives a face a corner below 30 degrees, since a search has other ways then. Where the neighbour's outline ends in a corner of the solid at such an angle there is no other way, and the solid was refused. Now the line may be as narrow as the
     one that it comes from, and such corners count as strain, 30 degrees over the corner, which nothing had looked at before. Only corners at lines that the engine
     drew count: those that the part or its neighbours have themselves are there whatever is cut. When they counted too, the search went astray on `00029169` of ABC and refused it, and the planner took tetrahedra for two models that it had meshed with hexahedra. A sweep with a strain above 1 that lacks nothing more is taken only in a last
     round, where the search came to no end without it. Taken at once, it led a valve with bolts to 7 pieces in place of 4, and a plate with a flare to 6,544 elements in place of less than 2,800.
     That round has as much work as the first ones, so it only runs if they left a solid as it was because of such a lean. Otherwise it doubled the time of every refusal.
195. **Solids that share no face have a search each.** All solids of a `cut corners` line had one search and shared its work. On two wheels of ABC (`00026262`) the first one took nearly all of it, and the second was cut with what was left, along a wall of 0.19 mm: about 386,000 elements in place of 25,000.
     Whether that happened had depended on the last digits of areas. Each group of joined solids now has the work of a whole search. Models with many solids that can't be cut may take longer until they are refused.
     One model had only been cut thanks to the shared search (`00008601`, six solids that touch nowhere): the other solids had changed which end was the best one, and the search went on from layers of the whole. So it does that by itself now, as the very last try. Tried any earlier, it gave a hexagonal boss
     1,348 elements in place of 501, with a worst corner of 0.58 in place of 0.63.
196. **Blocks at corners come last, and where a corner is round they compete.** A tetrahedron, an octahedron and an eighth of a ball are stacks in no direction, so no cut by a surface through an inner corner helps. Midpoint subdivision always works where three sides meet at each corner, but it makes four blocks of what is often a wedge that
     could be swept, and its lines go on into everything beside it. So it is tried where no cut helped any more. One exception: a block with three rounded edges that meet in a part of a ball could be swept, with a layer around the round end. Its worst corner was 0.24 in first order and 0.01 in second, and the strain, which only knows how
     layers lean, saw nothing wrong. With planes beside the small face at the corner and blocks within them it is 0.74 in both, with 505 elements in place of 476. So wherever a model has such faces, that end of the search is meshed too, and the better one is taken.
     The same holds for two roundings that meet in an edge, above a sharp edge of the block: 0.22 and 0.08 with the layer, 0.52 with blocks. A face with three edges counts as such a corner only if it is small beside the flat faces around it.
     Each of an octahedron's faces has three edges as well, and 24 planes beside them kept the search busy for minutes.
197. **Corners with four sides are parted, not given pyramids.** Subdivision into hexahedra needs three sides at a corner. A plane through two opposite edges makes that of a corner with four, and which of the two planes is better depends on the shape, so both are tried. Both at once was built and taken out again: twice as many blocks, and a worst corner of 0.576 in place of 0.570 where two round bars cross. Corners with five sides, as an icosahedron has, stay refused: a
     cut there leaves four on one side, and the pieces would soon be narrower than what the elements may be.
