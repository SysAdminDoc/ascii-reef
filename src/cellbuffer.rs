//! Port of parity/swift/CellBuffer.swift.

use crate::core::{mn, mx, V3};

pub mod mat {
    pub const EMPTY: u8 = 0;
    /// glyph and colour already final
    pub const DIRECT: u8 = 1;
    /// anemone tentacle
    pub const ARM: u8 = 3;
    /// the seabed, shaded later from where on it the cell is
    pub const SAND: u8 = 6;
    /// the back of a tank
    pub const WALL: u8 = 7;
    /// a stone that is part of the floor
    pub const STONE: u8 = 9;
    /// a giant clam: its valves and the mantle between them
    pub const CLAM: u8 = 10;
    /// a blade of sea grass
    pub const WEED: u8 = 11;
    /// giant kelp: its stems, floats and leaves
    pub const KELP: u8 = 14;
    /// an animal: it says itself what each of its cells is
    pub const CREATURE: u8 = 15;
    /// a sea fan: its branches and the knobs at their tips
    pub const FAN: u8 = 16;
}

/// A filling from light to heavy for a hard surface: a shell, the clam's
/// valves, a blade of grass drawn like them.
pub const SHELL_RAMP: &[u8] = b":=+x#%@";

/// How much nearer than it is a dot is kept, as a share of its depth: about
/// 0.012 in the middle of the reef.
const LIFT: f32 = 0.0022;

#[derive(Clone, Copy, Debug, Default)]
pub struct Vtx {
    /// column, row, depth
    pub s: V3,
    pub lum: f32,
    /// material parameters, interpolated across the triangle
    pub p: V3,
}

/// Which character continues a stroke running in the given grid direction.
#[inline(always)]
pub fn stroke_glyph(dx: f32, dy: f32) -> u8 {
    let ax = dx.abs();
    let ay = dy.abs();
    if ay < 0.42 * ax {
        return b'-';
    }
    if ax < 0.42 * ay {
        return b'|';
    }
    if dx * dy < 0.0 {
        b'/'
    } else {
        b'\\'
    }
}

/// The character grid everything is drawn into: a tiny depth-buffered
/// rasterizer whose pixels are text cells.
pub struct CellBuffer {
    pub cols: usize,
    pub rows: usize,
    pub count: usize,
    pub depth: Vec<f32>,
    pub mat: Vec<u8>,
    pub oid: Vec<u16>,
    pub lum: Vec<f32>,
    pub par: Vec<V3>,
    pub glyph: Vec<u8>,
    pub color: Vec<V3>,
    /// For a map of what a light reaches: keeps the depth alone, and of the
    /// farthest surface, the underside of what is between the light and the
    /// floor, as the negative of it so that the nearest still wins.
    pub undersides: bool,
    /// For a map of what stands between a light and the floor: keeps the
    /// depth alone, of the nearest surface.
    pub depth_only: bool,
}

pub struct Rim {
    pub edge: bool,
    pub gx: f32,
    pub gy: f32,
}

impl CellBuffer {
    pub fn new(cols: usize, rows: usize) -> CellBuffer {
        let count = cols * rows;
        CellBuffer {
            cols,
            rows,
            count,
            depth: vec![f32::MAX; count],
            mat: vec![0; count],
            oid: vec![0; count],
            lum: vec![0.0; count],
            par: vec![V3::ZERO; count],
            glyph: vec![0; count],
            color: vec![V3::ZERO; count],
            undersides: false,
            depth_only: false,
        }
    }

    /// A map of depths alone: nothing else is kept, so it is never cleared or
    /// resolved. With `undersides` it keeps the far side of what is drawn.
    pub fn depths(cols: usize, rows: usize, undersides: bool) -> CellBuffer {
        let count = cols * rows;
        CellBuffer {
            cols,
            rows,
            count,
            depth: vec![f32::MAX; count],
            mat: Vec::new(),
            oid: Vec::new(),
            lum: Vec::new(),
            par: Vec::new(),
            glyph: Vec::new(),
            color: Vec::new(),
            undersides,
            depth_only: !undersides,
        }
    }

    /// Whether only depths are kept.
    #[inline(always)]
    fn only(&self) -> bool {
        self.undersides || self.depth_only
    }

    pub fn clear(&mut self) {
        self.depth.fill(f32::MAX);
        self.mat.fill(0);
        self.oid.fill(0);
        self.glyph.fill(0);
        self.color.fill(V3::ZERO);
    }

    /// One finished character at a projected point.
    #[inline(always)]
    pub fn plot(&mut self, s: V3, g: u8, c: V3) {
        if !(s.x >= 0.0 && s.y >= 0.0 && s.x < self.cols as f32 && s.y < self.rows as f32) {
            return;
        }
        let i = (s.y as usize) * self.cols + (s.x as usize);
        let z = if self.undersides { -s.z } else { s.z };
        if z >= self.depth[i] {
            return;
        }
        self.depth[i] = z;
        if self.only() {
            return;
        }
        self.mat[i] = mat::DIRECT;
        self.oid[i] = 0;
        self.glyph[i] = g;
        self.color[i] = c;
    }

    /// One cell of a shaded object, for a feature smaller than a cell. In the
    /// picture it is kept `LIFT` of its depth nearer than it is, so that it
    /// shows on the surface it sits on, which is sampled at the middle of the
    /// cell; in a map of the light it is where it is.
    // `!(z < d)` on purpose: a depth that is not a number never passes.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    #[inline(always)]
    pub fn dot(&mut self, s: V3, m: u8, id: u16, lum: f32, p: V3) {
        if !(s.x >= 0.0 && s.y >= 0.0 && s.x < self.cols as f32 && s.y < self.rows as f32) {
            return;
        }
        let i = (s.y as usize) * self.cols + (s.x as usize);
        let near = if self.only() { s.z } else { s.z * (1.0 - LIFT) };
        let z = if self.undersides { -near } else { near };
        if !(z < self.depth[i]) {
            return;
        }
        self.depth[i] = z;
        if self.only() {
            return;
        }
        self.mat[i] = m;
        self.oid[i] = id;
        self.lum[i] = lum;
        self.par[i] = p;
    }

    /// A stroke between two projected points, drawn with the character that
    /// follows its direction (or `g` when it is not 0).
    pub fn stroke(&mut self, a: V3, b: V3, c: V3, g: u8) {
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        if !(dx.is_finite() && dy.is_finite()) {
            return;
        }
        let span = mx(dx.abs(), dy.abs());
        if span > 4000.0 {
            return;
        }
        let n = (span.ceil() as i64).max(1);
        let gl = if g != 0 { g } else { stroke_glyph(dx, dy) };
        for k in 0..=n {
            let t = k as f32 / n as f32;
            self.plot(V3 { x: a.x + dx * t, y: a.y + dy * t, z: a.z + (b.z - a.z) * t }, gl, c);
        }
    }

    /// A thin line that belongs to a shaded object (keeps tentacles that are
    /// narrower than one cell from breaking up).
    #[allow(clippy::too_many_arguments)]
    pub fn thread(&mut self, a: V3, b: V3, m: u8, id: u16, lum_a: f32, lum_b: f32, p: V3) {
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        if !(dx.is_finite() && dy.is_finite()) {
            return;
        }
        let span = mx(dx.abs(), dy.abs());
        if span > 4000.0 {
            return;
        }
        let n = (span.ceil() as i64).max(1);
        let (only, flip) = (self.only(), self.undersides);
        for k in 0..=n {
            let t = k as f32 / n as f32;
            let x = a.x + dx * t;
            let y = a.y + dy * t;
            if !(x >= 0.0 && y >= 0.0 && x < self.cols as f32 && y < self.rows as f32) {
                continue;
            }
            let i = (y as usize) * self.cols + (x as usize);
            let along = a.z + (b.z - a.z) * t;
            let z = if flip { -along } else { along };
            if z >= self.depth[i] {
                continue;
            }
            self.depth[i] = z;
            if only {
                continue;
            }
            self.mat[i] = m;
            self.oid[i] = id;
            self.lum[i] = lum_a + (lum_b - lum_a) * t;
            self.par[i] = p;
        }
    }

    /// A filled triangle, sampled at cell centres.
    // `!(x > e)` on purpose: a NaN area counts as too small, like Swift's guard.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub fn tri(&mut self, a: &Vtx, b: &Vtx, c: &Vtx, m: u8, id: u16) {
        let (x0, y0, x1, y1, x2, y2) = (a.s.x, a.s.y, b.s.x, b.s.y, c.s.x, c.s.y);
        let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
        if !(area.abs() > 1e-5) || !area.is_finite() {
            return;
        }
        let min_x = mn(x0, mn(x1, x2));
        let max_x = mx(x0, mx(x1, x2));
        let min_y = mn(y0, mn(y1, y2));
        let max_y = mx(y0, mx(y1, y2));
        let colsf = self.cols as f32;
        let rowsf = self.rows as f32;
        if max_x < 0.0 || max_y < 0.0 || min_x > colsf || min_y > rowsf {
            return;
        }
        let c0 = 0i64.max((mx(min_x, -1.0) - 0.5).ceil() as i64);
        let c1 = (self.cols as i64 - 1).min((mn(max_x, colsf + 1.0) - 0.5).floor() as i64);
        let r0 = 0i64.max((mx(min_y, -1.0) - 0.5).ceil() as i64);
        let r1 = (self.rows as i64 - 1).min((mn(max_y, rowsf + 1.0) - 0.5).floor() as i64);
        if c0 > c1 || r0 > r1 {
            return;
        }
        let inv = 1.0 / area;
        let (only, flip) = (self.only(), self.undersides);
        let e: f32 = -1e-4;
        for r in r0..=r1 {
            let py = r as f32 + 0.5;
            for cc in c0..=c1 {
                let px = cc as f32 + 0.5;
                let w0 = ((x1 - px) * (y2 - py) - (x2 - px) * (y1 - py)) * inv;
                let w1 = ((x2 - px) * (y0 - py) - (x0 - px) * (y2 - py)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 < e || w1 < e || w2 < e {
                    continue;
                }
                let at = w0 * a.s.z + w1 * b.s.z + w2 * c.s.z;
                let z = if flip { -at } else { at };
                let i = r as usize * self.cols + cc as usize;
                if z >= self.depth[i] {
                    continue;
                }
                self.depth[i] = z;
                if only {
                    continue;
                }
                self.mat[i] = m;
                self.oid[i] = id;
                self.lum[i] = w0 * a.lum + w1 * b.lum + w2 * c.lum;
                self.par[i] = a.p * w0 + b.p * w1 + c.p * w2;
            }
        }
    }

    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn inside(&self, c: i64, r: i64, i: usize, id: u16, z: f32, dc: i64, dr: i64) -> f32 {
        let cc = c + dc;
        let rr = r + dr;
        if cc < 0 || rr < 0 || cc >= self.cols as i64 || rr >= self.rows as i64 {
            return 1.0;
        }
        let j = rr as usize * self.cols + cc as usize;
        if self.oid[j] == id && self.mat[j] == self.mat[i] {
            return 1.0;
        }
        // something nearer covers that cell: the rim there is not ours
        if self.mat[j] != mat::EMPTY && self.depth[j] < z - 0.02 {
            return 1.0;
        }
        0.0
    }

    /// Is this cell on the visible rim of its object, and which way does the
    /// rim run? The gradient points into the object.
    #[inline(always)]
    pub fn rim(&self, c: usize, r: usize) -> Rim {
        let i = r * self.cols + c;
        let id = self.oid[i];
        let z = self.depth[i];
        let (c, r) = (c as i64, r as i64);
        let ins = |dc: i64, dr: i64| self.inside(c, r, i, id, z, dc, dr);

        let l = ins(-1, 0);
        let rt = ins(1, 0);
        let u = ins(0, -1);
        let d = ins(0, 1);
        let mut edge = l == 0.0 || rt == 0.0;
        if !edge {
            // a flat rim only gets an outline if the shape is thick enough
            // to still have a filling under it
            if u == 0.0 && d == 0.0 {
                return Rim { edge: false, gx: 0.0, gy: 0.0 };
            }
            if u == 0.0 {
                edge = ins(0, 2) == 1.0 && ins(0, 3) == 1.0;
            }
            if d == 0.0 {
                edge = ins(0, -2) == 1.0 && ins(0, -3) == 1.0;
            }
        }
        if !edge {
            return Rim { edge: false, gx: 0.0, gy: 0.0 };
        }
        let ul = ins(-1, -1);
        let ur = ins(1, -1);
        let dl = ins(-1, 1);
        let dr = ins(1, 1);
        let gx = (ur + 2.0 * rt + dr) - (ul + 2.0 * l + dl);
        let gy = (dl + 2.0 * d + dr) - (ul + 2.0 * u + ur);
        Rim { edge: true, gx, gy }
    }
}

/// Character for a rim cell given the inward gradient.
#[inline(always)]
pub fn rim_glyph(gx: f32, gy: f32, round: bool) -> u8 {
    let tx = -gy;
    let ty = gx;
    let ax = tx.abs();
    let ay = ty.abs();
    if ay < 0.42 * ax {
        return if gy > 0.0 { b'-' } else { b'_' };
    }
    if ax < 0.42 * ay {
        return if round {
            if gx > 0.0 {
                b'('
            } else {
                b')'
            }
        } else {
            b'|'
        };
    }
    if tx * ty < 0.0 {
        b'/'
    } else {
        b'\\'
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::v3;

    #[test]
    fn strokes_follow_direction() {
        assert_eq!(stroke_glyph(5.0, 0.2), b'-');
        assert_eq!(stroke_glyph(0.1, -4.0), b'|');
        assert_eq!(stroke_glyph(3.0, -3.0), b'/');
        assert_eq!(stroke_glyph(3.0, 3.0), b'\\');
    }

    #[test]
    fn nearer_plot_wins_the_depth_test() {
        let mut b = CellBuffer::new(4, 4);
        b.plot(v3(1.5, 1.5, 2.0), b'a', V3::ZERO);
        b.plot(v3(1.5, 1.5, 3.0), b'b', V3::ZERO);
        assert_eq!(b.glyph[5], b'a');
        b.plot(v3(1.5, 1.5, 1.0), b'c', V3::ZERO);
        assert_eq!(b.glyph[5], b'c');
        // off the grid and NaN are ignored
        b.plot(v3(-1.0, 0.0, 0.0), b'x', V3::ZERO);
        b.plot(v3(f32::NAN, 0.0, 0.0), b'x', V3::ZERO);
        assert!(!b.glyph.contains(&b'x'));
    }

    #[test]
    fn triangle_covers_cell_centres() {
        let mut b = CellBuffer::new(10, 10);
        let v = |x: f32, y: f32| Vtx { s: v3(x, y, 1.0), lum: 0.5, p: V3::ZERO };
        b.tri(&v(0.0, 0.0), &v(10.0, 0.0), &v(0.0, 10.0), mat::CREATURE, 1);
        let filled = b.mat.iter().filter(|&&m| m == mat::CREATURE).count();
        // the half of the grid on or above the diagonal, 10 + 9 + ... + 1
        assert_eq!(filled, 55);
    }
}
