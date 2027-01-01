//! Port of parity/swift/Aquarium.swift: a small sea-water tank seen through
//! its front glass. Sand banked up to the back, a few stones, a lamp over the
//! water. The tank is far wider than the glass shows: its ends are out of
//! sight.

use std::cell::OnceCell;
use std::rc::Rc;

use crate::cellbuffer::{mat, CellBuffer};
use crate::clam::Clam;
use crate::core::*;
use crate::creature::{Mover, Realm};
use crate::flight::Flight;
use crate::habitat::{Cast, Eye, Grid, Habitat, Place, Scenery, ScenerySet};
use crate::light::{FloorShade, Light, Shaded, ShadowMap};
use crate::room::{Glass, Landmark, LandmarkKind, Plan, Room, Solid, Solids};
use crate::seabed::Seabed;
use crate::weed::Weed;

pub static PLACE: Place = Place {
    title: "Aquarium",
    tab: "Aquarium",
    about:
        "A small sea-water tank seen through its front glass: sand, stones, sea grass and a giant clam under a lamp.",
    has_floor: true,
    knobs: &[],
};

#[derive(Clone, Copy)]
struct Stone {
    x: f32,
    z: f32,
    ax: f32,
    az: f32,
    h: f32,
    turn: f32,
    tint: V3,
}

#[derive(Clone, Copy)]
struct Bubble {
    p: V3,
    v: f32,
    ph: f32,
    r: f32,
}

#[derive(Clone, Copy)]
struct Speck {
    p: V3,
    ph: f32,
}

/// A character put on top of what is lit behind it, if nothing nearer is there.
#[derive(Clone, Copy)]
struct Mark {
    c: i64,
    r: i64,
    z: f32,
    g: u8,
    color: V3,
}

/// the front glass
const Z_F: f32 = 1.2;
/// the gravel at the front glass
const Y0: f32 = 0.05;
/// Depth increment when drawing from the front glass to the back.
const STEP: f32 = 0.012;
const DEEP: f32 = 2.0;

pub struct Aquarium {
    seabed: Rc<Seabed>,
    room: Rc<Room>,
    eye: Eye,
    light: Light,
    shade: OnceCell<FloorShade>,
    grid: Grid,
    /// half the width of the tank, its back glass and the water's surface
    wide: f32,
    z_b: f32,
    top: f32,
    /// how much of the tank's height the front glass shows
    vis_h: f32,
    eye_away: f32,
    eye_y: f32,
    stones: Vec<Stone>,
    weed: Weed,
    clam: Option<Clam>,
    bubbles: Vec<Bubble>,
    specks: Vec<Speck>,
    air_stone: V3,
    owed: f32,
    /// where on the floor the lamp is aimed
    lamp_at: V3,
    marks: Vec<Mark>,
    gust: f32,
}

impl Aquarium {
    // `!(q < 1.0)` on purpose: a NaN counts as outside the stone, like Swift's guard.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub fn new(grid: Grid, seed: u64, rng: &mut Rng, hidden: ScenerySet) -> Aquarium {
        // the front glass fills the picture: a wide screen gets a long tank, a tall one a deep column of water
        let aspect = grid.aspect();
        let vis_h = if aspect >= 1.2 { 1.15 } else { 1.5 / aspect };
        let wide = vis_h * aspect / 2.0;
        let deep: f32 = 2.4;
        let (z_f, y0) = (Z_F, Y0);
        let z_b = z_f - deep;
        let top = y0 + vis_h + 0.015;
        let eye_away: f32 = 4.2;
        let eye_y = y0 + mn(0.76 * vis_h, 1.3);

        let ox = (seed % 977) as f32 * 0.37;
        let oz = (seed % 613) as f32 * 0.41;
        let side: f32 = if seed & 2 == 0 { 1.0 } else { -1.0 };

        let mut stones: Vec<Stone> = Vec::new();
        let mauve = rgb(128.0, 124.0, 170.0);
        let rust = rgb(150.0, 128.0, 150.0);
        let slate = rgb(112.0, 132.0, 172.0);
        // a slab to stand on, off to one side of the middle
        stones.push(Stone {
            x: side * 0.34 * wide,
            z: z_f - 1.05,
            ax: 0.46,
            az: 0.3,
            h: 0.115,
            turn: side * 0.2,
            tint: mauve,
        });
        // boulders heaped in the corner behind it
        let corner = v3(side * (wide - 0.3), 0.0, z_b + 0.3);
        let heap: [(f32, f32, f32, f32); 3] = [(0.0, 0.0, 0.36, 0.3), (-0.45, 0.08, 0.27, 0.2), (-0.1, 0.4, 0.2, 0.13)];
        for (k, &(dx, dz, r, h)) in heap.iter().enumerate() {
            stones.push(Stone {
                x: corner.x + side * dx,
                z: corner.z + dz,
                ax: r * rng.range(1.0, 1.25),
                az: r,
                h: h * rng.range(0.9, 1.1),
                turn: rng.range(0.0, 3.0),
                tint: [slate, rust, mauve][k],
            });
        }
        let heaped = stones.len();
        stones.push(Stone {
            x: side * 0.12 * wide,
            z: z_b + 0.32,
            ax: 0.09,
            az: 0.07,
            h: 0.07,
            turn: 0.0,
            tint: rgb(150.0, 170.0, 200.0),
        });
        for k in 0..5 {
            let x = rng.range(-1.0, 1.0) * (wide - 0.12);
            let z = rng.range(z_b + 0.2, z_f - 0.2);
            // small ones by the front glass, where everything is large
            let r = rng.range(0.035, 0.07) * (1.0 - 0.35 * smooth(z_b, z_f, z));
            stones.push(Stone {
                x,
                z,
                ax: r * rng.range(1.1, 1.6),
                az: r,
                h: r * rng.range(0.9, 1.2),
                turn: rng.range(0.0, 3.0),
                tint: [mauve, rust, slate][k % 3] * rng.range(0.85, 1.1),
            });
        }

        let slab = stones[0];
        // where they would be still counts for where the crab likes to be and the lamp is aimed
        let visible_stones = if hidden.contains(Scenery::Stones) { Vec::new() } else { stones };

        let gravel = |x: f32, z: f32| -> f32 {
            let back = smooth(z_f - 0.25, z_b, z);
            let mut h = y0 + 0.17 * back;
            // level along the front glass
            h += 0.06 * (vnoise(x * 1.7 + ox, z * 1.9 + oz) - 0.5) * smooth(z_f - 0.08, z_f - 0.5, z);
            h += 0.1 * back * smooth(0.35, 1.6, x.abs() / wide);
            h
        };
        let span = 1.7 * wide + 0.4;
        let seabed = Seabed::shaped((-span, span), (z_b, z_f), 0.02, |x, z| {
            let mut h = gravel(x, z);
            let mut id: u8 = 0;
            for (k, s) in visible_stones.iter().enumerate() {
                let (dx, dz) = (x - s.x, z - s.z);
                let u = (dx * s.turn.cos() + dz * s.turn.sin()) / s.ax;
                let v = (dz * s.turn.cos() - dx * s.turn.sin()) / s.az;
                let q = u * u + v * v;
                if !(q < 1.0) {
                    continue;
                }
                // a little of it is buried
                let up = s.h * ((1.0 - q).sqrt() - 0.06);
                let on = gravel(s.x, s.z) + up;
                if on > h {
                    h = on;
                    id = (k + 1) as u8;
                }
            }
            (h, id)
        });

        let mut weed = Weed::new();
        // the grass leans in from its corner
        let drift = side;
        // in a tall tank it grows tall
        let tall = clampf(vis_h * 0.72, 1.0, 2.3);
        let grass = !hidden.contains(Scenery::Grass);
        let sea = &seabed;
        if grass {
            weed.plant(sea, -side * (wide - 0.42), z_b + 0.36, 10, (0.55 * tall, tall), 0.2, drift, 2, rng);
            weed.plant(sea, -side * 0.1 * wide, z_b + 0.22, 7, (0.35 * tall, 0.7 * tall), 0.14, drift, 3, rng);
            weed.plant(sea, side * 0.66 * wide, z_b + 0.75, 6, (0.25, 0.5), 0.1, drift, 1, rng);
            // and more of it further along the tank, at the edge of what the glass shows
            weed.plant(sea, side * 1.42 * wide, z_b + 0.4, 7, (0.45 * tall, 0.85 * tall), 0.18, -drift, 2, rng);
            weed.plant(sea, -side * 1.5 * wide, z_b + 0.3, 6, (0.3 * tall, 0.6 * tall), 0.15, drift, 3, rng);
            weed.plant(sea, -side * (wide - 0.3), z_f - 0.55, 5, (0.16, 0.3), 0.1, drift, 0, rng);
        }

        let (cx, cz) = (-side * 0.48 * wide, z_b + 0.7);
        let clam = if hidden.contains(Scenery::Clam) {
            None
        } else {
            Some(Clam::new(v3(cx, seabed.height(cx, cz), cz), side * 0.45, 0.33, rng))
        };
        let (ax, az) = (side * 0.12 * wide, z_b + 0.32);
        let air_stone = v3(ax, seabed.height(ax, az), az);
        let mut specks = Vec::new();
        for _ in 0..(26.0 * wide) as i64 {
            let x = rng.range(-span, span);
            let y = rng.range(y0 + 0.1, top);
            let z = rng.range(z_b, z_f);
            let ph = rng.range(0.0, TAU);
            specks.push(Speck { p: v3(x, y, z), ph });
        }

        let cam = Camera {
            aspect: grid.cell_aspect,
            focal: grid.rows as f32 * eye_away / vis_h,
            pos: v3(0.0, eye_y, z_f + eye_away),
            haze_from: eye_away + 1.4,
            ..Default::default()
        };

        let lamp_at = v3(0.5 * slab.x, 0.0, z_f - 0.85);
        let mut light = Light::lamp(
            lamp_at + v3(0.0, top + 0.5, 0.0),
            v3(lamp_at.x, seabed.height(lamp_at.x, lamp_at.z), lamp_at.z),
        );
        light.grain = 0.02;
        let mut haunts = vec![
            (v3(-side * 0.15 * wide, 0.0, z_f - 0.5), 0.45, 3.0),
            (v3(slab.x, 0.0, slab.z), 0.1, 3.0),
            (v3(-side * (wide - 0.44), 0.0, z_f - 0.7), 0.08, 1.2),
            (v3(side * (wide - 0.44), 0.0, z_f - 0.48), 0.08, 1.0),
            (v3(-side * 0.04 * wide, 0.0, z_b + 1.15), 0.1, 1.2),
        ];
        // as near as it gets to something it cannot climb, its legs all but touch it
        let mut blocks: Vec<_> = if visible_stones.is_empty() {
            Vec::new()
        } else {
            visible_stones[1..heaped].iter().map(|s| (v3(s.x, 0.0, s.z), mx(s.ax, s.az) + 0.3)).collect()
        };
        let mut solids = Solids::default();
        if let Some(c) = &clam {
            blocks.push((c.at, c.reach + 0.3));
            let (lo, hi) = c.bounds();
            solids.0.push(Solid { mid: (lo + hi) / 2.0, half: (hi - lo) / 2.0 });
        }
        // nowhere it wants to go is a place it cannot stand
        haunts.retain(|&(at, spread, _)| {
            !blocks.iter().any(|&(b, r)| length(v3(at.x - b.x, 0.0, at.z - b.z)) < r + spread)
        });
        let mut landmarks = vec![
            Landmark::new(LandmarkKind::Start(Realm::Water), v3(-side * 0.5 * wide, y0 + 0.75, z_b + 0.6)),
            Landmark::new(LandmarkKind::Start(Realm::Floor), v3(-side * 0.2 * wide, 0.0, z_f - 0.6)),
        ];
        if grass {
            landmarks.push(Landmark::new(LandmarkKind::Nook, v3(-side * (wide - 0.75), y0 + 0.6, z_b + 0.5)));
            landmarks.push(Landmark::new(LandmarkKind::Nook, v3(-side * 0.1 * wide, y0 + 0.5, z_b + 0.45)));
        }
        landmarks.extend(haunts.into_iter().map(|(at, spread, liking)| Landmark {
            across: (spread, 0.5 * spread),
            liking,
            ..Landmark::new(LandmarkKind::Haunt, at)
        }));
        landmarks.extend(
            blocks.into_iter().map(|(at, r)| Landmark { across: (r, r), ..Landmark::new(LandmarkKind::Block, at) }),
        );
        let seabed = Rc::new(seabed);
        let (z_lo, z_hi) = (z_b + 0.45, z_f - 0.4);
        let room = Room::new(Plan {
            has_floor: true,
            depth: (z_lo - 0.35, z_hi + 0.3),
            floor_depth: (z_b + 0.42, z_f - 0.42),
            eye: cam.pos,
            seabed: seabed.clone(),
            top,
            half_width: wide,
            glass: Some(Glass { side: wide, depth: (z_b, z_f) }),
            deep: None,
            below: None,
            walk_half_width: wide * cam.pos.z / eye_away,
            walk_eye: v3(0.0, eye_y, cam.pos.z),
            landmarks,
            solids,
        });

        let mut tank = Aquarium {
            seabed,
            room: Rc::new(room),
            eye: Eye { cam, first: cam, flight: Flight::new(seed) },
            light,
            shade: OnceCell::new(),
            grid,
            wide,
            z_b,
            top,
            vis_h,
            eye_away,
            eye_y,
            stones: visible_stones,
            weed,
            clam,
            bubbles: Vec::new(),
            specks,
            air_stone,
            owed: 0.0,
            lamp_at,
            marks: Vec::new(),
            gust: 0.0,
        };
        tank.look(0.0);
        tank
    }

    /// Bubbles and specks: things the light goes through, so they are put on
    /// top of what is lit behind them.
    fn draw_bubbles(&mut self) {
        let eye = self.eye.cam;
        let haze = rgb(120.0, 170.0, 240.0);
        for s in &self.specks {
            let p = eye.project(s.p);
            self.marks.push(Mark {
                c: p.x as i64,
                r: p.y as i64,
                z: p.z,
                g: b'.',
                color: haze * (0.25 + 0.3 * (0.5 + 0.5 * (s.ph * 3.0 + s.p.x * 9.0).sin())),
            });
        }
        let pale = rgb(196.0, 236.0, 255.0);
        for b in &self.bubbles {
            let p = eye.project(b.p);
            let lit = 0.55 + 0.45 * smooth(Y0, self.top, b.p.y);
            // half its width in columns
            let w = b.r * eye.focal * eye.aspect / p.z;
            if w < 0.9 {
                let g = if w < 0.35 {
                    b'.'
                } else if w < 0.62 {
                    b'o'
                } else {
                    b'O'
                };
                self.marks.push(Mark { c: p.x as i64, r: p.y as i64, z: p.z, g, color: pale * (0.8 * lit) });
                continue;
            }
            // big enough to be seen through: its rim, lit from above
            let rim: &[(i64, i64, u8)] = if w < 1.5 {
                &[(-1, 0, b'('), (0, 0, b')')]
            } else if w < 2.2 {
                &[(-1, 0, b'('), (1, 0, b')'), (0, -1, b'_')]
            } else {
                &[
                    (-2, 0, b'('),
                    (2, 0, b')'),
                    (-1, -1, b'.'),
                    (0, -1, b'-'),
                    (1, -1, b'.'),
                    (-1, 1, b'`'),
                    (0, 1, b'-'),
                    (1, 1, b'\''),
                ]
            };
            for &(dc, dr, g) in rim {
                self.marks.push(Mark {
                    c: p.x as i64 + dc,
                    r: p.y as i64 + dr,
                    z: p.z,
                    g,
                    color: pale * (lit * if dr < 0 { 1.0 } else { 0.7 }),
                });
            }
        }
    }

    /// The floor column by column from the front glass to the back one, then
    /// the back glass above it.
    fn draw_tank(&self, buf: &mut CellBuffer) {
        let (cols, rows) = (self.grid.cols, self.grid.rows);
        let cam = self.eye.cam;
        let k = 1.0 / (cam.focal * cam.aspect);
        let (d_b, d_f) = (cam.pos.z - self.z_b, cam.pos.z - Z_F);
        for c in 0..cols {
            let dx = (c as f32 + 0.5 - cam.cx) * k;
            let d_end = d_b;
            let mut low = rows;
            let mut d = d_f;
            while low > 0 {
                let (wx, wz) = (cam.pos.x + dx * d, cam.pos.z - d);
                let h = self.seabed.height(wx, wz);
                let row = cam.cy - (h - cam.pos.y) * cam.focal / d;
                let first = ((row - 0.5).ceil() as i64).max(0) as usize;
                if first < low {
                    let stone = self.seabed.stone(wx, wz);
                    for r in first..low {
                        let i = r * cols + c;
                        buf.depth[i] = d;
                        buf.mat[i] = if stone == 0 { mat::SAND } else { mat::STONE };
                        buf.oid[i] = if stone == 0 { 0 } else { 200 + stone as u16 };
                        buf.par[i] = v3(wx, h, wz);
                    }
                    low = first;
                }
                if d >= d_end {
                    break;
                }
                d = mn(d + STEP, d_end);
            }
            let wx = cam.pos.x + dx * d_end;
            for r in 0..low {
                let i = r * cols + c;
                buf.depth[i] = d_end;
                buf.mat[i] = mat::WALL;
                buf.par[i] = v3(wx, cam.pos.y + (cam.cy - r as f32 - 0.5) * d_end / cam.focal, cam.pos.z - d_end);
            }
        }
    }

    // light

    /// The bright net the ripples of the surface throw on whatever is under
    /// them, 0...1.
    fn caustic(x: f32, z: f32, t: f32) -> f32 {
        let wx = x + 0.12 * (z * 2.3 + t * 0.31).sin();
        let wz = z + 0.12 * (x * 2.1 - t * 0.27).cos();
        let a = vnoise(wx * 2.9 + t * 0.11, wz * 2.9 - t * 0.07);
        let b = vnoise(wx * 4.7 - t * 0.09 + 7.7, wz * 4.7 + t * 0.13 + 3.1);
        let ridge = 1.0 - (a + b - 1.0).abs() * 2.6;
        if ridge > 0.0 {
            ridge * ridge
        } else {
            0.0
        }
    }

    /// The lamp lights a pool in the middle of the tank; towards its ends and
    /// its back the light falls off.
    fn lamp(&self, x: f32, z: f32) -> f32 {
        let dx = (x - self.lamp_at.x) / (1.05 * self.wide);
        let dz = (z - self.lamp_at.z) / 1.7;
        0.68 + 0.5 * (-dx * dx - dz * dz).exp()
    }

    /// The floor shadow of the stones, grass and clam over the full visible tank.
    fn bake(&self) -> FloorShade {
        let (mut lo, mut hi) = self.weed.bounds();
        if let Some(c) = &self.clam {
            let (a, b) = c.bounds();
            lo = mn3(lo, a);
            hi = mx3(hi, b);
        }
        let seen = self.wide * (self.eye_away + Z_F - self.z_b) / self.eye_away + 0.4;
        let over = Shaded {
            x: (-seen, seen),
            z: (self.z_b, Z_F),
            cell: 0.02,
            deep: DEEP,
            things: (lo.x <= hi.x).then_some((lo, hi)),
            floor: &|x, z| self.seabed.laid(x, z),
            stone: &|x, z| self.seabed.stone(x, z),
        };
        FloorShade::new(&self.light, over, &mut |map, eye| {
            self.weed.draw(map, eye, self.top, true);
            if let Some(clam) = &self.clam {
                clam.draw(map, eye, true, &|_| 0.0);
            }
        })
    }

    /// Where a ray meets the floor, between the steps used to draw it.
    #[inline(always)]
    fn laid_floor(&self, c: usize, r: usize, i: usize, buf: &CellBuffer, slope: (f32, f32)) -> (i64, i64) {
        let (c, r) = (c as i64, r as i64);
        let d = self.eye.cam.depth(c, r, buf.par[i], slope, buf.depth[i], STEP);
        self.eye.cam.laid(c, r, d, &self.eye.first)
    }

    /// The net of light on the sand is drawn in its characters: close-set and
    /// bright along its threads, a thin scatter of dim grains between.
    fn sand(&self, light: f32, lit: f32, grain: f32, near: f32, p: V3, depth: f32) -> (u8, V3) {
        let fade = (0.6 + 0.4 * self.eye.cam.fog(depth)) * smooth(self.z_b - 0.1, self.z_b + 0.9, p.z);
        let tone = 0.55 + 0.45 * vnoise(p.x * 2.3 + 11.0, p.z * 2.3);
        let thread = smooth(0.18, 0.6, light);
        if grain > 0.2 + 0.14 * near + 0.62 * thread {
            return (0, V3::ZERO);
        }
        let b = (0.3 + 0.85 * light) * tone * lit * fade;
        if b < 0.07 {
            return (0, V3::ZERO);
        }
        let g = if thread > 0.5 {
            if grain < 0.5 * thread {
                b':'
            } else {
                b'.'
            }
        } else if grain < 0.05 {
            b':'
        } else if grain < 0.11 {
            b','
        } else {
            b'.'
        };
        (g, lerp3(rgb(196.0, 184.0, 170.0), rgb(190.0, 236.0, 255.0), mn(light * 1.3, 1.0)) * mn(b, 1.0))
    }

    /// The water behind everything, in characters: the lamp's light comes
    /// down through it in slanted lanes of dashes.
    fn shafts(&self, (c, r): (i64, i64), p: V3, t: f32) -> (u8, V3) {
        let lane = c + r;
        if lane % 3 != 0 {
            return (0, V3::ZERO);
        }
        let up = clamp01((p.y - Y0) / (self.top - Y0));
        let off = (p.x - self.lamp_at.x) / (1.25 * self.wide);
        let density = self.grid.density;
        let band = vnoise(lane as f32 * 0.05 / density + t * 0.02, 5.1);
        let inten = mx(0.0, band - 0.45) / 0.55 * up * (0.45 + 0.55 * (-off * off).exp());
        let step = ((4.0 * density).round() as i64).max(1);
        if !(inten > 0.04 && hash01(lane, floor_div(r - (t * 1.1 * density) as i64, step)) < 0.5) {
            return (0, V3::ZERO);
        }
        (b'/', v3(0.16, 0.36, 0.78) * (0.2 + 0.8 * inten))
    }
}

impl Habitat for Aquarium {
    fn seabed(&self) -> &Seabed {
        &self.seabed
    }

    fn room(&self) -> &Rc<Room> {
        &self.room
    }

    fn eye(&self) -> &Eye {
        &self.eye
    }

    fn eye_mut(&mut self) -> &mut Eye {
        &mut self.eye
    }

    fn scale(&self) -> f32 {
        0.52 / 1.2
    }

    /// the water goes to and fro along the tank, as the grass shows
    fn current(&self, t: f32) -> V3 {
        v3(0.012 * (0.21 * t).sin(), 0.0, 0.0)
    }

    /// everything is said in characters on dark water, as on the reef: no light behind them
    fn water(&self) -> (V3, V3) {
        (v3(0.006, 0.016, 0.044), v3(0.002, 0.005, 0.014))
    }

    fn light(&self) -> Light {
        self.light
    }

    fn step(&mut self, dt: f32, t: f32, rng: &mut Rng, movers: &[Mover]) {
        self.weed.step(dt, t, movers, &self.seabed);
        self.seabed.relax(dt);
        if let Some(clam) = &mut self.clam {
            let near: Vec<V3> = movers.iter().map(|m| m.pos()).collect();
            if clam.step(dt, t, &near, rng) {
                for _ in 0..(7 + rng.int(6)) {
                    let r = rng.range(0.006, 0.022);
                    let ox = rng.range(-0.1, 0.1);
                    let oy = rng.range(-0.03, 0.03);
                    let oz = rng.range(-0.05, 0.05);
                    let v = 0.16 + 9.0 * r + rng.range(0.0, 0.1);
                    let ph = rng.range(0.0, TAU);
                    self.bubbles.push(Bubble { p: clam.mouth() + v3(ox, oy, oz), v, ph, r });
                }
            }
        }

        // air comes up from between the stones: a steady thread of small bubbles, in gusts a few big ones
        self.gust = mx(self.gust - dt, 0.0);
        if rng.uni() < dt / 7.0 {
            self.gust = rng.range(0.6, 1.6);
        }
        self.owed += dt * if self.gust > 0.0 { 12.0 } else { 5.0 };
        while self.owed >= 1.0 {
            self.owed -= 1.0;
            let big = rng.uni() < if self.gust > 0.0 { 0.4 } else { 0.12 };
            let r = if big { rng.range(0.014, 0.03) } else { rng.range(0.004, 0.011) };
            let ox = rng.range(-0.07, 0.07);
            let oz = rng.range(-0.06, 0.06);
            let v = 0.16 + 9.0 * r + rng.range(0.0, 0.06);
            let ph = rng.range(0.0, TAU);
            self.bubbles.push(Bubble { p: self.air_stone + v3(ox, 0.01, oz), v, ph, r });
        }
        let top = self.top;
        let mut k = 0;
        while k < self.bubbles.len() {
            let mut b = self.bubbles[k];
            b.p.y += b.v * dt;
            // the bigger it is, the more it wanders on the way up
            b.p.x += (0.5 + 14.0 * b.r) * 0.1 * (t * (5.0 - 40.0 * b.r) + b.ph).sin() * dt;
            b.p.z += 0.03 * (t * 3.3 + b.ph * 2.0).cos() * dt;
            b.r *= 1.0 + 0.05 * dt;
            if b.p.y >= top - b.r {
                self.bubbles.remove(k);
                continue;
            }
            self.bubbles[k] = b;
            k += 1;
        }
        let wide = self.wide;
        for s in self.specks.iter_mut() {
            let mut p = s.p;
            p.x += (0.012 + 0.01 * (t * 0.21 + s.ph).sin()) * dt;
            p.y += 0.008 * (t * 0.33 + s.ph * 2.0).sin() * dt;
            if p.x > 1.7 * wide {
                p.x -= 3.4 * wide;
            }
            s.p = p;
        }
    }

    /// The eye sways a little in front of the glass. The glass itself stays
    /// where the screen is, so what is behind it slides the way things do
    /// behind a window.
    fn look(&mut self, t: f32) {
        let Eye { cam, flight, .. } = &mut self.eye;
        cam.pos.x = 0.24 * (t * 0.045).sin();
        cam.pos.y = self.eye_y + 0.035 * (t * 0.037).sin();
        let mid = self.eye_away + (Z_F - self.z_b) / 2.0;
        let per_unit = cam.focal * cam.aspect * (1.0 / self.eye_away - 1.0 / mid);
        let across = 0.4 * self.eye_away / (Z_F - self.z_b) - 0.24;
        let down = self.eye_y - 0.035 - (Y0 + 0.4);
        cam.pos += flight.offset(t, per_unit, across, down, f32::INFINITY);
        let k = cam.focal / self.eye_away;
        cam.cx = self.grid.cols as f32 / 2.0 + cam.pos.x * k * cam.aspect;
        cam.cy = (Y0 + self.vis_h - cam.pos.y) * k;
    }

    fn draw(&mut self, buf: &mut CellBuffer, t: f32, cast: Cast, silt: Cast) {
        self.marks.clear();
        self.draw_tank(buf);
        let cam = &self.eye.cam;
        self.weed.draw(buf, cam, self.top, false);
        if let Some(clam) = &self.clam {
            clam.draw(buf, cam, false, &|p| Aquarium::caustic(p.x, p.z, t));
        }
        cast(buf, cam);
        silt(buf, cam);
        self.draw_bubbles();
    }

    fn resolve(&self, buf: &mut CellBuffer, c: usize, r: usize, t: f32, lit: &ShadowMap) -> bool {
        let i = r * self.grid.cols + c;
        let cam = &self.eye.cam;
        let p = buf.par[i];
        let x = p.x;
        match buf.mat[i] {
            mat::WALL => {
                let at = cam.laid(c as i64, r as i64, buf.depth[i], &self.eye.first);
                (buf.glyph[i], buf.color[i]) = self.shafts(at, p, t);
                false
            }
            mat::SAND => {
                // coral sand: grains close together by the glass and thinning out to the back
                let shade = self.shade.get_or_init(|| self.bake());
                let shone = (0.3 + 0.7 * lit.reaches(p) * shade.at(x, p.z)) * self.lamp(x, p.z);
                let light = Aquarium::caustic(x, p.z, t) * shone;
                let at = self.laid_floor(c, r, i, buf, (0.0, 0.0));
                let grain = hash01(at.0, at.1);
                let near = smooth(self.z_b, Z_F, p.z);
                (buf.glyph[i], buf.color[i]) = self.sand(light, shone, grain, near, p, buf.depth[i]);
                false
            }
            mat::STONE => {
                let stone = self.stones[buf.oid[i] as usize - 201];
                let (sx, sz) = self.seabed.slope(x, p.z);
                let n = norm_y(v3(-sx, 1.0, -sz));
                // lit from above and from one side, so it is round
                let mut l = 0.05 + 0.8 * mx(0.0, dot(n, side_light())) + 0.1 * n.y;
                l += 0.5 * Aquarium::caustic(x, p.z, t) * n.y * n.y;
                let shade = self.shade.get_or_init(|| self.bake());
                l = mn(l * (0.3 + 0.7 * lit.reaches(p) * shade.at(x, p.z)) * (0.6 + 0.4 * cam.fog(buf.depth[i])), 1.0);
                buf.lum[i] = l;
                // a pink crust in patches where it faces the lamp
                let mut tint = stone.tint;
                if n.y > 0.7 {
                    tint = lerp3(
                        tint,
                        rgb(214.0, 130.0, 176.0),
                        0.5 * smooth(0.6, 0.72, vnoise(x * 6.0 + 31.0, p.z * 6.0)),
                    );
                }
                // all dots, close together, each of its own shade: lighter where the lamp is, with grains of other stone in it
                let at = self.laid_floor(c, r, i, buf, (sx, sz));
                let speck = hash01(at.0 * 7 + 3, at.1 * 13 + 1);
                let vein = hash01(at.0 * 3 + 11, at.1 * 5 + 7);
                if vein < 0.12 {
                    tint = lerp3(tint, rgb(214.0, 196.0, 170.0), 0.6);
                } else if vein > 0.9 {
                    tint *= 0.6;
                }
                buf.glyph[i] = if l > 0.5 && speck < 0.4 {
                    b':'
                } else if speck < 0.85 {
                    b'.'
                } else {
                    b','
                };
                buf.color[i] = tint * ((0.34 + 1.0 * l) * (0.75 + 0.5 * speck));
                true
            }
            mat::WEED => {
                let at = cam.laid(c as i64, r as i64, buf.depth[i], &self.eye.first);
                (buf.glyph[i], buf.color[i]) = Weed::cell(buf, c, r, at);
                true
            }
            mat::CLAM => {
                let at = cam.laid(c as i64, r as i64, buf.depth[i], &self.eye.first);
                (buf.glyph[i], buf.color[i]) = Clam::cell(buf, c, r, at, t);
                true
            }
            _ => {
                buf.glyph[i] = 0;
                buf.color[i] = V3::ZERO;
                false
            }
        }
    }

    /// Whoever lives here, lit by the lamp; then the bubbles and the silt.
    // `!(m.z < depth)` on purpose: a NaN depth hides the mark, like Swift's guard.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    fn finish(&mut self, buf: &mut CellBuffer, _backdrop: &mut [V3], _t: f32) {
        let (cols, rows) = (self.grid.cols, self.grid.rows);
        let cam = &self.eye.cam;
        for r in 0..rows {
            for c in 0..cols {
                let i = r * cols + c;
                // what stands in the tank: lit by the lamp where it stands, and paler and bluer the further back it is
                let m = buf.mat[i];
                if m != mat::WALL && m != mat::SAND && m != mat::EMPTY && buf.glyph[i] != 0 {
                    let d = buf.depth[i];
                    let wx = cam.pos.x + (c as f32 + 0.5 - cam.cx) * d / (cam.focal * cam.aspect);
                    let wz = cam.pos.z - d;
                    let cast = m == mat::DIRECT || m == mat::CREATURE;
                    let far = smooth(Z_F - 0.6, self.z_b, wz) * if cast { 0.3 } else { 1.0 };
                    let mut col =
                        if cast { buf.color[i] } else { buf.color[i] * (0.86 + 0.6 * (self.lamp(wx, wz) - 0.68)) };
                    let grey = (col.x + col.y + col.z) / 3.0;
                    col = lerp3(col, v3(0.3, 0.62, 0.95) * (0.2 + grey), 0.38 * far);
                    buf.color[i] = col;
                }
            }
        }
        for m in &self.marks {
            if !(m.c >= 0 && m.r >= 0 && m.c < cols as i64 && m.r < rows as i64) {
                continue;
            }
            let i = m.r as usize * cols + m.c as usize;
            if !(m.z < buf.depth[i]) {
                continue;
            }
            buf.glyph[i] = m.g;
            buf.color[i] = m.color;
        }
    }
}
