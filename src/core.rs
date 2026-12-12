//! Port of parity/swift/Core.swift.
//!
//! The arithmetic follows the Swift code operation for operation so the two
//! produce the same frames from the same seed (see parity/). Two details
//! matter for that: Swift's `min`/`max` are `y < x ? y : x` and
//! `y >= x ? y : x` (kept as `mn`/`mx`, argument order included), and
//! Swift's `Float.pi` is rounded toward zero, one ulp below `f32::consts::PI`.

use std::ops::{Add, AddAssign, Div, Mul, MulAssign, Neg, Sub, SubAssign};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[inline(always)]
pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub const ZERO: V3 = v3(0.0, 0.0, 0.0);
}

impl Add for V3 {
    type Output = V3;
    #[inline(always)]
    fn add(self, o: V3) -> V3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for V3 {
    type Output = V3;
    #[inline(always)]
    fn sub(self, o: V3) -> V3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for V3 {
    type Output = V3;
    #[inline(always)]
    fn mul(self, s: f32) -> V3 {
        v3(self.x * s, self.y * s, self.z * s)
    }
}

/// Element-wise division, as Swift's SIMD does it (not a multiply by 1/s).
impl Div<f32> for V3 {
    type Output = V3;
    #[inline(always)]
    fn div(self, s: f32) -> V3 {
        v3(self.x / s, self.y / s, self.z / s)
    }
}

impl Neg for V3 {
    type Output = V3;
    #[inline(always)]
    fn neg(self) -> V3 {
        v3(-self.x, -self.y, -self.z)
    }
}

impl AddAssign for V3 {
    #[inline(always)]
    fn add_assign(&mut self, o: V3) {
        *self = *self + o;
    }
}

impl SubAssign for V3 {
    #[inline(always)]
    fn sub_assign(&mut self, o: V3) {
        *self = *self - o;
    }
}

/// Element-wise product, as Swift's SIMD `*` of two vectors.
impl Mul for V3 {
    type Output = V3;
    #[inline(always)]
    fn mul(self, o: V3) -> V3 {
        v3(self.x * o.x, self.y * o.y, self.z * o.z)
    }
}

impl MulAssign<f32> for V3 {
    #[inline(always)]
    fn mul_assign(&mut self, s: f32) {
        *self = *self * s;
    }
}

/// `simd_clamp(x, V3(repeating: lo), V3(repeating: hi))`, element by element.
#[inline(always)]
pub fn clamp3(x: V3, lo: f32, hi: f32) -> V3 {
    v3(clampf(x.x, lo, hi), clampf(x.y, lo, hi), clampf(x.z, lo, hi))
}

#[inline(always)]
pub fn dot(a: V3, b: V3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

#[inline(always)]
pub fn length_squared(a: V3) -> f32 {
    dot(a, a)
}

#[inline(always)]
pub fn length(a: V3) -> f32 {
    length_squared(a).sqrt()
}

#[inline(always)]
pub fn cross(a: V3, b: V3) -> V3 {
    v3(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}

/// Swift's `Float.pi` (0x1.921fb4p1), rounded toward zero.
pub const PI: f32 = f32::from_bits(0x4049_0FDA);
pub const TAU: f32 = 2.0 * PI;

/// Swift's `min(x, y)`.
#[inline(always)]
pub fn mn(x: f32, y: f32) -> f32 {
    if y < x {
        y
    } else {
        x
    }
}

/// Swift's `max(x, y)`.
#[inline(always)]
pub fn mx(x: f32, y: f32) -> f32 {
    if y >= x {
        y
    } else {
        x
    }
}

#[inline(always)]
pub fn clamp01(x: f32) -> f32 {
    mn(mx(x, 0.0), 1.0)
}

#[inline(always)]
pub fn clampf(x: f32, a: f32, b: f32) -> f32 {
    mn(mx(x, a), b)
}

#[inline(always)]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline(always)]
pub fn lerp3(a: V3, b: V3, t: f32) -> V3 {
    a + (b - a) * t
}

#[inline(always)]
pub fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp01((x - e0) / (e1 - e0));
    t * t * (3.0 - 2.0 * t)
}

#[inline(always)]
pub const fn rgb(r: f32, g: f32, b: f32) -> V3 {
    v3(r / 255.0, g / 255.0, b / 255.0)
}

#[inline(always)]
pub fn norm(v: V3, fallback: V3) -> V3 {
    let l2 = length_squared(v);
    if l2 > 1e-12 {
        v / l2.sqrt()
    } else {
        fallback
    }
}

#[inline(always)]
pub fn norm_y(v: V3) -> V3 {
    norm(v, v3(0.0, 1.0, 0.0))
}

#[inline(always)]
pub fn wrap_angle(a: f32) -> f32 {
    let mut x = a;
    while x > PI {
        x -= TAU;
    }
    while x < -PI {
        x += TAU;
    }
    x
}

/// Small deterministic generator (xorshift64*).
#[derive(Clone, Debug)]
pub struct Rng {
    s: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Rng {
        let mut r = Rng { s: seed.wrapping_add(0x9E37_79B9_7F4A_7C15) | 1 };
        for _ in 0..8 {
            r.next();
        }
        r
    }

    /// Swift's `RandomNumberGenerator.next()`; not an iterator.
    #[inline(always)]
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> u64 {
        self.s ^= self.s >> 12;
        self.s ^= self.s << 25;
        self.s ^= self.s >> 27;
        self.s.wrapping_mul(2_685_821_657_736_338_717)
    }

    #[inline(always)]
    pub fn uni(&mut self) -> f32 {
        (self.next() >> 40) as f32 / 16_777_216.0
    }

    #[inline(always)]
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.uni()
    }

    #[inline(always)]
    pub fn int(&mut self, n: i64) -> i64 {
        ((self.next() >> 33) as i64) % n.max(1)
    }
}

#[inline(always)]
pub fn hash01(x: i64, y: i64) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x85EB_CA6B);
    h ^= (y as u32).wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

/// Value noise in [0, 1].
pub fn vnoise(x: f32, y: f32) -> f32 {
    let xi = x.floor();
    let yi = y.floor();
    let fx = x - xi;
    let fy = y - yi;
    let ix = xi as i64;
    let iy = yi as i64;
    let u = fx * fx * (3.0 - 2.0 * fx);
    let v = fy * fy * (3.0 - 2.0 * fy);
    let a = lerp(hash01(ix, iy), hash01(ix + 1, iy), u);
    let b = lerp(hash01(ix, iy + 1), hash01(ix + 1, iy + 1), u);
    lerp(a, b, v)
}

/// The eye of the scene. Screen space is the character grid: x in columns,
/// y in rows (down), z is the distance along the view axis.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub pos: V3,
    pub right: V3,
    pub up: V3,
    pub fwd: V3,
    /// rows per world unit at distance 1
    pub focal: f32,
    /// cell height / cell width
    pub aspect: f32,
    pub cx: f32,
    pub cy: f32,
}

impl Default for Camera {
    fn default() -> Camera {
        Camera {
            pos: v3(0.0, 0.45, 5.6),
            right: v3(1.0, 0.0, 0.0),
            up: v3(0.0, 1.0, 0.0),
            fwd: v3(0.0, 0.0, -1.0),
            focal: 100.0,
            aspect: 2.0,
            cx: 0.0,
            cy: 0.0,
        }
    }
}

impl Camera {
    #[inline(always)]
    pub fn project(&self, p: V3) -> V3 {
        let d = p - self.pos;
        let z = mx(dot(d, self.fwd), 0.05);
        let k = self.focal / z;
        v3(self.cx + dot(d, self.right) * k * self.aspect, self.cy - dot(d, self.up) * k, z)
    }

    /// How many cells across and down from where this eye shows what is at depth `d`,
    /// `first` saw it.
    #[inline(always)]
    pub fn shift(&self, depth: f32, first: &Camera) -> (f32, f32) {
        let moved = self.pos - first.pos;
        (
            first.cx - self.cx + dot(moved, self.right) * self.focal * self.aspect / depth,
            first.cy - self.cy - dot(moved, self.up) * self.focal / depth,
        )
    }

    #[inline(always)]
    pub fn laid_shift(c: usize, r: usize, shift: (f32, f32)) -> (i64, i64) {
        ((c as f32 + 0.5 + shift.0).floor() as i64, (r as f32 + 0.5 + shift.1).floor() as i64)
    }
}

thread_local! {
    /// How far from the eye the water starts to dim things. Upstream keeps
    /// this in a global the scene sets before it moves or draws anything;
    /// here each thread has its own, so scenes on two threads can't mix.
    static HAZE_FROM: std::cell::Cell<f32> = const { std::cell::Cell::new(4.7) };
    /// Direction toward the light source (under the surface the sun can move).
    static LIGHT_DIR: std::cell::Cell<V3> = const { std::cell::Cell::new(v3(-0.296_631_7, 0.889_895_1, 0.346_070_3)) };
}

/// Set by the scene that is about to move or be drawn (see `fog`).
pub fn set_haze_from(z: f32) {
    HAZE_FROM.with(|h| h.set(z));
}

/// Set the active light direction for shading creatures in the current scene.
pub fn set_light_dir(dir: V3) {
    LIGHT_DIR.with(|l| l.set(dir));
}

/// Default reef/aquarium/forest light direction.
#[inline(always)]
pub fn default_light_dir() -> V3 {
    norm_y(v3(-0.3, 0.9, 0.35))
}

/// Things further from the eye sink into the dark water.
#[inline(always)]
pub fn fog(z: f32) -> f32 {
    clampf(1.0 - (z - HAZE_FROM.with(|h| h.get())) * 0.3, 0.3, 1.0)
}

#[inline(always)]
pub fn arm_fog(z: f32) -> f32 {
    clampf(1.04 - (z - 4.9) * 0.36, 0.36, 1.0)
}

#[inline(always)]
pub fn light_dir() -> V3 {
    LIGHT_DIR.with(|l| l.get())
}

/// The light the anemone's arms are shaded with comes more from the side,
/// so that each arm is round rather than flat.
#[inline(always)]
pub fn side_light() -> V3 {
    norm_y(v3(-0.75, 0.5, 0.45))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pi_is_swift_float_pi() {
        assert_eq!(PI.to_bits(), 0x4049_0FDA);
        const { assert!(PI < std::f32::consts::PI) };
    }

    #[test]
    fn swift_min_max_argument_order() {
        // Swift's max(x, y) returns y on ties; visible with signed zeros
        assert!(mx(0.0, -0.0).is_sign_negative());
        assert!(mx(-0.0, 0.0).is_sign_positive());
        // and keeps x when the comparison with NaN fails
        assert!(mn(f32::NAN, 1.0).is_nan());
        assert!(mn(1.0, f32::NAN) == 1.0);
        assert!(mx(f32::NAN, 1.0).is_nan());
    }

    #[test]
    fn rng_is_deterministic_and_in_range() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        for _ in 0..1000 {
            let x = a.uni();
            assert_eq!(x.to_bits(), b.uni().to_bits());
            assert!((0.0..1.0).contains(&x));
        }
        let mut c = Rng::new(7);
        for _ in 0..100 {
            let k = c.int(6);
            assert!((0..6).contains(&k));
        }
    }

    #[test]
    fn noise_is_in_unit_range() {
        for i in 0..500 {
            let v = vnoise(i as f32 * 0.37 - 40.0, i as f32 * -0.21 + 3.0);
            assert!((0.0..=1.0).contains(&v));
        }
    }
}
