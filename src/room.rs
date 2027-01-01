//! Port of parity/swift/Room.swift: where an animal may be, asked for a
//! body of a given radius, whatever the place is, and what is there for it.

use std::rc::Rc;

use crate::core::*;
use crate::creature::Realm;
use crate::seabed::Seabed;

/// How far past the edge of open water's picture `Room::contain` lets anyone
/// go: the fish goes 0.8 past its side and 1.3 over its top as it is, a
/// jellyfish 0.6 and 1.2.
pub(crate) const LEEWAY: f32 = 1.5;

/// The glass of a tank: how far to either side it is, and how far back and
/// forward.
#[derive(Clone, Copy, Debug)]
pub struct Glass {
    pub side: f32,
    pub depth: (f32, f32),
}

/// What a room is made of; `Room::new` takes it.
pub struct Plan {
    /// whether there is a floor in the picture to stand on: not in the kelp forest
    pub has_floor: bool,
    /// the depths (z) animals swim at; the eye looks towards lower z
    pub depth: (f32, f32),
    /// the depths a walker has on the floor
    pub floor_depth: (f32, f32),
    /// where the eye is, at rest
    pub eye: V3,
    pub seabed: Rc<Seabed>,
    pub top: f32,
    /// across the picture at the depth of the scene's middle
    pub half_width: f32,
    /// in a tank, where its glass is
    pub glass: Option<Glass>,
    /// open water with no floor in sight: how far below the eye the picture ends there
    pub deep: Option<f32>,
    /// seen from the floor looking up: the lowest height animals have and the
    /// water's surface, `top` being the highest they have and `half_width` and
    /// `depth` the box they have between the two
    pub below: Option<(f32, f32)>,
    /// the floor a walker has, as wide as the picture at the depth of the eye there
    pub walk_half_width: f32,
    pub walk_eye: V3,
    pub landmarks: Vec<Landmark>,
    pub solids: Solids,
}

pub struct Room {
    plan: Plan,
}

/// How far inside each edge of the room, as `fit` has it, something is: up to
/// its radius, below 0 past that edge.
#[derive(Clone, Copy, Debug, Default)]
pub struct Leash {
    pub floor: f32,
    pub ceiling: f32,
    pub side: f32,
    pub back: f32,
    pub front: f32,
    /// how far its lowest end is under its middle: the floor's edge holds that end
    pub drop: f32,
}

/// A radius that is not a number, below nothing or out of all measure is none.
fn measure(r: f32) -> f32 {
    if (0.0..100.0).contains(&r) {
        r
    } else {
        0.0
    }
}

impl Room {
    pub fn new(plan: Plan) -> Room {
        Room { plan }
    }

    pub fn has_floor(&self) -> bool {
        self.plan.has_floor
    }

    /// Whether the water has glass round it and a surface, where the edge of
    /// the picture is not a wall.
    pub fn enclosed(&self) -> bool {
        self.plan.glass.is_some()
    }

    pub fn tank(&self) -> Option<Glass> {
        self.plan.glass
    }

    /// The depths (z) animals swim at.
    pub fn depth(&self) -> (f32, f32) {
        self.plan.depth
    }

    /// The depths a walker has on the floor.
    pub fn floor_depth(&self) -> (f32, f32) {
        self.plan.floor_depth
    }

    /// Where the eye is, at rest.
    pub fn eye(&self) -> V3 {
        self.plan.eye
    }

    /// Whether the eye lies on the bottom and looks up from under the animals:
    /// the room is then a box of water over it, as wide at every depth, and
    /// what is higher is further from the eye.
    pub fn from_below(&self) -> bool {
        self.plan.below.is_some()
    }

    /// How much of the width at the scene's middle the picture has at this depth.
    fn near(&self, z: f32) -> f32 {
        if self.from_below() {
            1.0
        } else {
            mx(self.plan.eye.z - z, 1.0) / self.plan.eye.z
        }
    }

    /// The height of the sand here; where the floor is out of sight, the
    /// lowest height still in the picture.
    pub fn floor(&self, x: f32, z: f32) -> f32 {
        let sand = self.sand(x, z);
        if let Some((low, _)) = self.plan.below {
            return mx(sand, low);
        }
        let Some(d) = self.plan.deep else { return sand };
        mx(sand, self.plan.eye.y - d * self.near(z))
    }

    /// The height of the sand here, whether the picture shows it or not.
    pub fn sand(&self, x: f32, z: f32) -> f32 {
        self.plan.seabed.height(x, z)
    }

    /// Where the floor is out of sight, the lowest height in the picture at
    /// this depth; None where the floor is in sight.
    pub fn bottom(&self, z: f32) -> Option<f32> {
        let eye = self.plan.eye;
        match self.plan.below {
            Some((low, _)) => Some(low),
            None => self.plan.deep.map(|d| eye.y - d * mx(eye.z - z, 1.0) / eye.z),
        }
    }

    /// The highest solid surface here: the sand, or the top of something that stands on it.
    pub fn over(&self, x: f32, z: f32) -> f32 {
        mx(self.sand(x, z), self.plan.solids.top(x, z).unwrap_or(-f32::MAX))
    }

    /// The highest a point may be at this depth: the top of the picture, or
    /// the water's surface in a tank.
    pub fn ceiling(&self, z: f32) -> f32 {
        if self.enclosed() || self.from_below() {
            return self.plan.top;
        }
        self.plan.eye.y + (self.plan.top - self.plan.eye.y) * self.near(z)
    }

    /// How far to either side the picture, or the glass, goes at this depth.
    pub fn half_width(&self, z: f32) -> f32 {
        match self.plan.glass {
            Some(g) => g.side,
            None => self.plan.half_width * self.near(z),
        }
    }

    /// How far to either side the floor goes at this depth, as much of it as
    /// the picture shows.
    pub fn walk_width(&self, z: f32) -> f32 {
        self.plan.walk_half_width * mx(self.plan.walk_eye.z - z, 1e-3) / self.plan.walk_eye.z
    }

    /// What there is to go to, hide in or keep out of.
    pub fn landmarks(&self) -> &[Landmark] {
        &self.plan.landmarks
    }

    /// The landmarks of a kind.
    pub fn landmarks_of(&self, kind: LandmarkKind) -> impl Iterator<Item = &Landmark> {
        self.plan.landmarks.iter().filter(move |l| l.kind == kind)
    }

    /// The nearest point to `p` where a ball of this radius is wholly in the room.
    pub fn fit(&self, p: V3, radius: f32) -> V3 {
        let radius = measure(radius);
        let depth = self.plan.depth;
        let (z_lo, z_hi) = (depth.0 + radius, depth.1 - radius);
        let z = if z_lo <= z_hi { clampf(p.z, z_lo, z_hi) } else { (depth.0 + depth.1) / 2.0 };
        let w = mx(self.half_width(z) - radius, 0.0);
        let x = clampf(p.x, -w, w);
        let low = self.floor(x, z) + radius;
        let high = self.ceiling(z) - radius;
        v3(x, if p.y.is_nan() { low } else { mx(mn(p.y, high), low) }, z)
    }

    /// How far inside each edge a ball of this radius at `p` is, its lowest
    /// end `drop` under it.
    pub fn leash(&self, p: V3, radius: f32, drop: f32) -> Leash {
        let (radius, drop) = (measure(radius), measure(drop));
        let depth = self.plan.depth;
        Leash {
            floor: mn(p.y - drop - self.floor(p.x, p.z), radius),
            ceiling: mn(self.ceiling(p.z) - p.y, radius),
            side: mn(self.half_width(p.z) - p.x.abs(), radius),
            back: mn(p.z - depth.0, radius),
            front: mn(depth.1 - p.z, radius),
            drop,
        }
    }

    /// The nearest point to `p` that is no nearer to any edge, or further past
    /// it, than the leash lets it be.
    pub fn keep(&self, p: V3, l: &Leash) -> V3 {
        if !p.is_finite() {
            return p;
        }
        let depth = self.plan.depth;
        let (z_lo, z_hi) = (depth.0 + l.back, depth.1 - l.front);
        let z = if z_lo <= z_hi { clampf(p.z, z_lo, z_hi) } else { p.z };
        let w = mx(self.half_width(z) - l.side, 0.0);
        let x = clampf(p.x, -w, w);
        let low = self.floor(x, z) + l.floor + l.drop;
        let high = self.ceiling(z) - l.ceiling;
        v3(x, if low <= high { clampf(p.y, low, high) } else { mx(p.y, low) }, z)
    }

    /// The nearest point to `p` where a ball of this radius is within what
    /// nothing may pass: not in the sand or in anything solid, and in a tank
    /// not through the glass or out of the water. In open water it may go out
    /// of the picture, only not far: `LEEWAY` past its sides and its top, and
    /// no nearer the eye than a unit; seen from below that is past any of its
    /// four sides, and never under the lowest height or out of the water.
    /// Unlike `fit` it leaves an animal its own way of keeping in view.
    /// `solids` false leaves out what stands on the floor.
    pub fn contain(&self, p: V3, radius: f32, solids: bool) -> V3 {
        let radius = measure(radius);
        if !p.is_finite() {
            return self.fit(p, radius);
        }
        let plan = &self.plan;
        let mut q = p;
        if let Some(g) = plan.glass {
            let (z_lo, z_hi) = (g.depth.0 + radius, g.depth.1 - radius);
            q.z = if z_lo <= z_hi { clampf(q.z, z_lo, z_hi) } else { (g.depth.0 + g.depth.1) / 2.0 };
            let w = mx(g.side - radius, 0.0);
            q.x = clampf(q.x, -w, w);
            q.y = mn(q.y, plan.top - radius);
        } else if let Some((low, surface)) = plan.below {
            let (z_lo, z_hi) = (plan.depth.0 - LEEWAY + radius, plan.depth.1 + LEEWAY - radius);
            q.z = clampf(q.z, z_lo, mx(z_hi, z_lo));
            let w = plan.half_width + LEEWAY - radius;
            q.x = clampf(q.x, -w, w);
            q.y = mx(mn(q.y, surface - radius), mn(low + radius, surface - radius));
        } else {
            q.z = mn(q.z, plan.eye.z - 1.0 - radius);
            let w = self.half_width(q.z) + LEEWAY - radius;
            q.x = clampf(q.x, -w, w);
            q.y = mn(q.y, self.ceiling(q.z) + LEEWAY - radius);
        }
        q.y = mx(q.y, self.sand(q.x, q.z) + radius);
        if solids {
            self.clear(q, radius).unwrap_or(q)
        } else {
            q
        }
    }

    /// Where a ball of this radius at `p` is pushed to, out of what stands on
    /// the floor and is not part of it; None if it is in none of it.
    pub fn clear(&self, p: V3, radius: f32) -> Option<V3> {
        self.plan.solids.clear(p, measure(radius))
    }

    /// How far a trunk from `a` to `b`, this thick, is to be moved to be out
    /// of what stands on the floor: the way out nearest to hand but never
    /// down, and for one that walks across the floor only; None if it is in
    /// none of it.
    pub fn clear_trunk(&self, a: V3, b: V3, radius: f32, walks: bool) -> Option<V3> {
        self.plan.solids.clear_trunk(a, b, measure(radius), walks)
    }

    /// How deep a trunk from `a` to `b`, this thick, is in what stands on the
    /// floor; 0 or less where it is in none.
    pub fn trunk_depth(&self, a: V3, b: V3, radius: f32) -> f32 {
        self.plan.solids.depth(a, b, measure(radius))
    }

    /// The point on the sand nearest to `p` where a walker of this radius is
    /// still in the picture.
    pub fn stand(&self, p: V3, radius: f32) -> V3 {
        let q = self.on_floor(p, radius);
        v3(q.x, self.sand(q.x, q.z), q.z)
    }

    /// The same across the floor only, at the height `p` is.
    pub fn on_floor(&self, p: V3, radius: f32) -> V3 {
        let radius = measure(radius);
        let z = clampf(p.z, self.plan.floor_depth.0, self.plan.floor_depth.1);
        let w = mx(self.walk_width(z) - radius, 0.0);
        v3(clampf(p.x, -w, w), p.y, z)
    }

    pub fn somewhere(&self, radius: f32, dice: &mut Rng) -> V3 {
        let (back, front) = self.depth();
        let z = dice.range(back, front);
        let x = dice.range(-1.0, 1.0) * self.half_width(z);
        let low = self.floor(x, z);
        let y = dice.range(low, mx(self.ceiling(z), low));
        self.fit(v3(x, y, z), radius)
    }

    pub fn somewhere_on_floor(&self, dice: &mut Rng) -> V3 {
        let (back, front) = self.floor_depth();
        let z = dice.range(back, front);
        let side = mn(self.walk_width(z), self.tank().map_or(f32::MAX, |g| g.side));
        self.stand(v3(dice.range(-1.0, 1.0) * side, 0.0, z), 0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandmarkKind {
    /// where the fish shelters and the crab keeps round: the anemone
    Shelter,
    /// a quiet place to hang in
    Nook,
    /// a place a walker goes to and stays a while, `liking` how much
    Haunt,
    /// the foot of something a walker keeps clear of but can pass close by: a sea fan
    Post,
    /// something too big to climb over: a walker keeps `across` from its middle
    Block,
    /// A small patch a walker keeps to.
    Stage,
    /// where the first of a realm begins when the scene is not scattered
    Start(Realm),
}

/// Something in a place an animal may go to, hide in or keep away from.
#[derive(Clone, Copy, Debug)]
pub struct Landmark {
    pub kind: LandmarkKind,
    pub at: V3,
    /// half its width across and in depth
    pub across: (f32, f32),
    /// how high it stands over the floor
    pub high: f32,
    pub liking: f32,
}

impl Landmark {
    pub fn new(kind: LandmarkKind, at: V3) -> Landmark {
        Landmark { kind, at, across: (0.0, 0.0), high: 0.0, liking: 1.0 }
    }

    /// How far a place is from its middle, as a share of its size: under 1 is
    /// inside, far for one of no size.
    pub fn spread(&self, x: f32, z: f32) -> f32 {
        if !(self.across.0 > 0.0 && self.across.1 > 0.0) {
            return f32::MAX;
        }
        let (ex, ez) = ((x - self.at.x) / self.across.0, (z - self.at.z) / self.across.1);
        (ex * ex + ez * ez).sqrt()
    }
}

/// An ellipsoid: its middle and half its width each way.
#[derive(Clone, Copy, Debug)]
pub struct Solid {
    pub mid: V3,
    pub half: V3,
}

/// What stands on the floor and is not part of it, as ellipsoids at rest: the
/// place keeps the list.
#[derive(Default)]
pub struct Solids(pub Vec<Solid>);

impl Solids {
    /// The top of whatever stands over this place, or None.
    fn top(&self, x: f32, z: f32) -> Option<f32> {
        let mut best: Option<f32> = None;
        for s in &self.0 {
            let (ex, ez) = ((x - s.mid.x) / s.half.x, (z - s.mid.z) / s.half.z);
            let q = ex * ex + ez * ez;
            if q < 1.0 {
                let y = s.mid.y + s.half.y * (1.0 - q).sqrt();
                best = Some(mx(best.unwrap_or(y), y));
            }
        }
        best
    }

    /// A ball in one of them is lifted straight up until it rests on it:
    /// never into the sand, nor out through the glass.
    fn clear(&self, p: V3, radius: f32) -> Option<V3> {
        let mut q = p;
        let mut moved = false;
        for s in &self.0 {
            if s.gap(q) < radius {
                // along a vertical the gap only falls and then rises: one height between where it is that much
                let (mut lo, mut hi) = (q.y, mx(q.y, s.mid.y + s.half.y + radius));
                for _ in 0..24 {
                    let m = (lo + hi) / 2.0;
                    if s.gap(v3(q.x, m, q.z)) < radius {
                        lo = m;
                    } else {
                        hi = m;
                    }
                }
                q.y = hi + 1e-4;
                moved = true;
            }
        }
        moved.then_some(q)
    }

    fn clear_trunk(&self, a: V3, b: V3, radius: f32, level: bool) -> Option<V3> {
        let mut by = V3::ZERO;
        let mut moved = false;
        for s in &self.0 {
            if !s.near(a, b, radius) {
                continue;
            }
            let (gap, u) = s.nearest(a + by, b + by);
            if gap.partial_cmp(&radius) != Some(std::cmp::Ordering::Less) {
                continue;
            }
            let mut out = (lerp3(a, b, u) + by - s.mid) / (s.half * s.half);
            out.y = if level { 0.0 } else { mx(out.y, 0.0) };
            let way = if length_squared(out) > 1e-12 {
                norm_y(out)
            } else if level {
                v3(1.0, 0.0, 0.0)
            } else {
                v3(0.0, 1.0, 0.0)
            };
            // moved along one way the gap of a straight trunk only falls and then rises too
            let (mut lo, mut hi) = (0.0f32, 2.0 * (s.widest() + radius) + length(b - a));
            for _ in 0..20 {
                let m = (lo + hi) / 2.0;
                if s.nearest(a + by + way * m, b + by + way * m).0 < radius {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            by += way * (hi + 1e-4);
            moved = true;
        }
        moved.then_some(by)
    }

    fn depth(&self, a: V3, b: V3, radius: f32) -> f32 {
        let near = self.0.iter().filter(|s| s.near(a, b, radius));
        near.fold(-f32::MAX, |most, s| mx(most, radius - s.nearest(a, b).0))
    }
}

impl Solid {
    fn widest(&self) -> f32 {
        mx(mx(self.half.x, self.half.y), self.half.z)
    }

    /// Whether a trunk is near enough to look closer.
    fn near(&self, a: V3, b: V3, radius: f32) -> bool {
        let ab = b - a;
        let l = length_squared(ab);
        let u = if l > 1e-12 { clampf(dot(self.mid - a, ab) / l, 0.0, 1.0) } else { 0.0 };
        let reach = self.widest() + radius;
        length_squared(a + ab * u - self.mid) < reach * reach
    }

    /// The point of a trunk nearest to it, and how far that is from it (the
    /// gap, then the share of the way from `a` to `b`): the gap along a
    /// straight line falls and then rises, so a golden section finds it.
    fn nearest(&self, a: V3, b: V3) -> (f32, f32) {
        let k: f32 = 0.618034;
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        let (mut u1, mut u2) = (hi - k, lo + k);
        let mut g1 = self.gap(lerp3(a, b, u1));
        let mut g2 = self.gap(lerp3(a, b, u2));
        for _ in 0..18 {
            if g1 < g2 {
                hi = u2;
                u2 = u1;
                g2 = g1;
                u1 = hi - k * (hi - lo);
                g1 = self.gap(lerp3(a, b, u1));
            } else {
                lo = u1;
                u1 = u2;
                g1 = g2;
                u2 = lo + k * (hi - lo);
                g2 = self.gap(lerp3(a, b, u2));
            }
        }
        let mut best = if g1 < g2 { (g1, u1) } else { (g2, u2) };
        for u in [0.0, 1.0] {
            let g = self.gap(lerp3(a, b, u));
            if g < best.0 {
                best = (g, u);
            }
        }
        best
    }

    /// How far `p` is from its surface, below 0 inside it: the nearest point
    /// of the surface as David Eberly finds it, by halving the one root
    /// between two bounds.
    fn gap(&self, p: V3) -> f32 {
        let d = p - self.mid;
        // longest axis first
        let mut a = (self.half.x as f64, d.x.abs() as f64);
        let mut b = (self.half.y as f64, d.y.abs() as f64);
        let mut c = (self.half.z as f64, d.z.abs() as f64);
        if a.0 < b.0 {
            std::mem::swap(&mut a, &mut b);
        }
        if b.0 < c.0 {
            std::mem::swap(&mut b, &mut c);
        }
        if a.0 < b.0 {
            std::mem::swap(&mut a, &mut b);
        }
        let least = |y: f64| if 1e-9 >= y { 1e-9 } else { y };
        let (e0, y0, e1, y1, e2, y2) = (a.0, least(a.1), b.0, least(b.1), c.0, least(c.1));
        let (z0, z1, z2) = (y0 / e0, y1 / e1, y2 / e2);
        let g = z0 * z0 + z1 * z1 + z2 * z2 - 1.0;
        let (r0, r1) = ((e0 / e2) * (e0 / e2), (e1 / e2) * (e1 / e2));
        let (n0, n1) = (r0 * z0, r1 * z1);
        let mut lo = z2 - 1.0;
        let mut hi = if g < 0.0 { 0.0 } else { (n0 * n0 + n1 * n1 + z2 * z2).sqrt() - 1.0 };
        let mut t = (lo + hi) / 2.0;
        for _ in 0..48 {
            t = (lo + hi) / 2.0;
            let (f0, f1, f2) = (n0 / (t + r0), n1 / (t + r1), z2 / (t + 1.0));
            if f0 * f0 + f1 * f1 + f2 * f2 > 1.0 {
                lo = t;
            } else {
                hi = t;
            }
        }
        let (x0, x1, x2) = (r0 * y0 / (t + r0) - y0, r1 * y1 / (t + r1) - y1, y2 / (t + 1.0) - y2);
        let gap = (x0 * x0 + x1 * x1 + x2 * x2).sqrt();
        (if g < 0.0 { -gap } else { gap }) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_water() -> Room {
        Room::new(Plan {
            has_floor: true,
            depth: (-2.0, 1.0),
            floor_depth: (-1.7, 1.5),
            eye: v3(0.0, 0.45, 5.6),
            seabed: Rc::new(Seabed::shaped((-6.0, 6.0), (-6.0, 6.0), 0.1, |_, _| (0.0, 0))),
            top: 2.0,
            half_width: 2.0,
            glass: None,
            deep: None,
            below: None,
            walk_half_width: 2.0,
            walk_eye: v3(0.0, 0.45, 5.6),
            landmarks: Vec::new(),
            solids: Solids(vec![Solid { mid: v3(1.0, 0.2, 0.0), half: v3(0.4, 0.3, 0.3) }]),
        })
    }

    #[test]
    fn a_ball_is_kept_in_the_room() {
        let r = open_water();
        let p = r.fit(v3(9.0, 9.0, 9.0), 0.3);
        assert!(p.z <= 0.7 + 1e-5 && p.x <= r.half_width(p.z) - 0.3 + 1e-5 && p.y <= r.ceiling(p.z) - 0.3 + 1e-5);
        assert_eq!(r.fit(v3(0.0, 1.0, 0.0), 0.3), v3(0.0, 1.0, 0.0));
        assert!(r.fit(v3(f32::NAN, f32::NAN, f32::NAN), 0.3).is_finite());
        // open water lets one out of the picture, but not into the sand
        let out = r.contain(v3(3.0, -4.0, 0.0), 0.2, false);
        assert!(out.x > r.half_width(0.0) && out.y == 0.2);
    }

    #[test]
    fn a_solid_pushes_out_what_is_in_it() {
        let r = open_water();
        assert!(r.over(1.0, 0.0) > 0.49);
        let up = r.clear(v3(1.0, 0.3, 0.0), 0.1).expect("in it");
        assert!((up.y - 0.6).abs() < 2e-3, "lifted to {}", up.y);
        assert!(r.clear(v3(-1.0, 0.3, 0.0), 0.1).is_none());
        let (a, b) = (v3(0.8, 0.2, 0.0), v3(1.1, 0.2, 0.0));
        assert!(r.trunk_depth(a, b, 0.1) > 0.0);
        let by = r.clear_trunk(a, b, 0.1, true).expect("in it");
        assert_eq!(by.y, 0.0);
        assert!(r.trunk_depth(a + by, b + by, 0.1) <= 0.0);
    }
}
