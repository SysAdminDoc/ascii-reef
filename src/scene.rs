//! Port of parity/swift/Scene.swift: everything in the water, and the
//! pass that turns it into characters.

use crate::anemone::{self, Anemone};
use crate::cellbuffer::{mat, rim_glyph, stroke_glyph, CellBuffer};
use crate::core::*;
use crate::fish::{self, Fish, SwimBounds};

#[derive(Clone, Copy)]
struct Snow {
    p: V3,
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

struct Coral {
    segs: Vec<(V3, V3)>,
    tips: Vec<V3>,
    ph: f32,
    tint: V3,
}

pub struct ReefScene {
    pub cols: usize,
    pub rows: usize,
    pub buf: CellBuffer,
    pub cam: Camera,
    pub time: f32,
    pub show_hud: bool,

    pub fish: Fish,
    pub anemone: Anemone,
    pub char_count: usize,
    /// frames shown a second, for the status line (0: not known yet)
    pub fps: f32,
    /// the time, drawn top right (None: no clock)
    pub clock: Option<String>,

    /// rgb + glyph index (0 = nothing, otherwise ASCII code - 32), one per cell
    pub cells: Vec<u8>,
    /// soft light around the characters, rgba per cell
    pub glow: Vec<u8>,

    rng: Rng,
    snow: Vec<Snow>,
    bubbles: Vec<Bubble>,
    corals: Vec<Coral>,
    next_burst: f32,
    acc: f32,
    vis_w: f32,
    top_y: f32,
    bounds: SwimBounds,
    glow_a: Vec<V3>,
    glow_b: Vec<V3>,
}

/// Mixed into the seed for the dice that place a scattered fish, the same
/// constant as upstream's `seed ^ 0x5CA77E2`. The places differ from
/// upstream's all the same: its dice place the crab first, and `scatter`
/// picks x within the view (see `Fish::scatter`).
const SCATTER_DICE: u64 = 0x05CA_77E2;

impl ReefScene {
    /// The scene for a seed, with the fish at the one place it always
    /// starts (what the parity test checks against the Swift original).
    pub fn new(cols: usize, rows: usize, cell_aspect: f32, seed: u64) -> ReefScene {
        ReefScene::build(cols, rows, cell_aspect, seed, false, 0.0)
    }

    /// The same scene, but the fish starts anywhere it might swim, down to
    /// `lowest` (see `set_lowest`). It throws dice of its own for that, so
    /// the anemone, the sea fans and the snow are the ones `new` makes for
    /// the seed.
    pub fn scattered(cols: usize, rows: usize, cell_aspect: f32, seed: u64, lowest: f32) -> ReefScene {
        ReefScene::build(cols, rows, cell_aspect, seed, true, lowest)
    }

    /// How far down the fish swims, 0..=1: 0 is all the way to the sand,
    /// 1 keeps it at the top of its range.
    pub fn lowest(&self) -> f32 {
        self.bounds.lowest
    }

    pub fn set_lowest(&mut self, v: f32) {
        // NaN would get past the clamp and into every height the fish picks
        if !v.is_nan() {
            self.bounds.lowest = clampf(v, 0.0, 1.0);
        }
    }

    fn build(cols: usize, rows: usize, cell_aspect: f32, seed: u64, scattered: bool, lowest: f32) -> ReefScene {
        let cols = cols.max(8);
        let rows = rows.max(4);
        let mut rng = Rng::new(seed);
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
        let anemone = Anemone::new(rx, 0.7, (36.0 * rx / 0.9) as usize, &mut rng);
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
        };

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
        let spots: &[f32] = if landscape { &[-1.0, 1.0, -1.75] } else { &[-1.0, 1.0] };
        let mut corals = Vec::new();
        for &side in spots {
            let x = side * (rx + rng.range(0.45, 0.8));
            if x.abs() > vis_w * 0.5 + 0.2 {
                continue;
            }
            let z = rng.range(-0.3, 0.3);
            let height = rng.range(0.42, 0.66);
            corals.push(make_coral(&mut rng, v3(x, 0.0, z), height));
        }

        let n = cols * rows;
        let mut scene = ReefScene {
            cols,
            rows,
            buf: CellBuffer::new(cols, rows),
            cam,
            time: 0.0,
            show_hud: true,
            fish: Fish::new(),
            anemone,
            char_count: 0,
            fps: 0.0,
            clock: None,
            cells: vec![0; n * 4],
            glow: vec![0; n * 4],
            rng,
            snow,
            bubbles: Vec::new(),
            corals,
            next_burst: 5.0,
            acc: 0.0,
            vis_w,
            top_y,
            bounds,
            glow_a: vec![V3::ZERO; n],
            glow_b: vec![V3::ZERO; n],
        };
        scene.fish.pos = v3(rx * 0.9, 1.5, 0.6);
        scene.set_lowest(lowest);
        if scattered {
            let mut dice = Rng::new(seed ^ SCATTER_DICE);
            let b = scene.bounds;
            scene.fish.scatter(&mut dice, &b);
        }
        // let the arms settle before the first frame
        for _ in 0..90 {
            scene.tick(1.0 / 60.0);
        }
        scene
    }

    // simulation

    pub fn advance(&mut self, dt: f32) {
        self.acc += mn(mx(dt, 0.0), 0.1);
        let h: f32 = 1.0 / 60.0;
        while self.acc >= h {
            self.acc -= h;
            self.tick(h);
        }
    }

    fn tick(&mut self, h: f32) {
        self.time += h;
        let time = self.time;
        self.fish.update(h, time, &mut self.rng, &self.bounds);
        self.anemone.step(h, time, &self.fish);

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
            let rng = &mut self.rng;
            self.next_burst = time + rng.range(6.0, 15.0);
            let ox = rng.range(-self.bounds.half_w, self.bounds.half_w) * 0.9;
            let oz = rng.range(-0.6, 1.4);
            let o = v3(ox, 0.05, oz);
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

    // drawing

    pub fn render(&mut self) {
        // the eye drifts a little, enough for the layers to slide over each other
        self.cam.pos.x = 0.22 * (self.time * 0.045).sin();
        self.cam.pos.y = 0.45 + 0.03 * (self.time * 0.037).sin();

        self.buf.clear();
        self.anemone.draw(&mut self.buf, &self.cam);
        self.fish.draw(&mut self.buf, &self.cam, self.time);
        self.draw_corals();
        self.draw_particles();
        self.resolve();
        if self.show_hud {
            self.draw_hud();
        }
        self.draw_clock();
        self.pack();
    }

    fn draw_corals(&mut self) {
        let time = self.time;
        let cam = &self.cam;
        let buf = &mut self.buf;
        let (fish_pos, fish_vel) = (self.fish.pos, self.fish.vel);
        // Where a point of a sea fan is now. It sways with the water and,
        // like the arms of the anemone, goes along with the water the fish
        // drags past. The higher up the fan, the more it gives; the foot
        // stays put.
        let swayed = |p: V3, ph: f32| {
            let near = (-length_squared(p - fish_pos) / 0.2).exp();
            p + v3(0.05 * p.y * (time * 0.6 + ph + p.y * 2.0).sin(), 0.0, 0.0) + fish_vel * (near * 0.5 * p.y)
        };
        for c in &self.corals {
            for &(a0, b0) in &c.segs {
                let a = cam.project(swayed(a0, c.ph));
                let b = cam.project(swayed(b0, c.ph));
                let lit = (0.35 + 0.9 * b0.y) * fog(b.z);
                buf.stroke(a, b, c.tint * mn(lit, 0.85), 0);
            }
            for (i, &t) in c.tips.iter().enumerate() {
                let p = cam.project(swayed(t, c.ph) + v3(0.0, 0.02, 0.0));
                let lit = mn((0.5 + 0.9 * t.y) * fog(p.z), 1.0);
                buf.plot(v3(p.x, p.y, p.z - 0.01), if i % 3 == 0 { b'o' } else { b'*' }, c.tint * lit);
            }
        }
    }

    fn draw_particles(&mut self) {
        let time = self.time;
        let cam = &self.cam;
        let buf = &mut self.buf;
        let blue = rgb(104.0, 160.0, 250.0);
        for s in &self.snow {
            let p = cam.project(s.p);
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
        let pale = rgb(170.0, 214.0, 255.0);
        for b in self.bubbles.iter().filter(|b| b.delay <= 0.0) {
            let p = cam.project(b.p);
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

    /// What shows through where nothing was drawn: shafts of light and the
    /// dotted sand.
    #[inline(always)]
    fn background(&self, c: usize, r: usize) -> (u8, V3) {
        let cam = &self.cam;
        let time = self.time;
        let dr = r as f32 + 0.5 - cam.cy;
        if dr > 0.6 && (c & 1) == 0 {
            let zd = cam.focal * cam.pos.y / dr;
            if zd < 24.0 {
                let wx = cam.pos.x + (c as f32 + 0.5 - cam.cx) / (cam.focal * cam.aspect) * zd;
                let wz = cam.pos.z - zd;
                let mut b = 0.2 + 0.8 * vnoise(wx * 1.25 + time * 0.07, wz * 1.25 - time * 0.05);
                b *= smooth(24.0, 8.0, zd);
                // it is dark under the anemone
                let ex = wx / (self.anemone.rx * 1.25);
                let ez = wz / 1.0;
                b *= 0.15 + 0.85 * smooth(0.45, 1.25, (ex * ex + ez * ez).sqrt());
                if b > 0.1 {
                    let g = if b > 0.52 { b':' } else { b'.' };
                    return (g, v3(0.56, 0.58, 0.68) * (0.3 + 0.55 * b));
                }
            }
        }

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

    fn resolve(&mut self) {
        let mut n = 0;
        let arm_n = anemone::RAMP.len() as f32;
        let body_n = fish::RAMP.len() as f32;
        for r in 0..self.rows {
            for c in 0..self.cols {
                let i = r * self.cols + c;
                match self.buf.mat[i] {
                    mat::EMPTY => {
                        let (g, col) = self.background(c, r);
                        self.buf.glyph[i] = g;
                        self.buf.color[i] = col;
                    }
                    mat::DIRECT => {
                        n += 1;
                    }
                    mat::BODY => {
                        n += 1;
                        let l = self.buf.lum[i];
                        let (base, mark) = fish::skin(self.buf.par[i]);
                        let (g, col) = match mark {
                            // the dark edge of a bar
                            3 => (b'|', base * (0.45 + 0.5 * l)),
                            4 => (b'_', base * (0.5 + 0.5 * l)),
                            2 => (b'@', base),
                            1 => (b'0', base * mn(1.0, 0.6 + 0.6 * l)),
                            _ => {
                                let e = self.buf.rim(c, r);
                                if e.edge && l < 0.5 {
                                    (rim_glyph(e.gx, e.gy, true), base * (0.3 + 0.6 * l))
                                } else {
                                    let k = ((l.powf(0.85) * body_n) as usize).min(fish::RAMP.len() - 1);
                                    (fish::RAMP[k], base * (0.36 + 0.7 * l))
                                }
                            }
                        };
                        self.buf.glyph[i] = g;
                        self.buf.color[i] = col;
                    }
                    mat::ARM => {
                        let l = self.buf.lum[i];
                        let e = self.buf.rim(c, r);
                        if e.edge {
                            n += 1;
                            let p = self.buf.par[i];
                            let g = if e.gx.abs() + e.gy.abs() < 0.5 {
                                stroke_glyph(p.y, p.z)
                            } else {
                                rim_glyph(e.gx, e.gy, false)
                            };
                            let lb = mx(l, 0.17);
                            self.buf.glyph[i] = g;
                            self.buf.color[i] =
                                lerp3(anemone::DIM_TINT, anemone::TIP_TINT, smooth(0.15, 0.7, lb)) * (0.3 + 0.7 * lb);
                        } else if l < 0.09 {
                            self.buf.glyph[i] = 0;
                            self.buf.color[i] = V3::ZERO;
                        } else {
                            n += 1;
                            let k = ((l.powf(0.8) * arm_n) as usize).min(anemone::RAMP.len() - 1);
                            self.buf.glyph[i] = anemone::RAMP[k];
                            self.buf.color[i] =
                                lerp3(anemone::DIM_TINT, anemone::TIP_TINT, smooth(0.1, 0.65, l)) * (0.3 + 0.72 * l);
                        }
                    }
                    _ => {}
                }
            }
        }
        self.char_count = n;
    }

    /// The status line, `tail 1.3 Hz   speed 0.46   chars 3995   30 fps`
    /// (the frame rate once `fps` is known).
    pub fn hud_text(&self) -> String {
        let mut text = format!(
            "tail {:.1} Hz   speed {:.2}   chars {}",
            self.fish.hz as f64, self.fish.speed as f64, self.char_count
        );
        if self.fps > 0.0 {
            text += &format!("   {:.0} fps", self.fps as f64);
        }
        text
    }

    fn draw_hud(&mut self) {
        if !(self.rows > 24 && self.cols > 60) {
            return;
        }
        let text = self.hud_text();
        let row = 2;
        let tint = v3(0.50, 0.55, 0.63);
        for (col, b) in (4..self.cols - 1).zip(text.bytes()) {
            let i = row * self.cols + col;
            self.buf.glyph[i] = if b == 32 { 0 } else { b };
            self.buf.color[i] = tint;
        }
    }

    /// The most columns the status line can reach: every cell drawn and the
    /// frame rate shown with three digits.
    fn hud_widest(&self) -> usize {
        let cells = (self.cols * self.rows).to_string().len();
        let text = format!(
            "tail {:.1} Hz   speed {:.2}   chars {}   999 fps",
            self.fish.hz as f64,
            self.fish.speed as f64,
            "9".repeat(cells)
        );
        4 + text.len()
    }

    /// The clock, right-aligned on the status line's row with the same
    /// margin, or a row lower where the status line could come near it.
    /// That goes by the widest the status line can get, so the clock doesn't
    /// hop between rows as its numbers change.
    fn draw_clock(&mut self) {
        let Some(text) = self.clock.clone() else { return };
        if !(self.rows > 24 && self.cols > 60) {
            return;
        }
        let end = self.cols - 4;
        let Some(start) = end.checked_sub(text.len()).filter(|&s| s >= 4) else { return };
        let row = if self.show_hud && self.hud_widest() + 6 > start { 3 } else { 2 };
        let tint = v3(0.50, 0.55, 0.63);
        // with a blank cell either side, so a light ray never runs into the time
        let padded = std::iter::once(32).chain(text.bytes()).chain(std::iter::once(32));
        for (col, b) in (start - 1..=end).zip(padded) {
            let i = row * self.cols + col;
            self.buf.glyph[i] = if b == 32 { 0 } else { b };
            self.buf.color[i] = tint;
        }
    }

    fn pack(&mut self) {
        let n = self.cols * self.rows;
        for i in 0..n {
            let g = self.buf.glyph[i];
            let c = self.buf.color[i];
            self.cells[i * 4] = (clamp01(c.x) * 255.0) as u8;
            self.cells[i * 4 + 1] = (clamp01(c.y) * 255.0) as u8;
            self.cells[i * 4 + 2] = (clamp01(c.z) * 255.0) as u8;
            self.cells[i * 4 + 3] = if g > 32 && g < 127 { g - 32 } else { 0 };
            self.glow_a[i] = c * ink(g);
        }
        // blur: wide across, narrow down (cells are twice as tall as wide)
        let (cols, rows) = (self.cols, self.rows);
        blur_h(&self.glow_a, &mut self.glow_b, cols, rows, 3);
        blur_h(&self.glow_b, &mut self.glow_a, cols, rows, 2);
        blur_v(&self.glow_a, &mut self.glow_b, cols, rows, 1);
        blur_v(&self.glow_b, &mut self.glow_a, cols, rows, 1);
        for i in 0..n {
            let c = self.glow_a[i];
            self.glow[i * 4] = (clamp01(c.x) * 255.0) as u8;
            self.glow[i * 4 + 1] = (clamp01(c.y) * 255.0) as u8;
            self.glow[i * 4 + 2] = (clamp01(c.z) * 255.0) as u8;
            self.glow[i * 4 + 3] = 255;
        }
    }

    /// The frame as plain text (for tests and curiosity).
    pub fn text(&self) -> String {
        let mut out = String::with_capacity((self.cols + 1) * self.rows);
        for r in 0..self.rows {
            for c in 0..self.cols {
                let g = self.buf.glyph[r * self.cols + c];
                out.push(if g > 32 && g < 127 { g as char } else { ' ' });
            }
            out.push('\n');
        }
        out
    }
}

fn make_coral(rng: &mut Rng, base: V3, height: f32) -> Coral {
    let ph = rng.range(0.0, TAU);
    let tint = lerp3(rgb(226.0, 62.0, 84.0), rgb(236.0, 96.0, 60.0), rng.uni());
    let mut c = Coral { segs: Vec::new(), tips: Vec::new(), ph, tint };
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

#[inline(always)]
fn ink(g: u8) -> f32 {
    match g {
        0 | 32 => 0.0,
        46 | 44 | 39 | 96 => 0.3, // . , ' `
        45 | 95 | 58 | 59 | 47 | 92 | 124 | 40 | 41 | 43 | 61 | 42 => 0.6,
        _ => 1.0,
    }
}

fn blur_h(src: &[V3], dst: &mut [V3], cols: usize, rows: usize, rad: i64) {
    let k = 1.0 / (2 * rad + 1) as f32;
    let last = cols as i64 - 1;
    for r in 0..rows {
        let o = r * cols;
        let mut sum = V3::ZERO;
        for c in -rad..=rad {
            sum += src[o + c.clamp(0, last) as usize];
        }
        for c in 0..cols as i64 {
            dst[o + c as usize] = sum * k;
            sum += src[o + (c + rad + 1).min(last) as usize] - src[o + (c - rad).max(0) as usize];
        }
    }
}

fn blur_v(src: &[V3], dst: &mut [V3], cols: usize, rows: usize, rad: i64) {
    let k = 1.0 / (2 * rad + 1) as f32;
    let last = rows as i64 - 1;
    for c in 0..cols {
        let mut sum = V3::ZERO;
        for r in -rad..=rad {
            sum += src[r.clamp(0, last) as usize * cols + c];
        }
        for r in 0..rows as i64 {
            dst[r as usize * cols + c] = sum * k;
            sum += src[(r + rad + 1).min(last) as usize * cols + c] - src[(r - rad).max(0) as usize * cols + c];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_has_a_fish_and_an_anemone() {
        let mut s = ReefScene::new(190, 62, 2.0, 7);
        for _ in 0..60 {
            s.advance(1.0 / 30.0);
        }
        s.render();
        let text = s.text();
        assert!(s.char_count > 1000, "only {} characters", s.char_count);
        // anemone ramp and fish ramp both show up
        assert!(text.contains(':') && text.contains('0'));
        assert!(fish::RAMP.iter().any(|&g| text.as_bytes().contains(&g)));
        assert!(text.contains("tail ") && text.contains("chars "));
        assert!(s.fish.pos.x.is_finite() && s.fish.pos.y.is_finite() && s.fish.pos.z.is_finite());
    }

    #[test]
    fn same_seed_same_frame() {
        let mut a = ReefScene::new(120, 40, 2.0, 99);
        let mut b = ReefScene::new(120, 40, 2.0, 99);
        for _ in 0..45 {
            a.advance(1.0 / 30.0);
            b.advance(1.0 / 30.0);
        }
        a.render();
        b.render();
        assert_eq!(a.cells, b.cells);
        assert_eq!(a.glow, b.glow);
    }

    #[test]
    fn hud_hides_on_small_grids_and_when_off() {
        let mut s = ReefScene::new(40, 14, 2.0, 1);
        s.render();
        assert!(!s.text().contains("tail"));
        let mut s = ReefScene::new(190, 62, 2.0, 1);
        s.show_hud = false;
        s.render();
        assert!(!s.text().contains("tail"));
    }

    #[test]
    fn the_clock_sits_top_right_only_when_asked() {
        let mut s = ReefScene::new(190, 62, 2.0, 1);
        s.render();
        let plain: Vec<String> = s.text().lines().map(String::from).collect();
        s.clock = Some("9:41 PM".into());
        s.render();
        let rows: Vec<String> = s.text().lines().map(String::from).collect();
        // on the status line's row, 4 columns in from the right like the
        // status line from the left, and nothing else changes
        assert!(rows[2].starts_with("    tail ") && rows[2].ends_with("9:41 PM    "), "{:?}", rows[2]);
        for (r, (a, b)) in plain.iter().zip(&rows).enumerate() {
            if r != 2 {
                assert_eq!(a, b, "row {r}");
            }
        }
        // without the status line it keeps its place
        s.show_hud = false;
        s.render();
        let row = s.text().lines().nth(2).unwrap().to_string();
        assert!(row.ends_with("9:41 PM    ") && !row.contains("tail"), "{row:?}");
        // a blank cell either side of it, whatever the scene draws there
        let cols = s.cols;
        s.buf.glyph[2 * cols..3 * cols].fill(b'/');
        s.draw_clock();
        let row: String =
            s.buf.glyph[2 * cols..3 * cols].iter().map(|&g| if g == 0 { ' ' } else { g as char }).collect();
        assert!(row.ends_with("/ 9:41 PM ///") && row.starts_with("////"), "{row:?}");
        // where the status line could come near it, it drops a row, with the
        // frame rate measured or not yet (62 columns: the time starts at
        // column 50, which the status line nearly reaches with a frame rate)
        for fps in [0.0, 30.0] {
            let mut s = ReefScene::new(62, 30, 2.0, 1);
            s.fps = fps;
            s.clock = Some("12:59 AM".into());
            s.render();
            let rows: Vec<String> = s.text().lines().map(String::from).collect();
            assert!(rows[3].ends_with("12:59 AM    ") && !rows[2].contains("AM"), "{:?} {:?}", rows[2], rows[3]);
            s.fps = 999.0;
            assert!(4 + s.hud_text().len() <= s.hud_widest(), "{}", s.hud_text());
        }
        // too small for it, like the status line
        let mut s = ReefScene::new(40, 14, 2.0, 1);
        s.clock = Some("9:41 PM".into());
        s.render();
        assert!(!s.text().contains("9:41"));
    }

    #[test]
    fn tiny_and_portrait_grids_work() {
        for (c, r) in [(1, 1), (8, 4), (38, 14), (60, 190), (400, 120)] {
            let mut s = ReefScene::new(c, r, 2.0, 3);
            s.advance(0.5);
            s.render();
            assert_eq!(s.cells.len(), s.cols * s.rows * 4);
        }
    }

    #[test]
    fn long_runs_stay_finite() {
        let mut s = ReefScene::new(160, 50, 2.0, 11);
        for _ in 0..(30 * 240) {
            s.advance(1.0 / 30.0);
        }
        s.render();
        let f = &s.fish;
        assert!(f.pos.x.is_finite() && f.pos.y.is_finite() && f.pos.z.is_finite());
        assert!(s.char_count > 500);
    }

    #[test]
    fn a_scattered_fish_starts_somewhere_new_for_each_seed() {
        // seeds like the saver's (random, 1 to 2^63 - 1); `Rng::new` folds
        // some pairs of small neighbors together (its `| 1`), as Swift's does
        let seeds =
            [6_168_680_868_707_000_123, 507_432_205_954_554_353, 3_141_592_653_589_793, 2_718_281_828_459, 77_777, 42];
        let starts: Vec<V3> =
            seeds.iter().map(|&seed| ReefScene::scattered(190, 62, 2.0, seed, 0.0).fish.pos).collect();
        for (i, a) in starts.iter().enumerate() {
            for b in &starts[i + 1..] {
                assert!(length(*a - *b) > 0.05, "{a:?} and {b:?}");
            }
        }
        // the same seed puts it in the same place
        assert_eq!(ReefScene::scattered(190, 62, 2.0, seeds[3], 0.0).fish.pos, starts[3]);
        // and `new` keeps the one start the parity test checks
        assert_eq!(ReefScene::new(190, 62, 2.0, seeds[0]).fish.pos, ReefScene::new(190, 62, 2.0, seeds[1]).fish.pos);
        assert!(length(ReefScene::new(190, 62, 2.0, seeds[0]).fish.pos - starts[0]) > 0.05);
    }

    #[test]
    fn a_scattered_scene_is_the_same_reef_and_the_fish_stays_in_view() {
        for seed in [6_168_680_868_707_000_123, 3_141_592_653_589_793, 77_777] {
            for (c, r) in [(190, 62), (60, 190), (120, 40)] {
                for lowest in [0.0, 1.0] {
                    let a = ReefScene::new(c, r, 2.0, seed);
                    let mut b = ReefScene::scattered(c, r, 2.0, seed, lowest);
                    let what = format!("seed {seed} {c}x{r} lowest {lowest}");
                    assert!(a.snow.iter().zip(&b.snow).all(|(x, y)| x.p == y.p), "{what}");
                    assert_eq!(a.corals.len(), b.corals.len(), "{what}");
                    assert_eq!(a.anemone.arms.len(), b.anemone.arms.len(), "{what}");
                    assert!(a
                        .anemone
                        .arms
                        .iter()
                        .zip(&b.anemone.arms)
                        .all(|(x, y)| x.root == y.root && x.rest == y.rest));
                    // the start the scene's own dice give: in view, as high as
                    // `lowest` allows and no higher than the ceiling
                    let bounds = b.bounds;
                    let mut f = Fish::new();
                    f.scatter(&mut Rng::new(seed ^ SCATTER_DICE), &bounds);
                    let at = f.pos;
                    assert_eq!(bounds.fit(at, 0.9).x, at.x, "{what}: {at:?}");
                    assert!(at.z >= bounds.z_lo && at.z <= bounds.z_hi, "{what}: {at:?}");
                    let (bed, top) = (bounds.bed(at.x, at.z), bounds.ceiling(at.z));
                    assert!(at.y >= lerp(bed, top, lowest) - 1e-4 && at.y <= top + 1e-4, "{what}: {at:?}");
                    // and it stays over the sand and in view for a minute
                    for k in 0..(30 * 60) {
                        b.advance(1.0 / 30.0);
                        let q = b.fish.pos;
                        assert!(q.y > 0.0 && q.y < bounds.top + 0.3, "{what}, frame {k}: {q:?}");
                        assert!(q.x.abs() < bounds.half_w + 0.5, "{what}, frame {k}: {q:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn scattered_starts_spread_out_instead_of_piling_on_the_edges() {
        let b = ReefScene::new(190, 62, 2.0, 7).bounds;
        let (mut on_side, mut on_top) = (0, 0);
        let n = 400;
        for k in 0..n {
            let mut f = Fish::new();
            f.scatter(&mut Rng::new(k * 1_000_003 + 12_345), &b);
            let p = f.pos;
            let edge = b.fit(v3(b.half_w, 0.0, p.z), 0.9).x;
            if (p.x.abs() - edge).abs() < 1e-4 {
                on_side += 1;
            }
            if (p.y - b.ceiling(p.z)).abs() < 1e-4 {
                on_top += 1;
            }
        }
        // a pick on a clamp's edge would be one in several; a spread one hardly ever
        assert!(on_side * 20 < n, "{on_side} of {n} starts on the side of the view");
        assert!(on_top * 20 < n, "{on_top} of {n} starts at the ceiling");
    }

    #[test]
    fn the_fish_swims_down_as_far_as_lowest_lets_it() {
        // upstream 1.0.4: at 0 it goes down to the sand (the bed is 0.30 off
        // the anemone); at 1 every place it picks stays at the top of its
        // range, 1.05 and up on a wide screen
        let lowest_y = |lowest: f32| {
            let mut s = ReefScene::new(190, 62, 2.0, 3_141_592_653_589_793);
            s.set_lowest(lowest);
            let mut lo = f32::MAX;
            for _ in 0..(30 * 300) {
                s.advance(1.0 / 30.0);
                lo = lo.min(s.fish.pos.y);
            }
            lo
        };
        let (down, up) = (lowest_y(0.0), lowest_y(1.0));
        assert!(down < 0.6, "at 0 the fish never got lower than {down}");
        // at 1 the lowest it means to go is where it looks through the
        // glass, a third of the way up from eye level at its nearest
        let b = ReefScene::new(190, 62, 2.0, 7).bounds;
        let near = mn(2.35, b.eye.z * (1.0 - 0.86 / b.half_w));
        let glass = b.eye.y + (b.top - b.eye.y) * ((b.eye.z - near) / b.eye.z) * 0.3;
        assert!(up > mn(glass, 1.05) - 0.1, "at 1 the fish still went down to {up} (the glass {glass})");
        // every place it picks: from the bed up at 0, the top of the range at 1
        let mut b = b;
        let p = v3(2.0, 1.4, 0.5);
        let close = |a: V3, b: V3| length(a - b) < 1e-5;
        b.lowest = 1.0;
        for u in [0.0, 0.3, 0.999] {
            assert!(close(b.level(p, u), p), "{u}: {:?}", b.level(p, u));
        }
        b.lowest = 0.0;
        assert_eq!(b.level(p, 0.0).y, b.bed(p.x, p.z));
        assert!(close(b.level(p, 1.0), p));
        b.lowest = 0.5;
        assert_eq!(b.level(p, 0.0).y, lerp(b.bed(p.x, p.z), p.y, 0.5));
        let mut s = ReefScene::new(190, 62, 2.0, 7);
        s.set_lowest(7.0);
        assert_eq!(s.lowest(), 1.0);
        s.set_lowest(-1.0);
        assert_eq!(s.lowest(), 0.0);
        s.set_lowest(0.4);
        s.set_lowest(f32::NAN);
        assert_eq!(s.lowest(), 0.4, "NaN leaves it as it was");
    }

    #[test]
    fn the_status_line_shows_the_frame_rate_once_known() {
        let mut s = ReefScene::new(190, 62, 2.0, 7);
        assert!(!s.hud_text().contains("fps"));
        s.fps = 29.6;
        let text = s.hud_text();
        assert!(text.starts_with("tail ") && text.ends_with(&format!("chars {}   30 fps", s.char_count)), "{text}");
    }
}
