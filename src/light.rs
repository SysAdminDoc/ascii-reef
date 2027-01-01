//! Port of parity/swift/Light.swift: where the light of a place comes
//! from, the shadows the animals throw on its floor in each frame, and the
//! light that what stands there keeps from it for good.

use crate::cellbuffer::CellBuffer;
use crate::core::*;

/// Where the light of a place comes from, and how far the shadows it throws
/// carry through the water.
#[derive(Clone, Copy, Debug)]
pub struct Light {
    /// a unit vector towards it from the floor it lights
    pub toward: V3,
    /// where it is, and how far that is from the floor
    pub at: V3,
    pub away: f32,
    /// the side of a cell of the shadow map on the floor, in world units
    pub grain: f32,
    /// how far under something its shadow is still firm, and where that firm shadow has gone
    pub firm: f32,
    pub gone: f32,
    /// how far under something the faint, wide shadow of the light scattered in the water still falls
    pub reach: f32,
    /// whether its rays are parallel: the sun
    pub parallel: bool,
    /// how wide it is, for what stands in a place: the half-angle the water scatters the sun into, or a lamp's radius
    pub size: f32,
    /// how much of its light the water has scattered so far that it comes from
    /// all over above, and how far from straight up that comes
    pub scattered: f32,
    pub sky: f32,
}

impl Light {
    /// The sun, so far away that its rays are parallel.
    pub fn sun(toward: V3) -> Light {
        let toward = norm_y(toward);
        let away = 100.0;
        Light {
            toward,
            at: toward * away,
            away,
            grain: 0.025,
            firm: 0.2,
            gone: 0.45,
            reach: 0.45,
            parallel: true,
            size: 0.35,
            scattered: 0.4,
            sky: 0.8,
        }
    }

    /// A lamp at `at`, aimed at `aim` on the floor: its rays spread from where it is.
    pub fn lamp(at: V3, aim: V3) -> Light {
        Light {
            toward: norm_y(at - aim),
            at,
            away: length(at - aim),
            grain: 0.025,
            firm: 0.2,
            gone: 0.45,
            reach: 0.45,
            parallel: false,
            size: 0.3,
            scattered: 0.4,
            sky: 1.25,
        }
    }

    /// Further above the floor than this, nothing casts a shadow.
    pub fn farthest(&self) -> f32 {
        mx(self.gone, self.reach)
    }
}

/// The height of a floor at a place.
pub type FloorAt<'a> = &'a dyn Fn(f32, f32) -> f32;

/// how dark the firm shadow is, and the faint wide one right under what casts it
const FIRMLY: f32 = 0.72;
const HAZY: f32 = 0.4;
/// the most cells the map has across and down
const MOST: i64 = 640;
/// the wide shadow has a cell for this many of the map's along each side
const BLOCK: i64 = 4;

/// What the light reaches: whoever can cast a shadow is drawn once more, with
/// a camera at the light, into a small buffer that keeps for each of its cells
/// how far along the light the underside of what is there lies. A point of the
/// floor is in shadow where something is between it and the light: firmly when
/// that is close above it, not at all when it is high above. The light the
/// water scatters comes from all over above: what is close over the floor also
/// darkens it faintly, over a wider patch, straight under it.
pub struct ShadowMap {
    pub light: Light,
    cam: Camera,
    buf: CellBuffer,
    /// the part of `buf` drawn into for this frame, from its top left corner
    wide: i64,
    high: i64,
    /// cells of the map something was drawn into
    covered: usize,
    empty: bool,
    /// the wide shadow on the floor, a cell for each block of the map, blurred
    haze: Vec<f32>,
    haze_tmp: Vec<f32>,
    /// for each block, whether it or one next to it has anything drawn in it,
    /// so that the firm shadow can be there
    firm_here: Vec<bool>,
    /// where on the floor a shadow can fall in this frame, x0, x1, z0, z1:
    /// nowhere else is the map asked
    reach: (f32, f32, f32, f32),
}

impl ShadowMap {
    pub fn new(light: Light) -> ShadowMap {
        let fwd = -light.toward;
        let right = norm(v3(1.0, 0.0, 0.0) - fwd * fwd.x, v3(0.0, 0.0, 1.0));
        let cam = Camera {
            pos: light.at,
            right,
            up: cross(right, fwd),
            fwd,
            focal: light.away / light.grain,
            aspect: 1.0,
            cx: 0.0,
            cy: 0.0,
            ..Camera::default()
        };
        ShadowMap {
            light,
            cam,
            buf: CellBuffer::depths(64, 64, true),
            wide: 0,
            high: 0,
            covered: 0,
            empty: true,
            haze: Vec::new(),
            haze_tmp: Vec::new(),
            firm_here: Vec::new(),
            reach: (0.0, 0.0, 0.0, 0.0),
        }
    }

    /// Nothing casts a shadow in this frame.
    pub fn clear(&mut self) {
        self.empty = true;
        self.covered = 0;
    }

    /// How many cells of the map something was drawn into in this frame.
    pub fn covered(&self) -> usize {
        self.covered
    }

    /// Draws what casts a shadow in this frame: `casters` are where each is
    /// and how far from there it reaches; `floor` is the height of the floor
    /// at a place.
    pub fn make(&mut self, casters: &[(V3, f32)], floor: FloorAt, draw: &mut dyn FnMut(&mut CellBuffer, &Camera)) {
        self.clear();
        if casters.is_empty() {
            return;
        }
        let light = self.light;
        let mut at = self.cam;
        at.cx = 0.0;
        at.cy = 0.0;
        let mut lo = V3::splat(f32::MAX);
        let mut hi = -lo;
        let mut b = (f32::MAX, -f32::MAX, f32::MAX, -f32::MAX);
        for &(p, extent) in casters {
            let s = at.project(p);
            let e = extent * self.cam.focal / s.z;
            lo = mn3(lo, s - v3(e, e, 0.0));
            hi = mx3(hi, s + v3(e, e, 0.0));
            // under it along the light, wider by as far as the shadow of its top can be thrown sideways
            let up = norm(light.at - p, light.toward);
            let slant = mx(up.y, 0.2);
            let foot = p - up * (mx(p.y - floor(p.x, p.z), 0.0) / slant);
            let r = extent * (1.0 + length(v3(up.x, 0.0, up.z)) / slant) + 12.0 * light.grain;
            b = (
                mn(b.0, mn(p.x, foot.x) - r),
                mx(b.1, mx(p.x, foot.x) + r),
                mn(b.2, mn(p.z, foot.z) - r),
                mx(b.3, mx(p.z, foot.z) + r),
            );
        }
        self.reach = b;
        let sound = lo.x.is_finite()
            && lo.y.is_finite()
            && hi.x.is_finite()
            && hi.y.is_finite()
            && hi.x - lo.x < 1e5
            && hi.y - lo.y < 1e5
            && lo.x.abs() < 1e6
            && lo.y.abs() < 1e6;
        if !sound {
            return;
        }
        // on the map's own grid, in whole blocks, so that a thing is drawn into the same cells wherever the window is
        let (b, pad) = (BLOCK, 2 * BLOCK);
        let x0 = floor_div(lo.x.floor() as i64 - pad, b) * b;
        let y0 = floor_div(lo.y.floor() as i64 - pad, b) * b;
        self.wide = ((hi.x.ceil() as i64 + pad - x0 + b - 1) / b * b).min(MOST);
        self.high = ((hi.y.ceil() as i64 + pad - y0 + b - 1) / b * b).min(MOST);
        if (self.buf.cols as i64) < self.wide || (self.buf.rows as i64) < self.high {
            let cols = self.buf.cols.max((self.wide as usize).div_ceil(64) * 64);
            let rows = self.buf.rows.max((self.high as usize).div_ceil(64) * 64);
            self.buf = CellBuffer::depths(cols, rows, true);
        }
        self.cam.cx = -(x0 as f32);
        self.cam.cy = -(y0 as f32);
        let cols = self.buf.cols;
        for row in self.buf.depth.chunks_exact_mut(cols).take(self.high as usize) {
            row[..self.wide as usize].fill(f32::MAX);
        }
        draw(&mut self.buf, &self.cam);
        self.spread(floor);
        self.empty = false;
    }

    /// How faint the wide shadow is this far under what casts it.
    #[inline(always)]
    fn faint(&self, gap: f32) -> f32 {
        if gap > -0.05 {
            HAZY * smooth(self.light.reach, 0.0, gap)
        } else {
            0.0
        }
    }

    /// The wide shadow, of the light the water scatters, which comes from all
    /// over above: each block of the map as one cell, as dark as what is in it
    /// is near the floor, moved from where the light's ray meets the floor to
    /// straight under it, then spread a little further.
    fn spread(&mut self, floor: FloorAt) {
        let b = BLOCK;
        let (bw, bh, cols) = (self.wide / b, self.high / b, self.buf.cols);
        let n = (bw * bh) as usize;
        if self.haze.len() < n {
            self.haze = vec![0.0; n];
            self.haze_tmp = vec![0.0; n];
            self.firm_here = vec![false; n];
        }
        self.firm_here[..n].fill(false);
        self.haze[..n].fill(0.0);
        let mut covered = 0;
        let fb = b as f32;
        for by in 0..bh {
            for bx in 0..bw {
                // the depths are kept as their negatives
                let mut lowest = f32::MAX;
                for r in (by * b)..(by * b + b) {
                    for c in (bx * b)..(bx * b + b) {
                        lowest = mn(lowest, self.buf.depth[r as usize * cols + c as usize]);
                    }
                }
                if lowest.partial_cmp(&1e30) != Some(std::cmp::Ordering::Less) {
                    continue;
                }
                for y in (by - 1).max(0)..=(by + 1).min(bh - 1) {
                    for x in (bx - 1).max(0)..=(bx + 1).min(bw - 1) {
                        self.firm_here[(y * bw + x) as usize] = true;
                    }
                }
                let (under, along) = self.floor_depth((bx as f32 + 0.5) * fb, (by as f32 + 0.5) * fb, -lowest, floor);
                let (mut sum, mut gap) = (0.0f32, 0.0f32);
                for r in (by * b)..(by * b + b) {
                    for c in (bx * b)..(bx * b + b) {
                        let z = self.buf.depth[r as usize * cols + c as usize];
                        if z < 1e30 {
                            covered += 1;
                            let f = self.faint(under + z);
                            sum += f;
                            gap += f * (under + z);
                        }
                    }
                }
                if sum.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                    continue;
                }
                // from where the ray meets the floor to straight under what casts the shadow
                let aside = v3(-along.x, 0.0, -along.z) * (gap / sum);
                let k = self.cam.focal / mx(under, 1e-3);
                let fx = bx as f32 + dot(aside, self.cam.right) * k * self.cam.aspect / fb;
                let fy = by as f32 - dot(aside, self.cam.up) * k / fb;
                if !(fx.abs() < 1e6 && fy.abs() < 1e6) {
                    continue;
                }
                let (ix, iy) = (fx.floor() as i64, fy.floor() as i64);
                let (u, v, m) = (fx - ix as f32, fy - iy as f32, sum / (b * b) as f32);
                for (x, y, w) in [
                    (ix, iy, (1.0 - u) * (1.0 - v)),
                    (ix + 1, iy, u * (1.0 - v)),
                    (ix, iy + 1, (1.0 - u) * v),
                    (ix + 1, iy + 1, u * v),
                ] {
                    if x >= 0 && y >= 0 && x < bw && y < bh {
                        self.haze[(y * bw + x) as usize] += m * w;
                    }
                }
            }
        }
        self.covered = covered;
        // twice [1 2 1] each way
        let (w, h) = (bw as usize, bh as usize);
        for _ in 0..2 {
            for y in 0..h {
                for x in 0..w {
                    let k = y * w + x;
                    let l = if x > 0 { self.haze[k - 1] } else { 0.0 };
                    let r = if x < w - 1 { self.haze[k + 1] } else { 0.0 };
                    self.haze_tmp[k] = 0.25 * (l + r) + 0.5 * self.haze[k];
                }
            }
            for y in 0..h {
                for x in 0..w {
                    let k = y * w + x;
                    let u = if y > 0 { self.haze_tmp[k - w] } else { 0.0 };
                    let d = if y < h - 1 { self.haze_tmp[k + w] } else { 0.0 };
                    self.haze[k] = 0.25 * (u + d) + 0.5 * self.haze_tmp[k];
                }
            }
        }
    }

    /// The depth at which the ray of the light through this point of the map
    /// meets the floor, looked for from `z` on, and the way the ray runs, a
    /// step of it for each of depth.
    fn floor_depth(&self, x: f32, y: f32, z: f32, floor: FloorAt) -> (f32, V3) {
        let cam = &self.cam;
        let along =
            cam.fwd + cam.right * ((x - cam.cx) / (cam.focal * cam.aspect)) + cam.up * ((cam.cy - y) / cam.focal);
        if along.y.partial_cmp(&-0.05) != Some(std::cmp::Ordering::Less) {
            return (z, along);
        }
        let mut z = z;
        for _ in 0..3 {
            let p = cam.pos + along * z;
            z += (p.y - floor(p.x, p.z)) / -along.y;
        }
        (z, along)
    }

    /// Whether a shadow can fall near this point in this frame.
    pub fn may_fall(&self, p: V3) -> bool {
        let (x0, x1, z0, z1) = self.reach;
        !self.empty && p.x > x0 && p.x < x1 && p.z > z0 && p.z < z1
    }

    /// The point of the map this point of the world is seen at and the block
    /// it is in, if the map reaches it.
    #[inline(always)]
    fn on_map(&self, p: V3) -> Option<(V3, usize)> {
        if !self.may_fall(p) {
            return None;
        }
        let s = self.cam.project(p);
        if !(s.x >= 0.0 && s.y >= 0.0 && s.x < self.wide as f32 && s.y < self.high as f32) {
            return None;
        }
        Some((s, (s.y as i64 / BLOCK * (self.wide / BLOCK) + s.x as i64 / BLOCK) as usize))
    }

    /// Whether a shadow falls within a block of the map of this point in this frame.
    pub fn near(&self, p: V3) -> bool {
        self.on_map(p).is_some_and(|(_, k)| self.firm_here[k] || self.haze[k] > 0.0)
    }

    /// How much of the light reaches this point of the world: 1 all of it, 0 none.
    pub fn reaches(&self, p: V3) -> f32 {
        let Some((s, k)) = self.on_map(p) else { return 1.0 };
        1.0 - clamp01((if self.firm_here[k] { FIRMLY * self.firm(s) } else { 0.0 }) + self.hazy(s))
    }

    /// The firm shadow at a point of the map: the depths of the four by four
    /// cells round it, weighted by how near their middles are, so that it
    /// changes smoothly from cell to cell.
    fn firm(&self, s: V3) -> f32 {
        let (fx, fy) = (s.x - 0.5, s.y - 0.5);
        let (ix, iy) = (fx.floor() as i64, fy.floor() as i64);
        let (u, v) = (fx - ix as f32, fy - iy as f32);
        let wx = [(1.0 - u) / 2.0, (2.0 - u) / 2.0, (1.0 + u) / 2.0, u / 2.0];
        let wy = [(1.0 - v) / 2.0, (2.0 - v) / 2.0, (1.0 + v) / 2.0, v / 2.0];
        let cols = self.buf.cols;
        let (near, far, bias) = (self.light.firm, self.light.gone, 0.25 * self.light.grain);
        let mut sum: f32 = 0.0;
        for (j, wy) in wy.iter().enumerate() {
            let r = iy - 1 + j as i64;
            if r < 0 || r >= self.high {
                continue;
            }
            for (i, wx) in wx.iter().enumerate() {
                let c = ix - 1 + i as i64;
                if c < 0 || c >= self.wide {
                    continue;
                }
                let z = self.buf.depth[r as usize * cols + c as usize];
                if z < 1e30 && s.z + z > -bias {
                    sum += wx * wy * smooth(far, near, s.z + z);
                }
            }
        }
        sum / 4.0
    }

    /// The faint wide shadow at a point of the map, from the blocks round it.
    fn hazy(&self, s: V3) -> f32 {
        let (b, bw, bh) = (BLOCK as f32, self.wide / BLOCK, self.high / BLOCK);
        let (fx, fy) = (s.x / b - 0.5, s.y / b - 0.5);
        let (ix, iy) = (fx.floor() as i64, fy.floor() as i64);
        let (u, v) = (fx - ix as f32, fy - iy as f32);
        let at = |x: i64, y: i64| {
            if x >= 0 && y >= 0 && x < bw && y < bh {
                self.haze[(y * bw + x) as usize]
            } else {
                0.0
            }
        };
        lerp(lerp(at(ix, iy), at(ix + 1, iy), u), lerp(at(ix, iy + 1), at(ix + 1, iy + 1), u), v)
    }
}

/// How many rays the light is taken as, and the light the water scatters.
const RAYS: usize = 12;
const SKY_RAYS: usize = 12;

/// One of the rays the light is taken as.
struct Ray {
    /// the way to the light when its rays are parallel, else where it is
    from: V3,
    parallel: bool,
    weight: f32,
    eye: Camera,
    wide: i64,
    high: i64,
}

/// How much of a place's light reaches its floor past what stands there and
/// past the floor's own rises, worked out once over a grid. The light is a
/// spread of rays, the sun widened by the water into a cone or a lamp a disk;
/// each ray tests the floor as a hard shadow would, against what stands there
/// drawn as that ray sees it and against the heights on the way to it, and
/// their mean is soft by itself: dark under a wide canopy however high, a short
/// streak under a stalk. What sways is taken where it rests.
#[derive(Default)]
pub struct FloorShade {
    x0: f32,
    z0: f32,
    cell: f32,
    nx: usize,
    nz: usize,
    /// for each point of the grid the share of the light that reaches it, row by row along x
    lit: Vec<f32>,
}

/// What a `FloorShade` is worked out over.
pub struct Shaded<'a> {
    /// how far the grid goes across and in depth, and how far apart its points are
    pub x: (f32, f32),
    pub z: (f32, f32),
    pub cell: f32,
    /// the shade counts this many times over, as if what casts it were that much thicker
    pub deep: f32,
    /// the box round everything that is drawn
    pub things: Option<(V3, V3)>,
    /// the height of the floor
    pub floor: FloorAt<'a>,
    /// which stone is there, 0 for none: a stone shades all but itself, which
    /// is lit or not by which way it faces
    pub stone: &'a dyn Fn(f32, f32) -> u8,
}

/// A corner of a box, by the three low bits of `c`.
fn corner(b: (V3, V3), c: usize) -> V3 {
    v3(
        if c & 1 == 0 { b.0.x } else { b.1.x },
        if c & 2 == 0 { b.0.y } else { b.1.y },
        if c & 4 == 0 { b.0.z } else { b.1.z },
    )
}

impl FloorShade {
    pub fn new(light: &Light, over: Shaded, draw: &mut dyn FnMut(&mut CellBuffer, &Camera)) -> FloorShade {
        let Shaded { x, z, cell, deep, things, floor, stone } = over;
        let (x0, z0) = (x.0, z.0);
        let nx = (((x.1 - x0) / cell).ceil() as i64 + 1).max(2) as usize;
        let nz = (((z.1 - z0) / cell).ceil() as i64 + 1).max(2) as usize;
        let n = nx * nz;
        let mut shade = FloorShade { x0, z0, cell, nx, nz, lit: Vec::new() };
        let mut high = vec![0.0f32; n];
        let mut own = vec![0u8; n];
        for j in 0..nz {
            for i in 0..nx {
                let (px, pz) = (x0 + i as f32 * cell, z0 + j as f32 * cell);
                high[j * nx + i] = floor(px, pz);
                own[j * nx + i] = stone(px, pz);
            }
        }
        let top = high.iter().copied().reduce(|a, b| if a < b { b } else { a }).unwrap_or(0.0);
        let mut sum = vec![0.0f32; n];

        let rays = rays(light, v3((x.0 + x.1) / 2.0, top, (z.0 + z.1) / 2.0), things);
        let most = |f: fn(&Ray) -> i64| rays.iter().map(f).max().unwrap_or(1).max(1) as usize;
        let mut map = CellBuffer::depths(most(|r| r.wide), most(|r| r.high), false);
        let (cols, bias) = (map.cols, 0.5 * light.grain);

        let mut over = vec![0.0f32; n];
        for ray in &rays {
            let (eye, w, h) = (&ray.eye, ray.wide, ray.high);
            if ray.parallel {
                shade.shadow_of_floor(ray.from, &high, &mut over);
            }
            let drawn = w > 0 && h > 0;
            if drawn {
                for row in map.depth.chunks_exact_mut(cols).take(h as usize) {
                    row[..w as usize].fill(f32::MAX);
                }
                draw(&mut map, eye);
            }
            let d = &map.depth;
            for j in 0..nz {
                for i in 0..nx {
                    let k = j * nx + i;
                    let p = v3(x0 + i as f32 * cell, high[k], z0 + j as f32 * cell);
                    let mut seen: f32 = 1.0;
                    if drawn {
                        // what stands there: the four cells of the map round the point, each a hard test
                        let s = eye.project(p);
                        let (fx, fy) = (s.x - 0.5, s.y - 0.5);
                        if fx > -1.0 && fy > -1.0 && fx < w as f32 && fy < h as f32 {
                            let (ix, iy) = (fx.floor() as i64, fy.floor() as i64);
                            let (a, b, z) = (fx - ix as f32, fy - iy as f32, s.z - bias);
                            let hid = |c: i64, r: i64| {
                                let behind =
                                    c >= 0 && r >= 0 && c < w && r < h && d[r as usize * cols + c as usize] < z;
                                if behind {
                                    1.0
                                } else {
                                    0.0
                                }
                            };
                            seen -= lerp(
                                lerp(hid(ix, iy), hid(ix + 1, iy), a),
                                lerp(hid(ix, iy + 1), hid(ix + 1, iy + 1), a),
                                b,
                            );
                        }
                    }
                    // the floor's own rises, in one sweep for parallel rays; a stone, which is lit or not by
                    // which way it faces, looks past itself
                    if seen > 0.0 {
                        let hidden = if ray.parallel && own[k] == 0 {
                            over[k] > p.y + 0.002
                        } else {
                            shade.floor_hides(p, k, ray, &high, &own, top)
                        };
                        if hidden {
                            seen = 0.0;
                        }
                    }
                    sum[k] += seen * ray.weight;
                }
            }
        }
        // where every ray gets through, all of the light does
        shade.lit = sum.iter().map(|&s| if s > 0.9999 { 1.0 } else { mx(s, 0.0).powf(deep) }).collect();
        shade
    }

    /// Whether the floor itself is between a point of the grid and the light,
    /// marched towards it a point of the grid at a time until the ray is over
    /// the highest point there is.
    fn floor_hides(&self, p: V3, k: usize, ray: &Ray, high: &[f32], own: &[u8], top: f32) -> bool {
        let to = if ray.parallel { ray.from } else { ray.from - p };
        let flat = (to.x * to.x + to.z * to.z).sqrt();
        if flat.partial_cmp(&1e-5) != Some(std::cmp::Ordering::Greater) {
            return false;
        }
        let (rise, dx, dz) = (to.y / flat, to.x / flat, to.z / flat);
        let end = if ray.parallel { f32::MAX } else { flat };
        if rise.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return true;
        }
        let (me, nx) = (own[k], self.nx);
        let (last_x, last_z) = ((nx - 1) as f32, (self.nz - 1) as f32);
        let climb = rise * self.cell;
        let (sx, sz, far) = ((p.x - self.x0) / self.cell, (p.z - self.z0) / self.cell, end / self.cell);
        let mut t: f32 = 1.0;
        while t < far {
            let y = p.y + climb * t;
            if y > top {
                return false;
            }
            let (fx, fz) = (sx + dx * t, sz + dz * t);
            if !(fx >= 0.0 && fz >= 0.0 && fx < last_x && fz < last_z) {
                return false;
            }
            let (i, j) = (fx as usize, fz as usize);
            let (a, b, q) = (fx - i as f32, fz - j as f32, j * nx + i);
            let hh = lerp(lerp(high[q], high[q + 1], a), lerp(high[q + nx], high[q + nx + 1], a), b);
            if hh > y + 0.002 {
                let there = own[(j + usize::from(b >= 0.5)) * nx + i + usize::from(a >= 0.5)];
                if me == 0 || there != me {
                    return true;
                }
            }
            t += 1.0;
        }
        false
    }

    /// For parallel rays along `to`: how high over each point of the grid the
    /// shadow of the floor between it and the light reaches, found in one
    /// sweep from the side the light is on, a row or a column at a time.
    fn shadow_of_floor(&self, to: V3, high: &[f32], over: &mut [f32]) {
        let (nx, nz) = (self.nx, self.nz);
        over.fill(-f32::MAX);
        let flat = (to.x * to.x + to.z * to.z).sqrt();
        if flat.partial_cmp(&1e-5) != Some(std::cmp::Ordering::Greater) {
            return;
        }
        // along x when the light is more to a side than in front or behind, else along z
        let along_x = to.x.abs() >= to.z.abs();
        let (lead, other) = if along_x { (to.x, to.z) } else { (to.z, to.x) };
        let slant = other / lead.abs();
        let drop = to.y * self.cell / lead.abs();
        let step: i64 = if lead > 0.0 { 1 } else { -1 };
        let (lines, across) = if along_x { (nx as i64, nz as i64) } else { (nz as i64, nx as i64) };
        let at =
            |line: i64, a: i64| if along_x { a as usize * nx + line as usize } else { line as usize * nx + a as usize };
        // the shadow over each point: the higher of the floor there and the shadow one line nearer the light, lower by
        // as much as the ray falls in between
        let mut line = if lead > 0.0 { lines - 2 } else { 1 };
        while line >= 0 && line < lines {
            let up = line + step;
            for a in 0..across {
                let f = a as f32 + slant;
                let i = f.floor() as i64;
                let u = f - i as f32;
                if i < 0 || i + 1 >= across {
                    continue;
                }
                let (p, q) = (at(up, i), at(up, i + 1));
                over[at(line, a)] = lerp(mx(over[p], high[p]), mx(over[q], high[q]), u) - drop;
            }
            line -= step;
        }
    }

    /// How far over a floor at height `floor` the shadow of what is in a box
    /// can fall, and `margin` more: across, then in depth.
    pub fn reach(b: (V3, V3), light: &Light, floor: f32, margin: f32) -> ((f32, f32), (f32, f32)) {
        let (mut lo, mut hi) = b;
        let t = light.toward;
        let u = norm(cross(t, v3(0.0, 0.0, 1.0)), v3(1.0, 0.0, 0.0));
        let v = cross(t, u);
        for k in 0..(if light.scattered > 0.0 { 18 } else { 9 }) {
            let a = k as f32 * TAU / 8.0;
            let side = if k % 9 == 8 { V3::ZERO } else { u * a.cos() + v * a.sin() };
            for c in 0..8 {
                let q = corner(b, c);
                let d = if k >= 9 {
                    v3(light.sky.sin() * a.cos(), light.sky.cos(), light.sky.sin() * a.sin())
                } else if light.parallel {
                    norm_y(t * light.size.cos() + side * light.size.sin())
                } else {
                    norm_y(light.at + side * light.size - q)
                };
                if d.y > 0.05 {
                    let f = q - d * (mx(q.y - floor, 0.0) / d.y);
                    lo = mn3(lo, f);
                    hi = mx3(hi, f);
                }
            }
        }
        ((lo.x - margin, hi.x + margin), (lo.z - margin, hi.z + margin))
    }

    /// Whether a point lies on the grid, with room for interpolation.
    pub fn covers(&self, x: f32, z: f32) -> bool {
        let (fx, fz) = ((x - self.x0) / self.cell, (z - self.z0) / self.cell);
        self.nx > 0 && fx >= 0.0 && fz >= 0.0 && fx < (self.nx - 1) as f32 && fz < (self.nz - 1) as f32
    }

    /// The share of the light that reaches the floor at this place, 1 off the grid.
    #[inline(always)]
    pub fn at(&self, x: f32, z: f32) -> f32 {
        if self.nx == 0 {
            return 1.0;
        }
        let (fx, fz) = ((x - self.x0) / self.cell, (z - self.z0) / self.cell);
        if !(fx >= 0.0 && fz >= 0.0 && fx < (self.nx - 1) as f32 && fz < (self.nz - 1) as f32) {
            return 1.0;
        }
        let (i, j) = (fx as usize, fz as usize);
        let (a, b, k) = (fx - i as f32, fz - j as f32, j * self.nx + i);
        let l = &self.lit;
        lerp(lerp(l[k], l[k + 1], a), lerp(l[k + self.nx], l[k + self.nx + 1], a), b)
    }
}

/// The rays, spread evenly over the cone or the disk and over the sky, and a
/// camera at each looking at what stands there.
fn rays(light: &Light, mid: V3, things: Option<(V3, V3)>) -> Vec<Ray> {
    let t = light.toward;
    let u = norm(cross(t, v3(0.0, 0.0, 1.0)), v3(1.0, 0.0, 0.0));
    let v = cross(t, u);
    let aim = light.at - t * light.away;
    let sky = if light.scattered > 0.0 { SKY_RAYS } else { 0 };
    let ray = |k: usize| {
        let in_sky = k >= RAYS;
        let (m, of) = if in_sky { (k - RAYS, sky) } else { (k, RAYS) };
        let r = ((m as f32 + 0.5) / of as f32).sqrt();
        let a = m as f32 * 2.39996;
        let parallel = in_sky || light.parallel;
        let from = if in_sky {
            let tilt = r * light.sky;
            v3(tilt.sin() * a.cos(), tilt.cos(), tilt.sin() * a.sin())
        } else {
            let side = u * a.cos() + v * a.sin();
            if light.parallel {
                norm_y(t * (r * light.size).cos() + side * (r * light.size).sin())
            } else {
                light.at + side * (r * light.size)
            }
        };
        let at = if parallel { mid + from * 100.0 } else { from };
        let fwd = if parallel { -from } else { norm_y(aim - from) };
        let right = norm(v3(1.0, 0.0, 0.0) - fwd * fwd.x, v3(0.0, 0.0, 1.0));
        let mut eye = Camera {
            pos: at,
            right,
            up: cross(right, fwd),
            fwd,
            focal: (if parallel { 100.0 } else { length(aim - at) }) / light.grain,
            aspect: 1.0,
            cx: 0.0,
            cy: 0.0,
            ..Camera::default()
        };
        let (mut wide, mut high) = (0, 0);
        if let Some(b) = things {
            let mut lo = V3::splat(f32::MAX);
            let mut hi = -lo;
            for c in 0..8 {
                let s = eye.project(corner(b, c));
                lo = mn3(lo, s);
                hi = mx3(hi, s);
            }
            if lo.x.is_finite() && hi.x.is_finite() && lo.y.is_finite() && hi.y.is_finite() {
                eye.cx = 2.0 - lo.x.floor();
                eye.cy = 2.0 - lo.y.floor();
                wide = ((hi.x - lo.x).ceil() as i64 + 4).min(MOST * 2);
                high = ((hi.y - lo.y).ceil() as i64 + 4).min(MOST * 2);
            }
        }
        let weight = if in_sky { light.scattered / sky as f32 } else { (1.0 - light.scattered) / RAYS as f32 };
        Ray { from: if parallel { from } else { at }, parallel, weight, eye, wide, high }
    };
    (0..RAYS + sky).map(ray).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cellbuffer::{mat, Vtx};

    /// A level square of side 2r at height y, as an eye sees it.
    fn slab(buf: &mut CellBuffer, cam: &Camera, y: f32, r: f32) {
        let v = |x: f32, z: f32| Vtx { s: cam.project(v3(x, y, z)), lum: 1.0, p: V3::ZERO };
        let (a, b, c, d) = (v(-r, -r), v(r, -r), v(-r, r), v(r, r));
        buf.tri(&a, &b, &c, mat::CREATURE, 1);
        buf.tri(&c, &b, &d, mat::CREATURE, 1);
    }

    #[test]
    fn what_is_low_throws_a_shadow_and_what_is_high_does_not() {
        let mut map = ShadowMap::new(Light::sun(v3(0.0, 1.0, 0.0)));
        let floor = |_: f32, _: f32| 0.0;
        let mut at = |y: f32| {
            map.make(&[(v3(0.0, y, 0.0), 0.5)], &floor, &mut |b, c| slab(b, c, y, 0.3));
            (map.reaches(V3::ZERO), map.reaches(v3(3.0, 0.0, 0.0)))
        };
        let (low, aside) = at(0.1);
        assert!(low < 0.4, "{low} of the light under something just over the floor");
        assert_eq!(aside, 1.0);
        assert_eq!(at(2.0).0, 1.0);
        map.clear();
        assert_eq!(map.reaches(V3::ZERO), 1.0);
    }

    #[test]
    fn what_stands_there_keeps_light_from_the_floor() {
        let light = Light::sun(v3(0.0, 1.0, 0.0));
        let things = (v3(-0.3, 0.4, -0.3), v3(0.3, 0.4, 0.3));
        let (x, z) = FloorShade::reach(things, &light, 0.0, 0.3);
        assert!(x.0 < -0.6 && x.1 > 0.6 && z.0 < -0.6 && z.1 > 0.6);
        let over = Shaded { x, z, cell: 0.05, deep: 1.0, things: Some(things), floor: &|_, _| 0.0, stone: &|_, _| 0 };
        let shade = FloorShade::new(&light, over, &mut |b, c| slab(b, c, 0.4, 0.3));
        assert!(shade.at(0.0, 0.0) < 0.3, "{} right under it", shade.at(0.0, 0.0));
        assert!(shade.at(x.0 + 0.1, z.0 + 0.1) > 0.9);
        assert_eq!(shade.at(50.0, 0.0), 1.0);
        assert_eq!(FloorShade::default().at(0.0, 0.0), 1.0);
    }
}
