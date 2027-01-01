//! ASCII Reef for Windows.
//!
//! The simulation is a port of the macOS saver's Swift engine and creatures
//! in parity/swift. It has no Windows dependencies. `gpu` and `atlas` draw
//! it with Direct3D 11 and DirectWrite, and come with the default `app`
//! feature: `--no-default-features` builds the simulation alone, without the
//! `windows` crate (the parity test does).

pub mod anemone;
pub mod aquarium;
pub mod cellbuffer;
pub mod clam;
pub mod core;
pub mod crab;
pub mod creature;
pub mod fish;
pub mod flight;
pub mod forest;
pub mod habitat;
pub mod jellyfish;
pub mod kelp;
pub mod light;
pub mod manta;
pub mod pen;
pub mod reef;
pub mod room;
pub mod scene;
pub mod seabed;
pub mod surface;
pub mod troupe;
pub mod weed;

#[cfg(all(windows, feature = "app"))]
pub mod atlas;
#[cfg(all(windows, feature = "app"))]
pub mod gpu;

pub use habitat::{SceneKind, Scenery, ScenerySet};
pub use scene::{ReefScene, Start};
pub use surface::{SurfaceOptions, SurfaceStyle};

/// Version shown in the options window and the file properties.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
