# The floating-point filter of `in_sphere`

Code: `crates/exact/src/filter.rt`. Proof: `crates/exact/proofs/` (`Near`, `Whole`, `Rows`, `Certain`, `Filter`).

## Method

`in_sphere` first evaluates its determinant in `f64`, with the same formula as the exact code, and bounds the
rounding error. If the value is further from 0 than the bound, its sign is the answer. Otherwise the exact
integer code decides, so the filter can cost time but can't change an answer. This is a semi-static filter: the
bound is a constant, worked out by hand, times a scale computed from the coordinates of the call.

The rows are the differences a-e, b-e, c-e and d-e, integers of at most 2^41 in size. An `f64` holds each of
them exactly, so all error comes from the arithmetic after the subtraction.

- X = |ax| + |bx| + |cx| + |dx| + 1, and Y and Z likewise. M = X + Y + Z. All are integers below 2^46.
- S = M^2 * (Z * (X * Y)) bounds the size of one square times one product of three coordinates.
- The answer is certain if |value| > 9 * 2^-46 * S, all computed in `f64`.

A sum bounds the coordinates less tightly than their maximum would. It needs no branches, which measured faster.

## The error bound

Let u = 2^-53. Each operation returns the exact result r of its operands with an error of at most u * |r|, plus a
tiny term for underflow. Say that a float is (g, k)-near an exact value x on a scale s if |x| <= g * s and the
float differs from x by at most k * u * s. Then, with s >= 1:

- An integer of at most 53 bits, of size at most s, is (1, 0)-near itself.
- A sum or difference of (g, k) and (h, l) on one scale is (g + h, k + l + g + h + 1)-near.
- A product of (g, k) on s and (h, l) on t is (g * h, k * h + g * l + g * h + 1)-near on s * t.

The "+ 1" pays for underflow and for the terms in u^2. For that, the counts must stay far below 2^53.

| Value | Scale | g | k |
|---|---|---|---|
| a coordinate | X, Y, Z or M | 1 | 0 |
| product of two coordinates | X * Y | 1 | 2 |
| `cross`, a 2x2 determinant | X * Y | 2 | 7 |
| coordinate times `cross` | Z * X * Y | 2 | 10 |
| two of these, then all three (`joined`) | Z * X * Y | 4, 6 | 25, 42 |
| one square, two, then all three (`square`) | M^2 | 1, 2, 3 | 2, 7, 13 |
| `square` times `joined` | S | 18 | 223 |
| two, three, then all four terms | S | 36, 54, 72 | 483, 761, 1057 |
| the computed scale itself | S | 1 | 8 |

So the value is off by at most 1057 u * S. The constant 9 * 2^-46 is 1152 u. The difference pays for the
rounding of the scale (8 units) and of its product with the constant.

S is at least 1 and at most 2^230, so no step overflows, and no result is infinite or a NaN. If one ever were a
NaN, both comparisons would be false and the exact code would decide.

## What is proved

The contract of `in_sphere` is the one it had without the filter: the result is the sign of the integer
determinant of `specs/Tests.antt`. The table above is not trusted, because the proof checks each of its numbers.
The build refuses the constant 8 * 2^-46, though it has not been shown that this one would give a wrong sign.

`proofs/Meaning.antt` shows that the determinant means what its name says. If a, b, c and d lie on a sphere with
centre o (any rational point) and squared radius r, then it equals orient(a, b, c, d) * (r - |e - o|^2).

## Where it doesn't help

- Five points exactly on one sphere always fall back. So do nearly all sets that were rounded to the grid from a
  sphere as large as the grid: the determinant is then smaller than the error bound.
- Flat sets of points have a small volume beside X * Y * Z only if they are flat in a slanted plane. A thin wall
  along an axis has a small X, Y or Z, so its bound shrinks with it.
- `orient` has no filter. Its exact form in `i128` takes 8 ns in a release build, and the filtered one took 13 to
  15 ns.

Fallback rates and times for 1,000,000 sets of five points, in a release build. "Size" is that of the cluster,
which sits at a corner of the grid. "Slab" is 1000 times thinner in z.

| Size | Points | Fallback | Filtered | Exact |
|---|---|---|---|---|
| 2^40 | random | 0% | 30 ns | 70 ns |
| 2^40 | rounded from one sphere | 100% | 81 ns | 68 ns |
| 2^40 | slab | 0% | 29 ns | 69 ns |
| 2^30 | random | 0% | 29 ns | 69 ns |
| 2^30 | rounded from one sphere | 15.6% | 38 ns | 69 ns |
| 2^20 | rounded from one sphere | 0.015% | 30 ns | 70 ns |
| 2^10 | random | 0% | 30 ns | 70 ns |
| 2^10 | slab | 1.25% | 30 ns | 70 ns |

`programs/exact_timing.rs` repeats the timing for random points. The rates came from a scratch program.

## Sources

- J. R. Shewchuk, "Adaptive Precision Floating-Point Arithmetic and Fast Robust Geometric Predicates", Discrete &
  Computational Geometry 18 (1997), 305-363: error bounds in units of the last place for these determinants.
- O. Devillers and S. Pion, "Efficient Exact Geometric Predicates for Delaunay Triangulations", ALENEX 2003:
  semi-static filters, whose bound is a constant times a scale taken from the coordinates.
- S. Fortune and C. J. Van Wyk, "Efficient Exact Arithmetic for Computational Geometry", SoCG 1993: deciding by
  floating point first, and by exact integers only where that is uncertain.
- N. J. Higham, "Accuracy and Stability of Numerical Algorithms", 2nd edition, SIAM 2002: the model of rounding.

The counting of units and the proof are our own.
