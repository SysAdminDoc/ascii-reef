//! Port of parity/swift/Manta.swift: a reef manta ray
//! (Mobula alfredi) that flies on two bending wings, hovers over cleaning
//! stations, feeds with unfurled cephalic lobes, and turns back-loops.

use std::any::Any;

use crate::cellbuffer::{rim_glyph, stroke_glyph, Vtx};
use crate::core::*;
use crate::creature::{Birth, Creature, Crowd, Knob, KnobKind, Realm, Species, Storage, World};
use crate::habitat::SceneKind;
use crate::pen::{Patch, Pen};
use crate::room::{Landmark, LandmarkKind, Room, LEEWAY};

pub const BASE_SIZE: f32 = 1.6;
pub const AQUARIUM_SIZE: f32 = 0.62;

pub static SPECIES: Species = Species {
    key: "manta",
    title: "Manta ray",
    about: "The reef manta ray flies on slow wingbeats, hangs almost still where it's cleaned and turns back-loops as it feeds.",
    realm: Realm::Water,
    home: &[SceneKind::Surface],
    size: BASE_SIZE,
    sizes: &[(SceneKind::Aquarium, AQUARIUM_SIZE)],
    most: 5,
    parts: 10,
    heft: 5.0,
    knobs: &[
        Knob {
            key: "pace",
            storage: Storage::Prefixed,
            about: "How fast a manta ray flies. Its wings beat faster with it.",
            kind: KnobKind::Amount(-0.5, 1.0),
        },
        Knob {
            key: "loops",
            storage: Storage::Prefixed,
            about: "How often a feeding manta ray turns back-loops. At the lowest setting, it never does.",
            kind: KnobKind::Amount(-1.0, 2.0),
        },
        Knob {
            key: "colour",
            storage: Storage::Prefixed,
            about: "Black all over but for a white blaze on its belly, or the pale shoulders and white belly of most reef mantas.",
            kind: KnobKind::Choice(&["black", "chevron"]),
        },
    ],
    crowds: &[(SceneKind::Surface, Crowd { count: 3, spread: 0.25 })],
};

const BACK_PART: usize = 0;
const BELLY_PART: usize = 1;
const MOUTH_PART: usize = 2;
const LOBE_PART: usize = 3; // 3 and 4
const TAIL_PART: usize = 5;
const FIN_PART: usize = 6;
const EYE_PART: usize = 7;
const GILL_PART: usize = 8;
const SPOT_PART: usize = 9;

const INK: V3 = rgb(30.0, 44.0, 92.0);
const SLATE: V3 = rgb(70.0, 100.0, 178.0);
const STEEL: V3 = rgb(150.0, 178.0, 232.0);
const PALE: V3 = rgb(216.0, 226.0, 242.0);
const WHITE: V3 = rgb(252.0, 250.0, 244.0);
const ASH: V3 = rgb(176.0, 184.0, 204.0);
const SOOT: V3 = rgb(96.0, 106.0, 138.0);
const MAW: V3 = rgb(46.0, 38.0, 58.0);
const RAKE: V3 = rgb(168.0, 132.0, 140.0);
const RAMP: &[u8] = b"-=+*x#%8@";

const ACROSS: [f32; 17] =
    [0.0, 0.03, 0.06, 0.085, 0.105, 0.14, 0.18, 0.22, 0.26, 0.30, 0.34, 0.38, 0.42, 0.455, 0.48, 0.494, 0.5];
const ROOT: usize = 4;
const ALONG: usize = 10;
const W_CHORD: usize = ALONG + 1;
const LINKS: usize = 11;
#[derive(Clone, Copy, Debug)]
struct Line {
    y: f32,
    z: f32,
    roll: f32,
    twist: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leg {
    Cruise,
    Clean,
    Feed,
    Loop,
    Follow,
    Bolt,
}

fn front_edge(z: f32) -> f32 {
    let a = z.abs();
    if a <= 0.085 {
        return 0.2 - 0.008 * (a / 0.085) * (a / 0.085);
    }
    if a <= 0.105 {
        return lerp(0.192, 0.158, smooth(0.085, 0.105, a));
    }
    let e = mn((a - 0.105) / 0.395, 1.0);
    0.158 - 0.268 * (0.62 * e + 0.38 * e.powf(2.6))
}

fn back_edge(z: f32) -> f32 {
    let a = z.abs();
    if a <= 0.105 {
        let q = (a - 0.04) / 0.025;
        return -0.25 - 0.02 * (-q * q).exp() + 0.007 * smooth(0.07, 0.105, a);
    }
    let e = mn((a - 0.105) / 0.395, 1.0);
    -0.11 - 0.133 * (1.0 - e).powf(1.5)
}

fn skin_thickness(c: f32, z: f32) -> (f32, f32) {
    let a = z.abs();
    let e = clamp01((a - 0.105) / 0.395);
    let foil = 2.8 * mx(c, 0.0).sqrt() * mx(1.0 - c, 0.0).powf(1.2);
    let wing = (0.03 * (1.0 - e).powf(1.2) + 0.009) * foil;
    let trunk = (-a * a / 0.0121).exp() * foil;
    (1.15 * wing + 0.036 * trunk, 0.85 * wing + 0.018 * trunk)
}

fn lip_weight(c: f32, z: f32) -> f32 {
    (1.0 - smooth(0.055, 0.085, z.abs())) * (1.0 - smooth(0.0, 0.3, c))
}

fn chord_at(i: usize) -> f32 {
    (i as f32 / ALONG as f32).powf(1.6)
}

pub struct Manta {
    pub pos: V3,
    pub vel: V3,
    size: f32,
    born: f32,
    id: usize,
    rng: Rng,

    f_axis: V3,
    u_axis: V3,
    s_axis: V3,
    yaw: f32,
    pitch: f32,
    bank: f32,
    yaw_rate: f32,
    speed: f32,
    pace: f32,
    loopy: f32,
    black: bool,

    leg: Leg,
    leg_time: f32,
    goal: V3,
    since_clean: i32,
    hub: V3,
    ring: f32,
    hovering: bool,
    hover_for: f32,
    way: f32,
    loops_due: i32,
    loop_at: f32,
    looped: f32,
    loop_spin: f32,
    leader: usize,
    follow_for: f32,
    tow: f32,
    calm: f32,

    beat: f32,
    flap: f32,
    lean: f32,
    bob: f32,
    beats_left: i32,
    glide_left: f32,
    gape: f32,
    furl: f32,
    wings: [[Line; 17]; 2],
    tail: [V3; LINKS],
    spots: Vec<V3>,
}

impl Manta {
    pub fn new(birth: Birth<'_>) -> Manta {
        let Birth { id, size, dice: mut rng, world, kin, .. } = birth;
        let w = Waters::new(world, size);
        let mut at = w.anywhere(&mut rng);
        for _ in 0..8 {
            if kin.iter().any(|o| length(o.pos() - at) < size) {
                at = w.anywhere(&mut rng);
            } else {
                break;
            }
        }
        let goal = if w.tank() { w.around(at, 1.0, &mut rng) } else { w.across(at, &mut rng) };
        let yaw = (goal.z - at.z).atan2(goal.x - at.x);
        let beat = rng.range(0.0, TAU);
        let beats_left = 3 + rng.int(5) as i32;
        let way = if rng.uni() < 0.5 { 1.0 } else { -1.0 };

        let mut spots = vec![v3(-0.012, 0.062, 0.012), v3(-0.012, -0.062, 0.012)];
        let extra = 6 + rng.int(6) as usize;
        for _ in 0..extra {
            spots.push(v3(rng.range(-0.2, -0.02), rng.range(-0.16, 0.16), rng.range(0.007, 0.013)));
        }

        let mut init_wing = [Line { y: 0.0, z: 0.0, roll: 0.0, twist: 0.0 }; 17];
        for (j, &z) in ACROSS.iter().enumerate() {
            init_wing[j].z = z;
        }

        let mut m = Manta {
            pos: at,
            vel: V3::ZERO,
            size,
            born: size,
            id,
            rng,
            f_axis: v3(1.0, 0.0, 0.0),
            u_axis: v3(0.0, 1.0, 0.0),
            s_axis: v3(0.0, 0.0, 1.0),
            yaw,
            pitch: 0.0,
            bank: 0.0,
            yaw_rate: 0.0,
            speed: 0.26 * size,
            pace: 1.0,
            loopy: 1.0,
            black: true,
            leg: Leg::Cruise,
            leg_time: 0.0,
            goal,
            since_clean: 0,
            hub: V3::ZERO,
            ring: 1.0,
            hovering: false,
            hover_for: 15.0,
            way,
            loops_due: 0,
            loop_at: 0.0,
            looped: 0.0,
            loop_spin: 0.0,
            leader: 0,
            follow_for: 0.0,
            tow: 0.26,
            calm: 0.0,
            beat,
            flap: 1.0,
            lean: 0.0,
            bob: 0.0,
            beats_left,
            glide_left: 0.0,
            gape: 0.2,
            furl: 1.0,
            wings: [init_wing, init_wing],
            tail: [at; LINKS],
            spots,
        };
        m.frame();
        m.pose();
        for k in 0..LINKS {
            m.tail[k] = m.place(-0.245 - 0.55 * k as f32 / (LINKS - 1) as f32, 0.004, 0.0);
        }
        m
    }

    pub fn id(&self) -> usize {
        self.id
    }

    fn frame(&mut self) {
        let cp = self.pitch.cos();
        self.f_axis = v3(cp * self.yaw.cos(), self.pitch.sin(), cp * self.yaw.sin());
        let s0 = norm(cross(self.f_axis, v3(0.0, 1.0, 0.0)), v3(0.0, 0.0, 1.0));
        let u0 = cross(s0, self.f_axis);
        self.u_axis = u0 * self.bank.cos() + s0 * self.bank.sin();
        self.s_axis = s0 * self.bank.cos() - u0 * self.bank.sin();
    }

    #[inline(always)]
    fn place(&self, x: f32, y: f32, z: f32) -> V3 {
        self.pos + (self.f_axis * x + self.u_axis * (y + self.bob) + self.s_axis * z) * self.size
    }

    fn fright(&self, world: &World) -> Option<V3> {
        for o in world.others(self.id) {
            let d = length(o.pos - self.pos);
            if o.alarm > 0.5 && d < 0.75 * self.size + o.radius {
                return Some(o.pos);
            }
            if !o.on_floor
                && o.size > 1.3 * self.size
                && d < o.size + 0.5 * self.size
                && dot(o.vel, self.pos - o.pos) > 0.0
            {
                return Some(o.pos);
            }
        }
        None
    }

    fn decide(&mut self, world: &World, w: &Waters<'_>) {
        if self.leg != Leg::Bolt && self.calm <= 0.0 {
            if let Some(from) = self.fright(world) {
                self.calm = 12.0;
                self.leg = Leg::Bolt;
                self.leg_time = 0.0;
                self.loops_due = 0;
                self.glide_left = 0.0;
                if self.looped > 0.0 {
                    self.level();
                }
                let away =
                    norm(v3(self.pos.x - from.x, 0.0, self.pos.z - from.z), v3(self.f_axis.x, 0.0, self.f_axis.z));
                self.goal = w.fit(self.pos + away * (1.6 * self.size) + v3(0.0, 0.6 * self.size, 0.0));
                return;
            }
        }
        let to = self.goal - self.pos;
        let far = length(to);
        let close = if self.leg == Leg::Cruise || self.leg == Leg::Feed { 0.8 } else { 0.45 };
        let there = far < close * self.size || (far < 1.1 * self.size && dot(to, self.f_axis) < 0.0);

        match self.leg {
            Leg::Cruise => {
                if there || self.leg_time > 30.0 {
                    self.next_leg(world, w);
                }
            }
            Leg::Feed => {
                if self.loops_due > 0
                    && self.leg_time > self.loop_at
                    && self.pitch.abs() < 0.2
                    && self.bank.abs() < 0.35
                    && self.room_to_loop(w)
                {
                    self.leg = Leg::Loop;
                    self.looped = 0.0;
                    self.glide_left = 0.0;
                } else if there || self.leg_time > 40.0 {
                    self.next_leg(world, w);
                }
            }
            Leg::Loop => {}
            Leg::Clean => {
                if !self.hovering {
                    let off = v3(self.hub.x - self.pos.x, 0.0, self.hub.z - self.pos.z);
                    if length(off) < self.ring || self.leg_time > 40.0 {
                        self.hovering = true;
                        self.leg_time = 0.0;
                        let horiz = norm(v3(self.f_axis.x, 0.0, self.f_axis.z), v3(1.0, 0.0, 0.0));
                        self.goal = w.fit(self.pos + horiz * (2.0 * self.ring) + v3(0.0, self.hub.y - self.pos.y, 0.0));
                    }
                } else if there || self.leg_time > self.hover_for || world.day.night() > 0.5 {
                    self.next_leg(world, w);
                }
            }
            Leg::Follow => {
                let leader = world.others(self.id).find(|o| o.id == self.leader);
                let Some(o) = leader else {
                    self.next_leg(world, w);
                    return;
                };
                if self.leg_time >= self.follow_for || length(o.pos - self.pos) >= 4.0 * self.size {
                    self.next_leg(world, w);
                    return;
                }
                self.goal =
                    w.fit(o.pos - o.facing * (0.4 * o.size + 0.35 * self.size) - v3(0.0, 0.14 * self.size, 0.0));
                let sz = mx(self.size, 1e-3);
                self.tow = clampf(length(o.vel) / sz + 0.3 * (length(self.goal - self.pos) / sz - 0.1), 0.08, 0.5);
            }
            Leg::Bolt => {
                if self.leg_time > 2.6 {
                    self.next_leg(world, w);
                }
            }
        }
    }

    fn next_leg(&mut self, world: &World, w: &Waters<'_>) {
        self.since_clean += 1;
        self.leg_time = 0.0;
        self.loops_due = 0;

        let hour = world.day.hour;
        let night = world.day.night();
        let ahead = world
            .others(self.id)
            .find(|o| o.species == SPECIES.key && o.id < self.id && length(o.pos - self.pos) < 3.5 * self.size);
        if self.leg != Leg::Follow {
            if let Some(o) = ahead {
                if self.rng.uni() < 0.3 {
                    self.leg = Leg::Follow;
                    self.leader = o.id;
                    self.follow_for = self.rng.range(14.0, 28.0);
                    self.goal = o.pos;
                    return;
                }
            }
        }

        // Cleaning visits are more common in the morning.
        let stations = w.stations();
        if !stations.is_empty()
            && self.since_clean > 2
            && self.rng.uni() < (1.0 - night) * lerp(0.55, 0.15, smooth(8.0, 17.0, hour))
        {
            let m = stations[self.rng.int(stations.len() as i64) as usize];
            let (zlo, zhi) = w.depths();
            self.ring = mx(mn(0.55 * self.size, 0.5 * (zhi - zlo)), 0.05);
            let top = m.at.y + m.high + if m.kind == LandmarkKind::Shelter { 1.25 } else { 0.7 };
            self.hub = v3(
                m.at.x,
                top + 0.3 * self.size,
                clampf(m.at.z, zlo + self.ring, mx(zhi - self.ring, zlo + self.ring)),
            );
            self.hovering = false;
            self.hover_for = self.rng.range(10.0, 22.0);
            self.since_clean = 0;
            self.leg = Leg::Clean;
            self.goal = w.fit(self.hub);
            return;
        }

        if w.tank() && self.rng.uni() < 0.2 {
            self.way = -self.way;
        }
        self.goal =
            if w.tank() { w.around(self.pos, self.way, &mut self.rng) } else { w.across(self.pos, &mut self.rng) };

        if self.rng.uni() < lerp(0.15, 0.55, mx(smooth(11.0, 17.0, hour), night)) {
            self.leg = Leg::Feed;
            if self.rng.uni() < 0.6 * self.loopy {
                self.loops_due = 2 + self.rng.int(4) as i32;
                self.loop_at = self.rng.range(2.0, 7.0);
                self.loop_spin = self.rng.range(-0.15, 0.15);
                self.goal.y = w.low(self.goal.x, self.goal.z);
            }
        } else {
            self.leg = Leg::Cruise;
        }
    }

    fn room_to_loop(&self, w: &Waters<'_>) -> bool {
        let r = 0.3 * self.size;
        let top = self.pos.y + 2.0 * r + 0.1 * self.size;
        if w.tank() {
            if top >= w.room.ceiling(self.pos.z) - 0.1 * self.size {
                return false;
            }
            let ends = [
                self.pos + self.f_axis * (r + 0.3 * self.size),
                self.pos - self.f_axis * (r + 0.3 * self.size),
                self.pos + self.s_axis * (0.5 * self.size),
                self.pos - self.s_axis * (0.5 * self.size),
            ];
            for end in ends {
                let held = w.room.contain(end, 0.03 * self.size, false);
                if length_squared(held - end) > 1e-8 {
                    return false;
                }
            }
            return true;
        }
        top < w.room.ceiling(self.pos.z) + 0.25 * self.size && self.pos.x.abs() < w.side(self.pos.z) - 0.2 * self.size
    }

    fn level(&mut self) {
        self.yaw = self.f_axis.z.atan2(self.f_axis.x);
        self.pitch = clampf(self.f_axis.y, -1.0, 1.0).asin();
        let s0 = norm(cross(self.f_axis, v3(0.0, 1.0, 0.0)), self.s_axis);
        let u0 = cross(s0, self.f_axis);
        self.bank = dot(self.u_axis, s0).atan2(dot(self.u_axis, u0));
        self.yaw_rate = 0.0;
        self.looped = 0.0;
    }

    fn beat_wings(&mut self, dt: f32) {
        let gliding = self.glide_left > 0.0;
        let full = match self.leg {
            Leg::Bolt => 1.2,
            Leg::Loop => 0.9,
            Leg::Clean => {
                if self.hovering {
                    0.35
                } else {
                    0.6
                }
            }
            Leg::Feed => 0.8,
            _ => 1.0,
        };
        let lengths = self.speed / mx(self.size, 1e-3) / 0.53;
        let mut hz = (0.19 + 0.22 * lengths) * clampf((self.born / mx(self.size, 1e-3)).powf(0.35), 0.6, 1.8);
        if gliding {
            hz *= 0.3;
        }
        let target_flap = if gliding { 0.05 } else { full };
        self.flap += (target_flap - self.flap) * mn(1.0, dt * if gliding { 0.9 } else { 1.2 });
        let before = self.beat;
        let top: f32 = 2.2;
        self.beat += TAU * hz * dt;
        if !gliding && before < top && self.beat >= top {
            self.beats_left -= 1;
            if self.beats_left <= 0 {
                let slow = self.leg == Leg::Clean || self.leg == Leg::Feed;
                self.beats_left = 2 + self.rng.int(if slow { 2 } else { 4 }) as i32;
                if self.leg != Leg::Bolt && self.leg != Leg::Loop && self.yaw_rate.abs() < 0.3 && self.pitch < 0.15 {
                    self.glide_left = self.rng.range(2.5, 5.0);
                }
            }
        }
        if self.beat >= TAU {
            self.beat -= TAU;
        }
        if gliding {
            self.glide_left -= dt;
            if self.leg == Leg::Bolt || self.leg == Leg::Loop || self.yaw_rate.abs() > 0.4 {
                self.glide_left = 0.0;
            }
        }
        self.lean += (clampf(self.yaw_rate, -1.0, 1.0) - self.lean) * mn(1.0, dt * 2.0);

        let feeding = self.leg == Leg::Feed || self.leg == Leg::Loop;
        self.furl += ((if feeding { 0.0 } else { 1.0 }) - self.furl) * mn(1.0, dt * 0.9);
        let open = if feeding {
            if self.yaw_rate.abs() > 0.55 && self.leg == Leg::Feed {
                0.25
            } else {
                1.0
            }
        } else if self.leg == Leg::Clean {
            0.55
        } else {
            0.2
        };
        self.gape += (open - self.gape) * mn(1.0, dt * 1.3);
        self.bob = -0.008 * self.flap * (self.beat - 0.5).sin();
        self.pose();
    }

    fn pose(&mut self) {
        let still = clamp01(1.0 - self.flap);
        for side in 0..2 {
            let amp = self.flap * (1.0 + (if side == 1 { -0.26 } else { 0.26 }) * self.lean);
            let wave = |e: f32| self.beat - 1.5 * e - 0.22 * (self.beat - 1.5 * e).sin();
            let roll =
                |e: f32| 0.04 + (0.1 + 0.14 * still) * e + amp * 0.8 * (0.2 + 0.8 * e.powf(1.15)) * wave(e).sin();
            let mut y = 0.0f32;
            let mut z = ACROSS[ROOT];
            for j in (ROOT + 1)..ACROSS.len() {
                let e0 = (ACROSS[j - 1] - 0.105) / 0.395;
                let e1 = (ACROSS[j] - 0.105) / 0.395;
                let mid = roll((e0 + e1) / 2.0);
                let ds = ACROSS[j] - ACROSS[j - 1];
                y += mid.sin() * ds;
                z += mid.cos() * ds;
                self.wings[side][j] = Line { y, z, roll: roll(e1), twist: amp * 0.28 * e1.powf(0.8) * wave(e1).cos() };
            }
        }
    }

    fn give_way(&self, world: &World) -> f32 {
        let mut up = 0.0f32;
        let right = norm(v3(-self.f_axis.z, 0.0, self.f_axis.x), self.s_axis);
        for o in world.others(self.id) {
            if o.on_floor {
                continue;
            }
            let r = o.pos - self.pos;
            let girth = if o.species == SPECIES.key { 0.5 * o.size } else { o.radius + o.reach };
            let ahead = dot(r, self.f_axis);
            if ahead <= -0.3 * self.size - girth
                || ahead >= 1.3 * self.size + girth
                || dot(r, right).abs() >= 0.55 * self.size + girth
            {
                continue;
            }
            let need = 0.8 * (o.radius + o.reach) + 0.16 * self.size;
            let over = -r.y;
            if over.abs() >= need {
                continue;
            }
            let near = 1.0 - clamp01((ahead - 0.3 * self.size) / self.size);
            up += (if over >= -0.02 * self.size { 1.0 } else { -1.0 }) * (1.0 - over.abs() / need) * (0.4 + 0.6 * near);
        }
        clampf(up, -1.0, 1.0) * 0.22 * self.size
    }

    fn fly(&mut self, dt: f32, world: &World, w: &Waters<'_>) {
        let mut cruise = match self.leg {
            Leg::Cruise => 0.26,
            Leg::Clean => {
                if self.hovering {
                    0.04
                } else {
                    0.14
                }
            }
            Leg::Feed => 0.15,
            Leg::Loop => 0.22,
            Leg::Follow => self.tow,
            Leg::Bolt => 0.6,
        };
        cruise *= self.pace;
        if self.glide_left > 0.0 {
            cruise *= 0.8;
        }
        self.speed += (cruise * self.size - self.speed) * mn(1.0, dt * if self.leg == Leg::Bolt { 1.5 } else { 0.5 });
        let mut lift = self.give_way(world);

        if self.leg == Leg::Loop {
            let turn = 0.72 * self.pace * dt;
            let nf = norm(self.f_axis * turn.cos() + self.u_axis * turn.sin(), self.f_axis);
            let nu = norm(self.u_axis * turn.cos() - self.f_axis * turn.sin(), self.u_axis);
            let c = (self.loop_spin * dt).cos();
            let s = (self.loop_spin * dt).sin();
            self.f_axis = v3(nf.x * c + nf.z * s, nf.y, nf.z * c - nf.x * s);
            self.u_axis = v3(nu.x * c + nu.z * s, nu.y, nu.z * c - nu.x * s);
            self.s_axis = norm(cross(self.f_axis, self.u_axis), self.s_axis);
            self.u_axis = cross(self.s_axis, self.f_axis);
            self.looped += turn;
            if self.looped >= self.loops_due as f32 * TAU {
                self.level();
                self.leg = Leg::Feed;
                self.loops_due = 0;
            }
        } else {
            let to = self.goal - self.pos;
            let flat = mx((to.x * to.x + to.z * to.z).sqrt(), 1e-4);
            let mut want_pitch = clampf(to.y.atan2(flat), -0.45, 0.45) * 0.8;
            let before = self.pos + self.f_axis * (0.5 * self.size);
            let floor = mx(w.low(self.pos.x, self.pos.z), w.low(before.x, before.z));
            if self.pos.y < floor && self.leg != Leg::Bolt {
                let short = clamp01((floor - self.pos.y) / (0.3 * self.size));
                want_pitch = mx(want_pitch, 0.35 * short);
                lift += 0.2 * self.size * short;
            }
            let roof = w.high(self.pos.z);
            if self.pos.y > roof {
                want_pitch = mn(want_pitch, -0.3 * clamp01((self.pos.y - roof) / (0.3 * self.size)));
            }
            let off = wrap_angle(to.z.atan2(to.x) - self.yaw);
            let under = self.pos.y - w.ground(self.pos.x, self.pos.z) - 0.1 * self.size;
            let tilt = clampf(under / (0.45 * self.size), 0.1, 0.94).asin();
            let wide = if w.tank() { 0.6 } else { 0.22 + 0.25 * smooth(0.5, 2.0, off.abs()) };
            let most = (if self.leg == Leg::Bolt { 1.0 } else { wide }) * (0.5 + 0.5 * mn(tilt, 1.0));
            self.yaw_rate += (clampf(off * 0.6, -most, most) - self.yaw_rate) * mn(1.0, dt * 1.2);
            self.yaw = wrap_angle(self.yaw + self.yaw_rate * dt);
            self.pitch += (want_pitch - self.pitch) * mn(1.0, dt * 0.8);
            self.bank += (clampf(self.yaw_rate * 1.3, -tilt, tilt) - self.bank) * mn(1.0, dt * 1.2);
            self.frame();
        }
        let surge = 1.0 + 0.03 * self.flap * (2.0 * self.beat - 0.9).sin();
        self.vel = self.f_axis * (self.speed * surge) + v3(0.0, lift, 0.0) + world.current;
        self.pos += self.vel * dt;
    }

    fn hold(&mut self, room: &Room) {
        let n = ACROSS.len() - 1;
        let t0 = self.wings[0][n];
        let t1 = self.wings[1][n];
        let ends = [
            self.place(0.2, 0.0, 0.0),
            self.place(-0.25, 0.0, 0.0),
            self.place(-0.11, t0.y, -t0.z),
            self.place(-0.11, t1.y, t1.z),
        ];
        if room.enclosed() {
            for end in ends {
                let held = room.contain(end, 0.03 * self.size, false);
                self.pos += held - end;
            }
        } else {
            let mut rise = 0.0f32;
            for end in ends.into_iter().chain(std::iter::once(self.pos - self.u_axis * (0.06 * self.size))) {
                rise = mx(rise, room.over(end.x, end.z) + 0.03 * self.size - end.y);
            }
            self.pos.y += rise;
            self.pos = room.contain(self.pos, self.radius(), true);
            self.pos.z = mx(self.pos.z, room.depth().0 - 0.5);
        }
    }

    fn trail(&mut self, dt: f32, room: &Room) {
        let link = 0.55 * self.size / (LINKS - 1) as f32;
        self.tail[0] = self.place(-0.245, 0.004, 0.0);
        let mut way = -self.f_axis;
        for k in 1..LINKS {
            let u = k as f32 / (LINKS - 1) as f32;
            let mut p = self.tail[k];
            let stiff = 14.0 * (1.0 - u) * (1.0 - u) + 0.6;
            let straight = self.tail[k - 1] + way * link;
            p += (straight - p) * mn(1.0, stiff * dt);
            way = norm(p - self.tail[k - 1], way);
            p = self.tail[k - 1] + way * link;
            if room.enclosed() {
                p = room.contain(p, 0.01 * self.size, false);
            } else {
                p.y = mx(p.y, room.sand(p.x, p.z) + 0.01 * self.size);
            }
            self.tail[k] = p;
        }
    }

    fn lit(&self, p: V3, n: V3, s: V3, cam: &Camera, world: &World, mass: f32) -> f32 {
        let sun = mx(0.0, dot(n, world.light));
        let eye = mx(0.0, dot(n, norm_y(cam.pos - p)));
        let ripple = 0.74 + 0.52 * vnoise(p.x * 2.8 + world.time * 0.8, p.z * 2.8 + p.y * 1.5 - world.time * 0.5);
        let l = (0.2 + 0.5 * sun * ripple + 0.3 * eye + 0.12 * mx(0.0, -n.y)) * (0.7 + 0.45 * mass);
        mn(l, 1.0) * (0.45 + 0.55 * cam.fog(s.z))
    }

    fn draw_disc(&self, pen: &mut Pen, world: &World) {
        let cam = pen.cam;
        let n = ACROSS.len();
        let lines = 2 * n - 1;
        let mut top = vec![V3::ZERO; lines * W_CHORD];
        let mut under = vec![V3::ZERO; lines * W_CHORD];
        let mut par = vec![V3::ZERO; lines * W_CHORD];
        let mut lean = vec![V3::ZERO; lines];

        for (s, lean_s) in lean.iter_mut().enumerate().take(lines) {
            let j = s.abs_diff(n - 1);
            let side: f32 = if s < n - 1 { -1.0 } else { 1.0 };
            let l = self.wings[if side > 0.0 { 1 } else { 0 }][j];
            let out = ACROSS[j];
            let fx = front_edge(out);
            let bx = back_edge(out);
            let pivot = lerp(fx, bx, 0.35);
            let (sr, cr) = (l.roll.sin(), l.roll.cos());
            let (st, ct) = (l.twist.sin(), l.twist.cos());
            let nrm = self.f_axis * -st + self.u_axis * (ct * cr) + self.s_axis * (-side * ct * sr);
            *lean_s = nrm;
            for i in 0..=ALONG {
                let c = chord_at(i);
                let dx = lerp(fx, bx, c) - pivot;
                let mid = self.place(pivot + dx * ct, l.y + dx * st * cr, side * (l.z - dx * st * sr));
                let (mut sx, mut sy) = skin_thickness(c, out);
                let lip = lip_weight(c, out);
                sx += (0.006 + 0.026 * self.gape) * lip;
                sy += (0.012 + 0.058 * self.gape) * lip;
                let k = s * W_CHORD + i;
                top[k] = mid + nrm * (sx * self.size);
                under[k] = mid - nrm * (sy * self.size);
                par[k] = v3(pivot + dx, side * out, c);
            }
        }

        let mut tv = vec![Vtx::default(); lines * W_CHORD];
        let mut bv = vec![Vtx::default(); lines * W_CHORD];
        for s in 0..lines {
            let sa = s.saturating_sub(1);
            let sb = (s + 1).min(lines - 1);
            for i in 0..=ALONG {
                let ia = i.saturating_sub(1);
                let ib = (i + 1).min(ALONG);
                let k = s * W_CHORD + i;
                let up = norm(
                    cross(top[s * W_CHORD + ib] - top[s * W_CHORD + ia], top[sb * W_CHORD + i] - top[sa * W_CHORD + i]),
                    lean[s],
                );
                let down = norm(
                    cross(
                        under[sb * W_CHORD + i] - under[sa * W_CHORD + i],
                        under[s * W_CHORD + ib] - under[s * W_CHORD + ia],
                    ),
                    -lean[s],
                );
                let st = cam.project(top[k]);
                let sd = cam.project(under[k]);
                let mass = clamp01(length(top[k] - under[k]) / (0.1 * self.size)).sqrt();
                tv[k] = Vtx { s: st, lum: self.lit(top[k], up, st, cam, world, mass), p: par[k] };
                bv[k] = Vtx { s: sd, lum: self.lit(under[k], down, sd, cam, world, mass), p: par[k] };
            }
        }

        for s in 0..(lines - 1) {
            for i in 0..ALONG {
                let a = s * W_CHORD + i;
                let b = a + 1;
                let c = a + W_CHORD;
                let d = c + 1;
                pen.surface(&tv[a], &tv[b], &tv[c], BACK_PART);
                pen.surface(&tv[c], &tv[b], &tv[d], BACK_PART);
                pen.surface(&bv[a], &bv[c], &bv[b], BELLY_PART);
                pen.surface(&bv[c], &bv[d], &bv[b], BELLY_PART);
            }
        }

        // Mouth cavity
        let mut roof = Vec::with_capacity(7);
        let mut deep = Vec::with_capacity(7);
        let mut jaw = Vec::with_capacity(7);
        for s in (n - 4)..=(n + 2) {
            let k = s * W_CHORD;
            let out = par[k].y;
            let open = lip_weight(0.0, out);
            let inner = (top[k] + under[k]) * 0.5 - self.f_axis * ((0.012 + 0.045 * self.gape) * open * self.size);
            let dim = 0.45 + 0.55 * cam.fog(tv[k].s.z);
            roof.push(Vtx { s: tv[k].s, lum: 0.3 * dim, p: v3(out, 0.0, self.gape) });
            deep.push(Vtx { s: cam.project(inner), lum: 0.12 * dim, p: v3(out, 0.5, self.gape) });
            jaw.push(Vtx { s: bv[k].s, lum: 0.3 * dim, p: v3(out, 1.0, self.gape) });
        }
        for q in 0..(roof.len() - 1) {
            pen.surface(&roof[q], &deep[q], &roof[q + 1], MOUTH_PART);
            pen.surface(&roof[q + 1], &deep[q], &deep[q + 1], MOUTH_PART);
            pen.surface(&deep[q], &jaw[q], &deep[q + 1], MOUTH_PART);
            pen.surface(&deep[q + 1], &jaw[q], &jaw[q + 1], MOUTH_PART);
        }

        self.draw_lobe(pen, world, -1.0, LOBE_PART);
        self.draw_lobe(pen, world, 1.0, LOBE_PART + 1);
        self.draw_fin(pen, world);
        self.draw_whip(pen, world);
        self.draw_marks(pen);

        for side in [-1.0f32, 1.0] {
            let s = cam.project(self.place(0.168, 0.004, side * 0.109));
            pen.dot(s, 0.45 + 0.55 * cam.fog(s.z), V3::ZERO, EYE_PART);
        }
    }

    fn draw_lobe(&self, pen: &mut Pen, world: &World, side: f32, part: usize) {
        let cam = pen.cam;
        const N: usize = 5;
        const K: usize = 6;
        let mut mid = [V3::ZERO; N + 1];
        for (k, slot) in mid.iter_mut().enumerate() {
            let t = k as f32 / N as f32;
            let rolled = v3(0.105 * t, -0.014 * t, side * 0.012 * t);
            let open = v3(0.1 * t, -0.07 * t - 0.03 * t * t, side * (0.012 * t - 0.058 * t * t));
            *slot = v3(0.184, -0.012, side * 0.094) + lerp3(open, rolled, self.furl);
        }
        let mut ring_v = [Vtx::default(); (N + 1) * K];
        for k in 0..=N {
            let t = k as f32 / N as f32;
            let along = norm(mid[(k + 1).min(N)] - mid[k.saturating_sub(1)], v3(1.0, 0.0, 0.0));
            let down = norm(v3(0.0, -1.0, 0.0) + along * along.y, v3(0.0, -1.0, 0.0));
            let out = cross(along, down);
            let cap = mx(1.0 - t.powf(6.0), 0.0).sqrt();
            let round = 0.024 * (1.0 - 0.4 * t) * cap;
            let tall = lerp(0.04 * (1.0 - 0.3 * t) * cap, round, self.furl);
            let thin = lerp(0.011 * cap, round, self.furl);
            for q in 0..K {
                let a = q as f32 / K as f32 * TAU;
                let local = mid[k] + down * (tall * a.cos()) + out * (thin * a.sin());
                let nl = norm(down * (thin * a.cos()) + out * (tall * a.sin()), down);
                let p = self.place(local.x, local.y, local.z);
                let nrm = self.f_axis * nl.x + self.u_axis * nl.y + self.s_axis * nl.z;
                let s = cam.project(p);
                ring_v[k * K + q] = Vtx {
                    s,
                    lum: self.lit(p, nrm, s, cam, world, 0.6),
                    p: v3(clamp01(0.5 - 0.6 * side * nl.z), t, 0.0),
                };
            }
        }
        for k in 0..N {
            for q in 0..K {
                let qb = (q + 1) % K;
                pen.surface(&ring_v[k * K + q], &ring_v[(k + 1) * K + q], &ring_v[k * K + qb], part);
                pen.surface(&ring_v[k * K + qb], &ring_v[(k + 1) * K + q], &ring_v[(k + 1) * K + qb], part);
            }
        }
    }

    fn under_belly(&self, x: f32, z: f32) -> V3 {
        let side: f32 = if z < 0.0 { -1.0 } else { 1.0 };
        let a = mn(z.abs(), 0.5);
        let line = &self.wings[if side > 0.0 { 1 } else { 0 }];
        let mut j = 1;
        while j < ACROSS.len() - 1 && ACROSS[j] < a {
            j += 1;
        }
        let t = clamp01((a - ACROSS[j - 1]) / mx(ACROSS[j] - ACROSS[j - 1], 1e-5));
        let l0 = line[j - 1];
        let l1 = line[j];
        let roll = lerp(l0.roll, l1.roll, t);
        let twist = lerp(l0.twist, l1.twist, t);
        let fx = front_edge(a);
        let bx = back_edge(a);
        let pivot = lerp(fx, bx, 0.35);
        let (sr, cr) = (roll.sin(), roll.cos());
        let (st, ct) = (twist.sin(), twist.cos());
        let nrm = self.f_axis * -st + self.u_axis * (ct * cr) + self.s_axis * (-side * ct * sr);
        let dx = x - pivot;
        let c = clamp01((fx - x) / mx(fx - bx, 1e-4));
        let skin = skin_thickness(c, a).1 + (0.012 + 0.058 * self.gape) * lip_weight(c, a);
        self.place(pivot + dx * ct, lerp(l0.y, l1.y, t) + dx * st * cr, side * (lerp(l0.z, l1.z, t) - dx * st * sr))
            - nrm * ((skin + 0.03) * self.size)
    }

    fn draw_marks(&self, pen: &mut Pen) {
        let cam = pen.cam;
        for side in [-1.0f32, 1.0] {
            for k in 0..5 {
                let n = k as f32;
                let inner = 0.054 - 0.006 * n;
                let long = 0.085 - 0.006 * n;
                let x = 0.118 - 0.0265 * n;
                let a = cam.project(self.under_belly(x, side * inner));
                let b = cam.project(self.under_belly(x - 0.12 * long, side * (inner + long)));
                let dx = b.x - a.x;
                let dy = b.y - a.y;
                let len = mx((dx * dx + dy * dy).sqrt(), 1e-4);
                let dim = 0.45 + 0.55 * cam.fog(a.z);
                pen.thread(a, b, dim, dim, v3(dx / len, dy / len, 0.0), GILL_PART);
            }
        }
        for &s in &self.spots {
            let p = cam.project(self.under_belly(s.x, s.y));
            pen.dot(p, 0.45 + 0.55 * cam.fog(p.z), V3::ZERO, SPOT_PART);
        }
    }

    fn draw_fin(&self, pen: &mut Pen, world: &World) {
        let cam = pen.cam;
        let on = |x: f32| skin_thickness((0.2 - x) / (0.2 - back_edge(0.0)), 0.0).0;
        let vtx = |x: f32, y: f32, z: f32, n: V3| {
            let p = self.place(x, y, z);
            let s = cam.project(p);
            Vtx { s, lum: self.lit(p, n, s, cam, world, 0.6), p: v3(x, z, 0.5) }
        };
        for side in [-1.0f32, 1.0] {
            let n = norm_y(self.s_axis * side + self.u_axis * 0.35);
            let a = vtx(-0.185, on(-0.185) - 0.004, 0.0, n);
            let b = vtx(-0.222, on(-0.222) - 0.004, side * 0.011, n);
            let c = vtx(-0.238, on(-0.238) + 0.046, 0.0, n);
            let d = vtx(-0.256, 0.006, 0.0, n);
            pen.surface(&a, &b, &c, FIN_PART);
            pen.surface(&b, &d, &c, FIN_PART);
        }
    }

    fn draw_whip(&self, pen: &mut Pen, world: &World) {
        let cam = pen.cam;
        const K: usize = 4;
        let mut ring_s = [(V3::ZERO, 0.0f32); LINKS * K];
        let mut sc = [V3::ZERO; LINKS];
        let mut mid = [0.0f32; LINKS];
        for k in 0..LINKS {
            let u = k as f32 / (LINKS - 1) as f32;
            let along = norm(self.tail[(k + 1).min(LINKS - 1)] - self.tail[k.saturating_sub(1)], -self.f_axis);
            let view = norm_y(cam.pos - self.tail[k]);
            let e1 = norm(cross(along, view), v3(1.0, 0.0, 0.0));
            let e2 = cross(e1, along);
            let rad = self.size * lerp(0.011, 0.003, u);
            sc[k] = cam.project(self.tail[k]);
            mid[k] = self.lit(self.tail[k], view, sc[k], cam, world, 0.6);
            for q in 0..K {
                let a = q as f32 / K as f32 * TAU;
                let nrm = e1 * a.cos() + e2 * a.sin();
                let p = self.tail[k] + nrm * rad;
                let s = cam.project(p);
                ring_s[k * K + q] = (s, self.lit(p, nrm, s, cam, world, 0.6));
            }
        }
        for k in 0..(LINKS - 1) {
            let ax = sc[k + 1].x - sc[k].x;
            let ay = sc[k + 1].y - sc[k].y;
            let al = mx((ax * ax + ay * ay).sqrt(), 1e-4);
            let pa = v3(k as f32 / (LINKS - 1) as f32, ax / al, ay / al);
            let pb = v3((k + 1) as f32 / (LINKS - 1) as f32, ax / al, ay / al);
            for q in 0..K {
                let qb = (q + 1) % K;
                let v0 = Vtx { s: ring_s[k * K + q].0, lum: ring_s[k * K + q].1, p: pa };
                let v1 = Vtx { s: ring_s[(k + 1) * K + q].0, lum: ring_s[(k + 1) * K + q].1, p: pb };
                let v2 = Vtx { s: ring_s[k * K + qb].0, lum: ring_s[k * K + qb].1, p: pa };
                let v3v = Vtx { s: ring_s[(k + 1) * K + qb].0, lum: ring_s[(k + 1) * K + qb].1, p: pb };
                pen.surface(&v0, &v1, &v2, TAIL_PART);
                pen.surface(&v2, &v1, &v3v, TAIL_PART);
            }
            let mut p0 = sc[k];
            let mut p1 = sc[k + 1];
            p0.z += 0.006;
            p1.z += 0.006;
            pen.thread(p0, p1, mid[k], mid[k + 1], (pa + pb) / 2.0, TAIL_PART);
        }
    }

    fn shade_back(&self, patch: &Patch, l: f32) -> (u8, V3) {
        let par = patch.par();
        let x = par.x;
        let a = par.y.abs();
        let mut tint = lerp3(INK, SLATE, smooth(0.1, 0.75, l));
        if !self.black && patch.part() == BACK_PART {
            let edge = if a < 0.1 {
                lerp(0.03, 0.085, smooth(0.015, 0.1, a))
            } else {
                mn(0.085 + (a - 0.1) * 1.5, front_edge(a) - 0.03)
            };
            let shoulder = smooth(0.012, 0.035, a)
                * smooth(0.31, 0.2, a)
                * smooth(0.0, 0.012, edge - x)
                * smooth(0.12, 0.035, edge - x);
            let chevron = smooth(0.014, 0.004, (x + 0.19 - 0.9 * a).abs()) * smooth(0.075, 0.05, a);
            tint = lerp3(tint, PALE, 0.85 * mx(shoulder, 0.6 * chevron));
        }
        let e = patch.rim();
        if e.edge {
            return (
                rim_glyph(e.gx, e.gy, true),
                lerp3(tint, if self.black { PALE } else { STEEL }, 0.6) * (0.6 + 0.5 * l),
            );
        }
        (fill_glyph(l), tint * ((if self.black { 0.62 } else { 0.5 }) + 0.62 * l))
    }

    fn shade_belly(&self, patch: &Patch, l: f32) -> (u8, V3) {
        let par = patch.par();
        let x = par.x;
        let a = par.y.abs();
        let ch = par.z;
        let mut tint = lerp3(ASH, WHITE, smooth(0.05, 0.6, l));
        if self.black {
            tint =
                lerp3(lerp3(INK, SLATE, smooth(0.05, 0.6, l)), tint, smooth(0.15, 0.09, a + 0.45 * (x + 0.03).abs()));
        }
        tint = lerp3(tint, SOOT, 0.6 * smooth(0.78, 0.97, ch) * smooth(0.1, 0.25, a));
        tint = lerp3(tint, ASH, 0.5 * smooth(0.4, 0.5, a));
        let e = patch.rim();
        if e.edge {
            return (
                rim_glyph(e.gx, e.gy, true),
                lerp3(tint, PALE, if self.black { 0.6 } else { 0.0 }) * (0.6 + 0.45 * l),
            );
        }
        (fill_glyph(l), tint * ((if self.black { 0.62 } else { 0.5 }) + 0.6 * l))
    }
}

#[inline(always)]
fn fill_glyph(l: f32) -> u8 {
    let idx = (clamp01((l - 0.1) / 0.62) * RAMP.len() as f32) as usize;
    RAMP[idx.min(RAMP.len() - 1)]
}

impl Creature for Manta {
    fn as_any(&self) -> &dyn Any {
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

    fn size(&self) -> f32 {
        self.size
    }

    fn facing(&self) -> V3 {
        self.f_axis
    }

    fn radius(&self) -> f32 {
        0.1 * self.size
    }

    fn reach(&self) -> f32 {
        0.12 * self.size
    }

    fn set_size(&mut self, size: f32) {
        let old = self.size;
        self.size = size;
        if old != size && old > 0.0 {
            let k = size / old;
            if k.is_finite() {
                for t in &mut self.tail {
                    *t = self.pos + (*t - self.pos) * k;
                }
            }
        }
    }

    fn mood(&self) -> &'static str {
        match self.leg {
            Leg::Cruise => "cruise",
            Leg::Clean => "clean",
            Leg::Feed => "feed",
            Leg::Loop => "loop",
            Leg::Follow => "follow",
            Leg::Bolt => "bolt",
        }
    }

    fn set(&mut self, knob: &str, value: f32) {
        match knob {
            "pace" => self.pace = clampf(value, 0.3, 3.0),
            "loops" => self.loopy = clampf(value, 0.0, 4.0),
            _ => {}
        }
    }

    fn choose(&mut self, knob: &str, word: &str) {
        if knob == "colour" {
            self.black = word == "black";
        }
    }

    fn shove(&mut self, by: V3) {
        self.pos += by;
        for t in &mut self.tail {
            *t += by;
        }
    }

    fn step(&mut self, dt: f32, world: &World) {
        let w = Waters::new(world, self.size);
        self.leg_time += dt;
        self.calm -= dt;
        self.decide(world, &w);
        self.beat_wings(dt);
        self.fly(dt, world, &w);
        self.hold(&world.room);
        self.trail(dt, &world.room);
    }

    fn draw(&self, pen: &mut Pen, world: &World) {
        self.draw_disc(pen, world);
    }

    fn cell(&self, patch: &Patch) -> (u8, V3) {
        let l = if patch.lum().is_finite() { clamp01(patch.lum()) } else { 0.0 };
        let par = patch.par();
        match patch.part() {
            BACK_PART | FIN_PART => self.shade_back(patch, l),
            BELLY_PART => self.shade_belly(patch, l),
            MOUTH_PART => {
                let e = patch.rim();
                if e.edge && par.z > 0.4 {
                    return (rim_glyph(e.gx, e.gy, true), RAKE * (0.5 + 0.5 * l));
                }
                let plate = par.z > 0.5 && ((par.x * 110.0).floor() as i64 & 1) == 0;
                (if plate { b'|' } else { b'-' }, (if plate { RAKE } else { MAW }) * (0.55 + 1.2 * l))
            }
            TAIL_PART => (stroke_glyph(par.y, par.z), lerp3(SLATE, INK, clamp01(par.x)) * (0.6 + 0.5 * l)),
            EYE_PART => (b'o', PALE * (0.5 + 0.5 * l)),
            GILL_PART => {
                let g = if par.y.abs() < 0.42 * par.x.abs() { b'=' } else { stroke_glyph(par.x, par.y) };
                (g, SOOT * (0.6 + 0.5 * l))
            }
            SPOT_PART => (b'o', SOOT * (0.6 + 0.5 * l)),
            _ => {
                let tint = lerp3(
                    lerp3(INK, SLATE, smooth(0.1, 0.75, l)),
                    if self.black { ASH } else { PALE },
                    0.8 * clamp01(par.x),
                );
                let e = patch.rim();
                if e.edge {
                    return (rim_glyph(e.gx, e.gy, true), lerp3(tint, STEEL, 0.4) * (0.55 + 0.5 * l));
                }
                (fill_glyph(l), tint * (0.5 + 0.62 * l))
            }
        }
    }

    fn push_out(&self, p: V3, margin: f32) -> Option<V3> {
        let d = p - self.pos;
        let far = 0.56 * self.size + margin;
        if self.size <= 1e-4 || length_squared(d) >= far * far {
            return None;
        }
        let m = margin / self.size;
        let x = dot(d, self.f_axis) / self.size;
        let y = dot(d, self.u_axis) / self.size - self.bob;
        let z = dot(d, self.s_axis) / self.size;
        let line = &self.wings[if z < 0.0 { 0 } else { 1 }];
        let a = z.abs();
        let n = line.len();
        let mut j = 1;
        while j < n - 1 && line[j].z < a {
            j += 1;
        }
        if a > line[j].z + m {
            return None;
        }
        let l0 = line[j - 1];
        let l1 = line[j];
        let t = clamp01((a - l0.z) / mx(l1.z - l0.z, 1e-5));
        let out = lerp(ACROSS[j - 1], ACROSS[j], t);
        let fx = front_edge(out);
        let bx = back_edge(out);
        if fx - bx <= 1e-4 || x >= fx + m || x <= bx - m {
            return None;
        }
        let c = clamp01((fx - x) / (fx - bx));
        let (mut sx, mut sy) = skin_thickness(c, out);
        let lip = lip_weight(c, out);
        sx += (0.006 + 0.026 * self.gape) * lip;
        sy += (0.012 + 0.058 * self.gape) * lip;
        let over = y - lerp(l0.y, l1.y, t) - (x - lerp(fx, bx, 0.35)) * lerp(l0.twist, l1.twist, t).sin();
        if over >= sx + m || over <= -sy - m {
            return None;
        }
        let up = sx + m - over;
        let down = over + sy + m;
        Some(p + self.u_axis * ((if up < down { up } else { -down }) * self.size))
    }
}

/// Where a manta flies, from the room and its own size.
struct Waters<'a> {
    room: &'a Room,
    size: f32,
    walkers: Vec<V3>,
}

impl<'a> Waters<'a> {
    fn new(world: &'a World, size: f32) -> Self {
        Waters { room: &world.room, size, walkers: world.bodies.iter().filter(|b| b.on_floor).map(|b| b.pos).collect() }
    }

    fn tank(&self) -> bool {
        self.room.enclosed()
    }

    fn stations(&self) -> Vec<&Landmark> {
        self.room.landmarks().iter().filter(|m| matches!(m.kind, LandmarkKind::Shelter | LandmarkKind::Post)).collect()
    }

    fn ground(&self, x: f32, z: f32) -> f32 {
        let mut y = self.room.over(x, z);
        if let Some(low) = self.room.bottom(z) {
            y = mx(y, low);
        }
        for m in self.room.landmarks() {
            match m.kind {
                LandmarkKind::Shelter => {
                    y = mx(y, m.at.y + m.high + 0.75 * smooth(1.6, 0.8, m.spread(x, z)));
                }
                LandmarkKind::Post => {
                    let (dx, dz) = (x - m.at.x, z - m.at.z);
                    y = mx(y, m.at.y + 0.72 * smooth(1.0, 0.45, (dx * dx + dz * dz).sqrt()));
                }
                LandmarkKind::Block => {
                    y = mx(y, self.room.sand(m.at.x, m.at.z) + 0.32 * smooth(1.3, 0.8, m.spread(x, z)));
                }
                _ => {}
            }
        }
        y
    }

    fn low(&self, x: f32, z: f32) -> f32 {
        let clear = self.ground(x, z) + 0.24 * self.size;
        let far = 0.78 * self.size;
        let mut y = clear;
        for &c in &self.walkers {
            let dx = x - c.x;
            let dz = z - c.z;
            let d2 = dx * dx + dz * dz;
            if d2 < far * far {
                y = mx(y, c.y + (far * far - d2).sqrt());
            }
        }
        if let Some(m) = self.room.landmarks_of(LandmarkKind::Shelter).next().filter(|m| z < m.at.z) {
            // Behind the anemone the belly needs to clear its arms as the eye sees them.
            let eye = self.room.eye();
            let k = mx(eye.z - z, 1.0) / eye.z;
            let behind = smooth(1.75, 1.25, (x - m.at.x).abs() / mx(m.across.0 * k, 1e-3));
            y = mx(y, lerp(y, eye.y + (m.at.y + m.high + 1.1 - eye.y) * k + 0.1 * self.size, behind));
        }
        mn(y, mx(self.high(z) - 0.05 * self.size, clear))
    }

    fn high(&self, z: f32) -> f32 {
        self.room.ceiling(z) - (if self.tank() { 0.24 } else { 0.3 }) * self.size
    }

    fn side(&self, z: f32) -> f32 {
        if self.tank() {
            mx(self.room.half_width(z) - 0.52 * self.size, 0.04)
        } else {
            mx(self.room.half_width(z) - 0.25 * self.size, 0.2)
        }
    }

    fn far(&self, z: f32) -> f32 {
        if self.tank() {
            self.side(z)
        } else {
            self.room.half_width(z) + mn(0.7 * self.size, LEEWAY - 0.35)
        }
    }

    fn depths(&self) -> (f32, f32) {
        let front = if self.room.from_below() { 0.35 } else { 0.3 };
        let back = if self.room.from_below() { 0.35 } else { 0.1 };
        let lo = self.room.depth().0 + (if self.tank() { 0.42 } else { back }) * self.size;
        let hi = self.room.depth().1 - (if self.tank() { 0.42 } else { front }) * self.size;
        let mid = (self.room.depth().0 + self.room.depth().1) / 2.0;
        if lo <= hi {
            (lo, hi)
        } else {
            (mid, mid)
        }
    }

    fn fit(&self, p: V3) -> V3 {
        let (zlo, zhi) = self.depths();
        let z = clampf(p.z, zlo, zhi);
        let w = self.far(z);
        let x = clampf(p.x, -w, w);
        let lo = self.low(x, z);
        v3(x, clampf(p.y, lo, mx(self.high(z), lo)), z)
    }

    fn anywhere(&self, rng: &mut Rng) -> V3 {
        let (zlo, zhi) = self.depths();
        let z = rng.range(zlo, zhi);
        let w = if self.tank() { self.side(z) } else { mx(self.room.half_width(z) - 0.3 * self.size, 0.1) };
        let x = rng.range(-w, w);
        let lo = self.low(x, z);
        v3(x, lerp(lo, mx(self.high(z), lo), rng.uni()), z)
    }

    fn across(&self, p: V3, rng: &mut Rng) -> V3 {
        let (zlo, zhi) = self.depths();
        let deep = rng.uni();
        let z = lerp(zlo, zhi, if self.room.from_below() { deep } else { deep.powf(2.0) });
        let out = p.x.abs() < self.side(p.z) && rng.uni() < 0.15;
        let x = (if p.x > 0.0 { -1.0 } else { 1.0 })
            * (if out { self.far(z) } else { rng.range(0.25, 1.0) * self.side(z) });
        let lo = self.low(x, z);
        v3(x, lerp(lo, mx(self.high(z), lo), rng.uni()), z)
    }

    fn around(&self, p: V3, way: f32, rng: &mut Rng) -> V3 {
        let (zlo, zhi) = self.depths();
        let zc = (zlo + zhi) / 2.0;
        let zr = mx((zhi - zlo) / 2.0, 0.01);
        let xr = mx(self.side(zc), 0.01);
        let a = ((p.z - zc) / zr).atan2(p.x / xr) + way * rng.range(0.9, 1.7);
        let share = rng.range(0.7, 1.0);
        let x = xr * share * a.cos();
        let z = zc + zr * share * a.sin();
        let lo = self.low(x, z);
        v3(x, lerp(lo, mx(self.high(z), lo), rng.uni()), z)
    }
}
