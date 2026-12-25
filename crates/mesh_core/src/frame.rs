//! Where the integer grid lies in the model's space.

use exact::{LIMIT, Point};
use fault::{BAD_REQUEST, Fault, Reason, Subject};

/// A position that the grid can't hold.
pub const OFF_GRID: Reason = Reason("off-grid");

/// Grid point `(i, j, k)` stands for `origin + step * (i, j, k)`.
///
/// The step is a power of two, and so small or large that each such position is an `f64` exactly. So writing a mesh in
/// the model's units and reading it again loses nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    origin: [f64; 3],
    step: f64,
}

/// The largest power of two that is at most `a`, for a normal positive number.
fn power_below(a: f64) -> f64 {
    f64::from_bits(a.to_bits() & 0x7FF0_0000_0000_0000)
}

impl Frame {
    /// The finest frame that holds the box, with room around it of half its size on every side.
    pub fn around(low: [f64; 3], high: [f64; 3]) -> Result<Frame, Fault> {
        Frame::with_step(low, high, 4.0)
    }

    /// A frame whose steps are four times as long. That leaves the room which exact tests of curved elements need: twice the
    /// control points of a curve that leaves the box by up to half its size are within half of the grid.
    pub fn for_curves(low: [f64; 3], high: [f64; 3]) -> Result<Frame, Fault> {
        Frame::with_step(low, high, 16.0)
    }

    /// The grid reaches `room / 2` times as far as the box, or up to twice that.
    fn with_step(low: [f64; 3], high: [f64; 3], room: f64) -> Result<Frame, Fault> {
        let (mut half, mut furthest) = (0.0f64, 0.0f64);
        for k in 0..3 {
            if !(low[k].is_finite() && high[k].is_finite() && low[k] <= high[k]) {
                let detail = format!("the model's box runs from {:?} to {:?}", low, high);
                return Err(Fault::new(BAD_REQUEST, Subject::Request, detail));
            }
            half = half.max(high[k] / 2.0 - low[k] / 2.0);
            furthest = furthest.max(low[k].abs()).max(high[k].abs());
        }
        if !(half > 1e-150 && furthest < 1e150) {
            let detail = format!("the model is {:e} long and reaches {:e} from the origin", 2.0 * half, furthest);
            return Err(Fault::new(BAD_REQUEST, Subject::Request, detail));
        }
        // 2 * half fits within 2^40 steps, or 2^38 for curves. Positions reach at most 4 * furthest, which takes at most 2^52 steps.
        let step = (power_below(half) * room / LIMIT as f64).max(power_below(furthest) * 8.0 / (1u64 << 52) as f64);
        let mut origin = [0.0; 3];
        for k in 0..3 {
            origin[k] = ((low[k] / 2.0 + high[k] / 2.0) / step).round() * step;
        }
        Ok(Frame { origin, step })
    }

    /// The frame that a file states. None if no frame of ours is like that
    pub fn from_parts(origin: [f64; 3], step: f64) -> Option<Frame> {
        let is_step = step.is_normal() && step > 0.0 && power_below(step) == step;
        // The same bound as above, by which each position is a number exactly
        let is_exact = origin.iter().all(|at| at.abs() / step <= (1u64 << 52) as f64 && (at / step).fract() == 0.0);
        (is_step && is_exact).then_some(Frame { origin, step })
    }

    pub fn origin(&self) -> [f64; 3] {
        self.origin
    }

    pub fn step(&self) -> f64 {
        self.step
    }

    pub fn position(&self, point: Point) -> [f64; 3] {
        [
            self.origin[0] + self.step * point.x() as f64,
            self.origin[1] + self.step * point.y() as f64,
            self.origin[2] + self.step * point.z() as f64,
        ]
    }

    /// The nearest grid point. It is at most half a step away in each direction.
    pub fn snap(&self, position: [f64; 3]) -> Result<Point, Fault> {
        let mut steps = [0i64; 3];
        for k in 0..3 {
            let place = ((position[k] - self.origin[k]) / self.step).round();
            // This also refuses a NaN.
            if !(place.abs() <= LIMIT as f64) {
                return Err(self.off_grid(position));
            }
            steps[k] = place as i64;
        }
        Point::new(steps[0], steps[1], steps[2]).ok_or_else(|| self.off_grid(position))
    }

    fn off_grid(&self, position: [f64; 3]) -> Fault {
        let detail = format!("the grid reaches {:e} from {:?}", self.step * LIMIT as f64, self.origin);
        Fault::new(OFF_GRID, Subject::Request, detail).at(position)
    }

    /// How far `snap` moved this position.
    pub fn snap_distance(&self, position: [f64; 3], point: Point) -> f64 {
        let at = self.position(point);
        ((at[0] - position[0]).powi(2) + (at[1] - position[1]).powi(2) + (at[2] - position[2]).powi(2)).sqrt()
    }
}
