//! What the user can change in Settings: HKCU\Software\AsciiReef.
//! The original macOS saver's options and defaults (music, volume, status
//! line, and for the scene the fish's lowest level since its 1.0.4, the
//! fish, the crab and how its legs are drawn since its 1.1.0, how many fish
//! and how big and the aquarium since its 1.2.0, moon jellyfish, the kelp
//! forest, multiple crabs, spreads and hideable scenery since its 1.5.0),
//! plus the frame rate, the colors, the character size, and music, giving
//! way to other sound and pausing on battery for the live wallpaper.

use ascii_reef::gpu::Theme;
use ascii_reef::{ReefScene, SceneKind, ScenerySet, SurfaceOptions, SurfaceStyle};

use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, RRF_RT_REG_DWORD,
};

pub(crate) const KEY: PCWSTR = w!("Software\\AsciiReef");

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// play the ambient loop in the screen saver
    pub music: bool,
    /// play it on the live wallpaper too; off by default, since the
    /// wallpaper runs all day
    pub wallpaper_music: bool,
    /// the wallpaper's music fades out while another app plays sound (a
    /// video, a call) and comes back after; on by default
    pub wallpaper_music_gives_way: bool,
    /// 0..=100, for both
    pub volume: u32,
    /// the status line in the top left corner; off by default
    pub status_line: bool,
    /// the time in the top right corner; off by default
    pub clock: bool,
    /// frames per second, one of FRAME_RATES
    pub frame_rate: u32,
    pub theme: Theme,
    /// character size in percent of the usual, CHAR_SIZES
    pub char_size: u32,
    /// the wallpaper stops drawing while the PC saves power (battery, Energy
    /// Saver), instead of drawing 15 frames a second; off by default
    pub pause_on_battery: bool,
    /// OLED burn-in drift in tenths of a character (0 = off, 5..=100 = 0.5..=10.0)
    pub oled_drift: u32,
    /// which scene the saver and the wallpaper show
    pub scene: SceneChoice,
    /// one reef across all the monitors instead of one on each; off by default
    pub span: bool,
    /// pixels of reef left unseen at each seam between spanned monitors, for
    /// their bezels; 0 by default, set in the registry
    pub span_gap: u32,
    /// minutes on screen before a Random wallpaper's monitor draws another
    /// scene; 0 never (the default), set in the registry
    pub scene_every: u32,
    /// what's in the water in each scene
    pub reef: SceneOptions,
    pub tank: SceneOptions,
    pub forest: SceneOptions,
    pub surface: SceneOptions,
    /// Surface-specific appearance knobs (tilt, sun angle, waves, style, colour)
    pub surface_opts: SurfaceOptions,
}

/// Which scene shows: one of them every time, or any of them at random, drawn
/// again for each monitor every time the saver or the wallpaper starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneChoice {
    Reef,
    Aquarium,
    Forest,
    Surface,
    Random,
}

impl SceneChoice {
    pub const ALL: [SceneChoice; 5] =
        [SceneChoice::Reef, SceneChoice::Aquarium, SceneChoice::Forest, SceneChoice::Surface, SceneChoice::Random];

    /// Stored registry index: preserves 0 = Reef, 1 = Aquarium, 2 = Random
    /// from earlier versions, assigns 3 = Forest and 4 = Surface.
    pub fn index(self) -> u32 {
        match self {
            SceneChoice::Reef => 0,
            SceneChoice::Aquarium => 1,
            SceneChoice::Random => 2,
            SceneChoice::Forest => 3,
            SceneChoice::Surface => 4,
        }
    }

    /// Position in `SceneChoice::ALL`, for the segmented control in Settings.
    pub fn segment(self) -> usize {
        match self {
            SceneChoice::Reef => 0,
            SceneChoice::Aquarium => 1,
            SceneChoice::Forest => 2,
            SceneChoice::Surface => 3,
            SceneChoice::Random => 4,
        }
    }

    /// The stored value as a choice; anything unknown is Random, the default.
    pub fn from_index(v: u32) -> SceneChoice {
        match v {
            0 => SceneChoice::Reef,
            1 => SceneChoice::Aquarium,
            3 => SceneChoice::Forest,
            4 => SceneChoice::Surface,
            _ => SceneChoice::Random,
        }
    }

    /// The scene to show, with `drawn` the one a random choice came to.
    pub fn kind(self, drawn: SceneKind) -> SceneKind {
        match self {
            SceneChoice::Reef => SceneKind::Reef,
            SceneChoice::Aquarium => SceneKind::Aquarium,
            SceneChoice::Forest => SceneKind::Forest,
            SceneChoice::Surface => SceneKind::Surface,
            SceneChoice::Random => drawn,
        }
    }
}

/// What one scene has of its own (upstream 1.5.0's `SceneOptions`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneOptions {
    /// the fish, the crab, the moon jellyfish, and the manta ray
    pub fish: bool,
    pub crab: bool,
    pub jelly: bool,
    pub manta: bool,
    /// how far down the fish swim, in percent of the way from the sand (0,
    /// the default) to the top of their range (100)
    pub lowest: u32,
    /// the crab's legs drawn outlined and filled like its claws, or as
    /// strokes along them (the default)
    pub outlined_legs: bool,
    /// how many appear, FISH_COUNTS or MANTA_COUNTS
    pub fish_count: u32,
    pub crab_count: u32,
    pub jelly_count: u32,
    pub manta_count: u32,
    /// sizes next to the one the scene gives them, in percent, SIZES: 0 as it is
    pub fish_size: i32,
    pub crab_size: i32,
    pub jelly_size: i32,
    pub manta_size: i32,
    /// jellyfish tentacles, mouth arms, and weight next to the usual, in percent
    pub tentacles: i32,
    pub arms: i32,
    pub weight: i32,
    /// manta pace (-50..=100), somersault loops (-100..=200), and black vs chevron colour
    pub manta_pace: i32,
    pub manta_loops: i32,
    pub manta_black: bool,
    /// how far those of a kind are from one another in each knob, either way,
    /// in percent, SPREADS (0..=50)
    pub fish_spread: u32,
    pub lowest_spread: u32,
    pub crab_spread: u32,
    pub jelly_spread: u32,
    pub manta_spread: u32,
    pub manta_pace_spread: u32,
    pub manta_loops_spread: u32,
    pub tentacles_spread: u32,
    pub arms_spread: u32,
    pub weight_spread: u32,
    /// what stands or grows there that is left out
    pub hidden: ScenerySet,
}

/// How many fish, crabs, or jellyfish can appear.
pub const FISH_COUNTS: std::ops::RangeInclusive<u32> = 1..=9;

/// How many manta rays can appear (upstream Manta.species.most = 5).
pub const MANTA_COUNTS: std::ops::RangeInclusive<u32> = 1..=5;

/// The size range for all four animals, in percent next to the usual.
pub const SIZES: std::ops::RangeInclusive<i32> = -95..=200;

/// Tentacle length range, in percent next to the usual.
pub const TENTACLES: std::ops::RangeInclusive<i32> = -90..=300;

/// Mouth-arm size range, in percent next to the usual.
pub const ARMS: std::ops::RangeInclusive<i32> = -90..=200;

/// Jellyfish weight range, in percent next to the usual.
pub const WEIGHTS: std::ops::RangeInclusive<i32> = -80..=100;

/// Manta movement, in percent next to the usual.
pub const PACE: std::ops::RangeInclusive<i32> = -50..=100;
pub const LOOPS: std::ops::RangeInclusive<i32> = -100..=200;

/// Slider and registry units. Tilt and hue are degrees, the two sun angles
/// are tenths of a degree, and the other changes are percentages.
pub const TILT: std::ops::RangeInclusive<i32> = 0..=55;
pub const SUN_ANGLE: std::ops::RangeInclusive<i32> = -950..=950;
pub const WAVES: std::ops::RangeInclusive<i32> = -100..=200;
pub const HUE: std::ops::RangeInclusive<i32> = -70..=50;
pub const VIVIDNESS: std::ops::RangeInclusive<i32> = -100..=50;
pub const BRIGHTNESS: std::ops::RangeInclusive<i32> = -80..=30;

/// The range of a spread, in percent either way.
pub const SPREADS: std::ops::RangeInclusive<u32> = 0..=50;

impl SceneOptions {
    /// The reef's own: fish, crab, and jellyfish, one of each at its usual size.
    pub const REEF: SceneOptions = SceneOptions {
        fish: true,
        crab: true,
        jelly: true,
        manta: false,
        lowest: 0,
        outlined_legs: false,
        fish_count: 1,
        crab_count: 1,
        jelly_count: 1,
        manta_count: 1,
        fish_size: 0,
        crab_size: 0,
        jelly_size: 0,
        manta_size: 0,
        tentacles: 0,
        arms: 0,
        weight: 0,
        manta_pace: 0,
        manta_loops: 0,
        manta_black: true,
        fish_spread: 0,
        lowest_spread: 0,
        crab_spread: 0,
        jelly_spread: 0,
        manta_spread: 0,
        manta_pace_spread: 0,
        manta_loops_spread: 0,
        tentacles_spread: 0,
        arms_spread: 0,
        weight_spread: 0,
        hidden: ScenerySet::EMPTY,
    };

    /// The aquarium's: the crab alone, as upstream has it.
    pub const TANK: SceneOptions = SceneOptions { fish: false, jelly: false, ..SceneOptions::REEF };

    /// The kelp forest's: three moon jellyfish of varied sizes.
    pub const FOREST: SceneOptions =
        SceneOptions { fish: false, crab: false, jelly: true, jelly_count: 3, jelly_spread: 25, ..SceneOptions::REEF };

    /// The surface's: three manta rays of varied sizes gliding overhead.
    pub const SURFACE: SceneOptions = SceneOptions {
        fish: false,
        crab: false,
        jelly: false,
        manta: true,
        manta_count: 3,
        manta_spread: 25,
        ..SceneOptions::REEF
    };

    /// All four scenes' options from `get` (a stored value by its name).
    fn load_scenes(
        get: impl Fn(&str) -> Option<u32>,
        d: &Settings,
    ) -> (SceneOptions, SceneOptions, SceneOptions, SceneOptions) {
        let reef = SceneOptions::load(&get, d.reef);
        let tank = SceneOptions::load(
            |name| get(&format!("Tank{name}")),
            SceneOptions { outlined_legs: reef.outlined_legs, ..d.tank },
        );
        let forest = SceneOptions::load(|name| get(&format!("Forest{name}")), d.forest);
        let surface = SceneOptions::load(|name| get(&format!("Surface{name}")), d.surface);
        (reef, tank, forest, surface)
    }

    /// The values Fish, Crab, Jelly and the rest hold in `get`, or `d`'s where
    /// there are none, each read back in range.
    fn load(get: impl Fn(&str) -> Option<u32>, d: SceneOptions) -> SceneOptions {
        let clamp_count = |v: u32| v.clamp(*FISH_COUNTS.start(), *FISH_COUNTS.end());
        let clamp_manta = |v: u32| v.clamp(*MANTA_COUNTS.start(), *MANTA_COUNTS.end());
        let clamp_spread = |v: u32| v.min(*SPREADS.end());
        SceneOptions {
            fish: get("Fish").map_or(d.fish, |v| v != 0),
            crab: get("Crab").map_or(d.crab, |v| v != 0),
            jelly: get("Jelly").map_or(d.jelly, |v| v != 0),
            manta: get("Manta").map_or(d.manta, |v| v != 0),
            lowest: get("FishLowest").map_or(d.lowest, |v| v.min(100)),
            outlined_legs: get("OutlinedLegs").map_or(d.outlined_legs, |v| v != 0),
            fish_count: get("FishCount").map_or(d.fish_count, clamp_count),
            crab_count: get("CrabCount").map_or(d.crab_count, clamp_count),
            jelly_count: get("JellyCount").map_or(d.jelly_count, clamp_count),
            manta_count: get("MantaCount").map_or(d.manta_count, clamp_manta),
            // stored as the DWORD of a signed number
            fish_size: get("FishSize").map_or(d.fish_size, |v| size_from(v as i32)),
            crab_size: get("CrabSize").map_or(d.crab_size, |v| size_from(v as i32)),
            jelly_size: get("JellySize").map_or(d.jelly_size, |v| size_from(v as i32)),
            manta_size: get("MantaSize").map_or(d.manta_size, |v| size_from(v as i32)),
            tentacles: get("Tentacles").map_or(d.tentacles, |v| clamp_i32(v as i32, TENTACLES)),
            arms: get("Arms").map_or(d.arms, |v| clamp_i32(v as i32, ARMS)),
            weight: get("Weight").map_or(d.weight, |v| clamp_i32(v as i32, WEIGHTS)),
            manta_pace: get("MantaPace").map_or(d.manta_pace, |v| clamp_i32(v as i32, PACE)),
            manta_loops: get("MantaLoops").map_or(d.manta_loops, |v| clamp_i32(v as i32, LOOPS)),
            manta_black: get("MantaBlack").map_or(d.manta_black, |v| v != 0),
            fish_spread: get("FishSpread").map_or(d.fish_spread, clamp_spread),
            lowest_spread: get("LowestSpread").map_or(d.lowest_spread, clamp_spread),
            crab_spread: get("CrabSpread").map_or(d.crab_spread, clamp_spread),
            jelly_spread: get("JellySpread").map_or(d.jelly_spread, clamp_spread),
            manta_spread: get("MantaSpread").map_or(d.manta_spread, clamp_spread),
            manta_pace_spread: get("MantaPaceSpread").map_or(d.manta_pace_spread, clamp_spread),
            manta_loops_spread: get("MantaLoopsSpread").map_or(d.manta_loops_spread, clamp_spread),
            tentacles_spread: get("TentaclesSpread").map_or(d.tentacles_spread, clamp_spread),
            arms_spread: get("ArmsSpread").map_or(d.arms_spread, clamp_spread),
            weight_spread: get("WeightSpread").map_or(d.weight_spread, clamp_spread),
            hidden: get("Hidden").map_or(d.hidden, ScenerySet::from_bits),
        }
    }

    fn values(&self, prefix: &str) -> Vec<(Vec<u16>, u32)> {
        let clamp_count = |v: u32| v.clamp(*FISH_COUNTS.start(), *FISH_COUNTS.end());
        let clamp_manta = |v: u32| v.clamp(*MANTA_COUNTS.start(), *MANTA_COUNTS.end());
        let clamp_spread = |v: u32| v.min(*SPREADS.end());
        [
            ("Fish", self.fish as u32),
            ("Crab", self.crab as u32),
            ("Jelly", self.jelly as u32),
            ("Manta", self.manta as u32),
            ("FishLowest", self.lowest.min(100)),
            ("OutlinedLegs", self.outlined_legs as u32),
            ("FishCount", clamp_count(self.fish_count)),
            ("CrabCount", clamp_count(self.crab_count)),
            ("JellyCount", clamp_count(self.jelly_count)),
            ("MantaCount", clamp_manta(self.manta_count)),
            ("FishSize", size_from(self.fish_size) as u32),
            ("CrabSize", size_from(self.crab_size) as u32),
            ("JellySize", size_from(self.jelly_size) as u32),
            ("MantaSize", size_from(self.manta_size) as u32),
            ("Tentacles", clamp_i32(self.tentacles, TENTACLES) as u32),
            ("Arms", clamp_i32(self.arms, ARMS) as u32),
            ("Weight", clamp_i32(self.weight, WEIGHTS) as u32),
            ("MantaPace", clamp_i32(self.manta_pace, PACE) as u32),
            ("MantaLoops", clamp_i32(self.manta_loops, LOOPS) as u32),
            ("MantaBlack", self.manta_black as u32),
            ("FishSpread", clamp_spread(self.fish_spread)),
            ("LowestSpread", clamp_spread(self.lowest_spread)),
            ("CrabSpread", clamp_spread(self.crab_spread)),
            ("JellySpread", clamp_spread(self.jelly_spread)),
            ("MantaSpread", clamp_spread(self.manta_spread)),
            ("MantaPaceSpread", clamp_spread(self.manta_pace_spread)),
            ("MantaLoopsSpread", clamp_spread(self.manta_loops_spread)),
            ("TentaclesSpread", clamp_spread(self.tentacles_spread)),
            ("ArmsSpread", clamp_spread(self.arms_spread)),
            ("WeightSpread", clamp_spread(self.weight_spread)),
            ("Hidden", self.hidden.bits()),
        ]
        .into_iter()
        .map(|(name, v)| (named(prefix, name), v))
        .collect()
    }

    /// What the scene shows: fish, crabs, jellyfish, their counts, sizes, and spreads.
    pub fn apply(&self, scene: &mut ReefScene) {
        scene.set_lowest(self.lowest());
        scene.show("fish", self.fish);
        scene.show("crab", self.crab);
        scene.set_outlined_legs(self.outlined_legs);
        scene.set_fish_count(self.fish_count as usize);
        scene.set_crab_count(self.crab_count as usize);
        scene.set_lowest_spread(self.lowest_spread.min(*SPREADS.end()) as f32 / 100.0);
        scene.set_show_jelly(self.jelly);
        scene.set_jelly_count(self.jelly_count as usize);
        scene.set_show_manta(self.manta);
        scene.set_manta_count(self.manta_count as usize);
        scene.set_manta_pace(1.0 + clamp_i32(self.manta_pace, PACE) as f32 / 100.0);
        scene.set_manta_loops(1.0 + clamp_i32(self.manta_loops, LOOPS) as f32 / 100.0);
        scene.set_manta_pace_spread(self.manta_pace_spread.min(*SPREADS.end()) as f32 / 100.0);
        scene.set_manta_loops_spread(self.manta_loops_spread.min(*SPREADS.end()) as f32 / 100.0);
        scene.set_manta_black(self.manta_black);

        // these rebuild what they size
        let fs = 1.0 + size_from(self.fish_size) as f32 / 100.0;
        if scene.fish_scale() != fs {
            scene.set_fish_scale(fs);
        }
        let fsp = self.fish_spread.min(*SPREADS.end()) as f32 / 100.0;
        if scene.fish_spread() != fsp {
            scene.set_fish_spread(fsp);
        }
        let cs = 1.0 + size_from(self.crab_size) as f32 / 100.0;
        if scene.crab_scale() != cs {
            scene.set_crab_scale(cs);
        }
        let csp = self.crab_spread.min(*SPREADS.end()) as f32 / 100.0;
        if scene.crab_spread() != csp {
            scene.set_crab_spread(csp);
        }
        let js = 1.0 + size_from(self.jelly_size) as f32 / 100.0;
        if scene.jelly_scale() != js {
            scene.set_jelly_scale(js);
        }
        let jsp = self.jelly_spread.min(*SPREADS.end()) as f32 / 100.0;
        if scene.jelly_spread() != jsp {
            scene.set_jelly_spread(jsp);
        }
        let t = 1.0 + clamp_i32(self.tentacles, TENTACLES) as f32 / 100.0;
        if scene.tentacles() != t {
            scene.set_tentacles(t);
        }
        let tsp = self.tentacles_spread.min(*SPREADS.end()) as f32 / 100.0;
        if scene.tentacles_spread() != tsp {
            scene.set_tentacles_spread(tsp);
        }
        let a = 1.0 + clamp_i32(self.arms, ARMS) as f32 / 100.0;
        if scene.mouth_arms() != a {
            scene.set_mouth_arms(a);
        }
        let asp = self.arms_spread.min(*SPREADS.end()) as f32 / 100.0;
        if scene.mouth_arms_spread() != asp {
            scene.set_mouth_arms_spread(asp);
        }
        let w = 1.0 + clamp_i32(self.weight, WEIGHTS) as f32 / 100.0;
        if scene.jelly_weight() != w {
            scene.set_jelly_weight(w);
        }
        let wsp = self.weight_spread.min(*SPREADS.end()) as f32 / 100.0;
        if scene.jelly_weight_spread() != wsp {
            scene.set_jelly_weight_spread(wsp);
        }
        let ms = 1.0 + size_from(self.manta_size) as f32 / 100.0;
        if scene.manta_scale() != ms {
            scene.set_manta_scale(ms);
        }
        let msp = self.manta_spread.min(*SPREADS.end()) as f32 / 100.0;
        if scene.manta_spread() != msp {
            scene.set_manta_spread(msp);
        }
    }

    /// The fish's lowest level as the scene wants it, 0.0..=1.0.
    pub fn lowest(&self) -> f32 {
        self.lowest.min(100) as f32 / 100.0
    }
}

fn clamp_i32(v: i32, range: std::ops::RangeInclusive<i32>) -> i32 {
    v.clamp(*range.start(), *range.end())
}

/// A stored size inside SIZES.
pub fn size_from(v: i32) -> i32 {
    v.clamp(*SIZES.start(), *SIZES.end())
}

/// A value's name with a scene's prefix, ready for the registry.
fn named(prefix: &str, name: &str) -> Vec<u16> {
    format!("{prefix}{name}").encode_utf16().chain(std::iter::once(0)).collect()
}

/// The widest bezel gap, in pixels.
pub const MOST_GAP: u32 = 400;

/// The longest wait before a Random wallpaper draws another scene, in
/// minutes: six hours, when every scene starts over anyway.
pub const MOST_SCENE_EVERY: u32 = 360;

/// The character size range, in percent.
pub const CHAR_SIZES: std::ops::RangeInclusive<u32> = 50..=200;

/// The stored value inside CHAR_SIZES.
pub fn char_size_from(v: u32) -> u32 {
    v.clamp(*CHAR_SIZES.start(), *CHAR_SIZES.end())
}

/// The frame rates to choose from. The scene steps at 60 Hz, so a faster
/// loop would only draw the same picture again.
pub const FRAME_RATES: [u32; 2] = [30, 60];

/// The stored value as one of FRAME_RATES (the nearest).
pub fn frame_rate_from(v: u32) -> u32 {
    if v >= 45 {
        60
    } else {
        30
    }
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            music: true,
            wallpaper_music: false,
            wallpaper_music_gives_way: true,
            volume: 60,
            status_line: false,
            clock: false,
            frame_rate: 30,
            theme: Theme::Reef,
            char_size: 100,
            pause_on_battery: false,
            oled_drift: 0,
            scene: SceneChoice::Random,
            span: false,
            span_gap: 0,
            scene_every: 0,
            reef: SceneOptions::REEF,
            tank: SceneOptions::TANK,
            forest: SceneOptions::FOREST,
            surface: SceneOptions::SURFACE,
            surface_opts: SurfaceOptions::default(),
        }
    }
}

fn read_dword(name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    r.is_ok().then_some(value)
}

impl Settings {
    pub fn load() -> Settings {
        let d = Settings::default();
        let (reef, tank, forest, surface) =
            SceneOptions::load_scenes(|name| read_dword(PCWSTR(named("", name).as_ptr())), &d);
        let so = d.surface_opts;
        let surface_opts = SurfaceOptions {
            tilt_deg: read_dword(w!("SurfaceTilt")).map_or(so.tilt_deg, |v| v.min(*TILT.end() as u32) as f32),
            sunside_deg: read_dword(w!("SurfaceSunSide"))
                .map_or(so.sunside_deg, |v| clamp_i32(v as i32, SUN_ANGLE) as f32 / 10.0),
            sunahead_deg: read_dword(w!("SurfaceSunAhead"))
                .map_or(so.sunahead_deg, |v| clamp_i32(v as i32, SUN_ANGLE) as f32 / 10.0),
            waves_pct: read_dword(w!("SurfaceWaves")).map_or(so.waves_pct, |v| clamp_i32(v as i32, WAVES) as f32),
            style: read_dword(w!("SurfaceStyle")).map_or(so.style, SurfaceStyle::from_u32),
            hue_deg: read_dword(w!("SurfaceHue")).map_or(so.hue_deg, |v| clamp_i32(v as i32, HUE) as f32),
            vivid_pct: read_dword(w!("SurfaceVivid")).map_or(so.vivid_pct, |v| clamp_i32(v as i32, VIVIDNESS) as f32),
            bright_pct: read_dword(w!("SurfaceBright"))
                .map_or(so.bright_pct, |v| clamp_i32(v as i32, BRIGHTNESS) as f32),
        };
        Settings {
            music: read_dword(w!("Music")).map_or(d.music, |v| v != 0),
            wallpaper_music: read_dword(w!("WallpaperMusic")).map_or(d.wallpaper_music, |v| v != 0),
            wallpaper_music_gives_way: read_dword(w!("WallpaperMusicGivesWay"))
                .map_or(d.wallpaper_music_gives_way, |v| v != 0),
            volume: read_dword(w!("Volume")).map_or(d.volume, |v| v.min(100)),
            status_line: read_dword(w!("StatusLine")).map_or(d.status_line, |v| v != 0),
            clock: read_dword(w!("Clock")).map_or(d.clock, |v| v != 0),
            frame_rate: read_dword(w!("FrameRate")).map_or(d.frame_rate, frame_rate_from),
            theme: read_dword(w!("Theme")).map_or(d.theme, Theme::from_index),
            char_size: read_dword(w!("CharSize")).map_or(d.char_size, char_size_from),
            pause_on_battery: read_dword(w!("PauseOnBattery")).map_or(d.pause_on_battery, |v| v != 0),
            oled_drift: read_dword(w!("OledDrift")).map_or(d.oled_drift, |v| if v < 3 { 0 } else { v.clamp(5, 100) }),
            scene: read_dword(w!("Scene")).map_or(d.scene, SceneChoice::from_index),
            span: read_dword(w!("Span")).map_or(d.span, |v| v != 0),
            span_gap: read_dword(w!("SpanGap")).map_or(d.span_gap, |v| v.min(MOST_GAP)),
            scene_every: read_dword(w!("SceneEvery")).map_or(d.scene_every, |v| v.min(MOST_SCENE_EVERY)),
            reef,
            tank,
            forest,
            surface,
            surface_opts,
        }
    }

    /// The options of the scene `kind` names.
    pub fn options(&self, kind: SceneKind) -> &SceneOptions {
        match kind {
            SceneKind::Reef => &self.reef,
            SceneKind::Aquarium => &self.tank,
            SceneKind::Forest => &self.forest,
            SceneKind::Surface => &self.surface,
        }
    }

    pub fn options_mut(&mut self, kind: SceneKind) -> &mut SceneOptions {
        match kind {
            SceneKind::Reef => &mut self.reef,
            SceneKind::Aquarium => &mut self.tank,
            SceneKind::Forest => &mut self.forest,
            SceneKind::Surface => &mut self.surface,
        }
    }

    /// What the scene shows: who is in the water there and how they look.
    pub fn apply(&self, scene: &mut ReefScene) {
        scene.set_oled_drift(self.oled_drift as f32 / 10.0);
        scene.set_surface_options(self.surface_opts);
        self.options(scene.kind).apply(scene);
    }

    /// Volume as the player wants it, 0.0..=1.0.
    pub fn gain(&self) -> f64 {
        self.volume.min(100) as f64 / 100.0
    }

    /// The scene controls' DWORDs, including the Surface's own appearance.
    pub(crate) fn scene_values(&self) -> Vec<(Vec<u16>, u32)> {
        let o = self.surface_opts;
        let number = |v: f32, range| clamp_i32(v.round() as i32, range) as u32;
        let mut values = self.reef.values("");
        values.extend(self.tank.values("Tank"));
        values.extend(self.forest.values("Forest"));
        values.extend(self.surface.values("Surface"));
        values.extend(
            [
                ("Tilt", number(o.tilt_deg, TILT)),
                ("SunSide", number(o.sunside_deg * 10.0, SUN_ANGLE)),
                ("SunAhead", number(o.sunahead_deg * 10.0, SUN_ANGLE)),
                ("Waves", number(o.waves_pct, WAVES)),
                ("Style", o.style as u32),
                ("Hue", number(o.hue_deg, HUE)),
                ("Vivid", number(o.vivid_pct, VIVIDNESS)),
                ("Bright", number(o.bright_pct, BRIGHTNESS)),
            ]
            .map(|(name, v)| (named("Surface", name), v)),
        );
        values
    }

    pub fn save(&self) -> windows::core::Result<()> {
        let mut key = HKEY::default();
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                KEY,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                None,
            )
            .ok()?;
        }
        let named = [
            (w!("Music"), self.music as u32),
            (w!("WallpaperMusic"), self.wallpaper_music as u32),
            (w!("WallpaperMusicGivesWay"), self.wallpaper_music_gives_way as u32),
            (w!("Volume"), self.volume.min(100)),
            (w!("StatusLine"), self.status_line as u32),
            (w!("Clock"), self.clock as u32),
            (w!("FrameRate"), frame_rate_from(self.frame_rate)),
            (w!("Theme"), self.theme.index()),
            (w!("CharSize"), char_size_from(self.char_size)),
            (w!("PauseOnBattery"), self.pause_on_battery as u32),
            (w!("OledDrift"), self.oled_drift.min(100)),
            (w!("Scene"), self.scene.index()),
            (w!("Span"), self.span as u32),
            (w!("SpanGap"), self.span_gap.min(MOST_GAP)),
            (w!("SceneEvery"), self.scene_every.min(MOST_SCENE_EVERY)),
        ];
        let scene = self.scene_values();
        let values = named.into_iter().chain(scene.iter().map(|(name, v)| (PCWSTR(name.as_ptr()), *v)));
        let mut result = Ok(());
        for (name, v) in values {
            let r = unsafe { RegSetValueExW(key, name, None, REG_DWORD, Some(&v.to_le_bytes())) };
            if let Err(e) = r.ok() {
                result = Err(e);
            }
        }
        unsafe {
            let _ = RegCloseKey(key);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ascii_reef::Scenery;

    #[test]
    fn frame_rate_snaps_to_a_choice() {
        assert_eq!(frame_rate_from(30), 30);
        assert_eq!(frame_rate_from(60), 60);
        assert_eq!(frame_rate_from(0), 30);
        assert_eq!(frame_rate_from(44), 30);
        assert_eq!(frame_rate_from(45), 60);
        assert_eq!(frame_rate_from(144), 60);
        assert_eq!(frame_rate_from(u32::MAX), 60);
        assert!(FRAME_RATES.contains(&Settings::default().frame_rate));
    }

    #[test]
    fn look_values_read_back_in_range() {
        assert_eq!(char_size_from(0), 50);
        assert_eq!(char_size_from(125), 125);
        assert_eq!(char_size_from(u32::MAX), 200);
        assert!(CHAR_SIZES.contains(&Settings::default().char_size));
        for t in Theme::ALL {
            assert_eq!(Theme::from_index(t.index()), t);
            assert_eq!(Theme::from_name(&t.name().to_lowercase()), Some(t));
        }
        assert_eq!(Theme::from_index(4), Theme::Reef);
        assert_eq!(Theme::from_index(u32::MAX), Theme::Reef);
        assert_eq!(Settings::default().theme, Theme::Reef);
    }

    #[test]
    fn music_defaults() {
        // the screen saver keeps the original's music on; a wallpaper that
        // runs all day starts quiet
        let d = Settings::default();
        assert!(d.music);
        assert!(!d.wallpaper_music);
        // and once it's on, a video or a call comes first
        assert!(d.wallpaper_music_gives_way);
    }

    #[test]
    fn the_fish_uses_every_height_by_default() {
        // upstream 1.0.4's default, 0.0
        let d = SceneOptions::REEF;
        assert_eq!(d.lowest, 0);
        assert_eq!(d.lowest(), 0.0);
        assert_eq!(SceneOptions { lowest: 250, ..d }.lowest(), 1.0);
        assert_eq!(SceneOptions { lowest: 40, ..d }.lowest(), 0.4);
    }

    #[test]
    fn the_fish_and_the_crab_show_by_default() {
        // upstream 1.5.0's defaults: fish, crab, jellyfish on the reef; legs as strokes
        let d = Settings::default().reef;
        assert!(d.fish && d.crab && d.jelly && !d.outlined_legs);
        let mut scene = ReefScene::new(60, 20, 2.0, 7);
        Settings { reef: SceneOptions { fish: false, outlined_legs: true, lowest: 40, ..d }, ..Settings::default() }
            .apply(&mut scene);
        assert!(!scene.shown("fish") && scene.shown("crab") && scene.crab().outlined_legs);
        assert_eq!(scene.lowest(), 0.4);
        Settings { reef: SceneOptions { crab: false, ..d }, ..Settings::default() }.apply(&mut scene);
        assert!(scene.shown("fish") && !scene.shown("crab") && !scene.crab().outlined_legs);
    }

    #[test]
    fn one_fish_at_its_usual_size_by_default() {
        // upstream 1.5.0's defaults
        let d = Settings::default().reef;
        assert_eq!((d.fish_count, d.fish_size, d.crab_size, d.fish_spread), (1, 0, 0, 0));
        let mut scene = ReefScene::new(60, 20, 2.0, 7);
        let width = scene.crab().width();
        d.apply(&mut scene);
        assert_eq!(scene.fish_count(), 1);
        assert_eq!((scene.fish_scale(), scene.fish_spread(), scene.crab_scale()), (1.0, 0.0, 1.0));
        assert!(scene.members("fish").iter().all(|f| f.size() == 1.2));
        assert_eq!(scene.crab().width(), width);
        // five fish half as big again, a fifth either way, the crab twice its size
        SceneOptions { fish_count: 5, fish_size: 50, fish_spread: 20, crab_size: 100, ..d }.apply(&mut scene);
        assert_eq!(scene.fish_count(), 5);
        let sizes: Vec<f32> = scene.in_water("fish").iter().map(|f| f.size()).collect();
        let want = [1.8, 1.8 * 1.2, 1.8 * 0.8, 1.8 * 1.1, 1.8 * 0.9];
        assert!(sizes.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-5), "{sizes:?}");
        assert!((scene.crab().width() - 2.0 * width).abs() < 1e-6);
        // and back
        d.apply(&mut scene);
        assert!(scene.members("fish").iter().all(|f| f.size() == 1.2));
        assert_eq!(scene.crab().width(), width);
    }

    #[test]
    fn scene_values_read_back_in_range() {
        assert_eq!(size_from(-500), -95);
        assert_eq!(size_from(i32::MIN), -95);
        assert_eq!(size_from(70), 70);
        assert_eq!(size_from(i32::MAX), 200);
        // a negative size is stored as its DWORD and comes back as it was
        assert_eq!(size_from((-40i32) as u32 as i32), -40);
        let v = SceneOptions {
            fish_count: 15,
            crab_count: 15,
            jelly_count: 0,
            manta_count: 9,
            fish_size: -300,
            crab_size: 999,
            jelly_size: -200,
            fish_spread: 80,
            jelly_spread: 90,
            tentacles: 500,
            arms: -200,
            weight: 300,
            ..SceneOptions::REEF
        }
        .values("");
        let get = |name: &str| v.iter().find(|(n, _)| *n == named("", name)).map(|(_, v)| *v);
        assert_eq!(get("FishCount"), Some(9));
        assert_eq!(get("CrabCount"), Some(9));
        assert_eq!(get("JellyCount"), Some(1));
        assert_eq!(get("MantaCount"), Some(5));
        assert_eq!(get("FishSize"), Some((-95i32) as u32));
        assert_eq!(get("CrabSize"), Some(200));
        assert_eq!(get("JellySize"), Some((-95i32) as u32));
        assert_eq!(get("FishSpread"), Some(50));
        assert_eq!(get("JellySpread"), Some(50));
        assert_eq!(get("Tentacles"), Some(300));
        assert_eq!(get("Arms"), Some((-90i32) as u32));
        assert_eq!(get("Weight"), Some(100));
        assert_eq!(get("OutlinedLegs"), Some(0));
        assert_eq!(named("Tank", "Fish"), "TankFish".encode_utf16().chain([0]).collect::<Vec<_>>());
        assert_eq!(named("Forest", "Jelly"), "ForestJelly".encode_utf16().chain([0]).collect::<Vec<_>>());
    }

    /// A store holding just `values`.
    fn store<'a>(values: &'a [(&'a str, u32)]) -> impl Fn(&str) -> Option<u32> + 'a {
        move |name| values.iter().find(|(n, _)| *n == name).map(|&(_, v)| v)
    }

    #[test]
    fn the_aquarium_starts_with_the_reefs_legs() {
        let d = Settings::default();
        let (reef, tank, forest, surface) = SceneOptions::load_scenes(store(&[]), &d);
        assert_eq!((reef, tank, forest, surface), (d.reef, d.tank, d.forest, d.surface));
        // from before the aquarium: one choice of legs for both scenes
        let (reef, tank, _, _) = SceneOptions::load_scenes(store(&[("OutlinedLegs", 1)]), &d);
        assert!(reef.outlined_legs && tank.outlined_legs);
        assert_eq!(tank, SceneOptions { outlined_legs: true, ..d.tank }, "the rest stays the aquarium's own");
        // once it has legs of its own, those count
        let (reef, tank, _, _) = SceneOptions::load_scenes(store(&[("OutlinedLegs", 1), ("TankOutlinedLegs", 0)]), &d);
        assert!(reef.outlined_legs && !tank.outlined_legs);
        let (reef, tank, forest, _surface) = SceneOptions::load_scenes(
            store(&[
                ("TankOutlinedLegs", 1),
                ("TankFish", 1),
                ("TankFishCount", 15),
                ("ForestJellyCount", 4),
                ("ForestHidden", Scenery::Kelp as u32),
            ]),
            &d,
        );
        assert!(!reef.outlined_legs && tank.outlined_legs && tank.fish && tank.fish_count == 9);
        assert!(reef.fish == d.reef.fish && reef.fish_count == 1, "the tank's names leave the reef be");
        assert_eq!(forest.jelly_count, 4);
        assert!(forest.hidden.contains(Scenery::Kelp));
    }

    #[test]
    fn the_three_scenes_keep_options_of_their_own() {
        // upstream 1.5.0's defaults: any scene at random; tank with crab alone;
        // forest with three jellyfish of varied sizes
        let d = Settings::default();
        assert_eq!(d.scene, SceneChoice::Random);
        assert_eq!(d.tank, SceneOptions { fish: false, jelly: false, ..SceneOptions::REEF });
        assert!(
            !d.forest.fish
                && !d.forest.crab
                && d.forest.jelly
                && d.forest.jelly_count == 3
                && d.forest.jelly_spread == 25
        );
        for c in SceneChoice::ALL {
            assert_eq!(SceneChoice::from_index(c.index()), c);
        }
        // existing registry value 2 stays Random
        assert_eq!(SceneChoice::from_index(2), SceneChoice::Random);
        assert_eq!(SceneChoice::from_index(7), SceneChoice::Random);
        assert_eq!(SceneChoice::Reef.kind(SceneKind::Aquarium), SceneKind::Reef);
        assert_eq!(SceneChoice::Aquarium.kind(SceneKind::Reef), SceneKind::Aquarium);
        assert_eq!(SceneChoice::Forest.kind(SceneKind::Reef), SceneKind::Forest);
        assert_eq!(SceneChoice::Random.kind(SceneKind::Aquarium), SceneKind::Aquarium);
        assert_eq!(SceneChoice::Random.kind(SceneKind::Reef), SceneKind::Reef);
        assert_eq!(SceneChoice::Random.kind(SceneKind::Forest), SceneKind::Forest);
        // each scene takes its own options
        let s = Settings { tank: SceneOptions { crab: false, fish_count: 3, ..d.tank }, ..d };
        let mut tank = ReefScene::of_kind(SceneKind::Aquarium, 60, 20, 2.0, 7);
        s.apply(&mut tank);
        assert!(!tank.shown("fish") && !tank.shown("crab") && !tank.show_jelly() && tank.fish_count() == 3);
        let mut reef = ReefScene::new(60, 20, 2.0, 7);
        s.apply(&mut reef);
        assert!(reef.shown("fish") && reef.shown("crab") && reef.show_jelly() && reef.fish_count() == 1);
        let mut forest = ReefScene::of_kind(SceneKind::Forest, 60, 20, 2.0, 7);
        s.apply(&mut forest);
        assert!(!forest.shown("fish") && !forest.shown("crab") && forest.show_jelly() && forest.jelly_count() == 3);
        // saved under the reef's names with Tank or Forest in front
        let v = s.tank.values("Tank");
        assert!(v.iter().any(|(n, v)| *n == named("Tank", "FishCount") && *v == 3));
        assert!(v.iter().any(|(n, v)| *n == named("", "TankCrab") && *v == 0));
        let vf = s.forest.values("Forest");
        assert!(vf.iter().any(|(n, v)| *n == named("Forest", "JellyCount") && *v == 3));
    }

    #[test]
    fn pause_on_battery_is_off_by_default() {
        // nothing changes for anyone who had the wallpaper before the option
        assert!(!Settings::default().pause_on_battery);
    }

    #[test]
    fn the_status_line_is_off_by_default() {
        // a fresh profile gets a clean picture; a saved StatusLine still wins
        assert!(!Settings::default().status_line);
    }
}
