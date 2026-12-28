//! crates: arena fault geom_api geom_shape geom_model prep partition mesh_core survey pipeline checked meshcheck model_samples
//! build: release
//! Parts of vessels over the whole range of dimensions for which docs/algorithms/recipes.md says that they can be cut and filled with hexahedra.
//! `recipes_test NAME COUNT SEED` takes one kind of part with other dimensions, and `recipes_test NAME COUNT SEED CASE` tells more about one of them.

use std::time::Instant;

use checked::{Trouble, mesh_checked};
use geom_api::Geometry;
use geom_model::Model;
use model_samples::{Flange, Maker, Neck, flange, head_solid, head_with_neck, head_with_skirt, shell_with_neck};
use partition::decompose;
use pipeline::{Filling, Order, Request, Steps};
use prep::Work;
use survey::Wishes;

/// Any numbers, the same in each run
struct Dice(u64);

impl Dice {
    fn part(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Between two numbers, and often one of them
    fn from(&mut self, low: f64, high: f64) -> f64 {
        match self.part() {
            part if part < 0.1 => low,
            part if part > 0.9 => high,
            part => low + (part - 0.1) / 0.8 * (high - low),
        }
    }

    /// The same by their ratio
    fn times(&mut self, low: f64, high: f64) -> f64 {
        self.from(low.ln(), high.ln()).exp()
    }

    fn is_one_in(&mut self, count: usize) -> bool {
        self.part() * (count as f64) < 1.0
    }
}

type Kind = (&'static str, fn(&mut Dice) -> (String, Model));

fn tube(dice: &mut Dice) -> (String, Model) {
    let (wall, length) = (dice.times(0.002, 0.5), dice.times(0.1, 10.0));
    let mut maker = Maker::default();
    maker.hoop("shell", &[[1.0, 0.0], [1.0 + wall, 0.0], [1.0 + wall, length], [1.0, length]]);
    (format!("wall {}, length {}", wall, length), maker.finished("shell"))
}

/// Inner radius, wall, crown, knuckle and straight flange
fn head(dice: &mut Dice, wall: [f64; 2]) -> [f64; 5] {
    let knuckle = dice.from(0.12, 0.9);
    [1.0, dice.times(wall[0], wall[1]), dice.from(1.1, 2.0), knuckle, dice.from(0.02, 0.5)]
}

fn plain_head(dice: &mut Dice) -> (String, Model) {
    let part @ [inner, wall, crown, knuckle, flange] = head(dice, [0.002, 0.1]);
    (format!("{:?}", part), head_solid(inner, wall, crown, knuckle, flange))
}

fn pad(dice: &mut Dice, wall: f64, most: f64) -> Option<[f64; 2]> {
    (most > 0.06 && dice.is_one_in(2)).then(|| [dice.from(0.05, most.min(0.4)), wall * dice.from(0.5, 1.5)])
}

/// How far a round wall rises and falls beside the axis of a pipe that goes through it beside the middle, up to the pipe's outside and some more
fn levels(radius: f64, aside: f64, outer: f64) -> [f64; 2] {
    let level = |beside: f64| (radius * radius - beside * beside).sqrt();
    [level((aside - outer).max(0.0)) - level(aside), level(aside) - level(aside + outer)]
}

fn shell_neck(dice: &mut Dice) -> (String, Model) {
    let wall = dice.times(0.005, 0.1);
    let (bore, thin) = (dice.times(0.03, 0.6), wall * dice.from(0.5, 2.0));
    let outer = bore + thin;
    let (aside, tilt) = match dice.part() {
        part if part < 0.3 => (dice.from(0.0, 0.75 - outer).max(0.0), 0.0),
        part if part < 0.5 => (0.0, dice.from(0.0, 45.0)),
        _ => (0.0, 0.0),
    };
    let slope = outer * tilt.to_radians().tan();
    let within = dice.is_one_in(4).then(|| levels(1.0, aside, outer)[1] + slope + dice.from(0.03, 0.3));
    let pad = if tilt == 0.0 { pad(dice, wall, 0.75 - outer - aside) } else { None };
    let [wide, thick] = pad.unwrap_or([0.0; 2]);
    let neck = Neck { bore, wall: thin, out: levels(1.0 + wall, aside, outer + wide)[0] + slope + thick + dice.from(0.1, 1.0), aside, tilt, within, pad };
    (format!("wall {}, {:?}", wall, neck), shell_with_neck([1.0, wall, 2.0 + 3.0 * outer], &neck))
}

/// A pipe that is nearly as wide as the shell, inside and outside, or beside the axis and nearly as far out as the shell
fn wide_neck(dice: &mut Dice) -> (String, Model) {
    let wall = dice.times(0.005, 0.1);
    let most = 0.985;
    let reach = dice.from(0.75, most);
    let aside = if dice.is_one_in(4) { dice.from(0.0, 0.2) * reach } else { 0.0 };
    let tilt = if aside == 0.0 && dice.is_one_in(2) { dice.from(0.0, 45.0) } else { 0.0 };
    // `reach` is that of the bore within the shell's inside. The outside may reach as far within the shell's outside.
    let bore = reach - aside;
    let thin = (wall * dice.from(0.8, 1.5)).min(most * (1.0 + wall) - aside - bore);
    let outer = bore + thin;
    let slope = outer * tilt.to_radians().tan();
    let out = levels(1.0 + wall, aside, outer)[0] + slope + dice.from(0.1, 1.0);
    let neck = Neck { bore, wall: thin, out, aside, tilt, within: None, pad: None };
    (format!("wall {}, {:?}", wall, neck), shell_with_neck([1.0, wall, 2.0 + 4.0 * outer / tilt.to_radians().cos()], &neck))
}

fn head_neck(dice: &mut Dice) -> (String, Model) {
    let part @ [inner, wall, crown, knuckle, _] = head(dice, [0.005, 0.1]);
    // How far the crown reaches from the axis
    let wide = (inner - knuckle) * crown / (crown - knuckle);
    let bore = dice.times(0.03, 0.6 * wide);
    // The pipe has to stand on the crown.
    let thin = (wall * dice.from(0.5, 2.0)).min(0.9 * wide - bore);
    let outer = bore + thin;
    let aside = if dice.is_one_in(2) { 0.0 } else { dice.from(0.0, 0.9 * wide - outer).max(0.0) };
    let pad = pad(dice, wall, 0.9 * wide - outer - aside);
    let is_radial = dice.is_one_in(2);
    let beside = if is_radial { 0.0 } else { aside };
    let within = dice.is_one_in(4).then(|| levels(crown, beside, outer)[1] + dice.from(0.03, 0.3));
    let [wide, thick] = pad.unwrap_or([0.0; 2]);
    let out = levels(crown + wall, beside, outer + wide)[0] + thick + dice.from(0.1, 1.0);
    let neck = Neck { bore, wall: thin, out, aside, tilt: 0.0, within, pad };
    (format!("head {:?}, radial: {}, {:?}", part, is_radial, neck), head_with_neck(part, &neck, is_radial))
}

fn weld_neck(dice: &mut Dice) -> (String, Model) {
    let bore = dice.from(0.2, 0.75);
    let pipe = dice.from(0.02, 0.08);
    let foot = bore + pipe + dice.from(0.02, 0.06);
    let count = 4 * dice.from(1.0, 6.0).round() as usize;
    // The holes have room between the hub and the rim, and beside each other.
    let hole = (0.2 * (1.0 - foot)).min(0.8 * std::f64::consts::PI / count as f64 * 0.5 * (1.0 + foot)).min(0.06);
    let circle = foot + (0.45 + 0.1 * dice.part()) * (1.0 - foot);
    let face = dice.is_one_in(2).then(|| [dice.from(bore + pipe, circle - hole - 0.02), dice.from(0.01, 0.04)]);
    let part = Flange { bore, radius: 1.0, thick: dice.from(0.06, 0.3), face, hub: Some([foot, bore + pipe, dice.from(0.05, 0.4)]), bolts: (count, circle, hole) };
    (format!("{:?}", part), flange(&part))
}

fn flat_flange(dice: &mut Dice) -> (String, Model) {
    let bore = if dice.is_one_in(2) { 0.0 } else { dice.from(0.2, 0.75) };
    let start = bore.max(0.5);
    let count = 4 * dice.from(1.0, 6.0).round() as usize;
    let hole = (0.2 * (1.0 - start)).min(0.4 * std::f64::consts::PI / count as f64 * (1.0 + start)).min(0.06);
    let circle = start + (0.5 + 0.1 * dice.part()) * (1.0 - start);
    let face = dice.is_one_in(2).then(|| [circle - hole - dice.from(0.02, 0.05), dice.from(0.01, 0.04)]);
    let part = Flange { bore, radius: 1.0, thick: dice.from(0.06, 0.3), face, hub: None, bolts: (count, circle, hole) };
    (format!("{:?}", part), flange(&part))
}

fn skirt(dice: &mut Dice) -> (String, Model) {
    let part = head(dice, [0.005, 0.05]);
    let [inner, wall, crown, knuckle, _] = part;
    // It leaves the knuckle, not the crown.
    let least = (inner - knuckle) * (crown + wall) / (crown - knuckle);
    let thin = (wall * dice.from(0.5, 1.2)).min(0.8 * (inner + wall - least));
    // It reaches farther than the head.
    let high = crown + wall - ((crown - knuckle).powi(2) - (inner - knuckle).powi(2)).sqrt();
    let ring = dice.is_one_in(2).then(|| [dice.from(0.05, 0.2), dice.from(0.02, 0.08)]);
    let length = high + ring.map_or(0.0, |ring| ring[1]) + dice.from(0.05, 1.5);
    (format!("head {:?}, skirt {} by {}, ring {:?}", part, thin, length, ring), head_with_skirt(part, [thin, length], ring))
}

const KINDS: [Kind; 8] = [
    ("shell", tube), ("head", plain_head), ("neck on a shell", shell_neck), ("wide neck on a shell", wide_neck), ("neck on a head", head_neck), ("weld neck flange", weld_neck),
    ("flat flange", flat_flange), ("skirt", skirt),
];

fn other_tube(dice: &mut Dice) -> (String, Model) {
    let (wall, length) = (dice.times(0.5, 5.0), if dice.is_one_in(2) { dice.times(0.005, 0.1) } else { dice.times(10.0, 100.0) });
    let mut maker = Maker::default();
    maker.hoop("shell", &[[1.0, 0.0], [1.0 + wall, 0.0], [1.0 + wall, length], [1.0, length]]);
    (format!("wall {}, length {}", wall, length), maker.finished("shell"))
}

/// With a sharper knuckle, a flatter or a thicker wall
fn other_head(dice: &mut Dice) -> (String, Model) {
    let part @ [inner, wall, crown, knuckle, flange] = [1.0, dice.times(0.1, 0.5), dice.from(1.0, 5.0), dice.times(0.01, 0.12), dice.times(0.001, 0.02)];
    (format!("{:?}", part), head_solid(inner, wall, crown, knuckle, flange))
}

/// Wider than the range, up to nearly tangential, or leaning more
fn other_shell_neck(dice: &mut Dice) -> (String, Model) {
    let wall = dice.times(0.005, 0.1);
    let (bore, thin) = (dice.times(0.1, 0.9), wall * dice.from(0.2, 1.0));
    let outer = bore + thin;
    let is_leaning = bore < 0.5 && dice.is_one_in(2);
    let tilt = if is_leaning { dice.from(45.0, 70.0) } else { 0.0 };
    let aside = if is_leaning { 0.0 } else { dice.from((0.75 - outer).max(0.0), 0.98 - outer).max(0.0) };
    let (slope, long) = (outer * tilt.to_radians().tan(), outer / tilt.to_radians().cos());
    let out = levels(1.0 + wall, aside, outer)[0] + slope + dice.from(0.1, 1.0);
    let neck = Neck { bore, wall: thin, out, aside, tilt, within: None, pad: None };
    (format!("wall {}, {:?}", wall, neck), shell_with_neck([1.0, wall, 2.0 + 4.0 * long], &neck))
}

/// With bolt holes that nearly touch something, and other thicknesses
fn other_flange(dice: &mut Dice) -> (String, Model) {
    let bore = dice.from(0.05, 0.9);
    let room = 1.0 - bore;
    let count = 4 * dice.from(1.0, 12.0).round() as usize;
    let hole = (dice.from(0.2, 0.48) * room).min(0.95 * std::f64::consts::PI / count as f64 * (bore + 0.5 * room));
    let part = Flange { bore, radius: 1.0, thick: dice.times(0.005, 3.0), face: None, hub: None, bolts: (count, bore + 0.5 * room, hole) };
    (format!("{:?}", part), flange(&part))
}

/// So thick that it reaches the crown
fn other_skirt(dice: &mut Dice) -> (String, Model) {
    let part = head(dice, [0.005, 0.05]);
    let [inner, wall, crown, knuckle, _] = part;
    let least = (inner - knuckle) * (crown + wall) / (crown - knuckle);
    let thin = (inner + wall - least) * dice.from(1.02, 1.5);
    let length = crown + wall - ((crown - knuckle).powi(2) - (inner - knuckle).powi(2)).sqrt() + dice.from(0.05, 1.5);
    (format!("head {:?}, skirt {} by {}", part, thin, length), head_with_skirt(part, [thin, length], None))
}

/// Parts outside of the ranges. They may be meshed or refused, but what comes out has to be one or the other.
const OTHERS: [Kind; 5] = [
    ("other shell", other_tube), ("other head", other_head), ("other neck on a shell", other_shell_neck), ("other flat flange", other_flange),
    ("other skirt", other_skirt),
];

/// What came out of all parts of one kind
struct Tally {
    elements: usize,
    /// The least and the greatest share of the estimated number of elements
    shares: [f64; 2],
    quality: f64,
    /// Whether the parts are within the ranges
    is_within: bool,
    refused: usize,
    /// Meshes that only the checker refused
    stopped: usize,
    failed: usize,
}

impl Tally {
    /// A refusal is wrong within the ranges, and outside if it doesn't say where.
    fn refuse(&mut self, what: &str, trouble: &Trouble, is_told: bool) {
        let is_stopped = matches!(trouble, Trouble::Refused(_));
        let is_right = !self.is_within && (is_stopped || matches!(trouble, Trouble::Fault(fault) if fault.place.is_some()));
        if !is_right || is_told {
            println!("{}\n  {}", what, trouble);
        }
        match (is_right, is_stopped) {
            (false, _) => self.failed += 1,
            (true, true) => self.stopped += 1,
            (true, false) => self.refused += 1,
        }
    }
}

/// Cuts a part and meshes it in both orders.
fn try_part(what: &str, model: Model, size: f64, is_told: bool, tally: &mut Tally) {
    let mut work = Work::new(model, Vec::new());
    let clock = Instant::now();
    let cuts = match decompose(&mut work, &[0], &|model, body| pipeline::strain(model, body, size, Steps::Even)) {
        Ok(cuts) => cuts,
        Err(fault) => return tally.refuse(what, &Trouble::Fault(fault), is_told),
    };
    let search = clock.elapsed().as_secs_f64();
    let pieces = work.model().topology().bodies.len();
    if is_told {
        println!("{}\n  {} pieces after {:.1} s: {:?}", what, pieces, search, cuts);
        for way in pipeline::ways(work.model(), &Request { filling: Filling::Hexes, ..Request::new(size) }) {
            let (how, strain) = way.what.unwrap_or_else(|fault| (fault.to_string(), f64::NAN));
            println!("  {}, strain {:.2}", how, strain);
        }
    }
    for order in [Order::First, Order::Second] {
        let request = Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(size)) };
        match mesh_checked(work.model(), &request) {
            Ok(checked) => {
                let own = checked.made.mesh.element_count();
                let worst = checked.accepted.solid.expect("it is solid").quality.scaled_jacobian.value;
                if is_told || tally.is_within && (worst < POOR || search > SLOW) {
                    println!(
                        "{}\n  {} pieces after {:.1} s, {:?}: {} elements after {:.1} s, the worst one has {:.4}", what, pieces, search, order, own,
                        clock.elapsed().as_secs_f64(), worst
                    );
                }
                let share = own as f64 / checked.made.estimate;
                tally.elements += own;
                tally.shares = [tally.shares[0].min(share), tally.shares[1].max(share)];
                tally.quality = tally.quality.min(worst);
            }
            Err(trouble) => tally.refuse(&format!("{}: {} pieces, {:?}", what, pieces, order), &trouble, is_told),
        }
    }
}

/// What is worse than this scaled Jacobian or takes longer than this many seconds is told, so that somebody looks at it.
const POOR: f64 = 0.2;
const SLOW: f64 = 10.0;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let number = |k: usize| arguments.get(k).map(|text| text.parse::<u64>().expect("a number"));
    let (count, seed, only) = (number(1).unwrap_or(6), number(2).unwrap_or(1), number(3));
    let mut failed = 0;
    let all = KINDS.iter().map(|kind| (kind, true)).chain(OTHERS.iter().map(|kind| (kind, false)));
    for ((name, make), is_within) in all.filter(|own| arguments.first().is_none_or(|wanted| own.0.0 == wanted)) {
        let start = Instant::now();
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        (0..10).for_each(|_| drop(dice.part()));
        let mut tally = Tally { elements: 0, shares: [f64::INFINITY, 0.0], quality: f64::INFINITY, is_within, refused: 0, stopped: 0, failed: 0 };
        // Those outside of the ranges take the most time.
        let count = if arguments.is_empty() && !is_within { count / 3 } else { count };
        for case in 0..count {
            let size = dice.from(0.1, 0.35);
            let (what, model) = make(&mut dice);
            if only.is_none_or(|only| only == case) {
                try_part(&format!("{} {}: size {:.3}, {}", name, case, size, what), model, size, only.is_some(), &mut tally);
            }
        }
        println!(
            "{}: {} parts, {} refused, {} meshes stopped by the checker, {} elements, {:.2} to {:.2} of the estimates, scaled Jacobians from {:.3}, {:.1} s",
            name, count, tally.refused, tally.stopped, tally.elements, tally.shares[0], tally.shares[1], tally.quality, start.elapsed().as_secs_f64()
        );
        failed += tally.failed;
    }
    assert!(failed == 0, "{} failed", failed);
}
