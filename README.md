# meshR

A geometry pre-processing and finite-element meshing engine in [Rattle](https://github.com/anthropics/rattle), written from first principles.

It is being built in phases. [STATUS.md](STATUS.md) says what works today, [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) how it is put together, and [CLAUDE.md](CLAUDE.md) how to build and test it.

Today it reads STEP files and makes meshes of first or second order for Abaqus, CalculiX and VTK: tetrahedra in solids, hexahedra in solids that it can cut into stacks of layers, shells on the middles of thin walls, and beams along the members of a frame. It runs on x86-64 Linux.

```
tools/setup.sh                    # the toolchain, once
tools/rt build meshr
build/meshr inspect vessel.stp    # what is in the file, and what is wrong with it
build/meshr mesh vessel.job       # writes a mesh that the checker accepted, or says why not and where
```

[docs/FORMAT.md](docs/FORMAT.md) describes the job file.
