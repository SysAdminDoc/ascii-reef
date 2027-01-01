//! Port of parity/swift/Fish.swift.

use std::rc::Rc;

use crate::cellbuffer::{rim_glyph, stroke_glyph, Vtx};
use crate::core::*;
use crate::creature::{closest, Birth, Body, Creature, Knob, KnobKind, Realm, Species, Storage, World};
use crate::habitat::SceneKind;
use crate::pen::{Patch, Pen};
use crate::room::{Landmark, LandmarkKind, Room};

pub static SPECIES: Species = Species {
    key: "fish",
    title: "Fish",
    about: "The clownfish.",
    realm: Realm::Water,
    home: &[SceneKind::Reef],
    size: 1.2,
    sizes: &[],
    most: 9,
    parts: 3,
    heft: 1.0,
    knobs: &[Knob {
        key: "lowest",
        storage: Storage::Key("lowest"),
        about: "How far down the fish swims, as a share of its highest level. 0.00 lets it go all the way down, 1.00 keeps it at the top.",
        kind: KnobKind::Level(0.0, 1.0, 0.0),
    }],
    crowds: &[],
};

const RAYS: usize = 1;
const DOT_EYE: usize = 2;

/// Where a fish swims, from the room and its own size.
struct Water<'a> {
    room: &'a Room,
    k: f32,
    lowest: f32,
    shelter: Option<Landmark>,
    bodies: &'a [Body],
    crab: Option<&'a Body>,
    y_lo: f32,
    wall: Option<f32>,
    eye: V3,
    top: f32,
    half_w: f32,
    z_lo: f32,
    z_hi: f32,
    home: f32,
}

impl<'a> Water<'a> {
    fn new(room: &'a Room, size: f32, lowest: f32, shelter: Option<Landmark>, bodies: &'a [Body]) -> Self {
        let half_w = room.half_width(0.0);
        Self {
            room,
            k: size / 1.2,
            lowest,
            shelter,
            bodies,
            crab: None,
            y_lo: 0.25 * size,
            wall: room.enclosed().then_some(half_w),
            eye: room.eye(),
            top: room.ceiling(0.0),
            half_w,
            z_lo: room.depth().0 + if room.enclosed() { 0.35 } else { 1.6 },
            z_hi: room.depth().1 - 0.3,
            home: shelter.map_or(1.0, |l| l.across.0),
        }
    }

    fn ceiling(&self, z: f32) -> f32 {
        if self.room.enclosed() {
            self.room.ceiling(z) - 0.72 * self.k
        } else {
            mx(self.room.ceiling(z) - 0.66, self.y_lo + 0.45)
        }
    }

    fn fit(&self, p: V3, side: f32) -> V3 {
        let xr = self.room.half_width(p.z) - side * self.k;
        if self.room.enclosed() {
            let y = mn(mx(p.y, self.bed(p.x, p.z)), self.ceiling(p.z));
            return v3(clampf(p.x, -xr, xr), y, clampf(p.z, self.z_lo, self.z_hi));
        }
        let xr = mx(xr, 0.3);
        let y = mn(mx(p.y, self.room.floor(p.x, p.z) + self.y_lo), self.ceiling(p.z));
        v3(clampf(p.x, -xr, xr), y, p.z)
    }

    /// Clear the crown of the anemone, the clam, and any walkers.
    fn bed(&self, x: f32, z: f32) -> f32 {
        let spread = self.shelter.map_or(f32::MAX, |l| l.spread(x, z));
        let mut y = self.y_lo
            + mx(self.room.floor(x, z), self.room.over(x, z))
            + mx(0.55 - self.y_lo, 0.0) * smooth(1.3, 0.5, spread);
        for c in self.bodies.iter().filter(|c| c.on_floor) {
            let (dx, dz) = (x - c.pos.x, z - c.pos.z);
            y = mx(y, c.pos.y + 0.62 * self.k * smooth(0.8, 0.3, (dx * dx + dz * dz).sqrt()));
        }
        y
    }

    fn floor(&self, x: f32, z: f32) -> f32 {
        lerp(self.bed(x, z), self.ceiling(z), self.lowest)
    }

    /// The two ends of the range come up more often than the middle.
    fn level(&self, p: V3, u: f32) -> V3 {
        let share = lerp(self.lowest, 1.0, 0.5 - 0.5 * (PI * u).cos());
        v3(p.x, lerp(self.bed(p.x, p.z), p.y, share), p.z)
    }
}

pub const ORANGE: V3 = rgb(255.0, 126.0, 26.0);
pub const DEEP: V3 = rgb(230.0, 72.0, 20.0);
pub const FACE: V3 = rgb(255.0, 172.0, 62.0);
pub const WHITE: V3 = rgb(250.0, 248.0, 240.0);
pub const DARK: V3 = rgb(104.0, 80.0, 148.0);
pub const RIM_TINT: V3 = rgb(208.0, 224.0, 255.0);
pub const EYE_TINT: V3 = rgb(255.0, 236.0, 170.0);
pub const RAMP: &[u8] = b"-=+#@&%8BQ$";

// half height of the body along its length (0 = nose, 1 = root of the tail)
const PROF_S: [f32; 12] = [0.0, 0.02, 0.06, 0.12, 0.20, 0.30, 0.42, 0.55, 0.68, 0.80, 0.90, 1.0];
const PROF_H: [f32; 12] = [0.0, 0.074, 0.124, 0.168, 0.206, 0.236, 0.248, 0.236, 0.194, 0.132, 0.086, 0.070];
pub const EYE_AT: V3 = v3(0.5 - 0.09, 0.055, 0.0);
pub const EYE_R: f32 = 0.044;
pub const PUPIL_TINT: V3 = rgb(74.0, 64.0, 124.0);

pub fn half_height(s: f32) -> f32 {
    if s <= 0.0 {
        return 0.0;
    }
    if s >= 1.0 {
        return PROF_H[PROF_H.len() - 1];
    }
    let mut i = 1;
    while PROF_S[i] < s {
        i += 1;
    }
    let t = (s - PROF_S[i - 1]) / (PROF_S[i] - PROF_S[i - 1]);
    lerp(PROF_H[i - 1], PROF_H[i], t)
}

/// A plump head that thins out towards the tail.
pub fn half_width(s: f32) -> f32 {
    half_height(s) * (0.68 - 0.38 * mn(s, 1.0))
}

/// Colour of the skin at a point of the unbent body. The mark is 1 on the
/// iris, 2 on the pupil, 3 on the dark edge of a bar and 4 on the mouth.
pub fn skin(lp: V3) -> (V3, i32) {
    let s = 0.5 - lp.x;
    let h = mx(half_height(s), 1e-3);
    let v = clampf(lp.y / h, -1.0, 1.0);

    let ex = lp.x - EYE_AT.x;
    let ey = lp.y - EYE_AT.y;
    let ed = (ex * ex + ey * ey).sqrt();
    if ed < EYE_R * 0.5 {
        return (PUPIL_TINT, 2);
    }
    if ed < EYE_R {
        return (EYE_TINT, 1);
    }

    // the mouth: a slit round the tip of the snout, corners turned down
    if s < 0.036 && (lp.y - (-0.010 - 0.35 * s)).abs() < 0.010 {
        return (DARK, 4);
    }

    // three white bars, each edged in dark
    let d1 = (s - (0.222 - 0.030 * v)).abs() - 0.046;
    let d2 = (s - (0.535 - 0.045 * (1.0 - v * v))).abs() - (0.058 + 0.012 * v);
    let d3 = (s - 0.885).abs() - 0.030;
    let d = mn(d1, mn(d2, d3));
    if d < 0.0 {
        return (WHITE, 0);
    }
    if d < 0.011 {
        return (DARK, 3);
    }

    let mut c = lerp3(DEEP, ORANGE, smooth(-1.4, 0.2, v));
    c = lerp3(c, FACE, smooth(0.17, 0.02, s) * 0.8);
    (c, 0)
}

pub fn fin_color(q: f32) -> V3 {
    if q < 0.5 {
        return lerp3(DEEP, ORANGE, q * 2.0);
    }
    if q < 0.62 {
        return lerp3(ORANGE, DARK, (q - 0.5) / 0.12);
    }
    if q < 0.84 {
        return DARK;
    }
    RIM_TINT
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leg {
    Cruise,
    ToRest,
    Resting,
    Approach,
    Gazing,
    Visit,
    Peering,
}

/// A clownfish: a bending body of revolution plus fins made of single rays.
pub struct Fish {
    /// body length in world units
    pub size: f32,
    lowest: f32,
    dice: Rng,
    id: usize,
    room: Rc<Room>,
    shelter: Option<Landmark>,
    visiting: Option<usize>,
    pub pos: V3,
    pub vel: V3,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub yaw_rate: f32,
    pub bend: f32,
    pub speed: f32,
    pub effort: f32,
    pub hz: f32,
    pub phase: f32,
    pub pect: f32,
    pub f: V3,
    pub u: V3,
    pub s: V3,

    target: V3,
    leg: Leg,
    leg_count: i32,
    since_approach: i32,
    since_crab: i64,
    crab_side: f32,
    rest_left: f32,
    leg_effort: f32,
    leg_time: f32,
}

impl Fish {
    pub fn new(birth: Birth<'_>) -> Fish {
        let room = &birth.world.room;
        let shelter = room.landmarks_of(LandmarkKind::Shelter).next().copied();
        let size = birth.size;
        let i = birth.index;
        let k = size / 1.2;
        let start = room
            .landmarks_of(LandmarkKind::Start(Realm::Water))
            .next()
            .map_or_else(|| room.fit(room.eye(), 0.0), |l| l.at);
        let water = Water::new(room, size, 0.0, shelter, &[]);
        let pos = if i == 0 {
            start
        } else {
            let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
            let offset = v3(side * 0.7 * k * i.div_ceil(2) as f32, 0.25 * k * i as f32, -0.3 * k * i as f32);
            water.fit(start + offset, 0.9)
        };
        let mut fish = Fish {
            size,
            lowest: 0.0,
            dice: birth.dice,
            id: birth.id,
            room: Rc::clone(room),
            shelter,
            visiting: None,
            pos,
            vel: V3::ZERO,
            yaw: PI,
            pitch: 0.0,
            roll: 0.0,
            yaw_rate: 0.0,
            bend: 0.0,
            speed: 0.25,
            effort: 0.4,
            hz: 1.2,
            phase: 0.0,
            pect: 0.0,
            f: v3(-1.0, 0.0, 0.0),
            u: v3(0.0, 1.0, 0.0),
            s: v3(0.0, 0.0, -1.0),
            target: v3(-0.8, 1.2, 0.3),
            leg: Leg::Cruise,
            leg_count: 0,
            since_approach: 0,
            since_crab: 0,
            crab_side: 1.0,
            rest_left: 0.0,
            leg_effort: 0.6,
            leg_time: 0.0,
        };
        if birth.scattered {
            fish.scatter(&water);
        }
        fish
    }

    /// Name of what the fish is doing, for debugging output.
    pub fn leg_name(&self) -> &'static str {
        match self.leg {
            Leg::Cruise => "cruise",
            Leg::ToRest => "toRest",
            Leg::Resting => "resting",
            Leg::Approach => "approach",
            Leg::Gazing => "gazing",
            Leg::Visit => "visit",
            Leg::Peering => "peering",
        }
    }

    /// Pick the horizontal coordinate before the depth, then fit the point into view.
    fn scatter(&mut self, b: &Water) {
        let somewhere = |rng: &mut Rng| {
            let w = b.wall.unwrap_or(b.half_w);
            let p = b.fit(v3(rng.range(-w, w), 0.0, rng.range(b.z_lo, b.z_hi)), 0.9);
            b.level(v3(p.x, b.ceiling(p.z), p.z), rng.uni())
        };
        self.pos = somewhere(&mut self.dice);
        self.target = somewhere(&mut self.dice);
        let ahead = if self.target.x > self.pos.x { 0.0 } else { PI };
        self.yaw = wrap_angle(ahead + self.dice.range(-0.5, 0.5));
        self.f = v3(self.yaw.cos(), 0.0, self.yaw.sin());
        self.s = cross(self.f, self.u);
        self.phase = self.dice.range(0.0, TAU);
        // the look through the glass is not always the first thing it does
        self.leg_count = self.dice.int(2) as i32;
        self.since_approach = self.dice.int(5) as i32;
        self.since_crab = self.dice.int(8);
    }

    /// In a tank: to and fro through all of it, a rest by the grass, a look
    /// at the crab, a look through the glass.
    fn pick_in_tank(&mut self, b: &Water, wall: f32) {
        let mid = (b.y_lo + b.top) / 2.0;
        if self.leg == Leg::Gazing || self.leg == Leg::Peering {
            let side: f32 = if self.pos.x > 0.0 { -1.0 } else { 1.0 };
            let x = side * self.dice.range(0.2, 0.7) * wall;
            let y = self.dice.range(mid - 0.2, mid + 0.3);
            self.target = b.fit(v3(x, y, b.z_lo + 0.3), 0.9);
            self.target.y = mx(self.target.y, b.floor(self.target.x, self.target.z));
            self.leg = Leg::Cruise;
            self.leg_effort = self.dice.range(0.45, 0.6);
            return;
        }
        self.since_crab += 1;
        if let Some(c) = b.crab.filter(|_| self.since_crab > 7) {
            self.since_crab = -self.dice.int(6);
            self.crab_side = if self.pos.x > c.pos.x { 1.0 } else { -1.0 };
            self.target = self.beside(c.pos);
            self.visiting = Some(c.id);
            self.leg = Leg::Visit;
            self.leg_effort = self.dice.range(0.4, 0.55);
            return;
        }
        if self.leg_count == 1 || (self.since_approach > 5 && self.dice.uni() < 0.25) {
            self.since_approach = 0;
            let x = self.dice.range(-0.25, 0.25) * wall;
            let y = b.eye.y + self.dice.range(-0.25, -0.05);
            self.target = v3(x, y, b.z_hi);
            self.leg = Leg::Approach;
            self.leg_effort = self.dice.range(0.4, 0.55);
            return;
        }
        let nooks: Vec<_> = b.room.landmarks_of(LandmarkKind::Nook).map(|l| l.at).collect();
        if !nooks.is_empty() && self.dice.uni() < 0.2 {
            let nook = nooks[self.dice.int(nooks.len() as i64) as usize];
            let x = self.dice.range(-0.1, 0.1);
            let y = self.dice.range(-0.1, 0.1);
            self.target = b.fit(nook + v3(x, y, 0.0), 0.9);
            self.target.y = mx(self.target.y, b.floor(self.target.x, self.target.z));
            self.leg = Leg::ToRest;
            self.leg_effort = self.dice.range(0.35, 0.5);
            return;
        }
        for _ in 0..10 {
            let x = self.dice.range(-wall, wall);
            let z = self.dice.range(b.z_lo, b.z_hi);
            let t = b.fit(v3(x, 0.0, z), 0.9);
            self.target = b.level(v3(t.x, b.ceiling(t.z), t.z), self.dice.uni());
            // mostly from one end of the tank towards the other, so it shows its side
            let d = self.target - self.pos;
            if d.x.abs() > 0.45 * wall && d.x.abs() > 1.5 * d.z.abs() {
                break;
            }
        }
        self.leg = Leg::Cruise;
        self.leg_effort = self.dice.range(0.4, 0.75);
    }

    fn pick_target(&mut self, b: &Water) {
        self.leg_count += 1;
        self.since_approach += 1;
        self.leg_time = 0.0;
        self.rest_left = self.dice.range(3.5, 9.0);
        if let Some(wall) = b.wall {
            self.pick_in_tank(b, wall);
            return;
        }

        if self.leg == Leg::Gazing || self.leg == Leg::Peering {
            // done looking: turn round and go back in among the arms
            let side: f32 = if self.pos.x > 0.0 { -1.0 } else { 1.0 };
            let x = side * self.dice.range(0.1, 0.6) * b.home;
            let y = self.dice.range(1.1, 1.5);
            let z = self.dice.range(0.2, 0.8);
            self.target = v3(x, y, z);
            self.leg = Leg::Cruise;
            self.leg_effort = self.dice.range(0.45, 0.6);
            return;
        }

        // and now and then it goes to see what the crab is up to
        self.since_crab += 1;
        if let Some(c) = b.crab.filter(|_| self.since_crab > 9) {
            self.since_crab = -self.dice.int(8);
            self.crab_side = if self.pos.x > c.pos.x { 1.0 } else { -1.0 };
            self.target = self.beside(c.pos);
            self.visiting = Some(c.id);
            self.leg = Leg::Visit;
            self.leg_effort = self.dice.range(0.4, 0.55);
            return;
        }

        // Now and then swim straight up to the glass and have a look at
        // whoever is out there.
        if self.leg_count == 1 || (self.since_approach > 4 && self.dice.uni() < 0.25) {
            self.since_approach = 0;
            let x = self.dice.range(-0.22, 0.22);
            // as close as it can come and still turn round inside the view
            let z = mn(self.dice.range(2.0, 2.35), b.eye.z * (1.0 - 0.86 / b.half_w));
            // a third of the way up from eye level, so the whole face fits
            let k = (b.eye.z - z) / b.eye.z;
            let y = b.eye.y + (b.top - b.eye.y) * k * self.dice.range(0.3, 0.4);
            self.target = b.fit(v3(x, 0.0, z), 0.5);
            self.target.y = y;
            self.leg = Leg::Approach;
            self.leg_effort = self.dice.range(0.4, 0.55);
            return;
        }

        let mut best = self.target;
        let mut rest = false;
        for _ in 0..14 {
            let r = self.dice.uni();
            let mut t: V3;
            let mut is_rest = false;
            if r < 0.2 {
                // a quiet place among the arms
                let x = self.dice.range(-0.6, 0.6) * b.home;
                let y = self.dice.range(1.05, 1.35);
                let z = self.dice.range(0.35, 0.85);
                t = v3(x, y, z);
                is_rest = true;
            } else if r < 0.68 {
                // around and above the anemone
                let x = self.dice.range(-1.2, 1.2) * b.home;
                let y = self.dice.range(1.1, 1.9);
                let z = self.dice.range(0.0, 1.05);
                t = v3(x, y, z);
            } else {
                // out into open water
                let x = self.dice.range(-b.half_w, b.half_w);
                let y = self.dice.range(1.1, b.top);
                let z = self.dice.range(b.z_lo, b.z_hi);
                t = v3(x, y, z);
            }
            t = b.fit(t, 0.9);
            // All three kinds of place start about as high as a wide
            // screen has room for, so `fit` used to bring nearly every one
            // down to that one height, and there the fish stayed. What comes
            // out of `fit` is the top of the range now.
            t = b.level(t, self.dice.uni());
            best = t;
            rest = is_rest;
            let d = t - self.pos;
            let hl = (d.x * d.x + d.z * d.z).sqrt();
            if length(d) > 0.8 && d.x.abs() > 0.6 * hl {
                break;
            }
        }
        self.target = best;
        self.leg = if rest { Leg::ToRest } else { Leg::Cruise };
        self.leg_effort = if rest { self.dice.range(0.35, 0.5) } else { self.dice.range(0.42, 0.85) };
    }

    /// Where to hang to look at the crab: off to one side, nose just over it.
    fn beside(&self, c: V3) -> V3 {
        let k = self.size / 1.2;
        v3(c.x + self.crab_side * 0.8 * k, c.y + 0.62 * k, c.z + 0.2 * k)
    }

    fn update(&mut self, dt: f32, t: f32, b: &Water) {
        self.leg_time += dt;
        if self.leg == Leg::Visit || self.leg == Leg::Peering {
            match b.crab {
                Some(c) => self.target = self.beside(c.pos),
                None => self.pick_target(b),
            }
        }
        let k = self.size / 1.2;
        let mut to = self.target - self.pos;
        let mut dist = length(to) / k;

        match self.leg {
            Leg::Resting | Leg::Gazing => {
                self.rest_left -= dt;
                if self.rest_left <= 0.0 {
                    self.pick_target(b);
                }
            }
            Leg::ToRest => {
                if dist < 0.26 {
                    self.leg = Leg::Resting;
                } else if self.leg_time > 24.0 || self.taken(b.bodies) {
                    self.pick_target(b);
                }
            }
            Leg::Approach => {
                if dist < 0.3 || self.leg_time > 20.0 {
                    self.leg = Leg::Gazing;
                    self.rest_left = self.dice.range(3.5, 6.0);
                }
            }
            Leg::Visit => {
                if dist < 0.3 || self.leg_time > 20.0 {
                    self.leg = Leg::Peering;
                    self.rest_left = self.dice.range(4.0, 7.0);
                }
            }
            Leg::Peering => {
                self.rest_left -= dt;
                if b.crab.is_some_and(|c| c.alarm > 0.5) {
                    // claws up: it bolts for the anemone
                    self.pick_target(b);
                    self.leg_effort = 0.85;
                    self.effort = 0.9;
                } else if self.rest_left <= 0.0 {
                    self.pick_target(b);
                }
            }
            Leg::Cruise => {
                if dist < 0.34 || self.leg_time > 22.0 || self.taken(b.bodies) {
                    self.pick_target(b);
                }
            }
        }
        let resting = self.leg == Leg::Resting || self.leg == Leg::Gazing || self.leg == Leg::Peering;
        to = self.target - self.pos;
        dist = length(to) / k;

        let hl = mx((to.x * to.x + to.z * to.z).sqrt(), 1e-4);
        let mut want_yaw = to.z.atan2(to.x);
        let mut want_pitch = clampf(to.y.atan2(hl), -0.42, 0.42) * 0.7;
        let mut want_effort = clampf(0.3 + dist * 0.22, 0.3, self.leg_effort);
        // ease off well before the glass
        if self.leg == Leg::Approach {
            want_effort = clampf(0.08 + dist * 0.32, 0.08, self.leg_effort);
        }
        if self.leg == Leg::Resting {
            // hang side-on, looking around a little
            let look = 0.3 * (t * 0.23).sin() + 0.12 * (t * 0.61).sin();
            want_yaw = if self.yaw.cos() >= 0.0 { look } else { PI + look };
            want_pitch = 0.07 * (t * 0.47).sin();
            want_effort = 0.05;
        } else if self.leg == Leg::Gazing {
            // face the eye, turning the head a little from side to side
            let e = b.eye - self.pos;
            want_yaw = e.z.atan2(e.x) + 0.2 * (t * 0.8).sin() + 0.06 * (t * 1.9).sin();
            want_pitch = -0.05 + 0.05 * (t * 0.47).sin();
            want_effort = 0.05;
        } else if let Some(c) = b.crab.filter(|_| self.leg == Leg::Peering) {
            let e = c.pos - self.pos;
            want_yaw = e.z.atan2(e.x) + 0.08 * (t * 0.9).sin();
            want_pitch = clampf(e.y.atan2(mx((e.x * e.x + e.z * e.z).sqrt(), 1e-3)), -0.35, 0.0) * 0.7;
            want_effort = 0.05;
        }

        if !resting {
            let (turn, lift) = self.give_way(b.bodies);
            want_yaw += turn;
            want_pitch = clampf(want_pitch + lift, -0.42, 0.42);
        }

        let dyaw = wrap_angle(want_yaw - self.yaw);
        let max_turn: f32 = if resting { 0.5 } else { 0.6 + 1.1 * self.effort + if dist < 0.9 { 0.8 } else { 0.0 } };
        let want_rate = clampf(dyaw * 1.8, -max_turn, max_turn);
        self.yaw_rate += (want_rate - self.yaw_rate) * mn(1.0, dt * 2.5);
        self.yaw = wrap_angle(self.yaw + self.yaw_rate * dt);
        self.pitch += (want_pitch - self.pitch) * mn(1.0, dt * 1.3);
        self.roll += (clampf(self.yaw_rate * 0.2, -0.28, 0.28) - self.roll) * mn(1.0, dt * 2.0);
        self.bend += (self.yaw_rate - self.bend) * mn(1.0, dt * 4.0);
        self.effort += (want_effort - self.effort) * mn(1.0, dt * 1.4);

        self.hz = 0.75 + 1.5 * self.effort;
        self.phase += TAU * self.hz * dt;
        if self.phase > 1000.0 * TAU {
            self.phase -= 1000.0 * TAU;
        }
        self.pect += TAU * (0.8 + 0.6 * (1.0 - self.effort)) * dt;
        if self.pect > 1000.0 * TAU {
            self.pect -= 1000.0 * TAU;
        }

        // every sweep of the tail gives a push, twice per beat
        let mut want: f32 =
            if resting { 0.0 } else { (0.12 + 0.8 * self.effort) * (1.0 - 0.55 * mn(1.0, dyaw.abs() / 2.2)) };
        want *= 1.0 + 0.22 * (2.0 * self.phase).sin();
        self.speed += (want - self.speed) * mn(1.0, dt * 1.3);

        let cp = self.pitch.cos();
        self.f = v3(cp * self.yaw.cos(), self.pitch.sin(), cp * self.yaw.sin());
        let s0 = norm(cross(self.f, v3(0.0, 1.0, 0.0)), v3(0.0, 0.0, 1.0));
        let u0 = cross(s0, self.f);
        self.u = u0 * self.roll.cos() + s0 * self.roll.sin();
        self.s = s0 * self.roll.cos() - u0 * self.roll.sin();

        self.vel = self.f * (self.speed * k);
        self.pos += self.vel * dt;
        if let Some(w) = b.wall {
            // the glass does not give
            let room = w - 0.3 * self.size;
            self.pos.x = clampf(self.pos.x, -room, room);
            self.pos.z = clampf(self.pos.z, b.z_lo - 0.2, b.z_hi + 0.15);
            self.pos.y = mn(self.pos.y, b.top - 0.5 * self.size);
            // Both ends are measured before either correction moves the fish.
            let spine = self.f * self.reach();
            for end in [self.pos + spine, self.pos - spine] {
                let held = b.room.contain(end, self.radius(), false);
                self.pos.x += held.x - end.x;
                self.pos.z += held.z - end.z;
                self.pos.y += mn(held.y - end.y, 0.0);
            }
        }
        if resting {
            self.pos += (self.target - self.pos) * mn(1.0, dt * 0.2);
            self.pos.y += 0.03 * (t * 0.9).sin() * dt;
        }
        // and it rides up over the crown of the anemone, not through it:
        // the head and the tail have to clear it as well as the middle
        let reach = self.f * (0.45 * self.size);
        let (head, tail) = (self.pos + reach, self.pos - reach);
        let bed = mx(mx(b.bed(self.pos.x, self.pos.z), b.bed(head.x, head.z)), b.bed(tail.x, tail.z));
        if self.pos.y < bed {
            self.pos.y += (bed - self.pos.y) * mn(1.0, dt * 3.0);
        }
    }

    fn lighter(&self, o: &Body) -> bool {
        !o.on_floor && o.id != self.id && o.heft < SPECIES.heft
    }

    fn taken(&self, bodies: &[Body]) -> bool {
        length(self.target - self.pos) < self.size
            && bodies.iter().any(|o| self.lighter(o) && o.gap_to(self.target, self.radius()) < 0.0)
    }

    /// Turn round a lighter swimmer in the way, or rise over one below.
    fn give_way(&self, bodies: &[Body]) -> (f32, f32) {
        let near = 1.2 * self.size;
        let spine = self.f * self.reach();
        let right = v3(-self.yaw.sin(), 0.0, self.yaw.cos());
        let (mut turn, mut lift) = (0.0, 0.0);
        for o in bodies.iter().filter(|o| self.lighter(o)) {
            let r = o.pos - self.pos;
            let d = length(r);
            let ahead = dot(r, self.f) / mx(d, 1e-4);
            if ahead <= -0.3 || d >= near + self.reach() + self.radius() + o.reach + o.radius {
                continue;
            }
            let (front, back) = o.spine();
            let (a, c) = closest(self.pos + spine, self.pos - spine, front, back);
            let gap = length(c - a) - self.radius() - o.radius;
            if gap >= near {
                continue;
            }
            let w = (1.0 - mx(gap, 0.0) / near) * ahead;
            turn += (if dot(r, right) >= 0.0 { -1.0 } else { 1.0 }) * 3.0 * w;
            if r.y < 0.0 {
                lift += 0.3 * w;
            }
        }
        (clampf(turn, -1.2, 1.2), clampf(lift, -0.3, 0.3))
    }

    /// Sideways displacement of the spine: the swimming wave plus the curl
    /// of a turn.
    #[inline(always)]
    fn lateral(&self, s: f32) -> f32 {
        let amp = 0.04 + 0.075 * self.effort;
        let env = 0.08 + 0.92 * mx(s, 0.0).powf(1.8);
        let c = s - 0.4;
        amp * env * (self.phase - TAU * 0.85 * s).sin() + self.bend * 0.2 * c * c
    }

    #[inline(always)]
    fn world(&self, lx: f32, ly: f32, lz: f32) -> V3 {
        self.pos + (self.f * lx + self.u * ly + self.s * lz) * self.size
    }

    // drawing

    fn ray3(pen: &mut Pen, a: V3, m: V3, b: V3, bright: f32) {
        let cam = pen.cam;
        let n = 7;
        let mut prev = cam.project(a);
        for k in 1..=n {
            let q = k as f32 / n as f32;
            let ab = lerp3(a, m, q);
            let mb = lerp3(m, b, q);
            let cur = cam.project(lerp3(ab, mb, q));
            let l = bright * (0.45 + 0.55 * cam.fog(cur.z));
            pen.thread(prev, cur, l, l, v3(cur.x - prev.x, cur.y - prev.y, q - 0.5 / n as f32), RAYS);
            prev = cur;
        }
    }

    fn ray(pen: &mut Pen, a: V3, b: V3, bright: f32) {
        Fish::ray3(pen, a, (a + b) * 0.5, b, bright);
    }
}

impl Creature for Fish {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn pos(&self) -> V3 {
        self.pos
    }
    fn set_pos(&mut self, p: V3) {
        self.pos = p;
    }
    fn vel(&self) -> V3 {
        self.vel
    }
    fn facing(&self) -> V3 {
        self.f
    }
    fn size(&self) -> f32 {
        self.size
    }
    fn set_size(&mut self, size: f32) {
        self.size = size;
    }
    fn radius(&self) -> f32 {
        0.27 * self.size
    }
    fn reach(&self) -> f32 {
        0.45 * self.size
    }
    fn mood(&self) -> &'static str {
        self.leg_name()
    }

    fn set(&mut self, knob: &str, value: f32) {
        if knob == "lowest" {
            self.lowest = value;
        }
    }

    fn step(&mut self, dt: f32, world: &World) {
        let room = Rc::clone(&self.room);
        let mut water = Water::new(&room, self.size, self.lowest, self.shelter, &world.bodies);
        if !matches!(self.leg, Leg::Visit | Leg::Peering) {
            self.visiting = None;
        }
        let seen = self.visiting.and_then(|id| world.bodies.iter().find(|b| b.on_floor && b.id == id));
        self.visiting = seen.map(|b| b.id);
        water.crab = seen.or_else(|| world.nearest(self.pos, self.id, |b| b.on_floor));
        self.update(dt, world.time, &water);
    }

    /// Is a world point inside the body? Returns where to push it to if so.
    fn push_out(&self, p: V3, margin: f32) -> Option<V3> {
        let d = p - self.pos;
        let lx = dot(d, self.f);
        let ly = dot(d, self.u);
        let lz = dot(d, self.s);
        let a = 0.54 * self.size + margin;
        let b = 0.28 * self.size + margin;
        let c = 0.17 * self.size + margin;
        let q = (lx * lx) / (a * a) + (ly * ly) / (b * b) + (lz * lz) / (c * c);
        if q >= 1.0 || q < 1e-6 {
            return None;
        }
        let k = 1.0 / q.sqrt();
        Some(self.pos + self.f * (lx * k) + self.u * (ly * k) + self.s * (lz * k))
    }

    fn cell(&self, patch: &Patch) -> (u8, V3) {
        let l = patch.lum();
        let p = patch.par();
        match patch.part() {
            RAYS => return (stroke_glyph(p.x, p.y), fin_color(p.z) * l),
            DOT_EYE => return (b'@', EYE_TINT),
            _ => {}
        }
        let (base, mark) = skin(p);
        match mark {
            3 => return (b'|', base * (0.45 + 0.5 * l)),
            4 => return (b'_', base * (0.5 + 0.5 * l)),
            2 => return (b'@', base),
            1 => return (b'0', base * mn(1.0, 0.6 + 0.6 * l)),
            _ => {}
        }
        let e = patch.rim();
        if e.edge && l < 0.5 {
            return (rim_glyph(e.gx, e.gy, true), base * (0.3 + 0.6 * l));
        }
        let k = ((l.powf(0.85) * RAMP.len() as f32) as usize).min(RAMP.len() - 1);
        (RAMP[k], base * (0.36 + 0.7 * l))
    }

    fn draw(&self, pen: &mut Pen, world: &World) {
        let cam = pen.cam;
        let time = world.time;
        // body
        const NS: usize = 34;
        const NT: usize = 22;
        let mut pp = [V3::ZERO; NS * NT];
        let mut lp = [V3::ZERO; NS * NT];
        let mut cc = [V3::ZERO; NS];
        for i in 0..NS {
            let s = (i as f32 / (NS - 1) as f32).powf(1.25);
            let h = half_height(s);
            let w = half_width(s);
            let lat = self.lateral(s);
            cc[i] = self.world(0.5 - s, 0.0, lat);
            for j in 0..NT {
                let a = j as f32 / NT as f32 * TAU;
                // not quite an ellipse: narrower along the back and the belly
                let ca = a.cos();
                let ly = h * a.sin();
                let lz = w * (if ca < 0.0 { -1.0 } else { 1.0 }) * ca.abs().powf(1.25);
                lp[i * NT + j] = v3(0.5 - s, ly, lz);
                // the eyes stand out from the head, so they show from the front too
                let ex = 0.5 - s - EYE_AT.x;
                let ey = ly - EYE_AT.y;
                let ed = (ex * ex + ey * ey).sqrt() / (EYE_R * 1.7);
                let mut bulge: f32 = 0.0;
                if ed < 1.0 && ca.abs() > 0.3 {
                    let q = 1.0 - ed * ed;
                    bulge = (if ca < 0.0 { -1.0 } else { 1.0 }) * 0.026 * q * q;
                }
                pp[i * NT + j] = self.world(0.5 - s, ly, lz + bulge + lat);
            }
        }
        let light = light_dir();
        let mut vv = [Vtx::default(); NS * NT];
        for i in 0..NS {
            let ia = i.saturating_sub(1);
            let ib = (i + 1).min(NS - 1);
            for j in 0..NT {
                let k = i * NT + j;
                let ja = (j + NT - 1) % NT;
                let jb = (j + 1) % NT;
                let ds = pp[ib * NT + j] - pp[ia * NT + j];
                let da = pp[i * NT + jb] - pp[i * NT + ja];
                let mut n = norm(cross(da, ds), self.f);
                if dot(n, pp[k] - cc[i]) < 0.0 {
                    n = -n;
                }
                if i == 0 {
                    n = self.f;
                }
                let to_cam = norm_y(cam.pos - pp[k]);
                let diff = mx(0.0, dot(n, light));
                let head = mx(0.0, dot(n, to_cam));
                let mut l = 0.3 + 0.5 * diff + 0.3 * head * head;
                // light rippling down from the surface
                l *= 0.82 + 0.36 * vnoise(pp[k].x * 3.1 + time * 0.9, pp[k].y * 2.2 + pp[k].z * 3.1 - time * 0.6);
                let sp = cam.project(pp[k]);
                vv[k] = Vtx { s: sp, lum: mn(l, 1.0) * (0.45 + 0.55 * cam.fog(sp.z)), p: lp[k] };
            }
        }
        for i in 0..(NS - 1) {
            for j in 0..NT {
                let jb = (j + 1) % NT;
                let a = vv[i * NT + j];
                let b = vv[(i + 1) * NT + j];
                let c = vv[i * NT + jb];
                let d = vv[(i + 1) * NT + jb];
                pen.surface(&a, &b, &c, 0);
                pen.surface(&c, &b, &d, 0);
            }
        }

        // eyes: one sure mark each, the near one wins the depth test
        for side in [-1.0f32, 1.0] {
            let s = 0.5 - EYE_AT.x;
            let w = half_width(s);
            let hh = half_height(s);
            let y = EYE_AT.y;
            let z = w * (1.0 - (y * y) / (hh * hh)).sqrt() * side;
            let sp = cam.project(self.world(EYE_AT.x, y, z + self.lateral(s)) + self.s * (side * 0.004));
            // only when the fish is so small that the eye could fall between cells
            let cols = EYE_R * self.size * cam.focal * cam.aspect / sp.z;
            if cols > 1.2 {
                continue;
            }
            pen.dot(sp, 1.0, V3::ZERO, DOT_EYE);
        }

        let lit: f32 = 0.95;

        // A fin gets about one ray per column it covers, so it reads as a
        // row of strokes at any distance.
        let rays = |s0: f32, s1: f32, y: f32| -> usize {
            let a = cam.project(self.world(0.5 - s0, y, self.lateral(s0)));
            let b = cam.project(self.world(0.5 - s1, y, self.lateral(s1)));
            let d = mx((b.x - a.x).abs(), (b.y - a.y).abs() * 1.5);
            ((d * 0.92) as i64 + 1).clamp(5, 72) as usize
        };

        // dorsal fin: two lobes with a notch between them
        let nd = rays(0.24, 0.81, 0.2);
        for i in 0..nd {
            let u = i as f32 / (nd - 1) as f32;
            let s = 0.24 + 0.57 * u;
            let l1: f32 = if u < 0.52 { (PI * u / 0.52).sin().powf(0.55) * 0.12 } else { 0.0 };
            let l2: f32 = if u > 0.42 { mx((PI * (u - 0.42) / 0.58).sin(), 0.0).powf(0.6) * 0.15 } else { 0.0 };
            let h = mx(mx(l1, l2), 0.03);
            let lean = 0.03 + 0.2 * u * u;
            let y0 = half_height(s) * 0.9;
            let st = s + h * lean;
            let flutter = 0.012 * (self.phase * 1.3 - 9.0 * u).sin();
            let a = self.world(0.5 - s, y0, self.lateral(s));
            let b = self.world(0.5 - st, y0 + h, self.lateral(st + 0.04) + flutter);
            Fish::ray(pen, a, b, lit);
        }

        // anal fin
        let na = rays(0.60, 0.83, -0.15);
        for i in 0..na {
            let u = i as f32 / (na - 1) as f32;
            let s = 0.60 + 0.23 * u;
            let h = 0.03 + 0.1 * (PI * u).sin().powf(0.6);
            let y0 = -half_height(s) * 0.9;
            let st = s + h * 0.45;
            let a = self.world(0.5 - s, y0, self.lateral(s));
            let b = self.world(0.5 - st, y0 - h, self.lateral(st + 0.04));
            Fish::ray(pen, a, b, lit * 0.8);
        }

        for side in [-1.0f32, 1.0] {
            // pelvic fins
            let ps: f32 = 0.37;
            let pb = v3(0.5 - ps, -half_height(ps) * 0.88, side * half_width(ps) * 0.45);
            for k in 0..6 {
                let u = k as f32 / 5.0;
                let ang = 0.3 + 0.75 * u;
                let len = 0.15 * (1.0 - 0.35 * (u - 0.45).abs() * 2.0);
                let tip = pb + v3(-ang.sin(), -ang.cos(), side * 0.28) * len;
                let a = self.world(pb.x, pb.y, pb.z + self.lateral(ps));
                let b = self.world(tip.x, tip.y, tip.z + self.lateral(0.5 - tip.x));
                Fish::ray(pen, a, b, lit * 0.8);
            }

            // pectoral fins beat like oars
            let qs: f32 = 0.31;
            let hinge = v3(0.5 - qs, -0.22 * half_height(qs), side * half_width(qs) * 0.9);
            let beat = self.pect + if side > 0.0 { 0.0 } else { 2.2 };
            let open = 0.62 + 0.36 * beat.sin() - 0.25 * self.effort;
            let back = norm_y(v3(-1.0, -0.18, 0.0));
            let out = norm_y(v3(0.0, -0.25, side));
            let axis = back * open.cos() + out * open.sin();
            let upv = norm_y(v3(0.2, 1.0, 0.0));
            for k in 0..10 {
                let a = k as f32 / 9.0 * 2.0 - 1.0;
                let phi = 0.8 * a + 0.22 * (beat - 1.3 * a).sin();
                let len = 0.2 * (1.0 - 0.3 * a * a);
                let dir = axis * phi.cos() + upv * phi.sin();
                let tip = hinge + dir * len;
                let lat = self.lateral(qs);
                let p0 = self.world(hinge.x, hinge.y, hinge.z + lat);
                let p1 = self.world(tip.x, tip.y, tip.z + lat);
                Fish::ray(pen, p0, p1, lit);
            }
        }

        // tail fin: a rounded fan that trails the wave of the body
        let nc = 21;
        for k in 0..nc {
            let a = k as f32 / (nc - 1) as f32 * 2.0 - 1.0;
            let phi = 0.82 * a;
            let len = 0.23 * (1.0 - 0.12 * a * a);
            let y0 = half_height(1.0) * 0.9 * a;
            let dx = len * phi.cos();
            let dy = len * phi.sin();
            let p0 = self.world(-0.48, y0, self.lateral(0.98));
            let pm = self.world(-0.48 - dx * 0.5, y0 + dy * 0.5, self.lateral(0.98 + dx * 0.5 + 0.03));
            let p1 = self.world(-0.48 - dx, y0 + dy, self.lateral(0.98 + dx + 0.08));
            Fish::ray3(pen, p0, pm, p1, lit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::habitat::{Grid, Habitat, ScenerySet};
    use crate::reef::Reef;

    fn reef() -> World {
        let grid = Grid { cols: 190, rows: 62, cell_aspect: 2.0, density: 1.0 };
        let reef = Reef::new(grid, 7, &mut Rng::new(7), ScenerySet::EMPTY);
        World {
            time: 0.0,
            day: Default::default(),
            scene: SceneKind::Reef,
            room: Rc::clone(reef.room()),
            current: V3::ZERO,
            bodies: vec![],
            light: light_dir(),
            stirred: Default::default(),
        }
    }

    #[test]
    fn lowest_sets_the_bottom_of_the_range_for_each_target() {
        let world = reef();
        let shelter = world.room.landmarks_of(LandmarkKind::Shelter).next().copied();
        let mut water = Water::new(&world.room, SPECIES.size, 0.0, shelter, &[]);
        let p = v3(2.0, 1.4, 0.5);
        let bed = water.bed(p.x, p.z);
        assert_eq!(water.level(p, 0.0).y, bed);
        assert!(length(water.level(p, 1.0) - p) < 1e-5);
        water.lowest = 0.5;
        assert_eq!(water.level(p, 0.0).y, lerp(bed, p.y, 0.5));
        water.lowest = 1.0;
        for u in [0.0, 0.3, 0.999] {
            assert!(length(water.level(p, u) - p) < 1e-5, "u = {u}");
        }
    }

    #[test]
    fn scattered_birth_draws_across_the_full_width_then_fits_the_fish_into_view() {
        let world = reef();
        let shelter = world.room.landmarks_of(LandmarkKind::Shelter).next().copied();
        let water = Water::new(&world.room, SPECIES.size, 0.0, shelter, &[]);
        let (mut on_side, mut on_top) = (0, 0);
        let n = 400;
        for k in 0..n {
            let mut dice = Rng::new(k * 1_000_003 + 12_345);
            let mut f = Fish::new(Birth {
                index: 0,
                id: 0,
                dice: dice.clone(),
                size: SPECIES.size,
                world: &world,
                kin: &[],
                scattered: true,
            });
            let p = f.pos;
            let x = dice.range(-water.half_w, water.half_w);
            let z = dice.range(water.z_lo, water.z_hi);
            let side = mx(world.room.half_width(z) - 0.9, 0.3);
            assert_eq!(p.z, z);
            assert_eq!(p.x, clampf(x, -side, side));
            let top = water.ceiling(z);
            assert!(p.y >= water.bed(p.x, z) - 1e-4 && p.y <= top + 1e-4, "start {k}: {p:?}");
            if p.x.abs() == side {
                on_side += 1;
            }
            if (p.y - top).abs() < 1e-4 {
                on_top += 1;
            }
            // The troupe applies options after birth. Both initial draws stay where they were.
            let target = f.target;
            f.set("lowest", 1.0);
            assert_eq!(f.lowest, 1.0);
            assert_eq!((f.pos, f.target), (p, target));
        }
        assert!(on_side > n / 4 && on_side < 3 * n / 4, "{on_side} of {n} starts at the side");
        assert!(on_top * 20 < n, "{on_top} of {n} starts at the ceiling");
    }
}
