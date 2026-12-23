//! Moves of nodes inside

use exact::orient;
use geom_api::vector::{Vector, add, distance, dot, length, scale};

use crate::shape::{quality, sines, uphill};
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
        worst
    }

    /// Moves the node there if all of its elements are better than `least` then.
    fn try_move(&mut self, node: u32, to: Vector, least: f64) -> Option<f64> {
        let (point, place) = self.on_grid(to)?;
        let mut worst = f64::INFINITY;
        for &[a, b, c] in &self.places {
            worst = worst.min(quality([a, b, c, place]));
            if worst <= least {
                return None;
            }
        }
        // What is chosen by rounded numbers has to hold for exact ones.
        for &tet in &self.star {
            let corner = self.tets.place_of(tet, node).expect("it is around the node");
            let [a, b, c] = self.tets.face(tet, corner).map(|node| self.tets.node(node));
            if orient(a, b, c, point) <= 0 {
                return None;
            }
        }
        self.tets.move_node(node, point);
        for place in 0..self.star.len() {
            self.note_change(self.tets.corners(self.star[place]));
        }
        Some(worst)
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
        self.try_move(node, middle, worst).is_some()
    }

    /// Moves the node uphill for as long as the worst of its elements gets better.
    pub(crate) fn smooth(&mut self, node: u32) -> bool {
        let mut worst = self.look_around(node);
        let mut has_moved = false;
        let mut slopes: Vec<Vector> = Vec::new();
        let mut others: Vec<(f64, Vector)> = Vec::new();
        for _ in 0..STEPS {
            if worst >= self.goal || self.places.is_empty() {
                break;
            }
            let place = self.place(node);
            slopes.clear();
            others.clear();
            let mut reach = f64::INFINITY;
            for &[a, b, c] in &self.places {
                reach = reach.min(distance(a, place));
                for (sine, slope) in sines([a, b, c, place]) {
                    if sine < worst + 0.02 {
                        slopes.push(slope);
                    } else if sine < worst + 0.5 {
                        others.push((sine, slope));
                    }
                }
            }
            let way = uphill(&slopes);
            let speed = dot(way, way);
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
            if speed * far < self.gain {
                break;
            }
            let mut moved = None;
            for _ in 0..5 {
                moved = self.try_move(node, add(place, scale(way, far)), worst + self.gain);
                if moved.is_some() {
                    break;
                }
                far *= 0.4;
            }
            let Some(better) = moved else { break };
            worst = better;
            has_moved = true;
        }
        has_moved
    }
}
