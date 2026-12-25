//! The cross-sections of beams.

/// A cross-section, in a plane with the axes 1 and 2 through the middle of its area
#[derive(Clone, Debug, PartialEq)]
pub enum Profile {
    /// A round bar
    Circle { radius: f64 },
    /// `radius` is that of the outside.
    Pipe { radius: f64, wall: f64 },
    /// `width` along axis 1 and `height` along axis 2, as in all that follow
    Rectangle { width: f64, height: f64 },
    Box { width: f64, height: f64, wall: f64 },
    /// A web along axis 2 between two flanges across it, the lower one first
    I { height: f64, widths: [f64; 2], flanges: [f64; 2], web: f64 },
    /// An open strip along a chain of points, such as an angle, a channel or a Z. Each wall has its thickness, half of it to each side.
    Path { points: Vec<[f64; 2]>, walls: Vec<f64> },
}

impl Profile {
    /// The name in our own files.
    pub fn name(&self) -> &'static str {
        match self {
            Profile::Circle { .. } => "circle",
            Profile::Pipe { .. } => "pipe",
            Profile::Rectangle { .. } => "rectangle",
            Profile::Box { .. } => "box",
            Profile::I { .. } => "i",
            Profile::Path { .. } => "path",
        }
    }

    /// Its measures in their order. A path has its first point, and then for each wall where it leads and how thick it is.
    pub fn sizes(&self) -> Vec<f64> {
        match self {
            Profile::Circle { radius } => vec![*radius],
            Profile::Pipe { radius, wall } => vec![*radius, *wall],
            Profile::Rectangle { width, height } => vec![*width, *height],
            Profile::Box { width, height, wall } => vec![*width, *height, *wall],
            Profile::I { height, widths: [b1, b2], flanges: [t1, t2], web } => vec![*height, *b1, *b2, *t1, *t2, *web],
            Profile::Path { points, walls } => {
                let mut sizes: Vec<f64> = points.first().into_iter().flatten().copied().collect();
                for ([x, y], wall) in points.iter().skip(1).zip(walls) {
                    sizes.extend([*x, *y, *wall]);
                }
                sizes
            }
        }
    }

    /// The profile with this name and these sizes, as `sizes` gives them
    pub fn from_sizes(name: &str, sizes: &[f64]) -> Option<Profile> {
        Some(match (name, sizes) {
            ("circle", &[radius]) => Profile::Circle { radius },
            ("pipe", &[radius, wall]) => Profile::Pipe { radius, wall },
            ("rectangle", &[width, height]) => Profile::Rectangle { width, height },
            ("box", &[width, height, wall]) => Profile::Box { width, height, wall },
            ("i", &[height, b1, b2, t1, t2, web]) => Profile::I { height, widths: [b1, b2], flanges: [t1, t2], web },
            ("path", &[x, y, ref walls @ ..]) if walls.len() % 3 == 0 => Profile::Path {
                points: [[x, y]].into_iter().chain(walls.chunks_exact(3).map(|wall| [wall[0], wall[1]])).collect(),
                walls: walls.chunks_exact(3).map(|wall| wall[2]).collect(),
            },
            _ => return None,
        })
    }

    /// The area, and its second moments about the axes 1 and 2 through the middle of the area
    pub fn stiffness(&self) -> [f64; 3] {
        let pi = std::f64::consts::PI;
        let round = |r: f64| [pi * r * r, pi * r.powi(4) / 4.0, pi * r.powi(4) / 4.0];
        let less = |all: [f64; 3], hole: [f64; 3]| [0, 1, 2].map(|k| all[k] - hole[k]);
        match self {
            Profile::Circle { radius } => round(*radius),
            Profile::Pipe { radius, wall } => less(round(*radius), round(radius - wall)),
            Profile::Rectangle { width, height } => block(*width, *height),
            Profile::Box { width, height, wall } => less(block(*width, *height), block(width - 2.0 * wall, height - 2.0 * wall)),
            Profile::I { height, widths, flanges, web } => joined(&i_parts(*height, *widths, *flanges, *web)),
            Profile::Path { points, walls } => joined(&path_parts(points, walls)),
        }
    }

    /// The smallest and the largest coordinates along the axes 1 and 2 from the middle of the area
    pub fn bounds(&self) -> [[f64; 2]; 2] {
        let around = |x: f64, y: f64| [[-x, -y], [x, y]];
        match self {
            Profile::Circle { radius } | Profile::Pipe { radius, .. } => around(*radius, *radius),
            Profile::Rectangle { width, height } | Profile::Box { width, height, .. } => around(width / 2.0, height / 2.0),
            Profile::I { height, widths, .. } => {
                let ([_, middle], half) = (self.middle(), widths[0].max(widths[1]) / 2.0);
                [[-half, -middle], [half, height - middle]]
            }
            Profile::Path { points, walls } => {
                let mut bounds = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
                for (ends, wall) in points.windows(2).zip(walls) {
                    for k in 0..2 {
                        bounds[0][k] = bounds[0][k].min(ends[0][k].min(ends[1][k]) - wall / 2.0);
                        bounds[1][k] = bounds[1][k].max(ends[0][k].max(ends[1][k]) + wall / 2.0);
                    }
                }
                bounds
            }
        }
    }

    pub fn is_round(&self) -> bool {
        matches!(self, Profile::Circle { .. } | Profile::Pipe { .. })
    }

    /// The middle of the area, from the lowest point of an I's web or from the origin of the points of a path. It is [0, 0] for all others,
    /// and should be for a path.
    pub fn middle(&self) -> [f64; 2] {
        match self {
            Profile::I { height, widths, flanges, web } => middle_of(&i_parts(*height, *widths, *flanges, *web)),
            Profile::Path { points, walls } => middle_of(&path_parts(points, walls)),
            _ => [0.0; 2],
        }
    }
}

/// The area and the second moments about its own middle, and where that is
type Part = ([f64; 3], [f64; 2]);

fn block(width: f64, height: f64) -> [f64; 3] {
    [width * height, width * height.powi(3) / 12.0, height * width.powi(3) / 12.0]
}

fn i_parts(height: f64, [b1, b2]: [f64; 2], [t1, t2]: [f64; 2], web: f64) -> Vec<Part> {
    vec![
        (block(b1, t1), [0.0, t1 / 2.0]),
        (block(web, height - t1 - t2), [0.0, (height + t1 - t2) / 2.0]),
        (block(b2, t2), [0.0, height - t2 / 2.0]),
    ]
}

fn path_parts(points: &[[f64; 2]], walls: &[f64]) -> Vec<Part> {
    let part = |(ends, wall): (&[[f64; 2]], &f64)| {
        let (x, y) = (ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]);
        let long = (x * x + y * y).sqrt();
        let area = long * wall;
        let across = area * wall * wall / 12.0 / (long * long);
        // A strip along (x, y)
        let own = [area, area * y * y / 12.0 + across * x * x, area * x * x / 12.0 + across * y * y];
        (own, [(ends[0][0] + ends[1][0]) / 2.0, (ends[0][1] + ends[1][1]) / 2.0])
    };
    points.windows(2).zip(walls).map(part).collect()
}

fn middle_of(parts: &[Part]) -> [f64; 2] {
    let area: f64 = parts.iter().map(|part| part.0[0]).sum();
    [0, 1].map(|k| parts.iter().map(|(own, at)| own[0] * at[k]).sum::<f64>() / area)
}

/// By Steiner's rule
fn joined(parts: &[Part]) -> [f64; 3] {
    let middle = middle_of(parts);
    let about = |k: usize| parts.iter().map(|(own, at)| own[k] + own[0] * (at[2 - k] - middle[2 - k]).powi(2)).sum::<f64>();
    [parts.iter().map(|part| part.0[0]).sum(), about(1), about(2)]
}
