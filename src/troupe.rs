//! Port of parity/swift/Troupe.swift and All.swift: the
//! species there are, and the animals of one of them in a scene with what the
//! options have set for them.

use std::ops::Range;

use crate::core::*;
use crate::crab::Crab;
use crate::creature::{Birth, Creature, KnobKind, Realm, Species, World};
use crate::fish::Fish;
use crate::jellyfish::Jellyfish;
use crate::manta::Manta;
use crate::pen::Ids;
use crate::room::LandmarkKind;

/// A species, and how one of it is made.
pub struct Kind {
    pub species: &'static Species,
    make: fn(Birth) -> Box<dyn Creature>,
    /// Whether it starts where the place puts its realm of itself, as the
    /// three the project began with do; the scene puts any other there.
    pub original: bool,
}

/// Every species in the scenes. A new one is a file of its own and a line here.
pub static CREATURES: [Kind; 4] = [
    Kind { species: &crate::fish::SPECIES, make: |b| Box::new(Fish::new(b)), original: true },
    Kind { species: &crate::crab::SPECIES, make: |b| Box::new(Crab::new(b)), original: true },
    Kind { species: &crate::jellyfish::SPECIES, make: |b| Box::new(Jellyfish::new(b)), original: true },
    Kind { species: &crate::manta::SPECIES, make: |b| Box::new(Manta::new(b)), original: false },
];

/// the object ids of the animals begin here, above every one a place draws with
pub const FIRST_OID: usize = 2048;
/// and their `Body::id`s here
pub const FIRST_ID: usize = 1;
/// the most object ids one animal may have
const MOST_PARTS: usize = 64;

/// The animals of one species in a scene, and what the options have set for
/// them. The animals themselves are in the scene's own list, from `from` on.
pub struct Troupe {
    pub species: &'static Species,
    pub from: usize,
    /// how many there are, in the water or not
    pub most: usize,
    /// the `Body::id` of the first
    pub first_id: usize,
    /// the object ids each animal draws with
    pub ids: Vec<Ids>,
    /// whether the place can hold them: a walker needs a floor
    fits: bool,
    pub(crate) shown: bool,
    count: usize,
    /// next to the size the place gives them, 1 as it is
    scale: f32,
    /// how far they are from one size, 0 to 1 either way
    spread: f32,
    /// the size of one in this place
    usual: f32,
    size_at: [f32; 9],
    /// a knob each, in the order of the species'
    turns: Vec<Turn>,
    /// what each animal was last given: its size, and for each knob a number or a word
    sizes: Vec<f32>,
    given: Vec<Vec<Option<f32>>>,
    told: Vec<Vec<Option<&'static str>>>,
}

/// What a knob is turned to.
struct Turn {
    /// how far each animal is from the middle, as a share of the spread
    at: [f32; 9],
    value: Option<f32>,
    spread: f32,
    word: Option<&'static str>,
}

/// What a scene hands over for a troupe to be made.
pub struct Making<'a> {
    pub world: &'a World,
    pub walkable: bool,
    /// how large animals are in the place next to the reef
    pub scale: f32,
    pub seed: u64,
    pub first_oid: usize,
    pub first_id: usize,
    pub scattered: bool,
}

impl Troupe {
    /// Makes every animal of a kind that may be shown and puts them after
    /// those already in `animals`.
    pub fn new(kind: &Kind, m: Making, animals: &mut Vec<Box<dyn Creature>>) -> Troupe {
        let s = kind.species;
        let scene = m.world.scene;
        let usual = s.sizes.iter().find(|(k, _)| *k == scene).map_or(s.size * m.scale, |(_, size)| *size);
        let (most, parts) = (s.most.clamp(1, 9), s.parts.clamp(1, MOST_PARTS));
        let from = animals.len();
        let mut ids = Vec::with_capacity(most);
        for index in 0..most {
            ids.push(Ids::new(m.first_oid + index * parts, parts));
            let born = (kind.make)(Birth {
                index,
                id: m.first_id + index,
                dice: dice(m.seed, s.key, index),
                size: usual,
                world: m.world,
                kin: &animals[from..],
                scattered: m.scattered,
            });
            animals.push(born);
        }
        if !m.scattered && !kind.original {
            let room = &m.world.room;
            if let Some(start) = room.landmarks_of(LandmarkKind::Start(s.realm)).next() {
                let first = &mut animals[from];
                let to = match s.realm {
                    Realm::Floor => room.stand(start.at, 0.0),
                    Realm::Water => room.fit(start.at, first.radius()),
                };
                let by = to - first.pos();
                first.shove(by);
            }
        }
        let fits = s.realm != Realm::Floor || m.walkable;
        let mut troupe = Troupe {
            species: s,
            from,
            most,
            first_id: m.first_id,
            ids,
            fits,
            // in the water from the start where the scene has it until the user says otherwise
            shown: fits && s.at_home(scene),
            count: 1,
            scale: 1.0,
            spread: 0.0,
            usual,
            size_at: order(0, "size"),
            turns: (s.knobs.iter().enumerate())
                .map(|(j, k)| Turn { at: order(j + 1, k.key), value: None, spread: 0.0, word: None })
                .collect(),
            sizes: vec![usual; most],
            given: vec![vec![None; s.knobs.len()]; most],
            told: vec![vec![None; s.knobs.len()]; most],
        };
        troupe.refresh(&mut animals[from..]);
        troupe
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn spread(&self) -> f32 {
        self.spread
    }

    fn turn(&self, knob: &str) -> &Turn {
        &self.turns[self.species.knobs.iter().position(|k| k.key == knob).expect("unknown knob")]
    }

    pub fn value(&self, knob: &str) -> Option<f32> {
        self.turn(knob).value
    }

    pub fn knob_spread(&self, knob: &str) -> f32 {
        self.turn(knob).spread
    }

    /// How many object ids one of them may draw with.
    pub fn parts(&self) -> usize {
        self.species.parts.clamp(1, MOST_PARTS)
    }

    /// Where in the scene's list those in the water now are.
    pub fn active(&self) -> Range<usize> {
        self.from..self.from + if self.shown && self.fits { self.count } else { 0 }
    }

    /// Gives each animal what the options make of it, where that is not what it has.
    fn refresh(&mut self, animals: &mut [Box<dyn Creature>]) {
        for (i, a) in animals.iter_mut().take(self.most).enumerate() {
            let size = self.usual * self.scale * (1.0 + self.spread * self.size_at[i]);
            if size != self.sizes[i] {
                self.sizes[i] = size;
                a.set_size(size);
            }
            for (j, (k, turn)) in self.species.knobs.iter().zip(&self.turns).enumerate() {
                let v = match k.kind {
                    KnobKind::Amount(..) => (1.0 + turn.value.unwrap_or(0.0)) * (1.0 + turn.spread * turn.at[i]),
                    KnobKind::Level(lo, hi, usual) => {
                        clampf(turn.value.unwrap_or(usual) + turn.spread * turn.at[i], lo, hi)
                    }
                    KnobKind::Choice(words) => {
                        let word = turn.word.or(words.first().copied()).unwrap_or("");
                        if self.told[i][j] != Some(word) {
                            self.told[i][j] = Some(word);
                            a.choose(k.key, word);
                        }
                        continue;
                    }
                };
                if self.given[i][j] != Some(v) {
                    self.given[i][j] = Some(v);
                    a.set(k.key, v);
                }
            }
        }
    }
}

/// A troupe with its animals, for turning what the options turn.
pub struct TroupeMut<'a> {
    pub(crate) troupe: &'a mut Troupe,
    pub(crate) animals: &'a mut [Box<dyn Creature>],
}

impl TroupeMut<'_> {
    /// How many of them are in the water, 1 to the most there can be.
    pub fn set_count(&mut self, n: usize) -> &mut Self {
        self.troupe.count = n.clamp(1, self.troupe.most);
        self
    }

    /// How large they are next to what the place makes them, 1 as it is.
    pub fn set_scale(&mut self, k: f32) -> &mut Self {
        if self.troupe.scale == k {
            return self;
        }
        self.troupe.scale = k;
        self.refresh()
    }

    /// How far they are from one size, 0 to 1 either way.
    pub fn set_spread(&mut self, x: f32) -> &mut Self {
        if self.troupe.spread == x {
            return self;
        }
        self.troupe.spread = x;
        self.refresh()
    }

    /// An amount knob, 0 the usual, or a level knob as it is.
    pub fn set(&mut self, knob: &str, value: f32) -> &mut Self {
        self.turn(knob, |t, _| t.value = Some(value))
    }

    /// How far they are from one another in a knob.
    pub fn set_knob_spread(&mut self, knob: &str, spread: f32) -> &mut Self {
        self.turn(knob, |t, _| t.spread = spread)
    }

    /// A choice knob: one of its words, or nothing changes.
    pub fn choose(&mut self, knob: &str, word: &str) -> &mut Self {
        self.turn(knob, |t, kind| {
            if let KnobKind::Choice(words) = kind {
                t.word = words.iter().copied().find(|w| *w == word).or(t.word);
            }
        })
    }

    fn turn(&mut self, knob: &str, set: impl FnOnce(&mut Turn, KnobKind)) -> &mut Self {
        let found = self.troupe.species.knobs.iter().position(|k| k.key == knob);
        debug_assert!(found.is_some(), "{} has no knob {knob}", self.troupe.species.key);
        if let Some(j) = found {
            let turn = &mut self.troupe.turns[j];
            let was = (turn.value, turn.spread, turn.word);
            set(turn, self.troupe.species.knobs[j].kind);
            if was == (turn.value, turn.spread, turn.word) {
                return self;
            }
        }
        self.refresh()
    }

    fn refresh(&mut self) -> &mut Self {
        self.troupe.refresh(self.animals);
        self
    }
}

/// How far each of a kind is from the middle, as a share of the spread, of its
/// size (`place` 0) or of the knob at `place` - 1: the first in the middle, the
/// next two at the ends, so that three already span it, then the others in
/// pairs. The largest is never the one with the most of a knob, and the pairs
/// come in another order for each knob.
fn order(place: usize, key: &str) -> [f32; 9] {
    let pairs: [f32; 3] = [0.5, 0.75, 0.25];
    let signs = hash(key);
    let mut all = if place == 0 { [0.0, 1.0, -1.0] } else { [0.0, -1.0, 1.0] }.to_vec();
    for i in 0..3 {
        let p = pairs[(i + place) % 3];
        let s: f32 = if place == 0 || (signs >> i) & 1 == 0 { 1.0 } else { -1.0 };
        all.extend([s * p, -s * p]);
    }
    std::array::from_fn(|i| all[i])
}

/// The dice of one animal: its own whatever else is in the scene, from the
/// scene's seed, its species and which one of its kind it is.
fn dice(seed: u64, key: &str, index: usize) -> Rng {
    Rng::new(mix(seed ^ mix(hash(key).wrapping_add(index as u64))))
}

/// splitmix64's finish: inputs next to each other come out far apart, where
/// `Rng` begins alike for n and n + 1 whenever n is odd.
fn mix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_span_a_spread_and_no_two_are_alike() {
        for (place, key) in [(0, "size"), (1, "tentacles"), (2, "arms"), (3, "weight")] {
            let mut o = order(place, key).to_vec();
            assert_eq!(o[0], 0.0);
            assert_eq!((o[1].abs(), o[1] + o[2]), (1.0, 0.0), "{key}");
            o.sort_by(f32::total_cmp);
            assert_eq!(o, [-1.0, -0.75, -0.5, -0.25, 0.0, 0.25, 0.5, 0.75, 1.0], "{key}");
        }
    }

    #[test]
    fn neighbors_have_dice_of_their_own() {
        let mut firsts: Vec<u64> = (0..9).flat_map(|i| ["fish", "crab"].map(|key| dice(7, key, i).next())).collect();
        firsts.sort_unstable();
        firsts.dedup();
        assert_eq!(firsts.len(), 18);
    }
}
