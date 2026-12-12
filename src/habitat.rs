//! Port of parity/swift/Habitat.swift: what a place the fish, the crab and the
//! jellyfish can be put in has to give the scene.

use crate::cellbuffer::CellBuffer;
use crate::core::*;
use crate::crab::{Crab, CrabGround};
use crate::fish::{Fish, SwimBounds};
use crate::jellyfish::{self, Jellyfish};
use crate::manta::{self, Manta};
use crate::scene::SceneKind;
use crate::seabed::Seabed;

/// What stands or grows in a scene and can be left out of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Scenery {
    Anemone = 1 << 0,
    Fans = 1 << 1,
    Stones = 1 << 2,
    Grass = 1 << 3,
    Clam = 1 << 4,
    Kelp = 1 << 5,
}

impl Scenery {
    pub const ALL: [Scenery; 6] =
        [Scenery::Anemone, Scenery::Fans, Scenery::Stones, Scenery::Grass, Scenery::Clam, Scenery::Kelp];

    pub fn scene(self) -> SceneKind {
        match self {
            Scenery::Anemone | Scenery::Fans => SceneKind::Reef,
            Scenery::Stones | Scenery::Grass | Scenery::Clam => SceneKind::Aquarium,
            Scenery::Kelp => SceneKind::Forest,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Scenery::Anemone => "Anemone and its mound",
            Scenery::Fans => "Red sea fans",
            Scenery::Stones => "Stones",
            Scenery::Grass => "Sea grass",
            Scenery::Clam => "Clam",
            Scenery::Kelp => "Kelp",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Scenery::Anemone => "anemone",
            Scenery::Fans => "fans",
            Scenery::Stones => "stones",
            Scenery::Grass => "grass",
            Scenery::Clam => "clam",
            Scenery::Kelp => "kelp",
        }
    }

    pub fn from_name(s: &str) -> Option<Scenery> {
        match s {
            "anemone" => Some(Scenery::Anemone),
            "fans" => Some(Scenery::Fans),
            "stones" => Some(Scenery::Stones),
            "grass" => Some(Scenery::Grass),
            "clam" => Some(Scenery::Clam),
            "kelp" => Some(Scenery::Kelp),
            _ => None,
        }
    }
}

/// Bitset of scenery pieces left out of a scene. Stored directly as a DWORD
/// in the Windows registry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ScenerySet(u32);

impl ScenerySet {
    pub const EMPTY: ScenerySet = ScenerySet(0);
    const MASK: u32 = (1 << 6) - 1;

    pub const fn from_bits(bits: u32) -> ScenerySet {
        ScenerySet(bits & Self::MASK)
    }

    pub const fn bits(self) -> u32 {
        self.0 & Self::MASK
    }

    pub const fn contains(self, s: Scenery) -> bool {
        (self.0 & (s as u32)) != 0
    }

    pub const fn with(self, s: Scenery) -> ScenerySet {
        ScenerySet(self.0 | (s as u32))
    }

    pub fn insert(&mut self, s: Scenery) {
        self.0 |= s as u32;
    }

    pub fn remove(&mut self, s: Scenery) {
        self.0 &= !(s as u32);
    }

    pub fn set(&mut self, s: Scenery, hidden: bool) {
        if hidden {
            self.insert(s);
        } else {
            self.remove(s);
        }
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// Who is in the water now: the fish that swim, the crabs that walk, and the
/// jellyfish that drift.
#[derive(Clone, Copy)]
pub struct Who<'a> {
    pub school: &'a [Fish],
    pub crabs: &'a [Crab],
    pub drifters: &'a [Jellyfish],
    pub rays: &'a [Manta],
}

/// Draws the fish, the crabs and the jellyfish, or the silt, as an eye sees them.
pub type Cast<'a> = &'a mut dyn FnMut(&mut CellBuffer, &Camera);

/// A place the fish, the crab and the jellyfish can be put in: its floor, what
/// stands and grows there, its water and its light.
pub trait Habitat {
    fn seabed(&self) -> &Seabed;
    fn seabed_mut(&mut self) -> &mut Seabed;
    fn ground(&self) -> &CrabGround;
    fn bounds(&self) -> &SwimBounds;
    fn bounds_mut(&mut self) -> &mut SwimBounds;
    fn cam(&self) -> &Camera;
    fn crab_start(&self) -> V3;
    /// whether there is a floor for the crab
    fn walkable(&self) -> bool {
        true
    }
    /// whether the eye looks up from below (Surface scene)
    fn is_from_below(&self) -> bool {
        false
    }
    fn fish_start(&self) -> V3;

    /// body length of a fish here
    fn fish_size(&self) -> f32 {
        1.2
    }

    /// across a jellyfish's bell
    fn jelly_size(&self) -> f32 {
        jellyfish::BASE_SIZE
    }

    /// wingspan of a manta ray here
    fn manta_size(&self) -> f32 {
        manta::BASE_SIZE
    }

    /// direction toward the light source in this place
    fn light_toward(&self) -> V3 {
        default_light_dir()
    }

    /// set OLED slow eye drift distance in characters (0 = off)
    fn set_flight_chars(&mut self, _chars: f32) {}

    /// which way the water as a whole is going, and how fast
    fn current(&self, _t: f32) -> V3 {
        V3::ZERO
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
    /// Draws everything. `cast` draws the fish, the crabs and the jellyfish,
    /// `silt` what they raised from the floor.
    fn draw(&mut self, buf: &mut CellBuffer, t: f32, who: Who, cast: Cast, silt: Cast);
    /// The character and colour of a cell that is water, floor or something
    /// of this place. True if it is a character of an object.
    fn resolve(&self, buf: &mut CellBuffer, c: usize, r: usize, t: f32, who: Who) -> bool;
    /// After every cell has its character: light that falls on whole
    /// surfaces, per cell. Upstream also hands it a backdrop to light, which
    /// no place uses yet.
    fn finish(&self, _buf: &mut CellBuffer, _t: f32) {}
}
