//! Curves and surfaces from their entities

use std::cmp::Ordering;
use std::f64::consts::TAU;

use fault::Fault;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_model::{around, diagonal};
use geom_shape::{Basic, Curve, Kind, Piece, Place, SplineCurve, SplineSurface, Surface, Turned, kept};
use step_file::{Entity, File, Value};

use crate::entities::{Part, content, expect, get, not_supported, part, reference};

/// Reads the shapes of one body. All lengths are scaled and all placements are applied.
pub(crate) struct Shapes<'a> {
    pub file: &'a File,
    /// Of the file's unit of length
    pub size: f64,
    pub radians: f64,
    pub place: Place,
    /// A jump in a curve that is no larger than this may be closed.
    pub uncertainty: f64,
}

/// A curve, the part of it that is meant, if the file says so, and whether it is to be run through backwards
pub(crate) struct Traced {
    pub curve: Curve,
    pub ends: Option<[f64; 2]>,
    pub is_reversed: bool,
}

/// A surface that isn't fitted to its face yet
pub(crate) enum Raw {
    Basic(Basic),
    Spline(SplineSurface),
    Turned { place: Place, curve: Curve, range: [f64; 2] },
    Swept { curve: Curve, direction: Vector, range: [f64; 2] },
    /// Another one, moved along its own normal by a distance
    Raised { base: Box<Raw>, by: f64 },
}

/// Where a curve is on a surface that turns an ellipse: the angle of the turn, and that on the ellipse
pub(crate) enum Drawn {
    /// It starts or ends here.
    End([f64; 2]),
    /// It is straight, through a place in a direction.
    Along([f64; 2], [f64; 2]),
}

/// The names of B-spline curves
const CURVES: [&str; 5] = ["B_SPLINE_CURVE", "UNIFORM_CURVE", "QUASI_UNIFORM_CURVE", "BEZIER_CURVE", "B_SPLINE_CURVE_WITH_KNOTS"];

impl Shapes<'_> {
    pub fn point(&self, id: u64) -> Result<Vector, Fault> {
        Ok(self.place.point(self.local_point(id)?))
    }

    fn local_point(&self, id: u64) -> Result<Vector, Fault> {
        let point = expect(self.file, id, "CARTESIAN_POINT")?;
        let at = point.reals(1)?;
        match at[..] {
            [x, y, z] => Ok([x, y, z].map(|value| value * self.size)),
            _ => Err(content(point.entity, String::from("a point in space has three coordinates"))),
        }
    }

    pub fn vertex(&self, id: u64) -> Result<Vector, Fault> {
        self.point(expect(self.file, id, "VERTEX_POINT")?.reference(1)?)
    }

    /// Of length 1
    fn direction(&self, id: u64) -> Result<Vector, Fault> {
        let direction = expect(self.file, id, "DIRECTION")?;
        match direction.reals(1)?[..] {
            [x, y, z] => unit([x, y, z]).map(|way| self.place.direction(way)),
            _ => None,
        }
        .ok_or_else(|| content(direction.entity, String::from("it is no direction in space")))
    }

    fn vector(&self, id: u64) -> Result<Vector, Fault> {
        let vector = expect(self.file, id, "VECTOR")?;
        let size = vector.real(2)? * self.size;
        if !(size > 0.0) {
            return Err(content(vector.entity, String::from("its length isn't positive")));
        }
        Ok(scale(self.direction(vector.reference(1)?)?, size))
    }

    /// Of an `AXIS2_PLACEMENT_3D` or an `AXIS1_PLACEMENT`
    pub fn placement(&self, id: u64) -> Result<Place, Fault> {
        let entity = get(self.file, id)?;
        let Some(placement) = part(entity, &["AXIS2_PLACEMENT_3D", "AXIS1_PLACEMENT"]) else {
            return Err(content(entity, format!("a {} is no placement in space", entity.parts[0].name)));
        };
        let origin = self.point(placement.reference(1)?)?;
        let way = |place: usize| if placement.is_missing(place) { Ok(None) } else { self.direction(placement.reference(place)?).map(Some) };
        let z = way(2)?.unwrap_or(self.place.z);
        let x = way(3)?.unwrap_or(self.place.x);
        // Any axis across z will do if x is along it, and the standard names these.
        let others = [x, self.place.x, self.place.y];
        others.iter().find_map(|&x| Place::along(origin, z, x).filter(|_| length(cross(x, z)) > 1e-9)).ok_or_else(|| {
            content(entity, String::from("its axes don't span space"))
        })
    }

    pub fn curve(&self, id: u64) -> Result<Traced, Fault> {
        self.curve_at(id, 0)
    }

    fn curve_at(&self, id: u64, depth: u32) -> Result<Traced, Fault> {
        let entity = get(self.file, id)?;
        if depth > 8 {
            return Err(content(entity, String::from("curves refer to each other without an end")));
        }
        let whole = |curve: Curve| Traced { curve, ends: None, is_reversed: false };
        if let Some(spline) = self.spline_curve(entity)? {
            // A straight one with two points is a line that ends, with the same parameter.
            let [low, high] = spline.range();
            if let Some([start, end]) = spline.straight() {
                let direction = scale(sub(end, start), 1.0 / (high - low));
                let line = Curve::Line { start: sub(start, scale(direction, low)), direction };
                return Ok(Traced { ends: Some([low, high]), ..whole(line) });
            }
            return Ok(whole(Curve::Spline(spline)));
        }
        let only = Part::of(entity)?;
        match only.name {
            "LINE" => Ok(whole(Curve::Line { start: self.point(only.reference(1)?)?, direction: self.vector(only.reference(2)?)? })),
            "CIRCLE" => {
                let radius = self.radius(&only, 2)?;
                Ok(whole(Curve::Ellipse { place: self.placement(only.reference(1)?)?, radii: [radius; 2] }))
            }
            "ELLIPSE" | "HYPERBOLA" => {
                let (place, radii) = (self.placement(only.reference(1)?)?, [self.radius(&only, 2)?, self.radius(&only, 3)?]);
                Ok(whole(if only.name == "ELLIPSE" { Curve::Ellipse { place, radii } } else { Curve::Hyperbola { place, radii } }))
            }
            "PARABOLA" => Ok(whole(Curve::Parabola { place: self.placement(only.reference(1)?)?, focal: self.radius(&only, 2)? })),
            "POLYLINE" => {
                let points: Result<Vec<Vector>, Fault> = only.references(1)?.into_iter().map(|id| self.point(id)).collect();
                let mut points = points?;
                points.dedup();
                let spline = SplineCurve::through(&points).ok_or_else(|| content(entity, String::from("it needs two points")))?;
                Ok(whole(Curve::Spline(spline)))
            }
            "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" => self.curve_at(only.reference(1)?, depth + 1),
            "TRIMMED_CURVE" => {
                let mut basis = self.curve_at(only.reference(1)?, depth + 1)?;
                if basis.is_reversed {
                    return Err(not_supported(entity, "a part of a part of a curve"));
                }
                let is_forward = only.flag(4)?;
                let [from, to] = [self.trim(&only, 2, &basis.curve)?, self.trim(&only, 3, &basis.curve)?];
                let [mut low, high] = if is_forward { [from, to] } else { [to, from] };
                if let Curve::Ellipse { .. } = basis.curve {
                    // One turn at the most, and a whole one if both are the same place
                    let part = (high - low).rem_euclid(TAU);
                    low = high - if part < 1e-9 { TAU } else { part };
                } else if low >= high {
                    let [start, end] = basis.curve.range();
                    return Err(content(entity, format!("it runs from {} to {} within {} to {}", from, to, start, end)));
                }
                basis.ends = Some([low, high]);
                basis.is_reversed = !is_forward;
                Ok(basis)
            }
            "COMPOSITE_CURVE" => {
                let mut pieces = Vec::new();
                for id in only.references(1)? {
                    let segment = expect(self.file, id, "COMPOSITE_CURVE_SEGMENT")?;
                    let Traced { curve, ends, is_reversed } = self.curve_at(segment.reference(2)?, depth + 1)?;
                    let [low, high] = ends.unwrap_or(curve.range());
                    if !(low.is_finite() && high.is_finite()) {
                        return Err(content(segment.entity, String::from("its curve has no ends")));
                    }
                    let ends = if segment.flag(1)? != is_reversed { [low, high] } else { [high, low] };
                    pieces.push(Piece { curve, ends });
                }
                let reach = |piece: &Piece, end: usize| piece.curve.at(piece.ends[end]).point;
                for pair in pieces.windows(2) {
                    let gap = distance(reach(&pair[0], 1), reach(&pair[1], 0));
                    if gap > 1e-3 * distance(reach(&pair[0], 0), reach(&pair[0], 1)) {
                        return Err(content(entity, format!("its pieces are {:e} apart", gap)));
                    }
                }
                if pieces.is_empty() {
                    return Err(content(entity, String::from("it has no pieces")));
                }
                Ok(whole(Curve::Chain(pieces)))
            }
            name => Err(not_supported(entity, &format!("a curve of the kind {}", name))),
        }
    }

    fn radius(&self, part: &Part, place: usize) -> Result<f64, Fault> {
        let radius = part.real(place)? * self.size;
        if radius > 0.0 { Ok(radius) } else { Err(content(part.entity, String::from("a radius isn't positive"))) }
    }

    /// The parameter where a trimmed curve starts or ends. The file gives it, a point, or both, and the point is the safer one.
    fn trim(&self, trimmed: &Part, place: usize, curve: &Curve) -> Result<f64, Fault> {
        let values = trimmed.list(place)?;
        let is_by_parameter = matches!(trimmed.value(5), Ok(Value::Name(name)) if name == "PARAMETER");
        let parameter = values.iter().find_map(|value| match value {
            Value::Typed(part) if part.name == "PARAMETER_VALUE" => part.values.first().and_then(crate::entities::real),
            _ => None,
        });
        let point = values.iter().find_map(reference);
        match (parameter, point) {
            (Some(t), None) => Ok(self.from_file(curve, t)),
            (Some(t), Some(_)) if is_by_parameter => Ok(self.from_file(curve, t)),
            (_, Some(point)) => {
                let point = self.point(point)?;
                Ok(match curve {
                    Curve::Line { start, direction } => dot(sub(point, *start), *direction) / dot(*direction, *direction),
                    Curve::Hyperbola { .. } | Curve::Parabola { .. } => {
                        return Err(not_supported(trimmed.entity, "a parabola or hyperbola that is cut at points"));
                    }
                    _ => geom_shape::Path::new(curve.clone(), curve.range(), false).project(point).t,
                })
            }
            _ => Err(content(trimmed.entity, String::from("it doesn't say where it is cut"))),
        }
    }

    /// An angle is in the file's unit. Our other parameters are those of the standard.
    fn from_file(&self, curve: &Curve, t: f64) -> f64 {
        if let Curve::Ellipse { .. } = curve { t * self.radians } else { t }
    }

    /// How a file draws a curve in the coordinates of a surface that turns an ellipse, in radians. Nothing, if it doesn't, or in a way that isn't known here.
    pub fn drawn(&self, curve: u64, surface: u64) -> Vec<Drawn> {
        let file = self.file;
        let own = |id: u64, names: &[&'static str]| file.get(id).and_then(|entity| part(entity, names));
        let pair = |id: u64| -> Option<[f64; 2]> {
            match own(id, &["CARTESIAN_POINT"])?.reals(1).ok()?[..] {
                [u, v] => Some([u * self.radians, v * self.radians]),
                _ => None,
            }
        };
        let read = |id: u64| -> Option<Vec<Drawn>> {
            let on = own(id, &["PCURVE"]).filter(|on| on.reference(1).ok() == Some(surface))?;
            let shape = *own(on.reference(2).ok()?, &["DEFINITIONAL_REPRESENTATION"])?.references(1).ok()?.first()?;
            if let Some(line) = own(shape, &["LINE"]) {
                let way = own(own(line.reference(2).ok()?, &["VECTOR"])?.reference(1).ok()?, &["DIRECTION"])?.reals(1).ok()?;
                let size = way.iter().map(|x| x * x).sum::<f64>().sqrt();
                return Some(vec![Drawn::Along(pair(line.reference(1).ok()?)?, [way.first()? / size, way.get(1)? / size])]);
            }
            let entity = file.get(shape)?;
            // The points are after the name and the degree, and a complex entity has no name there.
            let points = part(entity, &CURVES)?.references(if entity.parts.len() > 1 { 1 } else { 2 }).ok()?;
            Some([points.first(), points.last()].into_iter().flatten().filter_map(|&id| pair(id)).map(Drawn::End).collect())
        };
        let all = own(curve, &["SURFACE_CURVE", "SEAM_CURVE", "INTERSECTION_CURVE"]).and_then(|curve| curve.references(2).ok()).unwrap_or_default();
        all.into_iter().filter_map(read).flatten().collect()
    }

    fn spline_curve(&self, entity: &Entity) -> Result<Option<SplineCurve>, Fault> {
        let Some(own) = part(entity, &CURVES) else { return Ok(None) };
        let is_complex = entity.parts.len() > 1;
        // A complex entity has the common values in a part of their own, without the name.
        let common = if is_complex { part(entity, &CURVES[..1]).ok_or_else(|| content(entity, String::from("it has no points")))? } else { own };
        let first = if is_complex { 0 } else { 1 };
        let degree = self.degree(&common, first)?;
        let points: Result<Vec<Vector>, Fault> = common.references(first + 1)?.into_iter().map(|id| self.point(id)).collect();
        let points = points?;
        let after = if is_complex { 0 } else { first + 5 };
        let knots = match own.name {
            "B_SPLINE_CURVE_WITH_KNOTS" => repeated(&own, after, after + 1)?,
            name => implied(name, degree, points.len()).ok_or_else(|| not_supported(entity, "a B-spline curve without knots"))?,
        };
        let weights = match entity.part("RATIONAL_B_SPLINE_CURVE") {
            Some(_) => Some(expect(self.file, entity.id, "RATIONAL_B_SPLINE_CURVE")?.reals(0)?),
            None => None,
        };
        let misfit = || content(entity, String::from("its knots, points and weights don't fit each other"));
        let left = kept(degree, &risen(&knots), points.len()).filter(|_| weights.as_ref().is_none_or(|weights| weights.len() == points.len())).ok_or_else(misfit)?;
        for &[one, other] in &left.jumps {
            let is_even = weights.as_ref().is_none_or(|weights| is_same_weight(weights[one], weights[other]));
            self.close(entity, distance(points[one], points[other]), &points, is_even)?;
        }
        let weights: Option<Vec<f64>> = weights.map(|weights| left.places.iter().map(|&k| weights[k]).collect());
        let points: Vec<Vector> = left.places.iter().map(|&k| points[k]).collect();
        SplineCurve::new(degree, left.knots, &points, weights.as_deref()).map(Some).ok_or_else(misfit)
    }

    /// Lets a jump at a knot pass if it is no more than rounding or what the file calls exact
    fn close(&self, entity: &Entity, gap: f64, points: &[Vector], is_even: bool) -> Result<(), Fault> {
        let size = diagonal(around(points.iter().copied()));
        if is_even && gap <= self.uncertainty.max(JUMP * size) {
            return Ok(());
        }
        Err(content(entity, format!("it jumps by {:.3e} at a knot, and its size is {:.3e}", gap, size)))
    }

    fn degree(&self, part: &Part, place: usize) -> Result<usize, Fault> {
        match part.integer(place)? {
            degree @ 1..=30 => Ok(degree as usize),
            degree => Err(content(part.entity, format!("its degree is {}", degree))),
        }
    }

    fn spline_surface(&self, entity: &Entity) -> Result<Option<SplineSurface>, Fault> {
        const KINDS: [&str; 5] =
            ["B_SPLINE_SURFACE", "UNIFORM_SURFACE", "QUASI_UNIFORM_SURFACE", "BEZIER_SURFACE", "B_SPLINE_SURFACE_WITH_KNOTS"];
        let Some(own) = part(entity, &KINDS) else { return Ok(None) };
        let is_complex = entity.parts.len() > 1;
        let common = if is_complex { part(entity, &KINDS[..1]).ok_or_else(|| content(entity, String::from("it has no points")))? } else { own };
        let first = if is_complex { 0 } else { 1 };
        let degrees = [self.degree(&common, first)?, self.degree(&common, first + 1)?];
        let ids = common.rows(first + 2, "rows of points", reference)?;
        let points: Result<Vec<Vec<Vector>>, Fault> = ids.iter().map(|row| row.iter().map(|&id| self.point(id)).collect()).collect();
        let points = points?;
        let counts = [points.len(), points.first().map_or(0, Vec::len)];
        let after = if is_complex { 0 } else { first + 7 };
        let knots = |k: usize| match own.name {
            "B_SPLINE_SURFACE_WITH_KNOTS" => repeated(&own, after + k, after + 2 + k),
            name => implied(name, degrees[k], counts[k]).ok_or_else(|| not_supported(entity, "a B-spline surface without knots")),
        };
        let knots = [knots(0)?, knots(1)?];
        let weights = match entity.part("RATIONAL_B_SPLINE_SURFACE") {
            Some(_) => Some(expect(self.file, entity.id, "RATIONAL_B_SPLINE_SURFACE")?.rows(0, "rows of weights", crate::entities::real)?),
            None => None,
        };
        let misfit = || content(entity, String::from("its knots, points and weights don't fit each other"));
        let is_grid = |lines: usize, row: &dyn Fn(usize) -> usize| lines == counts[0] && (0..lines).all(|i| row(i) == counts[1]);
        let fits = is_grid(points.len(), &|i| points[i].len()) && weights.as_ref().is_none_or(|weights| is_grid(weights.len(), &|i| weights[i].len()));
        let [of_u, of_v] = [kept(degrees[0], &risen(&knots[0]), counts[0]).filter(|_| fits).ok_or_else(misfit)?, kept(degrees[1], &risen(&knots[1]), counts[1]).ok_or_else(misfit)?];
        if !(of_u.jumps.is_empty() && of_v.jumps.is_empty()) {
            let all: Vec<Vector> = points.iter().flatten().copied().collect();
            let along_u = of_u.jumps.iter().flat_map(|&[one, other]| (0..counts[1]).map(move |j| [[one, j], [other, j]]));
            let along_v = of_v.jumps.iter().flat_map(|&[one, other]| (0..counts[0]).map(move |i| [[i, one], [i, other]]));
            for [[a, b], [c, d]] in along_u.chain(along_v) {
                let is_even = weights.as_ref().is_none_or(|weights| is_same_weight(weights[a][b], weights[c][d]));
                self.close(entity, distance(points[a][b], points[c][d]), &all, is_even)?;
            }
        }
        let weights: Option<Vec<Vec<f64>>> = weights.map(|weights| of_u.places.iter().map(|&i| of_v.places.iter().map(|&j| weights[i][j]).collect()).collect());
        let points: Vec<Vec<Vector>> = of_u.places.iter().map(|&i| of_v.places.iter().map(|&j| points[i][j]).collect()).collect();
        SplineSurface::new(degrees, [of_u.knots, of_v.knots], &points, weights.as_deref()).map(Some).ok_or_else(misfit)
    }

    /// A surface, and whether its normal points against that of the file's
    pub fn surface(&self, id: u64) -> Result<(Raw, bool), Fault> {
        self.surface_at(id, 0)
    }

    fn surface_at(&self, id: u64, depth: u32) -> Result<(Raw, bool), Fault> {
        let entity = get(self.file, id)?;
        if depth > 8 {
            return Err(content(entity, String::from("surfaces refer to each other without an end")));
        }
        if let Some(spline) = self.spline_surface(entity)? {
            return Ok((Raw::Spline(spline), false));
        }
        let only = Part::of(entity)?;
        let basic = |kind: Kind| Ok((Raw::Basic(Basic { place: self.placement(only.reference(1)?)?, kind }), false));
        match only.name {
            "PLANE" => basic(Kind::Plane),
            "CYLINDRICAL_SURFACE" => basic(Kind::Cylinder { radius: self.radius(&only, 2)? }),
            "SPHERICAL_SURFACE" => basic(Kind::Sphere { radius: self.radius(&only, 2)? }),
            "CONICAL_SURFACE" => {
                // The radius may be 0, at the tip.
                let (radius, angle) = (only.real(2)? * self.size, only.real(3)? * self.radians);
                if !(radius >= 0.0 && angle.abs() > 1e-9 && angle.abs() < TAU / 4.0 - 1e-9) {
                    return Err(content(entity, format!("no cone has a radius of {} and an angle of {} rad", radius, angle)));
                }
                basic(Kind::Cone { radius, slope: angle.tan() })
            }
            "TOROIDAL_SURFACE" => {
                basic(Kind::Torus { major: self.radius(&only, 2)?, minor: self.radius(&only, 3)? })
            }
            "SURFACE_OF_REVOLUTION" => {
                let Traced { curve, ends, is_reversed } = self.curve(only.reference(1)?)?;
                let place = self.placement(only.reference(2)?)?;
                let range = ends.unwrap_or(curve.range());
                Ok((Raw::Turned { place, curve, range }, is_reversed))
            }
            "SURFACE_OF_LINEAR_EXTRUSION" => {
                let Traced { curve, ends, is_reversed } = self.curve(only.reference(1)?)?;
                let direction = self.vector(only.reference(2)?)?;
                let range = ends.unwrap_or(curve.range());
                let (raw, is_flipped) = swept(curve, direction, range);
                Ok((raw, is_flipped != is_reversed))
            }
            "OFFSET_SURFACE" => {
                let (base, is_flipped) = self.surface_at(only.reference(1)?, depth + 1)?;
                let by = only.real(2)? * self.size;
                Ok((Raw::Raised { base: Box::new(base), by: if is_flipped { -by } else { by } }, is_flipped))
            }
            name => Err(not_supported(entity, &format!("a surface of the kind {}", name))),
        }
    }

}

impl<'a> Part<'a> {
    /// The part of an entity that has only one
    pub fn of(entity: &'a Entity) -> Result<Part<'a>, Fault> {
        match &entity.parts[..] {
            [only] => Ok(part(entity, &[&only.name]).expect("it has this part")),
            _ => {
                let names: Vec<&str> = entity.parts.iter().map(|part| part.name.as_str()).collect();
                Err(not_supported(entity, &format!("an entity that is all of {}", names.join(", "))))
            }
        }
    }
}

/// The largest jump at a knot, as a part of the size of all control points, that counts as rounding
const JUMP: f64 = 1e-6;

/// Knots that go down by no more than rounding stay where they were.
fn risen(knots: &[f64]) -> Vec<f64> {
    let tiny = 1e-12 * knots.iter().fold(1.0f64, |most, knot| most.max(knot.abs()));
    let mut last = f64::NEG_INFINITY;
    knots.iter().map(|&knot| {
        last = if last - tiny <= knot && knot < last { last } else { knot };
        last
    }).collect()
}

fn is_same_weight(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs()
}

/// Each knot as often as it counts
fn repeated(part: &Part, counts: usize, knots: usize) -> Result<Vec<f64>, Fault> {
    let (counts, knots) = (part.counts(counts)?, part.reals(knots)?);
    if counts.len() != knots.len() {
        return Err(content(part.entity, String::from("it has more or fewer knots than counts of them")));
    }
    Ok(knots.iter().zip(&counts).flat_map(|(&knot, &count)| std::iter::repeat_n(knot, count.min(64))).collect())
}

/// The knots of a B-spline whose kind says what they are
fn implied(kind: &str, degree: usize, points: usize) -> Option<Vec<f64>> {
    let count = points + degree + 1;
    let knot = |k: usize| match kind {
        "UNIFORM_CURVE" | "UNIFORM_SURFACE" => Some(k as f64 - degree as f64),
        "QUASI_UNIFORM_CURVE" | "QUASI_UNIFORM_SURFACE" => Some((k.clamp(degree, points) - degree) as f64),
        // Pieces of `degree` points and one that they share
        "BEZIER_CURVE" | "BEZIER_SURFACE" if k <= degree => Some(0.0),
        "BEZIER_CURVE" | "BEZIER_SURFACE" => Some(((k - 1).min(points - 1) / degree) as f64),
        _ => None,
    };
    (points > degree).then(|| (0..count).map(knot).collect::<Option<Vec<f64>>>()).flatten()
}

/// A line gives a plane, and a circle across the direction a cylinder.
fn swept(curve: Curve, direction: Vector, range: [f64; 2]) -> (Raw, bool) {
    let is_near = |a: f64, b: f64| (a - b).abs() <= 1e-12;
    match &curve {
        Curve::Line { start, direction: along } => {
            if let Some(place) = unit(cross(*along, direction)).and_then(|normal| Place::along(*start, normal, *along)) {
                return (Raw::Basic(Basic { place, kind: Kind::Plane }), false);
            }
        }
        Curve::Ellipse { place, radii: [a, b] } if is_near(a / b, 1.0) => {
            let way = dot(place.z, direction) / length(direction);
            // The normal of a cylinder points out, as does that of a circle that is swept along its axis.
            if is_near(way.abs(), 1.0) {
                return (Raw::Basic(Basic { place: *place, kind: Kind::Cylinder { radius: *a } }), way < 0.0);
            }
        }
        _ => {}
    }
    (Raw::Swept { curve, direction, range }, false)
}

/// The half of an ellipse whose centre is on the axis around which it turns. Either half makes the whole surface, but with opposite
/// normals, and the standard doesn't say which one counts. Files put edges on the curve as it is drawn, so that is the half that has
/// most of `points` on it. If neither has more, the half counts in which the file draws the edges: `edges` has two places of each, and how it is drawn.
/// None if that doesn't tell either.
pub(crate) fn half_of(place: &Place, curve: &Curve, points: &[Vector], edges: &[([Vector; 2], Vec<Drawn>)]) -> Option<[f64; 2]> {
    let Curve::Ellipse { place: own, radii } = curve else { return None };
    let size = radii[0].max(radii[1]);
    let centre = place.local(own.origin);
    let is_flat = dot(own.z, place.z).abs() < 1e-9 && (centre[0] * centre[0] + centre[1] * centre[1]).sqrt() <= 1e-9 * size;
    if !is_flat {
        return None;
    }
    let start = (dot(place.z, own.y) / radii[1]).atan2(dot(place.z, own.x) / radii[0]);
    let halves = [start, start + TAU / 2.0].map(|low| geom_shape::Path::new(curve.clone(), [low, low + TAU / 2.0], false));
    // Both halves have what is on the axis.
    let away = |point: Vector| {
        let at = place.local(point);
        (at[0] * at[0] + at[1] * at[1]).sqrt()
    };
    let is_off = |point: &Vector| away(*point) > 1e-3 * size;
    let on_curve = halves.each_ref().map(|half| points.iter().filter(|point| is_off(point) && half.project(**point).distance < 1e-4 * size).count());
    let is_drawn = |half: &geom_shape::Path, point: Vector, drawn: &Drawn| {
        // The point's place on the surface that this half makes
        let middle = place.local(half.point((half.range().low + half.range().high) / 2.0));
        let (at, far) = (place.local(point), (middle[0] * middle[0] + middle[1] * middle[1]).sqrt());
        let out = [middle[0] / far, middle[1] / far];
        let turn = (out[0] * at[1] - out[1] * at[0]).atan2(out[0] * at[0] + out[1] * at[1]);
        let on = half.project(place.point([out[0] * away(point), out[1] * away(point), at[2]])).t;
        let off = |[u, v]: [f64; 2]| {
            let near = |angle: f64| angle - TAU * (angle / TAU).round();
            [near(turn - u) * away(point) / size, near(on - v)]
        };
        let off = match *drawn {
            Drawn::End(end) => off(end),
            Drawn::Along(start, way) if way[0].abs() < 1e-9 => [off(start)[0], 0.0],
            Drawn::Along(start, way) if way[1].abs() < 1e-9 => [0.0, off(start)[1]],
            Drawn::Along(..) => return false,
        };
        off[0].hypot(off[1]) < 1e-4
    };
    let as_drawn = halves.each_ref().map(|half| edges.iter().filter(|(places, drawn)| {
        places.iter().filter(|point| is_off(point)).any(|&point| drawn.iter().any(|drawn| is_drawn(half, point, drawn)))
    }).count());
    let is_first = match (on_curve[0].cmp(&on_curve[1]), as_drawn) {
        (Ordering::Greater, _) => true,
        (Ordering::Less, _) => false,
        (_, [first, 0]) if first > 0 => true,
        (_, [0, second]) if second > 0 => false,
        _ => return None,
    };
    let range = halves[if is_first { 0 } else { 1 }].range();
    Some([range.low, range.high])
}

/// The part of a torus that crosses itself, because its tube is as wide as its ring or wider. There it is two surfaces in one another that meet on
/// the axis, and the circle's part on either side of the axis makes one of them. `points` are of the face's edges. None if they aren't all on one.
pub(crate) fn part_of_torus(place: &Place, [major, minor]: [f64; 2], points: &[Vector]) -> Option<Surface> {
    // How much nearer the points are to the inner part than to the outer one, but for those on the axis, which both have
    let nearer = points.iter().map(|&point| {
        let [x, y, z] = place.local(point);
        let around = x.hypot(y);
        ((around - major).hypot(z) - minor).abs() - ((around + major).hypot(z) - minor).abs()
    });
    let nearer: Vec<f64> = nearer.filter(|by| by.abs() > 1e-6 * minor).collect();
    let is_inner = nearer.first()? > &0.0;
    if nearer.iter().any(|by| (*by > 0.0) != is_inner) {
        return None;
    }
    // The inner part is that of the circle beyond the axis, and it is the same after half a turn.
    let [centre, half] = if is_inner { [-major, (major / minor).acos()] } else { [major, (-major / minor).acos()] };
    let own = Place { origin: place.point([centre, 0.0, 0.0]), x: place.x, y: place.z, z: scale(place.y, -1.0) };
    let circle = Curve::Ellipse { place: own, radii: [minor; 2] };
    Some(Surface::Turned(Box::new(Turned::new(*place, circle, [-half, half], false))))
}

/// The surface that a line makes when it turns, if it has a common plane with the axis, and whether its normal points against that of
/// the turned line. `near` is a place on the wanted side of a cone's tip.
pub(crate) fn turned_line(place: &Place, start: Vector, direction: Vector, near: Vector) -> Option<(Basic, bool)> {
    let at = place.local(start);
    let way = [dot(direction, place.x), dot(direction, place.y), dot(direction, place.z)];
    let size = length(way);
    let sideways = (way[0] * way[0] + way[1] * way[1]).sqrt();
    let around = (at[0] * at[0] + at[1] * at[1]).sqrt();
    // The normal of the turned line at one of its points
    let normal = |t: f64| {
        let point = add(start, scale(direction, t));
        cross(cross(place.z, sub(point, place.origin)), direction)
    };
    if sideways <= 1e-12 * size {
        let basic = Basic { place: *place, kind: Kind::Cylinder { radius: around } };
        return (around > 0.0).then(|| (basic, dot(normal(0.0), basic.at(basic.project(start).uv).normal) < 0.0));
    }
    let off = (at[0] * way[1] - at[1] * way[0]).abs();
    if off > 1e-9 * sideways * around.max(size) {
        return None;
    }
    // Where the line meets the axis
    let tip = -(at[0] * way[0] + at[1] * way[1]) / (sideways * sideways);
    let origin = add(place.origin, scale(place.z, at[2] + tip * way[2]));
    if way[2].abs() <= 1e-12 * size {
        return Some((Basic { place: Place { origin, ..*place }, kind: Kind::Plane }, dot(normal(tip + 1.0), place.z) < 0.0));
    }
    let is_above = dot(sub(near, origin), place.z) > 0.0;
    let place = if is_above { Place { origin, ..*place } } else { Place { origin, x: place.x, y: scale(place.y, -1.0), z: scale(place.z, -1.0) } };
    let basic = Basic { place, kind: Kind::Cone { radius: 0.0, slope: sideways / way[2].abs() } };
    let t = tip + if dot(direction, place.z) > 0.0 { 1.0 } else { -1.0 };
    let normal_there = basic.at(basic.project(add(start, scale(direction, t))).uv).normal;
    Some((basic, dot(normal(t), normal_there) < 0.0))
}
