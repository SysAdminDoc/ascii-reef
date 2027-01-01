//! Byte-for-byte counterpart of parity/main.swift.
//!   dump COLSxROWS ASPECT SEED T1,T2,... [SCENE [KEY=VALUE,...]]
//!   dump keys SCENE

use std::fmt::{self, Write};

use ascii_reef::core::V3;
use ascii_reef::creature::{KnobKind, Storage};
use ascii_reef::habitat::PlaceKnobKind;
use ascii_reef::troupe::CREATURES;
use ascii_reef::{ReefScene, SceneKind, Scenery, ScenerySet};

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

fn hex(v: V3) -> String {
    format!("{:x} {:x} {:x}", v.x.to_bits(), v.y.to_bits(), v.z.to_bits())
}

fn fail(text: &str) -> ! {
    eprintln!("{text}");
    std::process::exit(2);
}

fn scene_kind(name: &str) -> SceneKind {
    match name {
        "reef" => SceneKind::Reef,
        "aquarium" => SceneKind::Aquarium,
        "forest" => SceneKind::Forest,
        "surface" => SceneKind::Surface,
        _ => fail(&format!("SCENE is reef, aquarium, forest or surface, not {name}")),
    }
}

// Swift's Float and Double also accept hexadecimal significands with
// an optional binary exponent, for example 0x1.8p-1.
fn hexadecimal(text: &str) -> Option<f64> {
    let body = text.strip_prefix(['-', '+']).unwrap_or(text).strip_prefix("0x")?;
    let (digits, exponent) = body.split_once(['p', 'P']).unwrap_or((body, "0"));
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    let mut power = exponent.parse::<i32>().ok()?.saturating_sub(4 * fraction.len() as i32);
    let mut n = 0_u64;
    for digit in whole.chars().chain(fraction.chars()) {
        let d = digit.to_digit(16)?;
        if n < (1 << 56) {
            n = 16 * n + u64::from(d);
        } else {
            // Keep a sticky bit for rounding when more digits follow.
            n |= u64::from(d != 0);
            power = power.saturating_add(4);
        }
    }
    let value = if n == 0 { 0.0 } else { n as f64 * 2.0_f64.powi(power) };
    Some(if text.starts_with('-') { -value } else { value })
}

fn float(text: &str) -> Option<f32> {
    text.parse().ok().or_else(|| hexadecimal(text).map(|v| v as f32))
}

// The same fields drive the listing, validation and application. Keep the
// limits in f32, since upstream rounds a parsed Double before checking it.
enum Value {
    Flag(bool),
    Toggle(bool, &'static [&'static str]),
    Count(usize, usize),
    Number(f32, f32, f32),
    Word(&'static str, Vec<&'static str>),
    Hidden(ScenerySet),
}

impl Value {
    fn put(&mut self, text: &str) -> Option<()> {
        match self {
            Self::Flag(on) | Self::Toggle(on, _) => *on = text.parse().ok()?,
            Self::Count(n, max) => *n = text.parse().ok().filter(|i| (1..=*max).contains(i))?,
            Self::Number(x, lo, hi) => {
                let v = text.parse::<f64>().ok().or_else(|| hexadecimal(text))? as f32;
                if !(*lo..=*hi).contains(&v) {
                    return None;
                }
                *x = v;
            }
            Self::Word(word, words) => *word = words.iter().copied().find(|&w| w == text)?,
            Self::Hidden(hidden) => {
                *hidden = ScenerySet::EMPTY;
                for word in text.split('+').filter(|w| !w.is_empty()) {
                    hidden.insert(Scenery::from_name(word)?);
                }
            }
        }
        Some(())
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Flag(on) | Self::Toggle(on, _) => write!(f, "{on}"),
            Self::Count(n, _) => write!(f, "{n}"),
            Self::Number(x, ..) => write!(f, "{x:?}"),
            Self::Word(w, _) => f.write_str(w),
            Self::Hidden(set) => {
                let mut names: Vec<_> =
                    Scenery::ALL.into_iter().filter(|&s| set.contains(s)).map(Scenery::name).collect();
                names.sort_unstable();
                write!(f, "{names:?}")
            }
        }
    }
}

struct Field {
    key: String,
    species: Option<&'static str>,
    knob: &'static str,
    value: Value,
}

impl Field {
    fn apply(&self, scene: &mut ReefScene) {
        let knob = self.knob;
        let Some(key) = self.species else {
            match self.value {
                Value::Number(x, ..) => scene.set(knob, x),
                Value::Word(w, _) => scene.choose(knob, w),
                _ => (),
            }
            return;
        };
        match self.value {
            Value::Flag(on) => scene.show(key, on),
            Value::Toggle(on, words) => {
                scene.troupe_mut(key).choose(knob, words[usize::from(on)]);
            }
            Value::Count(n, _) => {
                scene.troupe_mut(key).set_count(n);
            }
            Value::Number(x, ..) => {
                let mut troupe = scene.troupe_mut(key);
                match knob {
                    "size" => troupe.set_scale(1.0 + x),
                    "spread" => troupe.set_spread(x),
                    _ if self.key.ends_with("Spread") => troupe.set_knob_spread(knob, x),
                    _ => troupe.set(knob, x),
                };
            }
            Value::Word(w, _) => {
                scene.troupe_mut(key).choose(knob, w);
            }
            Value::Hidden(_) => (),
        }
    }
}

fn fields(kind: SceneKind) -> Vec<Field> {
    use Value::*;
    let mut fields = Vec::new();
    // The three original species' settings precede scenery. Species added
    // later follow it, then the selected place supplies its own fields.
    for original in [true, false] {
        if !original {
            fields.push(Field { key: "hidden".into(), species: None, knob: "", value: Hidden(ScenerySet::EMPTY) });
        }
        for entry in CREATURES.iter().filter(|e| e.original == original) {
            let species = entry.species;
            let key = species.key;
            let crowd = species.crowd(kind);
            let mut add = |key_name, knob, value| fields.push(Field { key: key_name, species: Some(key), knob, value });
            add(key.into(), "", Flag(species.at_home(kind)));
            add(format!("{key}Count"), "count", Count(crowd.count, species.most));
            add(format!("{key}Size"), "size", Number(0.0, -0.95, 2.0));
            add(format!("{key}Spread"), "spread", Number(crowd.spread, 0.0, 0.5));
            for knob in species.knobs {
                let k = knob.key;
                let stem = match knob.storage {
                    Storage::Tool => continue,
                    Storage::Key(stored) | Storage::Flag(stored) => stored.to_owned(),
                    Storage::Prefixed => format!("{key}{}{}", k[..1].to_ascii_uppercase(), &k[1..]),
                };
                let (lo, hi, usual) = match knob.kind {
                    KnobKind::Amount(lo, hi) => (lo, hi, 0.0),
                    KnobKind::Level(lo, hi, usual) => (lo, hi, usual),
                    KnobKind::Choice(words) => {
                        let value = if matches!(knob.storage, Storage::Flag(_)) && words.len() == 2 {
                            Toggle(false, words)
                        } else {
                            Word(words[0], words.to_vec())
                        };
                        add(stem, k, value);
                        continue;
                    }
                };
                add(stem.clone(), k, Number(usual, lo, hi));
                add(format!("{stem}Spread"), k, Number(0.0, 0.0, 0.5));
            }
        }
    }
    for knob in kind.place().knobs {
        let value = match knob.kind {
            PlaceKnobKind::Number { range: (lo, hi), usual, .. } => Number(usual, lo, hi),
            PlaceKnobKind::Choice(words) => Word(words[0].0, words.iter().map(|w| w.0).collect()),
        };
        fields.push(Field { key: knob.key.into(), species: None, knob: knob.key, value });
    }
    fields
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|s| s == "keys") {
        if args.len() != 2 {
            fail("usage: reef-dump keys SCENE");
        }
        // Swift uses the platform's text mode only for the key listing.
        let end = if cfg!(windows) { "\r\n" } else { "\n" };
        for f in fields(scene_kind(&args[1])) {
            print!("{} = {}{end}", f.key, f.value);
        }
        return;
    }
    if args.len() < 4 {
        fail("usage: reef-dump COLSxROWS ASPECT SEED T1,T2,... [SCENE [KEY=VALUE,...]]");
    }
    let size: Vec<_> = args[0].split('x').filter_map(|n| n.parse::<isize>().ok()).collect();
    let seed = args[2].parse::<u64>().ok().or_else(|| (args[2].parse::<i64>() == Ok(0)).then_some(0));
    let ([cols, rows], Some(aspect), Some(seed)) = (size.as_slice(), float(&args[1]), seed) else {
        fail("bad COLSxROWS, ASPECT or SEED");
    };
    let mut times: Vec<f32> = args[3]
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| float(s).filter(|&x| x != f32::INFINITY).unwrap_or_else(|| fail(&format!("bad time {s}"))))
        .collect();
    times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let name = args.get(4).map_or("reef", String::as_str);
    let kind = scene_kind(name);
    let mut options = fields(kind);
    for pair in args.get(5).into_iter().flat_map(|s| s.split(',')).filter(|s| !s.is_empty()) {
        let Some((key, text)) = pair.split_once('=') else { fail(&format!("options are KEY=VALUE, not {pair}")) };
        let Some(f) = options.iter_mut().find(|f| f.key == key) else {
            fail(&format!("the {name} has no option {key}"))
        };
        if f.value.put(text).is_none() {
            fail(&format!("{key} doesn't take {text}"));
        }
    }

    // Only hidden scenery affects construction. The Swift driver sets the
    // place knobs, then the troupes, after the 90 settling ticks.
    let hidden = options
        .iter()
        .find_map(|f| match f.value {
            Value::Hidden(h) => Some(h),
            _ => None,
        })
        .unwrap_or_default();
    let mut scene =
        ReefScene::of_kind_with_hidden(kind, (*cols).max(0) as usize, (*rows).max(0) as usize, aspect, seed, hidden);
    for f in options.iter().filter(|f| f.species.is_none()).chain(options.iter().filter(|f| f.species.is_some())) {
        f.apply(&mut scene);
    }
    scene.show_hud = false;

    let mut out = format!("grid {}x{} seed {seed} scene {name}\n", scene.cols, scene.rows);
    let mut now = 0.0_f32;
    for (i, t) in times.into_iter().enumerate() {
        while now < t {
            scene.advance(1.0 / 30.0);
            now += 1.0 / 30.0;
            scene.render();
        }
        scene.render();
        writeln!(out, "frame {i} time {:x} silt {}", scene.time.to_bits(), scene.silt().0).unwrap();
        for kind in &CREATURES {
            let key = kind.species.key;
            for (index, a) in scene.in_water(key).iter().enumerate() {
                writeln!(out, "{key} {index} {} vel {}", hex(a.pos()), hex(a.vel())).unwrap();
            }
        }
        writeln!(
            out,
            "chars {} cells {:x} glow {:x} backdrop {:x}",
            scene.char_count,
            fnv(&scene.cells),
            fnv(&scene.glow),
            fnv(&scene.backdrop)
        )
        .unwrap();
        out.push_str(&scene.text());
    }
    print!("{out}");
}
