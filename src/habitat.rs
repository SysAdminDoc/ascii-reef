//! Port of parity/swift/Habitat.swift: what a place the animals can be
//! put in has to give the scene, and how it describes itself to the options.

use std::rc::Rc;

use crate::cellbuffer::CellBuffer;
use crate::core::*;
use crate::creature::Mover;
use crate::flight::Flight;
use crate::light::{Light, ShadowMap};
use crate::room::Room;
use crate::seabed::Seabed;

/// Which place a scene is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneKind {
    /// the open reef with the anemone
    Reef,
    /// a small sea-water tank seen through its front glass
    Aquarium,
    /// open water with kelp rising through it
    Forest,
    /// open water seen from its floor, looking up at the surface
    Surface,
}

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

/// How a scene is described to the options: what `Species` is for an animal.
#[derive(Debug)]
pub struct Place {
    /// its name in a menu, "Kelp forest", and on a tab, where room is short: "Kelp"
    pub title: &'static str,
    pub tab: &'static str,
    /// one sentence for a tooltip
    pub about: &'static str,
    /// whether there is a floor to walk on: without one nothing that walks is there
    pub has_floor: bool,
    /// what about the place itself the user can turn, while the scene runs
    pub knobs: &'static [PlaceKnob],
}

/// One thing about a place the user can turn: a number of its own or one of a
/// few words, the usual until the user says otherwise.
#[derive(Debug)]
pub struct PlaceKnob {
    /// "tilt"; no option of an animal has the same
    pub key: &'static str,
    /// "Camera angle"
    pub title: &'static str,
    /// one sentence about what it does
    pub about: &'static str,
    pub kind: PlaceKnobKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlaceKnobKind {
    /// a number within a range, `usual` until the user says otherwise; `step`
    /// is how far one press of an arrow moves its slider
    Number { range: (f32, f32), usual: f32, step: f32, unit: Unit },
    /// one of these words, the first until the user says otherwise, each with
    /// its name in a menu
    Choice(&'static [(&'static str, &'static str)]),
}

/// How a number reads: 35°, +20%, or 0.35.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Degrees,
    /// next to the usual, 0 being the usual
    Percent,
    Plain,
}

impl SceneKind {
    pub const ALL: [SceneKind; 4] = [SceneKind::Reef, SceneKind::Aquarium, SceneKind::Forest, SceneKind::Surface];

    /// What the scene says of itself.
    pub fn place(self) -> &'static Place {
        match self {
            SceneKind::Reef => &crate::reef::PLACE,
            SceneKind::Aquarium => &crate::aquarium::PLACE,
            SceneKind::Forest => &crate::forest::PLACE,
            SceneKind::Surface => &crate::surface::PLACE,
        }
    }
}

/// The character grid a scene is drawn into.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub cell_aspect: f32,
    /// Cells along a line for each one at the default character size. What a
    /// place measures in cells takes this many times more of them, to look the
    /// same.
    pub density: f32,
}

impl Grid {
    /// Width over height of the whole picture.
    pub fn aspect(&self) -> f32 {
        self.cols as f32 / (self.rows as f32 * self.cell_aspect)
    }
}

/// The eye of a place.
#[derive(Clone, Copy, Debug, Default)]
pub struct Eye {
    pub cam: Camera,
    /// The eye of the first frame. What is laid on the world a cell at a time
    /// (grains, specks, lanes of light) is laid out by the cells it sees and
    /// stays where it was laid as the eye sways.
    pub first: Camera,
    /// how the eye flies over the place, on top of its own sway
    pub flight: Flight,
}

/// Draws the animals, or the silt they raised, as an eye sees them.
pub type Cast<'a> = &'a mut dyn FnMut(&mut CellBuffer, &Camera);

/// A place animals can be put in: its floor, what stands and grows there, its
/// water and its light.
pub trait Habitat {
    fn seabed(&self) -> &Seabed;
    /// where the animals may be, and what is there for them
    fn room(&self) -> &Rc<Room>;
    fn eye(&self) -> &Eye;
    fn eye_mut(&mut self) -> &mut Eye;

    /// whether there is a floor to walk on
    fn walkable(&self) -> bool {
        true
    }

    /// how large animals are here next to the reef
    fn scale(&self) -> f32 {
        1.0
    }

    /// which way the water as a whole is going, and how fast
    fn current(&self, _t: f32) -> V3 {
        V3::ZERO
    }

    /// the water behind everything, at the top of the picture and at its bottom
    fn water(&self) -> (V3, V3) {
        (v3(0.016, 0.026, 0.050), v3(0.004, 0.006, 0.012))
    }

    /// where its light comes from
    fn light(&self) -> Light {
        Light::sun(light_dir())
    }

    /// `movers` is everyone in the water now, in the order they step.
    fn step(&mut self, dt: f32, t: f32, rng: &mut Rng, movers: &[Mover]);
    /// Moves the eye to where it is at `t`.
    fn look(&mut self, t: f32);
    /// One of its `Place::knobs` that is a number has been turned: its value as
    /// it is. It may come at any moment between two frames, and the picture
    /// follows without the scene starting over.
    fn set(&mut self, _knob: &str, _value: f32) {}
    /// The same for a knob that is a choice: the word chosen.
    fn choose(&mut self, _knob: &str, _word: &str) {}
    /// Draws everything. `cast` draws the animals as an eye sees them, into the
    /// picture or into a map of the place's own, such as one of what its light
    /// reaches; `silt` what they raised from the floor.
    fn draw(&mut self, buf: &mut CellBuffer, t: f32, cast: Cast, silt: Cast);
    /// The character and colour of a cell that is water, floor or something of
    /// this place, `lit` saying how much of the light reaches a point. True if
    /// it is a character of an object.
    fn resolve(&self, buf: &mut CellBuffer, c: usize, r: usize, t: f32, lit: &ShadowMap) -> bool;
    /// After every cell has its character: light that falls on whole surfaces,
    /// per cell, and on the `backdrop` behind them.
    fn finish(&mut self, _buf: &mut CellBuffer, _backdrop: &mut [V3], _t: f32) {}
}
