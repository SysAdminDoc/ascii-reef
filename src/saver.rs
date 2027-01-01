//! The screen saver itself. Windows version of AsciiReefView.swift:
//!
//!   /s          full screen, one window and one fish per monitor, with music
//!   /p          inside the little preview box of the Screen Saver Settings dialog
//!   /w          in an ordinary window, for working on it
//!   /wallpaper  behind the desktop icons, with a tray icon (wallpaper.rs),
//!               and music when its own setting is on
//!
//! Frames are paced at 30 or 60 per second (the setting) by a high
//! resolution waitable timer, at 15 and without music on battery or under Energy Saver.
//! The window procedure only records what happened (input, a display
//! change, the monitors going to sleep, the power source) and the loop
//! acts on it.

use std::cell::Cell;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{Duration, Instant};

use windows::core::{w, Result, BOOL, GUID, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, GetStockObject, BLACK_BRUSH, HBRUSH, HDC, HMONITOR, MONITORINFO,
    SC_SCREENSAVE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    GetSystemPowerStatus, RegisterPowerSettingNotification, UnregisterPowerSettingNotification, HPOWERNOTIFY,
    POWERBROADCAST_SETTING, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_SESSION_DISPLAY_STATUS};
use windows::Win32::System::Threading::{
    CreateMutexW, CreateWaitableTimerExW, GetCurrentProcess, GetProcessInformation, ProcessPowerThrottling,
    SetProcessInformation, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    TIMER_ALL_ACCESS,
};
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForWindow, GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::*;

use ascii_reef::gpu::{burn_in_shift, cell_width, Gpu, Grid, WindowTarget, SHIFT_EVERY, SHIFT_PLACES};
use ascii_reef::scene::{HudInset, HUD_AT};
use ascii_reef::{ReefScene, SceneKind};

use crate::clock::TimeFormat;
use crate::log;
use crate::music::Music;
use crate::othersound::OtherSound;
use crate::settings::{SceneChoice, Settings, MOST_GAP, MOST_SCENE_EVERY};
use crate::wallpaper::{self, Desktop, Retry, Wallpaper};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Full,
    Preview(HWND),
    Window,
    Wallpaper,
}

const CLASS: PCWSTR = w!("AsciiReefSaver");
/// How far the mouse may drift before the saver closes, in pixels.
const MOUSE_SLACK: i32 = 6;
/// A new scene now and then on a very long run, before its clock loses precision.
const SCENE_HOURS: f32 = 6.0;
/// Frames per second on battery or under Energy Saver.
const BATTERY_FPS: u32 = 15;
/// Windows 11 24H2's Energy Saver: 0 off, 1 standard, 2 high savings
/// (`ENERGY_SAVER_STATUS` in winnt.h). windows 0.62 doesn't export it.
const GUID_ENERGY_SAVER_STATUS: GUID = GUID::from_u128(0x550e8400_e29b_41d4_a716_446655440000);
/// The most scene time one frame catches up, in seconds, rounded up to whole
/// slots: a frame that takes a quarter second still moves in real time, with
/// room to spare for the rounding.
const MAX_CATCH_UP: f64 = 0.3;
/// The music tries again this long after it failed (no audio
/// device, say), then twice as long each time, up to MUSIC_RETRY_MOST.
const MUSIC_RETRY_FIRST: Duration = Duration::from_secs(10);
const MUSIC_RETRY_MOST: Duration = Duration::from_secs(600);
/// How often the idle wallpaper wakes while its music loads or fades.
const MUSIC_STEP: Duration = Duration::from_millis(33);
/// Seconds the music takes to fade out when something asks for quiet,
/// and at the end.
const MUSIC_FADE_OUT: f64 = 0.4;

/// Why the music shouldn't play right now, or None when it may. Resting
/// means no stream is open, and an open stream keeps the PC from sleeping.
/// `busy` is the wallpaper's last look at the screen's reason (something
/// full screen). Volume 0 comes last, so the log still names the other
/// reasons as they come and go.
fn music_rest(
    on: bool,
    volume: u32,
    power: Option<&'static str>,
    paused: bool,
    display_off: bool,
    busy: Option<&'static str>,
) -> Option<&'static str> {
    if !on {
        Some("off in Settings")
    } else if power.is_some() {
        power
    } else if paused {
        Some("the wallpaper is paused, or the session is locked or in the background")
    } else if display_off {
        Some("the displays are off")
    } else if busy.is_some() {
        busy
    } else if volume == 0 {
        Some("the volume is 0")
    } else {
        None
    }
}

/// Why the wallpaper has nothing to draw, or None: no desktop, paused,
/// locked, a Remote Desktop client watching (`remote`, which would be sent
/// every frame), the displays off, saving power (`power`) with Pause on
/// battery on, or every monitor covered. Saving power alone only lowers the
/// frame rate.
fn wallpaper_rest(
    no_desktop: bool,
    paused: bool,
    remote: bool,
    display_off: bool,
    pause_on_battery: bool,
    power: Option<&'static str>,
    all_covered: bool,
) -> Option<String> {
    let why = if no_desktop {
        "no desktop"
    } else if paused {
        "paused, or the session is locked or in the background"
    } else if remote {
        "connected over Remote Desktop"
    } else if display_off {
        "the displays are off"
    } else if let Some(p) = power.filter(|_| pause_on_battery) {
        return Some(format!("Pause on battery, {p}"));
    } else if all_covered {
        "every monitor is covered"
    } else {
        return None;
    };
    Some(why.into())
}

/// What the window procedure tells the loop.
struct Flags {
    full: Cell<bool>,
    window: Cell<bool>,
    origin: Cell<Option<POINT>>,
    grace_until: Cell<Option<Instant>>,
    display_changed: Cell<bool>,
    display_off: Cell<bool>,
    on_battery: Cell<bool>,
    energy_saver: Cell<bool>,
    tearing_down: Cell<bool>,
    wallpaper: Cell<bool>,
    /// a wallpaper window was destroyed from outside (Explorer went away)
    lost: Cell<bool>,
}

thread_local! {
    static FLAGS: Flags = const {
        Flags {
            full: Cell::new(false),
            window: Cell::new(false),
            origin: Cell::new(None),
            grace_until: Cell::new(None),
            display_changed: Cell::new(false),
            display_off: Cell::new(false),
            on_battery: Cell::new(false),
            energy_saver: Cell::new(false),
            tearing_down: Cell::new(false),
            wallpaper: Cell::new(false),
            lost: Cell::new(false),
        }
    };
}

fn in_grace() -> bool {
    FLAGS.with(|f| f.grace_until.get().is_some_and(|t| Instant::now() < t))
}

fn grace(d: Duration) {
    FLAGS.with(|f| f.grace_until.set(Some(Instant::now() + d)));
}

pub(crate) fn quit(why: &str) {
    log::info(format!("closing: {why}"));
    unsafe { PostQuitMessage(0) };
}

/// Display changes and power notifications, for the saver's windows and the
/// wallpaper's tray window alike.
pub(crate) unsafe fn shared_message(msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_DISPLAYCHANGE => {
            FLAGS.with(|f| f.display_changed.set(true));
            None
        }
        WM_POWERBROADCAST if wp.0 == PBT_POWERSETTINGCHANGE as usize => {
            let s = &*(lp.0 as *const POWERBROADCAST_SETTING);
            if s.DataLength >= 4 {
                let value = std::ptr::read_unaligned(s.Data.as_ptr() as *const u32);
                if s.PowerSetting == GUID_SESSION_DISPLAY_STATUS {
                    // 0 off, 1 on, 2 dimmed
                    FLAGS.with(|f| f.display_off.set(value == 0));
                    log::info(format!("display state {value}"));
                } else if s.PowerSetting == GUID_ACDC_POWER_SOURCE {
                    // 0 AC, 1 battery, 2 a UPS or another short-term source
                    FLAGS.with(|f| f.on_battery.set(value != 0));
                    log::info(format!("power source {value}"));
                } else if s.PowerSetting == GUID_ENERGY_SAVER_STATUS {
                    FLAGS.with(|f| f.energy_saver.set(value != 0));
                    log::info(format!("energy saver {value}"));
                }
            }
            Some(LRESULT(1))
        }
        _ => None,
    }
}

fn cursor() -> Option<POINT> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok().map(|_| p)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (full, window) = FLAGS.with(|f| (f.full.get(), f.window.get()));
    match msg {
        WM_SETCURSOR if full => {
            SetCursor(None);
            return LRESULT(1);
        }
        WM_SYSCOMMAND if full => {
            let cmd = (wp.0 & 0xFFF0) as u32;
            if cmd == SC_SCREENSAVE || cmd == SC_NEXTWINDOW || cmd == SC_PREVWINDOW || cmd == SC_KEYMENU {
                return LRESULT(0);
            }
        }
        WM_ACTIVATEAPP if full && wp.0 == 0 => {
            if !in_grace() {
                quit("another program became active");
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        | WM_MOUSEWHEEL | WM_MOUSEHWHEEL
            if full =>
        {
            quit("input");
            return LRESULT(0);
        }
        WM_KEYDOWN if window && wp.0 == VK_ESCAPE.0 as usize => {
            quit("Escape");
            return LRESULT(0);
        }
        WM_MOUSEMOVE if full => {
            if let Some(now) = cursor() {
                let moved = FLAGS.with(|f| match f.origin.get() {
                    None => {
                        f.origin.set(Some(now));
                        false
                    }
                    Some(o) => (now.x - o.x).abs() > MOUSE_SLACK || (now.y - o.y).abs() > MOUSE_SLACK,
                });
                if moved {
                    quit("mouse moved");
                }
            }
            return LRESULT(0);
        }
        WM_CLOSE => {
            // a wallpaper window closes only with the program (the tray's Quit)
            if !FLAGS.with(|f| f.wallpaper.get()) {
                quit("window closed");
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            if !FLAGS.with(|f| f.tearing_down.get()) {
                if FLAGS.with(|f| f.wallpaper.get()) {
                    // Explorer's desktop went away with it; attach again
                    FLAGS.with(|f| f.lost.set(true));
                } else {
                    // the preview box went away, or the window was destroyed
                    quit("window destroyed");
                }
            }
            return LRESULT(0);
        }
        _ => {}
    }
    if let Some(r) = shared_message(msg, wp, lp) {
        return r;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Random seeds without a crate: std seeds its hasher keys from the OS.
fn random_u64(salt: u64) -> u64 {
    let mut h = RandomState::new().build_hasher();
    h.write_u64(salt);
    let mut t = 0i64;
    unsafe {
        let _ = windows::Win32::System::Performance::QueryPerformanceCounter(&mut t);
    }
    h.write_i64(t);
    h.finish()
}

/// Frames per second for the loop: the setting, at most 30 in the preview
/// box, which is too small to show the difference, and 15 while saving power.
fn frame_rate(setting: u32, preview: bool, saving: bool) -> u32 {
    let fps = crate::settings::frame_rate_from(setting);
    if saving {
        fps.min(BATTERY_FPS)
    } else if preview {
        fps.min(30)
    } else {
        fps
    }
}

/// `ASCIIREEF_BATTERY=1` saves power as if on battery, `0` never does.
fn battery_override() -> Option<bool> {
    std::env::var("ASCIIREEF_BATTERY").ok().map(|v| v.trim() != "0")
}

/// Why to save power (15 frames per second, no music), or None. The
/// environment variable decides over the power source and Energy Saver.
fn power_reason(forced: Option<bool>, on_battery: bool, energy_saver: bool) -> Option<&'static str> {
    match forced {
        Some(true) => Some("ASCIIREEF_BATTERY=1"),
        Some(false) => None,
        None if on_battery => Some("on battery"),
        None if energy_saver => Some("Energy Saver is on"),
        None => None,
    }
}

fn on_battery_now() -> bool {
    let mut s = SYSTEM_POWER_STATUS::default();
    // 0 offline, 1 online, 255 unknown
    unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && s.ACLineStatus == 0
}

/// Puts this process in EcoQoS: Windows runs it on efficient cores at an
/// efficient clock speed. For the live wallpaper, which runs behind
/// everything else for hours. Windows treats a process playing audio as high
/// QoS anyway, so the music keeps full speed. Says whether it reads back on,
/// or None when it was set but Windows can't read it back.
fn eco_qos() -> Result<Option<bool>> {
    let size = std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32;
    let bit = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
    let on = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: bit,
        StateMask: bit,
    };
    let mut back =
        PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ..Default::default() };
    unsafe {
        let me = GetCurrentProcess();
        SetProcessInformation(me, ProcessPowerThrottling, &on as *const _ as *const _, size)?;
        if GetProcessInformation(me, ProcessPowerThrottling, &mut back as *mut _ as *mut _, size).is_err() {
            return Ok(None);
        }
    }
    Ok(Some(back.ControlMask & bit != 0 && back.StateMask & bit != 0))
}

/// Frames shown a second over the last half second or so, for the status
/// line: 0 until that's known. Upstream 1.3.0 measures it this way, and
/// starts the count over after a gap of 3 s. Here a stall does it too: a
/// gap of more than a second between two frames that's also several times
/// the gap before it (an open tray menu, the GPU starting over, a minimized
/// window), so a single stall that short doesn't drag the next reading
/// down. Two stalls a frame apart read as the slow pace they look like. A PC
/// that draws under one frame a second all along still gets a reading. The
/// last reading stays up meanwhile.
#[derive(Default)]
pub(crate) struct FpsMeter {
    pub(crate) fps: f32,
    shown: u32,
    since: Option<Instant>,
    last: Option<Instant>,
    /// seconds between the last two frames
    pace: f64,
}

/// A gap between two frames shorter than this is never a stall, seconds (the
/// pacer goes down to about 4 frames per second).
const FPS_STALL: f64 = 1.0;

impl FpsMeter {
    /// Forget the count when the view stops drawing or its rate changes, so
    /// the next reading only counts frames at the new pace (upstream's
    /// Canvas.clear).
    pub(crate) fn clear(&mut self) {
        *self = FpsMeter::default();
    }

    pub(crate) fn shown(&mut self, now: Instant) {
        self.shown += 1;
        let stalled = match self.last {
            Some(t) => {
                let gap = now.saturating_duration_since(t).as_secs_f64();
                let stall = gap > FPS_STALL && gap > 4.0 * self.pace;
                self.pace = gap;
                stall
            }
            None => true,
        };
        self.last = Some(now);
        let gap = self.since.map(|t| now.saturating_duration_since(t).as_secs_f64());
        match gap {
            Some(d) if !stalled && d <= 3.0 => {
                if d >= 0.5 {
                    self.fps = (self.shown as f64 / d) as f32;
                    self.since = Some(now);
                    self.shown = 0;
                }
            }
            _ => {
                self.since = Some(now);
                self.shown = 0;
            }
        }
    }
}

/// Frame times on a fixed grid of 1/fps seconds. A frame moves the scene by
/// the grid slots that passed since the last one, counted to the nearest
/// slot: exactly one on a frame that's on time, timer jitter or not, so the
/// scene's fixed 60 Hz step lands the same way every frame (measured times
/// would give 1 or 3 steps now and then instead of 2, a visible stutter). A
/// machine that can't keep up still moves the scene in real time, to within
/// half a frame, down to about 4 frames per second. After a longer stall (the
/// machine was busy or asleep) the scene doesn't race to catch up.
pub(crate) struct Pacer {
    pub(crate) fps: u32,
    epoch: Instant,
    slot: u64,
}

impl Pacer {
    pub(crate) fn new(fps: u32, now: Instant) -> Pacer {
        Pacer { fps, epoch: now, slot: 0 }
    }

    /// When the next frame is due.
    pub(crate) fn next(&self) -> Instant {
        self.epoch + Duration::from_secs_f64((self.slot + 1) as f64 / self.fps as f64)
    }

    /// How far one slot moves the scene, in seconds.
    pub(crate) fn step(&self) -> f32 {
        1.0 / self.fps as f32
    }

    /// A frame drawn at `now`: how many slots to move the scene, each one a
    /// separate `advance(step)` (the scene drops anything over 0.1 s in one
    /// call, and two slots at 15 fps are 0.133 s).
    pub(crate) fn frame(&mut self, now: Instant) -> u32 {
        let slot = (now.saturating_duration_since(self.epoch).as_secs_f64() * self.fps as f64).round() as u64;
        let slots = slot.saturating_sub(self.slot).max(1);
        self.slot += slots;
        let most = (MAX_CATCH_UP * self.fps as f64).ceil() as u64;
        slots.min(most) as u32
    }
}

/// Moves `scene` by `steps` slots of `step` seconds, one `advance` each.
pub(crate) fn move_scene(scene: &mut ReefScene, step: f32, steps: u32) {
    for _ in 0..steps {
        scene.advance(step);
    }
}

/// Any of the four scenes, at random.
pub(crate) fn any_scene(salt: u64) -> SceneKind {
    match random_u64(salt ^ 0xA0A2) % 4 {
        0 => SceneKind::Reef,
        1 => SceneKind::Aquarium,
        2 => SceneKind::Forest,
        _ => SceneKind::Surface,
    }
}

/// The scene Random gives the monitor at `r`: tossed the first time it's
/// asked for, then the same for the rest of the run, so views made again
/// for it (a display change, Explorer restarting, a retry) keep their scene.
fn toss_for(coins: &mut Vec<(RECT, SceneKind)>, r: RECT, salt: u64) -> SceneKind {
    if let Some(&(_, kind)) = coins.iter().find(|(at, _)| *at == r) {
        return kind;
    }
    let kind = any_scene(salt);
    coins.push((r, kind));
    kind
}

/// Another scene than `was` for the monitor at `r`, kept in its coin so
/// views made again for it keep the new one.
fn retoss(coins: &mut Vec<(RECT, SceneKind)>, r: RECT, was: SceneKind, salt: u64) -> SceneKind {
    let others: Vec<SceneKind> = SceneKind::ALL.into_iter().filter(|k| *k != was).collect();
    let kind = others[(random_u64(salt ^ 0x5CE7) % others.len() as u64) as usize];
    match coins.iter_mut().find(|(at, _)| *at == r) {
        Some(coin) => coin.1 = kind,
        None => coins.push((r, kind)),
    }
    kind
}

/// Whether a scene `time` seconds old has been on screen for `every`
/// minutes (0 never).
fn rotation_due(every: u32, time: f32) -> bool {
    every > 0 && time > every as f32 * 60.0
}

pub(crate) fn random_seed(salt: u64) -> u64 {
    // same range as the Swift version: 1...UInt64.max >> 1
    (random_u64(salt) >> 1).max(1)
}

/// The reef that spans `screens` (monitors in physical pixels on the
/// virtual desktop) with cells `cw` pixels wide: the box around them all,
/// and its size in cells. Cells are twice as tall as wide.
fn span_grid(screens: &[RECT], cw: u32) -> (RECT, usize, usize) {
    let mut b = screens.first().copied().unwrap_or_default();
    for r in screens {
        b.left = b.left.min(r.left);
        b.top = b.top.min(r.top);
        b.right = b.right.max(r.right);
        b.bottom = b.bottom.max(r.bottom);
    }
    let (w, h) = ((b.right - b.left).max(0) as u32, (b.bottom - b.top).max(0) as u32);
    let cw = cw.max(1);
    (b, w.div_ceil(cw) as usize, h.div_ceil(cw * 2) as usize)
}

/// How far a wallpaper's status line and clock move in from the top corners
/// of monitor `mon` to clear a taskbar that leaves it the work area `work`,
/// in cells `cell` pixels wide and tall, with a spare cell for the burn-in
/// shift. A taskbar at the bottom, or one that hides, moves nothing.
fn taskbar_inset(mon: RECT, work: RECT, cell: (u32, u32)) -> HudInset {
    let cells = |px: i32, size: u32| if px > 0 { (px as u32).div_ceil(size.max(1)) as usize + 1 } else { 0 };
    let top = cells(work.top - mon.top, cell.1);
    HudInset { status: (cells(work.left - mon.left, cell.0), top), clock: (cells(mon.right - work.right, cell.0), top) }
}

/// The same for one reef across the monitors (each with its work area): the
/// status line clears the taskbar of the monitor under its first cell, the
/// clock that of the monitor under its last.
fn span_inset(reef: RECT, monitors: &[(RECT, RECT)], cell: (u32, u32)) -> HudInset {
    let (cw, ch) = (cell.0.max(1) as i32, cell.1.max(1) as i32);
    let y = reef.top + HUD_AT.1 as i32 * ch + ch / 2;
    let under =
        |x: i32| monitors.iter().find(|(m, _)| x >= m.left && x < m.right && y >= m.top && y < m.bottom).copied();
    let inset = |x: i32| under(x).map(|(m, w)| taskbar_inset(m, w, cell)).unwrap_or_default();
    let margin = HUD_AT.0 as i32 * cw + cw / 2;
    HudInset { status: inset(reef.left + margin).status, clock: inset(reef.right - margin).clock }
}

/// The monitors as one reef lays them out with `gap` pixels for the bezels:
/// each moves right by the gap for every seam between side by side monitors
/// at or left of its left edge, and down by it for every seam between
/// stacked monitors at or above its top. Space already between monitors
/// that don't touch stays as it is.
fn spread_out(screens: &[RECT], gap: i32) -> Vec<RECT> {
    if gap <= 0 {
        return screens.to_vec();
    }
    let meet = |a0: i32, a1: i32, b0: i32, b1: i32| a0 < b1 && b0 < a1;
    let (mut across, mut down) = (Vec::new(), Vec::new());
    for a in screens {
        for b in screens {
            if a.right == b.left && meet(a.top, a.bottom, b.top, b.bottom) {
                across.push(b.left);
            }
            if a.bottom == b.top && meet(a.left, a.right, b.left, b.right) {
                down.push(b.top);
            }
        }
    }
    across.sort_unstable();
    across.dedup();
    down.sort_unstable();
    down.dedup();
    screens
        .iter()
        .map(|r| {
            let dx = gap * across.iter().filter(|&&x| x <= r.left).count() as i32;
            let dy = gap * down.iter().filter(|&&y| y <= r.top).count() as i32;
            RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy }
        })
        .collect()
}

/// Where the reef's top left corner lies on the monitor `screen`, in that
/// monitor's pixels: (0, 0) on the one holding the corner, negative on the
/// others.
fn slice_at(reef: RECT, screen: RECT) -> (i32, i32) {
    (reef.left - screen.left, reef.top - screen.top)
}

struct View {
    hwnd: HWND,
    target: Option<WindowTarget>,
    grid: Grid,
    scene: Option<ReefScene>,
    /// the scene a random choice came to on this monitor, for as long as
    /// this run lasts
    drawn: SceneKind,
    frames: u64,
    fps: FpsMeter,
    /// the monitor's DPI when the window can't tell (0: ask the window)
    dpi: u32,
    /// the monitor, in screen coordinates (wallpaper)
    screen: RECT,
    /// hidden behind a maximized or full-screen window, so not drawn
    covered: bool,
    /// the clock's text on its last frame; None until it draws, and again
    /// when it has to draw afresh (new settings, a new scale), so a paused
    /// wallpaper still shows what's current
    clock_shown: Option<Option<String>>,
}

impl View {
    fn new(hwnd: HWND) -> View {
        View {
            hwnd,
            target: None,
            grid: Grid::new(),
            scene: None,
            drawn: any_scene(hwnd.0 as u64),
            frames: 0,
            fps: FpsMeter::default(),
            dpi: 0,
            screen: RECT::default(),
            covered: false,
            clock_shown: None,
        }
    }
}

/// Whether a paused wallpaper owes a still frame: a monitor in view hasn't
/// drawn since it had to, or shows another time than `clock`. Each monitor
/// keeps its own, so one that was covered while the minute changed catches
/// up once it's uncovered.
fn still_due(views: &[View], clock: &Option<String>) -> bool {
    views.iter().any(|v| !v.covered && v.clock_shown.as_ref() != Some(clock))
}

struct App {
    mode: Mode,
    gpu: Gpu,
    views: Vec<View>,
    /// each monitor's scene for Random (`toss_for`)
    coins: Vec<(RECT, SceneKind)>,
    settings: Settings,
    music: Option<Music>,
    /// wallpaper: why its music should rest, from the last look at the screen
    busy: Option<&'static str>,
    /// when to try the music again after it failed
    music_retry: Retry,
    /// why the music rests, as last logged
    music_quiet: Option<&'static str>,
    /// true when `ASCIIREEF_BATTERY` decides, so the power source isn't watched
    battery_forced: bool,
    power: Vec<HPOWERNOTIFY>,
    seeds: u64,
    wall: Option<Wallpaper>,
    /// wallpaper: listens for other apps' sound while its music may play
    others: Option<OtherSound>,
    /// the clock's text and when it was read
    clock: Option<(String, Instant)>,
    /// seconds of scene drawn so far, for the slow shift that spares OLED
    /// panels: time paused, covered or with the displays off doesn't count
    drawn: f64,
    /// seconds between those shifts, `SHIFT_EVERY` unless `ASCIIREEF_SHIFT_EVERY` says
    shift_every: f64,
    /// how far along the shift's walk this run starts
    shift_start: u64,
    /// where the picture sits now, in whole cells (None before the first frame)
    shift: Option<(i32, i32)>,
    /// the one reef across every monitor, while Settings ask for it
    span: Option<ReefScene>,
}

/// Seconds between the picture's one-cell moves. `ASCIIREEF_SHIFT_EVERY`
/// shortens them for testing.
fn shift_every() -> f64 {
    std::env::var("ASCIIREEF_SHIFT_EVERY")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 0.5)
        .unwrap_or(SHIFT_EVERY)
}

fn monitor_rects() -> Vec<RECT> {
    unsafe extern "system" fn each(mon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = &mut *(data.0 as *mut Vec<RECT>);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            list.push(mi.rcMonitor);
        }
        TRUE
    }
    let mut rects: Vec<RECT> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut rects as *mut Vec<RECT> as isize));
    }
    rects
}

fn window_alive(h: HWND) -> bool {
    unsafe { IsWindow(Some(h)) }.as_bool()
}

fn dark_title(hwnd: HWND) {
    let on = BOOL(1);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &on as *const BOOL as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

impl App {
    fn create_windows(&mut self) -> Result<()> {
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
        match self.mode {
            Mode::Full => {
                let rects = monitor_rects();
                for r in &rects {
                    let hwnd = unsafe {
                        CreateWindowExW(
                            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                            CLASS,
                            w!("ASCII Reef"),
                            WS_POPUP | WS_VISIBLE,
                            r.left,
                            r.top,
                            r.right - r.left,
                            r.bottom - r.top,
                            None,
                            None,
                            Some(hinst),
                            None,
                        )?
                    };
                    let mut v = View::new(hwnd);
                    v.drawn = toss_for(&mut self.coins, *r, hwnd.0 as u64);
                    v.screen = *r;
                    self.views.push(v);
                }
                if let Some(first) = self.views.first() {
                    unsafe {
                        let _ = SetForegroundWindow(first.hwnd);
                    }
                }
                log::info(format!("full screen on {} monitor(s): {:?}", rects.len(), rects));
            }
            Mode::Preview(parent) => {
                let mut rc = RECT::default();
                unsafe {
                    // Work in the dialog's DPI mode (Windows won't mix modes
                    // across a parent and child), then measure it in that mode.
                    SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(parent));
                    GetClientRect(parent, &mut rc)?;
                }
                let hwnd = unsafe {
                    CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        CLASS,
                        w!("ASCII Reef"),
                        WS_CHILD | WS_VISIBLE | WS_DISABLED,
                        0,
                        0,
                        rc.right - rc.left,
                        rc.bottom - rc.top,
                        Some(parent),
                        None,
                        Some(hinst),
                        None,
                    )?
                };
                self.views.push(View::new(hwnd));
                log::info(format!("preview in {:?}, {}x{}", parent, rc.right, rc.bottom));
            }
            Mode::Window => {
                let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() }.max(96);
                let (cw, ch) = (1280 * dpi as i32 / 96, 800 * dpi as i32 / 96);
                let mut r = RECT { left: 0, top: 0, right: cw, bottom: ch };
                unsafe {
                    let _ = AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0), dpi);
                }
                let hwnd = unsafe {
                    CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        CLASS,
                        w!("ASCII Reef"),
                        WS_OVERLAPPEDWINDOW,
                        CW_USEDEFAULT,
                        CW_USEDEFAULT,
                        r.right - r.left,
                        r.bottom - r.top,
                        None,
                        None,
                        Some(hinst),
                        None,
                    )?
                };
                dark_title(hwnd);
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
                }
                self.views.push(View::new(hwnd));
            }
            Mode::Wallpaper => self.attach(hinst),
        }
        if self.power.is_empty() {
            // the wallpaper's windows come and go with Explorer; its tray window stays
            let owner = self.wall.as_ref().map(|w| w.tray).or(self.views.first().map(|v| v.hwnd));
            if let Some(owner) = owner {
                let h = HANDLE(owner.0);
                let display = matches!(self.mode, Mode::Full | Mode::Wallpaper).then_some(&GUID_SESSION_DISPLAY_STATUS);
                let source = (!self.battery_forced).then_some(&GUID_ACDC_POWER_SOURCE);
                let saver = (!self.battery_forced).then_some(&GUID_ENERGY_SAVER_STATUS);
                for guid in [display, source, saver].into_iter().flatten() {
                    match unsafe { RegisterPowerSettingNotification(h, guid, DEVICE_NOTIFY_WINDOW_HANDLE) } {
                        Ok(p) => self.power.push(p),
                        Err(e) => log::warn(format!("no power notifications for {guid:?}: {e}")),
                    }
                }
            }
        }
        Ok(())
    }

    fn destroy_windows(&mut self) {
        for p in self.power.drain(..) {
            unsafe {
                let _ = UnregisterPowerSettingNotification(p);
            }
        }
        self.drop_views();
    }

    fn drop_views(&mut self) {
        FLAGS.with(|f| f.tearing_down.set(true));
        for v in self.views.drain(..) {
            drop(v.target);
            unsafe {
                let _ = DestroyWindow(v.hwnd);
            }
        }
        FLAGS.with(|f| f.tearing_down.set(false));
    }

    /// Wallpaper: a window behind the desktop icons on every monitor. Without
    /// Explorer's desktop there are no windows, and the loop tries again.
    fn attach(&mut self, hinst: HINSTANCE) {
        let Some(wall) = &mut self.wall else { return };
        let Some(desk) = Desktop::find() else { return };
        // work in Explorer's DPI mode, as the preview does in the dialog's
        unsafe {
            SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(desk.parent()));
        }
        let rects = monitor_rects();
        // a window create_view destroys itself after a failure isn't a lost desktop
        FLAGS.with(|f| f.tearing_down.set(true));
        for r in &rects {
            match desk.create_view(hinst, CLASS, *r) {
                Ok(hwnd) => {
                    let mut v = View::new(hwnd);
                    v.drawn = toss_for(&mut self.coins, *r, hwnd.0 as u64);
                    v.dpi = wallpaper::monitor_dpi(r);
                    v.screen = *r;
                    self.views.push(v);
                }
                Err(e) => log::warn(format!("cannot put a window behind the icons on {r:?}: {e}")),
            }
        }
        FLAGS.with(|f| f.tearing_down.set(false));
        log::info(format!(
            "wallpaper ({:?} desktop) on {} of {} monitor(s): {:?}",
            desk.layout,
            self.views.len(),
            rects.len(),
            rects
        ));
        if self.views.len() < rects.len() {
            wall.retry.failed(Instant::now());
            log::info(format!("trying the missing monitors again in {} s", wall.retry.wait().as_secs()));
        } else {
            wall.retry.succeeded();
        }
        wall.ever_attached |= !self.views.is_empty();
        wall.desktop = Some(desk);
    }

    fn detach(&mut self) {
        let frames: Vec<u64> = self.views.iter().map(|v| v.frames).collect();
        self.drop_views();
        if let Some(d) = self.wall.as_mut().and_then(|w| w.desktop.take()) {
            d.detached();
            log::info(format!("detached after frames per window {frames:?}"));
        }
    }

    /// Why the wallpaper has nothing to draw, or None.
    fn wallpaper_idle(&self, power: Option<&'static str>) -> Option<String> {
        wallpaper_rest(
            self.views.is_empty(),
            wallpaper::paused(),
            wallpaper::remote(),
            FLAGS.with(|f| f.display_off.get()),
            self.settings.pause_on_battery,
            power,
            self.views.iter().all(|v| v.covered),
        )
    }

    /// The wallpaper's housekeeping: settings changes, Explorer restarts,
    /// display changes and covered monitors. Returns the frame rate to use.
    fn wallpaper_tick(&mut self, hinst: HINSTANCE, saving: bool) -> u32 {
        let now = Instant::now();
        let Some(wall) = &mut self.wall else { return frame_rate(self.settings.frame_rate, false, saving) };
        if wall.settings_changed() {
            let s = Settings::load();
            if s != self.settings {
                log::info(format!("settings changed: {s:?}"));
                self.settings = s;
                self.views.iter_mut().for_each(|v| v.clock_shown = None);
            }
        }
        // listening costs a look at every audio session, so only while the
        // music could play (`music_rest`'s other reasons); a look of its own
        // whenever that changes starts it before the music can start, or
        // drops "another app is playing sound" at once
        let s = &self.settings;
        let listen = s.wallpaper_music
            && s.wallpaper_music_gives_way
            && s.volume > 0
            && !saving
            && !wallpaper::paused()
            && !FLAGS.with(|f| f.display_off.get());
        let flipped = listen != self.others.is_some();
        if !listen {
            self.others = None;
        }
        let due = wallpaper::take_check_now() | (now >= wall.next_check) | flipped;
        if due {
            if let Some(d) = wall.desktop.as_mut() {
                d.follow_wallpaper();
            }
        }
        let gone = due && !(wall.desktop.is_some_and(|d| d.alive()) && self.views.iter().all(|v| window_alive(v.hwnd)));
        let retry = due && !gone && wall.retry.due(now);
        let told = FLAGS.with(|f| f.lost.replace(false) | f.display_changed.replace(false));
        if told || gone || retry {
            let had = !self.views.is_empty();
            if told {
                log::info("the desktop changed; attaching again");
            } else if retry {
                log::info("some monitors have no window; attaching again");
            }
            self.detach();
            self.attach(hinst);
            if had && self.views.is_empty() {
                log::info("waiting for Explorer's desktop");
            }
        }
        if due {
            let monitors: Vec<RECT> = self.views.iter().map(|v| v.screen).collect();
            let look = wallpaper::look(&monitors);
            let other = listen && self.others.get_or_insert_with(OtherSound::new).playing(now);
            self.busy = look.busy.or(other.then_some("another app is playing sound"));
            for (i, (v, c)) in self.views.iter_mut().zip(look.covered).enumerate() {
                if v.covered != c {
                    log::info(format!("monitor {i} {}", if c { "covered; not drawing it" } else { "uncovered" }));
                    v.covered = c;
                    v.fps.clear();
                }
                // a new scale in Display settings comes without a display change
                let dpi = wallpaper::monitor_dpi(&v.screen);
                if dpi != 0 && dpi != v.dpi {
                    log::info(format!("monitor {i} DPI {} -> {dpi}", v.dpi));
                    v.dpi = dpi;
                    v.clock_shown = None;
                }
            }
            let wall = self.wall.as_mut().expect("wallpaper");
            if let Some(d) = &wall.desktop {
                d.keep_order();
            }
            wall.keep_icon();
            wall.schedule_check(now);
        }
        frame_rate(self.settings.frame_rate, false, saving)
    }

    fn hide_windows(&self) {
        for v in &self.views {
            unsafe {
                let _ = ShowWindow(v.hwnd, SW_HIDE);
            }
        }
    }

    /// The clock's text with the clock on, read again once a second, the
    /// format with it, so a change in Region settings shows up.
    fn clock_text(&mut self) -> Option<String> {
        if !self.settings.clock {
            self.clock = None;
            return None;
        }
        let now = Instant::now();
        if self.clock.as_ref().is_none_or(|(_, at)| now.duration_since(*at) >= Duration::from_secs(1)) {
            let text = TimeFormat::load().now();
            if self.clock.as_ref().is_none_or(|(old, _)| *old != text) {
                log::info(format!("clock shows {text}"));
            }
            self.clock = Some((text, now));
        }
        self.clock.as_ref().map(|(t, _)| t.clone())
    }

    /// One frame on every window, the scene moved `steps` times by `step`
    /// seconds. False when the GPU went away.
    fn frame(&mut self, step: f32, steps: u32) -> bool {
        let preview = matches!(self.mode, Mode::Preview(_));
        // the preview box is too small to burn in and too small to spare a cell
        let shift = if preview { (0, 0) } else { burn_in_shift(self.drawn, self.shift_every, self.shift_start) };
        if self.shift != Some(shift) {
            let how = if self.shift.is_none() { "starts at" } else { "moved to" };
            log::info(format!("picture {how} ({}, {}) cells", shift.0, shift.1));
            self.shift = Some(shift);
        }
        let clock = self.clock_text();
        if self.spans() {
            return self.frame_span(step, steps, shift, clock);
        }
        self.span = None;
        let rotation = self.rotation();
        let mut drew = false;
        for v in &mut self.views {
            if v.covered {
                continue;
            }
            let mut rc = RECT::default();
            let sized = unsafe { GetClientRect(v.hwnd, &mut rc) }.is_ok();
            let (w, h) = ((rc.right - rc.left).max(0) as u32, (rc.bottom - rc.top).max(0) as u32);
            if !sized || w < 16 || h < 16 {
                // nothing to draw is as current as it gets, or a paused
                // wallpaper would try again every check; a new size comes
                // with a new window (attach)
                v.clock_shown = Some(clock.clone());
                continue;
            }
            if !swap_chain(&self.gpu, v, w, h) {
                return false;
            }
            let dpi = if v.dpi != 0 { v.dpi } else { unsafe { GetDpiForWindow(v.hwnd) } };
            let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
            let size = self.settings.char_size as f64 / 100.0;
            let resized = match v.grid.layout(&self.gpu, w, h, scale, size) {
                Ok(r) => r,
                Err(e) => {
                    log::error(format!("layout for {w}x{h} failed: {e}"));
                    return false;
                }
            };
            // a long-running Random wallpaper draws another scene now and then
            if let (Some(every), Some(s)) = (rotation, &v.scene) {
                if rotation_due(every, s.time) {
                    self.seeds += 1;
                    let was = v.drawn;
                    v.drawn = retoss(&mut self.coins, v.screen, was, self.seeds);
                    log::info(format!("{every} minutes of {was:?}, so {:?} next", v.drawn));
                }
            }
            let kind = self.settings.scene.kind(v.drawn);
            let stale = match &v.scene {
                None => true,
                Some(s) => {
                    s.cols != v.grid.cols
                        || s.rows != v.grid.rows
                        || s.kind != kind
                        || s.hidden != self.settings.options(kind).hidden
                        || s.time > SCENE_HOURS * 3600.0
                }
            };
            if resized || stale {
                self.seeds += 1;
                let seed = random_seed(self.seeds);
                // the fish starts somewhere new on every monitor and every start
                let settings = &self.settings;
                let (cols, rows) = (v.grid.cols, v.grid.rows);
                let scene = ReefScene::scattered_with_hidden(
                    kind,
                    cols,
                    rows,
                    v.grid.cell_aspect(),
                    seed,
                    settings.options(kind).hidden,
                    |s| settings.apply(s),
                );
                let at = scene.fish().pos;
                log::info(format!(
                    "scene {kind:?} {cols}x{rows} cells of {}x{} px ({}), seed {seed}, fish at ({:.2}, {:.2}, {:.2})",
                    v.grid.cell_w, v.grid.cell_h, v.grid.font, at.x, at.y, at.z
                ));
                v.scene = Some(scene);
            }
            let (Some(scene), Some(target)) = (&mut v.scene, &v.target) else { continue };
            // the status line needs room; never in the preview box
            let thumbnail = (w as f64) / scale < 520.0 || (h as f64) / scale < 340.0;
            scene.show_hud = self.settings.status_line && !thumbnail && !preview;
            scene.clock = if thumbnail || preview { None } else { clock.clone() };
            // a wallpaper's view covers the taskbar, which can sit on any edge
            scene.hud_inset = if matches!(self.mode, Mode::Wallpaper) && (scene.show_hud || scene.clock.is_some()) {
                taskbar_inset(v.screen, wallpaper::work_area(&v.screen), (v.grid.cell_w, v.grid.cell_h))
            } else {
                HudInset::default()
            };
            scene.fps = v.fps.fps;
            self.settings.apply(scene);
            if thumbnail || preview {
                scene.set_oled_drift(0.0);
            }
            move_scene(scene, step, steps);
            scene.render();
            match target.rtv() {
                Some(rtv) => {
                    v.grid.shift = shift;
                    v.grid.draw(&self.gpu, scene, self.settings.theme, rtv);
                }
                None => target.clear(&self.gpu),
            }
            if !target.present() {
                log::warn("the GPU was removed or reset");
                return false;
            }
            v.frames += 1;
            v.fps.shown(Instant::now());
            v.clock_shown = Some(clock.clone());
            drew = true;
        }
        // only time on screen counts towards the next move (a minimized
        // window draws nothing)
        if drew {
            self.drawn += step as f64 * steps as f64;
        }
        true
    }

    /// Minutes between scenes on a Random wallpaper, when it draws new ones.
    fn rotation(&self) -> Option<u32> {
        let every = self.settings.scene_every.min(MOST_SCENE_EVERY);
        (matches!(self.mode, Mode::Wallpaper) && self.settings.scene == SceneChoice::Random && every > 0)
            .then_some(every)
    }

    /// Whether one reef spans every monitor: Settings ask for it, and the
    /// screen saver or the wallpaper has more than one monitor.
    fn spans(&self) -> bool {
        self.settings.span && matches!(self.mode, Mode::Full | Mode::Wallpaper) && self.views.len() > 1
    }

    /// `frame` with one reef across every monitor: a scene as big as the box
    /// around them all, moved and drawn once a frame, with each monitor
    /// showing its part. Cells are one size everywhere in physical pixels,
    /// the size the main monitor would get, so a fish crossing from one
    /// monitor to the next keeps its row.
    fn frame_span(&mut self, step: f32, steps: u32, shift: (i32, i32), clock: Option<String>) -> bool {
        let real: Vec<RECT> = self.views.iter().map(|v| v.screen).collect();
        // room for the bezels, so the picture lines up across them
        let screens = spread_out(&real, self.settings.span_gap.min(MOST_GAP) as i32);
        let main = self.views.iter().find(|v| v.screen.left == 0 && v.screen.top == 0).unwrap_or(&self.views[0]);
        let dpi = if main.dpi != 0 { main.dpi } else { unsafe { GetDpiForWindow(main.hwnd) } };
        let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
        let (mw, mh) = (
            (main.screen.right - main.screen.left).max(16) as u32,
            (main.screen.bottom - main.screen.top).max(16) as u32,
        );
        let cw = cell_width(mw, mh, scale, (self.settings.char_size as f64 / 100.0).clamp(0.5, 2.0));
        let (reef, cols, rows) = span_grid(&screens, cw);
        // one scene for them all, so Random picks one for them all
        if let Some(every) = self.rotation() {
            if self.span.as_ref().is_some_and(|s| rotation_due(every, s.time)) {
                self.seeds += 1;
                let (was, at) = (self.views[0].drawn, self.views[0].screen);
                self.views[0].drawn = retoss(&mut self.coins, at, was, self.seeds);
                log::info(format!("{every} minutes of {was:?}, so {:?} next", self.views[0].drawn));
            }
        }
        let kind = self.settings.scene.kind(self.views[0].drawn);
        let hidden = self.settings.options(kind).hidden;
        let stale = self.span.as_ref().is_none_or(|s| {
            s.cols != cols || s.rows != rows || s.kind != kind || s.hidden != hidden || s.time > SCENE_HOURS * 3600.0
        });
        if stale {
            self.seeds += 1;
            let seed = random_seed(self.seeds);
            let settings = &self.settings;
            let scene = ReefScene::scattered_with_hidden(kind, cols, rows, 2.0, seed, hidden, |s| settings.apply(s));
            let at = scene.fish().pos;
            log::info(format!(
                "one reef across {} monitors: {kind:?} {cols}x{rows} cells of {cw}x{} px over {}x{} px from ({}, {}), \
                 seed {seed}, fish at ({:.2}, {:.2}, {:.2})",
                screens.len(),
                cw * 2,
                reef.right - reef.left,
                reef.bottom - reef.top,
                reef.left,
                reef.top,
                at.x,
                at.y,
                at.z
            ));
            self.span = Some(scene);
        }
        let size = ((reef.right - reef.left) as u32, (reef.bottom - reef.top) as u32);
        let mut ready = Vec::new();
        for (i, v) in self.views.iter_mut().enumerate() {
            if v.covered {
                continue;
            }
            let mut rc = RECT::default();
            let sized = unsafe { GetClientRect(v.hwnd, &mut rc) }.is_ok();
            let (w, h) = ((rc.right - rc.left).max(0) as u32, (rc.bottom - rc.top).max(0) as u32);
            if !sized || w < 16 || h < 16 {
                v.clock_shown = Some(clock.clone());
                continue;
            }
            if !swap_chain(&self.gpu, v, w, h) {
                return false;
            }
            let at = slice_at(reef, screens[i]);
            if let Err(e) = v.grid.layout_slice(&self.gpu, (w, h), (cols, rows, cw), at, size) {
                log::error(format!("layout for {w}x{h} of the reef failed: {e}"));
                return false;
            }
            // the monitors' own scenes aren't needed while the reef spans them
            v.scene = None;
            ready.push(i);
        }
        let (Some(scene), Some(&first)) = (&mut self.span, ready.first()) else { return true };
        scene.show_hud = self.settings.status_line;
        scene.clock = clock.clone();
        scene.hud_inset = if matches!(self.mode, Mode::Wallpaper) && (scene.show_hud || scene.clock.is_some()) {
            // each work area moves with its monitor
            let monitors: Vec<(RECT, RECT)> = real
                .iter()
                .zip(&screens)
                .map(|(r, s)| {
                    let w = wallpaper::work_area(r);
                    let (dx, dy) = (s.left - r.left, s.top - r.top);
                    (*s, RECT { left: w.left + dx, top: w.top + dy, right: w.right + dx, bottom: w.bottom + dy })
                })
                .collect();
            span_inset(reef, &monitors, (cw, cw * 2))
        } else {
            HudInset::default()
        };
        scene.fps = self.views[first].fps.fps;
        self.settings.apply(scene);
        move_scene(scene, step, steps);
        scene.render();
        for i in ready {
            let v = &mut self.views[i];
            let Some(target) = &v.target else { continue };
            match target.rtv() {
                Some(rtv) => {
                    v.grid.shift = shift;
                    v.grid.draw(&self.gpu, scene, self.settings.theme, rtv);
                }
                None => target.clear(&self.gpu),
            }
            if !target.present() {
                log::warn("the GPU was removed or reset");
                return false;
            }
            v.frames += 1;
            v.fps.shown(Instant::now());
            v.clock_shown = Some(clock.clone());
        }
        self.drawn += step as f64 * steps as f64;
        true
    }

    /// The music, every time round the loop: on while Settings say so and
    /// nothing asks for quiet, faded out when something does, tried again
    /// later when it fails. The screen saver and the wallpaper each have
    /// their own setting; the preview never plays.
    fn music(&mut self, power: Option<&'static str>) {
        let now = Instant::now();
        let display_off = FLAGS.with(|f| f.display_off.get());
        let (on, paused) = match self.mode {
            Mode::Wallpaper => (self.settings.wallpaper_music, wallpaper::paused()),
            Mode::Full | Mode::Window => (self.settings.music, false),
            Mode::Preview(_) => return,
        };
        let rest = music_rest(on, self.settings.volume, power, paused, display_off, self.busy);
        if rest != self.music_quiet {
            if let Some(why) = rest {
                log::info(format!("music: resting, {why}"));
            }
            self.music_quiet = rest;
        }
        if rest.is_some() {
            // stepped from here, never slept: the wallpaper's window thread
            // has to keep answering Explorer
            if let Some(m) = &mut self.music {
                m.fade(MUSIC_FADE_OUT);
                m.tick();
                if m.faded() {
                    self.music = None;
                    log::info("music: faded out");
                }
            }
            // a later start shouldn't wait out an old failure
            self.music_retry.succeeded();
            return;
        }
        if let Some(m) = &mut self.music {
            if !m.failed() {
                // the volume first: a fade out called off comes back up
                // toward the volume set now, which may have changed meanwhile
                m.set_volume(self.settings.gain());
                m.resume();
                m.tick();
                return;
            }
            self.music = None;
        } else if !self.music_retry.waiting(now) {
            self.music = Music::start(self.settings.gain(), random_u64(0x6d_75_73_69_63));
            if self.music.is_some() {
                return;
            }
        } else {
            return;
        }
        self.music_retry.failed(now);
        log::info(format!("music: trying again in {} s", self.music_retry.wait().as_secs()));
    }

    /// Build the device and every swap chain again after a device loss.
    fn recover(&mut self) -> bool {
        for v in &mut self.views {
            v.target = None;
            v.grid = Grid::new();
        }
        match Gpu::new(false) {
            Ok(g) => {
                log::info(format!("new device: {} ({})", g.adapter, g.kind));
                self.gpu = g;
                true
            }
            Err(e) => {
                log::error(format!("cannot get the GPU back: {e}"));
                false
            }
        }
    }
}

/// A swap chain of `w` by `h` pixels for view `v`, made or resized. False
/// when that fails (the GPU went away).
fn swap_chain(gpu: &Gpu, v: &mut View, w: u32, h: u32) -> bool {
    match &mut v.target {
        None => match WindowTarget::new(gpu, v.hwnd, w, h) {
            Ok(t) => v.target = Some(t),
            Err(e) => {
                log::error(format!("cannot make a swap chain: {e}"));
                return false;
            }
        },
        Some(t) => {
            if let Err(e) = t.resize(gpu, w, h) {
                log::error(format!("resize to {w}x{h} failed: {e}"));
                return false;
            }
        }
    }
    true
}

fn register_class() -> Result<()> {
    let hinst: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    let icon = unsafe { LoadIconW(Some(hinst), PCWSTR(std::ptr::without_provenance(1))) }.unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        hInstance: hinst,
        hIcon: icon,
        hIconSm: icon,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        hbrBackground: HBRUSH(unsafe { GetStockObject(BLACK_BRUSH) }.0),
        lpszClassName: CLASS,
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&wc) } == 0 {
        return Err(windows::core::Error::from_thread());
    }
    Ok(())
}

/// A start-up failure: logged, and shown when the user started the wallpaper.
fn fatal(mode: Mode, text: String) -> i32 {
    log::error(&text);
    if mode == Mode::Wallpaper {
        crate::message_box(&format!("ASCII Reef can't start the wallpaper.\n\n{text}"));
    }
    1
}

pub fn run(mode: Mode) -> i32 {
    let full = mode == Mode::Full;
    let wallpaper = mode == Mode::Wallpaper;
    FLAGS.with(|f| {
        f.full.set(full);
        f.window.set(mode == Mode::Window);
        f.wallpaper.set(wallpaper);
    });

    if full || wallpaper {
        // the system can start a second screen saver, and a second wallpaper
        // would draw over the first; one is enough
        let name = if full { w!("Local\\AsciiReef.Saver") } else { w!("Local\\AsciiReef.Wallpaper") };
        let m = unsafe { CreateMutexW(None, false, name) };
        let running = match &m {
            Ok(_) => (unsafe { GetLastError() }) == ERROR_ALREADY_EXISTS,
            // made by a copy running as administrator: this one may not open it
            Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
        };
        if running {
            log::info("already running");
            return 0;
        }
        // keep the handle open for the life of the process
        std::mem::forget(m);
    }
    // the wallpaper only; a screen saver has the screen to itself
    if wallpaper {
        match eco_qos() {
            Ok(Some(true)) => log::info("EcoQoS on"),
            Ok(Some(false)) => log::warn("EcoQoS was set but reads back off"),
            Ok(None) => log::info("EcoQoS on (Windows can't read it back here)"),
            Err(e) => log::warn(format!("no EcoQoS: {e}")),
        }
    }
    if let Mode::Preview(parent) = mode {
        if !unsafe { IsWindow(Some(parent)) }.as_bool() {
            log::warn(format!("preview window {parent:?} does not exist"));
            return 1;
        }
    }

    let settings = Settings::load();
    let battery_forced = battery_override();
    // Energy Saver's state comes with its first notification, right after
    // the windows register for it
    FLAGS.with(|f| f.on_battery.set(battery_forced.is_none() && on_battery_now()));
    let force_warp = std::env::var_os("ASCIIREEF_WARP").is_some();
    let gpu = match Gpu::new(force_warp) {
        Ok(g) => g,
        Err(e) => return fatal(mode, format!("no Direct3D 11 device: {e}")),
    };
    log::info(format!(
        "start {:?}, {} ({}), settings {:?}, version {}",
        mode,
        gpu.adapter,
        gpu.kind,
        settings,
        ascii_reef::VERSION
    ));
    if let Err(e) = register_class() {
        return fatal(mode, format!("RegisterClassEx failed: {e}"));
    }
    if full {
        FLAGS.with(|f| f.origin.set(cursor()));
        unsafe { ShowCursor(false) };
    }
    grace(Duration::from_millis(1500));

    let mut app = App {
        mode,
        gpu,
        views: Vec::new(),
        coins: Vec::new(),
        settings,
        music: None,
        busy: None,
        music_retry: Retry::new(MUSIC_RETRY_FIRST, MUSIC_RETRY_MOST),
        music_quiet: None,
        battery_forced: battery_forced.is_some(),
        power: Vec::new(),
        seeds: 0,
        wall: None,
        others: None,
        clock: None,
        drawn: 0.0,
        shift_every: shift_every(),
        shift_start: random_u64(SHIFT_PLACES) % SHIFT_PLACES,
        shift: None,
        span: None,
    };
    if wallpaper {
        match Wallpaper::start() {
            Ok(w) => app.wall = Some(w),
            Err(e) => return fatal(mode, format!("cannot make the tray icon's window: {e}")),
        }
    }
    let close = |mut app: App| {
        app.destroy_windows();
        if let Some(w) = app.wall.take() {
            w.end();
        }
    };
    if let Err(e) = app.create_windows() {
        close(app);
        return fatal(mode, format!("cannot create the window: {e}"));
    }
    if app.views.is_empty() {
        if !wallpaper {
            log::error("no monitors to draw on");
            return 1;
        }
        log::info("no Explorer desktop to draw on yet; trying again every second");
    }

    let timer = unsafe {
        CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
            .or_else(|_| CreateWaitableTimerExW(None, PCWSTR::null(), 0, TIMER_ALL_ACCESS.0))
    };
    let timer = match timer {
        Ok(t) => t,
        Err(e) => {
            close(app);
            return fatal(mode, format!("no timer: {e}"));
        }
    };

    let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }.map(Into::into).unwrap_or_default();
    let preview = matches!(mode, Mode::Preview(_));
    let power_now = || FLAGS.with(|f| power_reason(battery_forced, f.on_battery.get(), f.energy_saver.get()));
    let mut power = power_now();
    let mut pacer = Pacer::new(frame_rate(app.settings.frame_rate, preview, power.is_some()), Instant::now());
    log::info(format!("{} frames per second{}", pacer.fps, power.map(|why| format!(", {why}")).unwrap_or_default()));
    let started = Instant::now();
    let mut code = 0;
    let mut msg = MSG::default();
    // wallpaper: nothing to draw (and why), so wake up only for the next look
    // around, or a power or settings change
    let mut idle: Option<String> = None;
    'run: loop {
        let next = match (&app.wall, &app.music) {
            // a fade in or out behind a maximized window still goes smoothly
            (Some(w), Some(m)) if idle.is_some() && m.settling() => w.next_check.min(Instant::now() + MUSIC_STEP),
            (Some(w), _) if idle.is_some() => w.next_check,
            _ => pacer.next(),
        };
        let wait = next.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            // negative: relative, in 100 ns units
            let due = -((wait.as_nanos() / 100) as i64).max(1);
            let settings_event = app.wall.as_ref().and_then(|w| w.settings_event());
            let handles = [timer, settings_event.unwrap_or_default()];
            let count = if settings_event.is_some() { 2 } else { 1 };
            unsafe {
                let _ = SetWaitableTimer(timer, &due, 0, None, None, false);
                MsgWaitForMultipleObjectsEx(Some(&handles[..count]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                break 'run;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if let Mode::Preview(parent) = mode {
            if !unsafe { IsWindow(Some(parent)) }.as_bool() {
                break 'run;
            }
        }
        if full && FLAGS.with(|f| f.display_changed.replace(false)) {
            log::info("displays changed; making the windows again");
            grace(Duration::from_millis(1500));
            app.destroy_windows();
            if let Err(e) = app.create_windows() {
                log::error(format!("cannot create the windows again: {e}"));
                code = 1;
                break 'run;
            }
        }
        if power != power_now() {
            power = power_now();
            // the music rests for it too, in App::music
            pacer = Pacer::new(frame_rate(app.settings.frame_rate, preview, power.is_some()), Instant::now());
            log::info(format!("{}: {} frames per second", power.unwrap_or("on AC power, Energy Saver off"), pacer.fps));
            app.views.iter_mut().for_each(|v| v.fps.clear());
        }
        if wallpaper {
            let fps = app.wallpaper_tick(hinst, power.is_some());
            if app.wall.as_ref().is_some_and(|w| w.gave_up()) {
                code = fatal(
                    mode,
                    "There's no Windows desktop to draw on. The wallpaper needs Explorer as the shell.".into(),
                );
                break 'run;
            }
            // before the idle check: the music plays on behind maximized windows
            app.music(power);
            if let Some(why) = app.wallpaper_idle(power) {
                if idle.as_ref() != Some(&why) {
                    log::info(format!("nothing to draw; waiting ({why})"));
                    idle = Some(why);
                    app.views.iter_mut().for_each(|v| v.fps.clear());
                }
                // the picture holds still while paused, but a monitor that
                // hasn't drawn it yet does, and a clock on it keeps time;
                // over Remote Desktop the clock holds still too
                let clock = app.clock_text();
                let due = if wallpaper::remote() {
                    app.views.iter().any(|v| !v.covered && v.clock_shown.is_none())
                } else {
                    still_due(&app.views, &clock)
                };
                if wallpaper::on_screen() && !FLAGS.with(|f| f.display_off.get()) && due {
                    if !app.frame(0.0, 0) && !app.recover() {
                        code = 1;
                        break 'run;
                    }
                    app.views.iter_mut().for_each(|v| v.fps.clear());
                }
                continue;
            }
            if idle.is_some() || fps != pacer.fps {
                log::info(format!("drawing at {fps} frames per second"));
                idle = None;
                pacer = Pacer::new(fps, Instant::now());
                app.views.iter_mut().for_each(|v| v.fps.clear());
                continue;
            }
        }
        let now = Instant::now();
        if now < pacer.next() {
            continue;
        }
        let slots = pacer.frame(now);
        if FLAGS.with(|f| f.display_off.get()) {
            // nothing to draw, and the music rests so the PC can sleep
            if !wallpaper {
                app.music(power);
            }
            app.views.iter_mut().for_each(|v| v.fps.clear());
            continue;
        }
        if !app.frame(pacer.step(), slots) {
            if !app.recover() {
                code = 1;
                break 'run;
            }
            continue;
        }
        // after the first frame: the screen comes first
        if !wallpaper {
            app.music(power);
        }
    }

    // the screen comes back at once; the music fades out behind it
    app.hide_windows();
    let frames: Vec<u64> = app.views.iter().map(|v| v.frames).collect();
    let secs = started.elapsed().as_secs_f64();
    if let Some(m) = app.music.take() {
        log::info(format!("music at {:.1} s, playing {}", m.position(), m.is_playing()));
        m.fade_out(MUSIC_FADE_OUT);
    }
    // the desktop's own wallpaper shows again
    app.detach();
    close(app);
    unsafe {
        let _ = CloseHandle(timer);
    }
    log::info(format!("stopped after {secs:.1} s, frames per window {frames:?}"));
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gap_for_the_bezels_goes_in_at_every_seam() {
        let a = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let b = RECT { left: 1920, right: 3840, ..a };
        let c = RECT { left: 3840, right: 5760, ..a };
        assert_eq!(spread_out(&[a, b, c], 0), vec![a, b, c]);
        // three in a row: every seam adds the gap, and the reef grows by both
        let moved = spread_out(&[a, b, c], 40);
        assert_eq!(moved, vec![a, RECT { left: 1960, right: 3880, ..a }, RECT { left: 3920, right: 5840, ..a }]);
        let (reef, cols, _) = span_grid(&moved, 10);
        assert_eq!((reef.right - reef.left, cols), (5840, 584));
        // the second monitor shows the reef from past the gap on
        assert_eq!(slice_at(reef, moved[1]), (-1960, 0));
        // stacked, with a smaller one beside the lower: it moves over and
        // down with it, and the upper one touches neither seam
        let low = RECT { top: 1080, bottom: 2160, ..a };
        let small = RECT { left: 1920, top: 1080, right: 3200, bottom: 1800 };
        let moved = spread_out(&[a, low, small], 30);
        assert_eq!(
            moved,
            vec![a, RECT { top: 1110, bottom: 2190, ..a }, RECT { left: 1950, top: 1110, right: 3230, bottom: 1830 }]
        );
        // monitors apart already keep their space and gain no seam
        let far = RECT { left: 2000, right: 3920, ..a };
        assert_eq!(spread_out(&[a, far], 30), vec![a, far]);
    }

    #[test]
    fn the_status_line_and_clock_clear_a_taskbar_on_any_edge_but_the_bottom() {
        let mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let cell = (10, 20);
        let inset = |work: RECT| taskbar_inset(mon, work, cell);
        // at the bottom, or hidden: nothing moves
        assert_eq!(inset(RECT { bottom: 1032, ..mon }), HudInset::default());
        assert_eq!(inset(mon), HudInset::default());
        // 48 px at the top is 3 rows of 20 px, and a spare one; both move down
        assert_eq!(inset(RECT { top: 48, ..mon }), HudInset { status: (0, 4), clock: (0, 4) });
        // 48 px at the left is 5 columns of 10 px, and a spare one
        assert_eq!(inset(RECT { left: 48, ..mon }), HudInset { status: (6, 0), clock: (0, 0) });
        assert_eq!(inset(RECT { right: 1920 - 48, ..mon }), HudInset { status: (0, 0), clock: (6, 0) });
        // one reef across two monitors: each clears the taskbar of the monitor it's on
        let left = RECT { left: -1920, right: 0, ..mon };
        let (reef, _, _) = span_grid(&[left, mon], 10);
        let on_right = [(left, left), (mon, RECT { top: 48, ..mon })];
        assert_eq!(span_inset(reef, &on_right, cell), HudInset { status: (0, 0), clock: (0, 4) });
        let on_left = [(left, RECT { left: -1920 + 48, ..left }), (mon, mon)];
        assert_eq!(span_inset(reef, &on_left, cell), HudInset { status: (6, 0), clock: (0, 0) });
        // a status line over no monitor at all keeps its place
        assert_eq!(span_inset(reef, &[(mon, RECT { left: 48, ..mon })], cell), HudInset::default());
    }

    #[test]
    fn a_monitor_keeps_its_scene_for_the_run() {
        let mut coins = Vec::new();
        let a = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let b = RECT { left: 1920, right: 3840, ..a };
        let first = toss_for(&mut coins, a, 1);
        // views made again for it toss no more
        assert!((2..60).all(|salt| toss_for(&mut coins, a, salt) == first));
        toss_for(&mut coins, b, 3);
        assert_eq!(coins.len(), 2);
        assert!((4..60).all(|salt| toss_for(&mut coins, a, salt) == first));
        // a new run tosses again: over a few, both scenes come up
        let runs: Vec<SceneKind> = (0..60).map(|salt| toss_for(&mut Vec::new(), b, salt)).collect();
        assert!(
            runs.contains(&SceneKind::Reef)
                && runs.contains(&SceneKind::Aquarium)
                && runs.contains(&SceneKind::Forest)
                && runs.contains(&SceneKind::Surface)
        );
    }

    #[test]
    fn a_random_wallpaper_draws_another_scene_and_keeps_it() {
        let a = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let b = RECT { left: 1920, right: 3840, ..a };
        // off, or not yet an hour on screen, draws nothing new
        assert!(!rotation_due(0, 1e9));
        assert!(!rotation_due(60, 3599.0));
        assert!(rotation_due(60, 3601.0));
        let mut seen = Vec::new();
        for salt in 0..60 {
            let mut coins = vec![(b, SceneKind::Forest)];
            let was = toss_for(&mut coins, a, salt);
            let next = retoss(&mut coins, a, was, salt);
            assert_ne!(next, was);
            // a view made again for the monitor keeps the new one, and the other
            // monitor keeps its own
            assert_eq!(toss_for(&mut coins, a, salt + 1), next);
            assert_eq!(coins, vec![(b, SceneKind::Forest), (a, next)]);
            seen.push(next);
        }
        assert!(SceneKind::ALL.iter().all(|k| seen.contains(k)));
    }

    #[test]
    fn one_reef_covers_every_monitor_in_cells_of_one_size() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        // side by side at the same height: one row of cells runs across both
        let (main, right) = (r(0, 0, 1920, 1080), r(1920, 0, 3840, 1080));
        let (reef, cols, rows) = span_grid(&[main, right], 17);
        assert_eq!((reef, cols, rows), (r(0, 0, 3840, 1080), 226, 32));
        assert_eq!((slice_at(reef, main), slice_at(reef, right)), ((0, 0), (-1920, 0)));
        // the last pixel on the left monitor and the first on the right are
        // neighbors in the reef, in the same row
        let cell = |(x, y): (i32, i32), at: (i32, i32)| ((x - at.0).div_euclid(17), (y - at.1).div_euclid(34));
        assert_eq!(cell((1919, 500), slice_at(reef, main)), (112, 14));
        assert_eq!(cell((0, 500), slice_at(reef, right)), (112, 14));
        assert_eq!(cell((4, 500), slice_at(reef, right)), (113, 14));
        // a smaller monitor to the left and lower down, at another scale:
        // the reef's box starts at its left edge and the main monitor's top
        let left = r(-1280, 200, 0, 920);
        let (reef, cols, rows) = span_grid(&[main, left], 17);
        assert_eq!((reef, cols, rows), (r(-1280, 0, 1920, 1080), 189, 32));
        assert_eq!((slice_at(reef, main), slice_at(reef, left)), ((-1280, 0), (0, -200)));
        // a fish at desktop height 500 is in row 14 on either monitor
        assert_eq!(cell((1279, 300), slice_at(reef, left)).1, cell((0, 500), slice_at(reef, main)).1);
    }

    #[test]
    fn preview_never_runs_faster_than_30() {
        assert_eq!(frame_rate(30, false, false), 30);
        assert_eq!(frame_rate(60, false, false), 60);
        assert_eq!(frame_rate(60, true, false), 30);
        assert_eq!(frame_rate(30, true, false), 30);
        assert_eq!(frame_rate(144, false, false), 60);
    }

    #[test]
    fn battery_runs_at_15() {
        for (setting, preview) in [(30, false), (60, false), (60, true)] {
            assert_eq!(frame_rate(setting, preview, true), 15);
        }
    }

    #[test]
    fn eco_qos_reads_back_on() {
        // sets it on the test process, which is harmless
        assert_eq!(eco_qos().unwrap(), Some(true));
    }

    #[test]
    fn the_fps_meter_counts_frames_over_half_a_second() {
        let t0 = Instant::now();
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut m = FpsMeter::default();
        // the first frame only starts the count; 15 more in half a second is 30 fps
        for k in 0..15 {
            m.shown(at(k as f64 / 30.0));
            assert_eq!(m.fps, 0.0, "not known before half a second");
        }
        m.shown(at(0.5));
        assert!((m.fps - 30.0).abs() < 0.01, "{}", m.fps);
        // after a gap of 4 s it starts over and keeps the last reading meanwhile
        m.shown(at(4.5));
        assert!((m.fps - 30.0).abs() < 0.01, "{}", m.fps);
        for k in 1..=8 {
            m.shown(at(4.5 + k as f64 / 15.0));
        }
        assert!((m.fps - 15.0).abs() < 0.01, "{}", m.fps);
        // a monitor covered for 2 s: without the clear, its first half
        // second back would count the frames before the cover over 2.5 s
        m.clear();
        for k in 0..15 {
            m.shown(at(7.5 + k as f64 / 30.0));
            assert_eq!(m.fps, 0.0, "{}: nothing to show until a new half second is counted", k);
        }
        m.shown(at(8.0));
        assert!((m.fps - 30.0).abs() < 0.01, "{}", m.fps);
        // a stall under 3 s (a tray menu held open): the count starts over
        // instead of reading 7 frames over 3 s as 2 fps
        for k in 1..=6 {
            m.shown(at(8.0 + k as f64 / 30.0));
        }
        m.shown(at(11.0));
        assert!((m.fps - 30.0).abs() < 0.01, "{}: the last reading stays up", m.fps);
        for k in 1..=15 {
            m.shown(at(11.0 + k as f64 / 30.0));
        }
        assert!((m.fps - 30.0).abs() < 0.01, "{}", m.fps);
        // a machine that only manages 4 frames a second still gets a reading
        m.shown(at(11.75));
        m.shown(at(12.0));
        assert!((m.fps - 4.0).abs() < 0.01, "{}", m.fps);
        // and so does one at 0.8 a second, once two gaps show it's the pace
        m.shown(at(13.25));
        assert!((m.fps - 4.0).abs() < 0.01, "{}", m.fps);
        m.shown(at(14.5));
        assert!((m.fps - 0.8).abs() < 0.01, "{}", m.fps);
        m.shown(at(15.75));
        assert!((m.fps - 0.8).abs() < 0.01, "{}", m.fps);
        // a gap over a second is a stall only past 4 times the one before:
        // after 0.4 s gaps, 1.4 s still counts and 1.7 s doesn't
        for (gap, stall) in [(1.4, false), (1.7, true)] {
            let mut m = FpsMeter::default();
            for s in [0.0, 0.4, 0.8] {
                m.shown(at(s));
            }
            assert!((m.fps - 2.5).abs() < 0.01, "{}", m.fps);
            m.shown(at(0.8 + gap));
            let want = if stall { 2.5 } else { 1.0 / gap as f32 };
            assert!((m.fps - want).abs() < 0.01, "gap {gap}: {} instead of {want}", m.fps);
        }
    }

    #[test]
    fn energy_saver_saves_power_like_battery() {
        assert_eq!(power_reason(None, false, false), None);
        assert_eq!(power_reason(None, true, false), Some("on battery"));
        assert_eq!(power_reason(None, false, true), Some("Energy Saver is on"));
        assert_eq!(power_reason(None, true, true), Some("on battery"));
        // ASCIIREEF_BATTERY decides over both
        for (on_battery, saver) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(power_reason(Some(false), on_battery, saver), None);
            assert_eq!(power_reason(Some(true), on_battery, saver), Some("ASCIIREEF_BATTERY=1"));
        }
        // and the music rests for it, saying why
        let saver = power_reason(None, false, true);
        assert_eq!(music_rest(true, 60, saver, false, false, None), Some("Energy Saver is on"));
        assert_eq!(music_rest(true, 0, saver, false, false, None), Some("Energy Saver is on"));
    }

    #[test]
    fn the_wallpaper_pauses_on_battery_only_when_asked() {
        let battery = Some("on battery");
        // off (the default): saving power only lowers the frame rate
        assert_eq!(wallpaper_rest(false, false, false, false, false, battery, false), None);
        // on: it rests while saving power, saying why
        assert_eq!(
            wallpaper_rest(false, false, false, false, true, battery, false).as_deref(),
            Some("Pause on battery, on battery")
        );
        assert_eq!(
            wallpaper_rest(false, false, false, false, true, Some("Energy Saver is on"), false).as_deref(),
            Some("Pause on battery, Energy Saver is on")
        );
        // and draws again on AC
        assert_eq!(wallpaper_rest(false, false, false, false, true, None, false), None);
        // the reasons before it still come first
        assert_eq!(wallpaper_rest(true, false, false, false, true, battery, false).as_deref(), Some("no desktop"));
        assert!(
            wallpaper_rest(false, true, false, false, true, battery, false).is_some_and(|w| w.starts_with("paused"))
        );
        assert_eq!(
            wallpaper_rest(false, false, false, true, true, battery, false).as_deref(),
            Some("the displays are off")
        );
        assert_eq!(
            wallpaper_rest(false, false, false, false, false, None, true).as_deref(),
            Some("every monitor is covered")
        );
        // and it comes before covered monitors, so unplugging names the battery
        assert_eq!(
            wallpaper_rest(false, false, false, false, true, battery, true).as_deref(),
            Some("Pause on battery, on battery")
        );
        assert_eq!(
            wallpaper_rest(false, false, false, false, false, battery, true).as_deref(),
            Some("every monitor is covered")
        );
    }

    #[test]
    fn the_wallpaper_rests_over_remote_desktop() {
        assert_eq!(
            wallpaper_rest(false, false, true, false, false, None, false).as_deref(),
            Some("connected over Remote Desktop")
        );
        // it names the session before the battery or covered monitors
        assert_eq!(
            wallpaper_rest(false, false, true, false, true, Some("on battery"), true).as_deref(),
            Some("connected over Remote Desktop")
        );
        // pausing still says it's paused
        assert!(wallpaper_rest(false, true, true, false, false, None, false).is_some_and(|w| w.starts_with("paused")));
        // and back at the console it draws again
        assert_eq!(wallpaper_rest(false, false, false, false, false, None, false), None);
    }

    #[test]
    fn the_energy_saver_guid_is_the_one_in_winnt_h() {
        // {550E8400-E29B-41D4-A716-446655440000}
        assert_eq!(GUID_ENERGY_SAVER_STATUS, GUID::try_from("550E8400-E29B-41D4-A716-446655440000").unwrap());
    }

    #[test]
    fn the_music_plays_only_when_on_and_nothing_wants_quiet() {
        assert_eq!(music_rest(true, 60, None, false, false, None), None);
        assert_eq!(music_rest(true, 1, None, false, false, None), None);
        assert_eq!(music_rest(false, 60, None, false, false, None), Some("off in Settings"));
        assert_eq!(music_rest(true, 60, Some("on battery"), false, false, None), Some("on battery"));
        assert!(music_rest(true, 60, None, true, false, None).is_some_and(|w| w.contains("paused")));
        assert_eq!(music_rest(true, 60, None, false, true, None), Some("the displays are off"));
        let game = Some("a full-screen app is running");
        assert_eq!(music_rest(true, 60, None, false, false, game), game);
        // the setting wins over everything, so the log says what to change
        assert_eq!(music_rest(false, 0, Some("on battery"), true, true, game), Some("off in Settings"));
    }

    #[test]
    fn volume_0_never_opens_a_stream() {
        assert_eq!(music_rest(true, 0, None, false, false, None), Some("the volume is 0"));
        // the other reasons still show in the log at volume 0
        let game = Some("a full-screen app is running");
        assert_eq!(music_rest(true, 0, None, false, false, game), game);
        assert_eq!(music_rest(true, 0, None, false, true, None), Some("the displays are off"));
        assert_eq!(music_rest(true, 0, Some("on battery"), false, false, None), Some("on battery"));
        // App::music starts the music only when there's no reason to rest
        for bits in 0..32u32 {
            let busy = (bits & 16 != 0).then_some("busy");
            let rest = music_rest(
                bits & 1 != 0,
                0,
                (bits & 2 != 0).then_some("on battery"),
                bits & 4 != 0,
                bits & 8 != 0,
                busy,
            );
            assert!(rest.is_some(), "volume 0 would play with flags {bits:05b}");
        }
    }

    #[test]
    fn a_frame_on_time_is_a_whole_number_of_scene_steps() {
        let step = 1.0f32 / 60.0;
        for (fps, steps) in [(15u32, 4.0f32), (30, 2.0), (60, 1.0)] {
            let mut scene = ReefScene::new(60, 20, 2.0, 7);
            for frame in 0..3000 {
                let before = scene.time;
                scene.advance(1.0 / fps as f32);
                let n = ((scene.time - before) / step).round();
                assert_eq!(n, steps, "{fps} fps, frame {frame}");
            }
        }
    }

    fn ms(t: f64) -> Duration {
        Duration::from_secs_f64(t / 1000.0)
    }

    #[test]
    fn frames_on_time_move_exactly_one_frame() {
        for fps in [15u32, 30, 60] {
            let t0 = Instant::now();
            let mut p = Pacer::new(fps, t0);
            let interval = 1000.0 / fps as f64;
            for k in 1..5000u64 {
                // the timer wakes up 1% to 45% of a frame late
                let late = interval * (0.01 + 0.44 * ((k * 7919 % 13) as f64 / 12.0));
                let now = t0 + ms(k as f64 * interval + late);
                assert!(now >= p.next(), "{fps} fps frame {k} drawn before it was due");
                assert_eq!(p.frame(now), 1, "{fps} fps frame {k}");
            }
            assert_eq!(p.step(), 1.0 / fps as f32);
        }
    }

    #[test]
    fn a_slow_machine_still_moves_in_real_time() {
        // frames that take longer than the rate allows, on battery (15) and on AC,
        // down to a little under 4 frames per second at every rate
        for (fps, frame_ms) in [
            (15u32, 70.0),
            (15, 80.0),
            (15, 100.0),
            (15, 200.0),
            (15, 260.0),
            (30, 40.0),
            (30, 100.0),
            (30, 260.0),
            (60, 25.0),
            (60, 260.0),
        ] {
            let t0 = Instant::now();
            let mut p = Pacer::new(fps, t0);
            let mut scene = ReefScene::new(60, 20, 2.0, 7);
            let start = scene.time as f64;
            let mut now = t0;
            for _ in 0..(60_000.0 / frame_ms) as usize {
                now = (now + ms(frame_ms)).max(p.next());
                let slots = p.frame(now);
                move_scene(&mut scene, p.step(), slots);
                let real = now.duration_since(t0).as_secs_f64();
                let moved = scene.time as f64 - start;
                // half a frame from rounding to the grid, plus one 60 Hz step held in the scene
                let slack = 0.5 / fps as f64 + 1.0 / 60.0 + 1e-3;
                assert!(
                    (moved - real).abs() <= slack,
                    "{fps} fps, {frame_ms} ms frames: scene {moved} s, real {real} s"
                );
                assert!(p.next() > now, "the next frame is already due");
            }
        }
    }

    #[test]
    fn after_a_stall_the_scene_does_not_race_to_catch_up() {
        let t0 = Instant::now();
        let mut p = Pacer::new(60, t0);
        let now = t0 + ms(10_000.0);
        assert_eq!(p.frame(now), 18, "0.3 s at 60 fps");
        assert!(p.next() > now);
        assert_eq!(p.frame(p.next()), 1);
    }

    #[test]
    fn a_paused_wallpaper_keeps_every_monitor_current() {
        let at = |t: &str| Some(t.to_string());
        let mut views = vec![View::new(HWND::default()), View::new(HWND::default())];
        // new windows draw once, clock or not
        assert!(still_due(&views, &None));
        views.iter_mut().for_each(|v| v.clock_shown = Some(at("9:06")));
        assert!(!still_due(&views, &at("9:06")));
        // the minute changes while the second monitor is covered; the first
        // draws, and nothing more is due
        views[1].covered = true;
        assert!(still_due(&views, &at("9:07")));
        views[0].clock_shown = Some(at("9:07"));
        assert!(!still_due(&views, &at("9:07")));
        // uncovered, the second catches up
        views[1].covered = false;
        assert!(still_due(&views, &at("9:07")));
        views[1].clock_shown = Some(at("9:07"));
        assert!(!still_due(&views, &at("9:07")));
        // new settings or a new scale: the monitor draws again
        views[1].clock_shown = None;
        assert!(still_due(&views, &at("9:07")));
        views[1].clock_shown = Some(at("9:07"));
        // the clock turned off takes it off every monitor
        assert!(still_due(&views, &None));
        // every monitor covered: nothing to draw
        views.iter_mut().for_each(|v| v.covered = true);
        assert!(!still_due(&views, &at("9:08")));
    }
}
