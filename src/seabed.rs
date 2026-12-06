//! Port of upstream 1.1.0's Seabed.swift: the floor of the reef, dunes and a
//! rise with the low body of the anemone on top of it. Everything stands on
//! it and it hides what is behind its crests.

use crate::core::*;

const CELL: f32 = 0.06;
const X0: f32 = -12.0;
const Z0: f32 = -12.0;

/// A hollow something dug, with the sand it pushed aside heaped around it.
#[derive(Clone, Copy, Debug)]
struct Dent {
    x: f32,
    z: f32,
    r: f32,
    depth: f32,
}

pub struct Seabed {
    nx: usize,
    nz: usize,
    grid: Vec<f32>,
    pub rx: f32,
    pub rz: f32,
    /// plain sand, no anemone
    pub bare: bool,
    dents: Vec<Dent>,
    /// x0, x1, z0, z1 of where the dents are
    dug: (f32, f32, f32, f32),
}

impl Seabed {
    pub fn new(rx: f32, rz: f32, seed: u64, bare: bool) -> Seabed {
        let nx = (24.0 / CELL) as usize + 1;
        let nz = (17.4 / CELL) as usize + 1;
        let mut s =
            Seabed { nx, nz, grid: vec![0.0; nx * nz], rx, rz, bare, dents: Vec::new(), dug: (0.0, 0.0, 0.0, 0.0) };
        let ox = (seed % 977) as f32 * 0.37;
        let oz = (seed % 613) as f32 * 0.41;
        let near: f32 = if seed & 1 == 0 { 1.0 } else { -1.0 };
        for j in 0..nz {
            let z = Z0 + j as f32 * CELL;
            // one dune close to the eye, off to a side
            let front = 0.24 * (-((z - 3.1) / 0.9).powf(2.0)).exp();
            for i in 0..nx {
                let x = X0 + i as f32 * CELL;
                let e = s.spread(x, z);
                let dunes = 0.2 * (vnoise(x * 0.33 + ox, z * 0.26 + oz) - 0.5)
                    + 0.16 * (vnoise(x * 0.85 + oz, z * 0.7 + ox) - 0.5)
                    + 0.04 * (vnoise(x * 2.1 + ox, z * 1.7 + oz) - 0.5);
                let rise = if bare { 0.0 } else { 0.14 * (-e * e / 5.0).exp() };
                // level ground where the anemone stands
                s.grid[j * nx + i] = dunes * (0.25 + 0.75 * smooth(1.05, 1.9, e))
                    + rise
                    + if bare { 0.0 } else { front * smooth(0.1, 0.9, near * x) + body(e) };
            }
        }
        s
    }

    /// 1 on the edge of the anemone's body, less inside it.
    #[inline(always)]
    pub fn spread(&self, x: f32, z: f32) -> f32 {
        let (ex, ez) = (x / self.rx, z / self.rz);
        (ex * ex + ez * ez).sqrt()
    }

    pub fn height(&self, x: f32, z: f32) -> f32 {
        let fx = clampf((x - X0) / CELL, 0.0, (self.nx - 1) as f32 - 0.001);
        let fz = clampf((z - Z0) / CELL, 0.0, (self.nz - 1) as f32 - 0.001);
        let (i, j) = (fx as usize, fz as usize);
        let (u, v) = (fx - i as f32, fz - j as f32);
        let k = j * self.nx + i;
        let g = &self.grid;
        let mut h = lerp(lerp(g[k], g[k + 1], u), lerp(g[k + self.nx], g[k + self.nx + 1], u), v);
        let (x0, x1, z0, z1) = self.dug;
        if x > x0 && x < x1 && z > z0 && z < z1 {
            for d in &self.dents {
                let (dx, dz) = (x - d.x, z - d.z);
                let q = (dx * dx + dz * dz) / (d.r * d.r);
                if q < 5.0 {
                    let rim = q.sqrt() - 1.3;
                    h += d.depth * (0.45 * (-6.0 * rim * rim).exp() - (-1.5 * q).exp());
                }
            }
        }
        h
    }

    /// Something pokes into the sand here.
    pub fn press(&mut self, x: f32, z: f32, radius: f32, depth: f32) {
        let half = radius * 0.5;
        if let Some(d) = self.dents.iter_mut().find(|d| (d.x - x).abs() < half && (d.z - z).abs() < half) {
            d.depth = mn(d.depth + depth * 0.6, depth * 2.5);
        } else {
            if self.dents.len() >= 24 {
                self.dents.remove(0);
            }
            self.dents.push(Dent { x, z, r: radius, depth });
        }
        self.fence();
    }

    /// Loose sand slumps back into what was dug.
    pub fn relax(&mut self, dt: f32) {
        if self.dents.is_empty() {
            return;
        }
        for d in self.dents.iter_mut() {
            d.depth *= 1.0 - dt / 30.0;
        }
        if self.dents.iter().any(|d| d.depth < 0.002) {
            self.dents.retain(|d| d.depth >= 0.002);
            self.fence();
        }
    }

    fn fence(&mut self) {
        self.dug = (0.0, 0.0, 0.0, 0.0);
        let Some(first) = self.dents.first() else { return };
        let mut dug = (first.x, first.x, first.z, first.z);
        for d in &self.dents {
            dug = (
                mn(dug.0, d.x - 2.3 * d.r),
                mx(dug.1, d.x + 2.3 * d.r),
                mn(dug.2, d.z - 2.3 * d.r),
                mx(dug.3, d.z + 2.3 * d.r),
            );
        }
        self.dug = dug;
    }

    /// How steeply it rises to the right and towards the eye.
    pub fn slope(&self, x: f32, z: f32) -> (f32, f32) {
        let d = CELL;
        (
            (self.height(x + d, z) - self.height(x - d, z)) / (2.0 * d),
            (self.height(x, z + d) - self.height(x, z - d)) / (2.0 * d),
        )
    }
}

fn body(e: f32) -> f32 {
    (0.03 + 0.14 * mx(1.0 - e * e, 0.0).sqrt()) * smooth(1.12, 0.92, e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dent_is_dug_and_fills_in_again() {
        let mut s = Seabed::new(1.0, 0.7, 7, false);
        let (x, z) = (1.8, -0.6);
        let before = s.height(x, z);
        s.press(x, z, 0.055, 0.014);
        assert!(s.height(x, z) < before - 0.005);
        for _ in 0..(60 * 400) {
            s.relax(1.0 / 60.0);
        }
        assert!(s.dents.is_empty());
        assert_eq!(s.height(x, z), before);
    }

    #[test]
    fn bare_sand_has_no_rise() {
        let (a, b) = (Seabed::new(1.0, 0.7, 4, false), Seabed::new(1.0, 0.7, 4, true));
        assert!(a.height(0.0, 0.0) > b.height(0.0, 0.0) + 0.2);
        // far from the anemone the dunes are the same
        assert!((a.height(-8.0, -9.0) - b.height(-8.0, -9.0)).abs() < 1e-6);
    }
}
