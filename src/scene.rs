//! Port of parity/swift/Scene.swift: whoever is in the water, the place they
//! are in, and the pass that turns it all into characters.

use crate::aquarium::Aquarium;
use crate::cellbuffer::{mat, rim_glyph, stroke_glyph, CellBuffer};
use crate::core::*;
use crate::crab::{self, Crab, Mover, Stir, StirKind, BASE_W};
use crate::fish::{self, Fish};
use crate::forest::Forest;
use crate::habitat::{Habitat, ScenerySet, Who};
use crate::jellyfish::{self, Jellyfish};
use crate::manta::{self, Manta, MantaPeer};
use crate::reef::Reef;
use crate::surface::{Surface, SurfaceOptions};

/// Sand off the bottom: fine silt that hangs in the water, and grains that
/// drop straight back.
#[derive(Clone, Copy)]
struct Silt {
    p: V3,
    v: V3,
    age: f32,
    life: f32,
    grain: bool,
}

/// Which place a scene is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneKind {
    /// the open reef with the anemone
    Reef,
    /// a small sea-water tank seen through its front glass
    Aquarium,
    /// tall giant kelp with slanted sunbeams and drifting jellyfish
    Forest,
    /// open water seen from its floor, looking up at the waves and sunbeams
    Surface,
}

/// Where the scene is; each is big, so they live on the heap.
pub(crate) enum Place {
    Reef(Box<Reef>),
    Aquarium(Box<Aquarium>),
    Forest(Box<Forest>),
    Surface(Box<Surface>),
}

impl Place {
    fn get(&self) -> &dyn Habitat {
        match self {
            Place::Reef(r) => &**r,
            Place::Aquarium(a) => &**a,
            Place::Forest(f) => &**f,
            Place::Surface(s) => &**s,
        }
    }

    fn get_mut(&mut self) -> &mut dyn Habitat {
        match self {
            Place::Reef(r) => &mut **r,
            Place::Aquarium(a) => &mut **a,
            Place::Forest(f) => &mut **f,
            Place::Surface(s) => &mut **s,
        }
    }
}

/// Who is in the water now: the fish that swim, the crabs on the bottom, the
/// jellyfish drifting, and the manta rays gliding.
macro_rules! who {
    ($s:expr) => {
        Who {
            school: if $s.show_fish { &$s.school[..$s.fish_count] } else { &[] },
            crabs: if $s.show_crab && $s.place.get().walkable() { &$s.crabs[..$s.crab_count] } else { &[] },
            drifters: if $s.show_jelly { &$s.bloom[..$s.jelly_count] } else { &[] },
            rays: if $s.show_manta { &$s.fever[..$s.manta_count] } else { &[] },
        }
    };
}

/// How far each of a kind is from the middle, as a share of the spread (up to 9).
const MAX_COUNT: usize = 9;
const SIZE_AT: [f32; MAX_COUNT] = [0.0, 1.0, -1.0, 0.5, -0.5, 0.75, -0.75, 0.25, -0.25];
const LOWEST_AT: [f32; MAX_COUNT] = [0.0, -1.0, 1.0, -0.5, 0.5, -0.75, 0.75, -0.25, 0.25];
const REACH_AT: [f32; MAX_COUNT] = [0.0, -1.0, 1.0, 0.5, -0.5, -0.25, 0.25, 0.75, -0.75];
const ARMS_AT: [f32; MAX_COUNT] = [0.0, 0.5, -0.5, -1.0, 1.0, 0.25, -0.25, -0.75, 0.75];
const WEIGHT_AT: [f32; MAX_COUNT] = [0.0, -0.5, 0.5, 1.0, -1.0, -0.75, 0.75, 0.25, -0.25];
const HAZE_OF_SPECK: f32 = 0.35;
const HAZE_MOST: f32 = 0.6;

pub struct ReefScene {
    pub cols: usize,
    pub rows: usize,
    /// the place it is in, for as long as it lasts
    pub kind: SceneKind,
    /// what of the place was left out when it was made
    pub hidden: ScenerySet,
    pub buf: CellBuffer,
    pub time: f32,
    pub show_hud: bool,
    pub show_fish: bool,
    pub show_crab: bool,
    show_jelly: bool,
    show_manta: bool,

    /// every fish there could be; the first `fish_count` of them swim
    pub school: Vec<Fish>,
    /// every crab there could be; the first `crab_count` of them walk
    pub crabs: Vec<Crab>,
    /// every moon jellyfish there could be; the first `jelly_count` of them drift
    pub bloom: Vec<Jellyfish>,
    /// every reef manta ray there could be; the first `manta_count` of them glide
    pub fever: Vec<Manta>,
    pub char_count: usize,
    /// frames shown a second, for the status line (0: not known yet)
    pub fps: f32,
    /// the time, drawn top right (None: no clock)
    pub clock: Option<String>,

    /// rgb + glyph index (0 = nothing, otherwise ASCII code - 32), one per cell
    pub cells: Vec<u8>,
    /// soft light around the characters, rgba per cell
    pub glow: Vec<u8>,

    pub(crate) place: Place,
    fish_count: usize,
    fish_scale: f32,
    fish_spread: f32,
    lowest_spread: f32,
    crab_count: usize,
    crab_scale: f32,
    crab_spread: f32,
    jelly_count: usize,
    jelly_scale: f32,
    jelly_spread: f32,
    tentacles: f32,
    tentacles_spread: f32,
    mouth_arms: f32,
    mouth_arms_spread: f32,
    jelly_weight: f32,
    jelly_weight_spread: f32,
    manta_count: usize,
    manta_scale: f32,
    manta_spread: f32,
    manta_pace: f32,
    manta_loops: f32,
    manta_black: bool,
    rng: Rng,
    silt: Vec<Silt>,
    haze_amount: Vec<f32>,
    haze_color: Vec<V3>,
    hazed: Vec<usize>,
    acc: f32,
    /// the first crab's own dice, so the fish swims the way it did before there was a crab
    crab_rng: Rng,
    /// dice for each crab after the first
    more_crab_rng: Vec<Rng>,
    glow_a: Vec<V3>,
    glow_b: Vec<V3>,
}

/// Mixed into the seed for the dice that place a scattered crab and fish,
/// the same constant as upstream's `seed ^ 0x5CA77E2`. The fish's places
/// differ from upstream's all the same: `scatter` picks x within the view
/// (see `Fish::scatter`).
const SCATTER_DICE: u64 = 0x05CA_77E2;

impl ReefScene {
    /// The scene for a seed, with the fish and the crab at the one place
    /// each always starts (what the parity test checks against the Swift
    /// original).
    pub fn new(cols: usize, rows: usize, cell_aspect: f32, seed: u64) -> ReefScene {
        ReefScene::of_kind(SceneKind::Reef, cols, rows, cell_aspect, seed)
    }

    /// The scene for a seed in the place `kind` names, the fish and the crab
    /// where they always start.
    pub fn of_kind(kind: SceneKind, cols: usize, rows: usize, cell_aspect: f32, seed: u64) -> ReefScene {
        ReefScene::of_kind_with_hidden(kind, cols, rows, cell_aspect, seed, ScenerySet::EMPTY)
    }

    /// The scene for a seed in `kind` with the scenery in `hidden` left out.
    pub fn of_kind_with_hidden(
        kind: SceneKind,
        cols: usize,
        rows: usize,
        cell_aspect: f32,
        seed: u64,
        hidden: ScenerySet,
    ) -> ReefScene {
        ReefScene::build(kind, cols, rows, cell_aspect, seed, hidden, None::<fn(&mut ReefScene)>)
    }

    /// The same scene, but the crab starts at any of the places it goes to
    /// and every fish and jellyfish anywhere it might be. `setup` sets the
    /// scene's options first (who is shown, how many and how big, how low
    /// they go), so the scene settles with them. It throws dice of its own
    /// for the places, so the anemone, the sea fans, the sand and the snow
    /// are the ones `new` makes for the seed.
    pub fn scattered(
        kind: SceneKind,
        cols: usize,
        rows: usize,
        cell_aspect: f32,
        seed: u64,
        setup: impl FnOnce(&mut ReefScene),
    ) -> ReefScene {
        ReefScene::scattered_with_hidden(kind, cols, rows, cell_aspect, seed, ScenerySet::EMPTY, setup)
    }

    /// `scattered`, with the scenery in `hidden` left out when the place is built.
    pub fn scattered_with_hidden(
        kind: SceneKind,
        cols: usize,
        rows: usize,
        cell_aspect: f32,
        seed: u64,
        hidden: ScenerySet,
        setup: impl FnOnce(&mut ReefScene),
    ) -> ReefScene {
        ReefScene::build(kind, cols, rows, cell_aspect, seed, hidden, Some(setup))
    }

    /// The first fish of the school, the one that always swims.
    pub fn fish(&self) -> &Fish {
        &self.school[0]
    }

    /// The first crab, the one that starts at the scene's own spot.
    pub fn crab(&self) -> &Crab {
        &self.crabs[0]
    }

    /// Whether the place has a bottom a crab can walk on.
    pub fn walkable(&self) -> bool {
        self.place.get().walkable()
    }

    /// Whether the crab's legs are drawn outlined and filled.
    pub fn set_outlined_legs(&mut self, outlined: bool) {
        for c in &mut self.crabs {
            c.outlined_legs = outlined;
        }
    }

    /// Whether the crabs have their restless fits (for `reef-render --still`).
    pub fn set_lively(&mut self, lively: bool) {
        for c in &mut self.crabs {
            c.lively = lively;
        }
    }

    pub fn cam(&self) -> &Camera {
        self.place.get().cam()
    }

    /// The water behind everything, at the top of the picture and at its bottom.
    pub fn water(&self) -> (V3, V3) {
        self.place.get().water()
    }

    /// How far down the fish swim, 0..=1: 0 is all the way to the sand,
    /// 1 keeps them at the top of their range.
    pub fn lowest(&self) -> f32 {
        self.place.get().bounds().lowest
    }

    pub fn set_lowest(&mut self, v: f32) {
        // NaN would get past the clamp and into every height the fish picks
        if !v.is_nan() {
            self.place.get_mut().bounds_mut().lowest = clampf(v, 0.0, 1.0);
        }
    }

    /// How far the fish of a school are from one lowest level, 0..=1 either way.
    pub fn lowest_spread(&self) -> f32 {
        self.lowest_spread
    }

    pub fn set_lowest_spread(&mut self, x: f32) {
        if x.is_finite() {
            self.lowest_spread = clampf(x, 0.0, 1.0);
        }
    }

    /// How many of the school swim, 1..=5.
    pub fn fish_count(&self) -> usize {
        self.fish_count
    }

    pub fn set_fish_count(&mut self, n: usize) {
        self.fish_count = n.clamp(1, self.school.len());
    }

    /// The fish's size next to the one this place gives them, 1 as it is.
    pub fn fish_scale(&self) -> f32 {
        self.fish_scale
    }

    pub fn set_fish_scale(&mut self, k: f32) {
        if k.is_finite() && k > 0.0 {
            self.fish_scale = k;
            self.size_fish();
        }
    }

    /// How far the fish of a school are from one size, 0..=1 either way.
    pub fn fish_spread(&self) -> f32 {
        self.fish_spread
    }

    pub fn set_fish_spread(&mut self, x: f32) {
        if x.is_finite() {
            self.fish_spread = clampf(x, 0.0, 1.0);
            self.size_fish();
        }
    }

    /// How many crabs walk, 1..=5.
    pub fn crab_count(&self) -> usize {
        self.crab_count
    }

    pub fn set_crab_count(&mut self, n: usize) {
        self.crab_count = n.clamp(1, self.crabs.len());
    }

    /// The crab's size next to its usual one.
    pub fn crab_scale(&self) -> f32 {
        self.crab_scale
    }

    pub fn set_crab_scale(&mut self, k: f32) {
        if k.is_finite() && k > 0.0 {
            self.crab_scale = k;
            self.size_crabs();
        }
    }

    /// How far the crabs are from one size, 0..=1 either way.
    pub fn crab_spread(&self) -> f32 {
        self.crab_spread
    }

    pub fn set_crab_spread(&mut self, x: f32) {
        if x.is_finite() {
            self.crab_spread = clampf(x, 0.0, 1.0);
            self.size_crabs();
        }
    }

    /// Whether moon jellyfish are shown.
    pub fn show_jelly(&self) -> bool {
        self.show_jelly
    }

    /// Turn moon jellyfish on or off; turning them on settles their tentacles
    /// and mouth arms so they hang the way they are going.
    pub fn set_show_jelly(&mut self, show: bool) {
        let was = self.show_jelly;
        self.show_jelly = show;
        if show && !was {
            self.settle_jellies();
        }
    }

    /// How many jellyfish drift, 1..=5.
    pub fn jelly_count(&self) -> usize {
        self.jelly_count
    }

    pub fn set_jelly_count(&mut self, n: usize) {
        self.jelly_count = n.clamp(1, self.bloom.len());
    }

    /// The jellyfish's size next to the one this place gives them, 1 as it is.
    pub fn jelly_scale(&self) -> f32 {
        self.jelly_scale
    }

    pub fn set_jelly_scale(&mut self, k: f32) {
        if k.is_finite() && k > 0.0 {
            self.jelly_scale = k;
            self.size_jellies();
        }
    }

    /// How far the jellyfish are from one size, 0..=1 either way.
    pub fn jelly_spread(&self) -> f32 {
        self.jelly_spread
    }

    pub fn set_jelly_spread(&mut self, x: f32) {
        if x.is_finite() {
            self.jelly_spread = clampf(x, 0.0, 1.0);
            self.size_jellies();
        }
    }

    /// How long the jellyfish's tentacles are next to the usual, 1 as it is.
    pub fn tentacles(&self) -> f32 {
        self.tentacles
    }

    pub fn set_tentacles(&mut self, k: f32) {
        if k.is_finite() && k > 0.0 {
            self.tentacles = k;
            self.dress_jellies();
        }
    }

    pub fn tentacles_spread(&self) -> f32 {
        self.tentacles_spread
    }

    pub fn set_tentacles_spread(&mut self, x: f32) {
        if x.is_finite() {
            self.tentacles_spread = clampf(x, 0.0, 1.0);
            self.dress_jellies();
        }
    }

    /// How large the jellyfish's mouth arms are next to the usual, 1 as it is.
    pub fn mouth_arms(&self) -> f32 {
        self.mouth_arms
    }

    pub fn set_mouth_arms(&mut self, k: f32) {
        if k.is_finite() && k > 0.0 {
            self.mouth_arms = k;
            self.dress_jellies();
        }
    }

    pub fn mouth_arms_spread(&self) -> f32 {
        self.mouth_arms_spread
    }

    pub fn set_mouth_arms_spread(&mut self, x: f32) {
        if x.is_finite() {
            self.mouth_arms_spread = clampf(x, 0.0, 1.0);
            self.dress_jellies();
        }
    }

    /// How much heavier than the water the jellyfish are next to the usual, 1 as it is.
    pub fn jelly_weight(&self) -> f32 {
        self.jelly_weight
    }

    pub fn set_jelly_weight(&mut self, k: f32) {
        if k.is_finite() && k > 0.0 {
            self.jelly_weight = k;
            self.dress_jellies();
        }
    }

    pub fn jelly_weight_spread(&self) -> f32 {
        self.jelly_weight_spread
    }

    pub fn set_jelly_weight_spread(&mut self, x: f32) {
        if x.is_finite() {
            self.jelly_weight_spread = clampf(x, 0.0, 1.0);
            self.dress_jellies();
        }
    }

    /// Whether reef manta rays are shown.
    pub fn show_manta(&self) -> bool {
        self.show_manta
    }

    pub fn set_show_manta(&mut self, show: bool) {
        self.show_manta = show;
    }

    /// How many manta rays glide, 1..=9.
    pub fn manta_count(&self) -> usize {
        self.manta_count
    }

    pub fn set_manta_count(&mut self, n: usize) {
        self.manta_count = n.clamp(1, self.fever.len());
    }

    pub fn manta_scale(&self) -> f32 {
        self.manta_scale
    }

    pub fn set_manta_scale(&mut self, k: f32) {
        if k.is_finite() && k > 0.0 {
            self.manta_scale = k;
            self.size_mantas();
        }
    }

    pub fn manta_spread(&self) -> f32 {
        self.manta_spread
    }

    pub fn set_manta_spread(&mut self, x: f32) {
        if x.is_finite() {
            self.manta_spread = clampf(x, 0.0, 1.0);
            self.size_mantas();
        }
    }

    pub fn set_manta_pace(&mut self, pace: f32) {
        if pace.is_finite() {
            self.manta_pace = clampf(pace, 0.3, 3.0);
            for m in &mut self.fever {
                m.set_pace(self.manta_pace);
            }
        }
    }

    pub fn set_manta_loops(&mut self, loops: f32) {
        if loops.is_finite() {
            self.manta_loops = clampf(loops, 0.0, 4.0);
            for m in &mut self.fever {
                m.set_loops(self.manta_loops);
            }
        }
    }

    pub fn set_manta_black(&mut self, black: bool) {
        self.manta_black = black;
        for m in &mut self.fever {
            m.set_black(black);
        }
    }

    /// Set OLED slow eye drift distance in characters (0 = off).
    pub fn set_oled_drift(&mut self, chars: f32) {
        if chars.is_finite() {
            self.place.get_mut().set_flight_chars(mx(chars, 0.0));
        }
    }

    /// Apply Surface-specific options (no-op on other scenes).
    pub fn set_surface_options(&mut self, opts: SurfaceOptions) {
        if let Place::Surface(s) = &mut self.place {
            s.apply_options(opts);
        }
    }

    fn size_mantas(&mut self) {
        let size = self.place.get().manta_size();
        for (i, m) in self.fever.iter_mut().enumerate() {
            m.set_size(size * self.manta_scale * (1.0 + self.manta_spread * SIZE_AT[i]));
        }
    }

    fn size_fish(&mut self) {
        let size = self.place.get().fish_size();
        for (i, f) in self.school.iter_mut().enumerate() {
            f.size = size * self.fish_scale * (1.0 + self.fish_spread * SIZE_AT[i]);
        }
    }

    fn size_crabs(&mut self) {
        let sea = self.place.get().seabed();
        for (i, c) in self.crabs.iter_mut().enumerate() {
            c.resize(BASE_W * self.crab_scale * (1.0 + self.crab_spread * SIZE_AT[i]), sea);
        }
    }

    fn size_jellies(&mut self) {
        let size = self.place.get().jelly_size();
        for (i, j) in self.bloom.iter_mut().enumerate() {
            j.set_size(size * self.jelly_scale * (1.0 + self.jelly_spread * SIZE_AT[i]));
        }
    }

    fn dress_jellies(&mut self) {
        for (i, j) in self.bloom.iter_mut().enumerate() {
            j.set_reach(self.tentacles * (1.0 + self.tentacles_spread * REACH_AT[i]));
            j.set_arm_scale(self.mouth_arms * (1.0 + self.mouth_arms_spread * ARMS_AT[i]));
            j.weight = self.jelly_weight * (1.0 + self.jelly_weight_spread * WEIGHT_AT[i]);
        }
    }

    /// What hangs from the jellyfish comes to hang the way they are going.
    fn settle_jellies(&mut self) {
        let (bounds, sea) = (self.place.get().bounds(), self.place.get().seabed());
        for _ in 0..120 {
            for j in self.bloom.iter_mut() {
                j.update(1.0 / 60.0, bounds, sea, V3::ZERO, &[], &[]);
            }
        }
    }

    fn build(
        kind: SceneKind,
        cols: usize,
        rows: usize,
        cell_aspect: f32,
        seed: u64,
        hidden: ScenerySet,
        scattered: Option<impl FnOnce(&mut ReefScene)>,
    ) -> ReefScene {
        let cols = cols.max(8);
        let rows = rows.max(4);
        let mut rng = Rng::new(seed);
        let place = match kind {
            SceneKind::Reef => Place::Reef(Box::new(Reef::new(cols, rows, cell_aspect, seed, &mut rng, hidden))),
            SceneKind::Aquarium => {
                Place::Aquarium(Box::new(Aquarium::new(cols, rows, cell_aspect, seed, &mut rng, hidden)))
            }
            SceneKind::Forest => Place::Forest(Box::new(Forest::new(cols, rows, cell_aspect, seed, &mut rng, hidden))),
            SceneKind::Surface => Place::Surface(Box::new(Surface::new(cols, rows, cell_aspect, seed, &mut rng))),
        };
        let p = place.get();
        // the first where the scene puts its crab; the others anywhere it goes, clear of each other
        let mut crabs = vec![Crab::new(p.crab_start(), p.seabed())];
        let mut more_crab_rng = Vec::with_capacity(MAX_COUNT - 1);
        for k in 1..MAX_COUNT {
            let mut own = Rng::new(seed ^ 0xC4AB ^ ((k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)));
            let mut c = Crab::indexed(p.crab_start(), p.seabed(), k);
            for _ in 0..12 {
                c.scatter(&mut own, p.ground(), p.seabed());
                if !crabs.iter().any(|o| length(o.pos - c.pos) < 2.6 * BASE_W) {
                    break;
                }
            }
            crabs.push(c);
            more_crab_rng.push(own);
        }
        let k = p.fish_size() / 1.2;
        let school = (0..MAX_COUNT as u16)
            .map(|i| {
                let mut f = Fish::sized(p.fish_size(), if i == 0 { 1 } else { 300 + i });
                let n = i as f32;
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let off = v3(side * 0.7 * k * i.div_ceil(2) as f32, 0.25 * k * n, -0.3 * k * n);
                f.pos = if i == 0 { p.fish_start() } else { p.bounds().fit(p.seabed(), p.fish_start() + off, 0.9) };
                f
            })
            .collect();

        // each jellyfish begins in a part of the water of its own, further back than the fish
        let spots = [
            v3(-0.55, 0.8, -0.5),
            v3(0.6, 0.55, -1.5),
            v3(0.1, 0.9, -1.0),
            v3(-0.8, 0.5, -1.9),
            v3(0.85, 0.85, 0.2),
            v3(-0.3, 0.65, -1.3),
            v3(0.4, 0.75, -0.7),
            v3(-0.7, 0.85, -1.6),
            v3(0.7, 0.45, -1.2),
        ];
        let room = p.bounds();
        let sea = p.seabed();
        let bloom: Vec<Jellyfish> = spots
            .iter()
            .enumerate()
            .map(|(i, &at)| {
                let z = if room.wall.is_some() { lerp(room.z_lo, room.z_hi, 0.5 + 0.25 * at.z) } else { at.z };
                let wide = room.wall.unwrap_or(room.half_w * mx(room.eye.z - z, 1.0) / mx(room.eye.z, 1.0));
                let low = room.bed(sea, at.x * wide, z);
                let y = lerp(low, room.ceiling(z) + 0.3 * p.fish_size(), at.y);
                Jellyfish::new(i, p.jelly_size(), v3(at.x * wide, y, z), seed)
            })
            .collect();

        let mut fever = Vec::with_capacity(MAX_COUNT);
        let mut kin_pos = Vec::with_capacity(MAX_COUNT);
        for i in 0..MAX_COUNT {
            let m_seed = seed ^ 0x4A47_A000 ^ ((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let m = Manta::new(i, p.manta_size(), room, sea, p.is_from_below(), &kin_pos, m_seed);
            kin_pos.push(m.pos);
            fever.push(m);
        }

        let n = cols * rows;
        let mut scene = ReefScene {
            cols,
            rows,
            kind,
            hidden,
            buf: CellBuffer::new(cols, rows),
            time: 0.0,
            show_hud: true,
            show_fish: true,
            show_crab: true,
            show_jelly: false,
            show_manta: false,
            school,
            crabs,
            bloom,
            fever,
            char_count: 0,
            fps: 0.0,
            clock: None,
            cells: vec![0; n * 4],
            glow: vec![0; n * 4],
            place,
            fish_count: 1,
            fish_scale: 1.0,
            fish_spread: 0.0,
            lowest_spread: 0.0,
            crab_count: 1,
            crab_scale: 1.0,
            crab_spread: 0.0,
            jelly_count: 1,
            jelly_scale: 1.0,
            jelly_spread: 0.0,
            tentacles: 1.0,
            tentacles_spread: 0.0,
            mouth_arms: 1.0,
            mouth_arms_spread: 0.0,
            jelly_weight: 1.0,
            jelly_weight_spread: 0.0,
            manta_count: 1,
            manta_scale: 1.0,
            manta_spread: 0.0,
            manta_pace: 1.0,
            manta_loops: 1.0,
            manta_black: true,
            rng,
            silt: Vec::new(),
            haze_amount: vec![0.0; n],
            haze_color: vec![V3::ZERO; n],
            hazed: Vec::new(),
            acc: 0.0,
            crab_rng: Rng::new(seed ^ 0xC4AB),
            more_crab_rng,
            glow_a: vec![V3::ZERO; n],
            glow_b: vec![V3::ZERO; n],
        };
        let mut want_jelly = false;
        if let Some(setup) = scattered {
            setup(&mut scene);
            // keep jellyfish off until after they scatter and the scene settles,
            // so fish and crabs settle the same way as without jellyfish
            want_jelly = scene.show_jelly;
            scene.show_jelly = false;
            let mut dice = Rng::new(seed ^ SCATTER_DICE);
            let walkable = scene.place.get().walkable();
            let place = scene.place.get_mut();
            scene.crabs[0].scatter(&mut dice, place.ground(), place.seabed());
            // a hidden crab is nothing for the fish to keep clear of
            place.bounds_mut().crab = (scene.show_crab && walkable).then_some(scene.crabs[0].pos);
            for f in scene.school.iter_mut() {
                f.scatter(&mut dice, place.bounds(), place.seabed());
            }
            for i in 0..scene.bloom.len() {
                let (others, rest) = scene.bloom.split_at_mut(i);
                rest[0].scatter(place.bounds(), place.seabed(), others);
            }
        }
        // let everything settle before the first frame
        for _ in 0..90 {
            scene.tick(1.0 / 60.0);
        }
        if want_jelly {
            scene.set_show_jelly(true);
        }
        scene
    }

    // simulation

    pub fn advance(&mut self, dt: f32) {
        self.acc += mn(mx(dt, 0.0), 0.1);
        let h: f32 = 1.0 / 60.0;
        while self.acc >= h {
            self.acc -= h;
            self.tick(h);
        }
    }

    fn tick(&mut self, h: f32) {
        self.time += h;
        let time = self.time;
        set_haze_from(self.place.get().haze_from());
        let crab_shown = self.show_crab && self.place.get().walkable();
        if self.show_fish {
            let place = self.place.get_mut();
            let b = place.bounds_mut();
            b.crab = crab_shown.then_some(self.crabs[0].pos);
            b.crab_claws_up = crab_shown && self.crabs[0].rear > 0.5;
            b.more_crabs.clear();
            if crab_shown && self.crab_count > 1 {
                b.more_crabs.extend(self.crabs[1..self.crab_count].iter().map(|c| c.pos));
            }
            let (bounds, sea) = (place.bounds(), place.seabed());
            for (i, f) in self.school[..self.fish_count].iter_mut().enumerate() {
                if self.lowest_spread != 0.0 {
                    let mut fb = bounds.clone();
                    fb.lowest = clampf(fb.lowest + self.lowest_spread * LOWEST_AT[i], 0.0, 1.0);
                    f.update(h, time, &mut self.rng, &fb, sea);
                } else {
                    f.update(h, time, &mut self.rng, bounds, sea);
                }
            }
            self.keep_apart();
        }
        if crab_shown {
            let n = self.crab_count;
            let swimming: &[Fish] = if self.show_fish { &self.school[..self.fish_count] } else { &[] };
            let mut stirs: Vec<Stir> = Vec::new();
            for k in 0..n {
                let crab_pos = self.crabs[k].pos;
                let crab_w = self.crabs[k].width();
                let mut nearest: Option<&Fish> = None;
                for f in swimming {
                    if nearest.is_none_or(|b| length(f.pos - crab_pos) < length(b.pos - crab_pos)) {
                        nearest = Some(f);
                    }
                }
                let place = self.place.get();
                let sea = place.seabed();
                if n > 1 {
                    let mut ground = place.ground().clone();
                    for (j, o) in self.crabs[..n].iter().enumerate() {
                        if j != k {
                            ground.blocks.push((o.pos, 0.85 * (crab_w + o.width()) + 0.1));
                        }
                    }
                    let rng = if k == 0 { &mut self.crab_rng } else { &mut self.more_crab_rng[k - 1] };
                    self.crabs[k].update(h, time, rng, &ground, sea, nearest);
                } else {
                    self.crabs[0].update(h, time, &mut self.crab_rng, place.ground(), sea, nearest);
                }
                stirs.extend(self.crabs[k].take_stirs());
            }
            for s in stirs {
                self.stir(s);
            }
            // two shells cannot be in one place
            for i in 0..n.saturating_sub(1) {
                for j in (i + 1)..n {
                    let (a, b) = (&self.crabs[i], &self.crabs[j]);
                    let d = v3(b.pos.x - a.pos.x, 0.0, b.pos.z - a.pos.z);
                    let dist = length(d);
                    let room = 0.62 * (a.width() + b.width());
                    if dist.partial_cmp(&room) != Some(std::cmp::Ordering::Less) {
                        continue;
                    }
                    let push = (if dist > 1e-4 { d / dist } else { v3(1.0, 0.0, 0.0) }) * ((room - dist) * 0.5);
                    self.crabs[i].shove(-push);
                    self.crabs[j].shove(push);
                }
            }
        }
        if self.show_jelly {
            let n = self.jelly_count;
            let place = self.place.get();
            let bounds = place.bounds();
            let sea = place.seabed();
            let current = place.current(time);
            let mut movers: Vec<&dyn Mover> = Vec::with_capacity(self.fish_count + self.crab_count);
            if self.show_fish {
                for f in &self.school[..self.fish_count] {
                    movers.push(f);
                }
            }
            if crab_shown {
                for c in &self.crabs[..self.crab_count] {
                    movers.push(c);
                }
            }
            for i in 0..n {
                let (left, rest) = self.bloom.split_at_mut(i);
                let (j, right) = rest.split_first_mut().unwrap();
                let mut others: Vec<&Jellyfish> = Vec::with_capacity(n.saturating_sub(1));
                for o in left.iter() {
                    others.push(o);
                }
                for o in right[..(n - 1 - i)].iter() {
                    others.push(o);
                }
                j.update(h, bounds, sea, current, &movers, &others);
            }
            self.keep_clear();
        }
        if self.show_manta {
            let n = self.manta_count;
            let place = self.place.get();
            let bounds = place.bounds();
            let sea = place.seabed();
            let from_below = place.is_from_below();
            let current = place.current(time);
            let mut peers: Vec<MantaPeer> =
                Vec::with_capacity(self.fish_count + self.crab_count + self.jelly_count + n);
            if self.show_fish {
                for (id, f) in self.school[..self.fish_count].iter().enumerate() {
                    peers.push(MantaPeer {
                        id: 100 + id,
                        is_manta: false,
                        on_floor: false,
                        pos: f.pos,
                        vel: f.vel,
                        facing: f.f,
                        size: f.size,
                        radius: 0.25 * f.size,
                        reach: 0.25 * f.size,
                        alarm: 0.0,
                    });
                }
            }
            if crab_shown {
                for (id, c) in self.crabs[..self.crab_count].iter().enumerate() {
                    peers.push(MantaPeer {
                        id: 200 + id,
                        is_manta: false,
                        on_floor: true,
                        pos: c.pos,
                        vel: c.vel,
                        facing: v3(1.0, 0.0, 0.0),
                        size: c.width(),
                        radius: 0.6 * c.width(),
                        reach: 0.2 * c.width(),
                        alarm: c.rear,
                    });
                }
            }
            if self.show_jelly {
                for (id, j) in self.bloom[..self.jelly_count].iter().enumerate() {
                    peers.push(MantaPeer {
                        id: 300 + id,
                        is_manta: false,
                        on_floor: false,
                        pos: j.pos,
                        vel: j.vel,
                        facing: v3(0.0, 1.0, 0.0),
                        size: j.size(),
                        radius: 0.45 * j.size(),
                        reach: 0.5 * j.size(),
                        alarm: 0.0,
                    });
                }
            }
            for m in &self.fever[..n] {
                peers.push(MantaPeer {
                    id: m.id(),
                    is_manta: true,
                    on_floor: false,
                    pos: m.pos,
                    vel: m.vel,
                    facing: m.facing(),
                    size: m.size(),
                    radius: m.radius(),
                    reach: m.reach(),
                    alarm: 0.0,
                });
            }
            for m in &mut self.fever[..n] {
                m.update(h, current, sea, bounds, from_below, &peers);
            }
            // Keep manta rays from overlapping each other
            for i in 0..n.saturating_sub(1) {
                for j in (i + 1)..n {
                    let d = self.fever[j].pos - self.fever[i].pos;
                    let dist = length(d);
                    let room = 0.28 * (self.fever[i].size() + self.fever[j].size());
                    if dist.partial_cmp(&room) != Some(std::cmp::Ordering::Less) {
                        continue;
                    }
                    let push = (if dist > 1e-4 { d / dist } else { v3(0.0, 1.0, 0.0) }) * ((room - dist) * 0.5);
                    self.fever[i].shove(-push);
                    self.fever[j].shove(push);
                }
            }
        }
        let who = who!(self);
        self.place.get_mut().step(h, time, &mut self.rng, who);
        self.settle_silt(h);
    }

    /// Bells make room for each other, and a fish and a bell for one another:
    /// the bell gives more.
    fn keep_clear(&mut self) {
        let n = self.jelly_count;
        for i in 0..n {
            for j in (i + 1)..n {
                let (left, right) = self.bloom.split_at_mut(j);
                Jellyfish::keep_clear_pair(&mut left[i], &mut right[0]);
            }
            if self.show_fish {
                let a = &mut self.bloom[i];
                for f in self.school[..self.fish_count].iter_mut() {
                    let reach = f.f * (0.45 * f.size);
                    let r2 = length_squared(reach);
                    let along = if r2 > 1e-8 { clampf(dot(a.pos - f.pos, reach) / r2, -1.0, 1.0) } else { 0.0 };
                    let d = a.pos - (f.pos + reach * along);
                    let dist = length(d);
                    let room = 0.2 * f.size + 0.42 * a.size();
                    if dist.partial_cmp(&room) != Some(std::cmp::Ordering::Less) {
                        continue;
                    }
                    let push = (if dist > 1e-4 { d / dist } else { v3(0.0, 1.0, 0.0) }) * (room - dist);
                    a.pos += push * 0.7;
                    f.pos -= push * 0.3;
                }
            }
        }
    }

    /// Two fish cannot be in one place: where their bodies, taken as a rod
    /// from snout to tail with some thickness, would go into each other,
    /// each is pushed half the way out.
    fn keep_apart(&mut self) {
        let n = self.fish_count;
        for i in 0..n.saturating_sub(1) {
            for j in (i + 1)..n {
                let (a, b) = (&self.school[i], &self.school[j]);
                let (ra, rb) = (0.45 * a.size, 0.45 * b.size);
                let (pa, pb) = closest(a.pos + a.f * ra, a.pos - a.f * ra, b.pos + b.f * rb, b.pos - b.f * rb);
                let d = pb - pa;
                let dist = length(d);
                let room = 0.27 * (a.size + b.size);
                // upstream's `guard dist < room`, which a NaN also fails
                if dist.partial_cmp(&room) != Some(std::cmp::Ordering::Less) {
                    continue;
                }
                let away = if dist > 1e-4 { d / dist } else { v3(0.0, 1.0, 0.0) };
                let push = away * ((room - dist) * 0.5);
                self.school[i].pos -= push;
                self.school[j].pos += push;
            }
        }
    }

    /// The sand gives where it is dug into, and what was lying loose on it
    /// goes up into the water.
    fn stir(&mut self, s: Stir) {
        let sea = self.place.get().seabed();
        if s.kind == StirKind::Snap || !(sea.bare || sea.spread(s.at.x, s.at.z) > 1.05) {
            return;
        }
        let mut force = s.force;
        if s.kind == StirKind::Step {
            // only a foot coming down at a run raises anything, and not every one
            if !(force > 0.33 && self.crab_rng.uni() < 0.35) {
                return;
            }
            force = 0.15 + 0.3 * force;
        }
        let dig = s.kind == StirKind::Dig;
        if dig {
            self.place.get_mut().seabed_mut().press(s.at.x, s.at.z, 0.055, 0.014);
        }
        let much = 0.4 + 0.6 * force;
        for _ in 0..(3.0 + 13.0 * force) as i64 {
            let up = self.crab_rng.range(0.02, 0.12) * much;
            let out = self.crab_rng.range(0.04, 0.22) * much;
            let life = self.crab_rng.range(2.0, 4.5);
            self.fling(s.at, up, out, life, false);
        }
        if dig {
            for _ in 0..5 {
                let up = self.crab_rng.range(0.15, 0.3);
                let out = self.crab_rng.range(0.04, 0.16);
                self.fling(s.at, up, out, 3.0, true);
            }
        }
    }

    fn fling(&mut self, at: V3, up: f32, out: f32, life: f32, grain: bool) {
        if self.silt.len() >= 400 {
            return;
        }
        let a = self.crab_rng.range(0.0, TAU);
        let away = v3(a.cos(), 0.0, a.sin());
        let p = at + away * self.crab_rng.range(0.0, 0.03) + v3(0.0, 0.012, 0.0);
        self.silt.push(Silt { p, v: away * out + v3(0.0, up, 0.0), age: 0.0, life, grain });
    }

    fn settle_silt(&mut self, h: f32) {
        let time = self.time;
        let sea = self.place.get().seabed();
        let mut k = 0;
        while k < self.silt.len() {
            let mut s = self.silt[k];
            s.age += h;
            if s.grain {
                s.v.y -= 0.9 * h;
                s.v *= 1.0 - 0.8 * h;
            } else {
                // the water stops it almost at once; then it drifts with the current and sinks slowly
                s.v *= 1.0 - 2.4 * h;
                s.v.y -= 0.012 * h;
                s.p.x += (0.025 + 0.012 * (time * 1.1 + s.p.z * 31.0 + s.life * 5.0).sin()) * h;
            }
            s.p += s.v * h;
            let floor = sea.height(s.p.x, s.p.z);
            if s.age > s.life || (s.grain && s.p.y < floor) {
                self.silt.remove(k);
                continue;
            }
            s.p.y = mx(s.p.y, floor + 0.004);
            self.silt[k] = s;
            k += 1;
        }
    }

    // drawing

    pub fn render(&mut self) {
        let time = self.time;
        set_haze_from(self.place.get().haze_from());
        set_light_dir(self.place.get().light_toward());
        self.place.get_mut().look(time);
        self.buf.clear();
        let who = who!(self);
        let (cols, rows, silt) = (self.cols, self.rows, &self.silt);
        let haze_amount = &mut self.haze_amount;
        let haze_color = &mut self.haze_color;
        let hazed = &mut self.hazed;
        let mut cast = |buf: &mut CellBuffer, cam: &Camera| {
            for f in who.school {
                f.draw(buf, cam, time);
            }
            for c in who.crabs {
                c.draw(buf, cam, time);
            }
            for j in who.drifters {
                j.draw(buf, cam, time);
            }
            for (idx, m) in who.rays.iter().enumerate() {
                m.draw(buf, cam, time, manta::FIRST_OID + idx as u16 * manta::OIDS);
            }
        };
        let mut silt = |buf: &mut CellBuffer, cam: &Camera| {
            draw_silt(buf, cam, silt, cols, rows, haze_amount, haze_color, hazed);
        };
        self.place.get_mut().draw(&mut self.buf, time, who, &mut cast, &mut silt);
        self.resolve();
        self.apply_haze();
        self.place.get().finish(&mut self.buf, time);
        if self.show_hud {
            self.draw_hud();
        }
        self.draw_clock();
        self.pack();
    }

    fn resolve(&mut self) {
        let mut n = 0;
        let body_n = fish::RAMP.len() as f32;
        let who = who!(self);
        let place = self.place.get();
        let crabs = &self.crabs;
        let bloom = &self.bloom;
        let fever = &self.fever;
        let buf = &mut self.buf;
        for r in 0..self.rows {
            for c in 0..self.cols {
                let i = r * self.cols + c;
                match buf.mat[i] {
                    mat::DIRECT => {
                        n += 1;
                    }
                    mat::BODY => {
                        n += 1;
                        let l = buf.lum[i];
                        let (base, mark) = fish::skin(buf.par[i]);
                        let (g, col) = match mark {
                            // the dark edge of a bar
                            3 => (b'|', base * (0.45 + 0.5 * l)),
                            4 => (b'_', base * (0.5 + 0.5 * l)),
                            2 => (b'@', base),
                            1 => (b'0', base * mn(1.0, 0.6 + 0.6 * l)),
                            _ => {
                                let e = buf.rim(c, r);
                                if e.edge && l < 0.5 {
                                    (rim_glyph(e.gx, e.gy, true), base * (0.3 + 0.6 * l))
                                } else {
                                    let k = ((l.powf(0.85) * body_n) as usize).min(fish::RAMP.len() - 1);
                                    (fish::RAMP[k], base * (0.36 + 0.7 * l))
                                }
                            }
                        };
                        buf.glyph[i] = g;
                        buf.color[i] = col;
                    }
                    mat::SHELL | mat::LIMB => {
                        n += 1;
                        let crab = crabs.iter().find(|cr| cr.owns(buf.oid[i])).unwrap_or(&crabs[0]);
                        (buf.glyph[i], buf.color[i]) = crab_cell(buf, crab, c, r);
                    }
                    mat::BELL | mat::FRILL => {
                        n += 1;
                        let idx = (buf.oid[i].saturating_sub(jellyfish::FIRST_OID) / jellyfish::OIDS) as usize;
                        let jelly = &bloom[idx.min(bloom.len() - 1)];
                        (buf.glyph[i], buf.color[i]) = if buf.mat[i] == mat::BELL {
                            jelly.bell_cell(buf, c, r)
                        } else {
                            jelly.strand_cell(buf, c, r)
                        };
                    }
                    mat::MANTA => {
                        n += 1;
                        let rel = buf.oid[i].saturating_sub(manta::FIRST_OID);
                        let idx = (rel / manta::OIDS) as usize;
                        let part = rel % manta::OIDS;
                        let ray = &fever[idx.min(fever.len() - 1)];
                        (buf.glyph[i], buf.color[i]) = ray.cell(buf, c, r, part);
                    }
                    _ => {
                        if place.resolve(buf, c, r, self.time, who) {
                            n += 1;
                        }
                    }
                }
            }
        }
        self.char_count = n;
    }

    /// Each body cell with thin silt in front of it keeps its character and
    /// goes towards the colour of the dust (upstream v1.7.0 a081279).
    fn apply_haze(&mut self) {
        for &i in &self.hazed {
            let a = self.haze_amount[i];
            let m = self.buf.mat[i];
            if m != mat::EMPTY && m != mat::SAND && m != mat::DIRECT && self.buf.glyph[i] != 0 && a > 0.0 {
                self.buf.color[i] = lerp3(self.buf.color[i], self.haze_color[i] / a, mn(a, HAZE_MOST));
            }
            self.haze_amount[i] = 0.0;
            self.haze_color[i] = V3::ZERO;
        }
        self.hazed.clear();
    }

    /// The status line, `tail 1.3 Hz   speed 0.46   chars 3995   30 fps`
    /// (the frame rate once `fps` is known), or only the characters and the
    /// frame rate with no fish.
    pub fn hud_text(&self) -> String {
        let fish = self.fish();
        let mut text = if self.show_fish {
            format!("tail {:.1} Hz   speed {:.2}   chars {}", fish.hz as f64, fish.speed as f64, self.char_count)
        } else {
            format!("chars {}", self.char_count)
        };
        if self.fps > 0.0 {
            text += &format!("   {:.0} fps", self.fps as f64);
        }
        text
    }

    fn draw_hud(&mut self) {
        if !(self.rows > 24 && self.cols > 60) {
            return;
        }
        let text = self.hud_text();
        let row = 2;
        let tint = v3(0.50, 0.55, 0.63);
        for (col, b) in (4..self.cols - 1).zip(text.bytes()) {
            let i = row * self.cols + col;
            self.buf.glyph[i] = if b == 32 { 0 } else { b };
            self.buf.color[i] = tint;
        }
    }

    /// The most columns the status line can reach: every cell drawn and the
    /// frame rate shown with three digits.
    fn hud_widest(&self) -> usize {
        let cells = "9".repeat((self.cols * self.rows).to_string().len());
        let fish = self.fish();
        let text = if self.show_fish {
            format!("tail {:.1} Hz   speed {:.2}   chars {cells}", fish.hz as f64, fish.speed as f64)
        } else {
            format!("chars {cells}")
        };
        4 + text.len() + "   999 fps".len()
    }

    /// The clock, right-aligned on the status line's row with the same
    /// margin, or a row lower where the status line could come near it.
    /// That goes by the widest the status line can get, so the clock doesn't
    /// hop between rows as its numbers change.
    fn draw_clock(&mut self) {
        let Some(text) = self.clock.clone() else { return };
        if !(self.rows > 24 && self.cols > 60) {
            return;
        }
        let end = self.cols - 4;
        let Some(start) = end.checked_sub(text.len()).filter(|&s| s >= 4) else { return };
        let row = if self.show_hud && self.hud_widest() + 6 > start { 3 } else { 2 };
        let tint = v3(0.50, 0.55, 0.63);
        // with a blank cell either side, so a light ray never runs into the time
        let padded = std::iter::once(32).chain(text.bytes()).chain(std::iter::once(32));
        for (col, b) in (start - 1..=end).zip(padded) {
            let i = row * self.cols + col;
            self.buf.glyph[i] = if b == 32 { 0 } else { b };
            self.buf.color[i] = tint;
        }
    }

    fn pack(&mut self) {
        let n = self.cols * self.rows;
        for i in 0..n {
            let g = self.buf.glyph[i];
            let c = self.buf.color[i];
            self.cells[i * 4] = (clamp01(c.x) * 255.0) as u8;
            self.cells[i * 4 + 1] = (clamp01(c.y) * 255.0) as u8;
            self.cells[i * 4 + 2] = (clamp01(c.z) * 255.0) as u8;
            self.cells[i * 4 + 3] = if g > 32 && g < 127 { g - 32 } else { 0 };
            self.glow_a[i] = c * ink(g);
        }
        // blur: wide across, narrow down (cells are twice as tall as wide)
        let (cols, rows) = (self.cols, self.rows);
        blur_h(&self.glow_a, &mut self.glow_b, cols, rows, 3);
        blur_h(&self.glow_b, &mut self.glow_a, cols, rows, 2);
        blur_v(&self.glow_a, &mut self.glow_b, cols, rows, 1);
        blur_v(&self.glow_b, &mut self.glow_a, cols, rows, 1);
        for i in 0..n {
            let c = self.glow_a[i];
            self.glow[i * 4] = (clamp01(c.x) * 255.0) as u8;
            self.glow[i * 4 + 1] = (clamp01(c.y) * 255.0) as u8;
            self.glow[i * 4 + 2] = (clamp01(c.z) * 255.0) as u8;
            self.glow[i * 4 + 3] = 255;
        }
    }

    /// The frame as plain text (for tests and curiosity).
    pub fn text(&self) -> String {
        let mut out = String::with_capacity((self.cols + 1) * self.rows);
        for r in 0..self.rows {
            for c in 0..self.cols {
                let g = self.buf.glyph[r * self.cols + c];
                out.push(if g > 32 && g < 127 { g as char } else { ' ' });
            }
            out.push('\n');
        }
        out
    }
}

/// The nearest points of two segments.
fn closest(p1: V3, q1: V3, p2: V3, q2: V3) -> (V3, V3) {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    let (c, b) = (dot(d1, r), dot(d1, d2));
    let den = a * e - b * b;
    let mut s = if den > 1e-6 { clampf((b * f - c * e) / den, 0.0, 1.0) } else { 0.0 };
    let mut t = (b * s + f) / e;
    if t < 0.0 {
        t = 0.0;
        s = clampf(-c / a, 0.0, 1.0);
    } else if t > 1.0 {
        t = 1.0;
        s = clampf((b - c) / a, 0.0, 1.0);
    }
    (p1 + d1 * s, p2 + d2 * t)
}

#[allow(clippy::too_many_arguments)]
fn draw_silt(
    buf: &mut CellBuffer,
    cam: &Camera,
    silt: &[Silt],
    cols: usize,
    rows: usize,
    haze_amount: &mut [f32],
    haze_color: &mut [V3],
    hazed: &mut Vec<usize>,
) {
    let dust = rgb(226.0, 204.0, 164.0);
    for s in silt {
        let p = cam.project(s.p);
        if p.z < 0.6 {
            continue;
        }
        if s.grain {
            buf.plot(p, if s.v.y > 0.0 { b'\'' } else { b',' }, dust * (0.9 * fog(p.z)));
            continue;
        }
        // thick at first and hiding what is behind it; thinned out, a haze over a body behind it
        let f = 1.0 - s.age / s.life;
        if f < 0.5 {
            if !(p.x >= 0.0 && p.y >= 0.0 && p.x < cols as f32 && p.y < rows as f32) {
                continue;
            }
            let i = p.y as usize * cols + p.x as usize;
            let m = buf.mat[i];
            if m != mat::EMPTY && m != mat::SAND && m != mat::DIRECT {
                let a = HAZE_OF_SPECK * 2.0 * f;
                if p.z < buf.depth[i] && a > 0.0 {
                    if haze_amount[i] == 0.0 {
                        hazed.push(i);
                    }
                    haze_amount[i] += a;
                    haze_color[i] += dust * (0.7 * fog(p.z) * a);
                }
                continue;
            }
        }
        buf.plot(p, if f > 0.5 { b':' } else { b'.' }, dust * ((0.4 + 0.6 * f) * fog(p.z)));
    }
}

fn crab_cell(b: &CellBuffer, crab: &Crab, c: usize, r: usize) -> (u8, V3) {
    let i = r * b.cols + c;
    let (l, p) = (b.lum[i], b.par[i]);
    let fill = crab::RAMP[((l.powf(0.85) * crab::RAMP.len() as f32) as usize).min(crab::RAMP.len() - 1)];
    if b.mat[i] == mat::LIMB {
        let base = crab::limb_color(p.x);
        let e = b.rim(c, r);
        if p.x < 2.0 && !crab.outlined_legs {
            // a leg is a bundle of strokes that run along it, darker at its edges
            return (stroke_glyph(p.y, p.z), base * ((0.42 + 0.58 * l) * if e.edge { 0.5 } else { 1.0 }));
        }
        if e.edge {
            return (rim_glyph(e.gx, e.gy, true), base * (0.42 + 0.58 * l));
        }
        return (fill, base * (0.4 + 0.66 * l));
    }
    let eye = b.oid[i] != crab.shell_oid;
    let (base, mark) = crab.skin(p, eye);
    if mark == 2 {
        return (b'@', base);
    }
    if eye {
        return (b'0', base * mn(1.0, 0.55 + 0.6 * l));
    }
    let e = b.rim(c, r);
    // only the sides get an outline: the shell is a few rows high
    if e.edge && e.gx.abs() > e.gy.abs() {
        return (if e.gx > 0.0 { b'(' } else { b')' }, base * (0.4 + 0.6 * l));
    }
    (fill, base * (0.4 + 0.66 * l))
}

#[inline(always)]
fn ink(g: u8) -> f32 {
    match g {
        0 | 32 => 0.0,
        46 | 44 | 39 | 96 => 0.3, // . , ' `
        45 | 95 | 58 | 59 | 47 | 92 | 124 | 40 | 41 | 43 | 61 | 42 => 0.6,
        _ => 1.0,
    }
}

fn blur_h(src: &[V3], dst: &mut [V3], cols: usize, rows: usize, rad: i64) {
    let k = 1.0 / (2 * rad + 1) as f32;
    let last = cols as i64 - 1;
    for r in 0..rows {
        let o = r * cols;
        let mut sum = V3::ZERO;
        for c in -rad..=rad {
            sum += src[o + c.clamp(0, last) as usize];
        }
        for c in 0..cols as i64 {
            dst[o + c as usize] = sum * k;
            sum += src[o + (c + rad + 1).min(last) as usize] - src[o + (c - rad).max(0) as usize];
        }
    }
}

fn blur_v(src: &[V3], dst: &mut [V3], cols: usize, rows: usize, rad: i64) {
    let k = 1.0 / (2 * rad + 1) as f32;
    let last = rows as i64 - 1;
    for c in 0..cols {
        let mut sum = V3::ZERO;
        for r in -rad..=rad {
            sum += src[r.clamp(0, last) as usize * cols + c];
        }
        for r in 0..rows as i64 {
            dst[r as usize * cols + c] = sum * k;
            sum += src[(r + rad + 1).min(last) as usize * cols + c] - src[(r - rad).max(0) as usize * cols + c];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::habitat::Scenery;
    use crate::seabed::Seabed;

    fn reef(s: &ReefScene) -> &Reef {
        match &s.place {
            Place::Reef(r) => r,
            _ => panic!("not the reef"),
        }
    }

    #[test]
    fn a_frame_has_a_fish_and_an_anemone() {
        let mut s = ReefScene::new(190, 62, 2.0, 7);
        for _ in 0..60 {
            s.advance(1.0 / 30.0);
        }
        s.render();
        let text = s.text();
        assert!(s.char_count > 1000, "only {} characters", s.char_count);
        // anemone ramp and fish ramp both show up
        assert!(text.contains(':') && text.contains('0'));
        assert!(fish::RAMP.iter().any(|&g| text.as_bytes().contains(&g)));
        assert!(text.contains("tail ") && text.contains("chars "));
        assert!(s.fish().pos.x.is_finite() && s.fish().pos.y.is_finite() && s.fish().pos.z.is_finite());
    }

    #[test]
    fn same_seed_same_frame() {
        let mut a = ReefScene::new(120, 40, 2.0, 99);
        let mut b = ReefScene::new(120, 40, 2.0, 99);
        for _ in 0..45 {
            a.advance(1.0 / 30.0);
            b.advance(1.0 / 30.0);
        }
        a.render();
        b.render();
        assert_eq!(a.cells, b.cells);
        assert_eq!(a.glow, b.glow);
    }

    #[test]
    fn hud_hides_on_small_grids_and_when_off() {
        let mut s = ReefScene::new(40, 14, 2.0, 1);
        s.render();
        assert!(!s.text().contains("tail"));
        let mut s = ReefScene::new(190, 62, 2.0, 1);
        s.show_hud = false;
        s.render();
        assert!(!s.text().contains("tail"));
    }

    #[test]
    fn the_clock_sits_top_right_only_when_asked() {
        let mut s = ReefScene::new(190, 62, 2.0, 1);
        s.render();
        let plain: Vec<String> = s.text().lines().map(String::from).collect();
        s.clock = Some("9:41 PM".into());
        s.render();
        let rows: Vec<String> = s.text().lines().map(String::from).collect();
        // on the status line's row, 4 columns in from the right like the
        // status line from the left, and nothing else changes
        assert!(rows[2].starts_with("    tail ") && rows[2].ends_with("9:41 PM    "), "{:?}", rows[2]);
        for (r, (a, b)) in plain.iter().zip(&rows).enumerate() {
            if r != 2 {
                assert_eq!(a, b, "row {r}");
            }
        }
        // without the status line it keeps its place
        s.show_hud = false;
        s.render();
        let row = s.text().lines().nth(2).unwrap().to_string();
        assert!(row.ends_with("9:41 PM    ") && !row.contains("tail"), "{row:?}");
        // a blank cell either side of it, whatever the scene draws there
        let cols = s.cols;
        s.buf.glyph[2 * cols..3 * cols].fill(b'/');
        s.draw_clock();
        let row: String =
            s.buf.glyph[2 * cols..3 * cols].iter().map(|&g| if g == 0 { ' ' } else { g as char }).collect();
        assert!(row.ends_with("/ 9:41 PM ///") && row.starts_with("////"), "{row:?}");
        // where the status line could come near it, it drops a row, with the
        // frame rate measured or not yet (62 columns: the time starts at
        // column 50, which the status line nearly reaches with a frame rate)
        for fps in [0.0, 30.0] {
            let mut s = ReefScene::new(62, 30, 2.0, 1);
            s.fps = fps;
            s.clock = Some("12:59 AM".into());
            s.render();
            let rows: Vec<String> = s.text().lines().map(String::from).collect();
            assert!(rows[3].ends_with("12:59 AM    ") && !rows[2].contains("AM"), "{:?} {:?}", rows[2], rows[3]);
            s.fps = 999.0;
            assert!(4 + s.hud_text().len() <= s.hud_widest(), "{}", s.hud_text());
            // without the fish the status line is short, and the clock stays up
            s.show_fish = false;
            s.render();
            let rows: Vec<String> = s.text().lines().map(String::from).collect();
            assert!(rows[2].ends_with("12:59 AM    ") && rows[2].starts_with("    chars "), "{:?}", rows[2]);
            assert!(4 + s.hud_text().len() <= s.hud_widest(), "{}", s.hud_text());
        }
        // too small for it, like the status line
        let mut s = ReefScene::new(40, 14, 2.0, 1);
        s.clock = Some("9:41 PM".into());
        s.render();
        assert!(!s.text().contains("9:41"));
    }

    #[test]
    fn tiny_and_portrait_grids_work() {
        for (c, r) in [(1, 1), (8, 4), (38, 14), (60, 190), (400, 120)] {
            let mut s = ReefScene::new(c, r, 2.0, 3);
            s.advance(0.5);
            s.render();
            assert_eq!(s.cells.len(), s.cols * s.rows * 4);
        }
    }

    #[test]
    fn the_aquarium_is_a_scene_of_its_own() {
        assert_eq!(ReefScene::new(120, 40, 2.0, 5).kind, SceneKind::Reef);
        let mut a = ReefScene::of_kind(SceneKind::Aquarium, 190, 62, 2.0, 7);
        let mut b = ReefScene::of_kind(SceneKind::Aquarium, 190, 62, 2.0, 7);
        assert_eq!(a.kind, SceneKind::Aquarium);
        assert!(matches!(a.place, Place::Aquarium(_)));
        for _ in 0..90 {
            a.advance(1.0 / 30.0);
            b.advance(1.0 / 30.0);
        }
        a.render();
        b.render();
        assert_eq!(a.cells, b.cells);
        // the glass and the sand, the stones, the weed and the clam
        for m in [mat::WALL, mat::SAND, mat::STONE, mat::WEED, mat::CLAM] {
            assert!(a.buf.mat.contains(&m), "material {m}");
        }
        // with its own water behind the characters
        assert_ne!(a.water(), ReefScene::new(190, 62, 2.0, 7).water());
    }

    #[test]
    fn the_kelp_forest_is_a_scene_of_its_own() {
        let mut a = ReefScene::of_kind(SceneKind::Forest, 190, 62, 2.0, 7);
        let mut b = ReefScene::of_kind(SceneKind::Forest, 190, 62, 2.0, 7);
        assert_eq!(a.kind, SceneKind::Forest);
        assert!(!a.walkable());
        assert!(matches!(a.place, Place::Forest(_)));
        a.show_fish = false;
        a.set_show_jelly(true);
        a.set_jelly_count(3);
        b.show_fish = false;
        b.set_show_jelly(true);
        b.set_jelly_count(3);
        for _ in 0..90 {
            a.advance(1.0 / 30.0);
            b.advance(1.0 / 30.0);
        }
        a.render();
        b.render();
        assert_eq!(a.cells, b.cells);
        assert!(a.buf.mat.contains(&mat::KELP), "kelp should draw in the forest");
        assert!(a.buf.mat.contains(&mat::BELL), "jellyfish bell should draw");
        assert!(!a.buf.mat.contains(&mat::SHELL), "no crabs in the kelp forest");
        assert_ne!(a.water(), ReefScene::new(190, 62, 2.0, 7).water());
    }

    #[test]
    fn moon_jellyfish_and_multiple_crabs_stay_finite() {
        let mut s = ReefScene::new(160, 50, 2.0, 11);
        s.set_fish_count(3);
        s.set_crab_count(3);
        s.set_crab_spread(0.25);
        s.set_show_jelly(true);
        s.set_jelly_count(3);
        s.set_jelly_spread(0.25);
        for _ in 0..180 {
            s.advance(1.0 / 30.0);
        }
        s.render();
        for j in &s.bloom[..3] {
            assert!(j.pos.x.is_finite() && j.pos.y.is_finite() && j.pos.z.is_finite());
        }
        for c in &s.crabs[..3] {
            assert!(c.pos.x.is_finite() && c.pos.y.is_finite() && c.pos.z.is_finite());
        }
        assert!(s.char_count > 500);
    }

    #[test]
    fn scenery_can_be_left_out() {
        let mut hidden = ScenerySet::EMPTY;
        hidden.insert(Scenery::Kelp);
        let mut forest = ReefScene::of_kind_with_hidden(SceneKind::Forest, 120, 40, 2.0, 7, hidden);
        forest.show_fish = false;
        forest.render();
        assert!(!forest.buf.mat.contains(&mat::KELP));

        let mut hidden_tank = ScenerySet::EMPTY;
        hidden_tank.insert(Scenery::Clam);
        hidden_tank.insert(Scenery::Stones);
        let mut tank = ReefScene::of_kind_with_hidden(SceneKind::Aquarium, 160, 50, 2.0, 7, hidden_tank);
        tank.render();
        assert!(!tank.buf.mat.contains(&mat::CLAM));
        assert!(!tank.buf.mat.contains(&mat::STONE));
    }

    #[test]
    fn the_aquarium_fits_any_grid_and_stays_finite() {
        for (c, r) in [(1, 1), (8, 4), (38, 14), (60, 190), (400, 120)] {
            let mut s = ReefScene::of_kind(SceneKind::Aquarium, c, r, 2.0, 3);
            s.advance(0.5);
            s.render();
            assert_eq!(s.cells.len(), s.cols * s.rows * 4);
        }
        let mut s = ReefScene::of_kind(SceneKind::Aquarium, 160, 50, 2.0, 11);
        s.set_fish_count(3);
        for _ in 0..(30 * 240) {
            s.advance(1.0 / 30.0);
        }
        s.render();
        let f = s.fish();
        assert!(f.pos.x.is_finite() && f.pos.y.is_finite() && f.pos.z.is_finite());
        assert!(s.char_count > 500);
    }

    #[test]
    fn long_runs_stay_finite() {
        let mut s = ReefScene::new(160, 50, 2.0, 11);
        for _ in 0..(30 * 240) {
            s.advance(1.0 / 30.0);
        }
        s.render();
        let f = s.fish();
        assert!(f.pos.x.is_finite() && f.pos.y.is_finite() && f.pos.z.is_finite());
        assert!(s.char_count > 500);
    }

    #[test]
    fn a_scattered_fish_starts_somewhere_new_for_each_seed() {
        // seeds like the saver's (random, 1 to 2^63 - 1); `Rng::new` folds
        // some pairs of small neighbors together (its `| 1`), as Swift's does
        let seeds =
            [6_168_680_868_707_000_123, 507_432_205_954_554_353, 3_141_592_653_589_793, 2_718_281_828_459, 77_777, 42];
        let starts: Vec<V3> = seeds
            .iter()
            .map(|&seed| ReefScene::scattered(SceneKind::Reef, 190, 62, 2.0, seed, |_| ()).fish().pos)
            .collect();
        for (i, a) in starts.iter().enumerate() {
            for b in &starts[i + 1..] {
                assert!(length(*a - *b) > 0.05, "{a:?} and {b:?}");
            }
        }
        // the same seed puts it in the same place
        assert_eq!(ReefScene::scattered(SceneKind::Reef, 190, 62, 2.0, seeds[3], |_| ()).fish().pos, starts[3]);
        // and `new` keeps the one start the parity test checks
        assert_eq!(
            ReefScene::new(190, 62, 2.0, seeds[0]).fish().pos,
            ReefScene::new(190, 62, 2.0, seeds[1]).fish().pos
        );
        assert!(length(ReefScene::new(190, 62, 2.0, seeds[0]).fish().pos - starts[0]) > 0.05);
    }

    #[test]
    fn a_scattered_scene_is_the_same_reef_and_the_fish_stays_in_view() {
        for seed in [6_168_680_868_707_000_123, 3_141_592_653_589_793, 77_777] {
            for (c, r) in [(190, 62), (60, 190), (120, 40)] {
                for lowest in [0.0, 1.0] {
                    let a = ReefScene::new(c, r, 2.0, seed);
                    let mut b = ReefScene::scattered(SceneKind::Reef, c, r, 2.0, seed, |s| s.set_lowest(lowest));
                    let what = format!("seed {seed} {c}x{r} lowest {lowest}");
                    let (ra, rb) = (reef(&a), reef(&b));
                    assert!(ra.snow.iter().zip(&rb.snow).all(|(x, y)| x.p == y.p), "{what}");
                    assert_eq!(ra.corals.len(), rb.corals.len(), "{what}");
                    assert_eq!(ra.anemone.arms.len(), rb.anemone.arms.len(), "{what}");
                    assert!(ra
                        .anemone
                        .arms
                        .iter()
                        .zip(&rb.anemone.arms)
                        .all(|(x, y)| x.root == y.root && x.rest == y.rest));
                    // the start the scene's own dice give (the crab's first,
                    // on the sand as it was): in view, as high as `lowest`
                    // allows and no higher than the ceiling
                    let sea = Seabed::new(rb.seabed.rx, rb.seabed.rz, seed, false);
                    let mut dice = Rng::new(seed ^ SCATTER_DICE);
                    let mut crab = Crab::new(v3(-0.8 * rb.ground.reach(-1.1), 0.0, -1.1), &sea);
                    crab.scatter(&mut dice, &rb.ground, &sea);
                    let mut bounds = rb.bounds.clone();
                    bounds.crab = Some(crab.pos);
                    bounds.crab_claws_up = false;
                    let mut f = Fish::new();
                    f.scatter(&mut dice, &bounds, &sea);
                    let at = f.pos;
                    assert_eq!(bounds.fit(&sea, at, 0.9).x, at.x, "{what}: {at:?}");
                    assert!(at.z >= bounds.z_lo && at.z <= bounds.z_hi, "{what}: {at:?}");
                    let (bed, top) = (bounds.bed(&sea, at.x, at.z), bounds.ceiling(at.z));
                    assert!(at.y >= lerp(bed, top, lowest) - 1e-4 && at.y <= top + 1e-4, "{what}: {at:?}");
                    // and it stays over the sand and in view for a minute
                    for k in 0..(30 * 60) {
                        b.advance(1.0 / 30.0);
                        let q = b.fish().pos;
                        assert!(q.y > 0.0 && q.y < bounds.top + 0.3, "{what}, frame {k}: {q:?}");
                        assert!(q.x.abs() < bounds.half_w + 0.5, "{what}, frame {k}: {q:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_hidden_crab_stirs_nothing_while_the_scene_settles() {
        let seeds = [7, 77_777, 3_141_592_653_589_793, 2_718_281_828_459];
        // a crab that's shown digs and stirs up silt within the settling second or so
        let stirred = seeds
            .iter()
            .filter(|&&seed| !ReefScene::scattered(SceneKind::Reef, 190, 62, 2.0, seed, |_| ()).silt.is_empty());
        assert!(stirred.count() > 0);
        for seed in seeds {
            let s = ReefScene::scattered(SceneKind::Reef, 190, 62, 2.0, seed, |s| s.show_crab = false);
            assert!(s.silt.is_empty(), "seed {seed}: {} bits of silt", s.silt.len());
            assert_eq!(reef(&s).bounds.crab, None, "seed {seed}");
        }
    }

    #[test]
    fn scattered_starts_spread_out_instead_of_piling_on_the_edges() {
        let s = ReefScene::new(190, 62, 2.0, 7);
        let (b, sea) = (&reef(&s).bounds, &reef(&s).seabed);
        let (mut on_side, mut on_top) = (0, 0);
        let n = 400;
        for k in 0..n {
            let mut f = Fish::new();
            f.scatter(&mut Rng::new(k * 1_000_003 + 12_345), b, sea);
            let p = f.pos;
            let edge = b.fit(sea, v3(b.half_w, 0.0, p.z), 0.9).x;
            if (p.x.abs() - edge).abs() < 1e-4 {
                on_side += 1;
            }
            if (p.y - b.ceiling(p.z)).abs() < 1e-4 {
                on_top += 1;
            }
        }
        // a pick on a clamp's edge would be one in several; a spread one hardly ever
        assert!(on_side * 20 < n, "{on_side} of {n} starts on the side of the view");
        assert!(on_top * 20 < n, "{on_top} of {n} starts at the ceiling");
    }

    #[test]
    fn the_fish_swims_down_as_far_as_lowest_lets_it() {
        // upstream 1.0.4: at 0 it goes down to the sand (the bed is 0.30 off
        // the anemone); at 1 every place it picks stays at the top of its
        // range, 1.05 and up on a wide screen
        let lowest_y = |lowest: f32| {
            let mut s = ReefScene::new(190, 62, 2.0, 3_141_592_653_589_793);
            s.set_lowest(lowest);
            let mut lo = f32::MAX;
            for _ in 0..(30 * 300) {
                s.advance(1.0 / 30.0);
                lo = lo.min(s.fish().pos.y);
            }
            lo
        };
        let (down, up) = (lowest_y(0.0), lowest_y(1.0));
        assert!(down < 0.6, "at 0 the fish never got lower than {down}");
        // at 1 the lowest it means to go is where it looks through the
        // glass, a third of the way up from eye level at its nearest
        let s = ReefScene::new(190, 62, 2.0, 7);
        let (b, sea) = (reef(&s).bounds.clone(), &reef(&s).seabed);
        let near = mn(2.35, b.eye.z * (1.0 - 0.86 / b.half_w));
        let glass = b.eye.y + (b.top - b.eye.y) * ((b.eye.z - near) / b.eye.z) * 0.3;
        assert!(up > mn(glass, 1.05) - 0.1, "at 1 the fish still went down to {up} (the glass {glass})");
        // every place it picks: from the bed up at 0, the top of the range at 1
        let mut b = b;
        let p = v3(2.0, 1.4, 0.5);
        let close = |a: V3, b: V3| length(a - b) < 1e-5;
        b.lowest = 1.0;
        for u in [0.0, 0.3, 0.999] {
            assert!(close(b.level(sea, p, u), p), "{u}: {:?}", b.level(sea, p, u));
        }
        b.lowest = 0.0;
        assert_eq!(b.level(sea, p, 0.0).y, b.bed(sea, p.x, p.z));
        assert!(close(b.level(sea, p, 1.0), p));
        b.lowest = 0.5;
        assert_eq!(b.level(sea, p, 0.0).y, lerp(b.bed(sea, p.x, p.z), p.y, 0.5));
        let mut s = ReefScene::new(190, 62, 2.0, 7);
        s.set_lowest(7.0);
        assert_eq!(s.lowest(), 1.0);
        s.set_lowest(-1.0);
        assert_eq!(s.lowest(), 0.0);
        s.set_lowest(0.4);
        s.set_lowest(f32::NAN);
        assert_eq!(s.lowest(), 0.4, "NaN leaves it as it was");
    }

    #[test]
    fn the_status_line_shows_the_frame_rate_once_known() {
        let mut s = ReefScene::new(190, 62, 2.0, 7);
        assert!(!s.hud_text().contains("fps"));
        s.fps = 29.6;
        let text = s.hud_text();
        assert!(text.starts_with("tail ") && text.ends_with(&format!("chars {}   30 fps", s.char_count)), "{text}");
    }

    #[test]
    fn the_surface_and_manta_rays_stay_finite() {
        let mut s = ReefScene::of_kind(SceneKind::Surface, 120, 40, 2.0, 7);
        assert_eq!(s.kind, SceneKind::Surface);
        assert!(!s.walkable());
        s.show_fish = false;
        s.show_crab = false;
        s.set_show_jelly(false);
        s.set_show_manta(true);
        s.set_manta_count(3);
        s.set_manta_spread(0.25);
        s.set_oled_drift(2.5);
        for _ in 0..90 {
            s.advance(1.0 / 30.0);
        }
        s.render();
        assert!(s.char_count > 100, "surface rendered too few chars: {}", s.char_count);
        for m in &s.fever[..s.manta_count()] {
            assert!(m.pos.x.is_finite() && m.pos.y.is_finite() && m.pos.z.is_finite());
        }
    }
}
