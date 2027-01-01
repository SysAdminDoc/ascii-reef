//! Port of parity/swift/Clam.swift: a giant clam. Two fluted valves hinged
//! at the bottom, open at the top, and the bright mantle that fills the gap
//! between them. It shuts when something comes close, and opens again slowly.

use crate::cellbuffer::{mat, CellBuffer, Vtx, SHELL_RAMP};
use crate::core::*;

pub const OID: u16 = 60;
const FANS: usize = 41;
const RAYS: usize = 12;
const ACROSS: usize = 6;
/// how many flutes a valve has, as waves per radian of its fan
const FLUTES: f32 = TAU / 0.45;
/// half the angle its fan opens to
const FAN: f32 = 0.8;

pub struct Clam {
    pub at: V3,
    pub reach: f32,
    size: f32,
    hinge: V3,
    lean: V3,
    face: V3,
    /// half the angle between the valves
    gape: f32,
    shut_left: f32,
    next_shut: f32,
    valves: [Vec<V3>; 2],
    mantle: Vec<V3>,
    /// The open shell used for the room and the floor's shadow.
    rest_valves: [Vec<V3>; 2],
    rest_mantle: Vec<V3>,
}

/// where along its fan the `i`th of the fan's lines runs
fn fan_angle(i: usize) -> f32 {
    (i as f32 / (FANS - 1) as f32 * 2.0 - 1.0) * FAN
}

impl Clam {
    /// `heading` turns its hinge about the vertical; `size` is how high it stands.
    pub fn new(foot: V3, heading: f32, size: f32, rng: &mut Rng) -> Clam {
        // it sits tipped towards the glass, so its open side shows
        let front = v3(heading.sin(), 0.0, heading.cos());
        let tip: f32 = 0.2;
        let mut clam = Clam {
            at: v3(foot.x, foot.y - 0.1 * size, foot.z),
            reach: 0.72 * size,
            size,
            hinge: v3(heading.cos(), 0.0, -heading.sin()),
            lean: v3(0.0, 1.0, 0.0) * tip.cos() + front * tip.sin(),
            face: front * tip.cos() - v3(0.0, 1.0, 0.0) * tip.sin(),
            gape: 0.46,
            shut_left: 0.0,
            next_shut: rng.range(20.0, 50.0),
            valves: [Vec::new(), Vec::new()],
            mantle: Vec::new(),
            rest_valves: [Vec::new(), Vec::new()],
            rest_mantle: Vec::new(),
        };
        clam.shape(0.0);
        clam.rest_valves = clam.valves.clone();
        clam.rest_mantle = clam.mantle.clone();
        clam
    }

    pub fn gape(&self) -> f32 {
        self.gape
    }

    /// True in the moment it shuts: the water it squeezes out takes some air with it.
    pub fn step(&mut self, dt: f32, t: f32, near: &[V3], rng: &mut Rng) -> bool {
        let mut snapped = false;
        self.next_shut -= dt;
        let mouth = self.mouth();
        let close = near.iter().any(|q| length(*q - mouth) < 0.5 * self.size + 0.3);
        if self.shut_left <= 0.0 && self.gape > 0.38 && (close || self.next_shut <= 0.0) {
            self.shut_left = rng.range(2.5, 4.5);
            self.next_shut = rng.range(50.0, 110.0);
            snapped = true;
        }
        self.shut_left -= dt;
        if close {
            self.shut_left = mx(self.shut_left, 0.6);
        }
        let want: f32 = if self.shut_left > 0.0 { 0.05 } else { 0.46 + 0.025 * (t * 0.5).sin() };
        self.gape += (want - self.gape) * mn(1.0, dt * if want < self.gape { 14.0 } else { 0.45 });
        self.shape(t);
        snapped
    }

    /// The box around the open shell.
    pub fn bounds(&self) -> (V3, V3) {
        let mut lo = V3::splat(f32::MAX);
        let mut hi = -lo;
        for &p in self.rest_valves.iter().flatten().chain(&self.rest_mantle) {
            lo = mn3(lo, p);
            hi = mx3(hi, p);
        }
        (lo, hi)
    }

    /// Where the mantle is, for letting air out of.
    pub fn mouth(&self) -> V3 {
        self.at + self.lean * (0.8 * self.size)
    }

    fn shape(&mut self, t: f32) {
        let (a_n, t_n, m_n) = (FANS, RAYS, ACROSS);
        for (v, side) in [1.0f32, -1.0].into_iter().enumerate() {
            let up = self.lean * self.gape.cos() + self.face * (side * self.gape.sin());
            let out = self.face * (side * self.gape.cos()) - self.lean * self.gape.sin();
            let mut pts = vec![V3::ZERO; a_n * t_n];
            for i in 0..a_n {
                let a = fan_angle(i);
                let dir = up * a.cos() + self.hinge * a.sin();
                let flute = (FLUTES * a).cos();
                let len = self.size * (0.8 + 0.2 * a.cos()) * (1.0 + 0.1 * flute);
                for j in 0..t_n {
                    let u = j as f32 / (t_n - 1) as f32;
                    let bulge = 0.24 * (PI * u.powf(0.8)).sin().powf(0.8) * (0.6 + 0.4 * a.cos()) + 0.09 * u * flute;
                    pts[i * t_n + j] = self.at + dir * (u * len) + out * (bulge * self.size);
                }
            }
            self.valves[v] = pts;
        }
        // the mantle spans the gap from lip to lip, a little way down inside, and its edge ripples
        let mut mantle = vec![V3::ZERO; a_n * m_n];
        for i in 0..a_n {
            let a = fan_angle(i);
            // it reaches up to the lips where a flute comes down, and stays below where one stands up
            let down = lerp(1.0, 2.4, 0.5 + 0.5 * (FLUTES * a).cos()) as usize;
            let edge_a = self.valves[0][i * t_n + t_n - down];
            let edge_b = self.valves[1][i * t_n + t_n - down];
            for k in 0..m_n {
                let w = k as f32 / (m_n - 1) as f32;
                let rim = lerp3(edge_a, edge_b, w);
                let sag = (PI * w).sin() * (0.02 + 0.012 * (a * 9.0 + t * 1.3 + w * 4.0).sin()) * self.size;
                mantle[i * m_n + k] = rim - self.lean * sag;
            }
        }
        self.mantle = mantle;
    }

    pub fn draw(&self, buf: &mut CellBuffer, cam: &Camera, rest: bool, light: &dyn Fn(V3) -> f32) {
        let (a_n, t_n, m_n) = (FANS, RAYS, ACROSS);
        let foot = cam.project(self.at);
        let side_light = side_light();
        let valves = if rest { &self.rest_valves } else { &self.valves };
        let mantle = if rest { &self.rest_mantle } else { &self.mantle };
        for (v, pts) in valves.iter().enumerate() {
            let mut vs = vec![Vtx::default(); a_n * t_n];
            let centre = self.at + self.lean * (0.5 * self.size);
            for i in 0..a_n {
                let a = fan_angle(i);
                let crest = 0.5 + 0.5 * (FLUTES * a).cos();
                // the flutes run from the hinge to the lip: that is the way its strokes go
                let lip = cam.project(pts[i * t_n + t_n - 1]);
                let (rx, ry) = (lip.x - foot.x, lip.y - foot.y);
                let rl = mx((rx * rx + ry * ry).sqrt(), 1e-4);
                for j in 0..t_n {
                    let k = i * t_n + j;
                    let (ia, ib) = (i.saturating_sub(1), (i + 1).min(a_n - 1));
                    let (ja, jb) = (j.saturating_sub(1), (j + 1).min(t_n - 1));
                    let mut n =
                        norm_y(cross(pts[ib * t_n + j] - pts[ia * t_n + j], pts[i * t_n + jb] - pts[i * t_n + ja]));
                    if dot(n, pts[k] - centre) < 0.0 {
                        n = -n;
                    }
                    let inside = dot(n, cam.pos - pts[k]) < 0.0;
                    let mut l = 0.42 + 0.45 * mx(0.0, dot(n, side_light)) + 0.2 * mx(0.0, n.y);
                    l *= 0.7 + 0.3 * crest;
                    l *= 0.9 + 0.5 * light(pts[k]) * mx(n.y, 0.0);
                    if inside {
                        l = 0.3 + 0.25 * crest;
                    }
                    let s = cam.project(pts[k]);
                    vs[k] = Vtx {
                        s,
                        lum: mn(l, 1.0) * (0.6 + 0.4 * cam.fog(s.z)),
                        p: v3(if inside { 1.5 } else { crest }, rx / rl, ry / rl),
                    };
                }
            }
            let id = OID + v as u16;
            for i in 0..a_n - 1 {
                for j in 0..t_n - 1 {
                    let (a, b) = (vs[i * t_n + j], vs[(i + 1) * t_n + j]);
                    let (c, d) = (vs[i * t_n + j + 1], vs[(i + 1) * t_n + j + 1]);
                    buf.tri(&a, &b, &c, mat::CLAM, id);
                    buf.tri(&c, &b, &d, mat::CLAM, id);
                }
            }
        }
        let mut ws = vec![Vtx::default(); a_n * m_n];
        for i in 0..a_n {
            for k in 0..m_n {
                let p = mantle[i * m_n + k];
                let s = cam.project(p);
                let w = k as f32 / (m_n - 1) as f32;
                // brightest along its two edges
                let l = (0.55 + 0.45 * (2.0 * w - 1.0).abs()) * (0.75 + 0.35 * light(p));
                ws[i * m_n + k] = Vtx {
                    s,
                    lum: mn(l, 1.0) * (0.6 + 0.4 * cam.fog(s.z)),
                    p: v3(2.0 + w, i as f32 / (a_n - 1) as f32, 0.0),
                };
            }
        }
        for i in 0..a_n - 1 {
            for k in 0..m_n - 1 {
                let (a, b) = (ws[i * m_n + k], ws[(i + 1) * m_n + k]);
                let (c, d) = (ws[i * m_n + k + 1], ws[(i + 1) * m_n + k + 1]);
                buf.tri(&a, &b, &c, mat::CLAM, OID + 2);
                buf.tri(&c, &b, &d, mat::CLAM, OID + 2);
            }
        }
    }

    /// The character and colour of a cell of the clam, drawn like the crab's
    /// shell: a filling that is heavier where it is lit, an outline at its
    /// sides, every cell a shade of its own.
    pub fn cell(buf: &CellBuffer, c: usize, r: usize, laid: (i64, i64), t: f32) -> (u8, V3) {
        let i = r * buf.cols + c;
        let (p, l) = (buf.par[i], buf.lum[i]);
        let grain = 0.8 + 0.4 * hash01(laid.0 * 7 + 3, laid.1 * 13 + 1);
        let ramp = SHELL_RAMP;
        let fill = |v: f32| -> u8 {
            let k = ((v.powf(0.85) * ramp.len() as f32) as i64).max(0).min(ramp.len() as i64 - 1);
            ramp[k as usize]
        };
        if p.x >= 2.0 {
            // the mantle: sea-green with blue spots along it and a pale edge
            let (w, along) = (p.x - 2.0, p.y * 40.0);
            let spots = vnoise(along * 1.7 + t * 0.15, w * 5.0 + 3.0);
            let mut tint = lerp3(rgb(24.0, 214.0, 190.0), rgb(70.0, 120.0, 255.0), smooth(0.4, 0.7, spots));
            let lip = smooth(0.3, 0.48, (w - 0.5).abs());
            tint = lerp3(tint, rgb(200.0, 255.0, 180.0), lip);
            return (fill(0.35 + 0.5 * spots + 0.3 * lip), tint * ((0.6 + 0.5 * l) * grain));
        }
        if p.x > 1.2 {
            // the inside of a valve, behind the mantle
            return (fill(0.5 * l), rgb(226.0, 214.0, 236.0) * ((0.3 + 0.6 * l) * grain));
        }
        // pale on the crests of the flutes, brown and dark down between them
        let crest = smooth(0.1, 0.85, p.x);
        let base = lerp3(rgb(150.0, 96.0, 70.0), rgb(255.0, 238.0, 206.0), crest);
        let v = l * (0.35 + 0.65 * crest);
        let e = buf.rim(c, r);
        if e.edge && e.gx.abs() > e.gy.abs() {
            return (if e.gx > 0.0 { b'(' } else { b')' }, base * ((0.45 + 0.6 * v) * grain));
        }
        (fill(v), base * ((0.4 + 0.75 * v) * grain))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snap_keeps_the_open_shell_for_the_room_and_floor_shadow() {
        let mut rng = Rng::new(5);
        let mut clam = Clam::new(V3::ZERO, 0.45, 0.33, &mut rng);
        let bounds = clam.bounds();
        let mouth = clam.mouth();
        assert!(clam.step(0.1, 0.1, &[mouth], &mut rng));
        assert_ne!(clam.valves, clam.rest_valves);
        assert_eq!(clam.bounds(), bounds);
    }
}
