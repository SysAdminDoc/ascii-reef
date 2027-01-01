//! Port of parity/swift/Reef.swift: the open reef, an anemone on a rise
//! in the sand, sea fans beside it, shafts of light in dark water.

use std::cell::OnceCell;
use std::rc::Rc;

use crate::anemone::{self, Anemone};
use crate::cellbuffer::{mat, rim_glyph, stroke_glyph, CellBuffer};
use crate::core::*;
use crate::creature::{Mover, Realm};
use crate::flight::Flight;
use crate::habitat::{Cast, Eye, Grid, Habitat, Place, Scenery, ScenerySet};
use crate::light::{FloorShade, Shaded, ShadowMap};
use crate::room::{Landmark, LandmarkKind, Plan, Room, Solids};
use crate::seabed::Seabed;

pub static PLACE: Place = Place {
    title: "Reef",
    tab: "Reef",
    about:
        "The open reef: a clownfish's anemone on a rise in the sand, sea fans beside it, shafts of light in dark water.",
    has_floor: true,
    knobs: &[],
};

/// how far the flight takes the eye up
const RISE: f32 = 0.3;
/// how much of its light the sand keeps in full shadow, and how many times
/// over the anemone and the fans count
const SHADOWED: f32 = 0.2;
const DEEP: f32 = 2.0;
/// how far from the eye the sand goes into the haze, and the light coming down
/// through the water is seen
const FAR: f32 = 12.5;
/// the object id of the first sea fan; the others follow
const FAN_OID: usize = 90;

/// how far the sand is drawn on at a time from this far off
#[inline(always)]
fn stride(d: f32) -> f32 {
    mx(0.03, d * 0.015)
}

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

/// A sea fan: its branches and knobs as they rest, and for each end of a branch
/// and each knob, in that order, how far those that came through it have bent
/// it; `mid` and `span` the ball round it.
pub(crate) struct Coral {
    segs: Vec<(V3, V3)>,
    tips: Vec<V3>,
    ph: f32,
    tint: V3,
    foot: f32,
    bend: Vec<V3>,
    mid: V3,
    span: f32,
    /// where those near enough in the last step for their wake or their body
    /// to reach it were, and how they went
    near: Vec<(V3, V3)>,
}

pub struct Reef {
    seabed: Rc<Seabed>,
    room: Rc<Room>,
    pub(crate) anemone: Anemone,
    eye: Eye,
    /// how far the lanes of light have moved on screen since the first frame
    lanes: (f32, f32),
    grid: Grid,
    pub(crate) snow: Vec<Snow>,
    bubbles: Vec<Bubble>,
    pub(crate) corals: Vec<Coral>,
    next_burst: f32,
    vis_w: f32,
    top_y: f32,
    /// half the width of the picture at the anemone's depth
    half_w: f32,
    /// how far the flight takes the eye down, no nearer the dunes in front of
    /// it than 0.06
    sink: f32,
    /// what the anemone and the sea fans keep of the light from the sand,
    /// worked out when it is first drawn
    shade: OnceCell<FloorShade>,
}

impl Reef {
    pub fn new(grid: Grid, seed: u64, rng: &mut Rng, hidden: ScenerySet) -> Reef {
        let (cols, rows, cell_aspect) = (grid.cols, grid.rows, grid.cell_aspect);
        let mut cam = Camera::default();
        // Fit the view: a landscape screen shows more water to the sides,
        // a portrait one more water above.
        let grid_aspect = grid.aspect();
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
        let seabed = Rc::new(Seabed::new(rx, 0.7, seed, alone));
        let anemone = Anemone::new(&seabed, if alone { 0 } else { (36.0 * rx / 0.9) as usize }, rng);
        let half_w = mn(vis_w * 0.5, 3.8);
        let eye = cam.pos;
        // as near as it comes, its feet are on the bottom row of the grid
        let rows_below = mx(rows as f32 - cam.cy - 0.5, 1.0);
        let z_front = clampf(cam.pos.z - 0.48 * cam.focal / rows_below - 0.05, 1.1, 2.0);
        // behind the anemone, as far to the side as the whole crab is in view there
        let z: f32 = -1.1;
        let reach = mx(half_w * (eye.z - z) / eye.z - 0.42, 0.3);
        let mut landmarks = vec![
            Landmark::new(LandmarkKind::Start(Realm::Water), v3(rx * 0.9, 1.5, 0.6)),
            Landmark::new(LandmarkKind::Start(Realm::Floor), v3(-0.8 * reach, 0.0, z)),
        ];
        if !seabed.bare {
            landmarks.push(Landmark {
                across: (seabed.rx, seabed.rz),
                high: seabed.height(0.0, 0.0),
                ..Landmark::new(LandmarkKind::Shelter, V3::ZERO)
            });
        }
        // the highest of the sand in front of the eye; Swift strides over fractions with a fused multiply and add
        let mut ahead = -f32::MAX;
        let steps =
            |from: f32, to: f32| (0..).map(move |i| (i as f32).mul_add(0.1, from)).take_while(move |&v| v <= to);
        for z in steps(eye.z - 3.5, eye.z - 0.5) {
            for x in steps(-1.5, 1.5) {
                ahead = mx(ahead, seabed.laid(x, z));
            }
        }
        let sink = clampf(eye.y - 0.03 - ahead - 0.06, 0.0, 0.1);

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
            landmarks.push(Landmark::new(LandmarkKind::Post, foot));
        }

        let (z_lo, z_hi): (f32, f32) = (-0.7, 1.1);
        let room = Room::new(Plan {
            has_floor: true,
            depth: (z_lo - 1.6, z_hi + 0.3),
            floor_depth: (-1.7, z_front),
            eye,
            seabed: seabed.clone(),
            top: mn(top_y, 3.6),
            half_width: half_w,
            glass: None,
            deep: None,
            below: None,
            walk_half_width: half_w,
            walk_eye: eye,
            landmarks,
            solids: Solids::default(),
        });

        Reef {
            seabed,
            room: Rc::new(room),
            anemone,
            eye: Eye { cam, first: cam, flight: Flight::new(seed) },
            lanes: (0.0, 0.0),
            grid,
            snow,
            bubbles: Vec::new(),
            corals,
            next_burst: 5.0,
            vis_w,
            top_y,
            half_w,
            sink,
            shade: OnceCell::new(),
        }
    }

    /// `rest`: every fan where it rests, as the light the sand keeps sees it. A
    /// branch is a thread that carries which way it runs on screen; a knob at a
    /// tip is a dot that carries which knob it is, 1 or 2.
    fn draw_corals(&self, buf: &mut CellBuffer, time: f32, eye: &Camera, rest: bool) {
        for (k, c) in self.corals.iter().enumerate() {
            let oid = (FAN_OID + k) as u16;
            let at = |p: V3, n: usize| if rest { p } else { c.swayed(p, time) + c.bend[n] };
            for (n, &(a0, b0)) in c.segs.iter().enumerate() {
                let a = eye.project(at(a0, 2 * n));
                let b = eye.project(at(b0, 2 * n + 1));
                let lit = mn((0.35 + 0.9 * (b0.y - c.foot)) * eye.fog(b.z), 0.85);
                buf.thread(a, b, mat::FAN, oid, lit, lit, v3(b.x - a.x, b.y - a.y, 0.0));
            }
            for (i, &t) in c.tips.iter().enumerate() {
                let p = eye.project(at(t, 2 * c.segs.len() + i) + v3(0.0, 0.02, 0.0));
                let lit = mn((0.5 + 0.9 * (t.y - c.foot)) * eye.fog(p.z), 1.0);
                buf.dot(p, mat::FAN, oid, lit, v3(0.0, 0.0, if i % 3 == 0 { 1.0 } else { 2.0 }));
            }
        }
    }

    /// A cell of a sea fan: the stroke along its branch, or the knob at a tip,
    /// in the fan's own colour.
    fn fan(&self, buf: &mut CellBuffer, i: usize) -> bool {
        let Some(c) = (buf.oid[i] as usize).checked_sub(FAN_OID).and_then(|k| self.corals.get(k)) else {
            return false;
        };
        let p = buf.par[i];
        buf.glyph[i] = if p.z == 0.0 {
            stroke_glyph(p.x, p.y)
        } else if p.z == 1.0 {
            b'o'
        } else {
            b'*'
        };
        buf.color[i] = c.tint * buf.lum[i];
        true
    }

    /// The light the anemone and the sea fans keep from the sand, over as much
    /// of it as their shadows can reach.
    fn bake(&self) -> FloorShade {
        let mut lo = V3::splat(f32::MAX);
        let mut hi = -lo;
        for a in &self.anemone.arms {
            for &p in &a.rest {
                lo = mn3(lo, p - V3::splat(a.rad));
                hi = mx3(hi, p + V3::splat(a.rad));
            }
        }
        for &(a, b) in self.corals.iter().flat_map(|c| &c.segs) {
            lo = mn3(lo, mn3(a, b));
            hi = mx3(hi, mx3(a, b));
        }
        if lo.x > hi.x {
            return FloorShade::default();
        }
        let light = self.light();
        let (x, z) = FloorShade::reach((lo, hi), &light, lo.y - 0.1, 0.3);
        let over = Shaded {
            x,
            z,
            cell: 0.04,
            deep: DEEP,
            things: Some((lo, hi)),
            floor: &|x, z| self.seabed.laid(x, z),
            stone: &|_, _| 0,
        };
        FloorShade::new(&light, over, &mut |map, eye| {
            self.anemone.draw(map, eye, true);
            self.draw_corals(map, 0.0, eye, true);
        })
    }

    /// The seabed, column by column from the eye outwards: each step fills
    /// the rows it rises above the last.
    fn draw_seabed(&self, buf: &mut CellBuffer) {
        let cam = self.eye.cam;
        let k = 1.0 / (cam.focal * cam.aspect);
        let (cols, rows) = (self.grid.cols, self.grid.rows);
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
                d += stride(d);
            }
        }
    }

    /// Sand at a cell of the seabed: light drifting over it, slopes lit from
    /// the left, ripple marks up close.
    fn sand(&self, buf: &CellBuffer, c: usize, r: usize, i: usize, time: f32, lit: &ShadowMap) -> (u8, V3) {
        let (cam, cols) = (&self.eye.cam, self.grid.cols);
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
        let fade = smooth(FAR, 7.5, zd);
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
        // grains in every other column of the first frame, carried along with
        // the sand as the eye moves; where the sand seen from here stretches and
        // two would come side by side, the second gives way
        let grain = || {
            self.laid_column(buf, c, r, Some((sx, sz))) & 1 == 0
                && !(c > 0 && buf.mat[i - 1] == mat::SAND && self.laid_column(buf, c - 1, r, None) & 1 == 0)
        };
        if !(lip || grain()) {
            return (0, V3::ZERO);
        }
        let mut b = 0.4 + 0.6 * vnoise(p.x * 1.25 + time * 0.07, p.z * 1.25 - time * 0.05);
        b *= clampf(0.62 + 4.5 * (0.7 * sx - 0.45 * sz), 0.12, 1.5);
        if lip {
            b = mx(b, 0.7) * 1.25;
        }
        b *= 1.0 + 0.35 * (p.z * 11.0 + 4.0 * vnoise(p.x * 0.7, p.z * 0.7)).sin() * smooth(6.5, 3.5, zd);
        b *= fade;
        // what stands here and whoever is low over the sand keep the light from it
        let mut l = self.shade.get_or_init(|| self.bake()).at(p.x, p.z);
        if lit.near(p) {
            l *= lit.reaches(self.on_floor(c, r, zd));
        }
        if l < 1.0 {
            b *= SHADOWED + (1.0 - SHADOWED) * l;
        }
        if b <= 0.1 {
            return (0, V3::ZERO);
        }
        (if b > 0.52 { b':' } else { b'.' }, v3(0.56, 0.58, 0.68) * (0.3 + 0.55 * mn(b, 1.3)))
    }

    /// The column of the first frame the sand a cell shows was in.
    fn laid_column(&self, buf: &CellBuffer, c: usize, r: usize, slope: Option<(f32, f32)>) -> i64 {
        let i = r * self.grid.cols + c;
        let (p, d) = (buf.par[i], buf.depth[i]);
        let slope = slope.unwrap_or_else(|| self.seabed.slope(p.x, p.z));
        let (cam, c, r) = (&self.eye.cam, c as i64, r as i64);
        cam.laid(c, r, cam.depth(c, r, p, slope, d, stride(d)), &self.eye.first).0
    }

    /// Where the eye's ray through the middle of a cell meets the floor, looked
    /// for from the depth the floor was drawn at: that depth goes in steps, and
    /// a shadow's edge would jump with them as the eye drifts.
    fn on_floor(&self, c: usize, r: usize, depth: f32) -> V3 {
        let cam = &self.eye.cam;
        let dx = (c as f32 + 0.5 - cam.cx) / (cam.focal * cam.aspect);
        let dy = (cam.cy - r as f32 - 0.5) / cam.focal;
        let above = |d: f32| cam.pos.y + dy * d - self.seabed.height(cam.pos.x + dx * d, cam.pos.z - d);
        let mut d = depth;
        for _ in 0..2 {
            let g = above(d);
            let slope = (above(d + 0.01) - g) / 0.01;
            if slope.abs().partial_cmp(&1e-4) != Some(std::cmp::Ordering::Greater) {
                break;
            }
            d -= clampf(g / slope, -0.1, 0.1);
        }
        let (x, z) = (cam.pos.x + dx * d, cam.pos.z - d);
        v3(x, self.seabed.height(x, z), z)
    }

    fn draw_snow(&self, buf: &mut CellBuffer, time: f32) {
        let blue = rgb(104.0, 160.0, 250.0);
        let cam = &self.eye.cam;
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
            buf.plot(p, g, blue * (b * (0.45 + 0.55 * cam.fog(p.z))));
        }
    }

    fn draw_bubbles(&self, buf: &mut CellBuffer) {
        let pale = rgb(170.0, 214.0, 255.0);
        let cam = &self.eye.cam;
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
            buf.plot(p, g, pale * (0.85 * cam.fog(p.z)));
        }
    }

    /// What shows through where nothing was drawn: shafts of light, in the
    /// water as far off as the sand goes.
    #[inline(always)]
    fn background(&self, c: usize, r: usize, time: f32) -> (u8, V3) {
        // light falls in slanted lanes; the dashes on a lane creep downwards
        // (lanes stay 3 cells apart: smaller characters draw finer lanes, while
        // the shafts they make keep their width, length and pace on screen)
        let (c, r) = laid(c as i64, r as i64, self.lanes);
        let lane = c + r;
        if lane % 3 == 0 {
            let (cy, density) = (self.eye.first.cy, self.grid.density);
            let band = vnoise(lane as f32 * 0.042 / density + time * 0.025, 3.7);
            let mut inten = mx(0.0, band - 0.56) / 0.44;
            inten *= smooth(cy + 8.0 * density, cy - 14.0 * density, r as f32);
            if inten > 0.04 {
                let shift = (time * 1.3 * density) as i64;
                let dash = ((4.0 * density).round() as i64).max(1);
                if hash01(lane, floor_div(r - shift, dash)) < 0.5 {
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

    fn room(&self) -> &Rc<Room> {
        &self.room
    }

    fn eye(&self) -> &Eye {
        &self.eye
    }

    fn eye_mut(&mut self) -> &mut Eye {
        &mut self.eye
    }

    /// the drift the specks in the water show
    fn current(&self, t: f32) -> V3 {
        v3(0.008 + 0.005 * (t * 0.2).sin(), 0.0, 0.0)
    }

    fn step(&mut self, h: f32, time: f32, rng: &mut Rng, movers: &[Mover]) {
        self.anemone.step(h, time, movers, &self.seabed);
        for c in self.corals.iter_mut() {
            c.give_way(h, time, movers);
        }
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
            let ox = rng.range(-self.half_w, self.half_w) * 0.9;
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

    fn look(&mut self, time: f32) {
        // the eye drifts a little, enough for the layers to slide over each other
        let Eye { cam, flight, .. } = &mut self.eye;
        cam.pos.x = 0.22 * (time * 0.045).sin();
        cam.pos.y = 0.45 + 0.03 * (time * 0.037).sin();
        let per_unit = cam.focal * cam.aspect / self.room.eye().z;
        cam.pos += flight.offset(time, per_unit, f32::INFINITY, self.sink, RISE);
    }

    fn draw(&mut self, buf: &mut CellBuffer, time: f32, cast: Cast, silt: Cast) {
        let cam = self.eye.cam;
        self.lanes = cam.shift(FAR, &self.eye.first);
        self.draw_seabed(buf);
        self.anemone.draw(buf, &cam, false);
        cast(buf, &cam);
        self.draw_corals(buf, time, &cam, false);
        self.draw_snow(buf, time);
        silt(buf, &cam);
        self.draw_bubbles(buf);
    }

    fn resolve(&self, buf: &mut CellBuffer, c: usize, r: usize, time: f32, lit: &ShadowMap) -> bool {
        let i = r * self.grid.cols + c;
        match buf.mat[i] {
            mat::EMPTY => {
                (buf.glyph[i], buf.color[i]) = self.background(c, r, time);
                false
            }
            mat::SAND => {
                let (mut g, mut col) = self.sand(buf, c, r, i, time, lit);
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
            mat::FAN => self.fan(buf, i),
            _ => false,
        }
    }
}

impl Coral {
    /// Where a point of it is now, but for how it is bent. It sways with the
    /// water and, like the arms of the anemone, goes along with the water
    /// anyone drags past. The higher up the fan, the more it gives; the foot
    /// stays put.
    #[inline(always)]
    fn swayed(&self, p: V3, time: f32) -> V3 {
        let up = p.y - self.foot;
        let q = p + v3(0.05 * up * (time * 0.6 + self.ph + up * 2.0).sin(), 0.0, 0.0);
        let mut drag = V3::ZERO;
        for &(at, vel) in &self.near {
            drag += vel * (-length_squared(p - at) / 0.2).exp();
        }
        q + drag * (0.5 * up)
    }

    /// Who is near, and how far those who came through have bent it: a point of
    /// it inside a body is pushed out, the more the higher up it is, and the
    /// bend eases back over about a second. Nobody is stopped by a fan.
    fn give_way(&mut self, dt: f32, time: f32, movers: &[Mover]) {
        let ease = (-dt).exp();
        // beyond this their wake is less than a thousandth of what it is at them
        let reach = self.span + 1.2;
        let near: Vec<Mover> =
            movers.iter().copied().filter(|m| length_squared(m.pos() - self.mid) < reach * reach).collect();
        self.near = near.iter().map(|m| (m.pos(), m.vel())).collect();
        if near.is_empty() {
            for b in &mut self.bend {
                *b *= ease;
            }
            return;
        }
        for n in 0..self.bend.len() {
            let rest = match self.segs.get(n / 2) {
                Some(s) if n % 2 == 0 => s.0,
                Some(s) => s.1,
                None => self.tips[n - 2 * self.segs.len()],
            };
            self.bend[n] = self.bent(rest, self.bend[n] * ease, time, &near);
        }
    }

    fn bent(&self, rest: V3, was: V3, time: f32, near: &[Mover]) -> V3 {
        let give = clampf((rest.y - self.foot) / 0.5, 0.0, 1.0);
        if give <= 0.0 {
            return V3::ZERO;
        }
        let mut bend = was;
        let at = self.swayed(rest, time);
        for m in near {
            if let Some(q) = m.push_out(at + bend, 0.02) {
                bend += (q - at - bend) * (0.6 * give);
            }
        }
        let (l, most) = (length(bend), 0.3 * give);
        if l > most {
            bend * (most / l)
        } else {
            bend
        }
    }
}

fn make_coral(rng: &mut Rng, base: V3, height: f32) -> Coral {
    let ph = rng.range(0.0, TAU);
    let tint = lerp3(rgb(226.0, 62.0, 84.0), rgb(236.0, 96.0, 60.0), rng.uni());
    let mut c = Coral {
        segs: Vec::new(),
        tips: Vec::new(),
        ph,
        tint,
        foot: base.y,
        bend: Vec::new(),
        mid: V3::ZERO,
        span: 0.0,
        near: Vec::new(),
    };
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
    let mut lo = V3::splat(f32::MAX);
    let mut hi = -lo;
    for p in c.segs.iter().flat_map(|s| [s.0, s.1]).chain(c.tips.iter().copied()) {
        lo = mn3(lo, p);
        hi = mx3(hi, p);
    }
    c.mid = (lo + hi) / 2.0;
    c.span = length(hi - lo) / 2.0;
    c.bend = vec![V3::ZERO; 2 * c.segs.len() + c.tips.len()];
    c
}
