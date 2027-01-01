//! Port of parity/swift/Scene.swift: whoever is in the water, the place
//! they are in, and the pass that turns it all into characters.

mod options;

use std::rc::Rc;

use crate::aquarium::Aquarium;
use crate::cellbuffer::{mat, CellBuffer};
use crate::core::*;
use crate::creature::{closest, measure, placed, unit, Body, Creature, Day, Mover, Realm, Stirred, World};
use crate::forest::Forest;
pub use crate::habitat::SceneKind;
use crate::habitat::{Grid, Habitat, ScenerySet};
use crate::light::ShadowMap;
use crate::pen::{Ids, Patch, Pen};
use crate::reef::Reef;
use crate::room::{Leash, Room};
use crate::surface::Surface;
use crate::troupe::{Making, Troupe, TroupeMut, CREATURES, FIRST_ID, FIRST_OID};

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

/// how far towards the dust one thin speck takes the body cell it is in front
/// of, while it is still dense
const HAZE_OF_SPECK: f32 = 1.0;
/// and all of them together: a body never goes to dust, its characters stay readable
const HAZE_MOST: f32 = 0.8;
/// how much brighter than the body behind it the veil is at least
const HAZE_LIFT: f32 = 1.4;
/// how far two may be in one another and stay as they are
const SKIN: f32 = 0.002;
/// where the status line begins, in cells of the default size
pub const HUD_AT: (usize, usize) = (4, 2);

/// How far the status line and the clock move in from the picture's top
/// corners, in cells: all 0 but where a wallpaper's taskbar sits at the top,
/// left or right of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HudInset {
    /// the status line's, (columns from the left, rows from the top)
    pub status: (usize, usize),
    /// the clock's, (columns from the right, rows from the top)
    pub clock: (usize, usize),
}
const HUD_TINT: V3 = v3(0.50, 0.55, 0.63);

/// What a scene is made from.
#[derive(Clone, Copy, Debug)]
pub struct Start {
    pub kind: SceneKind,
    pub cols: usize,
    pub rows: usize,
    pub cell_aspect: f32,
    pub seed: u64,
    /// cells along a line for each one at the default character size: see `Grid`
    pub density: f32,
    /// whether the animals begin anywhere they might be, not at the one place
    /// the scene gives each. It changes nothing about the place itself.
    pub scattered: bool,
    /// what of the place is left out
    pub hidden: ScenerySet,
}

impl Start {
    pub fn new(kind: SceneKind, cols: usize, rows: usize, cell_aspect: f32, seed: u64) -> Start {
        Start { kind, cols, rows, cell_aspect, seed, density: 1.0, scattered: false, hidden: ScenerySet::EMPTY }
    }
}

/// One of those in the water now, and what is not its own to say about itself.
#[derive(Clone, Copy)]
struct Guest {
    /// where in the scene's list it is
    k: usize,
    key: &'static str,
    id: usize,
    heft: f32,
    on_floor: bool,
}

/// A sound's time and place in the picture, for a recording.
#[derive(Debug)]
pub struct Cue {
    pub time: f32,
    pub kind: String,
    pub force: f32,
    pub pan: f32,
}

pub struct ReefScene {
    pub cols: usize,
    pub rows: usize,
    pub kind: SceneKind,
    pub seed: u64,
    pub hidden: ScenerySet,
    pub buf: CellBuffer,
    place: Box<dyn Habitat>,
    pub time: f32,
    pub show_hud: bool,
    /// frames a second as whoever shows the scene counts them, for the status
    /// line; 0 leaves it out
    pub fps: f32,
    /// the time to show top right, or None
    pub clock: Option<String>,
    /// room kept clear for a taskbar by the status line and the clock
    pub hud_inset: HudInset,
    /// The status line when it is not in the cells: on a grid that is not of
    /// the default size it is for whoever shows the scene to draw over the
    /// picture, in characters of the default size.
    pub hud_line: Option<String>,
    pub hud_override: Option<String>,
    pub char_count: usize,
    /// rgb + glyph index (0 = nothing, otherwise ASCII code - 32), one per cell
    pub cells: Vec<u8>,
    /// soft light around the characters, rgba per cell
    pub glow: Vec<u8>,
    /// light on what is behind the characters, rgba per cell
    pub backdrop: Vec<u8>,
    /// the day outside, as whoever shows the scene says
    pub day: Day,
    pub keeps_cues: bool,
    pub cues: Vec<Cue>,
    pub hazes: bool,

    silt: Vec<Silt>,
    silt_raised: usize,
    veil: Veil,
    acc: f32,
    /// how long a step of the animals is: 1/60, or a frame's when the frames
    /// come faster than that
    step_length: f32,
    /// dice for the silt anyone raises: the silt changes nothing anyone does
    stir_rng: Rng,
    /// the place's own dice, the ones it was made with: nobody else draws from them
    place_dice: Rng,

    /// the species, each with where its animals are in `animals`, in the order of `CREATURES`
    troupes: Vec<Troupe>,
    /// every animal there may be, in the water or not
    animals: Vec<Box<dyn Creature>>,
    /// the last place each was that was a place at all
    last: Vec<V3>,
    /// the object ids each draws with
    ids_of: Vec<Ids>,
    /// who draws with each object id: an index into `animals`, or None
    owner_at: Vec<Option<u32>>,
    guests: Vec<Guest>,
    stirred: Rc<Stirred>,
    /// what the light of the place reaches in this frame
    shadows: ShadowMap,

    glow_a: Vec<V3>,
    glow_b: Vec<V3>,
    lit: Vec<V3>,
    /// the glow is measured in cells: more of them on a finer grid, to look the same
    blur_across: (i64, i64),
    blur_down: i64,
    density: f32,
}

impl ReefScene {
    /// The reef for a seed, with every animal at the one place it always
    /// starts (what the parity test checks against the Swift original).
    pub fn new(cols: usize, rows: usize, cell_aspect: f32, seed: u64) -> ReefScene {
        ReefScene::of_kind(SceneKind::Reef, cols, rows, cell_aspect, seed)
    }

    /// The same in the place `kind` names.
    pub fn of_kind(kind: SceneKind, cols: usize, rows: usize, cell_aspect: f32, seed: u64) -> ReefScene {
        ReefScene::build(Start::new(kind, cols, rows, cell_aspect, seed), |_| ())
    }

    /// `first` is what is done before the scene settles, such as leaving a
    /// species out; each is as its species says until then.
    pub fn build(start: Start, first: impl FnOnce(&mut ReefScene)) -> ReefScene {
        let Start { kind, seed, density, scattered, hidden, .. } = start;
        let (cols, rows) = (start.cols.max(8), start.rows.max(4));
        let n = cols * rows;
        let mut rng = Rng::new(seed);
        let grid = Grid { cols, rows, cell_aspect: start.cell_aspect, density };
        let place: Box<dyn Habitat> = match kind {
            SceneKind::Reef => Box::new(Reef::new(grid, seed, &mut rng, hidden)),
            SceneKind::Aquarium => Box::new(Aquarium::new(grid, seed, &mut rng, hidden)),
            SceneKind::Forest => Box::new(Forest::new(grid, seed, &mut rng, hidden)),
            SceneKind::Surface => Box::new(Surface::new(grid, seed, &mut rng)),
        };
        let shadows = ShadowMap::new(place.light());
        let cells_wide = |x: f32| (x.round() as i64).max(1);
        let mut s = ReefScene {
            cols,
            rows,
            kind,
            seed,
            hidden,
            buf: CellBuffer::new(cols, rows),
            place,
            time: 0.0,
            show_hud: true,
            fps: 0.0,
            clock: None,
            hud_inset: HudInset::default(),
            hud_line: None,
            hud_override: None,
            char_count: 0,
            cells: vec![0; n * 4],
            glow: vec![0; n * 4],
            backdrop: vec![0; n * 4],
            day: Day::default(),
            keeps_cues: false,
            cues: Vec::new(),
            hazes: true,
            silt: Vec::new(),
            silt_raised: 0,
            veil: Veil::new(n),
            acc: 0.0,
            step_length: 1.0 / 60.0,
            stir_rng: Rng::new(seed ^ 0x5717),
            place_dice: rng,
            troupes: Vec::new(),
            animals: Vec::new(),
            last: Vec::new(),
            ids_of: Vec::new(),
            owner_at: Vec::new(),
            guests: Vec::new(),
            stirred: Rc::default(),
            shadows,
            glow_a: vec![V3::ZERO; n],
            glow_b: vec![V3::ZERO; n],
            lit: vec![V3::ZERO; n],
            blur_across: (cells_wide(3.0 * density), cells_wide(2.0 * density)),
            blur_down: cells_wide(density),
            density,
        };
        s.make_troupes(seed, scattered);
        first(&mut s);
        // let everything settle before the first frame
        for _ in 0..90 {
            s.tick(1.0 / 60.0);
        }
        s.place.look(s.time);
        let eye = s.place.eye_mut();
        eye.first = eye.cam;
        s
    }

    /// Every species in one pass, each told of those already in the water.
    fn make_troupes(&mut self, seed: u64, scattered: bool) {
        let (mut first_oid, mut first_id) = (FIRST_OID, FIRST_ID);
        for kind in &CREATURES {
            self.cast();
            let world = self.make_world();
            let making = Making {
                world: &world,
                walkable: self.place.walkable(),
                scale: self.place.scale(),
                seed,
                first_oid,
                first_id,
                scattered,
            };
            let t = Troupe::new(kind, making, &mut self.animals);
            assert!(first_oid + t.most * t.parts() <= u16::MAX as usize, "too many object IDs");
            self.owner_at.resize(first_oid, None);
            for k in t.from..self.animals.len() {
                let p = self.animals[k].pos();
                self.last.push(if placed(p) { p } else { world.room.fit(world.room.eye(), 0.0) });
                self.owner_at.extend(vec![Some(k as u32); t.parts()]);
            }
            self.ids_of.extend(&t.ids);
            first_oid += t.most * t.parts();
            first_id += t.most;
            self.troupes.push(t);
        }
        self.stirred.take();
        self.stirred.hear();
    }

    // who is in it, and what the options turn

    /// The animals of a species that are in the water now.
    pub fn in_water(&self, key: &str) -> &[Box<dyn Creature>] {
        self.troupe(key).map_or(&[], |t| &self.animals[t.active()])
    }

    /// All members of a species, including those waiting to be shown.
    pub fn members(&self, key: &str) -> &[Box<dyn Creature>] {
        self.troupe(key).map_or(&[], |t| &self.animals[t.from..t.from + t.most])
    }

    pub fn shown(&self, key: &str) -> bool {
        self.troupe(key).is_some_and(Troupe::shown)
    }

    /// The first of a species, in the water or not.
    pub fn first(&self, key: &str) -> Option<&dyn Creature> {
        self.troupe(key).map(|t| &*self.animals[t.from])
    }

    /// The troupe of a species.
    pub fn troupe(&self, key: &str) -> Option<&Troupe> {
        self.troupes.iter().find(|t| t.species.key == key)
    }

    /// The same, for turning what the options turn. Every species there is has
    /// one, whatever the place.
    pub fn troupe_mut(&mut self, key: &str) -> TroupeMut<'_> {
        let n = self.troupes.iter().position(|t| t.species.key == key);
        let troupe = &mut self.troupes[n.unwrap_or_else(|| panic!("no species {key}"))];
        let range = troupe.from..troupe.from + troupe.most;
        TroupeMut { troupe, animals: &mut self.animals[range] }
    }

    /// Whether a species is in the water; one switched on wakes.
    pub fn show(&mut self, key: &str, on: bool) {
        let Some(n) = self.troupes.iter().position(|t| t.species.key == key) else { return };
        let wakes = on && !self.troupes[n].shown;
        self.troupes[n].shown = on;
        if wakes {
            let world = self.make_world();
            let t = &self.troupes[n];
            for a in &mut self.animals[t.from..t.from + t.most] {
                a.wake(&world);
            }
        }
    }

    /// How many characters the eye flies over the place, either way, for OLED
    /// screens; 0 keeps it where it was.
    pub fn set_drift(&mut self, chars: f32) {
        self.place.eye_mut().flight.chars = mx(chars, 0.0);
    }

    /// One of the place's own knobs that is a number: see `PlaceKnob`.
    pub fn set(&mut self, knob: &str, value: f32) {
        self.place.set(knob, value);
    }

    /// One of the place's own knobs that is a choice.
    pub fn choose(&mut self, knob: &str, word: &str) {
        self.place.choose(knob, word);
    }

    /// Whether the place has a bottom to walk on.
    pub fn walkable(&self) -> bool {
        self.place.walkable()
    }

    /// Where the animals may be.
    pub fn room(&self) -> &Room {
        self.place.room()
    }

    pub fn cam(&self) -> &Camera {
        &self.place.eye().cam
    }

    /// The water behind everything, at the top of the picture and at its bottom.
    pub fn water(&self) -> (V3, V3) {
        self.place.water()
    }

    /// How many specks of silt hang in the water, and how many have gone up
    /// since the scene began.
    pub fn silt(&self) -> (usize, usize) {
        (self.silt.len(), self.silt_raised)
    }

    pub fn thin_silt(&self) -> impl Iterator<Item = V3> + '_ {
        self.silt.iter().filter(|s| !s.grain && s.age > 0.5 * s.life).map(|s| s.p)
    }

    /// The current view of the water, including changes since the last tick.
    pub fn world_now(&mut self) -> World {
        self.cast();
        self.make_world()
    }

    /// The species of the animal drawn at a cell, if one is.
    pub fn species_at(&self, i: usize) -> Option<&'static str> {
        let k = (*self.owner_at.get(self.buf.oid[i] as usize)?)? as usize;
        self.troupes.iter().find(|t| (t.from..t.from + t.most).contains(&k)).map(|t| t.species.key)
    }

    // simulation

    /// Steps of one frame each when the frames come `hz` a second, for more
    /// than 60; 1/60 otherwise.
    pub fn keep_up(&mut self, hz: f64) {
        self.step_length = if hz > 60.0 { (1.0 / hz) as f32 } else { 1.0 / 60.0 };
    }

    pub fn advance(&mut self, dt: f32) {
        self.acc += mn(mx(dt, 0.0), 0.1);
        let h = self.step_length;
        // a step shorter than 1/60 is taken from half of it on: a frame a little early still gets its own
        let enough = if h < 1.0 / 60.0 { h / 2.0 } else { h };
        while self.acc >= enough {
            self.acc -= h;
            self.tick(h);
        }
    }

    /// Who is in the water now, for this tick or this frame.
    fn cast(&mut self) {
        self.guests.clear();
        for t in &self.troupes {
            self.guests.extend(t.active().map(|k| Guest {
                k,
                key: t.species.key,
                id: t.first_id + k - t.from,
                heft: t.species.heft,
                on_floor: t.species.realm == Realm::Floor,
            }));
        }
    }

    fn tick(&mut self, h: f32) {
        self.time += h;
        self.cast();
        for n in 0..self.troupes.len() {
            let active = self.troupes[n].active();
            if active.is_empty() {
                continue;
            }
            // each species is told afresh where everyone is now
            let world = self.make_world();
            for a in &mut self.animals[active] {
                a.step(h, &world);
            }
            self.check();
        }
        if !self.guests.is_empty() {
            self.keep_apart();
            self.stir_up();
        }
        let (animals, last) = (&self.animals, &self.last);
        let movers: Vec<Mover> = self.guests.iter().map(|g| Mover::new(&*animals[g.k], last[g.k])).collect();
        self.place.step(h, self.time, &mut self.place_dice, &movers);
        self.settle_silt(h);
    }

    /// Once they have moved: where each is now if that is a place, or back
    /// where it last was.
    fn check(&mut self) {
        for g in &self.guests {
            let p = self.animals[g.k].pos();
            if placed(p) {
                self.last[g.k] = p;
            } else {
                self.animals[g.k].set_pos(self.last[g.k]);
            }
        }
    }

    /// What every animal is told on a step, each where it is now.
    fn make_world(&self) -> World {
        let body = |g: &Guest| {
            let a = &*self.animals[g.k];
            let seen = Mover::new(a, self.last[g.k]);
            Body {
                species: g.key,
                id: g.id,
                pos: seen.pos(),
                vel: seen.vel(),
                facing: unit(a.facing()),
                size: measure(a.size()),
                radius: measure(a.radius()),
                reach: measure(a.reach()),
                heft: g.heft,
                on_floor: g.on_floor,
                alarm: clamp01(a.alarm()),
                mood: a.mood(),
            }
        };
        World {
            time: self.time,
            day: self.day,
            scene: self.kind,
            room: self.place.room().clone(),
            current: self.place.current(self.time),
            bodies: self.guests.iter().map(body).collect(),
            // as it is now: under the surface the sun can be moved while the scene runs
            light: self.place.light().toward,
            stirred: self.stirred.clone(),
        }
    }

    /// No animal can be where another is. Each is a rod from its front to its
    /// back with some thickness, of two that walk a ring on the floor; where two
    /// go into each other both are pushed out along the line between them, the
    /// lighter the further, and what one does not move, because it will not or
    /// the room holds it, the other does. Pairs in a fixed order, a few times
    /// over while anyone is still pushed. The room holds a walker on its floor,
    /// and a swimmer within what nothing may pass and no further past any edge
    /// of the picture than it already was: nobody is pushed out of it by
    /// another, and nobody who went out of it on its own is pulled in.
    fn keep_apart(&mut self) {
        let room = self.place.room().clone();
        let mut crush = Crush {
            room: &room,
            guests: &self.guests,
            animals: &mut self.animals,
            last: &self.last,
            trunks: vec![],
            spots: vec![],
        };
        let n = crush.guests.len();
        for i in 0..n {
            crush.enter(i);
        }
        for i in 0..n {
            crush.put_back(i, true);
        }
        // one held at the edge of the picture and pushed against it from both sides: in a last sweep the picture gives
        for sweep in 0..5 {
            let mut pushed = false;
            for i in 0..n {
                for j in i + 1..n {
                    pushed |= crush.part(i, j, sweep < 4);
                }
            }
            if !pushed {
                break;
            }
        }
        self.check();
    }

    /// The silt they raised goes up, and the sand gives where it was dug into.
    fn stir_up(&mut self) {
        for s in self.stirred.take() {
            let (x, z) = (s.at.x, s.at.z);
            let sea = self.place.seabed();
            if !self.place.walkable() || !(sea.bare || sea.spread(x, z) > 1.05) {
                continue;
            }
            let y = sea.height(x, z);
            if s.dig {
                sea.press(x, z, 0.055, 0.014);
            }
            self.raise(v3(x, y, z), s.force, s.dig);
        }
        for sound in self.stirred.hear() {
            if self.keeps_cues {
                let pan = clampf(self.cam().project(sound.at).x / self.cols as f32 * 2.0 - 1.0, -1.0, 1.0);
                self.cues.push(Cue { time: self.time, kind: sound.kind, force: sound.force, pan });
            }
        }
    }

    /// Silt goes up from the sand at a place, and grains when it was dug into.
    fn raise(&mut self, at: V3, force: f32, dig: bool) {
        let much = 0.4 + 0.6 * force;
        for _ in 0..(3.0 + 13.0 * force) as usize {
            let up = self.stir_rng.range(0.02, 0.12) * much;
            let out = self.stir_rng.range(0.04, 0.22) * much;
            let life = self.stir_rng.range(2.0, 4.5);
            self.fling(at, up, out, life, false);
        }
        if dig {
            for _ in 0..5 {
                let up = self.stir_rng.range(0.15, 0.3);
                let out = self.stir_rng.range(0.04, 0.16);
                self.fling(at, up, out, 3.0, true);
            }
        }
    }

    fn fling(&mut self, at: V3, up: f32, out: f32, life: f32, grain: bool) {
        if self.silt.len() >= 400 {
            return;
        }
        let a = self.stir_rng.range(0.0, TAU);
        let away = v3(a.cos(), 0.0, a.sin());
        let p = at + away * self.stir_rng.range(0.0, 0.03) + v3(0.0, 0.012, 0.0);
        self.silt.push(Silt { p, v: away * out + v3(0.0, up, 0.0), age: 0.0, life, grain });
        self.silt_raised += 1;
    }

    fn settle_silt(&mut self, h: f32) {
        let (time, sea) = (self.time, self.place.seabed());
        self.silt.retain_mut(|s| {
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
                return false;
            }
            s.p.y = mx(s.p.y, floor + 0.004);
            true
        });
    }

    // drawing

    pub fn render(&mut self) {
        self.render_from(None);
    }

    /// Use a different camera for a single frame.
    pub fn render_from(&mut self, eye: Option<Camera>) {
        let time = self.time;
        self.cast();
        self.place.look(time);
        let own = *self.cam();
        if let Some(cam) = eye {
            self.place.eye_mut().cam = cam;
        }
        let seen = (!self.guests.is_empty()).then(|| self.make_world());
        self.cast_shadows(seen.as_ref());
        self.buf.clear();
        let ReefScene { place, buf, animals, guests, ids_of, silt, veil, .. } = self;
        let mut cast = |into: &mut CellBuffer, cam: &Camera| {
            let Some(world) = &seen else { return };
            for g in guests.iter() {
                animals[g.k].draw(&mut Pen::new(into, cam, ids_of[g.k]), world);
            }
        };
        let mut silt = |into: &mut CellBuffer, cam: &Camera| veil.draw_silt(silt, into, cam);
        place.draw(buf, time, &mut cast, &mut silt);
        self.resolve();
        self.veil.settle(&mut self.buf, self.hazes);
        self.lit.fill(V3::ZERO);
        self.place.finish(&mut self.buf, &mut self.lit, time);
        self.hud_line = None;
        if self.show_hud {
            self.draw_hud();
        }
        self.draw_clock();
        self.pack();
        self.place.eye_mut().cam = own;
    }

    /// Everyone low enough over the floor for their shadow to be seen, drawn
    /// once more as the light sees them.
    fn cast_shadows(&mut self, world: Option<&World>) {
        let Some(world) = world.filter(|_| self.place.walkable()) else { return self.shadows.clear() };
        let sea = self.place.seabed();
        let far = self.shadows.light.farthest();
        let (mut casters, mut who) = (Vec::new(), Vec::new());
        for g in &self.guests {
            let a = &*self.animals[g.k];
            let at = Mover::new(a, self.last[g.k]).pos();
            let (radius, along) = (measure(a.radius()), measure(a.reach()));
            // as low as its body goes, the line through its middle tilted as it is
            let low = at.y - radius - along * unit(a.facing()).y.abs();
            if low - sea.height(at.x, at.z) < far {
                // what sticks out of its trunk, legs and fins, reaches about half its size further
                casters.push((at, radius + mx(along, 0.5 * measure(a.size()))));
                who.push((a, self.ids_of[g.k]));
            }
        }
        self.shadows.make(&casters, &|x, z| sea.height(x, z), &mut |map, eye| {
            for (a, ids) in &who {
                a.draw(&mut Pen::new(map, eye, *ids), world);
            }
        });
    }

    fn resolve(&mut self) {
        let mut n = 0;
        let ReefScene { place, buf, animals, ids_of, owner_at, shadows, .. } = self;
        for r in 0..self.rows {
            for c in 0..self.cols {
                let i = r * self.cols + c;
                let m = buf.mat[i];
                if m == mat::DIRECT {
                    // a colour that is not a number would spread over its row and column in the glow
                    if buf.color[i].is_finite() {
                        n += 1;
                    } else {
                        buf.glyph[i] = 0;
                        buf.color[i] = V3::ZERO;
                    }
                    continue;
                }
                // a light that is not a number, below nothing or out of all measure is none: a ramp would stop at it
                if m != mat::EMPTY && !(0.0..1e6).contains(&buf.lum[i]) {
                    buf.lum[i] = 0.0;
                }
                if m != mat::CREATURE {
                    n += usize::from(place.resolve(buf, c, r, self.time, shadows));
                    continue;
                }
                let Some(k) = owner_at.get(buf.oid[i] as usize).copied().flatten() else { continue };
                let (g, col) = animals[k as usize].cell(&Patch::new(buf, c, r, ids_of[k as usize]));
                if g != 0 && col.is_finite() {
                    buf.glyph[i] = g;
                    buf.color[i] = col;
                    n += 1;
                }
            }
        }
        self.char_count = n;
    }

    /// The status line, `chars 3995   30 fps` (the frame rate once `fps` is known).
    pub fn hud_text(&self) -> String {
        let mut text = self.hud_override.clone().unwrap_or_else(|| format!("chars {}", self.char_count));
        if self.fps > 0.0 {
            text += &format!("   {:.0} fps", self.fps as f64);
        }
        text
    }

    /// Whether there is room for the status line and the clock.
    fn hud_fits(&self) -> bool {
        self.rows as f32 > 24.0 * self.density && self.cols as f32 > 60.0 * self.density
    }

    fn draw_hud(&mut self) {
        if !self.hud_fits() {
            return;
        }
        let text = self.hud_text();
        let (col, row) = (HUD_AT.0 + self.hud_inset.status.0, HUD_AT.1 + self.hud_inset.status.1);
        if col >= self.cols || row >= self.rows {
            return;
        }
        let d = self.density;
        if d != 1.0 {
            // room for it among the characters
            let from = |x: usize| ((x as f32 * d) as usize).saturating_sub(1);
            let to = |x: usize| (x as f32 * d).ceil() as usize + 1;
            let (c0, c1) = (from(col), to(col + text.len()).min(self.cols));
            let (r0, r1) = (from(row), to(row + 1).min(self.rows));
            for r in r0..r1 {
                self.buf.glyph[r * self.cols + c0..r * self.cols + c1.max(c0)].fill(0);
            }
            self.hud_line = Some(text);
            return;
        }
        for (col, b) in (col..self.cols - 1).zip(text.bytes()) {
            let i = row * self.cols + col;
            self.buf.glyph[i] = if b == 32 { 0 } else { b };
            self.buf.color[i] = HUD_TINT;
        }
    }

    /// The most columns the status line can reach: every cell drawn and the
    /// frame rate shown with three digits.
    fn hud_widest(&self) -> usize {
        HUD_AT.0
            + self.hud_inset.status.0
            + "chars ".len()
            + (self.cols * self.rows).to_string().len()
            + "   999 fps".len()
    }

    /// The clock, right-aligned on the status line's row with the same
    /// margin, or a row lower where the status line could come near it.
    /// That goes by the widest the status line can get, so the clock doesn't
    /// hop between rows as its numbers change.
    fn draw_clock(&mut self) {
        let Some(text) = self.clock.clone() else { return };
        if !self.hud_fits() {
            return;
        }
        let Some(end) = self.cols.checked_sub(4 + self.hud_inset.clock.0) else { return };
        let Some(start) = end.checked_sub(text.len()).filter(|&s| s >= 4) else { return };
        let mut row = HUD_AT.1 + self.hud_inset.clock.1;
        if self.show_hud && row == HUD_AT.1 + self.hud_inset.status.1 && self.hud_widest() + 6 > start {
            row += 1;
        }
        if row >= self.rows {
            return;
        }
        // with a blank cell either side, so a light ray never runs into the time
        let padded = std::iter::once(32).chain(text.bytes()).chain(std::iter::once(32));
        for (col, b) in (start - 1..=end).zip(padded) {
            let i = row * self.cols + col;
            self.buf.glyph[i] = if b == 32 { 0 } else { b };
            self.buf.color[i] = HUD_TINT;
        }
    }

    fn pack(&mut self) {
        let n = self.cols * self.rows;
        for i in 0..n {
            let g = self.buf.glyph[i];
            let c = self.buf.color[i];
            put(&mut self.cells[i * 4..], c, if g > 32 && g < 127 { g - 32 } else { 0 });
            self.glow_a[i] = c * ink(g);
        }
        // blur: wide across, narrow down (cells are twice as tall as wide)
        let (cols, rows, across, down) = (self.cols, self.rows, self.blur_across, self.blur_down);
        blur_h(&self.glow_a, &mut self.glow_b, cols, rows, across.0);
        blur_h(&self.glow_b, &mut self.glow_a, cols, rows, across.1);
        blur_v(&self.glow_a, &mut self.glow_b, cols, rows, down);
        blur_v(&self.glow_b, &mut self.glow_a, cols, rows, down);
        for i in 0..n {
            put(&mut self.glow[i * 4..], self.glow_a[i], 255);
            put(&mut self.backdrop[i * 4..], self.lit[i], 255);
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

/// How the dust in front of the bodies hazes them in a frame.
struct Veil {
    /// how much of the dust colour each body cell takes from the thin silt in
    /// front of it, the colour it takes, and which cells those are
    amount: Vec<f32>,
    color: Vec<V3>,
    hazed: Vec<usize>,
    /// A thin speck is a small cloud: the cells round its own, nearer ones
    /// more, two columns to a row as cells are tall.
    spread: Vec<(i64, i64, f32)>,
}

/// Whether a cell shows a body the dust can haze.
fn solid(m: u8) -> bool {
    m != mat::EMPTY && m != mat::SAND && m != mat::DIRECT
}

impl Veil {
    fn new(cells: usize) -> Veil {
        let mut spread = Vec::new();
        for dr in -1i64..=1 {
            for dc in -2i64..=2 {
                let d = ((dc * dc) as f32 / 4.0 + (dr * dr) as f32).sqrt();
                let w = 1.0 - d / 1.6;
                if w > 0.0 {
                    spread.push((dc, dr, w));
                }
            }
        }
        Veil { amount: vec![0.0; cells], color: vec![V3::ZERO; cells], hazed: Vec::new(), spread }
    }

    fn draw_silt(&mut self, silt: &[Silt], buf: &mut CellBuffer, cam: &Camera) {
        let dust = rgb(226.0, 204.0, 164.0);
        let (cols, rows) = (buf.cols as i64, buf.rows as i64);
        for s in silt {
            let p = cam.project(s.p);
            if p.z < 0.6 {
                continue;
            }
            if s.grain {
                buf.plot(p, if s.v.y > 0.0 { b'\'' } else { b',' }, dust * (0.9 * cam.fog(p.z)));
                continue;
            }
            // thick at first and hiding what is behind it; thinned out, a veil over the bodies behind it
            let f = 1.0 - s.age / s.life;
            if f < 0.5 {
                if !(p.x >= 0.0 && p.y >= 0.0 && p.x < cols as f32 && p.y < rows as f32) {
                    continue;
                }
                let (c, r) = (p.x as i64, p.y as i64);
                // dense still when it has just thinned out, and gone only at the very end
                let a = HAZE_OF_SPECK * smooth(0.0, 0.25, f);
                if a > 0.0 {
                    let pale = dust * cam.fog(p.z);
                    for &(dc, dr, w) in &self.spread {
                        let (cc, rr) = (c + dc, r + dr);
                        if cc < 0 || rr < 0 || cc >= cols || rr >= rows {
                            continue;
                        }
                        let j = (rr * cols + cc) as usize;
                        if !(solid(buf.mat[j]) && p.z < buf.depth[j]) {
                            continue;
                        }
                        if self.amount[j] == 0.0 {
                            self.hazed.push(j);
                        }
                        self.amount[j] += a * w;
                        self.color[j] += pale * (a * w);
                    }
                }
                if solid(buf.mat[(r * cols + c) as usize]) {
                    continue;
                }
            }
            buf.plot(p, if f > 0.5 { b':' } else { b'.' }, dust * ((0.4 + 0.6 * f) * cam.fog(p.z)));
        }
    }

    /// Each body cell with thin silt in front of it keeps its character and
    /// goes paler, towards the colour of the dust; more silt adds up, and never
    /// past `HAZE_MOST`.
    fn settle(&mut self, buf: &mut CellBuffer, hazes: bool) {
        for i in self.hazed.drain(..) {
            let a = self.amount[i];
            if hazes && solid(buf.mat[i]) && buf.glyph[i] != 0 {
                let body = buf.color[i];
                let mut veil = self.color[i] / a;
                // the dust is lit by the same light as the body behind it, so the veil is paler than the body, never darker
                let lift = HAZE_LIFT * luma(body) / mx(luma(veil), 1e-4);
                if lift > 1.0 {
                    veil *= lift;
                }
                buf.color[i] = lerp3(body, veil, HAZE_MOST * (1.0 - (-a / HAZE_MOST).exp()));
            }
            self.amount[i] = 0.0;
            self.color[i] = V3::ZERO;
        }
    }
}

#[inline(always)]
fn luma(c: V3) -> f32 {
    0.3 * c.x + 0.59 * c.y + 0.11 * c.z
}

/// Everyone in the water while they are kept out of one another.
struct Crush<'a> {
    room: &'a Room,
    guests: &'a [Guest],
    animals: &'a mut [Box<dyn Creature>],
    last: &'a [V3],
    trunks: Vec<Trunk>,
    /// where each is while they are pushed apart
    spots: Vec<V3>,
}

/// One's trunk as the keeping apart takes it, and how far inside each edge of
/// the room it was before anyone was pushed.
#[derive(Clone, Copy)]
struct Trunk {
    /// from its middle to its front end
    along: V3,
    radius: f32,
    reach: f32,
    heft: f32,
    walks: bool,
    leash: Leash,
}

impl Crush<'_> {
    fn at(&self, i: usize) -> V3 {
        let k = self.guests[i].k;
        Mover::new(&*self.animals[k], self.last[k]).pos()
    }

    fn enter(&mut self, i: usize) {
        let g = self.guests[i];
        let (a, at) = (&*self.animals[g.k], self.at(i));
        let (radius, reach, facing) = (measure(a.radius()), measure(a.reach()), unit(a.facing()));
        let leash = if g.on_floor { Leash::default() } else { self.room.leash(at, radius, reach * facing.y.abs()) };
        self.trunks.push(Trunk { along: facing * reach, radius, reach, heft: g.heft, walks: g.on_floor, leash });
        self.spots.push(at);
    }

    /// `leashed` false: within what nothing may pass only.
    fn put_back(&mut self, i: usize, leashed: bool) {
        let (at, t, room) = (self.spots[i], self.trunks[i], self.room);
        let hold = |p: V3| {
            if t.walks {
                room.on_floor(p, t.radius)
            } else {
                room.contain(if leashed { room.keep(p, &t.leash) } else { p }, 0.0, false)
            }
        };
        let clear = |to: V3| room.clear_trunk(to + t.along, to - t.along, t.radius, t.walks);
        let mut to = hold(at);
        // out of what stands on the floor and held again; where the two will not agree, the solid wins
        for _ in 0..2 {
            let Some(by) = clear(to) else { break };
            to = hold(to + by);
        }
        if let Some(by) = clear(to) {
            to += by;
        }
        if to != at {
            self.animals[self.guests[i].k].shove(to - at);
            self.spots[i] = self.at(i);
        }
    }

    /// Pushes two apart if they are more than a hair in one another; true if they were.
    fn part(&mut self, i: usize, j: usize, leashed: bool) -> bool {
        let (pa, pb, a, b) = (self.spots[i], self.spots[j], self.trunks[i], self.trunks[j]);
        let walkers = a.walks && b.walks;
        let mut apart = pb - pa;
        if walkers {
            apart.y = 0.0;
        }
        let room = a.radius + b.radius;
        let far = room + a.reach + b.reach;
        if length_squared(apart).partial_cmp(&(far * far)) != Some(std::cmp::Ordering::Less) {
            return false;
        }
        let (ca, cb) = closest(pa + a.along, pa - a.along, pb + b.along, pb - b.along);
        let mut d = cb - ca;
        if walkers {
            d.y = 0.0;
        }
        let dist = length(d);
        if dist.partial_cmp(&(room - SKIN)) != Some(std::cmp::Ordering::Less) {
            return false;
        }
        let away = if dist > 1e-4 {
            d / dist
        } else if walkers {
            v3(1.0, 0.0, 0.0)
        } else {
            v3(0.0, 1.0, 0.0)
        };
        // pushed to the skin, not past it: a resting touch is held still, not shaken
        let all = away * (room - SKIN - dist);
        let both = a.heft + b.heft;
        let share = if both > 0.0 { b.heft / both } else { 0.5 };
        let left = self.shove(i, all * -share, leashed);
        let back = self.shove(j, all * (1.0 - share) - left, leashed);
        if length_squared(back) > 1e-12 {
            self.shove(i, -back, leashed);
        }
        true
    }

    /// Moves one by this much as far as it lets itself be moved and the room
    /// lets it go; what it did not move.
    fn shove(&mut self, i: usize, by: V3, leashed: bool) -> V3 {
        let was = self.spots[i];
        self.animals[self.guests[i].k].shove(by);
        self.spots[i] = self.at(i);
        self.put_back(i, leashed);
        by - (self.spots[i] - was)
    }
}

/// A colour and a fourth byte into a cell of a picture.
#[inline(always)]
fn put(out: &mut [u8], c: V3, a: u8) {
    out[0] = (clamp01(c.x) * 255.0) as u8;
    out[1] = (clamp01(c.y) * 255.0) as u8;
    out[2] = (clamp01(c.z) * 255.0) as u8;
    out[3] = a;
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
    use crate::fish;
    use crate::habitat::Scenery;
    use crate::room::LandmarkKind;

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
        assert!(text.contains("chars ") && !text.contains("tail "));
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
        assert_eq!(a.backdrop, b.backdrop);
    }

    // The reference uses Windows math functions, whose last bit can vary by platform.
    #[cfg(windows)]
    #[test]
    fn default_frames_match_swift() {
        use SceneKind::{Aquarium, Forest, Reef, Surface};

        fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
            bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
        }

        // From parity/main.swift with 190x62 2 7 0.5 for each scene.
        for (kind, silt, chars, motion, cells, glow, text) in [
            (Reef, 26, 4461, 0x18d19678c687a5ac, 0xa58f46b47c1717ae, 0xca28fd4b2a7cf4e3, 0x4ceb82aa644aed7c),
            (Aquarium, 26, 3147, 0xdffd3e32841e5abc, 0x5ee4c5cbd2374c8f, 0xd44aaaedc62873ea, 0x33e72329e702540e),
            (Forest, 0, 2710, 0xf72f4bf0dd79146c, 0xd40353133f223bfb, 0x8eed1aca248779fa, 0x0d510e4a5b1e7545),
            (Surface, 0, 1176, 0x198a1484a98c4cf7, 0xdde6ffb1133ce98a, 0x62c5f9142dbc50c4, 0x75c43b12065541c9),
        ] {
            let mut scene = ReefScene::of_kind(kind, 190, 62, 2.0, 7);
            // SceneOptions.apply sets the crowd after the 90 settling ticks.
            for entry in &CREATURES {
                let crowd = entry.species.crowd(kind);
                scene.troupe_mut(entry.species.key).set_count(crowd.count).set_spread(crowd.spread);
            }
            scene.show_hud = false;
            for _ in 0..15 {
                scene.advance(1.0 / 30.0);
                scene.render();
            }
            scene.render();
            assert_eq!(scene.time.to_bits(), 0x3fff_fff6, "{kind:?} time");
            assert_eq!(scene.silt().0, silt, "{kind:?} silt");
            // Hash the dump's position and velocity words in order, each as four little-endian bytes.
            let words = CREATURES
                .iter()
                .flat_map(|entry| scene.in_water(entry.species.key))
                .flat_map(|animal| [animal.pos(), animal.vel()])
                .flat_map(|v| [v.x, v.y, v.z]);
            assert_eq!(fnv(words.flat_map(f32::to_le_bytes)), motion, "{kind:?} motion");
            assert_eq!(scene.char_count, chars, "{kind:?} characters");
            assert_eq!(fnv(scene.text().bytes()), text, "{kind:?} text");
            assert_eq!(fnv(scene.cells), cells, "{kind:?} cells");
            assert_eq!(fnv(scene.glow), glow, "{kind:?} glow");
            assert_eq!(fnv(scene.backdrop), 0x0cee_d0ac_df81_87c5, "{kind:?} backdrop");
        }
    }

    #[test]
    fn hud_hides_on_small_grids_and_when_off() {
        let mut s = ReefScene::new(40, 14, 2.0, 1);
        s.render();
        assert!(!s.text().contains("chars "));
        let mut s = ReefScene::new(190, 62, 2.0, 1);
        s.show_hud = false;
        s.render();
        assert!(!s.text().contains("chars "));
    }

    #[test]
    fn a_taskbar_inset_moves_the_status_line_and_the_clock() {
        let mut s = ReefScene::new(190, 62, 2.0, 1);
        s.clock = Some("9:41 PM".into());
        // a taskbar at the left for the status line, one at the top for the clock
        s.hud_inset = HudInset { status: (6, 0), clock: (0, 4) };
        s.render();
        let rows: Vec<String> = s.text().lines().map(String::from).collect();
        assert_eq!(rows[2].find("chars "), Some(10), "{:?}", rows[2]);
        assert!(!rows[2].contains("9:41"), "{:?}", rows[2]);
        // 4 columns in from the right on its own row, with the status line on another
        assert_eq!(rows[6].rfind("9:41 PM"), Some(190 - 4 - 7), "{:?}", rows[6]);
        // and at the right, it moves in
        s.hud_inset = HudInset { status: (0, 0), clock: (6, 0) };
        s.show_hud = false;
        s.render();
        let row = s.text().lines().nth(2).unwrap().to_string();
        assert_eq!(row.rfind("9:41 PM"), Some(190 - 4 - 6 - 7), "{row:?}");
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
        assert!(rows[2].starts_with("    chars ") && rows[2].ends_with("9:41 PM    "), "{:?}", rows[2]);
        for (r, (a, b)) in plain.iter().zip(&rows).enumerate() {
            if r != 2 {
                assert_eq!(a, b, "row {r}");
            }
        }
        // without the status line it keeps its place
        s.show_hud = false;
        s.render();
        let row = s.text().lines().nth(2).unwrap().to_string();
        assert!(row.ends_with("9:41 PM    ") && !row.contains("chars "), "{row:?}");
        // a blank cell either side of it, whatever the scene draws there
        let cols = s.cols;
        s.buf.glyph[2 * cols..3 * cols].fill(b'/');
        s.draw_clock();
        let row: String =
            s.buf.glyph[2 * cols..3 * cols].iter().map(|&g| if g == 0 { ' ' } else { g as char }).collect();
        assert!(row.ends_with("/ 9:41 PM ///") && row.starts_with("////"), "{row:?}");
        // Even on the narrowest grid that shows the status line its
        // shorter readout fits beside the clock, with or without a rate.
        for fps in [0.0, 30.0, 999.0] {
            let mut s = ReefScene::new(62, 30, 2.0, 1);
            s.fps = fps;
            s.clock = Some("12:59 AM".into());
            s.render();
            let text = s.text();
            let row = text.lines().nth(2).unwrap();
            assert!(row.starts_with("    chars ") && row.ends_with("12:59 AM    "), "{row:?}");
            assert!(4 + s.hud_text().len() <= s.hud_widest());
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
        assert!(a.room().enclosed());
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
        assert!(!a.room().has_floor());
        a.show("fish", false);
        a.set_show_jelly(true);
        a.set_jelly_count(3);
        b.show("fish", false);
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
        assert!((0..a.cols * a.rows).any(|i| a.species_at(i) == Some("jelly")), "jellyfish bell should draw");
        assert!(!(0..a.cols * a.rows).any(|i| a.species_at(i) == Some("crab")), "no crabs in the kelp forest");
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
        for key in ["jelly", "crab", "fish"] {
            assert_eq!(s.in_water(key).len(), 3);
            assert!(s.in_water(key).iter().all(|a| a.pos().is_finite() && a.vel().is_finite()));
        }
        assert!(s.char_count > 500);
    }

    #[test]
    fn scenery_can_be_left_out() {
        let mut hidden = ScenerySet::EMPTY;
        hidden.insert(Scenery::Kelp);
        let mut forest = ReefScene::of_kind_with_hidden(SceneKind::Forest, 120, 40, 2.0, 7, hidden);
        forest.show("fish", false);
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
        s.show("fish", true);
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
        // Before settling, fixed starts use the same landmark for any seed.
        for seed in seeds {
            let start = Start::new(SceneKind::Reef, 190, 62, 2.0, seed);
            ReefScene::build(start, |s| {
                let at = s.room().landmarks_of(LandmarkKind::Start(Realm::Water)).next().unwrap().at;
                assert_eq!(s.fish().pos, at);
            });
        }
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
                    assert_eq!(a.room().landmarks().len(), b.room().landmarks().len());
                    for (x, y) in a.room().landmarks().iter().zip(b.room().landmarks()) {
                        assert_eq!((x.kind, x.at), (y.kind, y.at), "{what}");
                    }
                    for x in [-1.0, 0.0, 1.0] {
                        assert_eq!(a.place.seabed().laid(x, 0.0), b.place.seabed().laid(x, 0.0), "{what}");
                    }
                    let top = b.room().ceiling(0.0);
                    let side = b.room().half_width(0.0);
                    // and it stays over the sand and in view for a minute
                    for k in 0..(30 * 60) {
                        b.advance(1.0 / 30.0);
                        let q = b.fish().pos;
                        assert!(q.y > 0.0 && q.y < top + 0.3, "{what}, frame {k}: {q:?}");
                        assert!(q.x.abs() < side + 0.5, "{what}, frame {k}: {q:?}");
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
            let s = ReefScene::scattered(SceneKind::Reef, 190, 62, 2.0, seed, |s| s.show("crab", false));
            assert!(s.silt.is_empty(), "seed {seed}: {} bits of silt", s.silt.len());
            assert!(s.make_world().bodies.iter().all(|a| a.species != "crab"), "seed {seed}");
        }
    }

    #[test]
    fn scattered_and_fixed_starts_leave_the_scenery_dice_alone() {
        let mut fixed = ReefScene::new(120, 40, 2.0, 7);
        let mut scattered = ReefScene::scattered(SceneKind::Reef, 120, 40, 2.0, 7, |_| {});
        assert_eq!(fixed.place_dice.next(), scattered.place_dice.next());
        // Without animals stirring the water, both views are identical.
        let quiet = |s: &mut ReefScene| {
            for entry in &CREATURES {
                s.show(entry.species.key, false);
            }
        };
        let mut fixed = ReefScene::build(Start::new(SceneKind::Reef, 120, 40, 2.0, 7), quiet);
        let mut scattered = ReefScene::scattered(SceneKind::Reef, 120, 40, 2.0, 7, quiet);
        fixed.render();
        scattered.render();
        assert_eq!(fixed.cells, scattered.cells);
        assert_eq!(fixed.glow, scattered.glow);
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
        let eye = s.room().eye();
        let near = mn(2.35, eye.z * (1.0 - 0.86 / s.room().half_width(0.0)));
        let glass = eye.y + (s.room().ceiling(0.0) - eye.y) * ((eye.z - near) / eye.z) * 0.3;
        assert!(up > mn(glass, 1.05) - 0.1, "at 1 the fish still went down to {up} (the glass {glass})");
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
        assert_eq!(text, format!("chars {}   30 fps", s.char_count));
    }

    #[test]
    fn the_surface_and_manta_rays_stay_finite() {
        let mut s = ReefScene::of_kind(SceneKind::Surface, 120, 40, 2.0, 7);
        assert_eq!(s.kind, SceneKind::Surface);
        assert!(!s.walkable());
        s.show("fish", false);
        s.show("crab", false);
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
        assert_eq!(s.in_water("manta").len(), 3);
        for m in s.in_water("manta") {
            assert!(m.pos().is_finite());
        }
    }
}
