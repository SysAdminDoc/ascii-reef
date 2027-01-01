//! The Windows controls use multipliers for amounts and percentages for
//! surface settings. Translate those units here, keeping one state per troupe.

use super::{ReefScene, SceneKind, ScenerySet, Start};
use crate::crab::Crab;
use crate::fish::Fish;
use crate::jellyfish::Jellyfish;
use crate::surface::SurfaceOptions;

macro_rules! group {
    ($key:literal, $count:ident, $set_count:ident, $scale:ident, $set_scale:ident, $spread:ident, $set_spread:ident) => {
        pub fn $count(&self) -> usize {
            self.troupe($key).unwrap().count()
        }

        pub fn $set_count(&mut self, n: usize) {
            self.troupe_mut($key).set_count(n);
        }

        pub fn $scale(&self) -> f32 {
            self.troupe($key).unwrap().scale()
        }

        pub fn $set_scale(&mut self, k: f32) {
            if k.is_finite() && k > 0.0 {
                self.troupe_mut($key).set_scale(k);
            }
        }

        pub fn $spread(&self) -> f32 {
            self.troupe($key).unwrap().spread()
        }

        pub fn $set_spread(&mut self, x: f32) {
            if x.is_finite() {
                self.troupe_mut($key).set_spread(x.clamp(0.0, 1.0));
            }
        }
    };
}

macro_rules! amount {
    ($knob:literal, $get:ident, $set:ident, $spread:ident, $set_spread:ident) => {
        pub fn $get(&self) -> f32 {
            1.0 + self.troupe("jelly").unwrap().value($knob).unwrap_or(0.0)
        }

        pub fn $set(&mut self, k: f32) {
            if k.is_finite() && k > 0.0 {
                self.troupe_mut("jelly").set($knob, k - 1.0);
            }
        }

        pub fn $spread(&self) -> f32 {
            self.troupe("jelly").unwrap().knob_spread($knob)
        }

        pub fn $set_spread(&mut self, x: f32) {
            if x.is_finite() {
                self.troupe_mut("jelly").set_knob_spread($knob, x.clamp(0.0, 1.0));
            }
        }
    };
}

impl ReefScene {
    pub fn of_kind_with_hidden(
        kind: SceneKind,
        cols: usize,
        rows: usize,
        cell_aspect: f32,
        seed: u64,
        hidden: ScenerySet,
    ) -> ReefScene {
        Self::build(Start { hidden, ..Start::new(kind, cols, rows, cell_aspect, seed) }, |_| {})
    }

    pub fn scattered(
        kind: SceneKind,
        cols: usize,
        rows: usize,
        cell_aspect: f32,
        seed: u64,
        setup: impl FnOnce(&mut ReefScene),
    ) -> ReefScene {
        Self::scattered_with_hidden(kind, cols, rows, cell_aspect, seed, ScenerySet::EMPTY, setup)
    }

    pub fn scattered_with_hidden(
        kind: SceneKind,
        cols: usize,
        rows: usize,
        cell_aspect: f32,
        seed: u64,
        hidden: ScenerySet,
        setup: impl FnOnce(&mut ReefScene),
    ) -> ReefScene {
        Self::build(Start { scattered: true, hidden, ..Start::new(kind, cols, rows, cell_aspect, seed) }, setup)
    }

    pub fn fish(&self) -> &Fish {
        self.first("fish").unwrap().as_any().downcast_ref().unwrap()
    }

    pub fn crab(&self) -> &Crab {
        self.first("crab").unwrap().as_any().downcast_ref().unwrap()
    }

    pub fn jellyfish(&self) -> impl Iterator<Item = &Jellyfish> {
        self.in_water("jelly").iter().map(|j| j.as_any().downcast_ref().unwrap())
    }

    group!("fish", fish_count, set_fish_count, fish_scale, set_fish_scale, fish_spread, set_fish_spread);
    group!("crab", crab_count, set_crab_count, crab_scale, set_crab_scale, crab_spread, set_crab_spread);
    group!("jelly", jelly_count, set_jelly_count, jelly_scale, set_jelly_scale, jelly_spread, set_jelly_spread);
    group!("manta", manta_count, set_manta_count, manta_scale, set_manta_scale, manta_spread, set_manta_spread);

    pub fn lowest(&self) -> f32 {
        self.troupe("fish").unwrap().value("lowest").unwrap_or(0.0)
    }

    pub fn set_lowest(&mut self, v: f32) {
        if !v.is_nan() {
            self.troupe_mut("fish").set("lowest", v.clamp(0.0, 1.0));
        }
    }

    pub fn lowest_spread(&self) -> f32 {
        self.troupe("fish").unwrap().knob_spread("lowest")
    }

    pub fn set_lowest_spread(&mut self, x: f32) {
        if x.is_finite() {
            self.troupe_mut("fish").set_knob_spread("lowest", x.clamp(0.0, 1.0));
        }
    }

    pub fn set_outlined_legs(&mut self, outlined: bool) {
        self.troupe_mut("crab").choose("outline", if outlined { "outlined" } else { "strokes" });
    }

    pub fn set_lively(&mut self, lively: bool) {
        self.troupe_mut("crab").choose("fits", if lively { "restless" } else { "still" });
    }

    pub fn show_jelly(&self) -> bool {
        self.shown("jelly")
    }

    pub fn set_show_jelly(&mut self, show: bool) {
        self.show("jelly", show);
    }

    amount!("tentacles", tentacles, set_tentacles, tentacles_spread, set_tentacles_spread);
    amount!("arms", mouth_arms, set_mouth_arms, mouth_arms_spread, set_mouth_arms_spread);
    amount!("weight", jelly_weight, set_jelly_weight, jelly_weight_spread, set_jelly_weight_spread);

    pub fn show_manta(&self) -> bool {
        self.shown("manta")
    }

    pub fn set_show_manta(&mut self, show: bool) {
        self.show("manta", show);
    }

    pub fn set_manta_pace(&mut self, pace: f32) {
        if pace.is_finite() {
            self.troupe_mut("manta").set("pace", pace.clamp(0.3, 3.0) - 1.0);
        }
    }

    pub fn set_manta_loops(&mut self, loops: f32) {
        if loops.is_finite() {
            self.troupe_mut("manta").set("loops", loops.clamp(0.0, 4.0) - 1.0);
        }
    }

    /// How far the manta rays' paces are from one another, 0 to 1 either way.
    pub fn set_manta_pace_spread(&mut self, x: f32) {
        if x.is_finite() {
            self.troupe_mut("manta").set_knob_spread("pace", x.clamp(0.0, 1.0));
        }
    }

    /// How far apart the manta rays' somersaults are, 0 to 1 either way.
    pub fn set_manta_loops_spread(&mut self, x: f32) {
        if x.is_finite() {
            self.troupe_mut("manta").set_knob_spread("loops", x.clamp(0.0, 1.0));
        }
    }

    pub fn set_manta_black(&mut self, black: bool) {
        self.troupe_mut("manta").choose("colour", if black { "black" } else { "chevron" });
    }

    pub fn set_oled_drift(&mut self, chars: f32) {
        if chars.is_finite() {
            self.set_drift(chars);
        }
    }

    pub fn set_surface_options(&mut self, opts: SurfaceOptions) {
        if self.kind != SceneKind::Surface {
            return;
        }
        opts.apply(self.place.as_mut());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reach_animals_before_they_are_shown() {
        let mut scene = ReefScene::new(60, 20, 2.0, 7);
        scene.show("fish", false);
        scene.set_fish_count(12);
        scene.set_fish_scale(1.5);
        scene.set_fish_spread(0.2);
        assert!(scene.in_water("fish").is_empty());
        scene.show("fish", true);
        let fish = scene.in_water("fish");
        assert_eq!(fish.len(), 9);
        for (f, scale) in fish.iter().zip([1.0, 1.2, 0.8, 1.1, 0.9]) {
            assert!((f.size() - 1.8 * scale).abs() < 1e-5);
        }

        scene.set_show_jelly(false);
        scene.set_jelly_count(3);
        scene.set_jelly_weight(1.5);
        scene.set_jelly_weight_spread(0.5);
        assert_eq!(scene.jellyfish().count(), 0);
        scene.set_show_jelly(true);
        assert_eq!(scene.jellyfish().map(|j| j.weight).collect::<Vec<_>>(), [1.5, 0.75, 2.25]);

        scene.show("crab", false);
        scene.set_outlined_legs(true);
        scene.set_lively(false);
        scene.show("crab", true);
        assert!(scene.crab().outlined_legs && !scene.crab().lively);
        scene.set_manta_count(9);
        scene.set_show_manta(true);
        assert_eq!(scene.in_water("manta").len(), 5);
    }
}
