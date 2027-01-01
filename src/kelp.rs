//! Port of parity/swift/Kelp.swift: kelp held up from above, a long thin
//! stem from the floor to the surface, taut between the two, small plump
//! leaves all round it, their tips up, and a float swelling it here and there.

use crate::cellbuffer::{mat, rim_glyph, stroke_glyph, CellBuffer, Vtx};
use crate::core::*;
use crate::creature::Mover;
use crate::seabed::Seabed;
use crate::weed::Weed;

pub const FIRST_OID: u16 = 1000;
const OIDS: u16 = 16;
const LINK: f32 = 0.3;

struct Leaf {
    /// how far up the stem it grows, in links
    at: f32,
    /// which way round the stem
    around: f32,
    length: f32,
    /// how far it stands off the stem, as an angle
    off: f32,
}

struct Stem {
    radius: f32,
    /// 0 is the darkest green of the stand, 1 the lightest
    shade: f32,
    kind: usize,
    /// how far the bend that runs up it takes it to either side, how long a swing lasts, and where in it this stem is
    reach: f32,
    period: f32,
    phase: f32,
    rest: Vec<V3>,
    pos: Vec<V3>,
    prev: Vec<V3>,
    bend: Vec<V3>,
    leaves: Vec<Leaf>,
    /// where it swells into a float, in links
    floats: Vec<f32>,
}

#[derive(Default)]
pub struct Kelp {
    stems: Vec<Stem>,
}

impl Kelp {
    pub fn new() -> Kelp {
        Kelp { stems: Vec::new() }
    }

    pub fn stem_count(&self) -> usize {
        self.stems.len()
    }

    /// One stem from the floor up to `top`. Nothing grows on it below `from`.
    #[allow(clippy::too_many_arguments)]
    pub fn plant(&mut self, sea: &Seabed, x: f32, z: f32, top: f32, kind: usize, from: f32, rng: &mut Rng) {
        if self.stems.len() >= 60 {
            return;
        }
        let root = v3(x, sea.height(x, z) - 0.01, z);
        let len = mx(top - root.y, 1.0);
        let n = ((len / LINK).round() as i64).clamp(4, 62) as usize + 1;
        let step = len / (n - 1) as f32;
        // it does not stand quite straight: a slight bow or two, its own
        let bow = rng.range(0.012, 0.035);
        let waves = rng.range(1.0, 1.5);
        let turn = rng.range(0.0, TAU);
        let start = rng.range(0.0, TAU);
        let side = v3(turn.cos(), 0.0, 0.5 * turn.sin());
        let mut rest = Vec::with_capacity(n);
        for k in 0..n {
            let u = k as f32 / (n - 1) as f32;
            rest.push(root + v3(0.0, len * u, 0.0) + side * (bow * (PI * u).sin() * (PI * waves * u + start).sin()));
        }
        let mut leaves = Vec::new();
        let mut s = mx((from - root.y) / step, 0.5);
        let mut round = rng.range(0.0, TAU);
        while s < (n - 1) as f32 - 0.2 {
            leaves.push(Leaf {
                at: s,
                around: round + rng.range(-0.3, 0.3),
                length: rng.range(0.09, 0.125),
                off: rng.range(0.3, 0.55),
            });
            // the next a little further up and a good way round
            s += rng.range(0.075, 0.11) / step;
            round += 2.39996;
        }
        let mut floats = Vec::new();
        let mut f = mx((from - root.y) / step, 0.5) + rng.range(0.0, 0.4) / step;
        while f < (n - 1) as f32 - 0.3 {
            floats.push(f);
            f += rng.range(0.3, 0.6) / step;
        }
        let radius = rng.range(0.032, 0.036);
        let shade = rng.uni();
        let reach = rng.range(0.05, 0.07);
        let period = rng.range(7.2, 8.8);
        // one wave crosses the forest, and each stem is a little out of step with it
        let phase = TAU * (x / 2.6 + 0.13 * z + rng.range(-0.15, 0.15));
        let pos = rest.clone();
        let prev = rest.clone();
        self.stems.push(Stem {
            radius,
            shade,
            kind,
            reach,
            period,
            phase,
            rest,
            pos,
            prev,
            bend: vec![V3::ZERO; n],
            leaves,
            floats,
        });
    }

    pub fn step(&mut self, dt: f32, t: f32, movers: &[Mover]) {
        let drift: Vec<_> = movers.iter().map(|m| (m.pos(), m.vel())).collect();
        for s in self.stems.iter_mut() {
            let n = s.pos.len();
            let (reach, period, phase) = (s.reach, s.period, s.phase);
            for k in 1..(n - 1) {
                let u = k as f32 / (n - 1) as f32;
                // held at both ends: the middle goes furthest, and the bend climbs
                let span = (PI * u).sin();
                let wave = TAU * (t / period - u) + phase;
                let second = TAU * (t / (0.62 * period) - u) + 1.7 * phase;
                let sway = v3(
                    reach * span * wave.sin() + 0.3 * reach * (TAU * u).sin() * second.sin(),
                    0.0,
                    0.6 * reach * span * wave.cos(),
                );
                let mut bend = s.bend[k] * (-dt / 1.6).exp();
                let mut p = s.rest[k] + sway + bend;
                for (m, &(at, vel)) in movers.iter().zip(&drift) {
                    let near = (-length_squared(p - at) / 0.08).exp();
                    bend += vel * (near * span * 0.4 * dt);
                    if let Some(q) = m.push_out(p, s.radius) {
                        bend += (q - p) * 0.6;
                        p = q;
                    }
                }
                let far = length(bend);
                if far > 0.3 {
                    bend *= 0.3 / far;
                }
                s.bend[k] = bend;
                s.prev[k] = s.pos[k];
                s.pos[k] = p;
            }
        }
    }

    // drawing

    /// what a cell is part of, with its colour: the stem, a leaf or a float
    #[inline(always)]
    fn code(s: &Stem, part: usize, u: f32) -> f32 {
        mn(u, 0.98) + 2.0 * s.kind as f32 + 8.0 * ((s.shade * 7.99) as i32) as f32 + 64.0 * part as f32
    }

    /// The stem at a place between two of its points, which way it runs there,
    /// and how far it has just moved.
    #[inline(always)]
    fn along(s: &Stem, at: f32) -> (V3, V3, V3) {
        let n = s.pos.len();
        let k = (at as i64).clamp(0, (n - 2) as i64) as usize;
        let f = at - k as f32;
        let p = s.pos[k] + (s.pos[k + 1] - s.pos[k]) * f;
        let was = s.prev[k] + (s.prev[k + 1] - s.prev[k]) * f;
        (p, norm_y(s.pos[k + 1] - s.pos[k]), p - was)
    }

    pub fn draw(&self, buf: &mut CellBuffer, cam: &Camera, lamp: f32) {
        const K: usize = 5;
        let mut ring = [Vtx::default(); 64 * K];
        let mut sc = [V3::ZERO; 64];
        let mut mid = [0.0f32; 64];
        let mut body = [Vtx::default(); 4 * K];
        let cols = buf.cols as f32;
        let rows = buf.rows as f32;
        let ld = light_dir();

        let light = |p: V3, nrm: V3, z: f32| -> f32 {
            let facing = dot(nrm, norm_y(cam.pos - p)).abs();
            (0.5 + 0.5 * smooth(0.0, lamp, p.y)) * (0.62 + 0.38 * facing) * (0.6 + 0.4 * cam.fog(z))
        };

        // A small round body from `a` to `b`, thickest `fat` of the way along.
        let mut pod = |buf: &mut CellBuffer, a: V3, b: V3, radius: f32, fat: f32, par: V3, oid: u16| {
            let axis = norm_y(b - a);
            let centre = (a + b) * 0.5;
            let view = norm_y(cam.pos - centre);
            let e1 = norm(cross(axis, view), v3(1.0, 0.0, 0.0));
            let e2 = cross(e1, axis);
            let z = cam.project(centre).z;
            for (i, v) in [0.04f32, fat, 0.5 + 0.5 * fat, 0.97].into_iter().enumerate() {
                let r = radius
                    * if i == 0 || i == 3 {
                        0.35
                    } else if i == 1 {
                        1.0
                    } else {
                        0.8
                    };
                let c = a + (b - a) * v;
                for q in 0..K {
                    let ang = q as f32 / K as f32 * TAU;
                    let nrm = e1 * ang.cos() + e2 * ang.sin();
                    let p = c + nrm * r;
                    body[i * K + q] =
                        Vtx { s: cam.project(p), lum: light(p, nrm, z) * (0.7 + 0.3 * mx(0.0, dot(nrm, ld))), p: par };
                }
            }
            for i in 0..3 {
                for q in 0..K {
                    let qb = (q + 1) % K;
                    buf.tri(&body[i * K + q], &body[(i + 1) * K + q], &body[i * K + qb], mat::KELP, oid);
                    buf.tri(&body[i * K + qb], &body[(i + 1) * K + q], &body[(i + 1) * K + qb], mat::KELP, oid);
                }
            }
        };

        for (a, s) in self.stems.iter().enumerate() {
            let n = s.pos.len().min(64);
            let id = FIRST_OID + a as u16 * OIDS;
            let mut left = f32::INFINITY;
            let mut right = f32::NEG_INFINITY;
            for k in 0..n {
                sc[k] = cam.project(s.pos[k]);
                left = mn(left, sc[k].x);
                right = mx(right, sc[k].x);
            }
            if right < -30.0 || left > cols + 30.0 {
                continue;
            }

            // the stem: round, and as thick at the top as at the bottom
            for k in 0..n {
                let u = k as f32 / (n - 1) as f32;
                let ka = k.saturating_sub(1);
                let kb = (k + 1).min(n - 1);
                let t_vec = norm_y(s.pos[kb] - s.pos[ka]);
                let view = norm_y(cam.pos - s.pos[k]);
                let e1 = norm(cross(t_vec, view), v3(1.0, 0.0, 0.0));
                let e2 = cross(e1, t_vec);
                let ax = sc[kb].x - sc[ka].x;
                let ay = sc[kb].y - sc[ka].y;
                let al = mx((ax * ax + ay * ay).sqrt(), 1e-4);
                let par = v3(Kelp::code(s, 0, u), ax / al, ay / al);
                mid[k] = light(s.pos[k], view, sc[k].z);
                for j in 0..K {
                    let ang = j as f32 / K as f32 * TAU;
                    let nrm = e1 * ang.cos() + e2 * ang.sin();
                    ring[k * K + j] = Vtx {
                        s: cam.project(s.pos[k] + nrm * s.radius),
                        lum: mid[k] * (0.55 + 0.45 * mx(0.0, dot(nrm, view))),
                        p: par,
                    };
                }
            }
            for k in 0..n - 1 {
                if mx(sc[k].y, sc[k + 1].y) < -2.0 || mn(sc[k].y, sc[k + 1].y) > rows + 2.0 {
                    continue;
                }
                for j in 0..K {
                    let jb = (j + 1) % K;
                    buf.tri(&ring[k * K + j], &ring[(k + 1) * K + j], &ring[k * K + jb], mat::KELP, id);
                    buf.tri(&ring[k * K + jb], &ring[(k + 1) * K + j], &ring[(k + 1) * K + jb], mat::KELP, id);
                }
                let mut p0 = sc[k];
                let mut p1 = sc[k + 1];
                p0.z += 0.004;
                p1.z += 0.004;
                buf.thread(p0, p1, mat::KELP, id, mid[k] * 0.8, mid[k + 1] * 0.8, ring[k * K].p);
            }

            // a float is a swelling of the stem
            let bead_par = v3(Kelp::code(s, 2, 0.5), 0.0, 1.0);
            for (j, &at) in s.floats.iter().enumerate() {
                let (p, dir, _) = Kelp::along(s, at);
                let ps = cam.project(p);
                if ps.y < -4.0 || ps.y > rows + 4.0 {
                    continue;
                }
                pod(buf, p - dir * 0.05, p + dir * 0.05, 1.45 * s.radius, 0.3, bead_par, id + 1 + (j % 2) as u16);
            }

            // the leaves: small, close on one another, all round, their tips up; they come after the stem a little late
            for (j, leaf) in s.leaves.iter().enumerate() {
                let (p, dir, drift) = Kelp::along(s, leaf.at);
                let ps = cam.project(p);
                if ps.y < -4.0 || ps.y > rows + 4.0 {
                    continue;
                }
                let e = norm(cross(dir, v3(0.0, 0.0, 1.0)), v3(1.0, 0.0, 0.0));
                let f = cross(dir, e);
                let out = e * leaf.around.cos() + f * leaf.around.sin();
                let lag = drift * (-14.0 / mx(leaf.length, 0.05));
                let rise = norm_y(dir * leaf.off.cos() + out * leaf.off.sin() + v3(lag.x, 0.0, lag.z));
                let base = p + out * (0.7 * s.radius);
                let u = leaf.at / (s.pos.len() - 1) as f32;
                let tip = cam.project(base + rise * leaf.length);
                let from = cam.project(base);
                let dx = tip.x - from.x;
                let dy = tip.y - from.y;
                let dl = mx((dx * dx + dy * dy).sqrt(), 1e-4);
                pod(
                    buf,
                    base,
                    base + rise * leaf.length,
                    0.03,
                    0.4,
                    v3(Kelp::code(s, 1, u), dx / dl, dy / dl),
                    id + 3 + (j % 13) as u16,
                );
            }
        }
    }

    /// The character and colour of a cell of the kelp.
    pub fn cell(buf: &CellBuffer, c: usize, r: usize, laid: (i64, i64)) -> (u8, V3) {
        let i = r * buf.cols + c;
        let p = buf.par[i];
        let l = buf.lum[i];
        let part = ((p.x / 64.0) as i32).clamp(0, 2);
        let rest = p.x - 64.0 * part as f32;
        let band = ((rest / 8.0) as i32).clamp(0, 7);
        let in_band = rest - 8.0 * band as f32;
        let kind = ((in_band / 2.0) as i32).clamp(0, 3) as usize;
        let shade = band as f32 / 7.0;
        let e = buf.rim(c, r);
        let grain = 0.85 + 0.3 * hash01(laid.0 * 7 + 3, laid.1 * 13 + 1);
        match part {
            0 => {
                // the stem: darker and browner than what grows on it, strokes running along it
                let base = lerp3(Weed::tint(0.2, shade, kind), rgb(128.0, 122.0, 60.0), 0.6);
                if e.edge {
                    return (rim_glyph(e.gx, e.gy, true), base * ((0.4 + 0.45 * l) * grain));
                }
                (stroke_glyph(p.y, p.z), base * ((0.6 + 0.6 * l) * grain))
            }
            2 => {
                // a float: amber, round and bright
                let base = lerp3(Weed::tint(0.9, shade, kind), rgb(240.0, 196.0, 84.0), 0.75);
                if e.edge {
                    return (rim_glyph(e.gx, e.gy, true), base * (0.6 + 0.5 * l));
                }
                (if l > 0.55 { b'@' } else { b'0' }, base * mn(0.7 + 0.6 * l, 1.15))
            }
            _ => {
                // a leaf: drawn no heavier than the stem it is on
                let base = lerp3(Weed::tint(0.35 + 0.3 * shade, shade, kind), rgb(150.0, 160.0, 70.0), 0.25);
                if e.edge {
                    return (rim_glyph(e.gx, e.gy, true), base * ((0.5 + 0.55 * l) * grain));
                }
                let g = if l > 0.6 {
                    b'x'
                } else if l > 0.4 {
                    b'+'
                } else {
                    b'='
                };
                (g, base * ((0.6 + 0.8 * l) * grain))
            }
        }
    }
}
