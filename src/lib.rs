//! ASCII Reef for Windows.
//!
//! `core`, `cellbuffer`, `seabed`, `fish`, `crab`, `anemone`, `habitat`,
//! `reef` and `scene` are a straight port of the original macOS saver's Swift
//! simulation (kept in parity/swift as the reference) and have no Windows
//! dependencies. `gpu` and `atlas` draw it with Direct3D 11 and DirectWrite.

pub mod anemone;
pub mod aquarium;
pub mod cellbuffer;
pub mod clam;
pub mod core;
pub mod crab;
pub mod fish;
pub mod habitat;
pub mod reef;
pub mod scene;
pub mod seabed;
pub mod weed;

#[cfg(windows)]
pub mod atlas;
#[cfg(windows)]
pub mod gpu;

pub use scene::{ReefScene, SceneKind};

/// Version shown in the options window and the file properties.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
