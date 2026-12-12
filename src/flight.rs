//! Port of upstream common/Engine/Flight.swift: slow flight of the eye over
//! what the place built, for OLED screens against burn-in.

use crate::core::{lerp, mn, smooth, v3, Rng, TAU, V3};

/// A slow flight of the eye over what the place built, for screens that keep
/// what stands still on them (OLED): it goes sideways and up and down, looking
/// the same way, on two sums of slow sines whose periods never come round
/// together.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flight {
    /// How far it goes either way: about this many characters at the middle
    /// of the place; 0 stays put.
    pub chars: f32,
    phase: [f32; 4],
}

impl Flight {
    /// Seconds: two for going across, two for going up and down.
    const PERIODS: [f32; 4] = [241.0, 397.0, 293.0, 461.0];

    /// Its own dice, from the seed: nobody else draws from them.
    pub fn new(seed: u64) -> Flight {
        let mut dice = Rng::new(seed ^ 0x00F1_1647);
        Flight {
            chars: 0.0,
            phase: [dice.range(0.0, TAU), dice.range(0.0, TAU), dice.range(0.0, TAU), dice.range(0.0, TAU)],
        }
    }

    /// Where along each way it is at `t`, in `-1..=1`.
    pub fn at(&self, t: f32) -> (f32, f32) {
        let a0 = t * (TAU / Self::PERIODS[0]) + self.phase[0];
        let a1 = t * (TAU / Self::PERIODS[1]) + self.phase[1];
        let a2 = t * (TAU / Self::PERIODS[2]) + self.phase[2];
        let a3 = t * (TAU / Self::PERIODS[3]) + self.phase[3];
        (0.6 * a0.sin() + 0.4 * a1.sin(), 0.6 * a2.sin() + 0.4 * a3.sin())
    }

    /// How far the eye is moved at `t`.
    /// `per_unit`: how many columns what is at the middle of the place moves
    /// for each unit the eye does; `across`, `down`, `up`: the most the place
    /// lets it go each way, in units.
    pub fn offset(&self, t: f32, per_unit: f32, across: f32, down: f32, up: f32) -> V3 {
        if !(self.chars > 0.0 && per_unit > 0.0) {
            return V3::ZERO;
        }
        let reach = self.chars / per_unit;
        let (px, py) = self.at(t);
        // the two ways up and down meet smoothly at the middle
        let vertical = lerp(mn(reach, down), mn(reach, up), smooth(-1.0, 1.0, py));
        v3(px * mn(reach, across), py * vertical, 0.0)
    }
}
