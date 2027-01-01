//! Port of parity/swift/Jellyfish.swift: a moon jellyfish, Aurelia aurita.
//! Its bell is a sheet the ring muscle pulls in and the jelly springs back;
//! the water its walls sweep aside is what moves and turns it. The tentacles
//! round its edge and the four arms round its mouth are chains the water takes
//! along.

use std::any::Any;
use std::rc::Rc;

use crate::cellbuffer::{rim_glyph, stroke_glyph, Vtx};
use crate::core::*;
use crate::creature::{Birth, Body, Creature, Crowd, Knob, KnobKind, Realm, Species, Storage, World};
use crate::habitat::SceneKind;
use crate::pen::{Patch, Pen};
use crate::room::{LandmarkKind, Room};

/// Across the bell at rest, in world units.
pub const BASE_SIZE: f32 = 0.7;
pub static SPECIES: Species = Species {
    key: "jelly",
    title: "Jellyfish",
    about: "The moon jellyfish.",
    realm: Realm::Water,
    home: &[SceneKind::Reef, SceneKind::Forest],
    size: BASE_SIZE,
    sizes: &[(SceneKind::Aquarium, 0.36)],
    most: 9,
    parts: 40,
    heft: 0.4,
    knobs: &[
        Knob {
            key: "tentacles",
            storage: Storage::Key("tentacles"),
            about: "How long the tentacles round the edge of a jellyfish's bell are, next to a moon jellyfish's own short ones.",
            kind: KnobKind::Amount(-0.9, 3.0),
        },
        Knob {
            key: "arms",
            storage: Storage::Key("arms"),
            about: "How large the four frilled arms that hang from the middle of a jellyfish are.",
            kind: KnobKind::Amount(-0.9, 2.0),
        },
        Knob {
            key: "weight",
            storage: Storage::Key("weight"),
            about: "How much heavier than the water a jellyfish is. A lighter one hangs in the water between beats and swims gently. A heavier one sinks sooner and has to beat harder and more often.",
            kind: KnobKind::Amount(-0.8, 1.0),
        },
    ],
    crowds: &[(SceneKind::Forest, Crowd { count: 3, spread: 0.25 })],
};

pub const TENTACLE_COUNT: usize = 12;
pub const FILL: &[u8] = b".:;~=oO0";
pub const DENSE: &[u8] = b"o08@";

const RINGS: usize = 12;
const SECTORS: usize = 8;

/// the push of water on a wall that meets it hollow side first, and round side first
const CUP_DRAG: f32 = 1.4;
const DOME_DRAG: f32 = 0.6;
const SIDE_DRAG: f32 = 1.1;
/// How hard the wall takes hold of the water when it swings in, and when it
/// springs back out. Set so that a beat takes it as far as moon jellyfish have
/// been measured to go: about half a bell.
const POWER_STROKE: f32 = 18.0;
const RECOVERY_STROKE: f32 = 6.0;
const MASS_SHARE: f32 = 0.3;
/// how far it is still pulled in when the quick part of springing back is over
const SLACK: f32 = 0.14;

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub bell: V3,
    pub deep: V3,
    pub gonad: V3,
    pub canal: V3,
    pub arm: V3,
    pub thread: V3,
}

/// they take the colour of what they eat
pub const LOOKS: [Look; 3] = [
    Look {
        bell: rgb(206.0, 208.0, 255.0),
        deep: rgb(92.0, 96.0, 196.0),
        gonad: rgb(255.0, 112.0, 206.0),
        canal: rgb(176.0, 156.0, 255.0),
        arm: rgb(255.0, 200.0, 238.0),
        thread: rgb(196.0, 176.0, 255.0),
    },
    Look {
        bell: rgb(255.0, 212.0, 226.0),
        deep: rgb(176.0, 84.0, 146.0),
        gonad: rgb(255.0, 104.0, 132.0),
        canal: rgb(255.0, 156.0, 190.0),
        arm: rgb(255.0, 226.0, 232.0),
        thread: rgb(255.0, 176.0, 204.0),
    },
    Look {
        bell: rgb(186.0, 238.0, 255.0),
        deep: rgb(52.0, 124.0, 196.0),
        gonad: rgb(170.0, 132.0, 255.0),
        canal: rgb(120.0, 200.0, 255.0),
        arm: rgb(214.0, 244.0, 255.0),
        thread: rgb(150.0, 214.0, 255.0),
    },
];

/// How far a wall leans from level along the bell, apex to edge, at rest:
/// a lens, level on top and running out to a thin edge.
#[inline(always)]
fn flat_at(i: usize) -> f32 {
    let s = i as f32 / RINGS as f32;
    1.12 * s * smooth(0.0, 0.3, s) - 0.22 * smooth(0.7, 1.0, s)
}

/// How much further when pulled in. The middle of the bell is thick and keeps
/// its shape: the ring muscle folds the outer part down round a shoulder and
/// draws the edge in under it.
#[inline(always)]
fn curl_at(i: usize) -> f32 {
    let s = i as f32 / RINGS as f32;
    1.4 * smooth(0.4, 0.78, s) + 0.57 * smooth(0.68, 0.95, s)
}

/// The thin edge beyond the muscle, which the water holds back: it follows
/// the wall late and leans less.
#[inline(always)]
fn brim_at(i: usize) -> f32 {
    smooth(0.8, 1.0, i as f32 / RINGS as f32)
}

#[derive(Clone, Copy, Default)]
struct V2 {
    x: f32,
    y: f32,
}

impl V2 {
    const ZERO: V2 = V2 { x: 0.0, y: 0.0 };

    #[inline(always)]
    fn new(x: f32, y: f32) -> V2 {
        V2 { x, y }
    }

    #[inline(always)]
    fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
}

/// One line down the bell from its top to its edge: how far out, how high,
/// how steep, how far pulled in.
#[derive(Clone)]
struct Profile {
    r: [f32; RINGS + 1],
    y: [f32; RINGS + 1],
    phi: [f32; RINGS + 1],
    c: [f32; RINGS + 1],
}

impl Default for Profile {
    fn default() -> Profile {
        Profile { r: [0.0; RINGS + 1], y: [0.0; RINGS + 1], phi: [0.0; RINGS + 1], c: [0.0; RINGS + 1] }
    }
}

struct Strand {
    az: f32,
    link: f32,
    p: Vec<V3>,
    v: Vec<V3>,
    phase: f32,
}

impl Strand {
    /// no two alike: 0...1, from which each has its own length, weight and way with the water
    #[inline(always)]
    fn temper(&self) -> f32 {
        self.phase / TAU
    }
}

#[derive(Clone, Copy)]
struct Bone {
    a: V3,
    b: V3,
    r: f32,
}

pub struct Jellyfish {
    id: usize,
    space: Rc<Room>,
    pub look: Look,
    size: f32,
    /// how long the tentacles are next to the usual
    reach: f32,
    /// how large the arms round the mouth are next to the usual
    arm_scale: f32,
    /// how much heavier than the water it is next to the usual
    pub weight: f32,

    pub pos: V3,
    pub vel: V3,
    pub axis: V3,
    e1: V3,
    e2: V3,
    spin: V3,
    rng: Rng,

    /// seconds since this beat began, how long until the next, and how long a beat is for its size
    since: f32,
    period: f32,
    period_before: f32,
    /// how far in the bell still was when this beat began, and the one before
    left: f32,
    left_before: f32,
    tempo: f32,
    power: f32,
    /// what the beats before have left in the muscle: one soon after another pulls harder
    tone: f32,
    /// where on the edge this beat starts, and the next: the far side follows a moment later
    first: V2,
    next: V2,
    rests: bool,
    /// the side it turns to, which pulls in less and a moment later than the other: in the bell's own frame
    lean: V2,

    goal: V3,
    want: V3,
    beats_left: i32,
    hush: bool,
    /// the sand touched since the last beat; a moon jellyfish swims up from a touch and keeps on a while (Albert 2011)
    felt: bool,
    rising: bool,

    wall_r: [f32; SECTORS * (RINGS + 1)],
    wall_y: [f32; SECTORS * (RINGS + 1)],
    has_walls: bool,
    around: Profile,
    scratch: Profile,
    rim_was: V2,
    rim_vel: V2,
    cavity: f32,
    /// the water going out through the mouth of the bell, and the ring of it left turning under the bell after a refill
    jet: f32,
    eddy: f32,

    tentacles: Vec<Strand>,
    arms: Vec<Strand>,
    bones: Vec<Bone>,
    span: f32,
    flutter: f32,
    age: f32,
}

impl Jellyfish {
    pub fn new(birth: Birth<'_>) -> Jellyfish {
        let Birth { index, id, dice: mut rng, size, world, kin, scattered } = birth;
        let at = world.room.eye();
        let since = rng.range(0.0, 2.0);
        let mut j = Jellyfish {
            id,
            space: Rc::clone(&world.room),
            look: LOOKS[index % LOOKS.len()],
            size,
            reach: 1.0,
            arm_scale: 1.0,
            weight: 1.0,
            pos: at,
            vel: V3::ZERO,
            axis: v3(0.0, 1.0, 0.0),
            e1: v3(1.0, 0.0, 0.0),
            e2: v3(0.0, 0.0, 1.0),
            spin: V3::ZERO,
            rng,
            since,
            period: 2.8,
            period_before: 2.8,
            left: 0.0,
            left_before: 0.0,
            tempo: 2.6,
            power: 1.0,
            tone: 0.7,
            first: V2::ZERO,
            next: V2::ZERO,
            rests: false,
            lean: V2::ZERO,
            goal: at,
            want: v3(0.0, 1.0, 0.0),
            beats_left: 0,
            hush: false,
            felt: false,
            rising: false,
            wall_r: [0.0; SECTORS * (RINGS + 1)],
            wall_y: [0.0; SECTORS * (RINGS + 1)],
            has_walls: false,
            around: Profile::default(),
            scratch: Profile::default(),
            rim_was: V2::ZERO,
            rim_vel: V2::ZERO,
            cavity: 0.0,
            jet: 0.0,
            eddy: 0.0,
            tentacles: Vec::new(),
            arms: Vec::new(),
            bones: Vec::new(),
            span: 1.0,
            flutter: 0.0,
            age: 0.0,
        };
        j.pos = j.start(index);
        j.goal = j.pos;
        j.rig();
        if scattered {
            let kin: Vec<_> = kin.iter().map(|o| (o.pos(), o.pos())).collect();
            j.scatter(&kin);
        }
        j
    }

    fn start(&self, index: usize) -> V3 {
        const SPOTS: [V3; 5] =
            [v3(-0.55, 0.8, -0.5), v3(0.6, 0.55, -1.5), v3(0.1, 0.9, -1.0), v3(-0.8, 0.5, -1.9), v3(0.85, 0.85, 0.2)];
        let at = SPOTS[index % SPOTS.len()];
        let (lo, hi) = self.depth();
        let boxed = self.space.enclosed() || self.space.from_below();
        let z = if boxed { lerp(lo, hi, 0.5 + 0.25 * at.z) } else { at.z };
        let eye = self.space.eye();
        let wide =
            if boxed { self.space.half_width(z) } else { self.space.half_width(0.0) * mx(eye.z - z, 1.0) / eye.z };
        let x = at.x * wide;
        v3(x, lerp(self.low(x, z), self.high(z), at.y), z)
    }

    pub fn size(&self) -> f32 {
        self.size
    }

    pub fn set_size(&mut self, size: f32) {
        if self.size != size {
            let old = self.size;
            self.size = size;
            let k = if old > 0.0 { size / old } else { 1.0 };
            if k.is_finite() {
                if k < 1.0 {
                    self.vel *= k;
                }
                self.eddy *= k * k * k;
                self.felt = false;
                if self.rising {
                    self.rising = false;
                    self.goal = self.pos;
                }
            }
            self.rig();
        }
    }

    pub fn set_reach(&mut self, reach: f32) {
        if self.reach != reach {
            self.reach = reach;
            self.rig();
        }
    }

    pub fn set_arm_scale(&mut self, arm_scale: f32) {
        if self.arm_scale != arm_scale {
            self.arm_scale = arm_scale;
            self.rig();
        }
    }

    pub fn mood(&self) -> &'static str {
        if self.hush {
            "hush"
        } else {
            "swim"
        }
    }

    pub fn beat_hz(&self) -> f32 {
        1.0 / self.period
    }

    pub fn pulled_in(&self) -> f32 {
        self.around.c[RINGS / 2]
    }

    #[inline(always)]
    fn tentacle_length(&self) -> f32 {
        0.5 * self.size * self.reach
    }

    #[inline(always)]
    fn arm_length(&self) -> f32 {
        0.35 * self.size * self.arm_scale
    }

    /// Chains of the right length for its size. Ones it already has keep the way they hang.
    fn rig(&mut self) {
        self.tempo = clampf(2.6 * (self.size / 0.7).powf(0.4), 1.5, 4.2);
        self.has_walls = false;
        let mut prof = Profile::default();
        self.shape(0.0, 0.0, &mut prof);
        self.around = prof;

        let axis = self.axis;
        let vel = self.vel;
        let pos = self.pos;
        let size = self.size;
        let tentacle_len = self.tentacle_length();
        let arm_len = self.arm_length();

        let make_strand = |old: Option<&Strand>, az: f32, link: f32, length: f32, from: V3, phase: f32| -> Strand {
            let nodes = ((length / link).round() as i64).clamp(2, 40) as usize + 1;
            let step = length / (nodes - 1) as f32;
            let mut p = Vec::with_capacity(nodes);
            p.push(from);
            for k in 1..nodes {
                let mut way = -axis;
                if let Some(o) = old {
                    let at = (((k as f32) / (nodes - 1) as f32) * (o.p.len() - 1) as f32 + 0.5) as usize;
                    let at = at.min(o.p.len() - 1).max(1);
                    way = norm(o.p[at] - o.p[at - 1], -axis);
                }
                p.push(p[k - 1] + way * step);
            }
            Strand { az, link: step, p, v: vec![vel; nodes], phase }
        };

        let mut new_tentacles = Vec::with_capacity(TENTACLE_COUNT);
        for j in 0..TENTACLE_COUNT {
            let az = (j as f32 + 0.5) / TENTACLE_COUNT as f32 * TAU;
            let old = self.tentacles.get(j);
            let phase = old.map_or_else(|| self.rng.range(0.0, TAU), |o| o.phase);
            let from = old.map_or(pos, |o| o.p[0]);
            new_tentacles.push(make_strand(
                old,
                az,
                0.07 * size,
                tentacle_len * (0.75 + 0.5 * phase / TAU),
                from,
                phase,
            ));
        }
        self.tentacles = new_tentacles;

        let mut new_arms = Vec::with_capacity(4);
        for k in 0..4 {
            let old = self.arms.get(k);
            let phase = old.map_or_else(|| self.rng.range(0.0, TAU), |o| o.phase);
            let from = old.map_or(pos, |o| o.p[0]);
            new_arms.push(make_strand(old, k as f32 * PI / 2.0, 0.075 * size, arm_len, from, phase));
        }
        self.arms = new_arms;
        self.span = 0.6 * size + mx(1.25 * tentacle_len, arm_len);
    }

    /// Put anywhere in its water, at any moment of a beat, tipped a little any way.
    fn scatter(&mut self, kin: &[(V3, V3)]) {
        self.pick_goal(kin);
        self.pos = self.goal;
        self.pick_goal(kin);
        let tip = v3(self.rng.range(-0.5, 0.5), 1.0, self.rng.range(-0.3, 0.3));
        self.axis = norm_y(tip);
        self.frame();
        self.since = self.rng.range(0.0, self.period);
        self.rig();
    }

    // the bell

    /// How far the ring muscle has the bell pulled in, `t` seconds into a beat
    /// that began with it at `from`: a squeeze that gathers speed, held a
    /// moment, the jelly springing most of the way back fast, and the rest of
    /// the way for as long as it is left alone.
    fn pull(&self, t: f32, from: f32) -> f32 {
        let squeeze = 0.27 * self.tempo;
        let hold = 0.14 * self.tempo;
        let spring = 0.3 * self.tempo;
        if t < squeeze {
            let x = (mx(t, 0.0) / squeeze).powf(1.4);
            return lerp(from, 1.0, x * x * (3.0 - 2.0 * x));
        }
        if t < squeeze + hold {
            return 1.0;
        }
        if t < squeeze + hold + spring {
            let x = (mx(t - squeeze - hold, 0.0) / spring).powf(0.75);
            return lerp(1.0, SLACK, x * x * (3.0 - 2.0 * x));
        }
        SLACK * (-(t - squeeze - hold - spring) / (0.45 * self.tempo)).exp()
    }

    /// The line down the bell on the side where `lean` comes to `k` and where
    /// this beat began to `w`. The edge follows the top a moment late.
    fn shape(&self, k: f32, w: f32, f: &mut Profile) {
        let turning = self.lean.len();
        let late = self.tempo * (0.04 * (turning + k) + 0.015 * (1.0 - w));
        let hard = self.power * (1.0 - 0.5 * k) / (1.0 + 0.5 * turning);
        // the bell bends and does not stretch
        let step = 0.6 * self.size / RINGS as f32;
        let mut r: f32 = 0.0;
        let mut y: f32 = 0.12 * self.size;
        let mut before: f32 = 0.0;
        for i in 0..=RINGS {
            let t = self.since - late - self.tempo * (0.08 * i as f32 / RINGS as f32 + 0.1 * brim_at(i));
            // what is late is still at the beat before
            let c = hard
                * if t < 0.0 { self.pull(t + self.period_before, self.left_before) } else { self.pull(t, self.left) };
            // the further in, the harder the jelly is to fold
            let phi = flat_at(i) + c * (1.25 - 0.45 * c) * curl_at(i) - brim_at(i) * 0.4 * c;
            if i > 0 {
                let mid = (phi + before) / 2.0;
                r += mid.cos() * step;
                y -= mid.sin() * step;
            }
            before = phi;
            f.r[i] = r;
            f.y[i] = y;
            f.phi[i] = phi;
            f.c[i] = c;
        }
    }

    #[inline(always)]
    fn thick(&self, i: usize, c: f32) -> f32 {
        let s = i as f32 / RINGS as f32;
        self.size * (0.07 * (1.0 - s * s) + 0.012) * (1.0 + 0.3 * c)
    }

    /// The water the bell holds, and the opening it leaves by.
    fn hollow(&self, f: &Profile) -> (f32, f32) {
        let mut v: f32 = 0.0;
        let t0 = self.thick(0, f.c[0]);
        let mut r0 = f.r[0] - t0 * f.phi[0].sin();
        let mut y0 = f.y[0] - t0 * f.phi[0].cos();
        for i in 1..=RINGS {
            let t = self.thick(i, f.c[i]);
            let r1 = f.r[i] - t * f.phi[i].sin();
            let y1 = f.y[i] - t * f.phi[i].cos();
            let r = (r0 + r1) / 2.0;
            v += PI * r * r * (y0 - y1);
            r0 = r1;
            y0 = y1;
        }
        (v, PI * f.r[RINGS] * f.r[RINGS])
    }

    fn frame(&mut self) {
        self.e1 = norm(self.e1 - self.axis * dot(self.e1, self.axis), v3(1.0, 0.0, 0.0));
        self.e2 = cross(self.axis, self.e1);
    }

    // where it goes

    /// Keep the strands clear of the sand and clam, and the bell above the anemone.
    fn low(&self, x: f32, z: f32) -> f32 {
        let hang = 0.3 * self.size + 0.35 * mx(self.tentacle_length(), self.arm_length());
        let mut floor = self.space.over(x, z);
        if let Some(anemone) = self.space.landmarks_of(LandmarkKind::Shelter).next() {
            let eye = self.space.eye();
            let k = mx(eye.z - z, 1.0) / eye.z;
            let behind = smooth(1.75, 1.25, x.abs() / (anemone.across.0 * k)) * if z < 0.0 { 1.0 } else { 0.0 };
            let over = mx(smooth(1.7, 0.7, anemone.spread(x, z)), behind);
            floor = mx(floor, lerp(floor, eye.y + (1.2 - eye.y) * mx(k, 1.0), over));
        }
        if let Some(bottom) = self.space.bottom(z) {
            floor = mx(floor, bottom);
        }
        mn(floor + hang, self.high(z) - 0.2)
    }

    fn high(&self, z: f32) -> f32 {
        self.space.ceiling(z) - (if self.space.enclosed() { 0.45 } else { 0.4 }) * self.size
    }

    fn side(&self, z: f32) -> f32 {
        if self.space.enclosed() {
            return mx(self.space.half_width(z) - 0.6 * self.size, 0.1);
        }
        if self.space.from_below() {
            return mx(self.space.half_width(z) - 0.6 * self.size, 0.3);
        }
        let eye = self.space.eye();
        mx(self.space.half_width(0.0) * mx(eye.z - z, 1.0) / eye.z - 0.6 * self.size, 0.3)
    }

    fn depth(&self) -> (f32, f32) {
        let (lo, hi) = self.space.depth();
        if self.space.enclosed() {
            (lo + 0.35, hi - 0.3)
        } else {
            (lo, hi)
        }
    }

    fn pick_goal(&mut self, kin: &[(V3, V3)]) {
        self.hush = self.rng.uni() < 0.3;
        self.rests = self.hush;
        self.beats_left = if self.hush { 2 + self.rng.int(3) as i32 } else { 6 + self.rng.int(12) as i32 };
        let (z_lo, z_hi) = self.depth();
        // somewhere across the picture from here, and of a few such places the one with the most room to itself
        let mut room: f32 = -1.0;
        for _ in 0..6 {
            let z = self.rng.range(z_lo, z_hi);
            let w = self.side(z);
            let x = self.rng.range(-w, w);
            let lo = self.low(x, z);
            let hi = mx(self.high(z) - 0.2 * self.size, lo);
            let at = v3(x, lerp(lo, hi, self.rng.uni()), z);
            let mut clear = mn((at.x - self.pos.x).abs(), 2.0 * self.size);
            for &(now, soon) in kin {
                clear = mn(clear, mn(length(at - now), length(at - soon)));
            }
            if clear > room {
                room = clear;
                self.goal = at;
            }
        }
    }

    /// Straight up from where it was touched, a few body lengths, beating hard all the way.
    fn rise(&mut self) {
        self.rising = true;
        self.hush = false;
        self.rests = false;
        self.beats_left = 3 + self.rng.int(3) as i32;
        let lo = self.low(self.pos.x, self.pos.z);
        let top = mx(self.high(self.pos.z) - 0.2 * self.size, lo);
        self.goal =
            v3(self.pos.x, clampf(mx(self.pos.y, lo) + self.size * self.rng.range(1.5, 3.0), lo, top), self.pos.z);
    }

    /// What it decides between one beat and the next: where to head, how soon
    /// to beat again and how hard.
    fn begin_beat(&mut self, kin: &[(V3, V3)]) {
        self.left_before = self.left;
        self.left = self.pull(self.period, self.left);
        self.period_before = self.period;
        self.since -= self.period;
        self.beats_left -= 1;
        // carried out of its water, it thinks again
        let astray = self.pos.x.abs() > self.side(self.pos.z) + 0.5 * self.size && self.goal.x.abs() > self.pos.x.abs();
        if self.felt {
            self.felt = false;
            self.rise();
        } else if self.beats_left <= 0 || astray || length(self.goal - self.pos) < 0.6 * self.size {
            self.rising = false;
            self.pick_goal(kin);
        }
        // It leans the way it is going and no further: bell up, it holds its height by how hard and how
        // often it beats, and sinks when it eases off.
        let to = self.goal - self.pos;
        let across = (to.x * to.x + to.z * to.z).sqrt();
        let lo = self.low(self.pos.x, self.pos.z);
        let hi = self.high(self.pos.z);
        let aim = clampf(self.goal.y, lo, mx(hi - 0.2 * self.size, lo));
        let mut eager = if self.rising {
            1.0
        } else {
            clampf(0.4 + 1.3 * (aim - self.pos.y) / self.size - 2.5 * self.vel.y / self.size, 0.05, 1.0)
        };
        if self.hush {
            eager *= 0.6;
        }
        // near as low as it goes, it does not wait
        eager = mx(eager, mn(1.0 - (self.pos.y - lo) / (0.6 * self.size), 1.0));
        // with height to spare it leans further over and goes across, not up
        let over = 0.8 * (1.0 + 2.5 * (1.0 - eager));
        let heading = norm_y(
            v3(to.x, 0.0, to.z) * (over * mn(across / (2.0 * self.size), 1.0) / mx(across, 1e-3)) + v3(0.0, 1.0, 0.0),
        );
        self.want = heading;
        // from where the bell will be pointing in a moment, as it is turning now
        let soon = norm_y(self.axis + cross(self.spin, self.axis) * 1.2);
        let off = self.want - soon * dot(self.want, soon);
        let mut l = V2::new(dot(off, self.e1) * 1.1, dot(off, self.e2) * 1.1);
        let n = l.len();
        if n > 1.0 {
            l.x /= n;
            l.y /= n;
        }
        self.lean = l;

        // Eight organs round the edge each count to the next beat on their own. The first there starts
        // it, on its side of the bell, and sets the others back: no two beats are quite as far apart.
        self.first = self.next;
        let mut soonest = f32::INFINITY;
        for k in 0..8 {
            let t = self.rng.range(0.9, lerp(2.9, 2.3, eager));
            if t < soonest {
                soonest = t;
                // Swift folds the eight fixed directions. Keep the angle in
                // Float, then round the trig results once. Windows cosf is
                // one bit off at seven eighths of a turn.
                let az = f64::from(k as f32 / 8.0 * TAU);
                self.next = V2::new(az.cos() as f32, az.sin() as f32);
            }
        }
        // a rested muscle pulls weakly, and the beats that follow build on each other
        let left = self.tone * (-self.period_before / (1.5 * self.tempo)).exp();
        self.tone = left + (1.0 - left) * 0.55;
        self.power = lerp(0.85, 1.0, eager) * mn(0.72 + 0.7 * left, 1.0) * self.rng.range(0.72, 1.0);
        self.period = self.tempo * soonest * lerp(1.3, 0.95, eager);
        // as high as it wants to be and water under it to spare, it lets itself sink for a while
        if (self.rests || eager < 0.2) && self.pos.y - lo > 1.2 * self.size {
            self.rests = false;
            self.period += self.tempo * self.rng.range(0.7, 1.8);
        }
        // but no longer than it takes to sink to where it should not be
        self.period = mx(
            mn(self.period, 0.85 * self.tempo + mx(self.pos.y - lo, 0.0) / (0.2 * self.size * self.weight.sqrt())),
            0.85 * self.tempo,
        );
    }

    fn update(&mut self, dt: f32, current: V3, bodies: &[Body]) {
        self.since += dt;
        if self.since >= self.period {
            let kin: Vec<_> = bodies
                .iter()
                .filter(|o| o.id != self.id && o.species == SPECIES.key)
                .map(|o| (o.pos, o.pos + o.vel * self.period))
                .collect();
            self.begin_beat(&kin);
        }

        // Only other species drag the surrounding water along with them.
        let dragging: Vec<_> = bodies.iter().filter(|o| o.species != SPECIES.key).map(|o| (o.pos, o.vel)).collect();
        let mut water = current;
        for &(at, vel) in &dragging {
            water += vel * (0.5 * (-length_squared(self.pos - at) / 0.2).exp());
        }

        // The bell as a whole is held back by the water it goes through: little, dome first; more, hollow
        // side first or sideways.
        let rel = self.vel - water;
        let ahead = dot(rel, self.axis);
        let aside = rel - self.axis * ahead;
        let girth = self.around.r.iter().copied().fold(0.0, mx);
        let drag = if ahead < 0.0 { CUP_DRAG } else { DOME_DRAG };
        let mut force = self.axis * (-0.5 * drag * PI * girth * girth * ahead.abs() * ahead);
        let side_rate = 0.5 * SIDE_DRAG * 0.6 * self.size * girth * length(aside);
        force -= aside * side_rate;
        let mut torque = V3::ZERO;
        let mut still = 0.0;
        let mut still_torque = V3::ZERO;
        let grip_in = POWER_STROKE * self.weight.powf(1.15);

        // Its own stroke: every patch of the wall pushes on the water squarely, as hard as the square of
        // how much faster it swings than the water it is in already. The edge swinging in drives the bell,
        // and one side swinging before the other turns it.
        let mut scratch = std::mem::take(&mut self.scratch);
        for j in 0..SECTORS {
            let az = (j as f32 + 0.5) / SECTORS as f32 * TAU;
            let (ca, sa) = (az.cos(), az.sin());
            let out = self.e1 * ca + self.e2 * sa;
            let turn_out = cross(out, self.axis);
            self.shape(self.lean.x * ca + self.lean.y * sa, self.first.x * ca + self.first.y * sa, &mut scratch);
            let o = j * (RINGS + 1);
            if self.has_walls {
                for i in 1..=RINGS {
                    let r = (scratch.r[i] + scratch.r[i - 1]) / 2.0;
                    let phi = (scratch.phi[i] + scratch.phi[i - 1]) / 2.0;
                    let ur = (scratch.r[i] - self.wall_r[o + i]) / dt;
                    let uy = (scratch.y[i] - self.wall_y[o + i]) / dt;
                    let stroke = ur * phi.sin() + uy * phi.cos();
                    let slip = stroke + ahead * phi.cos();
                    let dr = scratch.r[i] - scratch.r[i - 1];
                    let dy = scratch.y[i] - scratch.y[i - 1];
                    let patch = TAU / SECTORS as f32 * r * (dr * dr + dy * dy).sqrt();
                    let grip = if stroke < 0.0 { grip_in } else { RECOVERY_STROKE };
                    let push = phi.cos() * -0.5 * grip * stroke.abs() * stroke * patch;
                    still += push;
                    still_torque += turn_out * (r * push);
                    if (slip * stroke).partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                        continue;
                    }
                    // across the bell the water inside presses on both walls alike: what is left is along the axis
                    let f = self.axis * (phi.cos() * -0.5 * grip * slip.abs() * slip * patch);
                    force += f;
                    torque += cross(out * r, f);
                }
            }
            for i in 0..=RINGS {
                self.wall_r[o + i] = scratch.r[i];
                self.wall_y[o + i] = scratch.y[i];
            }
        }
        self.scratch = scratch;

        let mut around = std::mem::take(&mut self.around);
        self.shape(0.0, 0.0, &mut around);
        let (volume, mouth) = self.hollow(&around);
        let rim_now = V2::new(around.r[RINGS], around.y[RINGS]);
        self.around = around;

        let mut flux: f32 = 0.0;
        if self.has_walls {
            flux = (volume - self.cavity) / dt;
            self.rim_vel = V2::new((rim_now.x - self.rim_was.x) / dt, (rim_now.y - self.rim_was.y) / dt);
        }
        self.cavity = volume;
        self.rim_was = rim_now;
        self.has_walls = true;
        self.jet = -flux / mx(mouth, 1e-5);
        // the ring of water a refill leaves turning under the bell goes on pushing it for a while
        if flux > 0.0 {
            self.eddy += flux * dt;
        }
        self.eddy *= (-dt / (0.22 * self.tempo)).exp();

        let mass = MASS_SHARE * self.size * self.size * self.size;
        // Drag can stop the bell in a step. Reversing it would make the smallest bells accelerate.
        let back = dot(force, self.axis) - still;
        let along = back.abs() * dt > mx(ahead.abs(), 1e-3 * self.size) * mass;
        if along || side_rate * dt > mass {
            let keep = if along { mx(-ahead * mass / (back * dt), 0.0) } else { 1.0 };
            force = self.axis * (still + back * keep) - aside * mn(side_rate, mass / dt);
            torque = still_torque + (torque - still_torque) * keep;
        }
        let mut acc = force / mass;
        acc += self.axis * (5.0 * self.eddy / mass * self.size / (self.tempo * self.tempo));
        acc -= rel * 0.1;
        // a very little heavier than the water
        acc.y -= 0.04 * self.size * self.weight;
        self.vel += acc * dt;
        self.pos += self.vel * dt;

        // what hangs under the bell weighs it upright
        let mut turn = torque / (0.05 * mass * self.size * self.size);
        turn += cross(self.axis, v3(0.0, 1.0, 0.0)) * (0.1 * self.weight);
        let resist = 0.15 + 2.0 * length(self.spin);
        turn -= self.spin * mn(resist, 1.0 / dt);
        self.spin += turn * dt;
        self.axis = norm_y(self.axis + cross(self.spin, self.axis) * dt);
        self.frame();

        let floor = self.space.sand(self.pos.x, self.pos.z) + 0.3 * self.size;
        if self.pos.y < floor {
            self.felt = true;
            self.pos.y = floor;
            self.vel.y = mx(self.vel.y, 0.0);
        }
        if self.space.enclosed() {
            // the glass does not give, and neither does the surface
            let room = self.space.half_width(self.pos.z) - 0.5 * self.size;
            if self.pos.x.abs() > room {
                self.pos.x = clampf(self.pos.x, -room, room);
                self.vel.x = 0.0;
            }
            let front = self.space.depth().1 - 0.5 * self.size;
            let back = self.space.depth().0 + 0.5 * self.size;
            if self.pos.z > front || self.pos.z < back {
                self.pos.z = clampf(self.pos.z, back, front);
                self.vel.z = 0.0;
            }
            let top = self.space.ceiling(self.pos.z);
            if self.pos.y > top - 0.3 * self.size {
                self.pos.y = top - 0.3 * self.size;
                self.vel.y = mn(self.vel.y, 0.0);
            }
        }

        self.trail(dt, current, bodies, &dragging);
        // a touch sets the beat off early
        if self.felt {
            self.period = mx(mn(self.period, self.since + 0.05 * self.tempo), 0.85 * self.tempo);
        }
    }

    // what hangs from it

    /// The water at a place near the bell: what it drags along, what it squirts
    /// out or draws in, and what its edge sweeps with it.
    fn flow(&self, p: V3, still: V3) -> V3 {
        let mut w = still;
        let d = p - self.pos;
        let h = dot(d, self.axis);
        if h >= 0.14 * self.size {
            return w;
        }
        let off = d - self.axis * h;
        let rho = length(off);
        let mouth_r = self.around.r[RINGS];
        let mouth_y = self.around.y[RINGS];
        let g =
            (-rho * rho / (1.3 * mouth_r * mouth_r + 1e-6)).exp() * (-mx(mouth_y - h, 0.0) / (1.2 * self.size)).exp();
        w += (self.vel - still) * (0.6 * g) - self.axis * (0.9 * self.jet * g);
        let dr = rho - mouth_r;
        let dy = h - mouth_y;
        let near = (-(dr * dr + dy * dy) / (0.07 * self.size * self.size)).exp();
        let out = if rho > 1e-5 { off / rho } else { self.e1 };
        w += (out * self.rim_vel.x + self.axis * self.rim_vel.y) * (0.8 * near);
        w
    }

    /// A point that is in the jelly of the bell goes out under it.
    fn clear_of_bell(&self, p: V3, margin: f32) -> V3 {
        let d = p - self.pos;
        let h = dot(d, self.axis);
        let off = d - self.axis * h;
        let rho = length(off);
        let mut i = 1;
        while i < RINGS && self.around.r[i] < rho && self.around.r[i + 1] > self.around.r[i] {
            i += 1;
        }
        if self.around.r[i] < rho {
            return p;
        }
        let t = clamp01((rho - self.around.r[i - 1]) / mx(self.around.r[i] - self.around.r[i - 1], 1e-5));
        let top = lerp(self.around.y[i - 1], self.around.y[i], t);
        let below = top - lerp(self.thick(i - 1, self.around.c[i - 1]), self.thick(i, self.around.c[i]), t);
        if !(h > below - margin && h < top + margin) {
            return p;
        }
        self.pos + off + self.axis * (below - margin)
    }

    #[allow(clippy::too_many_arguments)]
    fn step_strand(
        &self,
        s: &mut Strand,
        dt: f32,
        still: V3,
        dragging: &[(V3, V3)],
        near: &[&Body],
        root: V3,
        lead: V3,
        rad: f32,
        firm: f32,
        sink: f32,
        drag: (f32, f32),
    ) -> bool {
        let mut touched = false;
        let n = s.p.len();
        let from = s.p.clone();
        s.p[0] = root;
        for k in 1..n {
            let u = k as f32 / (n - 1) as f32;
            let mut w = self.flow(from[k], still);
            for &(at, vel) in dragging {
                w += vel * (0.6 * (-length_squared(from[k] - at) / 0.15).exp());
            }
            // the water is never quite still, and each strand is in a little of it that is its own
            let q = from[k] * (5.0 / self.size);
            let ph = s.phase;
            w += v3(
                (q.y + 0.7 * self.age + ph).sin() + 0.5 * (2.3 * q.y - 1.1 * self.age + 2.0 * ph).sin(),
                0.4 * (q.x - 0.5 * self.age + 3.0 * ph).sin(),
                (0.8 * q.y - 0.6 * self.age + 5.0 * ph).cos(),
            ) * (0.05 * self.size * (0.3 + u));
            // the thinner it is, the less it does but go where the water goes
            let mut v = s.v[k];
            let temper = s.temper();
            v += (w - v3(0.0, sink * (0.7 + 0.6 * temper), 0.0) - v)
                * mn(1.0, lerp(drag.0, drag.1, u) * (1.2 - 0.4 * temper) * dt);
            // and it does not shake: a point goes with the ones beside it
            let beside = if k + 1 < n { (s.v[k - 1] + s.v[k + 1]) / 2.0 } else { s.v[k - 1] };
            v += (beside - v) * mn(1.0, 5.0 * dt);
            let mut p = from[k] + v * dt;
            let along = k as f32 * s.link;
            let stiff = firm * (-along / (0.1 * self.size)).exp();
            if stiff > 0.02 {
                let straight = if k == 1 { lead } else { norm(s.p[k - 1] - s.p[k - 2], lead) };
                p += (s.p[k - 1] + straight * s.link - p) * mn(1.0, stiff * dt);
            }
            s.p[k] = p;
        }
        for _ in 0..4 {
            for k in 1..n {
                let d = s.p[k] - s.p[k - 1];
                let len = length(d);
                if len <= 1e-6 {
                    continue;
                }
                let fix = d * ((len - s.link) / len);
                // the root is held; further out, the thicker end of a link gives less
                let give: f32 = if k == 1 { 0.0 } else { 0.4 };
                s.p[k - 1] += fix * give;
                s.p[k] -= fix * (1.0 - give);
            }
        }
        for k in 1..n {
            let mut p = self.clear_of_bell(s.p[k], rad);
            for o in near {
                if let Some(q) = o.clear(p, rad) {
                    p = q;
                }
            }
            let ground = self.space.sand(p.x, p.z) + rad;
            if p.y < ground {
                p.y = ground;
                touched = true;
            }
            s.p[k] = p;
            let mut v = (p - from[k]) / dt;
            let fast = length(v);
            let most = 2.5 * self.size;
            if fast > most {
                v *= most / fast;
            }
            s.v[k] = v;
        }
        s.v[0] = (root - from[0]) / dt;
        touched
    }

    fn trail(&mut self, dt: f32, still: V3, bodies: &[Body], dragging: &[(V3, V3)]) {
        let near: Vec<_> = bodies
            .iter()
            .filter(|o| o.id != self.id && length(o.pos - self.pos) < 2.0 * self.span + o.reach + o.radius)
            .collect();
        self.age += dt;
        if self.age > 4000.0 {
            self.age -= 4000.0;
        }
        self.flutter += dt * (0.12 + 0.5 * length(self.vel) / self.size);
        if self.flutter > 1000.0 * TAU {
            self.flutter -= 1000.0 * TAU;
        }

        let mut tentacles = std::mem::take(&mut self.tentacles);
        let mut scratch = std::mem::take(&mut self.scratch);
        for t in tentacles.iter_mut() {
            let az = t.az;
            let (ca, sa) = (az.cos(), az.sin());
            let out = self.e1 * ca + self.e2 * sa;
            self.shape(self.lean.x * ca + self.lean.y * sa, self.first.x * ca + self.first.y * sa, &mut scratch);
            let root = self.pos + out * scratch.r[RINGS] + self.axis * scratch.y[RINGS];
            let lead = out * scratch.phi[RINGS].cos() - self.axis * scratch.phi[RINGS].sin();
            if self.step_strand(
                t,
                dt,
                still,
                dragging,
                &near,
                root,
                norm_y(lead * 0.35 - self.axis),
                0.02 * self.size,
                5.0,
                0.26 * self.size,
                (4.0, 9.0),
            ) {
                self.felt = true;
            }
        }
        self.scratch = scratch;
        self.tentacles = tentacles;

        let mouth = self.pos + self.axis * (self.around.y[0] - self.thick(0, self.around.c[0]) - 0.07 * self.size);
        let mut arms = std::mem::take(&mut self.arms);
        for a in arms.iter_mut() {
            let out = self.e1 * a.az.cos() + self.e2 * a.az.sin();
            if self.step_strand(
                a,
                dt,
                still,
                dragging,
                &near,
                mouth + out * (0.1 * self.size),
                norm_y(out * 0.7 - self.axis),
                0.035 * self.size,
                4.0,
                0.16 * self.size,
                (2.2, 4.5),
            ) {
                self.felt = true;
            }
        }
        self.arms = arms;

        self.bones.clear();
        for t in &self.tentacles {
            let stride = ((t.p.len() - 1) / 4).max(1);
            let mut k = 0;
            while k < t.p.len() - 1 {
                let to = (k + stride).min(t.p.len() - 1);
                self.bones.push(Bone { a: t.p[k], b: t.p[to], r: 0.02 * self.size });
                k = to;
            }
        }
        for a in &self.arms {
            for k in 1..a.p.len() {
                self.bones.push(Bone { a: a.p[k - 1], b: a.p[k], r: 0.05 * self.size });
            }
        }
    }

    pub fn push_out_of_bell(&self, p: V3, margin: f32) -> Option<V3> {
        let top = 0.12 * self.size;
        let bottom = self.around.y[RINGS];
        let centre = self.pos + self.axis * ((top + bottom) / 2.0);
        let d = p - centre;
        let a = 0.5 * self.size + margin;
        let b = (top - bottom) / 2.0 + margin;
        if length_squared(d) > a * a {
            return None;
        }
        let h = dot(d, self.axis);
        let off = d - self.axis * h;
        let q = length_squared(off) / (a * a) + h * h / (b * b);
        if q >= 1.0 || q < 1e-6 {
            return None;
        }
        Some(centre + d / q.sqrt())
    }

    pub fn push_out(&self, p: V3, margin: f32) -> Option<V3> {
        let far = self.span + margin;
        if length_squared(p - self.pos) > far * far {
            return None;
        }
        if let Some(q) = self.push_out_of_bell(p, margin) {
            return Some(q);
        }
        for bone in &self.bones {
            let ab = bone.b - bone.a;
            let t = clamp01(dot(p - bone.a, ab) / mx(length_squared(ab), 1e-8));
            let nearest = bone.a + ab * t;
            let off = p - nearest;
            let len = length(off);
            let reach = bone.r + margin;
            if len < reach && len > 1e-5 {
                return Some(nearest + off * (reach / len));
            }
        }
        None
    }

    // drawing

    fn draw_bell(&self, pen: &mut Pen, time: f32) {
        let cam = pen.cam;
        const NT: usize = 32;
        let mut outer = vec![Vtx::default(); (RINGS + 1) * NT];
        let mut inner = vec![Vtx::default(); (RINGS + 1) * NT];
        let mut f = Profile::default();
        let ld = light_dir();
        for j in 0..NT {
            let az = j as f32 / NT as f32 * TAU;
            let (ca, sa) = (az.cos(), az.sin());
            let out = self.e1 * ca + self.e2 * sa;
            self.shape(self.lean.x * ca + self.lean.y * sa, self.first.x * ca + self.first.y * sa, &mut f);
            // eight shallow notches in the edge, a lobe between each two
            let lobe = 0.035 * self.size * ((4.0 * az).sin().abs().powf(0.7) - 0.35);
            f.r[RINGS] += f.phi[RINGS].cos() * lobe;
            f.y[RINGS] -= f.phi[RINGS].sin() * lobe;
            for i in 0..=RINGS {
                let s = i as f32 / RINGS as f32;
                let n = out * f.phi[i].sin() + self.axis * f.phi[i].cos();
                let p = self.pos + out * f.r[i] + self.axis * f.y[i];
                let sp = cam.project(p);
                let dim = 0.5 + 0.5 * cam.fog(sp.z);
                // clear jelly: brightest where the eye looks along it, at its edges.
                // Seen straight on, the dot can round slightly over 1, and pow of < 0 is NaN.
                let along = mx(0.0, 1.0 - dot(n, norm_y(cam.pos - p)).abs());
                let ripple = 0.86 + 0.28 * vnoise(p.x * 3.1 + time * 0.9, p.y * 2.2 + p.z * 3.1 - time * 0.6);
                let l = (0.36 + 0.55 * along.powf(1.4) + 0.3 * mx(0.0, dot(n, ld))) * ripple;
                outer[i * NT + j] = Vtx { s: sp, lum: mn(l, 1.0) * dim, p: v3(s, ca, sa) };
                let q = p - n * self.thick(i, f.c[i]);
                let li = (0.3 + 0.45 * along.powf(1.4)) * ripple;
                inner[i * NT + j] = Vtx { s: cam.project(q), lum: mn(li, 1.0) * dim, p: v3(2.0 + s, ca, sa) };
            }
        }
        for i in 0..RINGS {
            for j in 0..NT {
                let jb = (j + 1) % NT;
                pen.surface(&outer[i * NT + j], &outer[(i + 1) * NT + j], &outer[i * NT + jb], 0);
                pen.surface(&outer[i * NT + jb], &outer[(i + 1) * NT + j], &outer[(i + 1) * NT + jb], 0);
                pen.surface(&inner[i * NT + j], &inner[(i + 1) * NT + j], &inner[i * NT + jb], 1);
                pen.surface(&inner[i * NT + jb], &inner[(i + 1) * NT + j], &inner[(i + 1) * NT + jb], 1);
            }
        }
        // the lip joins the two faces
        for j in 0..NT {
            let jb = (j + 1) % NT;
            let mut a = inner[RINGS * NT + j];
            let mut b = inner[RINGS * NT + jb];
            a.p.x = 1.0;
            b.p.x = 1.0;
            pen.surface(&outer[RINGS * NT + j], &a, &outer[RINGS * NT + jb], 0);
            pen.surface(&outer[RINGS * NT + jb], &a, &b, 0);
        }

        // the short stalk the mouth is on, and the four arms round it
        let roof = self.pos + self.axis * (self.around.y[0] - self.thick(0, self.around.c[0]));
        let stalk = [roof, roof - self.axis * (0.04 * self.size), roof - self.axis * (0.085 * self.size)];
        let stalk_r = [0.07 * self.size, 0.055 * self.size, 0.05 * self.size];
        let stalk_t = [2.0, 2.02, 2.05];
        self.tube(pen, &stalk, &stalk_r, &stalk_t, 2, 6, time);
        for (k, a) in self.arms.iter().enumerate() {
            self.ribbon(pen, a, 3 + k);
        }

        for (j, t) in self.tentacles.iter().enumerate() {
            let n = t.p.len();
            let mut rad = Vec::with_capacity(n);
            let mut tone = Vec::with_capacity(n);
            for k in 0..n {
                let u = k as f32 / (n - 1) as f32;
                rad.push(self.size * lerp(0.022, 0.007, u));
                tone.push(u);
            }
            self.tube(pen, &t.p, &rad, &tone, 8 + j, 5, time);
        }
    }

    /// An arm round the mouth: a ribbon folded along its middle, its two edges frilled.
    fn ribbon(&self, pen: &mut Pen, a: &Strand, part: usize) {
        let cam = pen.cam;
        let n = a.p.len();
        let outward = self.e1 * a.az.cos() + self.e2 * a.az.sin();
        let mut edge = vec![Vtx::default(); n * 3];
        let mut sc = vec![V3::ZERO; n];
        let mut mid = vec![0.0f32; n];
        for k in 0..n {
            sc[k] = cam.project(a.p[k]);
        }
        for k in 0..n {
            let u = k as f32 / (n - 1) as f32;
            let ka = k.saturating_sub(1);
            let kb = (k + 1).min(n - 1);
            let t_vec = norm_y(a.p[kb] - a.p[ka]);
            let across = norm(cross(t_vec, outward), self.e1);
            let keel = cross(across, t_vec);
            let w = self.size
                * (0.7 * self.arm_scale).powf(0.6)
                * (0.05 * (1.0 - 0.5 * u) + 0.01)
                * if k == 0 { 0.6 } else { 1.0 };
            let ax = sc[kb].x - sc[ka].x;
            let ay = sc[kb].y - sc[ka].y;
            let al = mx((ax * ax + ay * ay).sqrt(), 1e-4);
            let dim = 0.5 + 0.5 * cam.fog(sc[k].z);
            let facing = dot(keel, norm_y(cam.pos - a.p[k])).abs();
            let l = (0.5 + 0.4 * facing) * (1.0 - 0.3 * u) * dim;
            mid[k] = l;
            for (j, side) in [-1.0f32, 0.0, 1.0].into_iter().enumerate() {
                let wave = (22.0 * k as f32 * a.link / self.size + a.phase + side * 1.4 - self.flutter).sin();
                let frill = 0.55 * w * smooth(0.0, 0.3, u) * wave;
                let p = a.p[k] + across * (w * side) + keel * if side == 0.0 { 0.4 * w } else { frill };
                edge[k * 3 + j] = Vtx {
                    s: cam.project(p),
                    lum: mn(l * if side == 0.0 { 1.0 } else { 0.78 + 0.2 * wave }, 1.0),
                    p: v3(2.0 + u, ax / al, ay / al),
                };
            }
        }
        for k in 0..n - 1 {
            for j in 0..2 {
                let (v0, v1, v2, v3) = (edge[k * 3 + j], edge[k * 3 + j + 1], edge[k * 3 + 3 + j], edge[k * 3 + 4 + j]);
                pen.surface(&v0, &v2, &v1, part);
                pen.surface(&v1, &v2, &v3, part);
            }
            let mut p0 = sc[k];
            let mut p1 = sc[k + 1];
            p0.z += 0.004;
            p1.z += 0.004;
            pen.thread(p0, p1, mid[k] * 0.8, mid[k + 1] * 0.8, (edge[k * 3].p + edge[k * 3 + 3].p) / 2.0, part);
        }
    }

    /// A round, soft limb through `pts`; `tone` says where along what it is.
    #[allow(clippy::too_many_arguments)]
    fn tube(&self, pen: &mut Pen, pts: &[V3], rad: &[f32], tone: &[f32], part: usize, k_sides: usize, time: f32) {
        let cam = pen.cam;
        let n = pts.len();
        let mut ring = vec![(V3::ZERO, 0.0f32); n * k_sides];
        let mut sc = vec![V3::ZERO; n];
        let mut mid = vec![0.0f32; n];
        let ld = light_dir();
        for k in 0..n {
            sc[k] = cam.project(pts[k]);
        }
        for k in 0..n {
            let t_vec = norm_y(pts[(k + 1).min(n - 1)] - pts[k.saturating_sub(1)]);
            let view = norm_y(cam.pos - pts[k]);
            let e1 = norm(cross(t_vec, view), v3(1.0, 0.0, 0.0));
            let e2 = cross(e1, t_vec);
            let dim = 0.5 + 0.5 * cam.fog(sc[k].z);
            let ripple =
                0.84 + 0.32 * vnoise(pts[k].x * 3.1 + time * 0.9, pts[k].y * 2.2 + pts[k].z * 3.1 - time * 0.6);
            mid[k] = 0.85 * ripple * dim;
            for j in 0..k_sides {
                let ang = j as f32 / k_sides as f32 * TAU;
                let nrm = e1 * ang.cos() + e2 * ang.sin();
                let l = 0.45 + 0.3 * mx(0.0, dot(nrm, ld)) + 0.25 * mx(0.0, dot(nrm, view));
                ring[k * k_sides + j] = (cam.project(pts[k] + nrm * rad[k]), mn(l * ripple, 1.0) * dim);
            }
        }
        for k in 0..n - 1 {
            let ax = sc[k + 1].x - sc[k].x;
            let ay = sc[k + 1].y - sc[k].y;
            let al = mx((ax * ax + ay * ay).sqrt(), 1e-4);
            let pa = v3(tone[k], ax / al, ay / al);
            let pb = v3(tone[k + 1], ax / al, ay / al);
            for j in 0..k_sides {
                let jb = (j + 1) % k_sides;
                let v0 = Vtx { s: ring[k * k_sides + j].0, lum: ring[k * k_sides + j].1, p: pa };
                let v1 = Vtx { s: ring[(k + 1) * k_sides + j].0, lum: ring[(k + 1) * k_sides + j].1, p: pb };
                let v2 = Vtx { s: ring[k * k_sides + jb].0, lum: ring[k * k_sides + jb].1, p: pa };
                let v3 = Vtx { s: ring[(k + 1) * k_sides + jb].0, lum: ring[(k + 1) * k_sides + jb].1, p: pb };
                pen.surface(&v0, &v1, &v2, part);
                pen.surface(&v2, &v1, &v3, part);
            }
            let mut p0 = sc[k];
            let mut p1 = sc[k + 1];
            p0.z += 0.006;
            p1.z += 0.006;
            pen.thread(p0, p1, mid[k], mid[k + 1], (pa + pb) / 2.0, part);
        }
    }

    // characters

    /// The character and colour of a cell of the bell: its rim, the four rings
    /// of the gonads showing through, on top the canals that run out to the
    /// edge, and the jelly between them.
    fn bell_cell(&self, patch: &Patch) -> (u8, V3) {
        let p = patch.par();
        let l = patch.lum();
        let under = p.x > 1.5;
        let s = clamp01(if under { p.x - 2.0 } else { p.x });

        let e = patch.rim();
        if e.edge {
            return (rim_glyph(e.gx, e.gy, true), self.look.bell * mn(0.72 + 0.4 * l, 1.0));
        }

        let (lf, rt, up, dn) = (patch.near(-1, 0), patch.near(1, 0), patch.near(0, -1), patch.near(0, 1));
        // how the angle round the bell and the way down it change from cell to cell
        let n2 = mx(p.y * p.y + p.z * p.z, 1e-4);
        let azc = (lf.y * rt.z - lf.z * rt.y) / n2 / 2.0;
        let azr = (up.y * dn.z - up.z * dn.y) / n2 / 2.0;
        let sc = (rt.x - lf.x) / 2.0;
        let sr = (dn.x - up.x) / 2.0;
        let az = p.z.atan2(p.y);

        // four horseshoes round the stomach, open towards it
        let q = (0.5 + (az / (PI / 2.0)).floor()) * PI / 2.0;
        let gx = s * az.cos() - 0.31 * q.cos();
        let gz = s * az.sin() - 0.31 * q.sin();
        let gd = (gx * gx + gz * gz).sqrt();
        let inward = -(gx * q.cos() + gz * q.sin()) / mx(gd, 1e-4);
        if (gd - 0.115).abs() < 0.055 && inward < 0.72 {
            let k = if (gd - 0.115).abs() < 0.025 { 3 } else { 1 };
            return (DENSE[k], self.look.gonad * mn(0.7 + 0.6 * l, 1.0));
        }

        let fine = (azc * azc + azr * azr).sqrt();
        if !under && s > 0.9 {
            // the band the tentacles hang from
            return (stroke_glyph(-sr, sc), self.look.bell * (0.55 + 0.5 * l));
        }
        if !under && s > 0.55 && fine > 1e-5 {
            // sixteen canals run out to the edge; fewer are drawn where they would run together
            let mut gap = PI / 8.0;
            while gap / fine < 3.5 && gap < 1.0 {
                gap *= 2.0;
            }
            if gap < 1.0 {
                let off = (az / gap - (az / gap).round()).abs() * gap;
                if off < 0.55 * fine {
                    return (stroke_glyph(-azr, azc), self.look.canal * (0.5 + 0.6 * l));
                }
            }
        }
        // the jelly between them, heavier where the eye looks along more of it
        let k = ((l.powf(0.9) * FILL.len() as f32) as usize).min(FILL.len() - 1);
        let tint = lerp3(
            lerp3(self.look.deep, self.look.bell, smooth(0.25, 0.75, l)),
            self.look.gonad,
            if gd < 0.06 { 0.4 } else { 0.0 },
        );
        (FILL[k], tint * (if under { 0.42 } else { 0.5 } + 0.55 * l))
    }

    /// The character and colour of a cell of a tentacle, or of an arm round the mouth.
    fn strand_cell(&self, patch: &Patch) -> (u8, V3) {
        let p = patch.par();
        let l = patch.lum();
        if p.x < 1.5 {
            // a tentacle is strokes that run along it, fading towards its tip
            return (
                stroke_glyph(p.y, p.z),
                lerp3(self.look.thread, self.look.deep, 0.5 * clamp01(p.x)) * (0.6 + 0.5 * l),
            );
        }
        let u = clamp01(p.x - 2.0);
        let tint = lerp3(self.look.arm, self.look.gonad, 0.35 * u);
        let e = patch.rim();
        if e.edge {
            let g = if e.gx.abs() > e.gy.abs() {
                let curly = hash01((patch.col / 2) as i64, patch.row as i64) < 0.6;
                if e.gx > 0.0 {
                    if curly {
                        b'{'
                    } else {
                        b'('
                    }
                } else if curly {
                    b'}'
                } else {
                    b')'
                }
            } else if e.gx.abs() + e.gy.abs() < 0.5 {
                stroke_glyph(p.y, p.z)
            } else {
                b'~'
            };
            return (g, tint * mn(0.7 + 0.45 * l, 1.0));
        }
        let k = ((l.powf(0.9) * FILL.len() as f32) as usize).min(FILL.len() - 1);
        (FILL[k], tint * (0.5 + 0.6 * l))
    }
}

impl Creature for Jellyfish {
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
        self.axis
    }

    fn size(&self) -> f32 {
        self.size
    }

    fn set_size(&mut self, size: f32) {
        Jellyfish::set_size(self, size);
    }

    fn mood(&self) -> &'static str {
        Jellyfish::mood(self)
    }

    fn push_out(&self, p: V3, margin: f32) -> Option<V3> {
        Jellyfish::push_out(self, p, margin)
    }

    fn set(&mut self, knob: &str, value: f32) {
        match knob {
            "tentacles" => self.set_reach(value),
            "arms" => self.set_arm_scale(value),
            "weight" => self.weight = value,
            _ => {}
        }
    }

    fn wake(&mut self, _world: &World) {
        for _ in 0..120 {
            self.update(1.0 / 60.0, V3::ZERO, &[]);
        }
    }

    fn step(&mut self, dt: f32, world: &World) {
        self.update(dt, world.current, &world.bodies);
    }

    fn draw(&self, pen: &mut Pen, world: &World) {
        self.draw_bell(pen, world.time);
    }

    fn cell(&self, patch: &Patch) -> (u8, V3) {
        if patch.part() < 2 {
            self.bell_cell(patch)
        } else {
            self.strand_cell(patch)
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
