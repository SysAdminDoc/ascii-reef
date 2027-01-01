//! The live scene in the Settings window: a child window that draws the reef
//! the way the screen saver would on the monitor the window is on, with the
//! settings as they are at that moment.

use std::time::{Duration, Instant};

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use ascii_reef::gpu::{grid_size, Gpu, Grid, WindowTarget};
use ascii_reef::{ReefScene, SceneKind};

use crate::clock::TimeFormat;
use crate::log;
use crate::saver::{move_scene, random_seed, FpsMeter, Pacer};
use crate::settings::{frame_rate_from, Settings};
use crate::wallpaper;

const CLASS: PCWSTR = w!("AsciiReefSettingsScene");

/// The monitor the picture stands for: its size in pixels and its display
/// scale (1.0 at 96 dpi).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub w: u32,
    pub h: u32,
    pub scale: f64,
}

/// The monitor's grid at character size `size`, drawn for a box `pw` by `ph`
/// pixels: its columns and rows, and the cell width to draw them at. The
/// frame comes out up to twice the box's size, and scaling it down to the
/// box smooths the small characters. Cells are never under two pixels wide,
/// though, so a big grid in a small box can come out bigger than that.
pub fn picture(m: Monitor, size: f64, pw: u32, ph: u32) -> (usize, usize, u32) {
    let (cols, rows, _) = grid_size(m.w, m.h, m.scale, size);
    let cw = (2 * pw as usize / cols.max(1)).min(ph as usize / rows.max(1)).max(2);
    (cols, rows, cw as u32)
}

pub struct Preview {
    hwnd: HWND,
    place: RECT,
    gpu: Option<Gpu>,
    target: Option<WindowTarget>,
    grid: Grid,
    scene: Option<ReefScene>,
    pacer: Option<Pacer>,
    /// the frame rate last logged
    fps: u32,
    /// the frame rate it really gets, for the status line
    meter: FpsMeter,
    clock: Option<(String, Instant)>,
    seeds: u64,
    frames: u64,
    /// why it rests, while it does
    resting: Option<&'static str>,
    /// whether other windows hid it at the last look, and when that was
    covered: Option<(Instant, bool)>,
    /// draws that failed in a row, and when to try again
    failures: u32,
    retry_at: Option<Instant>,
}

/// How often a scene that's showing looks at whether other windows cover
/// it.
const COVER_CHECK: Duration = Duration::from_millis(250);

/// How long to wait before trying again after `failures` failed draws in a
/// row: a second, doubling up to half a minute.
fn retry_after(failures: u32) -> Duration {
    Duration::from_secs(1u64 << failures.saturating_sub(1).min(5)).min(Duration::from_secs(30))
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // the mouse and the wheel go to the Settings window under it
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        // the swap chain covers it all
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

impl Preview {
    /// The child window, at `place` (client pixels of `parent`). Nothing
    /// draws until the first `tick`.
    pub fn new(parent: HWND, place: RECT) -> Result<Preview> {
        let hinst = unsafe { GetModuleHandleW(None)? };
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: hinst.into(),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
            lpszClassName: CLASS,
            ..Default::default()
        };
        // fails harmlessly when a window before this one registered it
        unsafe { RegisterClassExW(&wc) };
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS,
                // what screen readers call it
                w!("Scene preview"),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                place.left,
                place.top,
                place.right - place.left,
                place.bottom - place.top,
                Some(parent),
                None,
                Some(hinst.into()),
                None,
            )?
        };
        Ok(Preview {
            hwnd,
            place,
            gpu: None,
            target: None,
            grid: Grid::new(),
            scene: None,
            pacer: None,
            fps: 0,
            meter: FpsMeter::default(),
            clock: None,
            seeds: 0,
            frames: 0,
            resting: None,
            covered: None,
            failures: 0,
            retry_at: None,
        })
    }

    /// A frame of the scene `kind` names if one is due, at `place` for
    /// monitor `m`. Returns when the next one is due (or the next try after a
    /// failed draw), or None while the Settings window is minimized or hidden
    /// (`shown` false). While other windows hide the scene it rests too, and
    /// returns when to look again.
    pub fn tick(
        &mut self,
        s: &Settings,
        kind: SceneKind,
        place: RECT,
        m: Monitor,
        shown: bool,
        now: Instant,
    ) -> Option<Instant> {
        let rest = if !shown {
            Some("minimized or hidden")
        } else if self.covered(now) {
            Some("covered")
        } else {
            None
        };
        if let Some(why) = rest {
            if self.resting != Some(why) {
                self.resting = Some(why);
                self.pacer = None;
                self.meter.clear();
                log::info(format!("settings preview: resting after {} frames while the window is {why}", self.frames));
            }
            // nothing says when other windows move off it, so it looks again
            return shown.then_some(now + COVER_CHECK);
        }
        if self.resting.take().is_some() {
            log::info(format!("settings preview: drawing again after {} frames", self.frames));
        }
        let fps = frame_rate_from(s.frame_rate);
        if self.fps != fps {
            log::info(format!("settings preview: {fps} frames per second"));
            self.fps = fps;
            self.meter.clear();
        }
        // after a failed draw, not before its time is up (a message wakes the loop sooner)
        if let Some(at) = self.retry_at {
            if now < at {
                return Some(at);
            }
            self.retry_at = None;
        }
        let pacer = match &mut self.pacer {
            Some(p) if p.fps == fps => {
                if now < p.next() {
                    return Some(p.next());
                }
                p
            }
            // a new rate, or back from a rest: a frame straight away
            _ => self.pacer.insert(Pacer::new(fps, now)),
        };
        let (step, slots) = (pacer.step(), pacer.frame(now));
        let next = pacer.next();
        match self.draw(s, kind, place, m, step, slots) {
            Ok(true) => {
                if self.failures > 0 {
                    self.failures = 0;
                    log::info("settings preview: drawing again");
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_SHOWNA);
                    }
                }
                Some(next)
            }
            Ok(false) => {
                log::warn("settings preview: the GPU was removed or reset; starting it again");
                self.drop_gpu();
                Some(next)
            }
            Err(e) => {
                // hidden meanwhile, and tried again from scratch a little later,
                // as a driver update or a lost device may well pass
                self.failures = self.failures.saturating_add(1);
                let wait = retry_after(self.failures);
                log::error(format!("settings preview: cannot draw: {e}; trying again in {} s", wait.as_secs()));
                self.drop_gpu();
                self.pacer = None;
                self.meter.clear();
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.retry_at = Some(now + wait);
                self.retry_at
            }
        }
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Drops the scene, so the next frame draws a new one from a new seed.
    pub fn start_over(&mut self) {
        self.scene = None;
    }

    /// Whether the windows above Settings hide nearly all of the scene, as
    /// the wallpaper counts a covered monitor, or Settings is on another
    /// virtual desktop. Looked at once every `COVER_CHECK` at most.
    fn covered(&mut self, now: Instant) -> bool {
        if let Some((at, covered)) = self.covered {
            if now.saturating_duration_since(at) < COVER_CHECK {
                return covered;
            }
        }
        let mut r = RECT::default();
        let covered = unsafe {
            let root = GetAncestor(self.hwnd, GA_ROOT);
            !root.is_invalid()
                && GetWindowRect(self.hwnd, &mut r).is_ok()
                && (wallpaper::cloaked(root) || wallpaper::hidden_share(root, &r) >= wallpaper::COVERED_SHARE)
        };
        self.covered = Some((now, covered));
        covered
    }

    fn drop_gpu(&mut self) {
        self.target = None;
        self.grid = Grid::new();
        self.gpu = None;
    }
}

impl Drop for Preview {
    /// The child window goes with the scene, when a bigger text size leaves
    /// Settings no room for it. At the close it's gone with its parent.
    fn drop(&mut self) {
        self.drop_gpu();
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

impl Preview {
    /// The time for the clock, read once a second.
    fn clock_text(&mut self, s: &Settings, now: Instant) -> Option<String> {
        if !s.clock {
            self.clock = None;
            return None;
        }
        if self.clock.as_ref().is_none_or(|(_, at)| now.duration_since(*at) >= Duration::from_secs(1)) {
            self.clock = Some((TimeFormat::load().now(), now));
        }
        self.clock.as_ref().map(|(t, _)| t.clone())
    }

    /// False when the device went away.
    fn draw(&mut self, s: &Settings, kind: SceneKind, place: RECT, m: Monitor, step: f32, slots: u32) -> Result<bool> {
        if place != self.place {
            self.place = place;
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    None,
                    place.left,
                    place.top,
                    place.right - place.left,
                    place.bottom - place.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )?;
            }
        }
        let (pw, ph) = ((place.right - place.left).max(1) as u32, (place.bottom - place.top).max(1) as u32);
        let (cols, rows, cw) = picture(m, s.char_size as f64 / 100.0, pw, ph);
        let clock = self.clock_text(s, Instant::now());
        if self.gpu.is_none() {
            self.gpu = Some(Gpu::new(std::env::var_os("ASCIIREEF_WARP").is_some())?);
        }
        let Some(gpu) = &self.gpu else { return Ok(false) };
        if self.grid.layout_cells(gpu, cols, rows, cw)? {
            log::info(format!(
                "settings preview: {cols}x{rows} cells of {cw}x{} px for a {}x{} monitor",
                cw * 2,
                m.w,
                m.h
            ));
        }
        let (w, h) = (self.grid.target_w, self.grid.target_h);
        match &mut self.target {
            Some(t) => t.resize(gpu, w, h)?,
            None => self.target = Some(WindowTarget::new(gpu, self.hwnd, w, h)?),
        }
        let hidden = s.options(kind).hidden;
        if self
            .scene
            .as_ref()
            .is_none_or(|sc| sc.cols != cols || sc.rows != rows || sc.kind != kind || sc.hidden != hidden)
        {
            self.seeds += 1;
            let seed = random_seed(self.seeds);
            self.scene =
                Some(ReefScene::scattered_with_hidden(kind, cols, rows, self.grid.cell_aspect(), seed, hidden, |sc| {
                    s.apply(sc)
                }));
            log::info(format!("settings preview: the {kind:?} scene"));
        }
        let (Some(scene), Some(target)) = (&mut self.scene, &self.target) else { return Ok(false) };
        scene.show_hud = s.status_line;
        scene.clock = clock;
        scene.fps = self.meter.fps;
        s.apply(scene);
        move_scene(scene, step, slots);
        scene.render();
        match target.rtv() {
            Some(rtv) => {
                self.grid.draw(gpu, scene, s.theme, rtv);
            }
            None => target.clear(gpu),
        }
        if !target.present() {
            return Ok(false);
        }
        self.meter.shown(Instant::now());
        self.frames += 1;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_has_the_monitors_cells() {
        let m = Monitor { w: 1920, h: 1080, scale: 1.0 };
        // the screen saver's own grid there
        let (cols, rows, _) = grid_size(1920, 1080, 1.0, 1.0);
        let (c, r, cw) = picture(m, 1.0, 400, 225);
        assert_eq!((c, r), (cols, rows));
        // up to twice the box, never past it
        assert!(c as u32 * cw <= 800 && r as u32 * cw * 2 <= 450, "{c}x{r} of {cw}");
        assert!(c as u32 * cw > 400, "{c}x{r} of {cw}");
        // every character size draws a different grid in it
        let mut seen = Vec::new();
        for pct in [50, 75, 100, 150, 200] {
            let g = picture(m, pct as f64 / 100.0, 400, 225);
            assert!(!seen.contains(&(g.0, g.1)), "{pct}%: {g:?}");
            seen.push((g.0, g.1));
        }
        // a big grid in a small box still gets cells two pixels wide
        let (c, _, cw) = picture(Monitor { w: 3840, h: 2160, scale: 1.0 }, 0.5, 300, 170);
        assert!(c > 300 && cw == 2, "{c} of {cw}");
    }

    #[test]
    fn a_failed_draw_is_tried_again_later_and_later() {
        let waits: Vec<u64> = (1..=8).map(|n| retry_after(n).as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30, 30]);
        assert_eq!(retry_after(u32::MAX).as_secs(), 30);
    }
}
