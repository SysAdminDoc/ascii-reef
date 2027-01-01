//! Port of parity/swift/Seabed.swift: the floor of a scene, as heights over
//! a grid. Everything stands on it and it hides what is behind its crests.

use std::cell::{Cell, RefCell};

use crate::core::*;

/// A hollow something dug, with the sand it pushed aside heaped around it.
#[derive(Clone, Copy, Debug)]
struct Dent {
    x: f32,
    z: f32,
    r: f32,
    depth: f32,
}

pub struct Seabed {
    cell: f32,
    x0: f32,
    z0: f32,
    nx: usize,
    nz: usize,
    grid: Vec<f32>,
    /// which stone lies at each place of the grid, 0 where it is sand; empty when there are none
    stones: Vec<u8>,
    pub rx: f32,
    pub rz: f32,
    /// plain sand, no anemone
    pub bare: bool,
    /// What is dug into it changes while the place and the room share it.
    dents: RefCell<Vec<Dent>>,
    /// x0, x1, z0, z1 of where the dents are
    dug: Cell<(f32, f32, f32, f32)>,
}

impl Seabed {
    /// The reef: dunes and a rise with the low body of the anemone on top of
    /// it. `bare`: no anemone.
    pub fn new(rx: f32, rz: f32, seed: u64, bare: bool) -> Seabed {
        let cell: f32 = 0.06;
        let (x0, z0): (f32, f32) = (-12.0, -12.0);
        let nx = (24.0 / cell) as usize + 1;
        let nz = (17.4 / cell) as usize + 1;
        let mut s = Seabed {
            cell,
            x0,
            z0,
            nx,
            nz,
            grid: vec![0.0; nx * nz],
            stones: Vec::new(),
            rx,
            rz,
            bare,
            dents: RefCell::default(),
            dug: Cell::default(),
        };
        let ox = (seed % 977) as f32 * 0.37;
        let oz = (seed % 613) as f32 * 0.41;
        let near: f32 = if seed & 1 == 0 { 1.0 } else { -1.0 };
        for j in 0..nz {
            let z = z0 + j as f32 * cell;
            // one dune close to the eye, off to a side
            let front = 0.24 * (-((z - 3.1) / 0.9).powf(2.0)).exp();
            for i in 0..nx {
                let x = x0 + i as f32 * cell;
                let e = (x * x / (rx * rx) + z * z / (rz * rz)).sqrt();
                let dunes = 0.2 * (vnoise(x * 0.33 + ox, z * 0.26 + oz) - 0.5)
                    + 0.16 * (vnoise(x * 0.85 + oz, z * 0.7 + ox) - 0.5)
                    + 0.04 * (vnoise(x * 2.1 + ox, z * 1.7 + oz) - 0.5);
                let rise = if bare { 0.0 } else { 0.14 * (-e * e / 5.0).exp() };
                // level ground where the anemone stands
                let calm = if bare { 1.0 } else { 0.25 + 0.75 * smooth(1.05, 1.9, e) };
                s.grid[j * nx + i] =
                    dunes * calm + rise + front * smooth(0.1, 0.9, near * x) + if bare { 0.0 } else { body(e) };
            }
        }
        s
    }

    /// Any floor over x in `xs` and z in `zs`: `shape` gives its height at a
    /// place and which stone lies there, 0 for none.
    pub fn shaped(xs: (f32, f32), zs: (f32, f32), cell: f32, shape: impl Fn(f32, f32) -> (f32, u8)) -> Seabed {
        let nx = ((xs.1 - xs.0) / cell) as usize + 2;
        let nz = ((zs.1 - zs.0) / cell) as usize + 2;
        let mut s = Seabed {
            cell,
            x0: xs.0,
            z0: zs.0,
            nx,
            nz,
            grid: vec![0.0; nx * nz],
            stones: vec![0; nx * nz],
            rx: 0.0,
            rz: 0.0,
            bare: true,
            dents: RefCell::default(),
            dug: Cell::default(),
        };
        for j in 0..nz {
            for i in 0..nx {
                let (h, stone) = shape(s.x0 + i as f32 * cell, s.z0 + j as f32 * cell);
                s.grid[j * nx + i] = h;
                s.stones[j * nx + i] = stone;
            }
        }
        s
    }

    /// The stone at a place, 0 where the floor is loose.
    pub fn stone(&self, x: f32, z: f32) -> u8 {
        if self.stones.is_empty() {
            return 0;
        }
        let i = clampf((x - self.x0) / self.cell + 0.5, 0.0, (self.nx - 1) as f32) as usize;
        let j = clampf((z - self.z0) / self.cell + 0.5, 0.0, (self.nz - 1) as f32) as usize;
        self.stones[j * self.nx + i]
    }

    /// 1 on the edge of the anemone's body, less inside it.
    #[inline(always)]
    pub fn spread(&self, x: f32, z: f32) -> f32 {
        if self.rx <= 0.0 || self.bare {
            return f32::MAX;
        }
        let (ex, ez) = (x / self.rx, z / self.rz);
        (ex * ex + ez * ez).sqrt()
    }

    /// The height as the floor was laid, before anything dug in it.
    #[inline(always)]
    pub fn laid(&self, x: f32, z: f32) -> f32 {
        let fx = clampf((x - self.x0) / self.cell, 0.0, (self.nx - 1) as f32 - 0.001);
        let fz = clampf((z - self.z0) / self.cell, 0.0, (self.nz - 1) as f32 - 0.001);
        let (i, j) = (fx as usize, fz as usize);
        let (u, v) = (fx - i as f32, fz - j as f32);
        let k = j * self.nx + i;
        let g = &self.grid;
        lerp(lerp(g[k], g[k + 1], u), lerp(g[k + self.nx], g[k + self.nx + 1], u), v)
    }

    pub fn height(&self, x: f32, z: f32) -> f32 {
        let mut h = self.laid(x, z);
        let (x0, x1, z0, z1) = self.dug.get();
        if x > x0 && x < x1 && z > z0 && z < z1 {
            for d in self.dents.borrow().iter() {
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
    pub fn press(&self, x: f32, z: f32, radius: f32, depth: f32) {
        let sound = x.is_finite() && z.is_finite() && radius > 0.0 && radius < f32::INFINITY && depth.is_finite();
        if !sound || self.stone(x, z) != 0 {
            return;
        }
        let mut dents = self.dents.borrow_mut();
        let half = radius * 0.5;
        if let Some(d) = dents.iter_mut().find(|d| (d.x - x).abs() < half && (d.z - z).abs() < half) {
            d.depth = mn(d.depth + depth * 0.6, depth * 2.5);
        } else {
            if dents.len() >= 24 {
                dents.remove(0);
            }
            dents.push(Dent { x, z, r: radius, depth });
        }
        self.dug.set(fence(&dents));
    }

    /// Loose sand slumps back into what was dug.
    pub fn relax(&self, dt: f32) {
        let mut dents = self.dents.borrow_mut();
        if dents.is_empty() {
            return;
        }
        for d in dents.iter_mut() {
            d.depth *= 1.0 - dt / 30.0;
        }
        if dents.iter().any(|d| d.depth < 0.002) {
            dents.retain(|d| d.depth >= 0.002);
            self.dug.set(fence(&dents));
        }
    }

    /// How steeply it rises to the right and towards the eye.
    pub fn slope(&self, x: f32, z: f32) -> (f32, f32) {
        let d = self.cell;
        (
            (self.height(x + d, z) - self.height(x - d, z)) / (2.0 * d),
            (self.height(x, z + d) - self.height(x, z - d)) / (2.0 * d),
        )
    }
}

/// x0, x1, z0, z1 of where the dents are; all 0 with none.
fn fence(dents: &[Dent]) -> (f32, f32, f32, f32) {
    let Some(first) = dents.first() else { return Default::default() };
    let mut dug = (first.x, first.x, first.z, first.z);
    for d in dents {
        dug = (
            mn(dug.0, d.x - 2.3 * d.r),
            mx(dug.1, d.x + 2.3 * d.r),
            mn(dug.2, d.z - 2.3 * d.r),
            mx(dug.3, d.z + 2.3 * d.r),
        );
    }
    dug
}

fn body(e: f32) -> f32 {
    (0.03 + 0.14 * mx(1.0 - e * e, 0.0).sqrt()) * smooth(1.12, 0.92, e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dent_is_dug_and_fills_in_again() {
        let s = Seabed::new(1.0, 0.7, 7, false);
        let (x, z) = (1.8, -0.6);
        let before = s.height(x, z);
        s.press(x, z, 0.055, 0.014);
        assert!(s.height(x, z) < before - 0.005);
        for _ in 0..(60 * 400) {
            s.relax(1.0 / 60.0);
        }
        assert!(s.dents.borrow().is_empty());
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
