//! Prints frames of the scene as text plus exact state, in the same format as
//! parity/main.swift, so the port can be compared with the Swift original.
//!
//!   cargo run --release --example dump -- 190x62 2 7 1,5,14.5 [LOWEST [FLAGS]]
//!
//! FLAGS is a comma list of `aquarium`, `nofish`, `nocrab`, `outlined`,
//! `strokes`, `count=N`, `fishsize=X`, `spread=X` and `crabsize=X` (sizes as
//! upstream's options: 0 is the size the scene gives).

use ascii_reef::{ReefScene, SceneKind};

fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        eprintln!("usage: dump COLSxROWS ASPECT SEED T1,T2,... [LOWEST [FLAGS]]");
        std::process::exit(2);
    }
    let (cols, rows) = args[0].split_once('x').expect("COLSxROWS");
    let cols: usize = cols.parse().unwrap();
    let rows: usize = rows.parse().unwrap();
    let aspect: f32 = args[1].parse().unwrap();
    let seed: u64 = args[2].parse().unwrap();
    let mut times: Vec<f32> = args[3].split(',').map(|t| t.parse().unwrap()).collect();
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let flags: Vec<&str> = args.get(5).map(|f| f.split(',').collect()).unwrap_or_default();
    let kind = if flags.contains(&"aquarium") { SceneKind::Aquarium } else { SceneKind::Reef };
    let mut scene = ReefScene::of_kind(kind, cols, rows, aspect, seed);
    if let Some(lowest) = args.get(4) {
        match lowest.parse::<f32>() {
            Ok(v) if (0.0..=1.0).contains(&v) => scene.set_lowest(v),
            _ => {
                eprintln!("LOWEST is a number from 0 to 1, not {lowest}");
                std::process::exit(2);
            }
        }
    }
    for flag in flags {
        let (name, value) = match flag.split_once('=') {
            Some((name, v)) => (name, v.parse::<f32>().ok()),
            None => (flag, None),
        };
        match (name, value) {
            ("aquarium", None) => {}
            ("nofish", None) => scene.show_fish = false,
            ("nocrab", None) => scene.show_crab = false,
            ("outlined", None) => scene.crab.outlined_legs = true,
            ("strokes", None) => scene.crab.outlined_legs = false,
            ("count", Some(v)) => scene.set_fish_count(v as usize),
            ("fishsize", Some(v)) => scene.set_fish_scale(1.0 + v),
            ("spread", Some(v)) => scene.set_fish_spread(v),
            ("crabsize", Some(v)) => scene.set_crab_scale(1.0 + v),
            _ => {
                eprintln!(
                    "FLAGS takes aquarium, nofish, nocrab, outlined, strokes, count=, fishsize=, spread= and crabsize=, not {flag}"
                );
                std::process::exit(2);
            }
        }
    }
    println!("grid {}x{} seed {}", scene.cols, scene.rows, seed);
    let mut now: f32 = 0.0;
    for (i, t) in times.into_iter().enumerate() {
        while now < t {
            scene.advance(1.0 / 30.0);
            now += 1.0 / 30.0;
            scene.render();
        }
        scene.render();
        println!("frame {} time {:x}", i, scene.time.to_bits());
        for f in &scene.school[..scene.fish_count()] {
            println!(
                "fish {:x} {:x} {:x} yaw {:x} speed {:x} hz {:x}",
                f.pos.x.to_bits(),
                f.pos.y.to_bits(),
                f.pos.z.to_bits(),
                f.yaw.to_bits(),
                f.speed.to_bits(),
                f.hz.to_bits()
            );
        }
        let c = &scene.crab;
        println!(
            "crab {:x} {:x} {:x} yaw {:x} rear {:x}",
            c.pos.x.to_bits(),
            c.pos.y.to_bits(),
            c.pos.z.to_bits(),
            c.yaw.to_bits(),
            c.rear.to_bits()
        );
        println!("chars {} cells {:x} glow {:x}", scene.char_count, fnv(&scene.cells), fnv(&scene.glow));
        print!("{}", scene.text());
    }
}
