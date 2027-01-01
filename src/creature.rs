//! Port of parity/swift/Creature.swift: what every kind of animal is to
//! the scene. A species is one file with a `Species` and a type that is a
//! `Creature`; the scene, the options and the other animals know no more of it.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use crate::core::*;
use crate::habitat::SceneKind;
use crate::pen::{Patch, Pen};
use crate::room::Room;

/// Where a kind of animal lives: in open water, or on the floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Realm {
    /// swims anywhere there is water
    Water,
    /// needs a floor to stand on: it is not in a scene without one
    Floor,
}

/// How a kind of animal is described to the scene and the options.
#[derive(Debug)]
pub struct Species {
    /// "seahorse": what it is called everywhere in the code
    pub key: &'static str,
    /// "Seahorse"
    pub title: &'static str,
    /// one sentence for a tooltip
    pub about: &'static str,
    /// whether it swims or walks
    pub realm: Realm,
    /// the scenes it is in until the user says otherwise
    pub home: &'static [SceneKind],
    /// across its body in world units, on the reef, before any option
    pub size: f32,
    /// the same in a scene where it is not `size` times how large animals are
    /// there next to the reef: a crab of the tank is as large as one of the
    /// reef, where a fish is smaller
    pub sizes: &'static [(SceneKind, f32)],
    /// how many there can be at most, 1 to 9
    pub most: usize,
    /// how many parts one animal draws with, 1 to 64: a part gets a rim of its
    /// own where it lies on another
    pub parts: usize,
    /// how hard it is to push aside when it is in another's way: a fish is 1,
    /// a crab 3, a jellyfish 0.4
    pub heft: f32,
    /// what about it the user can turn
    pub knobs: &'static [Knob],
    /// how many of it a scene has until the user says otherwise, and how far
    /// from one size, where that is not one
    pub crowds: &'static [(SceneKind, Crowd)],
}

impl Species {
    /// Whether it is in a scene until the user says otherwise.
    pub fn at_home(&self, kind: SceneKind) -> bool {
        self.home.contains(&kind)
    }

    /// How many of it a scene has until the user says otherwise.
    pub fn crowd(&self, kind: SceneKind) -> Crowd {
        self.crowds.iter().find(|(k, _)| *k == kind).map_or(Crowd { count: 1, spread: 0.0 }, |(_, c)| *c)
    }
}

/// How many there are of a kind, and how far they are from one size, 0 to 1
/// either way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crowd {
    pub count: usize,
    pub spread: f32,
}

/// One thing about a species the user can turn.
#[derive(Debug)]
pub struct Knob {
    /// "tail"
    pub key: &'static str,
    /// one sentence about what it does
    pub about: &'static str,
    pub kind: KnobKind,
    pub storage: Storage,
}

/// Most keys use the species name plus the knob name. Earlier settings
/// kept their own names, and a two-way choice can be stored as a flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    Prefixed,
    Key(&'static str),
    Flag(&'static str),
    Tool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KnobKind {
    /// Next to the usual: 0 is the usual, and the range holds 0. The animal is
    /// given 1 + the value, after the spread.
    Amount(f32, f32),
    /// A value of its own within the first two, the third until the user says
    /// otherwise. The animal is given it as it is, the spread added to it and
    /// the sum kept in the range.
    Level(f32, f32, f32),
    /// one of these words; the first is the default
    Choice(&'static [&'static str]),
}

/// The day outside. The scene never reads the system clock: whoever shows it
/// sets this.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Day {
    /// 0 up to 24, local time
    pub hour: f32,
    /// of the year, 1 to 366
    pub day: i32,
}

impl Default for Day {
    fn default() -> Day {
        Day { hour: 12.0, day: 172 }
    }
}

impl Day {
    /// 0 in daylight, 1 at night, easing over dawn (6 to 7) and dusk (19 to 20).
    pub fn night(&self) -> f32 {
        let h = self.hour - 24.0 * (self.hour / 24.0).floor();
        1.0 - smooth(6.0, 7.0, h) + smooth(19.0, 20.0, h)
    }
}

/// What another animal looks like from outside.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    /// its `Species::key`
    pub species: &'static str,
    /// the same for the whole life of the animal, and no other has it
    pub id: usize,
    pub pos: V3,
    pub vel: V3,
    /// a unit vector: where its front points
    pub facing: V3,
    /// across its body, as its species means it
    pub size: f32,
    /// how thick its trunk is, from the line through its middle
    pub radius: f32,
    /// half its length along `facing`, the rounded ends not counted: 0 for something round
    pub reach: f32,
    /// how hard it is to push aside
    pub heft: f32,
    /// whether it walks on the floor
    pub on_floor: bool,
    /// 0 calm to 1 threatening, as a crab with its claws up
    pub alarm: f32,
    /// a word its species uses for what it is doing now; "" if it says nothing
    pub mood: &'static str,
}

impl Body {
    /// The line through the middle of its trunk, front end first.
    pub fn spine(&self) -> (V3, V3) {
        (self.pos + self.facing * self.reach, self.pos - self.facing * self.reach)
    }

    /// How far its trunk is from another's, below 0 where the two are in one
    /// another; of two that walk, across the floor.
    pub fn gap(&self, o: &Body) -> f32 {
        let (a, b) = (self.spine(), o.spine());
        let (pa, pb) = closest(a.0, a.1, b.0, b.1);
        let mut d = pb - pa;
        if self.on_floor && o.on_floor {
            d.y = 0.0;
        }
        length(d) - self.radius - o.radius
    }

    /// How far its trunk is from a ball at `p`, below 0 where the ball is in it.
    pub fn gap_to(&self, p: V3, radius: f32) -> f32 {
        length(p - self.on_spine(p)) - self.radius - radius
    }

    /// Where a point that is within `margin` of its trunk goes to be out of
    /// it; None if it is not in it.
    pub fn clear(&self, p: V3, margin: f32) -> Option<V3> {
        let n = self.on_spine(p);
        let off = p - n;
        let (len, r) = (length(off), self.radius + margin);
        if len.partial_cmp(&r) != Some(std::cmp::Ordering::Less) {
            return None;
        }
        Some(n + (if len > 1e-5 { off / len } else { v3(0.0, 1.0, 0.0) }) * r)
    }

    fn on_spine(&self, p: V3) -> V3 {
        let (front, back) = self.spine();
        let d = back - front;
        let l2 = length_squared(d);
        if l2 > 1e-12 {
            front + d * clamp01(dot(p - front, d) / l2)
        } else {
            self.pos
        }
    }
}

/// The nearest points of two segments, either of which may be a single point.
pub fn closest(p1: V3, q1: V3, p2: V3, q2: V3) -> (V3, V3) {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    let tiny: f32 = 1e-8;
    if a <= tiny && e <= tiny {
        return (p1, p2);
    }
    let (mut s, mut t) = (0.0f32, 0.0f32);
    if a <= tiny {
        t = clamp01(f / e);
    } else {
        let c = dot(d1, r);
        if e <= tiny {
            s = clamp01(-c / a);
        } else {
            let b = dot(d1, d2);
            let den = a * e - b * b;
            s = if den > tiny { clamp01((b * f - c * e) / den) } else { 0.0 };
            t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = clamp01(-c / a);
            } else if t > 1.0 {
                t = 1.0;
                s = clamp01((b - c) / a);
            }
        }
    }
    (p1 + d1 * s, p2 + d2 * t)
}

/// Events collected until every animal has had its step.
#[derive(Default)]
pub struct Stirred {
    sand: RefCell<Vec<Stir>>,
    sounds: RefCell<Vec<Sound>>,
}

pub struct Sound {
    pub kind: String,
    pub at: V3,
    pub force: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Stir {
    pub at: V3,
    pub force: f32,
    pub dig: bool,
}

impl Stirred {
    /// Hands over each place stirred since the last time, and forgets them.
    pub fn take(&self) -> Vec<Stir> {
        self.sand.take()
    }

    pub fn hear(&self) -> Vec<Sound> {
        self.sounds.take()
    }
}

/// Everything an animal is told about the scene on each step.
pub struct World {
    /// seconds since the scene began
    pub time: f32,
    pub day: Day,
    pub scene: SceneKind,
    pub room: Rc<Room>,
    /// which way the water as a whole is going, and how fast
    pub current: V3,
    /// every animal in the water now, the same order on every step: where each
    /// is now, those that have had their step in this tick among them
    pub bodies: Vec<Body>,
    /// the way the light comes from: a unit vector towards it
    pub light: V3,
    pub stirred: Rc<Stirred>,
}

impl World {
    /// Raises silt from the sand under this place, 0 to 1 how much, and where
    /// it is dug into, grains too and a hollow that slowly fills in again;
    /// nothing where there is no bare sand.
    pub fn stir(&self, at: V3, force: f32, dig: bool) {
        let mut list = self.stirred.sand.borrow_mut();
        if at.x.is_finite() && at.z.is_finite() && !force.is_nan() && list.len() < 64 {
            list.push(Stir { at, force: clampf(force, 0.0, 1.0), dig });
        }
    }

    pub fn sound(&self, kind: &str, at: V3, force: f32) {
        let mut sounds = self.stirred.sounds.borrow_mut();
        if at.is_finite() && !force.is_nan() && sounds.len() < 64 {
            sounds.push(Sound { kind: kind.chars().take(16).collect(), at, force: clamp01(force) });
        }
    }

    /// Every animal but this one.
    pub fn others(&self, id: usize) -> impl Iterator<Item = &Body> {
        self.bodies.iter().filter(move |b| b.id != id)
    }

    /// The nearest other animal to `p` that passes `test`.
    pub fn nearest(&self, p: V3, not: usize, test: impl Fn(&Body) -> bool) -> Option<&Body> {
        let mut best = None;
        let mut best_d = f32::MAX;
        for b in self.others(not).filter(|b| test(b)) {
            let d = length_squared(b.pos - p);
            if d < best_d {
                best_d = d;
                best = Some(b);
            }
        }
        best
    }
}

/// What an animal is given when it is made.
pub struct Birth<'a> {
    /// which one of its kind, from 0
    pub index: usize,
    /// its `Body::id`
    pub id: usize,
    /// its own dice, the same for the same scene every time: for everything random
    pub dice: Rng,
    /// across its body, as it will be set
    pub size: f32,
    /// the scene as it is when the animal is made
    pub world: &'a World,
    /// those of its kind already made, in order
    pub kin: &'a [Box<dyn Creature>],
    /// whether the scene was asked to begin with everyone anywhere they might
    /// be, not where it puts each
    pub scattered: bool,
}

/// An animal: one type for each species. One is made for each that may be
/// shown and lives as long as the scene.
pub trait Creature: Any {
    fn pos(&self) -> V3;
    fn set_pos(&mut self, p: V3);
    fn vel(&self) -> V3;
    /// a unit vector: where its front points
    fn facing(&self) -> V3;
    /// across its body, as the options and the spread set it
    fn size(&self) -> f32;
    /// may rebuild what depends on it
    fn set_size(&mut self, size: f32);

    /// how thick its trunk is, from the line through its middle
    fn radius(&self) -> f32 {
        0.5 * self.size()
    }

    /// half its length along `facing`, the rounded ends not counted
    fn reach(&self) -> f32 {
        0.0
    }

    /// 0 calm to 1 threatening
    fn alarm(&self) -> f32 {
        0.0
    }

    /// a word for what it is doing now, for others to read
    fn mood(&self) -> &'static str {
        ""
    }

    /// Where a point within `margin` of its body goes to be out of it; None if
    /// it is not in it.
    fn push_out(&self, p: V3, margin: f32) -> Option<V3>;

    /// An amount knob, 1 the usual; or a level knob, as it is.
    fn set(&mut self, _knob: &str, _value: f32) {}
    /// A choice knob: one of its words.
    fn choose(&mut self, _knob: &str, _word: &str) {}
    /// `dt` seconds of its life, 1/60 or less.
    fn step(&mut self, dt: f32, world: &World);
    /// Its kind has just been switched on: every one of them, in the water or
    /// not, is told once.
    fn wake(&mut self, _world: &World) {}

    /// Moved out of another it ran into, or back into the room, once every
    /// animal has had its step: what it does not move, the other one does.
    fn shove(&mut self, by: V3) {
        let p = self.pos();
        self.set_pos(p + by);
    }

    /// Draws it, as `pen.cam` sees it.
    fn draw(&self, pen: &mut Pen, world: &World);
    /// The character and colour of one of its cells, once everything is drawn.
    fn cell(&self, patch: &Patch) -> (u8, V3);

    /// Itself, for one of its own kind to look at closely.
    fn as_any(&self) -> &dyn Any;
}

/// An animal as the place and the other animals see it move: never a number
/// that is not one, or out of all measure. It pushes aside what grows there.
#[derive(Clone, Copy)]
pub struct Mover<'a> {
    animal: &'a dyn Creature,
    /// the last place it was that was a place at all
    last: V3,
}

impl<'a> Mover<'a> {
    pub fn new(animal: &'a dyn Creature, last: V3) -> Mover<'a> {
        Mover { animal, last }
    }

    pub fn pos(&self) -> V3 {
        let p = self.animal.pos();
        if placed(p) {
            p
        } else {
            self.last
        }
    }

    pub fn vel(&self) -> V3 {
        let v = self.animal.vel();
        if length_squared(v) < 1e4 {
            v
        } else {
            V3::ZERO
        }
    }

    pub fn push_out(&self, p: V3, margin: f32) -> Option<V3> {
        self.animal.push_out(p, margin).filter(|q| length_squared(*q - p) < 16.0)
    }
}

/// In or near the room: no animal is a hundred units from it.
pub fn placed(p: V3) -> bool {
    p.x.abs() < 100.0 && p.y.abs() < 100.0 && p.z.abs() < 100.0
}

/// A length that can be one, or none.
pub fn measure(x: f32) -> f32 {
    if (0.0..100.0).contains(&x) {
        x
    } else {
        0.0
    }
}

/// A direction of about unit length as it is, any other made so.
pub fn unit(f: V3) -> V3 {
    let l2 = length_squared(f);
    if l2 > 0.25 && l2 < 4.0 {
        f
    } else if l2 > 1e-12 && l2 < f32::INFINITY {
        f / l2.sqrt()
    } else {
        v3(1.0, 0.0, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(id: usize, pos: V3, reach: f32) -> Body {
        Body {
            species: "fish",
            id,
            pos,
            vel: V3::ZERO,
            facing: v3(1.0, 0.0, 0.0),
            size: 1.0,
            radius: 0.2,
            reach,
            heft: 1.0,
            on_floor: false,
            alarm: 0.0,
            mood: "",
        }
    }

    #[test]
    fn trunks_are_as_far_apart_as_their_nearest_points() {
        let (a, b) = (body(1, V3::ZERO, 0.5), body(2, v3(1.5, 0.0, 0.0), 0.5));
        assert!((a.gap(&b) - 0.1).abs() < 1e-5);
        assert!((a.gap_to(v3(0.3, 0.5, 0.0), 0.1) - 0.2).abs() < 1e-5);
        let out = a.clear(v3(0.1, 0.1, 0.0), 0.1).expect("in it");
        assert!((out.y - 0.3).abs() < 1e-5 && (out.x - 0.1).abs() < 1e-5);
        assert!(a.clear(v3(0.0, 0.5, 0.0), 0.1).is_none());
        // both a single point
        assert_eq!(closest(V3::ZERO, V3::ZERO, v3(1.0, 0.0, 0.0), v3(1.0, 0.0, 0.0)).1, v3(1.0, 0.0, 0.0));
    }

    #[test]
    fn night_falls_between_seven_and_eight() {
        let at = |hour: f32| Day { hour, day: 1 }.night();
        assert_eq!((at(12.0), at(23.0), at(2.0), at(26.0)), (0.0, 1.0, 1.0, 1.0));
        assert!(at(19.5) > 0.4 && at(19.5) < 0.6);
    }
}
