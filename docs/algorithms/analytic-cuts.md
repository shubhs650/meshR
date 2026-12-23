# Holes and nozzles in the analytic backend

Code: `crates/geom_analytic/src/cuts.rs` and `Curve::Saddle` in `curve.rs`. Test: `tests/geometry_test.rs`.

## The curve where a nozzle meets a shell

Take the nozzle's axis as z, the shell's as y, and let them pass each other at a distance e along x. The nozzle has radius r
and the shell R. At the angle t around the nozzle, the point is (r cos t, r sin t, z) with

    w = e + r cos t,    z² + w² = R².

Differentiating that equation once and twice gives z' and z'' without a fraction that could cancel. While |e| + r < R, z
stays positive and the curve is smooth. It turns steep as |e| + r nears R, so a nozzle may use at most 0.95 of the shell's
inner radius (`nozzle-too-wide`). A tee with equal bores, whose curve has a crease, is refused by the same name.

The nearest point on the curve starts from 48 equal steps. From each local minimum among them, Newton's method runs on the
slope of the squared distance, and falls back to halving where a step would leave the piece.

## Volumes, areas and lengths

In strips across the nozzle, with y = r cos t, each integral is over a full turn of a smooth function of t:

| Quantity | Integrand over t from 0 to 2 pi |
|---|---|
| Volume within the nozzle, from the shell's surface to the nozzle's end L | r² sin² t (L - z(t)) |
| Hole in the shell's surface | r² sin² t R / z(t) |
| Side of the nozzle | r (L - z(t)) |
| Length of the curve | size of the first derivative |

Equal steps converge faster than any power of their number for smooth periodic functions, here at a rate that depends on how
close |e| + r is to R. The number doubles until the change is within rounding, and that change plus rounding is the stated
error. With the limit of 0.95, a few hundred steps do.

The test integrates again in other variables, with nothing but `classify`: volumes agree to 2e-15 and holes to rounding.

## Whether a cut is clear of all else

A hole's cylinder, made longer by its radius at both ends, or a nozzle's, made longer at its free end, must not touch any face
of the part but the two that it cuts. Each other face is halved in its parameters. A piece is settled if the cylinder is
further from its middle than any point of the piece, or if the piece isn't on the part's boundary by the same measure. After
48 halvings the cut is refused as `not-within`. So a cut that touches is always refused, and one that is clear by more than
about 1e-7 of a face's size is always accepted. The loops of the two cut faces need no check of their own, since each edge
belongs to another face as well. Since nothing crosses the cylinder's side, a single point of it tells whether there is
material around a hole, and none around a nozzle outside of the wall.

A cut that opens a cavity joins two shells into one.

## What it doesn't do

Nozzles on cones, heads or flat ends, nozzles with a projection to the inside, pads and weld fillets. Holes that end within
the material.

## Sources

The formulas are derived above. The convergence of equal steps for periodic functions: L. N. Trefethen and J. A. C.
Weideman, "The Exponentially Convergent Trapezoidal Rule", SIAM Review 56(3), 385, 2014,
[doi:10.1137/140973670](https://epubs.siam.org/doi/10.1137/140973670). The record was looked up, and the paper not read again.
