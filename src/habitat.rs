//! Port of parity/swift/Habitat.swift: what a place the fish and the crab
//! can be put in has to give the scene.

use crate::cellbuffer::CellBuffer;
use crate::core::*;
use crate::crab::{Crab, CrabGround};
use crate::fish::{Fish, SwimBounds};
use crate::seabed::Seabed;

/// Who is in the water now: the fish that swim and the crab, when it is
/// shown. Upstream keeps these on the place; here the scene hands them over.
#[derive(Clone, Copy)]
pub struct Who<'a> {
    pub school: &'a [Fish],
    pub crab: Option<&'a Crab>,
}

/// Draws the fish and the crab, or the silt, as an eye sees them.
pub type Cast<'a> = &'a mut dyn FnMut(&mut CellBuffer, &Camera);

/// A place the fish and the crab can be put in: its floor, what stands and
/// grows there, its water and its light.
pub trait Habitat {
    fn seabed(&self) -> &Seabed;
    fn seabed_mut(&mut self) -> &mut Seabed;
    fn ground(&self) -> &CrabGround;
    fn bounds(&self) -> &SwimBounds;
    fn bounds_mut(&mut self) -> &mut SwimBounds;
    fn cam(&self) -> &Camera;
    fn crab_start(&self) -> V3;
    fn fish_start(&self) -> V3;

    /// body length of a fish here
    fn fish_size(&self) -> f32 {
        1.2
    }

    /// the water behind everything, at the top of the picture and at its bottom
    fn water(&self) -> (V3, V3) {
        (v3(0.016, 0.026, 0.050), v3(0.004, 0.006, 0.012))
    }

    /// how far from the eye things start to dim
    fn haze_from(&self) -> f32 {
        4.7
    }

    fn step(&mut self, dt: f32, t: f32, rng: &mut Rng, who: Who);
    fn look(&mut self, t: f32);
    /// Draws everything. `cast` draws the fish and the crab, `silt` what
    /// they raised from the floor.
    fn draw(&mut self, buf: &mut CellBuffer, t: f32, who: Who, cast: Cast, silt: Cast);
    /// The character and colour of a cell that is water, floor or something
    /// of this place. True if it is a character of an object.
    fn resolve(&self, buf: &mut CellBuffer, c: usize, r: usize, t: f32, who: Who) -> bool;
    /// After every cell has its character: light that falls on whole
    /// surfaces, per cell. Upstream also hands it a backdrop to light, which
    /// no place uses yet.
    fn finish(&self, _buf: &mut CellBuffer, _t: f32) {}
}
