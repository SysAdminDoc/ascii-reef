//! Port of parity/swift/Weed.swift: sea grass, flat blades that are chains
//! of points. They sway with the water, give way to whoever pushes through
//! them and ease back.

use crate::cellbuffer::{mat, rim_glyph, stroke_glyph, CellBuffer, Vtx, SHELL_RAMP};
use crate::core::*;
use crate::creature::Mover;
use crate::seabed::Seabed;

pub const NODES: usize = 10;

struct Blade {
    root: V3,
    link: f32,
    width: f32,
    /// 0 is the darkest green of the clump, 1 the lightest
    shade: f32,
    /// which grass it is: 0 green, 1 red, 2 blue-green, 3 olive
    kind: usize,
    ph1: f32,
    ph2: f32,
    f1: f32,
    f2: f32,
    /// which way its flat side faces at the root, and how far it turns on
    /// the way up
    face: f32,
    twist: f32,
    rest: [V3; NODES],
    pos: [V3; NODES],
    prev: [V3; NODES],
    bend: [V3; NODES],
}

pub struct Weed {
    blades: Vec<Blade>,
    /// which way the gusts of the pump go
    pub gust_way: f32,
    /// how far the water takes the blades, relative to a tank
    pub sway: f32,
}

impl Default for Weed {
    fn default() -> Self {
        Weed { blades: Vec::new(), gust_way: 1.0, sway: 1.0 }
    }
}

impl Weed {
    pub fn new() -> Weed {
        Weed::default()
    }

    /// A clump of blades growing from about one place on `sea`, fanning out
    /// a little. `height` is the shortest and the longest a blade gets.
    #[allow(clippy::too_many_arguments)]
    pub fn plant(
        &mut self,
        sea: &Seabed,
        x: f32,
        z: f32,
        count: usize,
        height: (f32, f32),
        spread: f32,
        drift: f32,
        kind: usize,
        rng: &mut Rng,
    ) {
        let n = NODES;
        for i in 0..count {
            let around = i as f32 * 2.39996 + rng.range(-0.3, 0.3);
            let out = spread * (0.2 + 0.8 * ((i as f32 + 0.5) / count as f32).sqrt());
            let rx = x + out * around.cos();
            let rz = z + 0.6 * out * around.sin();
            let root = v3(rx, sea.height(rx, rz) - 0.01, rz);
            let len = rng.range(height.0, height.1);
            let lean = rng.range(0.02, 0.16);
            let dir = norm_y(v3(lean * around.cos(), 1.0, 0.5 * lean * around.sin()));
            // the tips all hang over the way the water mostly goes
            let outward = norm_y(v3(drift, 0.0, 0.25 * around.sin()));
            let curl = rng.range(0.1, 0.3);
            let mut rest = [V3::ZERO; NODES];
            for (k, r) in rest.iter_mut().enumerate() {
                let u = k as f32 / (n - 1) as f32;
                // limp: it goes up in a slow S and its tip hangs over
                *r = root + dir * (len * u) + outward * (curl * len * u.powf(2.4) - 0.05 * len * (PI * u).sin())
                    - v3(0.0, 0.12 * curl * len * u * u * u, 0.0);
            }
            self.blades.push(Blade {
                root,
                link: len / (n - 1) as f32,
                width: rng.range(0.032, 0.044) * (0.75 + 0.35 * mn(len, 1.0)),
                shade: rng.uni(),
                kind,
                ph1: rng.range(0.0, TAU),
                ph2: rng.range(0.0, TAU),
                f1: rng.range(0.14, 0.32),
                f2: rng.range(0.1, 0.26),
                face: rng.range(0.0, TAU),
                twist: rng.range(-2.4, 2.4),
                rest,
                pos: rest,
                prev: rest,
                bend: [V3::ZERO; NODES],
            });
        }
    }

    pub fn step(&mut self, dt: f32, t: f32, movers: &[Mover], sea: &Seabed) {
        let n = NODES;
        let gust_way = self.gust_way;
        let drift: Vec<_> = movers.iter().map(|m| (m.pos(), m.vel())).collect();
        for b in self.blades.iter_mut() {
            let (root, link) = (b.root, b.link);
            let reach = link * (n - 1) as f32;
            for k in 1..n {
                let u = k as f32 / (n - 1) as f32;
                // the water goes to and fro across the whole tank, and the long blades show it most
                let s1 = (0.21 * t + root.x * 0.9 + root.z * 0.5 - 2.2 * u).sin();
                let s2 = (0.15 * t + root.x * 0.7 - 1.8 * u + 1.0).cos();
                let surge = v3(s1, 0.0, 0.4 * s2) * (0.15 * self.sway * reach * u.powf(1.6));
                let w1 = (t * b.f1 + b.ph1 - 3.2 * u).sin();
                let w2 = (t * b.f2 + b.ph2 - 2.8 * u).cos();
                let mut own = v3(w1, 0.0, 0.6 * w2) * (0.07 * self.sway * reach * u);
                // now and then the pump sends a gust through, from one end of the tank to the other
                let front = (t % 40.0) * 0.3 - 2.5 - root.x * gust_way;
                own.x += gust_way * 0.22 * self.sway * reach * u * u * (-front * front * 0.7).exp();
                let mut bend = b.bend[k] * (-dt / lerp(2.5, 5.0, u)).exp();
                let mut p = b.pos[k];
                for &(at, vel) in &drift {
                    let near = (-length_squared(p - at) / 0.08).exp();
                    bend += vel * (near * u * 0.7 * dt);
                }
                let target = b.rest[k] + surge + own + bend;
                let v = (p - b.prev[k]) * 0.8;
                b.prev[k] = p;
                p += v + (target - p) * lerp(0.05, 0.012, u);
                for m in movers {
                    if let Some(q) = m.push_out(p, 0.02) {
                        let moved = (q - p) * 0.6;
                        p += moved;
                        bend += moved;
                    }
                }
                let floor = sea.height(p.x, p.z) + 0.01;
                if p.y < floor {
                    bend.y += floor - p.y;
                    p.y = floor;
                }
                let bl = length(bend);
                if bl > 0.5 {
                    bend *= 0.5 / bl;
                }
                b.bend[k] = bend;
                b.pos[k] = p;
            }
            for k in 1..n {
                let d = b.pos[k] - b.pos[k - 1];
                b.pos[k] = b.pos[k - 1] + norm_y(d) * link;
            }
        }
    }

    /// The colour of a blade at `u` of the way up it: dark at the foot,
    /// light and yellowish at the tip.
    pub fn tint(u: f32, shade: f32, kind: usize) -> V3 {
        let tip = u * u;
        match kind {
            1 => lerp3(lerp3(rgb(190.0, 50.0, 76.0), rgb(232.0, 76.0, 92.0), shade), rgb(255.0, 170.0, 140.0), tip),
            2 => lerp3(lerp3(rgb(20.0, 150.0, 150.0), rgb(50.0, 196.0, 170.0), shade), rgb(160.0, 244.0, 214.0), tip),
            3 => lerp3(lerp3(rgb(120.0, 160.0, 56.0), rgb(170.0, 196.0, 70.0), shade), rgb(240.0, 246.0, 140.0), tip),
            _ => lerp3(lerp3(rgb(26.0, 160.0, 104.0), rgb(84.0, 206.0, 104.0), shade), rgb(210.0, 252.0, 140.0), tip),
        }
    }

    /// The box around the resting blades, including their widths.
    pub(crate) fn bounds(&self) -> (V3, V3) {
        let mut lo = V3::splat(f32::MAX);
        let mut hi = -lo;
        for b in &self.blades {
            let width = V3::splat(b.width);
            for &p in &b.rest {
                lo = mn3(lo, p - width);
                hi = mx3(hi, p + width);
            }
        }
        (lo, hi)
    }

    /// Draws the resting blades for the floor shadow or the swaying blades for the eye.
    pub fn draw(&self, buf: &mut CellBuffer, cam: &Camera, lamp: f32, rest: bool) {
        let n = NODES;
        let mut edge = [Vtx::default(); NODES * 3];
        let mut sc = [V3::ZERO; NODES];
        let mut cl = [0.0f32; NODES];
        for (a, b) in self.blades.iter().enumerate() {
            let id = 400 + a as u16;
            let pos = if rest { &b.rest } else { &b.pos };
            for k in 0..n {
                sc[k] = cam.project(pos[k]);
            }
            for k in 0..n {
                let u = k as f32 / (n - 1) as f32;
                let (ka, kb) = (k.saturating_sub(1), (k + 1).min(n - 1));
                let along = norm_y(pos[kb] - pos[ka]);
                let turn = b.face + b.twist * u;
                let flat = v3(turn.cos(), 0.0, turn.sin());
                let across = norm(cross(along, flat), v3(1.0, 0.0, 0.0));
                let nrm = cross(across, along);
                let (ax, ay) = (sc[kb].x - sc[ka].x, sc[kb].y - sc[ka].y);
                let al = mx((ax * ax + ay * ay).sqrt(), 1e-4);
                // widest a third of the way up, a point at the tip
                let w = b.width * (0.55 + 0.9 * u) * (1.0 - u.powf(3.0)) + 0.004;
                // more light the nearer the lamp, and on the side that is turned to the eye
                let facing = dot(nrm, norm_y(cam.pos - pos[k])).abs();
                let l =
                    (0.5 + 0.5 * smooth(0.0, lamp, pos[k].y)) * (0.7 + 0.3 * facing) * (0.6 + 0.4 * cam.fog(sc[k].z));
                cl[k] = l;
                // the half of the code a blade's colour is in: its shade, and red or green
                let code = u + 2.0 * b.kind as f32 + 8.0 * ((b.shade * 7.99) as i32) as f32;
                // a rib down its middle catches the light, and one half is turned a little away from it
                for (j, side) in [-1.0f32, 0.0, 1.0].into_iter().enumerate() {
                    let lum = if side == 0.0 {
                        1.0
                    } else if side < 0.0 {
                        0.72
                    } else {
                        0.5
                    };
                    edge[k * 3 + j] = Vtx {
                        s: cam.project(pos[k] + across * (w * side) + nrm * (0.3 * w * (1.0 - side.abs()))),
                        lum: l * lum,
                        p: v3(code, ax / al, ay / al),
                    };
                }
            }
            for k in 0..n - 1 {
                for j in 0..2 {
                    let (a, b, c, d) = (edge[k * 3 + j], edge[k * 3 + j + 1], edge[k * 3 + 3 + j], edge[k * 3 + 4 + j]);
                    buf.tri(&a, &c, &b, mat::WEED, id);
                    buf.tri(&b, &c, &d, mat::WEED, id);
                }
                // edge on, a blade is still there
                let (mut p0, mut p1) = (sc[k], sc[k + 1]);
                p0.z += 0.004;
                p1.z += 0.004;
                let par = (edge[k * 3].p + edge[k * 3 + 3].p) / 2.0;
                buf.thread(p0, p1, mat::WEED, id, cl[k] * 0.7, cl[k + 1] * 0.7, par);
            }
        }
    }

    /// The character and colour of a cell of a blade.
    pub fn cell(buf: &CellBuffer, c: usize, r: usize, laid: (i64, i64)) -> (u8, V3) {
        let i = r * buf.cols + c;
        let (p, l) = (buf.par[i], buf.lum[i]);
        let band = (p.x / 8.0) as i32;
        let rest = p.x - 8.0 * band as f32;
        let kind = ((rest / 2.0) as i32).min(3);
        let u = clamp01(rest - 2.0 * kind as f32);
        let base = Weed::tint(u, band as f32 / 7.0, kind.max(0) as usize);
        // drawn like the crab: an outline that follows its edges and a
        // filling that is heavier where it is lit, every cell a shade of its own
        let e = buf.rim(c, r);
        let grain = 0.8 + 0.4 * hash01(laid.0 * 7 + 3, laid.1 * 13 + 1);
        if e.edge {
            let g = if e.gx.abs() + e.gy.abs() < 0.5 { stroke_glyph(p.y, p.z) } else { rim_glyph(e.gx, e.gy, true) };
            return (g, base * ((0.55 + 0.6 * l) * grain));
        }
        let ramp = SHELL_RAMP;
        let k = ((l.powf(0.85) * ramp.len() as f32) as usize).min(ramp.len() - 1);
        (ramp[k], base * ((0.6 + 0.9 * l) * grain))
    }
}
