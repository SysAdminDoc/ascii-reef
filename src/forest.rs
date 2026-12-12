//! Port of upstream 1.5.0 Forest.swift: open water with kelp rising through it
//! from somewhere far below, room for jellyfish.

use crate::cellbuffer::{mat, CellBuffer};
use crate::core::*;
use crate::crab::{CrabGround, Mover};
use crate::fish::SwimBounds;
use crate::flight::Flight;
use crate::habitat::{Cast, Habitat, Scenery, ScenerySet, Who};
use crate::kelp::Kelp;
use crate::seabed::Seabed;

#[derive(Clone, Copy)]
struct Speck {
    p: V3,
    ph: f32,
    sp: f32,
}

const EYE_Y: f32 = 1.6;

pub struct Forest {
    seabed: Seabed,
    ground: CrabGround,
    bounds: SwimBounds,
    cam: Camera,
    flight: Flight,
    fish_start: V3,

    cols: usize,
    rows: usize,
    kelp: Kelp,
    specks: Vec<Speck>,
    vis_w: f32,
    vis_h: f32,
    top: f32,
}

impl Forest {
    pub fn new(cols: usize, rows: usize, cell_aspect: f32, seed: u64, rng: &mut Rng, hidden: ScenerySet) -> Forest {
        let aspect = cols as f32 / (rows as f32 * cell_aspect);
        let (vis_w, vis_h) = if aspect >= 1.0 {
            let vis_h: f32 = 3.4;
            (vis_h * aspect, vis_h)
        } else {
            let vis_w: f32 = 3.4;
            (vis_w, vis_w / aspect)
        };
        let mut cam = Camera {
            pos: v3(0.0, EYE_Y, 5.6),
            aspect: cell_aspect,
            cx: cols as f32 / 2.0,
            cy: rows as f32 / 2.0,
            ..Default::default()
        };
        cam.focal = rows as f32 * cam.pos.z / vis_h;
        let top = EYE_Y + vis_h / 2.0;
        let bottom = EYE_Y - vis_h / 2.0;
        // deep enough for the foot of the furthest kelp to be under the picture
        let floor = EYE_Y - 0.85 * vis_h;
        let seabed = Seabed::shaped((-16.0, 16.0), (-6.0, 4.0), 0.5, |_, _| (floor, 0));
        let bounds = SwimBounds {
            half_w: mn(vis_w / 2.0, 4.5),
            top,
            eye: cam.pos,
            y_lo: bottom - floor + 0.35,
            z_lo: -0.9,
            z_hi: 0.9,
            home: 1.0,
            home_z: 0.7,
            lowest: 0.0,
            crab: None,
            more_crabs: Vec::new(),
            crab_claws_up: false,
            wall: None,
            scale: 1.0,
            nooks: Vec::new(),
            deep: Some(vis_h / 2.0),
        };
        let ground = CrabGround {
            half_w: vis_w / 2.0,
            eye: cam.pos,
            z_back: -1.0,
            z_front: 1.0,
            home: 1.0,
            home_z: 0.7,
            posts: Vec::new(),
            stage: None,
            haunts: Vec::new(),
            blocks: Vec::new(),
        };
        let fish_start = v3(0.25 * vis_w, EYE_Y + 0.2, 0.4);

        let mut kelp = Kelp::new();
        // from far behind to close by, more to the sides: the middle of the picture stays open.
        // One alone or two side by side, and every one of them goes on up out of the picture.
        let stands = if hidden.contains(Scenery::Kelp) { 0 } else { clampf(vis_w * 2.6, 8.0, 18.0) as usize };
        let kinds = [0usize, 2, 0, 2, 3];
        for i in 0..stands {
            let z = rng.range(-3.4, 1.5);
            let k = (cam.pos.z - z) / cam.pos.z;
            let side: f32 = if i % 2 == 0 { -1.0 } else { 1.0 };
            let x = side * rng.range(if i < 2 { 0.7 } else { 0.3 }, 1.08) * vis_w / 2.0 * k;
            let kind = kinds[rng.int(5) as usize];
            let over = EYE_Y + 0.5 * vis_h * k + 0.5;
            let under = EYE_Y - 0.5 * vis_h * k - 0.3;
            kelp.plant(&seabed, x, z, over + rng.range(0.0, 0.6), kind, under, rng);
            if rng.uni() < 0.4 {
                let a = rng.range(0.0, TAU);
                let apart = rng.range(0.22, 0.3);
                kelp.plant(
                    &seabed,
                    x + apart * a.cos(),
                    z + 0.6 * apart * a.sin(),
                    over + rng.range(0.0, 0.6),
                    kind,
                    under,
                    rng,
                );
            }
        }

        let mut specks = Vec::new();
        for _ in 0..(34.0 * vis_w) as i64 {
            let x = rng.range(-vis_w, vis_w);
            let y = rng.range(bottom - 0.5, top + 0.5);
            let z = rng.range(-3.0, 3.2);
            let ph = rng.range(0.0, TAU);
            let sp = rng.range(0.4, 1.6);
            specks.push(Speck { p: v3(x, y, z), ph, sp });
        }

        Forest {
            seabed,
            ground,
            bounds,
            cam,
            flight: Flight::new(seed),
            fish_start,
            cols,
            rows,
            kelp,
            specks,
            vis_w,
            vis_h,
            top,
        }
    }

    /// Light comes down through the water in slanted lanes, strongest at the top.
    fn shafts(&self, c: usize, r: usize, t: f32) -> (u8, V3) {
        let lane = (c + r) as i64;
        if lane % 3 != 0 {
            return (0, V3::ZERO);
        }
        let band = vnoise(lane as f32 * 0.04 + t * 0.022, 8.3);
        let inten = mx(0.0, band - 0.5) / 0.5 * smooth(self.rows as f32, 0.15 * self.rows as f32, r as f32);
        if !(inten > 0.04 && hash01(lane, (r as i64 - (t * 1.2) as i64).div_euclid(4)) < 0.5) {
            return (0, V3::ZERO);
        }
        (b'/', v3(0.16, 0.40, 0.46) * (0.2 + 0.75 * inten))
    }
}

impl Habitat for Forest {
    fn seabed(&self) -> &Seabed {
        &self.seabed
    }

    fn seabed_mut(&mut self) -> &mut Seabed {
        &mut self.seabed
    }

    fn ground(&self) -> &CrabGround {
        &self.ground
    }

    fn bounds(&self) -> &SwimBounds {
        &self.bounds
    }

    fn bounds_mut(&mut self) -> &mut SwimBounds {
        &mut self.bounds
    }

    fn cam(&self) -> &Camera {
        &self.cam
    }

    fn crab_start(&self) -> V3 {
        V3::ZERO
    }

    /// the floor is too far down to be seen, or walked on
    fn walkable(&self) -> bool {
        false
    }

    fn fish_start(&self) -> V3 {
        self.fish_start
    }

    fn current(&self, t: f32) -> V3 {
        v3(0.008 + 0.005 * (t * 0.2).sin(), 0.0, 0.0)
    }

    fn water(&self) -> (V3, V3) {
        (v3(0.008, 0.030, 0.040), v3(0.003, 0.008, 0.013))
    }

    fn step(&mut self, dt: f32, t: f32, _rng: &mut Rng, who: Who) {
        let mut movers: Vec<&dyn Mover> = who.school.iter().map(|f| f as &dyn Mover).collect();
        movers.extend(who.drifters.iter().map(|j| j as &dyn Mover));
        movers.extend(who.rays.iter().map(|m| m as &dyn Mover));
        self.kelp.step(dt, t, &movers);
        let (vis_w, vis_h, top) = (self.vis_w, self.vis_h, self.top);
        for s in self.specks.iter_mut() {
            s.p.x += (0.025 + 0.012 * (t * 0.2 + s.ph).sin()) * dt;
            s.p.y += (-0.01 + 0.01 * (t * 0.31 + s.ph * 2.0).sin()) * dt;
            if s.p.x > vis_w {
                s.p.x -= 2.0 * vis_w;
            }
            if s.p.y < EYE_Y - vis_h / 2.0 - 0.5 {
                s.p.y = top + 0.5;
            }
        }
    }

    fn set_flight_chars(&mut self, chars: f32) {
        self.flight.chars = mx(chars, 0.0);
    }

    fn look(&mut self, t: f32) {
        self.cam.pos.x = 0.25 * (t * 0.045).sin();
        self.cam.pos.y = EYE_Y + 0.04 * (t * 0.037).sin();
        let per_unit = self.cam.focal * self.cam.aspect / (self.bounds.eye.z + 0.7);
        self.cam.pos += self.flight.offset(t, per_unit, f32::INFINITY, 0.25, 0.45);
    }

    fn draw(&mut self, buf: &mut CellBuffer, t: f32, _who: Who, cast: Cast, _silt: Cast) {
        self.kelp.draw(buf, &self.cam, self.top);
        cast(buf, &self.cam);
        let pale = rgb(120.0, 210.0, 200.0);
        for s in &self.specks {
            let p = self.cam.project(s.p);
            if p.z < 0.6 {
                continue;
            }
            let w = 0.5 + 0.5 * (t * s.sp + s.ph).sin();
            let b = 0.3 + 0.7 * w * w;
            let g = if b < 0.5 {
                b'.'
            } else if b < 0.8 {
                b'+'
            } else {
                b'*'
            };
            buf.plot(p, g, pale * (b * (0.4 + 0.5 * fog(p.z))));
        }
    }

    fn resolve(&self, buf: &mut CellBuffer, c: usize, r: usize, t: f32, _who: Who) -> bool {
        let i = r * self.cols + c;
        if buf.mat[i] == mat::KELP {
            (buf.glyph[i], buf.color[i]) = Kelp::cell(buf, c, r);
            return true;
        }
        (buf.glyph[i], buf.color[i]) = self.shafts(c, r, t);
        false
    }
}
