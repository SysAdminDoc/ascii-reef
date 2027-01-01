//! Port of parity/swift/Surface.swift: open water seen from its floor,
//! looking up at the waves, the sun, its rays, and the animals passing overhead.

use std::rc::Rc;

use crate::cellbuffer::{mat, stroke_glyph, CellBuffer};
use crate::core::*;
use crate::creature::{Mover, Realm};
use crate::flight::Flight;
use crate::habitat::{Cast, Eye, Grid, Habitat, Place, PlaceKnob, PlaceKnobKind, Unit};
use crate::light::{Light, ShadowMap};
use crate::room::{Landmark, LandmarkKind, Plan, Room, Solids, LEEWAY};
use crate::seabed::Seabed;

/// How the surface waves are rendered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum SurfaceStyle {
    Outlines = 0,
    Crests = 1,
    #[default]
    Halftones = 2,
    Whitecaps = 3,
}

impl SurfaceStyle {
    pub fn from_u32(v: u32) -> SurfaceStyle {
        match v {
            0 => SurfaceStyle::Outlines,
            1 => SurfaceStyle::Crests,
            3 => SurfaceStyle::Whitecaps,
            _ => SurfaceStyle::Halftones,
        }
    }

    pub fn from_name(s: &str) -> Option<SurfaceStyle> {
        match s {
            "outlines" => Some(SurfaceStyle::Outlines),
            "crests" => Some(SurfaceStyle::Crests),
            "halftones" => Some(SurfaceStyle::Halftones),
            "whitecaps" => Some(SurfaceStyle::Whitecaps),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SurfaceStyle::Outlines => "outlines",
            SurfaceStyle::Crests => "crests",
            SurfaceStyle::Halftones => "halftones",
            SurfaceStyle::Whitecaps => "whitecaps",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SurfaceStyle::Outlines => "Outlines",
            SurfaceStyle::Crests => "Crests",
            SurfaceStyle::Halftones => "Half-tones",
            SurfaceStyle::Whitecaps => "White caps",
        }
    }
}

/// Configurable knobs for the Surface scene (matching upstream defaults).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceOptions {
    /// Camera tilt from straight up, in degrees (0..=55, default 25).
    pub tilt_deg: f32,
    /// Sun angle to the right of view, in degrees (-95..=95, default 44.4).
    pub sunside_deg: f32,
    /// Sun angle ahead of view, in degrees (-95..=95, default 15.7).
    pub sunahead_deg: f32,
    /// Wave roughness relative to usual, in percent (-100..=200, default -45).
    pub waves_pct: f32,
    /// Surface rendering style (default Halftones).
    pub style: SurfaceStyle,
    /// Water hue rotation in degrees (-70..=50, default -2).
    pub hue_deg: f32,
    /// Colour vividness relative to usual, in percent (-100..=50, default 40).
    pub vivid_pct: f32,
    /// Surface brightness relative to usual, in percent (-80..=30, default -15).
    pub bright_pct: f32,
}

const DEFAULTS: SurfaceOptions = SurfaceOptions {
    tilt_deg: 25.0,
    sunside_deg: 44.4,
    sunahead_deg: 15.7,
    waves_pct: -45.0,
    style: SurfaceStyle::Halftones,
    hue_deg: -2.0,
    vivid_pct: 40.0,
    bright_pct: -15.0,
};

impl Default for SurfaceOptions {
    fn default() -> Self {
        DEFAULTS
    }
}

impl SurfaceOptions {
    /// Windows stores percentages, while the scene takes a change from 1.
    pub(crate) fn apply(self, place: &mut dyn Habitat) {
        place.set("tilt", self.tilt_deg);
        place.set("sunside", self.sunside_deg);
        place.set("sunahead", self.sunahead_deg);
        place.set("waves", self.waves_pct / 100.0);
        place.choose("style", self.style.name());
        place.set("hue", self.hue_deg);
        place.set("vivid", self.vivid_pct / 100.0);
        place.set("bright", self.bright_pct / 100.0);
    }
}

pub static PLACE: Place = Place {
    title: "Surface",
    tab: "Surface",
    about: "Look up from the ocean floor and see sunlight streaming through the waves.",
    has_floor: false,
    knobs: &[
        PlaceKnob {
            key: "tilt",
            title: "Camera angle",
            about: "At 0° the camera looks straight up. Raise the angle to look farther ahead.",
            kind: PlaceKnobKind::Number { range: (0.0, 55.0), usual: DEFAULTS.tilt_deg, step: 1.0, unit: Unit::Degrees },
        },
        PlaceKnob {
            key: "sunside",
            title: "Sun side",
            about: "Move the sun to the right of overhead or below 0° to the left. Past 90° it sets.",
            kind: PlaceKnobKind::Number { range: (-95.0, 95.0), usual: DEFAULTS.sunside_deg, step: 0.1, unit: Unit::Degrees },
        },
        PlaceKnob {
            key: "sunahead",
            title: "Sun ahead",
            about: "Move the sun ahead of the camera or below 0° behind it. Past 90° it sets.",
            kind: PlaceKnobKind::Number { range: (-95.0, 95.0), usual: DEFAULTS.sunahead_deg, step: 0.1, unit: Unit::Degrees },
        },
        PlaceKnob {
            key: "waves",
            title: "Waves",
            about: "Adjust how rough the sea is. At the lowest setting it's almost flat.",
            kind: PlaceKnobKind::Number { range: (-1.0, 2.0), usual: DEFAULTS.waves_pct / 100.0, step: 0.05, unit: Unit::Percent },
        },
        PlaceKnob {
            key: "style",
            title: "Drawn as",
            about: "Show the waves in half-tones, outline them, draw just their sunlit crests or add white caps.",
            kind: PlaceKnobKind::Choice(&[
                ("halftones", "Half-tones"), ("outlines", "Outlines"), ("crests", "Crests"), ("whitecaps", "White caps"),
            ]),
        },
        PlaceKnob {
            key: "hue",
            title: "Water hue",
            about: "Below 0° the water turns toward turquoise and green. Above 0° it turns violet. The sun keeps its colour.",
            kind: PlaceKnobKind::Number { range: (-70.0, 50.0), usual: DEFAULTS.hue_deg, step: 1.0, unit: Unit::Degrees },
        },
        PlaceKnob {
            key: "vivid",
            title: "Colour",
            about: "Adjust the colours of the water and sun. At the lowest setting they're grey, like moonlight.",
            kind: PlaceKnobKind::Number { range: (-1.0, 0.5), usual: DEFAULTS.vivid_pct / 100.0, step: 0.05, unit: Unit::Percent },
        },
        PlaceKnob {
            key: "bright",
            title: "Brightness",
            about: "Adjust the brightness of the water and sun. The animals keep their own brightness.",
            kind: PlaceKnobKind::Number { range: (-0.8, 0.3), usual: DEFAULTS.bright_pct / 100.0, step: 0.05, unit: Unit::Percent },
        },
    ],
};

#[derive(Clone, Copy)]
struct Wave {
    kx: f32,
    kz: f32,
    speed: f32,
    sx: f32,
    sz: f32,
    hump: f32,
    phase: f32,
}

#[derive(Clone, Copy)]
struct Speck {
    p: V3,
    ph: f32,
    sp: f32,
}

const LOW_Y: f32 = 3.0;
const HIGH_Y: f32 = 5.2;
const TOP_Y: f32 = 7.6;
const MIDDLE_Y: f32 = LOW_Y + 0.25 * (HIGH_Y - LOW_Y);
const CENTRE: V3 = v3(0.0, MIDDLE_Y, 0.0);
const ETA: f32 = 1.333;
const LENS: f32 = 0.62;
const MURK: f32 = 0.16;
const SHADE_CELLS: usize = 192;

const BACKDROP_TOP: V3 = v3(0.006, 0.046, 0.104);
const BACKDROP_DEEP: V3 = v3(0.014, 0.018, 0.080);

const SHADES: [(f32, V3); 8] = [
    (0.035, v3(0.39, 0.35, 1.00)),
    (0.10, v3(0.28, 0.35, 1.00)),
    (0.18, v3(0.16, 0.41, 1.00)),
    (0.28, v3(0.12, 0.52, 0.98)),
    (0.42, v3(0.15, 0.64, 0.97)),
    (0.65, v3(0.28, 0.80, 0.96)),
    (1.10, v3(0.66, 0.88, 0.99)),
    (1.80, v3(0.90, 0.96, 1.00)),
];
const SUN_EDGE: V3 = v3(1.00, 0.93, 0.74);
const SUN_CORE: V3 = v3(1.00, 0.98, 0.90);
const SPECK_TINT: V3 = rgb(232.0, 224.0, 196.0);
const SCATTER_TINT: V3 = v3(0.58, 0.62, 1.00);
const RAY_NEAR: V3 = v3(0.96, 0.94, 0.84);
const RAY_MID: V3 = v3(0.36, 0.74, 0.96);
const RAY_FAR: V3 = v3(0.20, 0.44, 0.95);

pub struct Surface {
    grid: Grid,
    seabed: Rc<Seabed>,
    room: Rc<Room>,
    eye: Eye,
    water: (V3, V3),
    light: Light,

    wide: f32,
    deep: f32,
    waves: [Wave; 12],

    tilt: f32,
    tilted: bool,
    sun_side: f32,
    sun_ahead: f32,
    day: f32,
    low: f32,
    sun_tint: V3,
    sun_power: f32,
    glow_tint: V3,
    dusk_tint: V3,
    rough: f32,
    style: SurfaceStyle,
    gain: f32,
    turn: f32,
    vivid: f32,

    inks: [(f32, V3); 8],
    sun_ink: (V3, V3),
    scatter_ink: V3,
    ray_ink: (V3, V3, V3),
    speck_ink: V3,
    sun_air: V3,

    specks: Vec<Speck>,
    shine: Vec<f32>,
    bent: Vec<f32>,
    beam: Vec<f32>,
    warmth: Vec<f32>,
    reach: Vec<f32>,
    sun_screen: (f32, f32),
    shade: CellBuffer,
    sun_eye: Camera,
}

impl Surface {
    pub fn new(grid: Grid, seed: u64, rng: &mut Rng) -> Surface {
        let (cols, rows, cell_aspect) = (grid.cols, grid.rows, grid.cell_aspect);
        let aspect = grid.aspect();
        let mut across = if aspect >= 1.0 { 0.46 * aspect } else { 0.46 };
        across = mn(across, 1.05);
        let tan_h = across;
        let tan_v = across / aspect;

        let seabed = Rc::new(Seabed::shaped((-24.0, 24.0), (-24.0, 24.0), 1.0, |_, _| (-0.25, 0)));
        let cells = cols * rows;

        let opts = SurfaceOptions::default();
        let usual = opts.tilt_deg * PI / 180.0;
        let wide = 0.95 * tan_h * MIDDLE_Y / usual.cos();
        let deep = clampf(MIDDLE_Y * (usual.tan() - (usual - tan_v.atan()).tan()), 1.6, 4.0);

        let cam = Camera {
            focal: rows as f32 / (2.0 * tan_v),
            aspect: cell_aspect,
            cx: cols as f32 / 2.0,
            cy: rows as f32 / 2.0,
            haze_from: 4.8,
            ..Camera::default()
        };

        let wind = rng.range(0.0, TAU);
        let lengths: [f32; 12] = [7.3, 5.6, 4.37, 3.8, 3.07, 2.6, 2.13, 1.8, 1.43, 1.25, 0.9, 0.62];
        let steep: [f32; 12] = [0.045, 0.055, 0.06, 0.065, 0.065, 0.07, 0.065, 0.065, 0.06, 0.055, 0.05, 0.045];
        let humps: [f32; 12] = [0.4, 0.6, 0.8, 0.9, 1.0, 1.0, 0.9, 0.8, 0.6, 0.4, 0.12, 0.0];
        let mut sum = 0.0f32;
        for k in 0..12 {
            let term = steep[k] * TAU / lengths[k] * humps[k];
            sum += term.powf(2.0) / 2.0;
        }
        let norm_hump = sum.sqrt();
        let mut waves = [Wave { kx: 0.0, kz: 0.0, speed: 0.0, sx: 0.0, sz: 0.0, hump: 0.0, phase: 0.0 }; 12];
        for k in 0..12 {
            let a = if k < 3 { wind + rng.range(-1.1, 1.1) } else { rng.range(0.0, TAU) };
            let n = TAU / lengths[k];
            waves[k] = Wave {
                kx: n * a.cos(),
                kz: n * a.sin(),
                speed: (0.3 * n).sqrt(),
                sx: steep[k] * a.cos(),
                sz: steep[k] * a.sin(),
                hump: steep[k] * n * humps[k] / norm_hump,
                phase: rng.range(0.0, TAU),
            };
        }

        let speck_n = clampf(7.0 * (wide + 2.0) * 7.0, 60.0, 420.0) as usize;
        let mut specks = Vec::with_capacity(speck_n);
        for _ in 0..speck_n {
            specks.push(Speck {
                p: v3(rng.range(-wide - 2.0, wide + 2.0), rng.range(1.0, TOP_Y - 0.4), rng.range(-9.0, 5.0)),
                ph: rng.range(0.0, TAU),
                sp: rng.range(0.4, 1.6),
            });
        }

        let rest = Self::rest_eye(usual);
        let room = Room::new(Plan {
            has_floor: false,
            depth: (-deep, deep),
            floor_depth: (-deep, deep),
            eye: rest,
            seabed: seabed.clone(),
            top: HIGH_Y,
            half_width: wide,
            glass: None,
            deep: None,
            below: Some((LOW_Y, TOP_Y)),
            walk_half_width: wide,
            walk_eye: rest,
            landmarks: vec![Landmark::new(LandmarkKind::Start(Realm::Water), v3(0.3 * wide, MIDDLE_Y, 0.0))],
            solids: Solids::default(),
        });

        let mut s = Surface {
            grid,
            seabed,
            room: Rc::new(room),
            eye: Eye { cam, first: cam, flight: Flight::new(seed) },
            water: (BACKDROP_TOP, BACKDROP_DEEP),
            light: Light::sun(v3(0.0, 1.0, 0.0)),
            wide,
            deep,
            waves,
            tilt: usual,
            tilted: false,
            sun_side: opts.sunside_deg * PI / 180.0,
            sun_ahead: opts.sunahead_deg * PI / 180.0,
            day: 1.0,
            low: 0.0,
            sun_tint: v3(1.0, 1.0, 1.0),
            sun_power: 1.0,
            glow_tint: v3(1.0, 1.0, 1.0),
            dusk_tint: v3(1.0, 1.0, 1.0),
            rough: 1.0,
            style: opts.style,
            gain: 1.0,
            turn: 0.0,
            vivid: 1.0,
            inks: SHADES,
            sun_ink: (SUN_EDGE, SUN_CORE),
            scatter_ink: SCATTER_TINT,
            ray_ink: (RAY_NEAR, RAY_MID, RAY_FAR),
            speck_ink: SPECK_TINT,
            sun_air: v3(0.0, 1.0, 0.0),
            specks,
            shine: vec![0.0; cells],
            bent: vec![0.0; cells],
            beam: vec![0.0; cells],
            warmth: vec![0.0; cells],
            reach: vec![1.0; rows],
            sun_screen: (0.0, 0.0),
            shade: CellBuffer::depths(SHADE_CELLS, SHADE_CELLS, false),
            sun_eye: Camera::default(),
        };
        s.aim();
        s.apply_options(opts);
        s.look(0.0);
        s
    }

    #[inline(always)]
    fn rest_eye(tilt: f32) -> V3 {
        v3(0.0, 0.0, MIDDLE_Y * tilt.tan())
    }

    pub fn apply_options(&mut self, opts: SurfaceOptions) {
        opts.apply(self);
    }

    fn mix(&mut self) {
        let grey = v3(0.3, 0.59, 0.11);
        let inv_sqrt3 = 1.0 / 3.0f32.sqrt();
        let axis = v3(inv_sqrt3, inv_sqrt3, inv_sqrt3);
        let c = self.turn.cos();
        let s = self.turn.sin();
        let strong = self.vivid;

        let clamp_pos = |v: V3| v3(mx(v.x, 0.0), mx(v.y, 0.0), mx(v.z, 0.0));
        let strength = |v: V3| {
            let l = dot(v, grey);
            clamp_pos(lerp3(v3(l, l, l), v, strong))
        };
        let turned = |v: V3| {
            let r = clamp_pos(v * c + cross(axis, v) * s + axis * (dot(axis, v) * (1.0 - c)));
            let was = dot(v, grey);
            let now = dot(r, grey);
            strength(if now > 1e-4 { r * mn((was / now).sqrt(), 2.0) } else { r })
        };

        for (i, &(l, t)) in SHADES.iter().enumerate() {
            self.inks[i] = (l, turned(t));
        }
        self.scatter_ink = turned(SCATTER_TINT);
        self.ray_ink =
            (strength(RAY_NEAR * lerp3(v3(1.0, 1.0, 1.0), self.sun_tint, 0.8)), turned(RAY_MID), turned(RAY_FAR));
        self.sun_ink = (strength(SUN_EDGE * self.sun_tint * self.sun_tint), strength(SUN_CORE * self.sun_tint));
        self.speck_ink = strength(SPECK_TINT);
        self.water = (turned(BACKDROP_TOP), turned(BACKDROP_DEEP));
    }

    fn aim(&mut self) {
        let zenith = mn((self.sun_side * self.sun_side + self.sun_ahead * self.sun_ahead).sqrt(), 1.75);
        let ahead = norm(v3(self.sun_side, 0.0, -self.sun_ahead), v3(0.0, 0.0, -1.0));
        self.sun_air = ahead * zenith.sin() + v3(0.0, zenith.cos(), 0.0);
        let under = mn(zenith, PI * 0.5).sin() / ETA;
        self.day = smooth(1.68, 1.43, zenith);
        self.low = smooth(0.95, 1.6, zenith);

        // Kasten and Young (1989) air mass
        let high = mx(90.0 - zenith * 180.0 / PI, 0.0);
        let air = 1.0 / ((high * PI / 180.0).sin() + 0.50572 * (high + 6.07995).powf(-1.6364));
        let thick = v3(0.26, 0.30, 0.42);
        let left = v3((-thick.x * (air - 1.0)).exp(), (-thick.y * (air - 1.0)).exp(), (-thick.z * (air - 1.0)).exp());
        self.sun_tint = left / mx(left.x, 1e-6);
        self.sun_power = mx(dot(left, v3(0.3, 0.59, 0.11)), 1e-6).powf(0.22) * (0.25 + 0.75 * self.day);
        self.glow_tint = v3(1.0, self.sun_tint.y.powf(0.6), self.sun_tint.z.powf(0.6));
        self.dusk_tint = lerp3(v3(1.0, 1.0, 1.0), v3(0.62, 0.66, 1.0), 1.0 - self.day) * (0.45 + 0.55 * self.day);
        self.mix();

        self.light = Light::sun(ahead * under + v3(0.0, (1.0 - under * under).sqrt(), 0.0));
        let fwd = -self.light.toward;
        let right = norm(v3(1.0, 0.0, 0.0) - fwd * fwd.x, v3(0.0, 0.0, 1.0));
        let far: f32 = 60.0;
        let n = SHADE_CELLS as f32;
        let grain = (2.0 * mx(self.wide, self.deep) + 2.0 * LEEWAY + 3.0) / n;
        self.sun_eye = Camera {
            pos: CENTRE + self.light.toward * far,
            right,
            up: cross(right, fwd),
            fwd,
            focal: far / grain,
            aspect: 1.0,
            cx: n * 0.5,
            cy: n * 0.5,
            ..Camera::default()
        };
    }

    fn light_up(&mut self, t: f32) {
        let cols = self.grid.cols;
        let rows = self.grid.rows;
        let du = 1.0 / (self.eye.cam.focal * self.eye.cam.aspect);
        let dv = 1.0 / self.eye.cam.focal;
        let st = self.tilt.sin();
        let ct = self.tilt.cos();
        let high = TOP_Y - self.eye.cam.pos.y;
        let sunward = self.light.toward;
        let over_x = self.eye.cam.pos.x + sunward.x * high / sunward.y;
        let over_z = self.eye.cam.pos.z + sunward.z * high / sunward.y;

        let mut co0 = [0.0f32; 12];
        let mut si0 = [0.0f32; 12];
        for (k, w) in self.waves.iter().enumerate() {
            let a = w.kx * over_x + w.kz * over_z - w.speed * t + w.phase;
            co0[k] = a.cos();
            si0[k] = a.sin();
        }
        let mut co = [0.0f32; 12];
        let mut si = [0.0f32; 12];
        let mut step_cos = [0.0f32; 12];
        let mut step_sin = [0.0f32; 12];

        for r in 0..rows {
            let v = (self.eye.cam.cy - r as f32 - 0.5) * dv;
            let up = ct + v * st;
            let back = -st + v * ct;
            let row = r * cols;
            if up <= 0.06 {
                self.reach[r] = 0.0;
                for c in 0..cols {
                    self.shine[row + c] = 0.035;
                    self.warmth[row + c] = 0.0;
                    self.bent[row + c] = -100.0;
                    self.beam[row + c] = 0.0;
                }
                continue;
            }
            let far = high / up;
            self.reach[r] = far;
            let z = self.eye.cam.pos.z + back * far;
            let x0 = self.eye.cam.pos.x + far * (0.5 - self.eye.cam.cx) * du;
            for (k, w) in self.waves.iter().enumerate() {
                let a = w.kx * x0 + w.kz * z - w.speed * t + w.phase;
                co[k] = a.cos();
                si[k] = a.sin();
                let turn = w.kx * far * du;
                step_cos[k] = turn.cos();
                step_sin[k] = turn.sin();
            }
            let along_z = back - sunward.z * up / sunward.y;
            let along_x0 = -sunward.x * up / sunward.y;
            let bend = LENS * self.rough;
            for c in 0..cols {
                let u = (c as f32 + 0.5 - self.eye.cam.cx) * du;
                let long = (u * u + up * up + back * back).sqrt();
                let fade = MURK * long;
                let left = (-fade * far).exp();
                let along_x = u + along_x0;
                let mut hx = 0.0f32;
                let mut hz = 0.0f32;
                let mut hump = 0.0f32;
                let mut lit = 0.0f32;
                for k in 0..12 {
                    let w = self.waves[k];
                    hx += w.sx * co[k];
                    hz += w.sz * co[k];
                    hump += w.hump * si[k];
                    let b = w.kx * along_x + w.kz * along_z;
                    lit += w.hump * (left * (-fade * si[k] - b * co[k]) + fade * si0[k] + b * co0[k])
                        / (fade * fade + b * b);
                    let turned = si[k] * step_cos[k] + co[k] * step_sin[k];
                    co[k] = co[k] * step_cos[k] - si[k] * step_sin[k];
                    si[k] = turned;
                }
                let (sh, wm) = self.through(v3(u, up, back) / long, hx * bend, hz * bend, far * long / high);
                self.shine[row + c] = sh;
                self.warmth[row + c] = wm;
                self.bent[row + c] = hump;
                self.beam[row + c] = lit * fade * self.rough * self.day;
            }
        }
    }

    #[inline(always)]
    fn through(&self, ray: V3, hx: f32, hz: f32, far: f32) -> (f32, f32) {
        let face = v3(-hx, 1.0, -hz) / (1.0 + hx * hx + hz * hz).sqrt();
        let ci = dot(ray, face);
        let k = 1.0 - ETA * ETA * (1.0 - ci * ci);
        if k <= 0.0 {
            return (0.035, 0.0);
        }
        let out = ray * ETA + face * (k.sqrt() - ETA * ci);
        let near = dot(out, self.sun_air) - 1.0;
        let sky = (0.15 + 0.2 * mx(out.y, 0.0)) * (0.35 + 0.65 * self.day);
        let glare = 0.95 * (1.0 + 0.9 * self.low) * (near / (0.16 + 0.2 * self.low)).exp() * (0.7 + 0.3 * self.day)
            + 3.4 * (near / 0.0048).exp() * self.sun_power;
        let through = mn(1.0, 2.6 * k.sqrt()) * (-0.55 * (far - 1.0)).exp();
        ((sky + glare) * through, glare / (sky + glare))
    }

    #[inline(always)]
    fn shade_water(&self, l: f32) -> V3 {
        let mut a = self.inks[0];
        for &b in &self.inks[1..] {
            if l < b.0 {
                return lerp3(a.1, b.1, clamp01((l - a.0) / (b.0 - a.0)));
            }
            a = b;
        }
        a.1
    }

    fn sky(&self, c: usize, r: usize, i: usize) -> (u8, V3) {
        let cols = self.grid.cols;
        let rows = self.grid.rows;
        if self.reach[r] <= 0.0 {
            return (0, V3::ZERO);
        }
        let level = 0.5 * (1.0 / self.rough - 1.0);
        let l = self.shine[i];
        let h = self.bent[i] - level;
        let right = if c + 1 < cols { i + 1 } else { i };
        let under = if r + 1 < rows { i + cols } else { i };
        let left = if c > 0 { i - 1 } else { i };
        let above = if r > 0 { i - cols } else { i };
        let ci = c as i64;
        let ri = r as i64;

        if l > 1.25 {
            let much = l * (0.85 + 0.3 * smooth(-0.5, 1.0, h));
            if hash01(ci, ri) < 0.12 + 0.76 * smooth(1.25, 3.0, much) {
                let g = if much > 3.1 {
                    b'@'
                } else if much > 2.5 {
                    b'#'
                } else if much > 1.9 {
                    b'*'
                } else {
                    b'+'
                };
                return (
                    g,
                    lerp3(self.sun_ink.0, self.sun_ink.1, smooth(1.25, 3.0, much)) * mn(0.72 + 0.1 * much, 1.0),
                );
            }
        }

        let mut edge = (h > 0.0) != (self.bent[right] > level) || (h > 0.0) != (self.bent[under] > level);
        if self.style == SurfaceStyle::Halftones || self.style == SurfaceStyle::Whitecaps {
            edge = false;
        }
        if !(edge || h > 0.0 || self.style == SurfaceStyle::Halftones) {
            return self.ray(c, r, i);
        }

        let lit = smooth(0.12, 0.95, l);
        let x = c as f32 / cols as f32;
        let y = r as f32 / rows as f32;
        let water = l * (1.0 + 0.45 * (7.0 * x + 2.2 * (4.0 * y + 1.3).sin()).sin());

        if self.style == SurfaceStyle::Halftones {
            let much = lit * (0.55 + 0.45 * smooth(-0.8, 1.4, h)) + 0.22 * smooth(0.2, 1.6, h);
            let grain = hash01(ci * 5 + 2, ri * 3 + 7);
            if !(grain < 0.25 + 0.75 * much && much > 0.1) {
                return if h > 0.0 { (0, V3::ZERO) } else { self.ray(c, r, i) };
            }
            const TONES: &[u8] = b".:-=+*";
            let idx = ((much * 1.15 * TONES.len() as f32) as usize).min(TONES.len() - 1);
            return (TONES[idx], self.shade_water(water * (0.75 + 0.5 * smooth(-0.5, 1.5, h))) * (0.62 + 0.38 * lit));
        }

        if self.style == SurfaceStyle::Whitecaps {
            let top = h - 0.6;
            if top > 0.0 && self.bent[i] >= self.bent[above] && self.bent[i] > self.bent[under] {
                let g = if top > 0.7 {
                    b'^'
                } else if hash01(ci, ri * 3 + 1) < 0.5 {
                    b'~'
                } else {
                    b'-'
                };
                return (g, lerp3(self.shade_water(water + 0.4), self.sun_ink.1, 0.5) * (0.55 + 0.45 * lit));
            }
        }

        if edge {
            let mut g = stroke_glyph(self.bent[above] - self.bent[under], self.bent[right] - self.bent[left]);
            if g == b'-' && (h > 0.0) != (self.bent[under] > level) && h / (self.bent[i] - self.bent[under]) > 0.3 {
                g = b'_';
            }
            let gx = self.bent[right] - self.bent[left];
            let gy = (self.bent[above] - self.bent[under]) / self.eye.cam.aspect;
            let sx = self.sun_screen.0 - c as f32 - 0.5;
            let sy = (r as f32 + 0.5 - self.sun_screen.1) * self.eye.cam.aspect;
            let facing = -(gx * sx + gy * sy) / ((gx * gx + gy * gy) * (sx * sx + sy * sy) + 1e-9).sqrt();
            if self.style == SurfaceStyle::Crests && facing < 0.15 {
                return if h > 0.0 { (0, V3::ZERO) } else { self.ray(c, r, i) };
            }
            return (g, self.shade_water(water * (1.0 + 0.45 * facing) + 0.07 * facing) * (0.7 + 0.3 * lit));
        }

        let grain = hash01(ci * 5 + 2, ri * 3 + 7);
        let dense = (0.14 + 0.62 * lit) * smooth(0.0, 1.1, h);
        if grain >= dense {
            return (0, V3::ZERO);
        }
        let pick = hash01(ci * 3 + 11, ri * 7 + 5);
        let own = self.shade_water(mn(water * (0.6 + pick), 1.1));
        (
            if grain < 0.3 * dense { b':' } else { b'.' },
            (if pick < 0.22 { lerp3(own, self.scatter_ink, 0.5) } else { own }) * (0.6 + 0.4 * lit),
        )
    }

    fn ray(&self, c: usize, r: usize, i: usize) -> (u8, V3) {
        let gathered = self.beam[i] - 0.18;
        if gathered <= 0.0 {
            return (0, V3::ZERO);
        }
        let dx = c as f32 + 0.5 - self.sun_screen.0;
        let dy = r as f32 + 0.5 - self.sun_screen.1;
        let ay = dy * self.eye.cam.aspect;
        let off = (dx * dx + ay * ay).sqrt();
        if off <= 4.0 * self.grid.density {
            return (0, V3::ZERO);
        }
        let lanes: f32 = 132.0;
        let turn = ay.atan2(dx) / TAU * lanes;
        if (turn - turn.round()).abs() * TAU / lanes * off
            >= 0.5 * (ay.abs() + 2.0 * dx.abs()) / off * self.grid.density
        {
            return (0, V3::ZERO);
        }
        let steepness = smooth(0.2, 0.45, ay.abs() / off);
        let inten = gathered * steepness * self.unshaded(c, r);
        if inten <= 0.03 {
            return (0, V3::ZERO);
        }
        let far = smooth(0.0, 0.55 * self.grid.cols as f32, off);
        let tint = if far < 0.3 {
            lerp3(self.ray_ink.0, self.ray_ink.1, far / 0.3)
        } else {
            lerp3(self.ray_ink.1, self.ray_ink.2, (far - 0.3) / 0.7)
        };
        (stroke_glyph(dx, dy), tint * mn(0.38 + 1.1 * inten, 1.15))
    }

    fn unshaded(&self, c: usize, r: usize) -> f32 {
        let st = self.tilt.sin();
        let ct = self.tilt.cos();
        let u = (c as f32 + 0.5 - self.eye.cam.cx) / (self.eye.cam.focal * self.eye.cam.aspect);
        let v = (self.eye.cam.cy - r as f32 - 0.5) / self.eye.cam.focal;
        let way = v3(u, ct + v * st, -st + v * ct);
        let n = SHADE_CELLS;
        const PLACES: usize = 6;
        let mut reached = 0u32;
        for k in 0..PLACES {
            let p = self.sun_eye.project(self.eye.cam.pos + way * (self.reach[r] * (k as f32 + 0.5) / PLACES as f32));
            let col = p.x as usize;
            let row = p.y as usize;
            if p.x < 0.0 || p.y < 0.0 || col >= n || row >= n || self.shade.depth[row * n + col] > p.z - 0.05 {
                reached += 1;
            }
        }
        reached as f32 / PLACES as f32
    }
}

impl Habitat for Surface {
    fn seabed(&self) -> &Seabed {
        &self.seabed
    }

    fn room(&self) -> &Rc<Room> {
        &self.room
    }

    fn eye(&self) -> &Eye {
        &self.eye
    }

    fn eye_mut(&mut self) -> &mut Eye {
        &mut self.eye
    }

    fn walkable(&self) -> bool {
        false
    }

    fn current(&self, t: f32) -> V3 {
        v3(0.01 + 0.006 * (t * 0.17).sin(), 0.0, 0.004 * (t * 0.11).sin())
    }

    fn water(&self) -> (V3, V3) {
        self.water
    }

    fn light(&self) -> Light {
        self.light
    }

    fn set(&mut self, knob: &str, value: f32) {
        if !value.is_finite() {
            return;
        }
        match knob {
            "tilt" => {
                let a = clampf(value, 0.0, 55.0) * PI / 180.0;
                if a != self.tilt {
                    self.tilt = a;
                    self.tilted = true;
                }
            }
            "sunside" | "sunahead" => {
                let a = clampf(value, -95.0, 95.0) * PI / 180.0;
                let angle = if knob == "sunside" { &mut self.sun_side } else { &mut self.sun_ahead };
                if a != *angle {
                    *angle = a;
                    self.aim();
                }
            }
            "waves" => self.rough = mx(1.0 + value, 0.04),
            "hue" => {
                let a = clampf(value, -70.0, 50.0) * PI / 180.0;
                if a != self.turn {
                    self.turn = a;
                    self.mix();
                }
            }
            "bright" => self.gain = clampf(1.0 + value, 0.2, 1.3),
            "vivid" => {
                let v = clampf(1.0 + value, 0.0, 1.5);
                if v != self.vivid {
                    self.vivid = v;
                    self.mix();
                }
            }
            _ => {}
        }
    }

    fn choose(&mut self, knob: &str, word: &str) {
        if knob == "style" {
            self.style = SurfaceStyle::from_name(word).unwrap_or_default();
        }
    }

    fn step(&mut self, dt: f32, t: f32, _rng: &mut Rng, _movers: &[Mover]) {
        let side = self.wide + 2.0;
        let drift = self.current(t);
        for s in &mut self.specks {
            s.p.x += (drift.x + 0.008 * (t * 0.2 + s.ph).sin()) * dt;
            s.p.z += drift.z * dt;
            s.p.y -= (0.012 + 0.006 * (t * 0.31 + s.ph * 2.0).sin()) * dt;
            if s.p.x > side {
                s.p.x -= 2.0 * side;
            }
            if s.p.y < 1.0 {
                s.p.y = TOP_Y - 0.4;
            }
            if s.p.z > 5.0 {
                s.p.z -= 14.0;
            } else if s.p.z < -9.0 {
                s.p.z += 14.0;
            }
        }
    }

    fn look(&mut self, t: f32) {
        let Eye { cam, flight, first } = &mut self.eye;
        cam.right = v3(1.0, 0.0, 0.0);
        cam.up = v3(0.0, self.tilt.sin(), self.tilt.cos());
        cam.fwd = v3(0.0, self.tilt.cos(), -self.tilt.sin());
        let away = MIDDLE_Y / self.tilt.cos();
        let by = flight.offset(t, cam.focal * cam.aspect / away, f32::INFINITY, f32::INFINITY, f32::INFINITY);
        cam.pos = Self::rest_eye(self.tilt)
            + cam.right * (0.22 * (t * 0.045).sin() + by.x)
            + cam.up * (0.16 * (t * 0.037).sin() + by.y);
        if self.tilted {
            *first = *cam;
            self.tilted = false;
        }
    }

    fn draw(&mut self, buf: &mut CellBuffer, t: f32, cast: Cast, _silt: Cast) {
        let cam = self.eye.cam;
        let ahead = mx(dot(self.light.toward, cam.fwd), 0.05);
        self.sun_screen = (
            cam.cx + dot(self.light.toward, cam.right) / ahead * cam.focal * cam.aspect,
            cam.cy - dot(self.light.toward, cam.up) / ahead * cam.focal,
        );
        self.light_up(t);
        self.shade.depth.fill(f32::MAX);
        cast(&mut self.shade, &self.sun_eye);
        cast(buf, &cam);
        let pale = self.speck_ink;
        for s in &self.specks {
            let p = cam.project(s.p);
            if p.z < 0.9 {
                continue;
            }
            let w = 0.5 + 0.5 * (t * s.sp + s.ph).sin();
            let b = (0.25 + 0.75 * w * w) * (0.35 + 0.65 * cam.fog(p.z));
            let g = if b < 0.6 {
                b'.'
            } else if b < 0.86 {
                b':'
            } else {
                b'+'
            };
            buf.plot(p, g, pale * (0.6 * b));
        }
    }

    fn resolve(&self, buf: &mut CellBuffer, c: usize, r: usize, _t: f32, _lit: &ShadowMap) -> bool {
        let i = r * self.grid.cols + c;
        if buf.mat[i] != mat::EMPTY {
            buf.glyph[i] = 0;
            buf.color[i] = V3::ZERO;
            return false;
        }
        let (g, mut tint) = self.sky(c, r, i);
        if g != 0 {
            let most = mx(mx(tint.x, tint.y), tint.z);
            tint = lerp3(
                tint * self.dusk_tint,
                self.glow_tint * mx(most * 1.15, 0.5 * self.warmth[i] * self.low),
                mn(self.warmth[i] * (0.25 + 0.75 * self.low), 1.0) * mn(self.vivid, 1.0),
            );
        }
        buf.glyph[i] = g;
        buf.color[i] = tint * self.gain;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_options_change_the_view_but_keep_the_room() {
        let grid = Grid { cols: 80, rows: 24, cell_aspect: 2.0, density: 1.0 };
        let mut sea = Surface::new(grid, 4, &mut Rng::new(4));
        let rest = sea.room().eye();
        sea.apply_options(SurfaceOptions {
            tilt_deg: 0.0,
            sunside_deg: -45.0,
            waves_pct: -100.0,
            style: SurfaceStyle::Whitecaps,
            vivid_pct: -100.0,
            bright_pct: 25.0,
            ..SurfaceOptions::default()
        });
        sea.look(1.0);
        assert_eq!(sea.room().eye(), rest);
        assert_eq!(sea.eye.cam.fwd, v3(0.0, 1.0, 0.0));
        assert_eq!(sea.eye.first.pos, sea.eye.cam.pos);
        assert!(sea.light().toward.x < 0.0);
        assert_eq!(sea.style, SurfaceStyle::Whitecaps);
        assert_eq!((sea.rough, sea.vivid, sea.gain), (0.04, 0.0, 1.25));
        sea.set("tilt", f32::NAN);
        sea.look(2.0);
        assert_eq!(sea.tilt, 0.0);
        assert_ne!(sea.eye.first.pos, sea.eye.cam.pos);
    }
}
