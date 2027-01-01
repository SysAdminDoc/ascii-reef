//! Port of parity/swift/Pen.swift: what an animal draws itself with, and
//! one cell of what it drew.

use crate::cellbuffer::{mat, CellBuffer, Rim, Vtx};
use crate::core::*;

/// Projected marks in draw order, for inspecting an animal's geometry.
#[derive(Clone, Copy, Debug)]
pub enum Mark {
    Surface { a: Vtx, b: Vtx, c: Vtx, part: usize },
    Thread { a: V3, b: V3, lum_a: f32, lum_b: f32, par: V3, part: usize },
    Dot { s: V3, lum: f32, par: V3, part: usize },
}

/// What an animal draws itself with: surfaces, threads and dots, each in one
/// of its parts. It writes no character and no colour: `Creature::cell` chooses
/// them afterwards from what was kept in each cell.
pub struct Pen<'a> {
    /// the eye it is drawn for: the one the picture is seen with, or the
    /// light's when the scene works out the shadows
    pub cam: &'a Camera,
    buf: &'a mut CellBuffer,
    ids: Ids,
    pub log: Option<&'a mut Vec<Mark>>,
}

impl<'a> Pen<'a> {
    pub fn new(buf: &'a mut CellBuffer, cam: &'a Camera, ids: Ids) -> Pen<'a> {
        Pen { cam, buf, ids, log: None }
    }

    /// A triangle of points projected with `cam`. `part` is one of
    /// `Species::parts`, from 0: each part gets a rim of its own where it lies
    /// on another.
    #[inline(always)]
    pub fn surface(&mut self, a: &Vtx, b: &Vtx, c: &Vtx, part: usize) {
        self.buf.tri(a, b, c, mat::CREATURE, self.ids.oid(part));
        if let Some(log) = &mut self.log {
            log.push(Mark::Surface { a: *a, b: *b, c: *c, part });
        }
    }

    /// A line thinner than a cell between two projected points, its light
    /// going from `lum_a` to `lum_b`: it keeps a limb narrower than a cell from
    /// breaking up.
    #[inline(always)]
    pub fn thread(&mut self, a: V3, b: V3, lum_a: f32, lum_b: f32, par: V3, part: usize) {
        self.buf.thread(a, b, mat::CREATURE, self.ids.oid(part), lum_a, lum_b, par);
        if let Some(log) = &mut self.log {
            log.push(Mark::Thread { a, b, lum_a, lum_b, par, part });
        }
    }

    /// One cell at a projected point, for a feature smaller than a cell. It is
    /// kept a little nearer than it is, so that it shows on the surface it sits
    /// on: see `CellBuffer::dot`.
    #[inline(always)]
    pub fn dot(&mut self, s: V3, lum: f32, par: V3, part: usize) {
        self.buf.dot(s, mat::CREATURE, self.ids.oid(part), lum, par);
        if let Some(log) = &mut self.log {
            log.push(Mark::Dot { s, lum, par, part });
        }
    }
}

/// The object ids of one animal: its parts in order, in one run.
#[derive(Clone, Copy, Debug)]
pub struct Ids {
    first: usize,
    last: usize,
}

impl Ids {
    pub fn new(first: usize, parts: usize) -> Ids {
        Ids { first, last: parts.max(1) - 1 }
    }

    /// A part out of range is the last there is.
    #[inline(always)]
    pub fn oid(&self, part: usize) -> u16 {
        (self.first + part.min(self.last)) as u16
    }

    #[inline(always)]
    fn part(&self, oid: u16) -> usize {
        (oid as usize).saturating_sub(self.first)
    }
}

/// One cell of an animal, as `Creature::cell` is given it: what was kept there
/// of what it drew.
pub struct Patch<'a> {
    /// where it is, in cells from the top left
    pub col: usize,
    pub row: usize,
    buf: &'a CellBuffer,
    i: usize,
    ids: Ids,
}

impl<'a> Patch<'a> {
    #[inline(always)]
    pub fn new(buf: &'a CellBuffer, col: usize, row: usize, ids: Ids) -> Patch<'a> {
        Patch { col, row, i: row * buf.cols + col, buf, ids }
    }

    /// the light of the surface here, interpolated: a number from 0 up
    #[inline(always)]
    pub fn lum(&self) -> f32 {
        self.buf.lum[self.i]
    }

    /// what the vertices or the thread carried, interpolated
    #[inline(always)]
    pub fn par(&self) -> V3 {
        self.buf.par[self.i]
    }

    /// which of its parts, from 0
    #[inline(always)]
    pub fn part(&self) -> usize {
        self.ids.part(self.buf.oid[self.i])
    }

    /// Whether the cell is on the visible rim of its part, and which way the
    /// rim runs: (gx, gy) points into the part.
    #[inline(always)]
    pub fn rim(&self) -> Rim {
        self.buf.rim(self.col, self.row)
    }

    /// `par` of the cell this many columns and rows away where that is of this
    /// part too, else of this cell.
    #[inline(always)]
    pub fn near(&self, dc: i64, dr: i64) -> V3 {
        let (cc, rr) = (self.col as i64 + dc, self.row as i64 + dr);
        let buf = self.buf;
        if cc < 0 || rr < 0 || cc >= buf.cols as i64 || rr >= buf.rows as i64 {
            return buf.par[self.i];
        }
        let j = rr as usize * buf.cols + cc as usize;
        if buf.oid[j] == buf.oid[self.i] && buf.mat[j] == buf.mat[self.i] {
            buf.par[j]
        } else {
            buf.par[self.i]
        }
    }
}
