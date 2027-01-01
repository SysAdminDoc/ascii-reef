//! Renders frames of the scene off screen: a PNG to look at, or plain text.
//! Windows version of Tools/render.
//!
//!   reef-render [--size 1512x982] [--scale 2] [--times 5,12,30] [--seed 7]
//!               [--out frame.png] [--text] [--no-hud] [--debug] [--warp]
//!               [--theme reef|green|amber|white] [--char-size 50..200] [--shift]
//!               [--lowest 0..1] [--no-fish] [--no-crab] [--no-jelly]
//!               [--outlined | --strokes] [--still]
//!               [--fish 1..9] [--fish-size -0.95..2] [--spread 0..0.5]
//!               [--crabs 1..9] [--crab-size -0.95..2] [--crab-spread 0..0.5]
//!               [--jellies 1..9] [--jelly-size -0.95..2] [--jelly-spread 0..0.5]
//!               [--tentacles -0.9..3] [--arms -0.9..2] [--weight -0.8..1]
//!               [--hide anemone,fans,stones,grass,clam,kelp]
//!               [--mantas 1..9] [--scene reef|aquarium|forest|surface]
//!   reef-render --size 1920x1080 --scale 1 --video 2,30,30 | ffmpeg -f rawvideo -pix_fmt bgra ...
//!
//! The sizes are next to the scene's own, as in the saver's options: 0 is as
//! it is, 0.5 half as big again. `--spread` sets the school's sizes apart (and
//! the other spreads that have no flag of their own).
//!
//! `--shift` moves each PNG or video frame the cells the saver would have
//! moved it by then, to spare OLED panels, on a run that starts in the
//! middle (none in the first two minutes). `--text` never moves.

use std::io::Write;
use std::process::exit;
use std::time::Instant;

use ascii_reef::core::{length, PI};
use ascii_reef::gpu::{burn_in_shift, Gpu, Grid, Offscreen, Theme, SHIFT_EVERY};
use ascii_reef::{ReefScene, SceneKind, Scenery, ScenerySet, SurfaceOptions, SurfaceStyle};

fn fail(msg: &str) -> ! {
    eprintln!("{msg}");
    exit(1)
}

fn write_png(path: &str, w: u32, h: u32, bgra: &[u8]) -> std::io::Result<()> {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for p in bgra.chunks_exact(4) {
        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
    }
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut wr = enc.write_header().map_err(std::io::Error::other)?;
    wr.write_image_data(&rgb).map_err(std::io::Error::other)?;
    wr.finish().map_err(std::io::Error::other)
}

fn main() {
    let mut width = 1512u32;
    let mut height = 982u32;
    let mut scale = 2.0f64;
    let mut times: Vec<f32> = vec![8.0];
    let mut seed = 7u64;
    let mut out = String::from("frame.png");
    let mut as_text = false;
    let mut hud = true;
    let mut debug = false;
    let mut warp = false;
    let mut video: Option<(f64, f64, f64)> = None;
    let mut theme = Theme::Reef;
    let mut char_size = 100u32;
    let mut shift = false;
    let mut lowest = 0.0f32;
    let mut fish = true;
    let mut crab = true;
    let mut jelly = true;
    let mut manta: Option<bool> = None;
    let mut outlined = false;
    let mut lively = true;
    let mut count = 1usize;
    let mut fish_size = 0.0f32;
    let mut spread = 0.0f32;
    let mut crabs = 1usize;
    let mut crab_size = 0.0f32;
    let mut crab_spread = 0.0f32;
    let mut jellies = 1usize;
    let mut jelly_size = 0.0f32;
    let mut jelly_spread = 0.0f32;
    let mut tentacles = 0.0f32;
    let mut mouth_arms = 0.0f32;
    let mut weight = 0.0f32;
    let mut mantas = 3usize;
    let mut manta_size = 0.0f32;
    let mut manta_spread = 0.25f32;
    let mut manta_pace = 0.0f32;
    let mut manta_loops = 0.0f32;
    let mut manta_black = true;
    let mut oled_drift = 0.0f32;
    let mut surface_opts = SurfaceOptions::default();
    let mut hidden = ScenerySet::EMPTY;
    let mut kind = SceneKind::Reef;

    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().unwrap_or_default();
        match a.as_str() {
            "--size" => {
                let v = value();
                let p: Vec<u32> = v.split('x').filter_map(|s| s.parse().ok()).collect();
                if p.len() == 2 {
                    width = p[0];
                    height = p[1];
                }
            }
            "--scale" => scale = value().parse().unwrap_or(2.0),
            "--times" => times = value().split(',').filter_map(|s| s.parse().ok()).collect(),
            "--seed" => seed = value().parse().unwrap_or(7),
            "--out" => out = value(),
            "--text" => as_text = true,
            "--no-hud" => hud = false,
            "--debug" => debug = true,
            "--warp" => warp = true,
            "--theme" => {
                let v = value();
                theme = Theme::from_name(&v).unwrap_or_else(|| {
                    eprintln!("unknown theme {v} (reef, green, amber or white)");
                    exit(2);
                });
            }
            "--char-size" => {
                let v = value();
                char_size = v.parse().ok().filter(|n| (50..=200).contains(n)).unwrap_or_else(|| {
                    eprintln!("--char-size takes a whole percent from 50 to 200, not {v}");
                    exit(2);
                });
            }
            "--video" => {
                // start,duration,fps: raw BGRA frames on standard output, for ffmpeg
                let p: Vec<f64> = value().split(',').filter_map(|s| s.parse().ok()).collect();
                if p.len() == 3 {
                    video = Some((p[0], p[1], p[2]));
                }
            }
            "--scene" => {
                let v = value();
                kind = match v.as_str() {
                    "reef" => SceneKind::Reef,
                    "aquarium" => SceneKind::Aquarium,
                    "forest" => SceneKind::Forest,
                    "surface" => SceneKind::Surface,
                    _ => {
                        eprintln!("--scene takes reef, aquarium, forest or surface, not {v}");
                        exit(2);
                    }
                };
            }
            "--shift" => shift = true,
            "--no-fish" => fish = false,
            "--no-crab" => crab = false,
            "--no-jelly" => jelly = false,
            "--manta" => manta = Some(true),
            "--no-manta" => manta = Some(false),
            "--outlined" => outlined = true,
            "--strokes" => outlined = false,
            "--still" => lively = false,
            "--fish" | "--crabs" | "--jellies" | "--mantas" => {
                let v = value();
                let n = v.parse().ok().filter(|n| (1..=9).contains(n)).unwrap_or_else(|| {
                    eprintln!("{a} takes a count from 1 to 9, not {v}");
                    exit(2);
                });
                match a.as_str() {
                    "--fish" => count = n,
                    "--crabs" => crabs = n,
                    "--jellies" => jellies = n,
                    _ => {
                        mantas = n;
                        manta = Some(true);
                    }
                }
            }
            "--manta-colour" | "--manta-color" => {
                let v = value();
                manta_black = match v.as_str() {
                    "black" => true,
                    "chevron" => false,
                    _ => {
                        eprintln!("{a} takes black or chevron, not {v}");
                        exit(2);
                    }
                };
            }
            "--surface-style" => {
                let v = value();
                surface_opts.style = SurfaceStyle::from_name(&v).unwrap_or_else(|| {
                    eprintln!("--surface-style takes halftones, outlines, crests or whitecaps, not {v}");
                    exit(2);
                });
            }
            "--tilt" | "--sunside" | "--sunahead" | "--waves" | "--hue" | "--vivid" | "--bright" | "--oled-drift"
            | "--manta-size" | "--manta-spread" | "--manta-pace" | "--manta-loops" => {
                let v = value();
                let x: f32 = v.parse().unwrap_or_else(|_| {
                    eprintln!("{a} takes a number, not {v}");
                    exit(2);
                });
                match a.as_str() {
                    "--tilt" => surface_opts.tilt_deg = x.clamp(0.0, 55.0),
                    "--sunside" => surface_opts.sunside_deg = x.clamp(-95.0, 95.0),
                    "--sunahead" => surface_opts.sunahead_deg = x.clamp(-95.0, 95.0),
                    "--waves" => surface_opts.waves_pct = x.clamp(-100.0, 200.0),
                    "--hue" => surface_opts.hue_deg = x.clamp(-70.0, 50.0),
                    "--vivid" => surface_opts.vivid_pct = x.clamp(-100.0, 50.0),
                    "--bright" => surface_opts.bright_pct = x.clamp(-80.0, 30.0),
                    "--oled-drift" => oled_drift = x.clamp(0.0, 10.0),
                    "--manta-size" => manta_size = x.clamp(-0.95, 2.0),
                    "--manta-spread" => manta_spread = x.clamp(0.0, 0.5),
                    "--manta-pace" => manta_pace = x.clamp(-0.5, 1.0),
                    _ => manta_loops = x.clamp(-1.0, 2.0),
                }
            }
            "--fish-size" | "--crab-size" | "--jelly-size" | "--spread" | "--crab-spread" | "--jelly-spread"
            | "--tentacles" | "--arms" | "--weight" => {
                let v = value();
                let (lo, hi) = match a.as_str() {
                    "--spread" | "--crab-spread" | "--jelly-spread" => (0.0, 0.5),
                    "--tentacles" => (-0.9, 3.0),
                    "--arms" => (-0.9, 2.0),
                    "--weight" => (-0.8, 1.0),
                    _ => (-0.95, 2.0),
                };
                let x = v.parse().ok().filter(|n: &f32| (lo..=hi).contains(n)).unwrap_or_else(|| {
                    eprintln!("{a} takes a number from {lo} to {hi}, not {v}");
                    exit(2);
                });
                match a.as_str() {
                    "--fish-size" => fish_size = x,
                    "--crab-size" => crab_size = x,
                    "--jelly-size" => jelly_size = x,
                    "--crab-spread" => crab_spread = x,
                    "--jelly-spread" => jelly_spread = x,
                    "--tentacles" => tentacles = x,
                    "--arms" => mouth_arms = x,
                    "--weight" => weight = x,
                    _ => spread = x,
                }
            }
            "--hide" => {
                let v = value();
                for name in v.split(',').filter(|s| !s.is_empty()) {
                    let s = Scenery::from_name(name).unwrap_or_else(|| {
                        eprintln!("unknown scenery {name} (anemone, fans, stones, grass, clam or kelp)");
                        exit(2);
                    });
                    hidden.insert(s);
                }
            }
            "--lowest" => {
                let v = value();
                lowest = v.parse().ok().filter(|n: &f32| (0.0..=1.0).contains(n)).unwrap_or_else(|| {
                    eprintln!("--lowest takes a number from 0 (down to the sand) to 1 (the top), not {v}");
                    exit(2);
                });
            }
            "--version" => {
                println!("reef-render {}", ascii_reef::VERSION);
                return;
            }
            _ => {
                eprintln!("unknown option {a}");
                exit(2);
            }
        }
    }

    let gpu = Gpu::new(warp).unwrap_or_else(|e| fail(&format!("no Direct3D 11 device: {e}")));
    let pw = (width as f64 * scale) as u32;
    let ph = (height as f64 * scale) as u32;
    let mut grid = Grid::new();
    grid.layout(&gpu, pw, ph, scale, char_size as f64 / 100.0).unwrap_or_else(|e| fail(&format!("layout failed: {e}")));
    let mut scene = ReefScene::of_kind_with_hidden(kind, grid.cols, grid.rows, grid.cell_aspect(), seed, hidden);
    scene.show_hud = hud;
    scene.set_lowest(lowest);
    scene.show("fish", fish);
    scene.show("crab", crab);
    scene.set_outlined_legs(outlined);
    scene.set_lively(lively);
    scene.set_fish_count(count);
    scene.set_fish_scale(1.0 + fish_size);
    scene.set_fish_spread(spread);
    scene.set_lowest_spread(spread);
    scene.set_crab_count(crabs);
    scene.set_crab_scale(1.0 + crab_size);
    scene.set_crab_spread(crab_spread);
    scene.set_show_jelly(jelly);
    scene.set_jelly_count(jellies);
    scene.set_jelly_scale(1.0 + jelly_size);
    scene.set_jelly_spread(jelly_spread);
    scene.set_tentacles(1.0 + tentacles);
    scene.set_tentacles_spread(spread);
    scene.set_mouth_arms(1.0 + mouth_arms);
    scene.set_mouth_arms_spread(spread);
    scene.set_jelly_weight(1.0 + weight);
    scene.set_jelly_weight_spread(spread);
    let show_manta = manta.unwrap_or(kind == SceneKind::Surface);
    scene.set_show_manta(show_manta);
    scene.set_manta_count(mantas);
    scene.set_manta_scale(1.0 + manta_size);
    scene.set_manta_spread(manta_spread);
    scene.set_manta_pace(1.0 + manta_pace);
    scene.set_manta_loops(1.0 + manta_loops);
    scene.set_manta_black(manta_black);
    scene.set_oled_drift(oled_drift);
    scene.set_surface_options(surface_opts);
    eprintln!(
        "grid {}x{}, cell {}x{} px, font {}, {} ({})",
        grid.cols, grid.rows, grid.cell_w, grid.cell_h, grid.font, gpu.adapter, gpu.kind
    );
    let target = Offscreen::new(&gpu, pw, ph).unwrap_or_else(|e| fail(&format!("no render target: {e}")));

    if let Some((start, length, fps)) = video {
        let step = (1.0 / fps) as f32;
        let mut t = 0.0;
        while t < start {
            scene.advance(step);
            t += 1.0 / fps;
        }
        let stdout = std::io::stdout();
        let mut out = stdout.lock();
        for _ in 0..(length * fps).round() as usize {
            scene.advance(step);
            t += 1.0 / fps;
            if shift {
                grid.shift = burn_in_shift(t, SHIFT_EVERY, 0);
            }
            scene.render();
            if !grid.draw(&gpu, &scene, theme, target.rtv()) {
                fail("draw failed");
            }
            let pixels = target.read(&gpu).unwrap_or_else(|e| fail(&format!("readback failed: {e}")));
            if out.write_all(&pixels).is_err() {
                // the reader went away (ffmpeg finished or was stopped)
                exit(0);
            }
        }
        let _ = out.flush();
        return;
    }

    let mut sorted = times.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mut now = 0.0f32;
    let mut spent = 0.0f64;
    let mut frames = 0usize;
    for (index, &t) in sorted.iter().enumerate() {
        while now < t {
            scene.advance(1.0 / 30.0);
            now += 1.0 / 30.0;
            // render every frame too, to time the whole path
            let t0 = Instant::now();
            scene.render();
            spent += t0.elapsed().as_secs_f64();
            frames += 1;
        }
        scene.render();
        if debug {
            let f = scene.fish();
            eprintln!(
                "t={:.1} {} pos=({:.2}, {:.2}, {:.2}) yaw={:.0}° pitch={:.0}° speed={:.2}",
                t,
                f.leg_name(),
                f.pos.x,
                f.pos.y,
                f.pos.z,
                f.yaw * 180.0 / PI,
                f.pitch * 180.0 / PI,
                f.speed
            );
            let c = scene.crab();
            eprintln!(
                "       crab=({:.2}, {:.2}, {:.2}) yaw={:.0}° rear={:.2}",
                c.pos.x,
                c.pos.y,
                c.pos.z,
                c.yaw * 180.0 / PI,
                c.rear
            );
            if scene.show_jelly() {
                for (i, j) in scene.jellyfish().enumerate() {
                    eprintln!(
                        "       jelly {i}=({:.2}, {:.2}, {:.2}) speed={:.3} up={:.2} in={:.2} {:.2} Hz {}",
                        j.pos.x,
                        j.pos.y,
                        j.pos.z,
                        length(j.vel),
                        j.axis.y,
                        j.pulled_in(),
                        j.beat_hz(),
                        j.mood()
                    );
                }
            }
        }
        if as_text {
            println!("{}", scene.text());
            continue;
        }
        if shift {
            grid.shift = burn_in_shift(t as f64, SHIFT_EVERY, 0);
        }
        if !grid.draw(&gpu, &scene, theme, target.rtv()) {
            fail("draw failed");
        }
        let pixels = target.read(&gpu).unwrap_or_else(|e| fail(&format!("readback failed: {e}")));
        let path = if sorted.len() > 1 {
            let p = std::path::Path::new(&out);
            let stem = p.with_extension("");
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("png");
            format!("{}_{}.{}", stem.display(), index, ext)
        } else {
            out.clone()
        };
        write_png(&path, pw, ph, &pixels).unwrap_or_else(|e| fail(&format!("could not write {path}: {e}")));
        if shift {
            eprintln!("wrote {path} (t={t}, moved {:?} cells)", grid.shift);
        } else {
            eprintln!("wrote {path} (t={t})");
        }
    }
    if frames > 0 {
        eprintln!("scene: {:.2} ms per frame", spent / frames as f64 * 1000.0);
    }
}
