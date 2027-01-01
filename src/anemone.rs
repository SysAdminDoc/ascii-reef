//! Port of parity/swift/Anemone.swift.

use crate::cellbuffer::{mat, CellBuffer, Vtx};
use crate::core::*;
use crate::creature::Mover;
use crate::seabed::Seabed;

pub const NODES: usize = 12;
pub const RAMP: &[u8] = b".:;io08";
pub const TIP_TINT: V3 = rgb(218.0, 236.0, 255.0);
pub const DIM_TINT: V3 = rgb(112.0, 100.0, 150.0);

#[derive(Clone, Debug)]
pub struct Arm {
    pub root: V3,
    pub link: f32,
    pub rad: f32,
    pub bright: f32,
    pub ph1: f32,
    pub ph2: f32,
    pub f1: f32,
    pub f2: f32,
    pub rest: [V3; NODES],
    pub pos: [V3; NODES],
    pub prev: [V3; NODES],
    /// how far whoever passed has bent each point away from where it rests: it
    /// eases off over a few seconds, it does not spring back
    pub bend: [V3; NODES],
}

/// A sea anemone: arms are chains of points that sway in the surge, make
/// room for the fish and the crab and then ease back to where they grew.
pub struct Anemone {
    pub arms: Vec<Arm>,
    pub rx: f32,
    pub rz: f32,
}

impl Anemone {
    pub fn new(sea: &Seabed, count: usize, rng: &mut Rng) -> Anemone {
        let (rx, rz) = (sea.rx, sea.rz);
        let n = NODES;
        let mut arms = Vec::with_capacity(count);
        for i in 0..count {
            let lon = i as f32 * 2.39996 + rng.range(-0.25, 0.25);
            let lat = 0.06 + 1.12 * ((i as f32 + 0.5) / count as f32).sqrt() + rng.range(-0.05, 0.05);
            let (root_x, root_z) = (rx * lat.sin() * lon.cos(), rz * lat.sin() * lon.sin());
            let root = v3(root_x, sea.height(root_x, root_z), root_z);
            let tilt = lat * 0.5;
            let dir = norm_y(v3(tilt.sin() * lon.cos() * 1.15, tilt.cos(), tilt.sin() * lon.sin()));
            let outward = norm(v3(lon.cos(), 0.0, lon.sin()), v3(1.0, 0.0, 0.0));
            let len = rng.range(0.72, 1.18);
            let curl = rng.range(-0.1, 0.3);
            let mut rest = [V3::ZERO; NODES];
            for (k, r) in rest.iter_mut().enumerate() {
                let u = k as f32 / (n - 1) as f32;
                *r = root + dir * (len * u) + outward * (curl * len * u * u)
                    - v3(0.0, 0.2 * curl.abs() * len * u * u, 0.0);
            }
            let rad = rng.range(0.06, 0.085);
            let bright = rng.range(0.78, 1.0);
            let ph1 = rng.range(0.0, TAU);
            let ph2 = rng.range(0.0, TAU);
            let f1 = rng.range(0.5, 1.1);
            let f2 = rng.range(0.4, 0.9);
            arms.push(Arm {
                root,
                link: len / (n - 1) as f32,
                rad,
                bright,
                ph1,
                ph2,
                f1,
                f2,
                rest,
                pos: rest,
                prev: rest,
                bend: [V3::ZERO; NODES],
            });
        }
        Anemone { arms, rx, rz }
    }

    pub fn step(&mut self, dt: f32, t: f32, movers: &[Mover], sea: &Seabed) {
        let n = NODES;
        // where each is and how it goes, asked once for all the arms
        let drift: Vec<(V3, V3)> = movers.iter().map(|m| (m.pos(), m.vel())).collect();
        for arm in self.arms.iter_mut() {
            let root = arm.root;
            let link = arm.link;
            let rad = arm.rad;
            let (ph1, ph2) = (arm.ph1, arm.ph2);
            let (f1, f2) = (arm.f1, arm.f2);
            for k in 1..n {
                let u = k as f32 / (n - 1) as f32;
                // the surge: a slow wave that crosses the whole animal
                let s1 = (0.55 * t + root.x * 1.3 + root.z * 0.7 - 1.6 * u).sin();
                let s2 = (0.43 * t + root.x * 0.9 - 1.3 * u + 1.0).cos();
                let surge = v3(s1, 0.15 * s2, 0.6 * s2) * (0.17 * u.powf(1.3));
                // and each arm feels about on its own
                let w1 = (t * f1 + ph1 - 2.2 * u).sin();
                let w2 = (t * f2 + ph2 - 2.0 * u).cos();
                let own = v3(w1, 0.3 * w1 * w2, w2) * (0.055 * u);
                // Soft arms in water: once bent they drift back slowly and
                // do not swing past where they rest. The bend fades on its
                // own; the arm only follows it.
                let mut bend = arm.bend[k] * (-dt / lerp(0.7, 1.1, u)).exp();
                let mut p = arm.pos[k];
                // water dragged along by whoever is passing
                for &(at, vel) in &drift {
                    let near = (-length_squared(p - at) / 0.2).exp();
                    bend += vel * (near * u * 0.8 * dt);
                }
                let target = arm.rest[k] + surge + own + bend;

                // two decays, how it follows and how it loses speed, and no swing at any step
                let follow = (-dt / lerp(0.15, 0.45, u)).exp();
                let coast = (-dt / 0.05).exp();
                let v = (p - arm.prev[k]) * (follow * coast);
                arm.prev[k] = p;
                p += v + (target - p) * ((1.0 - follow) * (1.0 - coast));
                for m in movers {
                    if let Some(q) = m.push_out(p, rad) {
                        // pushed aside, and it stays aside for a while
                        let moved = (q - p) * 0.6;
                        p += moved;
                        bend += moved;
                    }
                }
                // pressed down, it lies on the sand, not in it
                let floor = sea.height(p.x, p.z) + rad;
                if p.y < floor {
                    bend.y += floor - p.y;
                    p.y = floor;
                }
                let bl = length(bend);
                if bl > 0.9 {
                    bend *= 0.9 / bl;
                }
                arm.bend[k] = bend;
                arm.pos[k] = p;
            }
            // links keep their length
            for k in 1..n {
                let d = arm.pos[k] - arm.pos[k - 1];
                arm.pos[k] = arm.pos[k - 1] + norm_y(d) * link;
            }
        }
    }

    /// `rest`: every arm where it rests, as the light the floor keeps sees it.
    pub fn draw(&self, buf: &mut CellBuffer, cam: &Camera, rest: bool) {
        let n = NODES;
        const K: usize = 8;
        let mut ring = [Vtx::default(); (NODES + 1) * K];
        let mut sc = [V3::ZERO; NODES];
        let mut cl = [0f32; NODES];
        let side = side_light();

        for (a, arm) in self.arms.iter().enumerate() {
            let id = (100 + a) as u16;
            let pos = if rest { &arm.rest } else { &arm.pos };
            for k in 0..n {
                sc[k] = cam.project(pos[k]);
            }

            let mut tip_dir = v3(0.0, 1.0, 0.0);
            let mut tip_axis = v3(0.0, 0.0, 0.0);
            for k in 0..n {
                let u = k as f32 / (n - 1) as f32;
                let ka = k.saturating_sub(1);
                let kb = (k + 1).min(n - 1);
                let t = norm_y(pos[kb] - pos[ka]);
                let view = norm_y(cam.pos - pos[k]);
                let e1 = norm(cross(t, view), v3(1.0, 0.0, 0.0));
                let e2 = cross(e1, t);
                // which way the arm runs on the grid, for its outline
                let ax = sc[kb].x - sc[ka].x;
                let ay = sc[kb].y - sc[ka].y;
                let al = mx((ax * ax + ay * ay).sqrt(), 1e-4);
                let axis = v3(u, ax / al, ay / al);

                let bulb = 0.2 * (-((u - 0.9) / 0.09).powf(2.0)).exp();
                let r = arm.rad * (1.0 - 0.28 * u + bulb);
                let along = 0.08 + 0.92 * smooth(0.02, 0.72, u);
                let f = arm_fog(sc[k].z);
                cl[k] = along * arm.bright * f * 0.9;
                for j in 0..K {
                    let ang = j as f32 / K as f32 * TAU;
                    let nrm = e1 * ang.cos() + e2 * ang.sin();
                    let shade = 0.5 + 0.62 * mx(0.0, dot(nrm, side));
                    ring[k * K + j] =
                        Vtx { s: cam.project(pos[k] + nrm * r), lum: mn(along * shade * arm.bright * f, 1.0), p: axis };
                }
                if k == n - 1 {
                    tip_dir = t;
                    tip_axis = axis;
                    // one more, smaller ring to round the tip off
                    for j in 0..K {
                        let ang = j as f32 / K as f32 * TAU;
                        let nrm = e1 * ang.cos() + e2 * ang.sin();
                        ring[n * K + j] = Vtx {
                            s: cam.project(pos[k] + t * (r * 0.7) + nrm * (r * 0.72)),
                            lum: arm.bright * f * 0.9,
                            p: axis,
                        };
                    }
                }
            }

            for k in 0..n {
                for j in 0..K {
                    let jb = (j + 1) % K;
                    let v0 = ring[k * K + j];
                    let v1 = ring[(k + 1) * K + j];
                    let v2 = ring[k * K + jb];
                    let v3_ = ring[(k + 1) * K + jb];
                    buf.tri(&v0, &v1, &v2, mat::ARM, id);
                    buf.tri(&v2, &v1, &v3_, mat::ARM, id);
                }
            }
            let last = n - 1;
            let r_tip = arm.rad * 0.92;
            let apex_s = cam.project(pos[last] + tip_dir * (r_tip * 1.15));
            let apex = Vtx { s: apex_s, lum: arm.bright * arm_fog(apex_s.z), p: tip_axis };
            for j in 0..K {
                buf.tri(&ring[n * K + j], &apex, &ring[n * K + (j + 1) % K], mat::ARM, id);
            }

            // the centre line, a hair behind the surface
            for k in 0..(n - 1) {
                let ax = sc[k + 1].x - sc[k].x;
                let ay = sc[k + 1].y - sc[k].y;
                let al = mx((ax * ax + ay * ay).sqrt(), 1e-4);
                let mut p0 = sc[k];
                let mut p1 = sc[k + 1];
                p0.z += 0.01;
                p1.z += 0.01;
                buf.thread(p0, p1, mat::ARM, id, cl[k], cl[k + 1], v3(k as f32 / (n - 1) as f32, ax / al, ay / al));
            }
        }
    }
}
