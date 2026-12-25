//! What may stand for a solid, by its shape alone and by what it touches

use std::fmt;

use assembly::contacts;
use geom_api::Geometry;
use geom_model::{Draft, Model};
use idealise::{Limits, Slender, Walled, slender, walled};

/// A member is this many times as long as wide.
pub const SLENDER: f64 = 10.0;
/// Between other beams a shorter one will do.
pub const BESIDE: f64 = 5.0;
/// Walls are thin up to this part of their span.
pub const THIN: f64 = 0.1;
/// Beside a shell a thicker wall will do, such as a rib.
pub const STOUT: f64 = 0.2;
/// At least this part of a shell's volume is in thin walls.
pub const WALLS: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Method {
    Solid,
    Shell,
    Beam,
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Method::Solid => "solid elements",
            Method::Shell => "shells",
            Method::Beam => "beams",
        })
    }
}

/// What stands for one solid
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// Its number and name before anything was done
    pub body: usize,
    pub name: String,
    pub method: Method,
    pub why: String,
}

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "body {} {}: {}, since {}", self.body, self.name, self.method, self.why)
    }
}

/// What the measures of a solid allow
pub(crate) struct Shape {
    member: Result<Slender, String>,
    walls: Result<Walled, String>,
}

impl Shape {
    fn new(model: &Model, body: usize) -> Shape {
        let limits = Limits::default();
        Shape { member: slender(model, body, &limits).map_err(|fault| fault.detail), walls: walled(model, body, &limits).map_err(|fault| fault.detail) }
    }

    fn slenderness(&self) -> f64 {
        self.member.as_ref().map_or(0.0, |member| member.length / member.width)
    }

    fn thin_part(&self, limit: f64) -> f64 {
        self.walls.as_ref().map_or(0.0, |walls| walls.thin_part(limit))
    }

    /// As a beam
    fn beam(&self) -> String {
        let name = self.member.as_ref().map_or("", |member| member.profile.name());
        format!("it is a straight member with the profile `{}`, {:.1} times as long as wide", name, self.slenderness())
    }

    /// Without beams: shells or solid elements, and the reason
    pub(crate) fn less_than_beam(&self) -> (Method, String) {
        let part = 100.0 * self.thin_part(THIN);
        match &self.walls {
            Ok(_) if self.thin_part(THIN) >= WALLS => (Method::Shell, self.shell(THIN)),
            Ok(_) => (Method::Solid, format!("only {:.0}% of its volume is in walls no thicker than a tenth of their span{}", part, self.no_beam())),
            Err(why) => (Method::Solid, format!("it isn't all walls ({}){}", why, self.no_beam())),
        }
    }

    /// As a shell whose walls are no thicker than this part of their span
    fn shell(&self, limit: f64) -> String {
        let walls = self.walls.as_ref().map_or(&[][..], |walls| &walls.walls);
        let [low, high] = walls.iter().fold([f64::INFINITY, 0.0], |all, wall| [all[0].min(wall.thickness), all[1].max(wall.thickness)]);
        let thick = if high - low <= 1e-6 * high { format!("{:.4}", high) } else { format!("{:.4} to {:.4}", low, high) };
        let part = 100.0 * self.thin_part(limit);
        format!("its walls are {} thick, and {:.0}% of its volume is in walls no thicker than a {} of their span", thick, part, if limit == THIN { "tenth" } else { "fifth" })
    }

    fn no_beam(&self) -> String {
        match &self.member {
            Ok(_) => format!(", and it is only {:.1} times as long as wide", self.slenderness()),
            Err(_) => String::from(", and it is no straight member"),
        }
    }
}

/// The measures of solids
pub(crate) fn shapes(model: &Model, bodies: &[usize]) -> Vec<Shape> {
    crew::map(bodies.len(), &|number| Shape::new(model, bodies[number]))
}

/// Whether the end of one body goes on into the end of a wall of another one
fn goes_on(draft: &Draft, bodies: [usize; 2], ends: [&[usize]; 2], tolerance: f64) -> bool {
    let is_end = |own: [usize; 2], faces: [usize; 2]| (0..2).all(|k| ends[if own[k] == bodies[0] { 0 } else { 1 }].contains(&faces[k]));
    let is_shared = ends[0].iter().any(|face| ends[1].contains(face));
    let is_pair = |own: [usize; 2], faces: [usize; 2]| (own == bodies || own == [bodies[1], bodies[0]]) && is_end(own, faces);
    // If it isn't clear how they touch, what joins them later says so.
    is_shared || contacts(draft, tolerance, &is_pair).is_ok_and(|found| !found.is_empty())
}

/// What stands for each of some solids. `touching` has pairs of places in the list.
pub(crate) fn choose(model: &Model, bodies: &[usize], shapes: &[Shape], touching: &[[usize; 2]], tolerance: f64) -> Vec<Choice> {
    let draft = model.draft();
    let mut methods: Vec<(Method, String)> = shapes.iter().map(|shape| {
        if shape.slenderness() >= SLENDER { (Method::Beam, shape.beam()) } else { shape.less_than_beam() }
    }).collect();
    let others = |one: usize| touching.iter().filter(move |pair| pair.contains(&one)).map(move |pair| if pair[0] == one { pair[1] } else { pair[0] });
    // Each round changes one at least, and none goes back.
    loop {
        let more = (0..bodies.len()).find_map(|one| {
            let is_short = methods[one].0 != Method::Beam && shapes[one].slenderness() >= BESIDE;
            let beam = others(one).find(|&other| is_short && methods[other].0 == Method::Beam)?;
            Some((one, (Method::Beam, format!("{}, and touches the beam {}", shapes[one].beam(), draft.bodies[bodies[beam]].name))))
        });
        let Some((one, choice)) = more else { break };
        methods[one] = choice;
    }
    loop {
        let more = (0..bodies.len()).find_map(|one| {
            if methods[one].0 != Method::Beam || shapes[one].less_than_beam().0 != Method::Shell {
                return None;
            }
            let own = &shapes[one].member.as_ref().ok()?.ends;
            let shell = others(one).find(|&other| {
                let Ok(walls) = &shapes[other].walls else { return false };
                methods[other].0 == Method::Shell && goes_on(&draft, [bodies[one], bodies[other]], [own, &walls.ends], tolerance)
            })?;
            Some((one, (Method::Shell, format!("its end goes on into a wall of {}, which a beam would meet at one point at most", draft.bodies[bodies[shell]].name))))
        });
        let Some((one, choice)) = more else { break };
        methods[one] = choice;
    }
    loop {
        let more = (0..bodies.len()).find_map(|one| {
            let is_stout = methods[one].0 == Method::Solid && shapes[one].thin_part(STOUT) >= WALLS;
            let shell = others(one).find(|&other| is_stout && methods[other].0 == Method::Shell)?;
            Some((one, (Method::Shell, format!("{}, and it touches the shell {}", shapes[one].shell(STOUT), draft.bodies[bodies[shell]].name))))
        });
        let Some((one, choice)) = more else { break };
        methods[one] = choice;
    }
    let choices = bodies.iter().zip(methods).map(|(&body, (method, why))| Choice { body, name: model.topology().bodies.items()[body].name.clone(), method, why });
    choices.collect()
}
