//! Port of parity/swift/Reef.swift: the open reef, an anemone on a rise in
//! the sand, sea fans beside it, shafts of light in dark water.

use crate::anemone::{self, Anemone};
use crate::cellbuffer::{mat, rim_glyph, stroke_glyph, CellBuffer};
use crate::core::*;
use crate::crab::{CrabGround, Mover};
use crate::fish::{Fish, SwimBounds};
use crate::flight::Flight;
use crate::habitat::{Cast, Habitat, Scenery, ScenerySet, Who};
use crate::seabed::Seabed;

#[derive(Clone, Copy)]
pub(crate) struct Snow {
    pub(crate) p: V3,
    ph: f32,
    sp: f32,
    drift: f32,
}

#[derive(Clone, Copy)]
struct Bubble {
    p: V3,
    v: f32,
    ph: f32,
    size: f32,
    delay: f32,
}

pub(crate) struct Coral {
    segs: Vec<(V3, V3)>,
    tips: Vec<V3>,
    ph: f32,
    tint: V3,
    foot: f32,
}

pub struct Reef {
    pub(crate) seabed: Seabed,
    pub(crate) anemone: Anemone,
    pub(crate) ground: CrabGround,
    pub(crate) bounds: SwimBounds,
    cam: Camera,
    flight: Flight,
    crab_start: V3,
    fish_start: V3,

    cols: usize,
    rows: usize,
    pub(crate) snow: Vec<Snow>,
    bubbles: Vec<Bubble>,
    pub(crate) corals: Vec<Coral>,
    next_burst: f32,
    vis_w: f32,
    top_y: f32,
}

impl Reef {
    pub fn new(cols: usize, rows: usize, cell_aspect: f32, seed: u64, rng: &mut Rng, hidden: ScenerySet) -> Reef {
        let mut cam = Camera::default();
        // Fit the view: a landscape screen shows more water to the sides,
        // a portrait one more water above.
        let grid_aspect = cols as f32 / (rows as f32 * cell_aspect);
        let landscape = grid_aspect >= 2.5 / 2.35;
        let (vis_w, vis_h) = if landscape {
            let vis_h: f32 = 2.35;
            (vis_h * grid_aspect, vis_h)
        } else {
            let vis_w: f32 = 2.5;
            (vis_w, vis_w / grid_aspect)
        };
        let horizon: f32 = if landscape { 0.69 } else { 0.74 };
        cam.aspect = cell_aspect;
        cam.focal = rows as f32 * cam.pos.z / vis_h;
        cam.cx = cols as f32 / 2.0;
        cam.cy = rows as f32 * horizon;
        let top_y = cam.pos.y + horizon * vis_h;

        let rx = clampf(vis_w * 0.24, 0.7, 1.1);
        let alone = hidden.contains(Scenery::Anemone);
        let seabed = Seabed::new_with_level(rx, 0.7, seed, alone, false);
        let anemone = Anemone::new(&seabed, if alone { 0 } else { (36.0 * rx / 0.9) as usize }, rng);
        let bounds = SwimBounds {
            half_w: mn(vis_w * 0.5, 3.8),
            top: mn(top_y, 3.6),
            eye: cam.pos,
            y_lo: 0.30,
            z_lo: -0.7,
            z_hi: 1.1,
            home: rx,
            home_z: anemone.rz,
            lowest: 0.0,
            crab: None,
            more_crabs: Vec::new(),
            crab_claws_up: false,
            wall: None,
            scale: 1.0,
            nooks: Vec::new(),
            deep: None,
        };
        // as near as it comes, its feet are on the bottom row of the grid
        let rows_below = mx(rows as f32 - cam.cy - 0.5, 1.0);
        let z_front = clampf(cam.pos.z - 0.48 * cam.focal / rows_below - 0.05, 1.1, 2.0);
        let mut ground = CrabGround {
            half_w: mn(vis_w * 0.5, 3.8),
            eye: cam.pos,
            z_back: -1.7,
            z_front,
            home: rx,
            home_z: anemone.rz,
            posts: Vec::new(),
            stage: None,
            haunts: Vec::new(),
            blocks: Vec::new(),
        };
        let crab_start = v3(-0.8 * ground.reach(-1.1), 0.0, -1.1);
        let fish_start = v3(rx * 0.9, 1.5, 0.6);

        let mut snow = Vec::new();
        for _ in 0..((70.0 * mx(vis_w, vis_h) / 2.7) as usize) {
            let x = rng.range(-vis_w, vis_w);
            let y = rng.range(0.05, top_y + 0.3);
            let z = rng.range(-3.0, 3.2);
            let ph = rng.range(0.0, TAU);
            let sp = rng.range(0.4, 1.6);
            let drift = rng.range(0.6, 1.4);
            snow.push(Snow { p: v3(x, y, z), ph, sp, drift });
        }

        // a few sea fans beside the anemone
        let spots: &[f32] = if hidden.contains(Scenery::Fans) {
            &[]
        } else if landscape {
            &[-1.0, 1.0, -1.75]
        } else {
            &[-1.0, 1.0]
        };
        let mut corals = Vec::new();
        for &side in spots {
            let x = side * (rx + rng.range(0.45, 0.8));
            if x.abs() > vis_w * 0.5 + 0.2 {
                continue;
            }
            let foot_z = rng.range(-0.3, 0.3);
            let foot = v3(x, seabed.height(x, foot_z), foot_z);
            let height = rng.range(0.42, 0.66);
            corals.push(make_coral(rng, foot, height));
            ground.posts.push(foot);
        }

        Reef {
            seabed,
            anemone,
            ground,
            bounds,
            cam,
            flight: Flight::new(seed),
            crab_start,
            fish_start,
            cols,
            rows,
            snow,
            bubbles: Vec::new(),
            corals,
            next_burst: 5.0,
            vis_w,
            top_y,
        }
    }

    fn draw_corals(&self, buf: &mut CellBuffer, time: f32, school: &[Fish]) {
        let cam = &self.cam;
        // Where a point of a sea fan is now. It sways with the water and,
        // like the arms of the anemone, goes along with the water the fish
        // drags past. The higher up the fan, the more it gives; the foot
        // stays put.
        let swayed = |p: V3, c: &Coral| {
            let up = p.y - c.foot;
            let q = p + v3(0.05 * up * (time * 0.6 + c.ph + up * 2.0).sin(), 0.0, 0.0);
            let mut drag = V3::ZERO;
            for fish in school {
                drag += fish.vel * (-length_squared(p - fish.pos) / 0.2).exp();
            }
            q + drag * (0.5 * up)
        };
        for c in &self.corals {
            for &(a0, b0) in &c.segs {
                let a = cam.project(swayed(a0, c));
                let b = cam.project(swayed(b0, c));
                let lit = (0.35 + 0.9 * (b0.y - c.foot)) * fog(b.z);
                buf.stroke(a, b, c.tint * mn(lit, 0.85), 0);
            }
            for (i, &t) in c.tips.iter().enumerate() {
                let p = cam.project(swayed(t, c) + v3(0.0, 0.02, 0.0));
                let lit = mn((0.5 + 0.9 * (t.y - c.foot)) * fog(p.z), 1.0);
                buf.plot(v3(p.x, p.y, p.z - 0.01), if i % 3 == 0 { b'o' } else { b'*' }, c.tint * lit);
            }
        }
    }

    /// The seabed, column by column from the eye outwards: each step fills
    /// the rows it rises above the last.
    fn draw_seabed(&self, buf: &mut CellBuffer) {
        let cam = self.cam;
        let k = 1.0 / (cam.focal * cam.aspect);
        let (cols, rows) = (self.cols, self.rows);
        for c in 0..cols {
            let dx = (c as f32 + 0.5 - cam.cx) * k;
            let mut top = rows;
            let mut d: f32 = 1.2;
            while d < 13.0 && top > 0 {
                let (wx, wz) = (cam.pos.x + dx * d, cam.pos.z - d);
                let h = self.seabed.height(wx, wz);
                let row = cam.cy - (h - cam.pos.y) * cam.focal / d;
                let first = ((row - 0.5).ceil() as i64).max(0) as usize;
                if first < top {
                    for r in first..top {
                        let i = r * cols + c;
                        buf.depth[i] = d;
                        buf.mat[i] = mat::SAND;
                        buf.par[i] = v3(wx, h, wz);
                    }
                    top = first;
                }
                d += mx(0.03, d * 0.015);
            }
        }
    }

    /// Sand at a cell of the seabed: light drifting over it, slopes lit from
    /// the left, ripple marks up close.
    fn sand(&self, buf: &CellBuffer, c: usize, r: usize, i: usize, time: f32, who: Who) -> (u8, V3) {
        let (cam, cols) = (&self.cam, self.cols);
        let (p, zd) = (buf.par[i], buf.depth[i]);
        let e = self.seabed.spread(p.x, p.z);
        let (sx, sz) = self.seabed.slope(p.x, p.z);
        if e < 1.0 && !self.seabed.bare {
            // the body of the anemone: a dim grain that fades out into the sand
            let nrm = norm_y(v3(-sx, 1.0, -sz));
            let l = (0.08 + 0.16 * mx(0.0, dot(nrm, side_light()))) * smooth(1.1, 0.75, e) * arm_fog(zd);
            if l < 0.07 {
                return (0, V3::ZERO);
            }
            return (if l > 0.15 { b':' } else { b'.' }, anemone::DIM_TINT * (0.22 + l));
        }
        // past about as far behind the anemone as the eye is in front of it, haze
        let fade = smooth(12.5, 7.5, zd);
        if fade <= 0.0 {
            return (0, V3::ZERO);
        }
        // the lit lip of a dune, where the sand behind it is a good way further off
        // (on level ground the row above is `down / (down - 1)` times as far away)
        let down = r as f32 + 0.5 - cam.cy;
        let lip = r > 0
            && down > 1.6
            && zd < 7.0
            && buf.mat[i - cols] == mat::SAND
            && buf.depth[i - cols] > zd * down / (down - 1.0) * 1.25 + 0.3;
        if !((c & 1) == 0 || lip) {
            return (0, V3::ZERO);
        }
        let mut b = 0.4 + 0.6 * vnoise(p.x * 1.25 + time * 0.07, p.z * 1.25 - time * 0.05);
        b *= clampf(0.62 + 4.5 * (0.7 * sx - 0.45 * sz), 0.12, 1.5);
        if lip {
            b = mx(b, 0.7) * 1.25;
        }
        b *= 1.0 + 0.35 * (p.z * 11.0 + 4.0 * vnoise(p.x * 0.7, p.z * 0.7)).sin() * smooth(6.5, 3.5, zd);
        b *= fade;
        // it is dark under the anemone
        if !self.seabed.bare {
            let (ex, ez) = (p.x / (self.anemone.rx * 1.25), p.z / 1.0);
            b *= 0.15 + 0.85 * smooth(0.45, 1.25, (ex * ex + ez * ez).sqrt());
        }
        for crab in who.crabs {
            let (dx, dz) = (p.x - crab.pos.x, (p.z - crab.pos.z) * 1.3);
            b *= 0.2 + 0.8 * smooth(0.12, 0.42, (dx * dx + dz * dz).sqrt());
        }
        if b <= 0.1 {
            return (0, V3::ZERO);
        }
        (if b > 0.52 { b':' } else { b'.' }, v3(0.56, 0.58, 0.68) * (0.3 + 0.55 * mn(b, 1.3)))
    }

    fn draw_snow(&self, buf: &mut CellBuffer, time: f32) {
        let blue = rgb(104.0, 160.0, 250.0);
        for s in &self.snow {
            let p = self.cam.project(s.p);
            if p.z < 0.6 {
                continue;
            }
            let w = 0.5 + 0.5 * (time * s.sp + s.ph).sin();
            let b = 0.3 + 0.7 * w * w;
            let g = if b < 0.5 {
                b'.'
            } else if b < 0.8 {
                b'+'
            } else {
                b'*'
            };
            buf.plot(p, g, blue * (b * (0.45 + 0.55 * fog(p.z))));
        }
    }

    fn draw_bubbles(&self, buf: &mut CellBuffer) {
        let pale = rgb(170.0, 214.0, 255.0);
        for b in self.bubbles.iter().filter(|b| b.delay <= 0.0) {
            let p = self.cam.project(b.p);
            if p.z < 0.6 {
                continue;
            }
            let g = if b.size < 0.4 {
                b'.'
            } else if b.size < 0.75 {
                b'o'
            } else {
                b'O'
            };
            buf.plot(p, g, pale * (0.85 * fog(p.z)));
        }
    }

    /// What shows through where nothing was drawn: shafts of light.
    #[inline(always)]
    fn background(&self, c: usize, r: usize, time: f32) -> (u8, V3) {
        let cam = &self.cam;
        // light falls in slanted lanes; the dashes on a lane creep downwards
        let lane = (c + r) as i64;
        if lane % 3 == 0 {
            let band = vnoise(lane as f32 * 0.042 + time * 0.025, 3.7);
            let mut inten = mx(0.0, band - 0.56) / 0.44;
            inten *= smooth(cam.cy + 8.0, cam.cy - 14.0, r as f32);
            if inten > 0.04 {
                let shift = (time * 1.3) as i64;
                if hash01(lane, (r as i64 - shift) >> 2) < 0.5 {
                    return (b'/', v3(0.30, 0.37, 0.52) * (0.22 + 0.7 * inten));
                }
            }
        }
        (0, V3::ZERO)
    }
}

impl Habitat for Reef {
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
        self.crab_start
    }

    fn fish_start(&self) -> V3 {
        self.fish_start
    }

    /// the drift the specks in the water show
    fn current(&self, t: f32) -> V3 {
        v3(0.008 + 0.005 * (t * 0.2).sin(), 0.0, 0.0)
    }

    fn step(&mut self, h: f32, time: f32, rng: &mut Rng, who: Who) {
        let mut movers: Vec<&dyn Mover> = who.school.iter().map(|f| f as &dyn Mover).collect();
        movers.extend(who.crabs.iter().map(|c| c as &dyn Mover));
        movers.extend(who.drifters.iter().map(|j| j as &dyn Mover));
        movers.extend(who.rays.iter().map(|m| m as &dyn Mover));
        self.anemone.step(h, time, &movers, &self.seabed);
        self.seabed.relax(h);

        let (vis_w, top_y) = (self.vis_w, self.top_y);
        for s in self.snow.iter_mut() {
            s.p.x += (0.03 * s.drift + 0.015 * (time * 0.2 + s.ph).sin()) * h;
            s.p.y += (-0.012 + 0.01 * (time * 0.31 + s.ph * 2.0).sin()) * h;
            if s.p.x > vis_w {
                s.p.x -= 2.0 * vis_w;
            }
            if s.p.y < 0.03 {
                s.p.y = top_y + 0.3;
            }
        }

        if time >= self.next_burst {
            self.next_burst = time + rng.range(6.0, 15.0);
            let ox = rng.range(-self.bounds.half_w, self.bounds.half_w) * 0.9;
            let oz = rng.range(-0.6, 1.4);
            let mut o = v3(ox, 0.05, oz);
            o.y += self.seabed.height(o.x, o.z);
            let mut delay: f32 = 0.0;
            for _ in 0..(4 + rng.int(6)) {
                let dx = rng.range(-0.05, 0.05);
                let dz = rng.range(-0.05, 0.05);
                let v = rng.range(0.28, 0.5);
                let ph = rng.range(0.0, TAU);
                let size = rng.range(0.15, 0.8);
                self.bubbles.push(Bubble { p: o + v3(dx, 0.0, dz), v, ph, size, delay });
                delay += rng.range(0.1, 0.45);
            }
        }
        let mut k = 0;
        while k < self.bubbles.len() {
            let b = &mut self.bubbles[k];
            if b.delay > 0.0 {
                b.delay -= h;
            } else {
                b.p.y += b.v * h;
                b.p.x += 0.07 * (time * 3.1 + b.ph).sin() * h;
                b.size += 0.06 * h;
            }
            if b.p.y > top_y + 0.3 {
                self.bubbles.remove(k);
            } else {
                k += 1;
            }
        }
    }

    fn set_flight_chars(&mut self, chars: f32) {
        self.flight.chars = mx(chars, 0.0);
    }

    fn look(&mut self, time: f32) {
        // the eye drifts a little, enough for the layers to slide over each other
        self.cam.pos.x = 0.22 * (time * 0.045).sin();
        self.cam.pos.y = 0.45 + 0.03 * (time * 0.037).sin();
        let per_unit = self.cam.focal * self.cam.aspect / mx(self.bounds.eye.z, 1.0);
        self.cam.pos += self.flight.offset(time, per_unit, f32::INFINITY, 0.1, 0.3);
    }

    fn draw(&mut self, buf: &mut CellBuffer, time: f32, who: Who, cast: Cast, silt: Cast) {
        self.draw_seabed(buf);
        self.anemone.draw(buf, &self.cam);
        cast(buf, &self.cam);
        self.draw_corals(buf, time, who.school);
        self.draw_snow(buf, time);
        silt(buf, &self.cam);
        self.draw_bubbles(buf);
    }

    fn resolve(&self, buf: &mut CellBuffer, c: usize, r: usize, time: f32, who: Who) -> bool {
        let i = r * self.cols + c;
        match buf.mat[i] {
            mat::EMPTY => {
                (buf.glyph[i], buf.color[i]) = self.background(c, r, time);
                false
            }
            mat::SAND => {
                let (mut g, mut col) = self.sand(buf, c, r, i, time, who);
                if g == 0 {
                    (g, col) = self.background(c, r, time);
                }
                buf.glyph[i] = g;
                buf.color[i] = col;
                false
            }
            mat::ARM => {
                let l = buf.lum[i];
                let e = buf.rim(c, r);
                if e.edge {
                    let p = buf.par[i];
                    let g = if e.gx.abs() + e.gy.abs() < 0.5 {
                        stroke_glyph(p.y, p.z)
                    } else {
                        rim_glyph(e.gx, e.gy, false)
                    };
                    let lb = mx(l, 0.17);
                    buf.glyph[i] = g;
                    buf.color[i] =
                        lerp3(anemone::DIM_TINT, anemone::TIP_TINT, smooth(0.15, 0.7, lb)) * (0.3 + 0.7 * lb);
                    return true;
                }
                if l < 0.09 {
                    buf.glyph[i] = 0;
                    buf.color[i] = V3::ZERO;
                    return false;
                }
                let n = anemone::RAMP.len();
                let k = ((l.powf(0.8) * n as f32) as usize).min(n - 1);
                buf.glyph[i] = anemone::RAMP[k];
                buf.color[i] = lerp3(anemone::DIM_TINT, anemone::TIP_TINT, smooth(0.1, 0.65, l)) * (0.3 + 0.72 * l);
                true
            }
            _ => false,
        }
    }
}

fn make_coral(rng: &mut Rng, base: V3, height: f32) -> Coral {
    let ph = rng.range(0.0, TAU);
    let tint = lerp3(rgb(226.0, 62.0, 84.0), rgb(236.0, 96.0, 60.0), rng.uni());
    let mut c = Coral { segs: Vec::new(), tips: Vec::new(), ph, tint, foot: base.y };
    fn grow(c: &mut Coral, rng: &mut Rng, p: V3, ang: f32, len: f32, depth: i32) {
        let dz = rng.range(-0.12, 0.12);
        let q = p + v3(ang.sin(), ang.cos(), dz) * len;
        c.segs.push((p, q));
        if depth == 0 {
            c.tips.push(q);
            return;
        }
        let kids = if rng.uni() < 0.25 { 3 } else { 2 };
        for k in 0..kids {
            let spread = (k as f32 / (kids - 1) as f32 - 0.5) * 1.1;
            let a = ang * 0.75 + spread + rng.range(-0.2, 0.2);
            let l = len * rng.range(0.62, 0.8);
            grow(c, rng, q, a, l, depth - 1);
        }
    }
    let ang = rng.range(-0.15, 0.15);
    grow(&mut c, rng, base, ang, height * 0.3, 3);
    c
}
