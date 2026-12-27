//! Moves of nodes inside

use exact::{Point, orient};
use geom_api::vector::{Vector, add, distance, dot, length, scale};

use crate::shape::{parts, quality, uphill};
use crate::Work;

/// The largest number of steps that a node takes in one go
const STEPS: usize = 6;

impl Work<'_> {
    /// Lists the faces across from the node, and returns the worst quality of its elements.
    pub(crate) fn look_around(&mut self, node: u32) -> f64 {
        let mut star = std::mem::take(&mut self.star);
        self.tets.around_node(node, &mut star);
        self.places.clear();
        let place = self.place(node);
        let mut worst = f64::INFINITY;
        for &tet in &star {
            let corner = self.tets.place_of(tet, node).expect("it is around the node");
            let [a, b, c] = self.tets.face(tet, corner).map(|node| self.place(node));
            worst = worst.min(quality([a, b, c, place]));
            self.places.push([a, b, c]);
        }
        self.star = star;
        for &corners in self.tops.get(&node).into_iter().flatten() {
            let [a, b, c] = corners.map(|node| self.place(node));
            worst = worst.min(quality([a, b, c, place]));
            self.places.push([a, b, c]);
        }
        worst
    }

    /// The worst quality with the node there, if that is above `least` and all elements are really positive.
    pub(crate) fn quality_at(&self, point: Point, place: Vector, least: f64) -> Option<f64> {
        let mut worst = f64::INFINITY;
        for &[a, b, c] in &self.places {
            worst = worst.min(quality([a, b, c, place]));
            if worst <= least {
                return None;
            }
        }
        // What is chosen by rounded numbers has to hold for exact ones.
        let is_positive = |face: &[Vector; 3]| {
            let [a, b, c] = face.map(|place| self.on_grid(place).expect("a node is on the grid").0);
            orient(a, b, c, point) > 0
        };
        if self.places.iter().all(is_positive) { Some(worst) } else { None }
    }

    /// Moves the node that `look_around` was for.
    fn move_there(&mut self, node: u32, point: Point) {
        self.tets.move_node(node, point);
        for place in 0..self.star.len() {
            self.note_change(self.tets.corners(self.star[place]));
        }
    }

    /// Moves the node to the middle of its neighbours if that makes the worst of its elements better.
    pub(crate) fn centre(&mut self, node: u32) -> bool {
        let worst = self.look_around(node);
        if self.places.is_empty() {
            return false;
        }
        // Each neighbour counts as often as it has faces here.
        let sum = self.places.iter().flatten().fold([0.0; 3], |sum, &place| add(sum, place));
        let middle = scale(sum, 1.0 / (3 * self.places.len()) as f64);
        let Some((point, place)) = self.on_grid(middle) else { return false };
        let is_better = self.quality_at(point, place, worst).is_some();
        if is_better {
            self.move_there(node, point);
        }
        is_better
    }

    /// Moves the node uphill for as long as the worst of its elements gets better.
    pub(crate) fn smooth(&mut self, node: u32) -> bool {
        // An element is tried for each of its nodes, and each node for many elements.
        self.settled.resize(self.changed.len(), 0);
        if self.settled[node as usize] >= self.changed[node as usize] && !self.takes_little {
            return false;
        }
        let worst = self.look_around(node);
        let Some((point, _)) = self.climb(self.place(node), worst) else {
            self.settled[node as usize] = self.clock;
            return false;
        };
        self.move_there(node, point);
        true
    }

    /// Goes from a place inside of the faces in `places` to one where the worst of the elements between them and the node is
    /// better, for as long as that works. Also returns how good it is there.
    pub(crate) fn climb(&self, start: Vector, worst: f64) -> Option<(Point, f64)> {
        let (mut place, mut worst) = (start, worst);
        let mut found = None;
        let mut slopes: Vec<Vector> = Vec::new();
        let mut others: Vec<(f64, Vector)> = Vec::new();
        for _ in 0..STEPS {
            if worst >= self.goal || self.places.is_empty() {
                break;
            }
            slopes.clear();
            others.clear();
            let mut reach = f64::INFINITY;
            for &[a, b, c] in &self.places {
                reach = reach.min(distance(a, place));
                for (sine, slope) in parts([a, b, c, place]) {
                    if sine < worst + 0.02 {
                        slopes.push(slope);
                    } else if sine < worst + 0.5 {
                        others.push((sine, slope));
                    }
                }
            }
            let way = uphill(&slopes);
            let speed = dot(way, way);
            // This is also false for what isn't a number.
            if !(speed.sqrt() * reach > 1e-3) {
                break;
            }
            // As far as it takes until another one is the worst, if all went on as they start
            let mut far = 0.5 * reach / length(way);
            for &(sine, slope) in &others {
                let closing = speed - dot(slope, way);
                if closing > 0.0 {
                    far = far.min((sine - worst) / closing);
                }
            }
            if speed * far < self.step(worst, self.gain) {
                break;
            }
            let better = [1.0, 0.4, 0.16, 0.064, 0.0256].into_iter().find_map(|part| {
                let (point, there) = self.on_grid(add(place, scale(way, part * far)))?;
                self.quality_at(point, there, worst + self.step(worst, self.gain)).map(|quality| (point, there, quality))
            });
            let Some((point, there, quality)) = better else { break };
            (place, worst) = (there, quality);
            found = Some((point, quality));
        }
        found
    }
}
