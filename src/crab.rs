//! Port of upstream 1.1.0's Crab.swift: a Sally Lightfoot crab, a flat shell
//! on eight stepping legs and two claws it feeds with. Local coordinates are
//! (forward, up, side) in shell widths.

use crate::cellbuffer::{mat, CellBuffer, Vtx};
use crate::core::*;
use crate::fish::Fish;
use crate::seabed::Seabed;

/// Something that pushes the arms of the anemone aside as it moves.
pub trait Mover {
    fn pos(&self) -> V3;
    fn vel(&self) -> V3;
    fn push_out(&self, p: V3, margin: f32) -> Option<V3>;
}

impl Mover for Fish {
    fn pos(&self) -> V3 {
        self.pos
    }
    fn vel(&self) -> V3 {
        self.vel
    }
    fn push_out(&self, p: V3, margin: f32) -> Option<V3> {
        Fish::push_out(self, p, margin)
    }
}

/// Where the crab walks: the sand around the anemone, mostly behind it, and
/// the crown its arms grow from.
#[derive(Clone, Debug)]
pub struct CrabGround {
    pub half_w: f32,
    pub eye: V3,
    pub z_back: f32,
    pub z_front: f32,
    pub home: f32,
    pub home_z: f32,
    /// the feet of the sea fans
    pub posts: Vec<V3>,
    /// set to keep the crab to a small patch around this place, for looking at it
    pub stage: Option<V3>,
    /// in a tank: the places it goes between, how far about each it wanders
    /// and how much it likes each
    pub haunts: Vec<(V3, f32, f32)>,
    /// things too big to climb over, and how far to keep from the middle of each
    pub blocks: Vec<(V3, f32)>,
}

impl CrabGround {
    /// How far to either side the whole crab is still in view at this depth.
    pub fn reach(&self, z: f32) -> f32 {
        mx(self.half_w * (self.eye.z - z) / self.eye.z - 0.42, 0.3)
    }
}

/// shell width in world units, at its usual size
pub const BASE_W: f32 = 0.28;
pub const SHELL_OID: u16 = 2;
pub const EYE_OID: u16 = 3;
pub const LIMB_OID: u16 = 10;
pub const RAMP: &[u8] = b":=+x#%@";

pub const RED: V3 = rgb(236.0, 62.0, 46.0);
pub const DEEP: V3 = rgb(150.0, 34.0, 48.0);
pub const ORANGE: V3 = rgb(255.0, 136.0, 44.0);
pub const YELLOW: V3 = rgb(255.0, 218.0, 124.0);
pub const FACE: V3 = rgb(168.0, 204.0, 242.0);
pub const PALE: V3 = rgb(255.0, 228.0, 216.0);
pub const EYE_TINT: V3 = rgb(255.0, 240.0, 190.0);
pub const PUPIL: V3 = rgb(74.0, 64.0, 124.0);

const STANCE: f32 = 0.33;
const UPPER_LEG: f32 = 0.50;
const LOWER_LEG: f32 = 0.80;
const UPPER_ARM: f32 = 0.30;
const FOREARM: f32 = 0.32;
const SHOULDER: V3 = v3(0.38, -0.12, 0.40);
const CARRY: V3 = v3(0.60, -0.10, 0.46);
const CARRY_AIM: V3 = v3(0.25, -0.05, -1.0);

#[derive(Clone, Copy, Debug)]
struct Leg {
    side: f32,
    /// 0 is the front leg of its side, 3 the rear one
    rank: usize,
    /// each leg has its own way with a step, a little quicker or slower than the rest
    temper: f32,
    hip: V3,
    rest: V3,
    stride: f32,
    length: f32,
    /// how far its knee leans forward, and how strongly it is bowed
    lean: f32,
    bow: f32,
    foot: V3,
    from: V3,
    nudge: V3,
    swing: f32,
    /// how high this step goes, and how long it takes next to the others
    lift: f32,
    slow: f32,
    /// how far the body gets ahead of this foot before it steps again, next to its usual stride
    patience: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Spring {
    x: V3,
    v: V3,
}

impl Spring {
    fn pull(&mut self, to: V3, stiff: f32, damp: f32, dt: f32) {
        self.v += ((to - self.x) * stiff - self.v * (2.0 * damp * stiff.sqrt())) * dt;
        self.x += self.v * dt;
    }
}

#[derive(Clone, Copy, Debug)]
struct Bone {
    a: V3,
    b: V3,
    r: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Carry,
    Reach,
    Grip,
    Lift,
    Eat,
    Wipe,
    Clack,
}

#[derive(Clone, Copy, Debug)]
struct Claw {
    side: f32,
    hand: Spring,
    aim: V3,
    open: f32,
    job: Job,
    left: f32,
    total: f32,
    spot: V3,
    nook: V3,
    /// how it holds the claw while it has nothing to do with it
    rest: V3,
    slack: f32,
    dabs: i32,
    strokes: f32,
    snap: f32,
    /// how high and how far out it goes up when the crab is alarmed; not at all at 0
    up: f32,
    wide: f32,
    clack_left: f32,
}

#[derive(Clone, Copy, Debug)]
struct Eye {
    side: f32,
    look: V3,
    want: V3,
    /// how far the tip of its stalk leans, forward and to the side
    stalk: Spring,
    hold_left: f32,
    tracking: bool,
    blink: f32,
    tuck: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StirKind {
    Dig,
    Pull,
    Step,
    Snap,
}

/// What it has just done that moves the sand or can be heard: a claw digging
/// in or coming out of it, a foot coming down, a claw snapping shut.
#[derive(Clone, Copy, Debug)]
pub struct Stir {
    pub kind: StirKind,
    pub at: V3,
    pub force: f32,
}

pub struct Crab {
    pub shell_oid: u16,
    pub eye_oid: u16,
    pub limb_oid: u16,
    /// shell width in world units
    w: f32,
    stirs: Vec<Stir>,
    /// Legs drawn with an outline and a filling, like the claws, not as strokes.
    pub outlined_legs: bool,
    /// Restless in fits: for a few seconds it shifts its weight and lifts a
    /// foot or two, then it is still again.
    pub lively: bool,
    fit: f32,
    fit_left: f32,
    in_fit: bool,

    pub pos: V3,
    pub vel: V3,
    pub f: V3,
    pub u: V3,
    pub s: V3,
    pub yaw: f32,
    yaw_rate: f32,
    speed: f32,
    slope: V3,
    legs: Vec<Leg>,
    claws: Vec<Claw>,
    bones: Vec<Bone>,
    eyes: Vec<Eye>,
    next_blink: f32,
    /// the shell rocking on its legs: nose down, up and down, the side it leans to
    tilt: Spring,
    body_y: f32,
    perk: f32,
    perk_now: f32,
    gape: f32,
    chew_phase: f32,
    munch_left: f32,
    mouth_left: f32,

    target: V3,
    walking: bool,
    foraging: bool,
    in_anemone: bool,
    busy_left: f32,
    leg_time: f32,
    pace: f32,
    burst_pace: f32,
    punt: f32,
    punt_rate: f32,
    burst_left: f32,
    pause_left: f32,
    detour: f32,
    dart: f32,
    dart_left: f32,
    dart_speed: f32,
    tilt_up: f32,
    threat_roll: f32,
    swing_time: f32,
    fidget_left: f32,
    settled: bool,
    flat: f32,
    tap_left: f32,
    taps_owed: i64,
    stretch: bool,
    last_fidget: i32,
    show_left: f32,
    shuffling: bool,
    rest_yaw: f32,
    pub rear: f32,
    alarm_left: f32,
    calm_for: f32,
    chewing: bool,
    clock: f32,
}

impl Crab {
    pub fn new(start: V3, sea: &Seabed) -> Crab {
        Crab::indexed(start, sea, 0)
    }

    /// The first has the numbers the one crab always had; each other a run of its own.
    pub fn indexed(start: V3, sea: &Seabed, index: usize) -> Crab {
        let run = 800 + 64 * index as u16;
        let shell_oid = if index == 0 { SHELL_OID } else { run };
        let eye_oid = if index == 0 { EYE_OID } else { run + 1 };
        let limb_oid = if index == 0 { LIMB_OID } else { run + 8 };
        let pos = v3(start.x, sea.height(start.x, start.z) + STANCE * BASE_W, start.z);
        let mut c = Crab {
            shell_oid,
            eye_oid,
            limb_oid,
            w: BASE_W,
            stirs: Vec::new(),
            outlined_legs: false,
            lively: true,
            fit: 0.0,
            fit_left: 3.0,
            in_fit: false,
            pos,
            vel: V3::ZERO,
            f: v3(0.0, 0.0, 1.0),
            u: v3(0.0, 1.0, 0.0),
            s: v3(-1.0, 0.0, 0.0),
            yaw: PI / 2.0,
            yaw_rate: 0.0,
            speed: 0.0,
            slope: v3(0.0, 1.0, 0.0),
            legs: Vec::with_capacity(8),
            claws: Vec::with_capacity(2),
            bones: Vec::with_capacity(22),
            eyes: Vec::with_capacity(2),
            next_blink: 6.0,
            tilt: Spring::default(),
            body_y: pos.y,
            perk: 0.0,
            perk_now: 0.0,
            gape: 0.0,
            chew_phase: 0.0,
            munch_left: 0.0,
            mouth_left: 5.0,
            target: pos,
            walking: false,
            foraging: true,
            in_anemone: false,
            busy_left: 6.0,
            leg_time: 0.0,
            pace: 0.3,
            burst_pace: 0.3,
            punt: 0.0,
            punt_rate: 2.0,
            burst_left: 1.5,
            pause_left: 0.0,
            detour: 0.0,
            dart: 0.0,
            dart_left: 0.0,
            dart_speed: 0.45,
            tilt_up: 0.3,
            threat_roll: 0.0,
            swing_time: 0.4,
            fidget_left: 5.0,
            settled: false,
            flat: 0.0,
            tap_left: 1.0,
            taps_owed: 0,
            stretch: false,
            last_fidget: 5,
            show_left: 14.0,
            shuffling: false,
            rest_yaw: PI / 2.0,
            rear: 0.0,
            alarm_left: 0.0,
            calm_for: 0.0,
            chewing: false,
            clock: 0.0,
        };
        let fan: [f32; 4] = [0.75, 0.25, -0.3, -0.8];
        let reach: [f32; 4] = [0.56, 0.80, 0.86, 0.62];
        let length: [f32; 4] = [0.74, 1.0, 0.94, 0.8];
        let lean: [f32; 4] = [0.3, 0.1, -0.12, -0.32];
        let bow: [f32; 4] = [0.8, 1.15, 1.0, 1.25];
        let hip_f: [f32; 4] = [0.30, 0.10, -0.10, -0.30];
        for side in [-1.0f32, 1.0] {
            for i in 0..4 {
                c.legs.push(Leg {
                    side,
                    rank: i,
                    temper: 0.86 + 0.28 * hash01(i as i64 * 7 + 3, if side > 0.0 { 11 } else { 5 }),
                    hip: v3(hip_f[i], -0.04, side * 0.44),
                    rest: v3(hip_f[i] + reach[i] * fan[i].sin(), 0.0, side * (0.44 + reach[i] * fan[i].cos())),
                    stride: 0.09 * (0.9 + 0.07 * i as f32),
                    length: length[i],
                    lean: lean[i],
                    bow: bow[i] * if side > 0.0 { 1.0 } else { 0.9 },
                    foot: V3::ZERO,
                    from: V3::ZERO,
                    nudge: V3::ZERO,
                    swing: 1.0,
                    lift: 0.045,
                    slow: 1.0,
                    patience: 1.0,
                });
            }
            c.claws.push(Claw {
                side,
                hand: Spring { x: CARRY * v3(1.0, 1.0, side), v: V3::ZERO },
                aim: CARRY_AIM * v3(1.0, 1.0, side),
                open: 0.45,
                job: Job::Carry,
                left: if side > 0.0 { 0.4 } else { 1.5 },
                total: 1.0,
                spot: V3::ZERO,
                nook: V3::ZERO,
                rest: V3::ZERO,
                slack: 0.6,
                dabs: 0,
                strokes: 2.0,
                snap: 60.0,
                up: 0.5,
                wide: 0.8,
                clack_left: 0.6,
            });
            let ahead = norm_y(v3(1.0, 0.1, 0.4 * side));
            c.eyes.push(Eye {
                side,
                look: ahead,
                want: ahead,
                stalk: Spring::default(),
                hold_left: if side > 0.0 { 1.2 } else { 2.1 },
                tracking: false,
                blink: 0.0,
                tuck: 0.0,
            });
        }
        for i in 0..c.legs.len() {
            c.legs[i].foot = c.home(&c.legs[i], sea);
        }
        c
    }

    /// Set down at one of the places it goes to, facing any way, part way
    /// into its stay there. After upstream 1.3.0's `scatter`.
    pub fn scatter(&mut self, rng: &mut Rng, g: &CrabGround, sea: &Seabed) {
        if g.stage.is_some() {
            return;
        }
        // each errand is picked from where the last one ended: a few of them reach every place
        for k in 0..12 {
            self.pick_errand(rng, g, sea);
            let t = self.target;
            let open = !self.in_anemone && !g.posts.iter().any(|p| length(v3(t.x - p.x, 0.0, t.z - p.z)) < 0.5);
            if open {
                self.pos = v3(t.x, self.pos.y, t.z);
            }
            if open && k >= 2 {
                break;
            }
        }
        self.in_anemone = false;
        self.target = self.pos;
        self.yaw = rng.range(-PI, PI);
        self.pos.y = sea.height(self.pos.x, self.pos.z) + STANCE * self.w;
        self.body_y = self.pos.y;
        for i in 0..self.legs.len() {
            self.legs[i].foot = self.home(&self.legs[i], sea);
            self.legs[i].from = self.legs[i].foot;
        }
        self.arrive(rng, g);
        self.rest_yaw = self.yaw;
        self.busy_left = rng.range(2.0, 30.0);
    }

    /// Shell width in world units.
    pub fn width(&self) -> f32 {
        self.w
    }

    /// Grown or shrunk where it stands: the feet go down on the sand where
    /// the new legs reach, the shell at its height over them.
    pub fn resize(&mut self, w: f32, sea: &Seabed) {
        if w == self.w {
            return;
        }
        self.w = w;
        for i in 0..self.legs.len() {
            self.legs[i].foot = self.home(&self.legs[i], sea);
            self.legs[i].from = self.legs[i].foot;
            self.legs[i].swing = 1.0;
        }
        let mut floor: f32 = 0.0;
        for l in &self.legs {
            floor += sea.height(l.foot.x, l.foot.z);
        }
        self.body_y = floor / self.legs.len() as f32
            + STANCE * self.w * (1.0 + 0.22 * self.rear + self.perk_now) * (1.0 - 0.3 * self.flat);
        self.pos.y = self.body_y;
    }

    /// What it did since the last call that moves the sand or can be heard.
    pub fn take_stirs(&mut self) -> Vec<Stir> {
        std::mem::take(&mut self.stirs)
    }

    #[inline(always)]
    fn world(&self, l: V3) -> V3 {
        self.pos + (self.f * l.x + self.u * l.y + self.s * l.z) * self.w
    }

    fn home(&self, l: &Leg, sea: &Seabed) -> V3 {
        let f = v3(self.yaw.cos(), 0.0, self.yaw.sin());
        let s = v3(-self.yaw.sin(), 0.0, self.yaw.cos());
        // settled down, the feet stand further out from the hips
        let rest = l.hip + (l.rest - l.hip) * (1.0 + 0.3 * self.flat);
        let mut p = self.pos + (f * rest.x + s * rest.z) * self.w + self.vel * (self.swing_time * l.slow) + l.nudge;
        p.y = sea.height(p.x, p.z);
        p
    }

    // what it is up to

    fn pick_errand(&mut self, rng: &mut Rng, g: &CrabGround, sea: &Seabed) {
        self.walking = true;
        self.leg_time = 0.0;
        self.detour = 0.0;
        self.pace = rng.range(0.24, 0.38);
        self.burst_pace = self.pace;
        self.burst_left = rng.range(0.8, 2.4);
        self.perk = 0.0;
        if let Some(stage) = g.stage {
            self.in_anemone = false;
            let dx = rng.range(-0.15, 0.15);
            let dz = rng.range(-0.12, 0.12);
            self.target = stage + v3(dx, 0.0, dz);
            return;
        }
        if !g.haunts.is_empty() {
            self.in_anemone = false;
            // somewhere else than where it is
            let pos = self.pos;
            let far: Vec<&(V3, f32, f32)> =
                g.haunts.iter().filter(|h| length(v3(h.0.x - pos.x, 0.0, h.0.z - pos.z)) > 0.5).collect();
            let mut pick = rng.uni() * far.iter().fold(0.0, |a, h| a + h.2);
            let h = far
                .iter()
                .find(|h| {
                    pick -= h.2;
                    pick <= 0.0
                })
                .copied()
                .unwrap_or(&g.haunts[0]);
            let x = h.0.x + rng.range(-1.0, 1.0) * h.1;
            let z = h.0.z + rng.range(-0.5, 0.5) * h.1;
            self.target = v3(clampf(x, -g.reach(z), g.reach(z)), 0.0, clampf(z, g.z_back, g.z_front));
            return;
        }
        let r = rng.uni();
        self.in_anemone = r < 0.1 && !sea.bare;
        if self.in_anemone {
            // up onto the crown from behind, in among the arms
            let a = rng.range(PI + 0.2, TAU - 0.2);
            let e = rng.range(0.5, 0.9);
            self.target = v3(g.home * e * a.cos(), 0.0, g.home_z * e * a.sin());
            return;
        }
        for _ in 0..8 {
            if r < 0.25 {
                // out in front, right up to the glass if it likes
                let z = rng.range(mn(0.95, g.z_front - 0.1), g.z_front);
                self.target = v3(rng.range(-1.0, 1.0) * g.reach(z), 0.0, z);
            } else if r < 0.47 {
                // beside the anemone, by the sea fans
                let z = rng.range(-0.8, 0.5);
                let side: f32 = if rng.uni() < 0.5 { -1.0 } else { 1.0 };
                self.target = v3(side * rng.range(mn(g.home * 1.4, g.reach(z)), g.reach(z)), 0.0, z);
            } else {
                // behind it: more often out on a flank, where it shows, than straight behind
                let z = rng.range(g.z_back, -g.home_z * 1.4);
                let far = g.reach(z);
                let x = if rng.uni() < 0.8 { rng.range(mn(g.home + 0.25, far), far) } else { rng.range(0.0, g.home) };
                self.target = v3(if rng.uni() < 0.5 { -x } else { x }, 0.0, z);
            }
            let d = self.target - self.pos;
            if d.x * d.x + d.z * d.z > 0.5 {
                break;
            }
        }
    }

    fn arrive(&mut self, rng: &mut Rng, g: &CrabGround) {
        self.walking = false;
        self.perk = 0.0;
        // a foot or two is set down again once it has stopped
        self.taps_owed = 1 + rng.int(3);
        self.tap_left = rng.range(0.2, 0.6);
        if self.shuffling {
            self.shuffling = false;
            return;
        }
        self.foraging = rng.uni() < 0.7;
        self.settled = rng.uni() < 0.3;
        self.busy_left = if self.in_anemone { rng.range(15.0, 30.0) } else { rng.range(40.0, 90.0) };
        if g.stage.is_some() {
            self.busy_left = rng.range(8.0, 14.0);
        }
        if !g.haunts.is_empty() {
            self.busy_left = rng.range(16.0, 38.0);
        }
        self.fidget_left = rng.range(4.0, 10.0);
        self.rest_yaw = rng.range(-PI, PI);
    }

    /// Staying where it is: it feeds, sits a while, turns, takes a few steps
    /// to fresh sand, wipes an eye, tries a claw, stands up tall to look
    /// about, or stretches a leg.
    fn fidget(&mut self, rng: &mut Rng, g: &CrabGround, sea: &Seabed) {
        self.fidget_left = rng.range(4.0, 10.0);
        self.perk = 0.0;
        let mut r = rng.uni();
        // never the same little thing twice running
        let kind = if r < 0.15 {
            0
        } else if r < 0.28 {
            1
        } else if r < 0.36 {
            2
        } else if r < 0.46 {
            3
        } else if r < 0.54 {
            4
        } else {
            5
        };
        if kind < 5 && kind == self.last_fidget {
            r = rng.range(0.54, 1.0);
        }
        self.last_fidget = kind;
        if r < 0.15 && !self.in_anemone {
            let side = v3(-self.yaw.sin(), 0.0, self.yaw.cos()) * if rng.uni() < 0.5 { -1.0 } else { 1.0 };
            let p = self.pos + side * rng.range(0.15, 0.35);
            if !(p.x.abs() < g.reach(p.z) && p.z > g.z_back && p.z < g.z_front && sea.spread(p.x, p.z) > 1.4) {
                return;
            }
            self.target = v3(p.x, 0.0, p.z);
            self.walking = true;
            self.shuffling = true;
            self.leg_time = 0.0;
            self.pace = rng.range(0.15, 0.25);
            self.burst_left = 3.0;
            self.pause_left = 0.0;
        } else if r < 0.28 {
            let k = rng.int(2) as usize;
            let time = rng.range(1.3, 2.3);
            self.give(k, Job::Wipe, time, rng);
        } else if r < 0.36 {
            let k = rng.int(2) as usize;
            let time = rng.range(0.9, 1.6);
            self.give(k, Job::Clack, time, rng);
        } else if r < 0.46 {
            self.perk = rng.range(0.15, 0.28);
            self.settled = false;
        } else if r < 0.54 {
            self.stretch = true;
            self.taps_owed += 1;
        } else {
            self.foraging = r < 0.87;
            // now and then it settles low and wide for a while, then gets up again
            self.settled = rng.uni() < 0.4;
            if rng.uni() < 0.3 {
                self.rest_yaw = wrap_angle(self.yaw + rng.range(-1.2, 1.2));
            }
        }
    }

    fn give(&mut self, k: usize, job: Job, time: f32, rng: &mut Rng) {
        let c = &mut self.claws[k];
        c.job = job;
        c.left = time;
        c.total = time;
        c.strokes = (2 + rng.int(3)) as f32;
    }

    /// No two frights look the same: how far it rears, which claws go up and
    /// how high, whether it bolts.
    fn startle(&mut self, rng: &mut Rng) {
        self.tilt_up = rng.range(0.2, 0.36);
        self.threat_roll = self.dart * rng.range(0.0, 0.12);
        let low = if rng.uni() < 0.25 { rng.int(2) } else { -1 };
        for (i, c) in self.claws.iter_mut().enumerate() {
            c.up = if i as i64 == low { 0.0 } else { rng.range(0.38, 0.62) };
            c.wide = rng.range(0.62, 0.9);
            c.clack_left = rng.range(0.3, 1.2);
        }
        self.dart_left = if rng.uni() < 0.3 { 0.0 } else { rng.range(0.4, 0.9) };
        self.dart_speed = rng.range(0.3, 0.55);
    }

    /// A fish close by: claws up, a dart sideways away from it, then stock still.
    fn watch(&mut self, fish: Option<&Fish>, rng: &mut Rng, dt: f32, staged: bool) {
        self.calm_for -= dt;
        let mut near = false;
        let mut from = V3::ZERO;
        if let Some(f) = fish {
            let half = f.f * (0.45 * f.size);
            for p in [f.pos, f.pos + half, f.pos - half] {
                if length(p - self.pos) < 0.75 * (f.size / 1.2) {
                    near = true;
                    from = p;
                }
            }
        }
        if self.alarm_left > 0.0 {
            self.alarm_left -= dt;
            if !near && !staged {
                self.alarm_left = mn(self.alarm_left, 0.8);
            }
        } else if near && self.calm_for <= 0.0 {
            self.alarm_left = rng.range(2.5, 4.0);
            self.calm_for = self.alarm_left + rng.range(12.0, 20.0);
            self.dart = if dot(self.s, self.pos - from) >= 0.0 { 1.0 } else { -1.0 };
            self.startle(rng);
        }
        let alarmed = if self.alarm_left > 0.0 { 1.0 } else { 0.0 };
        self.rear += (alarmed - self.rear) * mn(1.0, dt * 4.0);
    }

    /// The way to go that keeps clear of the anemone: along its edge until
    /// the way is open.
    fn around(&mut self, dir: V3, g: &CrabGround, sea: &Seabed) -> V3 {
        let ahead = self.pos + dir * 0.4;
        let here = sea.spread(self.pos.x, self.pos.z);
        if !(!self.in_anemone && (here < 1.5 || sea.spread(ahead.x, ahead.z) < 1.5)) {
            self.detour = 0.0;
            return dir;
        }
        let out = norm(v3(self.pos.x / (g.home * g.home), 0.0, self.pos.z / (g.home_z * g.home_z)), v3(0.0, 0.0, -1.0));
        let tangent = v3(-out.z, 0.0, out.x);
        if self.detour == 0.0 {
            self.detour = if dot(tangent, dir) >= 0.0 { 1.0 } else { -1.0 };
        }
        // the way is open again once it no longer leads inwards
        if dot(dir, out) > 0.15 && here > 1.35 {
            return dir;
        }
        norm_y(tangent * self.detour + out * (1.45 - here) * 2.0)
    }

    pub fn update(&mut self, dt: f32, t: f32, rng: &mut Rng, g: &CrabGround, sea: &Seabed, fish: Option<&Fish>) {
        self.clock = t;
        let before = self.vel;
        // alone, with nobody to be startled by, it shows its claws now and then anyway
        let alone = g.stage.is_some() || (!g.haunts.is_empty() && fish.is_none());
        self.watch(fish, rng, dt, alone);
        if alone {
            self.show_left -= dt;
            if self.show_left <= 0.0 && (g.stage.is_some() || !self.walking) {
                self.show_left = if g.stage.is_some() { rng.range(16.0, 24.0) } else { rng.range(35.0, 70.0) };
                self.alarm_left = 3.0;
                self.dart = if rng.uni() < 0.5 { 1.0 } else { -1.0 };
                self.startle(rng);
            }
        }

        // a place another has taken is given up for the nearest free one
        if self.walking {
            for &(bat, br) in &g.blocks {
                let off = v3(self.target.x - bat.x, 0.0, self.target.z - bat.z);
                let gap = length(off);
                if gap < br {
                    let away = if gap > 1e-3 {
                        off / gap
                    } else {
                        norm(v3(self.pos.x - bat.x, 0.0, self.pos.z - bat.z), v3(1.0, 0.0, 0.0))
                    };
                    self.target = v3(bat.x, self.target.y, bat.z) + away * br;
                }
            }
        }
        let mut to = v3(self.target.x - self.pos.x, 0.0, self.target.z - self.pos.z);
        let mut dist = length(to);
        if self.walking {
            self.leg_time += dt;
            if dist < 0.06 || self.leg_time > (if g.haunts.is_empty() { 90.0 } else { 25.0 }) {
                self.arrive(rng, g);
            }
        } else if self.rear < 0.3 {
            self.busy_left -= dt;
            self.fidget_left -= dt;
            if self.busy_left <= 0.0 {
                self.pick_errand(rng, g, sea);
            } else if self.fidget_left <= 0.0 {
                self.fidget(rng, g, sea);
            }
            to = v3(self.target.x - self.pos.x, 0.0, self.target.z - self.pos.z);
            dist = length(to);
        }

        let mut dir = if dist > 1e-4 { to / dist } else { v3(1.0, 0.0, 0.0) };
        let mut want_yaw = self.rest_yaw;
        let mut want_speed: f32 = 0.0;
        if self.walking && self.rear < 0.3 {
            dir = self.around(dir, g, sea);
            for post in &g.posts {
                let off = v3(self.pos.x - post.x, 0.0, self.pos.z - post.z);
                let gap = length(off);
                if gap < 0.5 && gap > 1e-4 {
                    dir = norm(dir + off * ((0.5 - gap) * 6.0 / gap), dir);
                }
            }
            for b in &g.blocks {
                let off = v3(self.pos.x - b.0.x, 0.0, self.pos.z - b.0.z);
                let gap = length(off);
                if gap < b.1 && gap > 1e-4 {
                    dir = norm(dir + off * ((b.1 - gap) * 6.0 / gap), dir);
                }
            }
            // side on to the way it is going, whichever way round is the smaller turn
            let a = dir.z.atan2(dir.x);
            let yaw = self.yaw;
            let turn = |y: f32| wrap_angle(y - yaw).abs();
            want_yaw = if turn(a + PI / 2.0) < turn(a - PI / 2.0) { a + PI / 2.0 } else { a - PI / 2.0 };
            // a run, then stock still for a moment, then another run: a hop or a long one, slow or fast
            if self.pause_left > 0.0 {
                self.pause_left -= dt;
                if self.pause_left <= 0.0 {
                    self.perk = 0.0;
                }
            } else {
                self.burst_left -= dt;
                if self.burst_left <= 0.0 {
                    self.pause_left = if rng.uni() < 0.25 { rng.range(0.15, 0.4) } else { rng.range(0.5, 2.6) };
                    self.burst_left = if rng.uni() < 0.3 { rng.range(0.25, 0.6) } else { rng.range(0.8, 2.4) };
                    self.burst_pace = self.pace * rng.range(0.55, 1.2);
                    // it may stop up on its toes to look about, or ducked
                    let r = rng.uni();
                    self.perk = if self.pause_left < 0.5 {
                        0.0
                    } else if r < 0.3 {
                        rng.range(0.1, 0.25)
                    } else if r < 0.45 {
                        -0.15
                    } else {
                        0.0
                    };
                }
                want_speed = clampf(dist * 1.5, 0.05, self.burst_pace);
                if want_speed > 0.2 {
                    // at a run under water it punts: a shove off the sand, then a glide
                    self.punt += dt * self.punt_rate;
                    if self.punt >= 1.0 {
                        self.punt -= 1.0;
                        self.punt_rate = 1.0 / rng.range(0.4, 0.8);
                        self.tilt.v.y += 0.3;
                    }
                    want_speed *= 1.0 + 0.4 * (self.punt * TAU).cos();
                }
            }
        }
        let turning: f32 = if self.walking { 1.5 } else { 0.7 };
        let want_rate = clampf(wrap_angle(want_yaw - self.yaw) * 2.5, -turning, turning);
        self.yaw_rate += (want_rate - self.yaw_rate) * mn(1.0, dt * 5.0);
        self.yaw = wrap_angle(self.yaw + self.yaw_rate * dt);

        let flat_s = v3(-self.yaw.sin(), 0.0, self.yaw.cos());
        // it only runs sideways: until it has turned, it stays put
        want_speed *= smooth(0.75, 0.97, dot(flat_s, dir).abs());
        self.speed += (want_speed - self.speed) * mn(1.0, dt * 6.0);
        self.vel = dir * self.speed;
        if self.dart_left > 0.0 {
            self.dart_left -= dt;
            let p = self.pos + flat_s * (self.dart * 0.1);
            if p.x.abs() < g.reach(p.z) + 0.2 && p.z < g.z_front && p.z > g.z_back {
                self.vel = flat_s * (self.dart * self.dart_speed * smooth(0.0, 0.15, self.dart_left));
            }
        }
        self.pos += self.vel * dt;
        if !g.haunts.is_empty() {
            // it stays where the glass shows it
            self.pos.x = clampf(self.pos.x, -g.reach(self.pos.z), g.reach(self.pos.z));
            self.pos.z = clampf(self.pos.z, g.z_back, g.z_front);
        }

        self.fit_left -= dt;
        if self.fit_left <= 0.0 {
            self.in_fit = !self.in_fit;
            self.fit_left = if self.in_fit { rng.range(3.0, 8.0) } else { rng.range(9.0, 28.0) };
        }
        let fitful = if self.lively && self.in_fit { 1.0 } else { 0.0 };
        self.fit += (fitful - self.fit) * mn(1.0, dt * 1.5);
        if self.fit > 0.01 && self.speed < 0.02 && self.rear < 0.3 {
            self.pos += flat_s * (0.04 * self.fit * (vnoise(t * 0.6, 1.3) - 0.5) * dt);
            self.yaw += 0.1 * self.fit * (vnoise(t * 0.45, 7.9) - 0.5) * dt;
        }
        self.step_legs(dt, rng, sea);

        // it sinks down slowly and is up at once
        let low = !self.walking && self.rear < 0.3 && self.perk <= 0.0 && (self.settled || !self.foraging);
        let (down, rate) = if low { (1.0, 1.2) } else { (0.0, 4.0) };
        self.flat += (down - self.flat) * mn(1.0, dt * rate);
        self.perk_now += (self.perk - self.perk_now) * mn(1.0, dt * 3.0);
        let mut floor: f32 = 0.0;
        for l in &self.legs {
            floor += sea.height(l.foot.x, l.foot.z);
        }
        let want_y = floor / self.legs.len() as f32
            + STANCE * self.w * (1.0 + 0.22 * self.rear + self.perk_now) * (1.0 - 0.3 * self.flat);
        self.body_y += (want_y - self.body_y) * mn(1.0, dt * 6.0);

        // the shell goes with what the claws are doing, and is thrown back when the legs start or stop
        let mut lean = v3(0.0, 0.0, self.threat_roll * self.rear);
        for c in &self.claws {
            if c.job == Job::Reach || c.job == Job::Grip {
                lean += v3(0.11, -0.05, 0.12 * c.side);
            }
            if c.job == Job::Wipe {
                lean += v3(-0.04, 0.0, -0.06 * c.side);
            }
        }
        if self.fit > 0.01 {
            lean += v3(
                0.13 * (vnoise(t * 0.5, 2.7) - 0.5),
                0.04 * (vnoise(t * 0.7, 4.4) - 0.5),
                0.13 * (vnoise(t * 0.45, 6.1) - 0.5),
            ) * self.fit;
        }
        let push = (self.vel - before) / self.w;
        self.tilt.v += v3(dot(push, self.f), 0.0, -dot(push, self.s)) * 0.5;
        self.tilt.pull(lean, 40.0, 0.45, dt);
        self.tilt.x = clamp3(self.tilt.x, -0.3, 0.3);
        self.pos.y = self.body_y + self.tilt.x.y * self.w;

        let e: f32 = 0.12;
        let (px, pz) = (self.pos.x, self.pos.z);
        let n = norm_y(v3(
            sea.height(px - e, pz) - sea.height(px + e, pz),
            2.0 * e,
            sea.height(px, pz - e) - sea.height(px, pz + e),
        ));
        self.slope += (n - self.slope) * mn(1.0, dt * 3.0);
        let up = norm_y(self.slope);
        let ahead = v3(self.yaw.cos(), 0.0, self.yaw.sin());
        let fwd = norm(ahead - up * dot(ahead, up), v3(0.0, 0.0, 1.0));
        // rearing up lifts the front
        let tip = self.tilt_up * self.rear - self.tilt.x.x;
        self.f = fwd * tip.cos() + up * tip.sin();
        let level = up * tip.cos() - fwd * tip.sin();
        self.u = level * self.tilt.x.z.cos() + cross(self.f, level) * self.tilt.x.z.sin();
        self.s = cross(self.f, self.u);

        self.move_claws(dt, rng, sea);
        self.move_eyes(dt, rng, fish, v3(dot(push, self.f), 0.0, dot(push, self.s)));
        self.lay_bones();

        // the plates over its mouth work while it eats and for a moment after, and now and then for nothing
        self.mouth_left -= dt;
        if self.mouth_left <= 0.0 {
            self.mouth_left = rng.range(4.0, 14.0);
            self.munch_left = mx(self.munch_left, rng.range(0.3, 0.9));
        }
        self.munch_left -= dt;
        let mut agape: f32 = 0.0;
        if self.chewing || self.munch_left > 0.0 {
            self.chew_phase += dt * (8.0 + 7.0 * vnoise(t * 0.8, 9.1));
            agape = (if self.chewing { 1.0 } else { 0.55 }) * (0.5 + 0.5 * self.chew_phase.sin());
        }
        self.gape += (agape - self.gape) * mn(1.0, dt * 20.0);
    }

    /// Each eye looks about on its own; its stalk leans the way it looks and
    /// whips when the crab starts or stops.
    fn move_eyes(&mut self, dt: f32, rng: &mut Rng, fish: Option<&Fish>, push: V3) {
        let mut prey: Option<V3> = None;
        if let Some(f) = fish {
            if length(f.pos - self.pos) < 1.5 {
                let d = f.pos - self.pos;
                prey = Some(norm_y(v3(dot(d, self.f), dot(d, self.u), dot(d, self.s))));
            }
        }
        self.next_blink -= dt;
        if self.next_blink <= 0.0 {
            self.next_blink = rng.range(4.0, 11.0);
            let k = rng.int(2) as usize;
            self.eyes[k].blink = 1.0;
        }
        let going = dot(self.vel, self.s);
        for i in 0..self.eyes.len() {
            let mut e = self.eyes[i];
            let job = self.claws[i].job;
            e.blink = mx(0.0, e.blink - dt * 1.6);
            let tuck = if job == Job::Wipe { 0.45 } else { 0.0 };
            e.tuck += (tuck - e.tuck) * mn(1.0, dt * 6.0);
            e.hold_left -= dt;
            if self.alarm_left > 0.0 && prey.is_some() {
                e.tracking = true;
            }
            if e.hold_left <= 0.0 {
                e.hold_left = if rng.uni() < 0.3 { rng.range(0.25, 0.7) } else { rng.range(0.8, 3.5) };
                e.tracking = prey.is_some() && rng.uni() < 0.65;
                if going.abs() > 0.05 && rng.uni() < 0.7 {
                    let x = rng.range(0.0, 0.6);
                    let y = rng.range(-0.1, 0.3);
                    e.want = norm_y(v3(x, y, if going > 0.0 { 1.0 } else { -1.0 }));
                } else if (job == Job::Reach || job == Job::Grip) && rng.uni() < 0.6 {
                    e.want = norm_y(v3(0.7, -0.6, 0.35 * e.side));
                } else {
                    // mostly out to its own side, sometimes across
                    let a = rng.range(-0.5, 2.0) * e.side;
                    let y = rng.range(-0.25, 0.7);
                    e.want = norm_y(v3(a.cos(), y, a.sin()));
                }
            }
            if e.tracking {
                if let Some(p) = prey {
                    e.want = p;
                }
            }
            e.look = norm(e.look + (e.want - e.look) * mn(1.0, dt * 10.0), e.want);
            let mut lean = v3(0.07 * e.look.x, 0.0, 0.11 * e.look.z);
            if job == Job::Wipe {
                lean += v3(-0.05, 0.0, -0.05 * e.side);
            }
            e.stalk.v -= push * 0.5;
            e.stalk.pull(lean, 70.0, 0.3, dt);
            e.stalk.x = clamp3(e.stalk.x, -0.17, 0.17);
            self.eyes[i] = e;
        }
    }

    /// Two sets of four take turns: a foot stays where it was put until the
    /// body has left it behind.
    fn step_legs(&mut self, dt: f32, rng: &mut Rng, sea: &Seabed) {
        let pace = length(self.vel);
        self.tap_left -= dt;
        if (self.fit > 0.5 || self.taps_owed > 0)
            && pace < 0.02
            && self.tap_left <= 0.0
            && !self.legs.iter().any(|l| l.swing < 1.0)
        {
            self.tap_left = if self.taps_owed > 0 { rng.range(0.2, 0.7) } else { rng.range(0.3, 1.2) };
            self.taps_owed = (self.taps_owed - 1).max(0);
            let k = rng.int(self.legs.len() as i64) as usize;
            let mut l = self.legs[k];
            if self.stretch {
                // one leg out to the side, held up, and slowly down again
                self.stretch = false;
                l.nudge = norm_y(v3(l.foot.x - self.pos.x, 0.0, l.foot.z - self.pos.z)) * 0.04;
                l.lift = 0.11;
                l.slow = 2.4;
            } else {
                let x = rng.range(-0.035, 0.035);
                let z = rng.range(-0.035, 0.035);
                l.nudge = v3(x, 0.0, z);
                l.lift = rng.range(0.04, 0.08);
                l.slow = rng.range(1.0, 1.5);
            }
            l.from = l.foot;
            l.swing = 0.0;
            self.legs[k] = l;
        }
        let longer = 1.0 + 1.2 * mn(pace / 0.4, 1.0);
        self.swing_time = clampf(0.07 * longer / mx(pace, 0.02), 0.12, 0.4);
        // the legs on the side it is going to reach out and pull, those behind push it along
        let going = clampf(dot(self.vel, self.s) / 0.1, -1.0, 1.0);
        let mut down = self.legs.iter().filter(|l| l.swing >= 1.0).count() as i64;
        let mut standing = [
            self.legs[..4].iter().filter(|l| l.swing >= 1.0).count() as i64,
            self.legs[4..].iter().filter(|l| l.swing >= 1.0).count() as i64,
        ];
        let fewest = if pace > 0.2 {
            3
        } else if pace > 0.08 {
            4
        } else {
            5
        };
        for i in 0..self.legs.len() {
            let mut l = self.legs[i];
            let lead = going * l.side;
            // a foot goes no further from its hip than the leg is long
            let hip = self.world(l.hip);
            let most = (UPPER_LEG + LOWER_LEG) * l.length * self.w;
            let mut h = self.home(&l, sea);
            let out = v3(h.x - hip.x, 0.0, h.z - hip.z);
            let far = length(out);
            let room = mx(0.81 * most * most - (hip.y - h.y) * (hip.y - h.y), 0.0004).sqrt();
            if far > room {
                h = v3(hip.x + out.x * room / far, 0.0, hip.z + out.z * room / far);
                h.y = sea.height(h.x, h.z);
            }
            if l.swing >= 1.0 {
                let (dx, dz) = (h.x - l.foot.x, h.z - l.foot.z);
                let off = (dx * dx + dz * dz).sqrt();
                let stride = l.stride * longer * l.patience * (1.0 - 0.15 * lead);
                // not while the leg next to it or its opposite number is in the air, or too few would be left standing
                let block = if i < 4 { 0 } else { 4 };
                let mut free = down > fewest
                    && standing[i / 4] > (if pace > 0.2 { 1 } else { 2 })
                    && self.legs[(i + 4) % 8].swing >= 0.7;
                if l.rank > 0 && self.legs[block + l.rank - 1].swing < 0.7 {
                    free = false;
                }
                if l.rank < 3 && self.legs[block + l.rank + 1].swing < 0.7 {
                    free = false;
                }
                // a leg at full stretch has to step whatever the others are doing, as long as something holds that side up
                let taut = length(l.foot - hip) > 0.94 * most && off > 0.02;
                let must = (taut || off > 2.2 * l.stride * longer) && down > 3 && standing[i / 4] > 1;
                if (off > stride && free) || must {
                    l.from = l.foot;
                    l.swing = 0.0;
                    down -= 1;
                    standing[i / 4] -= 1;
                    // no two steps alike: a leading leg is lifted high and reaches, a trailing one barely clears the sand
                    l.lift = rng.range(0.03, 0.062) * (1.0 + 0.45 * lead);
                    l.slow = rng.range(0.85, 1.2) * (1.0 + 0.25 * lead) * l.temper;
                    if l.rank == 3 && lead < 0.0 {
                        l.lift *= 0.6;
                    }
                    if pace > 0.2 && rng.uni() < 0.22 {
                        // carried through the water for a beat while the others do the work
                        l.slow *= 1.6;
                        l.lift *= 1.5;
                    }
                    let loose: f32 = if pace < 0.08 { 0.03 } else { 0.012 };
                    let x = rng.range(-loose, loose);
                    let z = rng.range(-loose, loose);
                    l.nudge = v3(x, 0.0, z) + self.s * (l.side * 0.02 * mx(lead, 0.0));
                    l.nudge.y = 0.0;
                }
            }
            if l.swing < 1.0 {
                l.swing = mn(1.0, l.swing + dt / (self.swing_time * l.slow));
                l.foot = lerp3(l.from, h, smooth(0.0, 1.0, l.swing)) + v3(0.0, l.lift * (PI * l.swing).sin(), 0.0);
                if l.swing >= 1.0 {
                    down += 1;
                    standing[i / 4] += 1;
                    // now and then a foot is not happy where it landed and is put down again at once
                    l.patience = if pace > 0.05 && rng.uni() < 0.1 { 0.3 } else { rng.range(0.8, 1.3) };
                    // each foot that lands jolts the shell a little
                    let hard = mn(1.0, 0.3 + pace / 0.15);
                    let x = rng.range(-0.3, 0.3);
                    let z = rng.range(-0.3, 0.3);
                    self.tilt.v += v3(x, -0.08, z) * hard;
                    self.stirs.push(Stir { kind: StirKind::Step, at: l.foot, force: mn(pace / 0.45, 1.0) });
                }
            }
            self.legs[i] = l;
        }
    }

    /// The tip of a claw on the sand, for where it digs in.
    fn claw_tip(&self, c: &Claw, sea: &Seabed) -> V3 {
        let dir = norm(self.f * c.aim.x + self.u * c.aim.y + self.s * c.aim.z, self.f);
        let mut p = self.world(c.hand.x) + dir * (0.36 * self.w);
        p.y = sea.height(p.x, p.z);
        p
    }

    fn move_claws(&mut self, dt: f32, rng: &mut Rng, sea: &Seabed) {
        // it picks at the sand whenever it stands still for long enough
        let feeding =
            self.rear < 0.3 && self.perk <= 0.05 && (if self.walking { self.pause_left > 0.9 } else { self.foraging });
        self.chewing = false;
        for i in 0..self.claws.len() {
            let mut c = self.claws[i];
            let other = self.claws[1 - i].job;
            let mut hand = CARRY + c.rest;
            let mut aim = CARRY_AIM;
            let mut open = c.slack;
            let mut stiff: f32 = 35.0;
            c.left -= dt;

            let sand = |me: &Crab, c: &Claw| {
                let at = me.world(v3(c.spot.x, 0.0, c.spot.z * c.side));
                mx((sea.height(at.x, at.z) - me.pos.y) / me.w + 0.27, -0.2)
            };
            if c.job != Job::Carry && (self.rear > 0.3 || (self.walking && !feeding)) {
                drop_claw(&mut c, rng);
            }
            if !feeding && matches!(c.job, Job::Reach | Job::Grip | Job::Lift | Job::Eat) {
                drop_claw(&mut c, rng);
            }

            if self.rear > 0.3 {
                // claws up and snapping, each in its own time
                c.clack_left -= dt;
                if c.clack_left <= -0.11 && c.clack_left + dt > -0.11 {
                    self.stirs.push(Stir { kind: StirKind::Snap, at: self.world(c.hand.x), force: 1.0 });
                }
                if c.clack_left <= -0.22 {
                    c.clack_left = rng.range(0.3, 1.4);
                }
                let shut = if c.clack_left < 0.0 { (PI * -c.clack_left / 0.22).sin() } else { 0.0 };
                if c.up > 0.0 {
                    let wave = vnoise(self.clock * 1.6, 3.0 + c.side) - 0.5;
                    hand = v3(0.30 + 0.1 * wave, c.up + 0.08 * wave, c.wide);
                    aim = v3(0.15, 1.0, 0.25);
                    open = 1.0 - 0.8 * shut;
                } else {
                    hand = v3(0.68, 0.0, 0.34);
                    aim = v3(1.0, 0.25, -0.25);
                    open = 0.85 - 0.6 * shut;
                }
                stiff = 90.0;
            } else {
                match c.job {
                    Job::Carry => {
                        if feeding && c.left <= 0.0 && other != Job::Lift && other != Job::Eat {
                            c.job = Job::Reach;
                            c.left = rng.range(0.3, 0.6);
                            c.total = c.left;
                            let x = rng.range(0.66, 0.95);
                            let z = rng.range(0.3, 0.68);
                            c.spot = v3(x, 0.0, z);
                            c.snap = rng.range(45.0, 110.0);
                            let r = rng.uni();
                            c.dabs = if r < 0.6 {
                                0
                            } else if r < 0.9 {
                                1
                            } else {
                                2
                            };
                        }
                    }
                    Job::Reach => {
                        // down onto the sand from above
                        hand = v3(c.spot.x, sand(self, &c) + 0.12 * smooth(0.3, 1.0, c.left / c.total), c.spot.z);
                        aim = v3(0.45, -0.8, -0.35);
                        open = 0.9;
                        stiff = c.snap;
                        if c.left <= 0.0 {
                            c.job = Job::Grip;
                            c.left = rng.range(0.12, 0.4);
                            let at = self.claw_tip(&c, sea);
                            self.stirs.push(Stir { kind: StirKind::Dig, at, force: 1.0 });
                        }
                    }
                    Job::Grip => {
                        hand = v3(c.spot.x - 0.04, sand(self, &c), c.spot.z);
                        aim = v3(0.45, -0.8, -0.35);
                        open = 0.1;
                        stiff = c.snap;
                        if c.left <= 0.0 {
                            if c.dabs > 0 {
                                // not that: another go next to it
                                c.dabs -= 1;
                                let x = rng.range(-0.08, 0.08);
                                let z = rng.range(-0.08, 0.08);
                                c.spot += v3(x, 0.0, z);
                                c.job = Job::Reach;
                                c.left = rng.range(0.18, 0.35);
                                c.total = c.left;
                            } else if rng.uni() < 0.2 {
                                drop_claw(&mut c, rng);
                            } else {
                                let at = self.claw_tip(&c, sea);
                                self.stirs.push(Stir { kind: StirKind::Pull, at, force: 0.6 });
                                c.job = Job::Lift;
                                c.left = rng.range(0.22, 0.42);
                                let x = rng.range(-0.03, 0.03);
                                let y = rng.range(-0.03, 0.02);
                                let z = rng.range(-0.03, 0.03);
                                c.nook = v3(x, y, z);
                            }
                        }
                    }
                    Job::Lift | Job::Eat => {
                        hand = v3(0.62, -0.10, 0.42) + c.nook;
                        aim = v3(0.1, 0.05, -1.0);
                        open = 0.12;
                        stiff = 60.0;
                        if c.job == Job::Eat {
                            self.chewing = true;
                        }
                        if c.left <= 0.0 {
                            if c.job == Job::Lift {
                                c.job = Job::Eat;
                                c.left = rng.range(0.35, 1.1);
                            } else {
                                self.munch_left = rng.range(0.4, 1.6);
                                drop_claw(&mut c, rng);
                            }
                        }
                    }
                    Job::Wipe => {
                        // up to the eye on its side and over it a few times
                        let phase = 1.0 - c.left / c.total;
                        let rub = (phase * TAU * c.strokes).sin() * smooth(0.0, 0.2, phase) * smooth(1.0, 0.8, phase);
                        hand = v3(0.57, 0.30 + 0.06 * rub, 0.56);
                        aim = v3(-0.35, 0.5, -0.75);
                        open = 0.25;
                        stiff = 55.0;
                        if c.left <= 0.0 {
                            drop_claw(&mut c, rng);
                        }
                    }
                    Job::Clack => {
                        // held out in front and tried a few times
                        let phase = 1.0 - c.left / c.total;
                        let shuts = (phase * c.strokes).floor();
                        if shuts > 0.0 && shuts > ((phase - dt / c.total) * c.strokes).floor() {
                            self.stirs.push(Stir { kind: StirKind::Snap, at: self.world(c.hand.x), force: 0.7 });
                        }
                        hand = v3(0.74, 0.04, 0.5);
                        aim = v3(1.0, 0.2, -0.2);
                        open = 0.15 + 0.85 * (phase * PI * c.strokes).sin().abs();
                        stiff = 55.0;
                        if c.left <= 0.0 {
                            drop_claw(&mut c, rng);
                        }
                    }
                }
            }
            hand.z *= c.side;
            aim.z *= c.side;
            c.hand.pull(hand, stiff, 0.55, dt);
            c.aim += (aim - c.aim) * mn(1.0, dt * 7.0);
            c.open += (open - c.open) * mn(1.0, dt * 12.0);
            self.claws[i] = c;
        }
    }

    fn leg_joints(&self, l: &Leg) -> (V3, V3, V3, V3) {
        let hip = self.world(l.hip);
        let upper = UPPER_LEG * l.length * self.w;
        let lower = LOWER_LEG * l.length * self.w;
        // over an edge the foot hangs where the leg ends
        let span = l.foot - hip;
        let foot = hip + span * mn(1.0, (upper + lower) * 0.98 / mx(length(span), 1e-4));
        let knee = joint(hip, foot, upper, lower, self.u + self.s * (0.25 * l.side) + self.f * l.lean);
        (hip, knee, lerp3(knee, foot, 0.55) + self.s * (0.03 * self.w * l.side), foot)
    }

    /// shoulder, elbow, wrist, hand and the way the claw points
    fn claw_joints(&self, c: &Claw) -> (V3, V3, V3, V3, V3) {
        let sh = self.world(SHOULDER * v3(1.0, 1.0, c.side));
        let hand = self.world(c.hand.x);
        let dir = norm(self.f * c.aim.x + self.u * c.aim.y + self.s * c.aim.z, self.f);
        let wrist = hand - dir * (0.17 * self.w);
        let elbow =
            joint(sh, wrist, UPPER_ARM * self.w, FOREARM * self.w, self.s * c.side - self.f * 0.3 + self.u * 0.2);
        (sh, elbow, wrist, hand, dir)
    }

    /// The legs and claws as rods, for whatever has to make room for them.
    fn lay_bones(&mut self) {
        let mut bones = std::mem::take(&mut self.bones);
        bones.clear();
        for l in &self.legs {
            let (hip, knee, _, foot) = self.leg_joints(l);
            bones.push(Bone { a: hip, b: knee, r: 0.1 * self.w });
            bones.push(Bone { a: knee, b: foot, r: 0.07 * self.w });
        }
        for c in &self.claws {
            let (sh, elbow, wrist, hand, dir) = self.claw_joints(c);
            bones.push(Bone { a: sh, b: elbow, r: 0.07 * self.w });
            bones.push(Bone { a: elbow, b: wrist, r: 0.07 * self.w });
            bones.push(Bone { a: wrist, b: hand + dir * (0.4 * self.w), r: 0.13 * self.w });
        }
        self.bones = bones;
    }

    pub fn owns(&self, id: u16) -> bool {
        id == self.shell_oid
            || (id >= self.eye_oid && id < self.eye_oid + 2)
            || (id >= self.limb_oid && id < self.limb_oid + 50)
    }

    /// Moved bodily by another crab that is where it is: its feet catch up.
    pub fn shove(&mut self, by: V3) {
        self.pos += v3(by.x, 0.0, by.z);
    }

    pub fn push_out(&self, p: V3, margin: f32) -> Option<V3> {
        let d = p - self.pos;
        let far = 1.7 * self.w + margin;
        if length_squared(d) > far * far {
            return None;
        }
        let (lx, ly, lz) = (dot(d, self.f), dot(d, self.u), dot(d, self.s));
        let (a, b, c) = (0.45 * self.w + margin, 0.32 * self.w + margin, 0.52 * self.w + margin);
        let q = (lx * lx) / (a * a) + (ly * ly) / (b * b) + (lz * lz) / (c * c);
        if q < 1.0 && q > 1e-6 {
            let k = 1.0 / q.sqrt();
            return Some(self.pos + self.f * (lx * k) + self.u * (ly * k) + self.s * (lz * k));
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

    /// Colour of the shell at a local point, or of an eye. The mark is 2 on a pupil.
    pub fn skin(&self, p: V3, eye: bool) -> (V3, i32) {
        if eye {
            return if p.x > 0.82 { (PUPIL, 2) } else { (EYE_TINT, 0) };
        }
        if p.x > 0.12 && p.y < 0.09 {
            return (FACE, 0);
        }
        if p.y < -0.02 {
            return (lerp3(DEEP, ORANGE, 0.45), 0);
        }
        let mottle = vnoise(p.x * 9.0 + 3.0, p.z * 9.0);
        (lerp3(lerp3(DEEP, RED, smooth(-0.05, 0.16, p.y)), ORANGE, 0.5 * smooth(0.55, 0.8, mottle)), 0)
    }

    fn shade(&self, p: V3, n: V3, cam: &Camera, time: f32) -> f32 {
        let head = mx(0.0, dot(n, norm_y(cam.pos - p)));
        let mut l = 0.32 + 0.5 * mx(0.0, dot(n, light_dir())) + 0.3 * head * head;
        l *= 0.84 + 0.32 * vnoise(p.x * 3.1 + time * 0.9, p.y * 2.2 + p.z * 3.1 - time * 0.6);
        mn(l, 1.0)
    }

    /// A closed surface from rings of points, the first and the last ring being its two ends.
    #[allow(clippy::too_many_arguments)]
    fn surface(
        &self,
        buf: &mut CellBuffer,
        cam: &Camera,
        pts: &[V3],
        lps: &[V3],
        rings: usize,
        around: usize,
        centre: V3,
        oid: u16,
        time: f32,
    ) {
        let mut vs = vec![Vtx::default(); rings * around];
        for i in 0..rings {
            let (ia, ib) = (i.saturating_sub(1), (i + 1).min(rings - 1));
            for j in 0..around {
                let k = i * around + j;
                let (ja, jb) = ((j + around - 1) % around, (j + 1) % around);
                let out = norm_y(pts[k] - centre);
                let mut n = norm(
                    cross(pts[i * around + jb] - pts[i * around + ja], pts[ib * around + j] - pts[ia * around + j]),
                    out,
                );
                if dot(n, out) < 0.0 {
                    n = -n;
                }
                if i == 0 || i == rings - 1 {
                    n = out;
                }
                let sp = cam.project(pts[k]);
                vs[k] = Vtx { s: sp, lum: self.shade(pts[k], n, cam, time) * (0.5 + 0.5 * fog(sp.z)), p: lps[k] };
            }
        }
        for i in 0..rings - 1 {
            for j in 0..around {
                let jb = (j + 1) % around;
                let a = vs[i * around + j];
                let b = vs[(i + 1) * around + j];
                let c = vs[i * around + jb];
                let d = vs[(i + 1) * around + jb];
                buf.tri(&a, &b, &c, mat::SHELL, oid);
                buf.tri(&c, &b, &d, mat::SHELL, oid);
            }
        }
    }

    pub fn draw(&self, buf: &mut CellBuffer, cam: &Camera, time: f32) {
        // the shell: flat, squarish, higher above than below
        const NA: usize = 10;
        const NT: usize = 20;
        let mut pts = [V3::ZERO; NA * NT];
        let mut lps = pts;
        for i in 0..NA {
            let a = i as f32 / (NA - 1) as f32 * PI;
            let r = a.sin().powf(0.55);
            let ca = a.cos();
            let u = if ca >= 0.0 { 0.30 * ca.powf(0.8) } else { 0.22 * ca };
            for j in 0..NT {
                let phi = j as f32 / NT as f32 * TAU;
                let lp = v3(0.43 * r * sgnpow(phi.sin(), 0.7), u, 0.5 * r * sgnpow(phi.cos(), 0.7));
                lps[i * NT + j] = lp;
                pts[i * NT + j] = self.world(lp);
            }
        }
        self.surface(buf, cam, &pts, &lps, NA, NT, self.pos, self.shell_oid, time);

        // two plates hang over its mouth, hinged at the top; they part when it chews
        for (i, side) in [-1.0f32, 1.0].into_iter().enumerate() {
            let g = self.gape * if i == 0 { 1.0 } else { 0.6 + 0.4 * (self.chew_phase * 0.37).sin() };
            self.tube(
                buf,
                cam,
                &[
                    self.world(v3(0.42, 0.0, side * 0.045)),
                    self.world(v3(0.455, -0.06, side * (0.05 + 0.03 * g))),
                    self.world(v3(0.43 + 0.03 * g, -0.125, side * (0.04 + 0.07 * g))),
                ],
                &[0.04 * self.w, 0.05 * self.w, 0.035 * self.w],
                &[4.0, 4.3, 4.8],
                self.limb_oid + 40 + i as u16,
                1.0,
                time,
            );
        }

        // eyes on stalks at the front corners: the stalks bend the way the eyes look, and now and then one folds down
        for (i, e) in self.eyes.iter().enumerate() {
            let side = e.side;
            let fold = mx(smooth(0.0, 0.5, e.blink) * smooth(1.0, 0.5, e.blink), e.tuck);
            let off = e.stalk.x;
            let foot = v3(0.38, 0.2, side * 0.27);
            let top = v3(
                0.44 + off.x,
                0.3 + 0.25 * (1.0 - 0.8 * fold) - 1.3 * (off.x * off.x + off.z * off.z),
                side * (0.29 - 0.16 * fold) + off.z,
            );
            let mut stalk = [V3::ZERO; 4];
            for (k, s) in [0.0f32, 0.35, 0.7, 1.0].into_iter().enumerate() {
                let bend = s.powf(1.7);
                stalk[k] = self.world(v3(lerp(foot.x, top.x, bend), lerp(foot.y, top.y, s), lerp(foot.z, top.z, bend)));
            }
            let eye = stalk[3];
            self.tube(
                buf,
                cam,
                &stalk,
                &[0.05 * self.w, 0.045 * self.w, 0.042 * self.w, 0.04 * self.w],
                &[0.5, 0.5, 0.5, 0.5],
                self.limb_oid + 30 + i as u16,
                1.0,
                time,
            );
            let gaze = norm(self.f * e.look.x + self.u * e.look.y + self.s * e.look.z, self.f);
            let over = norm(self.u - gaze * dot(self.u, gaze), self.f);
            let across = cross(gaze, over);
            const R: usize = 6;
            const K: usize = 8;
            let mut q = [V3::ZERO; R * K];
            let mut lq = q;
            for r in 0..R {
                let a = r as f32 / (R - 1) as f32 * PI;
                for k in 0..K {
                    let ang = k as f32 / K as f32 * TAU;
                    let lp = v3(a.sin() * ang.cos(), a.cos(), a.sin() * ang.sin());
                    lq[r * K + k] = lp;
                    q[r * K + k] = eye + (gaze * lp.x + over * lp.y + across * lp.z) * (0.095 * self.w);
                }
            }
            self.surface(buf, cam, &q, &lq, R, K, eye, self.eye_oid + i as u16, time);
        }

        for (i, l) in self.legs.iter().enumerate() {
            let (hip, knee, _, foot) = self.leg_joints(l);
            // legs on the far side stand in the shade of the shell
            // and each leg is lit a little differently from the next, so they do not merge
            let lit: f32 = (if dot(foot - self.pos, cam.pos - self.pos) > 0.0 { 1.0 } else { 0.7 })
                * if i % 2 == 0 { 1.0 } else { 0.8 };
            let (pts, rad, tone) = self.leg_curve(hip, knee, foot, l);
            self.tube(buf, cam, &pts, &rad, &tone, self.limb_oid + i as u16, lit, time);
        }

        for (i, c) in self.claws.iter().enumerate() {
            let n = i as u16;
            let (sh, elbow, wrist, hand, dir) = self.claw_joints(c);
            self.tube(
                buf,
                cam,
                &[sh, elbow, wrist],
                &[0.07 * self.w, 0.065 * self.w, 0.06 * self.w],
                &[0.05, 0.15, 0.25],
                self.limb_oid + 10 + n,
                1.0,
                time,
            );

            // raised claws open towards each other, lowered ones upwards
            let wide = lerp3(self.u, self.s * -c.side, self.rear);
            let across = norm(wide - dir * dot(wide, dir), self.u);
            let at = |along: f32, off: f32| hand + (dir * along + across * off) * self.w;

            // the palm runs into the finger that does not move
            self.tube(
                buf,
                cam,
                &[at(-0.17, 0.0), at(-0.05, 0.01), at(0.09, -0.02), at(0.23, -0.1), at(0.4, -0.09)],
                &[0.07 * self.w, 0.13 * self.w, 0.115 * self.w, 0.06 * self.w, 0.018 * self.w],
                &[2.0, 2.1, 2.3, 2.7, 3.0],
                self.limb_oid + 12 + n,
                1.0,
                time,
            );

            let hinge = at(0.09, 0.07);
            let along = dir * c.open.cos() + across * c.open.sin();
            let out = across * c.open.cos() - dir * c.open.sin();
            self.tube(
                buf,
                cam,
                &[hinge, hinge + (along * 0.15 + out * 0.035) * self.w, hinge + along * (0.32 * self.w)],
                &[0.065 * self.w, 0.05 * self.w, 0.014 * self.w],
                &[2.4, 2.7, 3.0],
                self.limb_oid + 14 + n,
                1.0,
                time,
            );
        }
    }

    /// A leg as it is drawn: the thigh arched, the knee rounded, the shin
    /// bowed outwards and the last joint hooked down, each part thicker in
    /// its middle than at its joints.
    fn leg_curve(&self, hip: V3, knee: V3, foot: V3, l: &Leg) -> ([V3; 11], [f32; 11], [f32; 11]) {
        let out = norm(v3(foot.x - hip.x, 0.0, foot.z - hip.z), self.s * l.side);
        let ctl = [
            hip,
            lerp3(hip, knee, 0.5) + self.u * (0.04 * l.bow * self.w),
            knee - self.u * (0.02 * self.w),
            lerp3(knee, foot, 0.5) + out * (0.06 * l.bow * self.w) + self.u * (0.02 * self.w),
            lerp3(knee, foot, 0.82) + out * (0.04 * l.bow * self.w),
            foot,
        ];
        // how thick it is at each of those, and half way between them
        const THICK: [f32; 11] = [0.09, 0.105, 0.1, 0.088, 0.066, 0.08, 0.076, 0.06, 0.044, 0.046, 0.016];
        let mut pts = [V3::ZERO; 11];
        let mut rad = [0.0f32; 11];
        let mut tone = [0.0f32; 11];
        let spans = ctl.len() - 1;
        for k in 0..spans {
            let (p0, p1, p2, p3) = (ctl[k.saturating_sub(1)], ctl[k], ctl[k + 1], ctl[(k + 2).min(spans)]);
            for step in 0..2 {
                let t = step as f32 / 2.0;
                let t2 = t * t;
                let t3 = t2 * t;
                pts[k * 2 + step] = (p1 * 2.0
                    + (p2 - p0) * t
                    + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2
                    + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * t3)
                    * 0.5;
                rad[k * 2 + step] = THICK[k * 2 + step] * self.w;
                tone[k * 2 + step] = (k * 2 + step) as f32 / (spans * 2) as f32;
            }
        }
        pts[spans * 2] = foot;
        rad[spans * 2] = THICK[spans * 2] * self.w;
        tone[spans * 2] = 1.0;
        (pts, rad, tone)
    }

    /// A round limb through `pts`, as thick as `rad` at each of them; `tone`
    /// picks the colour along it.
    #[allow(clippy::too_many_arguments)]
    fn tube(
        &self,
        buf: &mut CellBuffer,
        cam: &Camera,
        pts: &[V3],
        rad: &[f32],
        tone: &[f32],
        oid: u16,
        lit: f32,
        time: f32,
    ) {
        const K: usize = 8;
        let n = pts.len();
        let mut ring = [(V3::ZERO, 0.0f32); 11 * K];
        let mut sc = [V3::ZERO; 11];
        let mut mid = [0.0f32; 11];
        for k in 0..n {
            sc[k] = cam.project(pts[k]);
        }
        for k in 0..n {
            let t = norm_y(pts[(k + 1).min(n - 1)] - pts[k.saturating_sub(1)]);
            let e1 = norm(cross(t, norm_y(cam.pos - pts[k])), v3(1.0, 0.0, 0.0));
            let e2 = cross(e1, t);
            let dim = lit * (0.5 + 0.5 * fog(sc[k].z));
            mid[k] = self.shade(pts[k], e2, cam, time) * dim;
            for j in 0..K {
                let ang = j as f32 / K as f32 * TAU;
                let nrm = e1 * ang.cos() + e2 * ang.sin();
                let p = pts[k] + nrm * rad[k];
                ring[k * K + j] = (cam.project(p), self.shade(p, nrm, cam, time) * dim);
            }
        }
        for k in 0..n - 1 {
            // which way this stretch runs on the grid, for the strokes it is drawn with
            let (ax, ay) = (sc[k + 1].x - sc[k].x, sc[k + 1].y - sc[k].y);
            let al = mx((ax * ax + ay * ay).sqrt(), 1e-4);
            let pa = v3(tone[k], ax / al, ay / al);
            let pb = v3(tone[k + 1], ax / al, ay / al);
            for j in 0..K {
                let jb = (j + 1) % K;
                let vtx = |r: usize, p: V3| Vtx { s: ring[r].0, lum: ring[r].1, p };
                let v0 = vtx(k * K + j, pa);
                let v1 = vtx((k + 1) * K + j, pb);
                let v2 = vtx(k * K + jb, pa);
                let v3_ = vtx((k + 1) * K + jb, pb);
                buf.tri(&v0, &v1, &v2, mat::LIMB, oid);
                buf.tri(&v2, &v1, &v3_, mat::LIMB, oid);
            }
            // the centre line keeps a limb thinner than a cell from breaking up
            let (mut p0, mut p1) = (sc[k], sc[k + 1]);
            p0.z += 0.01;
            p1.z += 0.01;
            buf.thread(p0, p1, mat::LIMB, oid, mid[k], mid[k + 1], (pa + pb) / 2.0);
        }
    }
}

impl Mover for Crab {
    fn pos(&self) -> V3 {
        self.pos
    }
    fn vel(&self) -> V3 {
        self.vel
    }
    fn push_out(&self, p: V3, margin: f32) -> Option<V3> {
        Crab::push_out(self, p, margin)
    }
}

/// Back to carrying it, a little differently every time, for a moment or for a good while.
fn drop_claw(c: &mut Claw, rng: &mut Rng) {
    c.job = Job::Carry;
    let x = rng.range(-0.05, 0.05);
    let y = rng.range(-0.04, 0.05);
    let z = rng.range(-0.06, 0.06);
    c.rest = v3(x, y, z);
    c.slack = rng.range(0.3, 0.75);
    let r = rng.uni();
    c.left = if r < 0.55 {
        rng.range(0.05, 0.7)
    } else if r < 0.88 {
        rng.range(0.7, 2.5)
    } else {
        rng.range(2.5, 6.0)
    };
}

/// Colour along a limb: 0...1 runs down a leg to its toe, 2...3 along a claw
/// to the tips of its fingers, 4...5 down a plate of its mouth.
pub fn limb_color(tone: f32) -> V3 {
    if tone >= 4.0 {
        return lerp3(FACE, PALE, 0.3 + 0.5 * (tone - 4.0));
    }
    if tone >= 2.0 {
        return lerp3(RED, PALE, smooth(2.15, 2.75, tone));
    }
    // red thigh, orange shin, a pale last joint with a dark tip, and a light band at each joint
    let mut c =
        if tone < 0.45 { lerp3(RED, ORANGE, tone / 0.45 * 0.5) } else { lerp3(ORANGE, YELLOW, (tone - 0.45) / 0.55) };
    for at in [0.4f32, 0.8] {
        c = lerp3(c, PALE, 0.55 * smooth(0.06, 0.01, (tone - at).abs()));
    }
    lerp3(c, DEEP, smooth(0.93, 1.0, tone))
}

#[inline(always)]
fn sgnpow(x: f32, e: f32) -> f32 {
    if x < 0.0 {
        -(-x).powf(e)
    } else {
        x.powf(e)
    }
}

/// The joint of a limb of two bones from `a` to `b`, bent towards `bend`.
fn joint(a: V3, b: V3, la: f32, lb: f32, bend: V3) -> V3 {
    let ab = b - a;
    let d = clampf(length(ab), (la - lb).abs() + 1e-3, la + lb - 1e-3);
    let dir = norm(ab, v3(1.0, 0.0, 0.0));
    let along = (la * la + d * d - lb * lb) / (2.0 * d);
    let out = mx(la * la - along * along, 0.0).sqrt();
    a + dir * along + norm_y(bend - dir * dot(bend, dir)) * out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ground() -> (CrabGround, Seabed) {
        let sea = Seabed::new(1.0, 0.7, 7, false);
        let g = CrabGround {
            half_w: 3.0,
            eye: v3(0.0, 0.45, 5.6),
            z_back: -1.7,
            z_front: 1.6,
            home: 1.0,
            home_z: 0.7,
            posts: vec![v3(-1.6, 0.0, 0.1)],
            stage: None,
            haunts: Vec::new(),
            blocks: Vec::new(),
        };
        (g, sea)
    }

    #[test]
    fn it_walks_about_and_stays_on_its_ground() {
        let (g, sea) = ground();
        let mut c = Crab::new(v3(-1.5, 0.0, -1.1), &sea);
        let mut rng = Rng::new(0xC4AB);
        let start = c.pos;
        let mut moved: f32 = 0.0;
        let (mut digs, mut steps) = (0, 0);
        for k in 0..(60 * 600) {
            c.update(1.0 / 60.0, k as f32 / 60.0, &mut rng, &g, &sea, None);
            for s in c.take_stirs() {
                digs += (s.kind == StirKind::Dig) as i32;
                steps += (s.kind == StirKind::Step) as i32;
            }
            moved = moved.max(length(c.pos - start));
            assert!(c.pos.x.is_finite() && c.pos.y.is_finite() && c.pos.z.is_finite(), "frame {k}");
            assert!(c.pos.z > g.z_back - 0.5 && c.pos.z < g.z_front + 0.5, "frame {k}: {:?}", c.pos);
            assert!(c.pos.x.abs() < g.reach(c.pos.z) + 0.6, "frame {k}: {:?}", c.pos);
            // its shell stays about a stance above the sand under it
            let above = c.pos.y - sea.height(c.pos.x, c.pos.z);
            assert!(above > -0.05 && above < 0.4, "frame {k}: {above}");
        }
        assert!(moved > 0.5, "it never went anywhere ({moved})");
        // and its claws dig and its feet come down on the sand
        assert!(digs > 0 && steps > 0, "{digs} digs, {steps} steps");
    }

    #[test]
    fn it_rears_when_the_fish_comes_close() {
        let (g, sea) = ground();
        let mut c = Crab::new(v3(1.6, 0.0, -1.1), &sea);
        let mut rng = Rng::new(3);
        let mut f = Fish::new();
        f.pos = c.pos + v3(0.3, 0.2, 0.0);
        let mut most: f32 = 0.0;
        for k in 0..120 {
            c.update(1.0 / 60.0, k as f32 / 60.0, &mut rng, &g, &sea, Some(&f));
            most = most.max(c.rear);
        }
        assert!(most > 0.5, "{most}");
    }

    #[test]
    fn something_inside_it_is_pushed_out() {
        let (_, sea) = ground();
        let c = Crab::new(v3(1.6, 0.0, -1.1), &sea);
        let q = c.push_out(c.pos + v3(0.01, 0.0, 0.0), 0.02).expect("inside the shell");
        assert!(length(q - c.pos) > 0.1);
        assert!(c.push_out(c.pos + v3(3.0, 0.0, 0.0), 0.02).is_none());
    }
}
