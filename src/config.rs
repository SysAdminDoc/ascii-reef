//! The settings window, opened from Screen Saver Settings. Windows version of
//! the options sheet in Settings.swift: its options plus the wallpaper's
//! music and Pause on battery, the frame rate, the colors, the character
//! size and the scene down the left, each scene's fish and crab down the
//! middle under a tab that picks the scene, saved as soon as they change,
//! and a Done button.
//!
//! Drawn with Direct2D in a dark theme. Mouse, Tab and Shift+Tab, Up and
//! Down between items, Left and Right (Home, End, Page Up, Page Down) on the
//! sliders and the choices, Space to toggle, Enter or Escape to close.
//!
//! Screen readers see the same controls through AccessKit's UI Automation
//! provider: a tree built from the settings, the focus and the layout, sent
//! again whenever one of them changes.

use std::cell::{Cell, RefCell};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use accesskit::{
    Action, ActionData, ActionHandler, ActionRequest, ActivationHandler, Affine, Live, Node, NodeId, Orientation, Rect,
    Role, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use accesskit_windows::SubclassingAdapter;
use windows::core::{w, IInspectable, Ref, Result, BOOL, PCWSTR};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, GetSysColor, InvalidateRect, MonitorFromPoint, MonitorFromWindow,
    ScreenToClient, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT, HDC,
    HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, SYS_COLOR_INDEX,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::ViewManagement::UISettings;
use windows_numerics::{Matrix3x2, Vector2};

use ascii_reef::gpu::{grid_size, SizeStops, Theme};
use ascii_reef::SceneKind;

use crate::log;
use crate::preview::{Monitor, Preview};
use crate::settings::{char_size_from, SceneChoice, Settings, CHAR_SIZES, FISH_COUNTS, FRAME_RATES, SIZES, SPREADS};

pub(crate) const CLASS: PCWSTR = w!("AsciiReefSettings");

// layout, in device independent pixels
/// one column of options
const W: f32 = 440.0;
const PAD: f32 = 28.0;
const TRACK_L: f32 = 180.0;
const TRACK_R: f32 = 356.0;
const ROW_TOP: f32 = 66.0;
const ROW_H: f32 = 36.0;
/// The option rows, top to bottom: the first LEFT down the left, the
/// scene's own down the middle (under the tab, Item::Shown).
const ROWS: [Item; 26] = [
    Item::Music,
    Item::WallMusic,
    Item::GiveWay,
    Item::Volume,
    Item::Status,
    Item::Clock,
    Item::Battery,
    Item::OledDrift,
    Item::Rate,
    Item::Colors,
    Item::Size,
    Item::Scene,
    Item::Span,
    Item::Fish,
    Item::Count,
    Item::Lowest,
    Item::FishSize,
    Item::Spread,
    Item::Crab,
    Item::CrabCount,
    Item::Legs,
    Item::CrabSize,
    Item::Jelly,
    Item::JellyCount,
    Item::JellySize,
    Item::Manta,
];
const LEFT: usize = 13;
const RIGHT: usize = ROWS.len() - LEFT;
const TALL: usize = if LEFT > RIGHT { LEFT } else { RIGHT };
const H: f32 = ROW_TOP + ROW_H * TALL as f32 + 72.0;
/// The options alone, in their two columns.
const NARROW: f32 = 2.0 * W;
/// The live scene goes beside the options, in a box this wide at most and
/// the window gets this much wider.
const SCENE_L: f32 = NARROW;
const SCENE_W: f32 = 400.0;
const SCENE_TOP: f32 = ROW_TOP + 6.0;
/// with room under it for the line about its characters
const SCENE_BOTTOM: f32 = H - 72.0 - 28.0;
const WIDE: f32 = SCENE_L + SCENE_W + PAD;
/// One column, where Windows' text size leaves no room for two: the
/// scene's options go under the rest, after their tab, and the window
/// scrolls.
const ONE: f32 = W;
const H1: f32 = ROW_TOP + ROW_H * (ROWS.len() + 1) as f32 + 72.0;
/// The most Windows' Text size setting goes up to.
const MOST_TEXT: f32 = 2.25;
/// On a screen too small for the window, everything is drawn smaller, down
/// to this with the scene; below it, the scene is left out instead when
/// that lets the options be drawn bigger (on a narrow screen, not a short one).
const LEAST_ZOOM: f32 = 0.8;

// Catppuccin Mocha, with the clownfish's orange as the accent
const BASE: u32 = 0x1e1e2e;
const SURFACE0: u32 = 0x313244;
const SURFACE1: u32 = 0x45475a;
const SURFACE2: u32 = 0x585b70;
const OVERLAY0: u32 = 0x6c7086;
const OVERLAY1: u32 = 0x7f849c;
const SUBTEXT: u32 = 0xa6adc8;
const TEXT: u32 = 0xcdd6f4;
const RED: u32 = 0xf38ba8;
const ACCENT: u32 = 0xff7e1a;
const ACCENT_HOT: u32 = 0xff9640;
const ACCENT_DOWN: u32 = 0xe66c10;

/// What each part of the window is drawn in: the dark theme above, or the
/// system's colors when a Windows contrast theme is on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Palette {
    contrast: bool,
    back: D2D1_COLOR_F,
    text: D2D1_COLOR_F,
    /// slider values and the choices not picked
    quiet: D2D1_COLOR_F,
    /// anything turned off, and the mark at the usual size
    dim: D2D1_COLOR_F,
    footer: D2D1_COLOR_F,
    error: D2D1_COLOR_F,
    logo: D2D1_COLOR_F,
    /// behind the row under the mouse
    wash: D2D1_COLOR_F,
    /// behind a choice under the mouse
    hot: D2D1_COLOR_F,
    /// an empty checkbox and the strip behind the choices
    field: D2D1_COLOR_F,
    edge: D2D1_COLOR_F,
    edge_hot: D2D1_COLOR_F,
    /// around the strip of choices (the dark theme doesn't need one)
    outline: D2D1_COLOR_F,
    track: D2D1_COLOR_F,
    track_off: D2D1_COLOR_F,
    /// a turned off slider's fill and knob
    off: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    accent_hot: D2D1_COLOR_F,
    accent_down: D2D1_COLOR_F,
    /// text and ticks on the accent
    on_accent: D2D1_COLOR_F,
    focus: D2D1_COLOR_F,
    focus_row: D2D1_COLOR_F,
}

impl Palette {
    fn dark() -> Palette {
        Palette {
            contrast: false,
            back: rgb(BASE),
            text: rgb(TEXT),
            quiet: rgb(SUBTEXT),
            dim: rgb(OVERLAY0),
            footer: rgb(OVERLAY1),
            error: rgb(RED),
            logo: rgba(ACCENT, 0.85),
            wash: rgba(SURFACE0, 0.6),
            hot: rgb(SURFACE1),
            field: rgb(SURFACE0),
            edge: rgb(SURFACE2),
            edge_hot: rgb(OVERLAY1),
            outline: rgba(BASE, 0.0),
            track: rgb(SURFACE1),
            track_off: rgb(SURFACE0),
            off: rgb(SURFACE2),
            accent: rgb(ACCENT),
            accent_hot: rgb(ACCENT_HOT),
            accent_down: rgb(ACCENT_DOWN),
            on_accent: rgb(BASE),
            focus: rgba(ACCENT, 0.9),
            focus_row: rgba(ACCENT, 0.8),
        }
    }

    /// The contrast theme's own colors, read through `color` (GetSysColor):
    /// window and window text, gray text for what's off, highlight and
    /// highlight text for what's picked. No washes, so hovering can't hide text.
    fn system(color: impl Fn(SYS_COLOR_INDEX) -> u32) -> Palette {
        let c = |i| colorref(color(i));
        let (window, text, gray) = (c(COLOR_WINDOW), c(COLOR_WINDOWTEXT), c(COLOR_GRAYTEXT));
        let (highlight, on_highlight) = (c(COLOR_HIGHLIGHT), c(COLOR_HIGHLIGHTTEXT));
        let none = D2D1_COLOR_F { a: 0.0, ..window };
        Palette {
            contrast: true,
            back: window,
            text,
            quiet: text,
            dim: gray,
            footer: text,
            error: text,
            logo: text,
            wash: none,
            hot: none,
            field: window,
            edge: text,
            edge_hot: highlight,
            outline: text,
            track: text,
            track_off: gray,
            off: gray,
            accent: highlight,
            accent_hot: highlight,
            accent_down: highlight,
            on_accent: on_highlight,
            focus: text,
            focus_row: text,
        }
    }

    /// The system's colors when a contrast theme is on (or
    /// ASCIIREEF_CONTRAST=1 asks for them), the dark theme otherwise.
    fn current() -> Palette {
        if high_contrast() || std::env::var("ASCIIREEF_CONTRAST").is_ok_and(|v| v == "1") {
            Palette::system(|i| unsafe { GetSysColor(i) })
        } else {
            Palette::dark()
        }
    }
}

/// HIGHCONTRASTW, kept here: the windows crate has it behind the large
/// Win32_UI_Accessibility feature.
#[repr(C)]
struct HighContrast {
    size: u32,
    flags: u32,
    scheme: *mut u16,
}

const HCF_HIGHCONTRASTON: u32 = 1;

fn high_contrast() -> bool {
    let mut hc =
        HighContrast { size: std::mem::size_of::<HighContrast>() as u32, flags: 0, scheme: std::ptr::null_mut() };
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.size,
            Some(&mut hc as *mut HighContrast as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_ok() && hc.flags & HCF_HIGHCONTRASTON != 0
}

/// A dark title bar to match the dark theme; the system's own in a contrast theme.
fn style_caption(hwnd: HWND, palette: &Palette) {
    let dark = BOOL((!palette.contrast) as i32);
    // COLORREF is 0x00bbggrr
    let caption = if palette.contrast {
        DWMWA_COLOR_DEFAULT
    } else {
        ((BASE & 0xff) << 16) | (BASE & 0xff00) | ((BASE >> 16) & 0xff)
    };
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const BOOL as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &caption as *const u32 as *const _, 4);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Music,
    WallMusic,
    GiveWay,
    Volume,
    Status,
    Clock,
    Battery,
    OledDrift,
    Rate,
    Colors,
    Size,
    /// which scene the screen saver and the wallpaper draw
    Scene,
    /// one reef across all the monitors
    Span,
    /// the tab over the middle column: whose options it shows, and which
    /// scene draws beside them
    Shown,
    Fish,
    Count,
    Lowest,
    FishSize,
    Spread,
    Crab,
    CrabCount,
    Legs,
    CrabSize,
    Jelly,
    JellyCount,
    JellySize,
    Manta,
    Done,
}

const ORDER: [Item; 28] = [
    Item::Music,
    Item::WallMusic,
    Item::GiveWay,
    Item::Volume,
    Item::Status,
    Item::Clock,
    Item::Battery,
    Item::OledDrift,
    Item::Rate,
    Item::Colors,
    Item::Size,
    Item::Scene,
    Item::Span,
    Item::Shown,
    Item::Fish,
    Item::Count,
    Item::Lowest,
    Item::FishSize,
    Item::Spread,
    Item::Crab,
    Item::CrabCount,
    Item::Legs,
    Item::CrabSize,
    Item::Jelly,
    Item::JellyCount,
    Item::JellySize,
    Item::Manta,
    Item::Done,
];

const CHECKBOXES: [Item; 11] = [
    Item::Music,
    Item::WallMusic,
    Item::GiveWay,
    Item::Status,
    Item::Clock,
    Item::Battery,
    Item::Span,
    Item::Fish,
    Item::Crab,
    Item::Jelly,
    Item::Manta,
];

const SLIDERS: [Item; 8] = [
    Item::Volume,
    Item::OledDrift,
    Item::Size,
    Item::Lowest,
    Item::FishSize,
    Item::Spread,
    Item::CrabSize,
    Item::JellySize,
];

const CHOICES: [Item; 8] =
    [Item::Rate, Item::Colors, Item::Scene, Item::Shown, Item::Count, Item::CrabCount, Item::Legs, Item::JellyCount];

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

fn rgba(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}

fn rgb(hex: u32) -> D2D1_COLOR_F {
    rgba(hex, 1.0)
}

/// A COLORREF (0x00bbggrr) as a color.
fn colorref(v: u32) -> D2D1_COLOR_F {
    rgb(((v & 0xff) << 16) | (v & 0xff00) | ((v >> 16) & 0xff))
}

fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// How tall the options are in a window `width` wide.
fn height(width: f32) -> f32 {
    if width < NARROW {
        H1
    } else {
        H
    }
}

/// Where `item` is in a window `width` wide (NARROW, WIDE with the scene,
/// or ONE column): the options every scene shares down the left, the
/// scene's own down the middle under their tab (in one column, below the
/// rest), Done in the bottom right corner.
fn row(item: Item, width: f32) -> D2D_RECT_F {
    if item == Item::Done {
        let h = height(width);
        return rect(width - PAD - 92.0, h - 22.0 - 34.0, width - PAD, h - 22.0);
    }
    let i = ROWS.iter().position(|&i| i == item);
    if width < NARROW {
        let k = match i {
            Some(i) if i < LEFT => i,
            Some(i) => i + 1,
            None => LEFT,
        } as f32;
        return rect(16.0, ROW_TOP + ROW_H * k, W - 16.0, ROW_TOP + ROW_H * (k + 1.0));
    }
    let Some(i) = i else {
        return rect(W + 16.0, 17.0, 2.0 * W - 16.0, 17.0 + ROW_H);
    };
    let (x, k) = if i < LEFT { (0.0, i) } else { (W, i - LEFT) };
    let k = k as f32;
    rect(x + 16.0, ROW_TOP + ROW_H * k, x + W - 16.0, ROW_TOP + ROW_H * (k + 1.0))
}

/// Where `item`'s column starts in a window `width` wide: 0 on the left,
/// W in the middle.
fn column(item: Item, width: f32) -> f32 {
    row(item, width).left - 16.0
}

/// Whether `item` can be changed with settings `s` while the middle column
/// shows scene `shown`'s options: what's only for the music, the fish or
/// the crab is grayed out without them, the spread of sizes with one fish,
/// and the fish's lowest level in the aquarium (its fish swim the whole tank).
fn live(s: &Settings, shown: SceneKind, item: Item) -> bool {
    let r = s.options(shown);
    match item {
        Item::Volume => s.music || s.wallpaper_music,
        Item::GiveWay => s.wallpaper_music,
        Item::Lowest => r.fish && shown == SceneKind::Reef,
        Item::Count | Item::FishSize => r.fish,
        Item::Spread => r.fish && r.fish_count > 1,
        Item::Crab => shown != SceneKind::Forest && shown != SceneKind::Surface,
        Item::CrabCount | Item::Legs | Item::CrabSize => {
            r.crab && shown != SceneKind::Forest && shown != SceneKind::Surface
        }
        Item::JellyCount | Item::JellySize => r.jelly,
        _ => true,
    }
}

/// The item `step` places from `from` in the tab order (back for a
/// negative step), passing over the ones grayed out.
fn next_focus(s: &Settings, shown: SceneKind, from: Item, step: isize) -> Item {
    let n = ORDER.len() as isize;
    let mut i = ORDER.iter().position(|&x| x == from).unwrap_or(0) as isize;
    for _ in 0..n {
        i = (i + step).rem_euclid(n);
        if live(s, shown, ORDER[i as usize]) {
            break;
        }
    }
    ORDER[i as usize]
}

/// A slider's value as it reads: percent, the sizes signed next to the
/// usual one, the spread either way.
fn shown(item: Item, v: i32) -> String {
    match item {
        Item::OledDrift if v == 0 => "Off".to_string(),
        Item::OledDrift => format!("{:.1} ch", v as f32 / 10.0),
        Item::FishSize | Item::CrabSize | Item::JellySize if v > 0 => format!("+{v}%"),
        Item::FishSize | Item::CrabSize | Item::JellySize if v < 0 => format!("\u{2212}{}%", -v),
        Item::Spread if v > 0 => format!("\u{b1}{v}%"),
        _ => format!("{v}%"),
    }
}

/// The value a slider takes from the mouse at `v`: the sizes go in fives,
/// so the usual size is easy to hit.
fn snap(item: Item, v: f32) -> i32 {
    match item {
        Item::FishSize | Item::CrabSize | Item::JellySize => (v / 5.0).round() as i32 * 5,
        _ => v.round() as i32,
    }
}

/// The scene's box for monitor `m`: that monitor's shape, as big as fits
/// beside the options.
fn scene_box(m: Monitor) -> D2D_RECT_F {
    let aspect = m.w.max(1) as f32 / m.h.max(1) as f32;
    let most = SCENE_BOTTOM - SCENE_TOP;
    let (w, h) = if SCENE_W / aspect > most { (most * aspect, most) } else { (SCENE_W, SCENE_W / aspect) };
    rect(SCENE_L, SCENE_TOP, SCENE_L + w, SCENE_TOP + h)
}

/// How the window fits a work area of `area` pixels at `dpi`, with `frame`
/// pixels of title bar and borders round it: whether the scene goes beside
/// the options, and how much smaller than usual everything is drawn (1 when
/// it all fits).
fn fit(area: (i32, i32), frame: (i32, i32), dpi: u32) -> (bool, f32) {
    let k = dpi.max(96) as f32 / 96.0;
    let across = |w: f32| (area.0 - frame.0) as f32 / (w * k);
    let down = (area.1 - frame.1) as f32 / (H * k);
    let (wide, narrow) = (across(WIDE).min(down).min(1.0), across(NARROW).min(down).min(1.0));
    // The scene goes only where the width is what makes everything small:
    // leaving it out has to draw the options a good deal bigger (on a short
    // screen the height sets the size either way), or the wide window has
    // to be too wide even at half size.
    let keep = wide >= LEAST_ZOOM || (across(WIDE) >= 0.5 && narrow < wide * 1.1);
    if keep {
        (true, wide.max(0.5))
    } else {
        (false, narrow.max(0.5))
    }
}

/// The window's layout for a work area of `area` pixels at `dpi`, with
/// `frame` pixels round it, at Windows' text size `text` (1 to 2.25): how
/// wide it is (WIDE, NARROW or ONE) and the zoom. At the usual text size
/// that's `fit`'s. A bigger one draws everything that much bigger, so no
/// label outgrows its row: the scene goes first, then the second column,
/// and the window scrolls where it's taller than the screen. Only one
/// column too wide for the screen is drawn smaller, down to half size.
fn layout(area: (i32, i32), frame: (i32, i32), dpi: u32, text: f32) -> (f32, f32) {
    if text <= 1.0 {
        let (wide, zoom) = fit(area, frame, dpi);
        return (if wide { WIDE } else { NARROW }, zoom);
    }
    let k = dpi.max(96) as f32 / 96.0 * text;
    let across = |w: f32| (area.0 - frame.0) as f32 / (w * k);
    if across(WIDE) >= 1.0 && (area.1 - frame.1) as f32 >= H * k {
        (WIDE, text)
    } else if across(NARROW) >= 1.0 {
        (NARROW, text)
    } else {
        (ONE, (text * across(ONE)).clamp(0.5, text))
    }
}

/// Where the scene row's segments start: right after its short label, since
/// its five names don't fit from TRACK_L.
const SCENE_LEFT: f32 = 104.0;
/// Their shares of the row, each about its name's width and some room:
/// Reef, Aquarium, Forest, Surface, Random.
const SCENE_SHARES: [f32; 5] = [45.0, 72.0, 56.0, 62.0, 68.0];

/// Segment `i` of `n` in a choice row of a window `width` wide;
/// `segment(item, width, 0, 1)` is the whole control. They share the row
/// evenly from TRACK_L, but for the scene's (SCENE_SHARES).
fn segment(item: Item, width: f32, i: usize, n: usize) -> D2D_RECT_F {
    let (x, y) = (column(item, width), mid(&row(item, width)));
    let scene = item == Item::Scene;
    let left = x + if scene { SCENE_LEFT } else { TRACK_L };
    let all = x + W - PAD - left;
    let (l, w) = if scene && n == SCENE_SHARES.len() {
        let k = all / SCENE_SHARES.iter().sum::<f32>();
        (left + k * SCENE_SHARES[..i].iter().sum::<f32>(), k * SCENE_SHARES[i])
    } else {
        let w = all / n as f32;
        (left + w * i as f32, w)
    };
    rect(l, y - 13.0, l + w, y + 13.0)
}

fn mid(r: &D2D_RECT_F) -> f32 {
    (r.top + r.bottom) / 2.0
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// What a row says, on screen and to screen readers.
fn label(item: Item) -> &'static str {
    match item {
        Item::Music => "Play music in the screen saver",
        Item::WallMusic => "Play music on the wallpaper",
        Item::GiveWay => "Quiet while other apps play sound",
        Item::Volume => "Volume",
        Item::Status => "Show the status line",
        Item::Clock => "Show the time",
        Item::Battery => "Pause the wallpaper on battery",
        Item::OledDrift => "OLED drift",
        Item::Rate => "Frame rate",
        Item::Colors => "Colors",
        Item::Size => "Character size",
        Item::Scene => "Scene",
        Item::Span => "One reef across all monitors",
        Item::Shown => "Options for",
        Item::Fish => "Show the fish",
        Item::Count => "How many",
        Item::Lowest => "Fish's lowest",
        Item::FishSize => "Fish size",
        Item::Spread => "Size spread",
        Item::Crab => "Show the crab",
        Item::CrabCount => "Crabs",
        Item::Legs => "Crab's legs",
        Item::CrabSize => "Crab size",
        Item::Jelly => "Show jellyfish",
        Item::JellyCount => "Jellyfish",
        Item::JellySize => "Jellyfish size",
        Item::Manta => "Show manta rays",
        Item::Done => "Done",
    }
}

/// A check box row's state with settings `s` while the middle column shows
/// scene `shown`'s options, or None for other rows.
fn checked(s: &Settings, shown: SceneKind, item: Item) -> Option<bool> {
    let o = s.options(shown);
    match item {
        Item::Music => Some(s.music),
        Item::WallMusic => Some(s.wallpaper_music),
        Item::GiveWay => Some(s.wallpaper_music_gives_way),
        Item::Status => Some(s.status_line),
        Item::Clock => Some(s.clock),
        Item::Battery => Some(s.pause_on_battery),
        Item::Span => Some(s.span),
        Item::Fish => Some(o.fish),
        Item::Crab => Some(o.crab),
        Item::Jelly => Some(o.jelly),
        Item::Manta => Some(o.manta),
        _ => None,
    }
}

/// The character size as it draws with `stops`: a size saved by v1.1.0 may
/// sit between two of them.
fn drawn_size(stops: &SizeStops, size: u32) -> u32 {
    stops.stops[stops.index(size)]
}

/// A slider row's value and range, as `checked`, with the character size at
/// `size` (`drawn_size`), or None for other rows.
fn slider(s: &Settings, shown: SceneKind, item: Item, size: u32) -> Option<(i32, i32, i32)> {
    let o = s.options(shown);
    match item {
        Item::Volume => Some((s.volume as i32, 0, 100)),
        Item::OledDrift => Some((s.oled_drift as i32, 0, 100)),
        Item::Lowest => Some((o.lowest as i32, 0, 100)),
        Item::FishSize => Some((o.fish_size, *SIZES.start(), *SIZES.end())),
        Item::CrabSize => Some((o.crab_size, *SIZES.start(), *SIZES.end())),
        Item::JellySize => Some((o.jelly_size, *SIZES.start(), *SIZES.end())),
        Item::Spread => Some((o.fish_spread as i32, *SPREADS.start() as i32, *SPREADS.end() as i32)),
        Item::Size => Some((size as i32, *CHAR_SIZES.start() as i32, *CHAR_SIZES.end() as i32)),
        _ => None,
    }
}

/// The chosen segment of a choice row and how many it has, as `checked`;
/// (0, 0) for other rows.
fn choice(s: &Settings, shown: SceneKind, item: Item) -> (usize, usize) {
    match item {
        Item::Rate => (FRAME_RATES.iter().position(|&r| r == s.frame_rate).unwrap_or(0), FRAME_RATES.len()),
        Item::Colors => (s.theme.index() as usize, Theme::ALL.len()),
        Item::Scene => (s.scene.segment(), SceneChoice::ALL.len()),
        Item::Shown => (
            match shown {
                SceneKind::Reef => 0,
                SceneKind::Aquarium => 1,
                SceneKind::Forest => 2,
                SceneKind::Surface => 3,
            },
            4,
        ),
        Item::Count => {
            let n = s.options(shown).fish_count;
            (n.saturating_sub(*FISH_COUNTS.start()) as usize, FISH_COUNTS.count())
        }
        Item::CrabCount => {
            let n = s.options(shown).crab_count;
            (n.saturating_sub(*FISH_COUNTS.start()) as usize, FISH_COUNTS.count())
        }
        Item::JellyCount => {
            let n = s.options(shown).jelly_count;
            (n.saturating_sub(*FISH_COUNTS.start()) as usize, FISH_COUNTS.count())
        }
        Item::Legs => (if s.options(shown).outlined_legs { 0 } else { 1 }, 2),
        _ => (0, 0),
    }
}

/// The names on a choice row's segments; none for other rows.
fn choice_names(item: Item) -> Vec<String> {
    match item {
        Item::Rate => FRAME_RATES.iter().map(|fps| format!("{fps} fps")).collect(),
        Item::Colors => Theme::ALL.iter().map(|t| t.name().to_string()).collect(),
        Item::Scene => ["Reef", "Aquarium", "Forest", "Surface", "Random"].map(String::from).to_vec(),
        Item::Shown => ["Reef", "Aquarium", "Forest", "Surface"].map(String::from).to_vec(),
        Item::Count | Item::CrabCount | Item::JellyCount => FISH_COUNTS.map(|n| n.to_string()).collect(),
        Item::Legs => ["Outlined", "Strokes"].map(String::from).to_vec(),
        _ => Vec::new(),
    }
}

/// The line left of Done: the version, or that the settings weren't saved.
fn footer(error: bool) -> String {
    if error {
        "Couldn't save the settings (see the log)".to_string()
    } else {
        format!("Version {}", ascii_reef::VERSION)
    }
}

/// The line under the scene for monitor `m`, and where it goes.
fn chars_line(m: Monitor, char_size: u32) -> (String, D2D_RECT_F) {
    let b = scene_box(m);
    let (cols, rows, _) = grid_size(m.w, m.h, m.scale, char_size as f64 / 100.0);
    (
        format!("{cols} by {rows} characters on this monitor"),
        rect(b.left, b.bottom + 6.0, SCENE_L + SCENE_W, b.bottom + 28.0),
    )
}

/// The number a screen reader's SetValue asks for: a number, or text such as
/// "40%", "+50%", "\u{2212}95%" or "\u{b1}20%" as the sliders read.
fn asked_value(data: Option<&ActionData>) -> Option<f64> {
    let x: f64 = match data? {
        ActionData::NumericValue(x) => *x,
        ActionData::Value(s) => {
            let s = s.trim().trim_end_matches('%').trim_start_matches(['+', '\u{b1}']).replace('\u{2212}', "-");
            s.trim().parse().ok()?
        }
        _ => return None,
    };
    x.is_finite().then_some(x)
}

// The screen readers' node ids: the window, the footer, the line under the
// scene and the middle column's group, one per item from 10 in the tab
// order, and a choice row's segments from its item's id times 100.
const WINDOW_ID: NodeId = NodeId(1);
const FOOTER_ID: NodeId = NodeId(2);
const CHARS_ID: NodeId = NodeId(3);
const MIDDLE_ID: NodeId = NodeId(4);

fn item_id(item: Item) -> NodeId {
    NodeId(10 + ORDER.iter().position(|&i| i == item).unwrap_or(0) as u64)
}

fn segment_id(item: Item, i: usize) -> NodeId {
    NodeId(item_id(item).0 * 100 + i as u64)
}

/// The item, and the segment of a choice row, that node `id` stands for.
fn access_target(id: NodeId) -> Option<(Item, Option<usize>)> {
    ORDER.into_iter().find_map(|item| {
        if id == item_id(item) {
            Some((item, None))
        } else {
            (0..choice_names(item).len()).find(|&i| id == segment_id(item, i)).map(|i| (item, Some(i)))
        }
    })
}

/// What screen readers are told about the window, taken from its state by
/// `Ui::access`; a new tree goes out only when this changes.
#[derive(Clone, Copy, PartialEq)]
struct Access {
    s: Settings,
    shown: SceneKind,
    focus: Item,
    error: bool,
    /// NARROW, WIDE with the scene, or ONE column
    width: f32,
    dpi: f32,
    /// how far down the options are scrolled, in DIPs
    scroll: f32,
    monitor: Monitor,
}

/// The whole window for screen readers: every control in the tab order, the
/// middle column's in a group named for the scene they're for, the line
/// under the scene and the footer. Bounds are in DIPs, and the window's
/// transform scales them to its pixels.
fn access_tree(a: &Access) -> TreeUpdate {
    let bounds = |r: D2D_RECT_F| Rect::new(r.left.into(), r.top.into(), r.right.into(), r.bottom.into());
    let size = drawn_size(&SizeStops::new(a.monitor.w, a.monitor.h, a.monitor.scale), a.s.char_size);
    let mut nodes = Vec::new();
    let (mut children, mut middle) = (Vec::new(), Vec::new());
    for item in ORDER {
        let live = live(&a.s, a.shown, item);
        let mut node = if let Some(on) = checked(&a.s, a.shown, item) {
            let mut n = Node::new(Role::CheckBox);
            n.set_toggled(Toggled::from(on));
            n.add_action(Action::Click);
            n
        } else if let Some((v, lo, hi)) = slider(&a.s, a.shown, item, size) {
            let mut n = Node::new(Role::Slider);
            n.set_numeric_value(v.into());
            n.set_min_numeric_value(lo.into());
            n.set_max_numeric_value(hi.into());
            // as the keys move it; a step on the character size goes on to
            // the next size that draws differently (`access_action`)
            let (small, page) = Ui::steps(item);
            n.set_numeric_value_step(small.into());
            n.set_numeric_value_jump(page.into());
            n.set_value(shown(item, v));
            n.set_orientation(Orientation::Horizontal);
            n.add_action(Action::Increment);
            n.add_action(Action::Decrement);
            n.add_action(Action::SetValue);
            n
        } else if item == Item::Done {
            let mut n = Node::new(Role::Button);
            n.add_action(Action::Click);
            n
        } else {
            let (chosen, count) = choice(&a.s, a.shown, item);
            let mut n = Node::new(Role::RadioGroup);
            // AccessKit takes the set's size from the group and counts the
            // position from 0 (UI Automation reads it from 1)
            n.set_size_of_set(count);
            for (i, name) in choice_names(item).into_iter().enumerate() {
                let mut b = Node::new(Role::RadioButton);
                b.set_label(name);
                b.set_toggled(Toggled::from(i == chosen));
                b.set_bounds(bounds(segment(item, a.width, i, count)));
                b.set_position_in_set(i);
                b.add_action(Action::Click);
                b.add_action(Action::Focus);
                b.add_action(Action::ScrollIntoView);
                if !live {
                    b.set_disabled();
                }
                n.push_child(segment_id(item, i));
                nodes.push((segment_id(item, i), b));
            }
            n
        };
        node.set_label(label(item));
        node.set_bounds(bounds(row(item, a.width)));
        node.add_action(Action::ScrollIntoView);
        // a choice row's focus is on its chosen segment, as in a radio group
        if choice_names(item).is_empty() {
            node.add_action(Action::Focus);
        }
        if !live {
            node.set_disabled();
        }
        nodes.push((item_id(item), node));
        if ROWS[LEFT..].contains(&item) {
            middle.push(item_id(item));
        } else if item != Item::Done {
            children.push(item_id(item));
        }
    }

    let (top, bottom) = (row(ROWS[LEFT], a.width), row(ROWS[ROWS.len() - 1], a.width));
    let mut group = Node::new(Role::Group);
    group.set_label(format!("{} options", choice_names(Item::Shown)[choice(&a.s, a.shown, Item::Shown).0]));
    group.set_bounds(bounds(rect(top.left, top.top, bottom.right, bottom.bottom)));
    group.set_children(middle);
    nodes.push((MIDDLE_ID, group));
    children.push(MIDDLE_ID);

    if a.width > NARROW {
        let (line, place) = chars_line(a.monitor, a.s.char_size);
        let mut n = Node::new(Role::Label);
        n.set_value(line);
        n.set_bounds(bounds(place));
        nodes.push((CHARS_ID, n));
        children.push(CHARS_ID);
    }

    let done = row(Item::Done, a.width);
    let mut foot = Node::new(Role::Label);
    foot.set_value(footer(a.error));
    foot.set_bounds(bounds(rect(PAD, done.top, done.left - 8.0, done.bottom)));
    // read out when it turns to the error
    foot.set_live(Live::Polite);
    nodes.push((FOOTER_ID, foot));
    children.push(FOOTER_ID);
    children.push(item_id(Item::Done));

    let mut window = Node::new(Role::Window);
    window.set_label("ASCII Reef Settings");
    window.set_children(children);
    // no bounds: UI Automation takes the window's own rectangle, title bar
    // included, for a provider's root
    let scale = Affine::scale(f64::from(a.dpi) / 96.0);
    window.set_transform(if a.scroll > 0.0 { scale * Affine::translate((0.0, -f64::from(a.scroll))) } else { scale });
    nodes.push((WINDOW_ID, window));
    let focus = if choice_names(a.focus).is_empty() {
        item_id(a.focus)
    } else {
        segment_id(a.focus, choice(&a.s, a.shown, a.focus).0)
    };
    TreeUpdate { nodes, tree: Some(TreeInfo::new(WINDOW_ID)), tree_id: TreeId::ROOT, focus }
}

/// Posted to the window when a screen reader asks for something.
const WM_ACCESS: u32 = WM_APP + 1;

/// Posted to the window when Windows' text size changes, with the new one
/// times 1000 in wParam.
const WM_TEXT_SCALE: u32 = WM_APP + 2;

/// Windows' text size (Settings, Accessibility, Text size), 1 to 2.25.
fn text_scale(ui: &UISettings) -> f32 {
    ui.TextScaleFactor().map_or(1.0, |v| (v as f32).clamp(1.0, MOST_TEXT))
}

/// Tells window `hwnd` (as a number, so it can cross threads) that
/// Windows' text size is `text`.
fn post_text_scale(hwnd: isize, text: f32) {
    unsafe {
        let _ = PostMessageW(
            Some(HWND(hwnd as *mut _)),
            WM_TEXT_SCALE,
            WPARAM((text * 1000.0).round() as usize),
            LPARAM(0),
        );
    }
}

/// The log line about the window's layout.
fn layout_line(width: f32, zoom: f32, text: f32) -> String {
    let how = if width > NARROW {
        "with the scene beside the options"
    } else if width > ONE {
        "without the scene, the screen is too small"
    } else {
        "in one column, the screen is too small for two"
    };
    let text = if text > 1.0 { format!(", text at {:.0}%", text * 100.0) } else { String::new() };
    format!("settings window: {how} at {:.0}% of its size{text}", zoom * 100.0)
}

/// Screen reader requests, handled on the window's own thread: AccessKit may
/// call in on another one.
static REQUESTS: Mutex<Vec<ActionRequest>> = Mutex::new(Vec::new());

/// Queues a request and wakes the window (its handle as a number, so it can
/// cross threads).
struct Requests(isize);

impl ActionHandler for Requests {
    fn do_action(&mut self, request: ActionRequest) {
        REQUESTS.lock().unwrap_or_else(PoisonError::into_inner).push(request);
        unsafe {
            let _ = PostMessageW(Some(HWND(self.0 as *mut _)), WM_ACCESS, WPARAM(0), LPARAM(0));
        }
    }
}

thread_local! {
    /// The first tree couldn't be built (the state was busy), so the next
    /// update has to send it whole.
    static ACCESS_STALE: Cell<bool> = const { Cell::new(false) };
}

/// Builds the first tree when a screen reader first asks for the window.
struct FirstTree;

impl ActivationHandler for FirstTree {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let tree = UI.with(|u| {
            let mut g = u.try_borrow_mut().ok()?;
            let ui = g.as_mut()?;
            let a = ui.access();
            ui.access_from = Some(a);
            Some(access_tree(&a))
        });
        if tree.is_none() {
            ACCESS_STALE.with(|s| s.set(true));
        }
        tree
    }
}

struct Formats {
    title: IDWriteTextFormat,
    body: IDWriteTextFormat,
    value: IDWriteTextFormat,
    small: IDWriteTextFormat,
    button: IDWriteTextFormat,
    choice: IDWriteTextFormat,
    mono: IDWriteTextFormat,
}

fn format(
    dw: &IDWriteFactory,
    family: PCWSTR,
    weight: DWRITE_FONT_WEIGHT,
    size: f32,
    align: DWRITE_TEXT_ALIGNMENT,
) -> Result<IDWriteTextFormat> {
    unsafe {
        let f = dw.CreateTextFormat(
            family,
            None::<&IDWriteFontCollection>,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-us"),
        )?;
        f.SetTextAlignment(align)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(f)
    }
}

impl Formats {
    fn new(dw: &IDWriteFactory) -> Result<Formats> {
        let ui = w!("Segoe UI");
        Ok(Formats {
            title: format(dw, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 20.0, DWRITE_TEXT_ALIGNMENT_LEADING)?,
            body: format(dw, ui, DWRITE_FONT_WEIGHT_NORMAL, 14.0, DWRITE_TEXT_ALIGNMENT_LEADING)?,
            value: format(dw, ui, DWRITE_FONT_WEIGHT_NORMAL, 13.0, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
            small: format(dw, ui, DWRITE_FONT_WEIGHT_NORMAL, 12.0, DWRITE_TEXT_ALIGNMENT_LEADING)?,
            button: format(dw, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.0, DWRITE_TEXT_ALIGNMENT_CENTER)?,
            choice: format(dw, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.0, DWRITE_TEXT_ALIGNMENT_CENTER)?,
            mono: format(dw, w!("Cascadia Mono"), DWRITE_FONT_WEIGHT_NORMAL, 15.0, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
        })
    }
}

/// What a message handler wants done once the state is no longer borrowed
/// (these calls send messages of their own).
enum After {
    Nothing,
    Close,
    Move(RECT),
    /// the window's new rectangle for a new text size, and whether the
    /// scene goes beside the options
    Relayout(RECT, bool),
}

struct Ui {
    hwnd: HWND,
    owner: Option<HWND>,
    d2d: ID2D1Factory,
    fonts: Formats,
    round: ID2D1StrokeStyle,
    rt: Option<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)>,
    palette: Palette,
    s: Settings,
    /// the scene whose options the middle column shows, and which the
    /// scene beside them draws
    shown: SceneKind,
    focus: Item,
    hover: Option<Item>,
    /// the segment of a choice row under the mouse
    hover_segment: Option<usize>,
    pressed: Option<Item>,
    /// the slider following the mouse
    dragging: Option<Item>,
    keys: bool,
    tracking: bool,
    /// pixels per inch to draw at: the monitor's, times `zoom`
    dpi: f32,
    /// under 1 on a screen too small for the window, Windows' text size
    /// above it
    zoom: f32,
    /// NARROW, WIDE with the scene beside the options, or ONE column
    width: f32,
    /// Windows' text size the layout is for
    text: f32,
    /// how far down the options are scrolled, in DIPs, where they're
    /// taller than the window
    scroll: f32,
    /// the scroll bar's thumb following the mouse: where it was taken, in
    /// the window's DIPs, and the scroll then
    grab: Option<(f32, f32)>,
    /// Windows' text size, and the handler for its changes
    text_settings: Option<UISettings>,
    text_token: Option<i64>,
    /// the monitor the window was last on: the scene's outline, its line
    /// about characters and the size stops are drawn for it
    monitor: Monitor,
    error: bool,
    painted: bool,
    /// the UI Automation provider for screen readers; it answers
    /// WM_GETOBJECT itself
    access: Option<SubclassingAdapter>,
    /// what the screen readers' tree was last built from
    access_from: Option<Access>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    /// the scene beside the options, when there's room for it
    static SCENE: RefCell<Option<Preview>> = const { RefCell::new(None) };
}

/// Ticks the scene while Windows runs its own message loop to move the
/// window or show the window menu, where the loop in `open` can't.
const SCENE_TIMER: usize = 1;

impl Ui {
    fn enabled(&self, item: Item) -> bool {
        live(&self.s, self.shown, item)
    }

    /// Where a mouse message's point is in the options, scrolled.
    fn to_dip(&self, lp: LPARAM) -> (f32, f32) {
        let x = (lp.0 & 0xffff) as i16 as f32;
        let y = ((lp.0 >> 16) & 0xffff) as i16 as f32;
        let k = 96.0 / self.dpi;
        (x * k, y * k + self.scroll)
    }

    /// How tall the window's inside is, in DIPs; the whole options while
    /// it's minimized.
    fn view(&self) -> f32 {
        let mut rc = RECT::default();
        let _ = unsafe { GetClientRect(self.hwnd, &mut rc) };
        if rc.bottom <= 0 {
            return height(self.width);
        }
        rc.bottom as f32 * 96.0 / self.dpi
    }

    /// How far the options scroll: 0 when they fit.
    fn most(&self) -> f32 {
        (height(self.width) - self.view()).max(0.0)
    }

    fn scroll_to(&mut self, y: f32) {
        let y = y.clamp(0.0, self.most());
        if (y - self.scroll).abs() > 0.01 {
            self.scroll = y;
            self.hover = None;
            self.hover_segment = None;
            self.redraw();
        }
    }

    /// Scrolls so that `item` shows, with a little room round it: the
    /// first rows bring the title with them, Done the bottom.
    fn scroll_into_view(&mut self, item: Item) {
        let (r, view) = (row(item, self.width), self.view());
        if item == Item::Done {
            self.scroll_to(self.most());
        } else if r.top < self.scroll + 8.0 {
            self.scroll_to(if r.top <= ROW_TOP { 0.0 } else { r.top - 8.0 });
        } else if r.bottom > self.scroll + view - 8.0 {
            self.scroll_to(r.bottom + 8.0 - view);
        }
    }

    /// After the window's size changed: the scroll within its new reach,
    /// the focus in view.
    fn settle(&mut self) {
        self.scroll = self.scroll.clamp(0.0, self.most());
        self.scroll_into_view(self.focus);
        self.redraw();
    }

    /// The scroll bar's track and thumb, in the window's DIPs (not
    /// scrolled), when the options are taller than the window.
    fn bar(&self) -> Option<(D2D_RECT_F, D2D_RECT_F)> {
        let (all, view) = (height(self.width), self.view());
        if all <= view + 0.5 {
            return None;
        }
        let x = self.width - 11.0;
        let track = rect(x, 4.0, x + 6.0, view - 4.0);
        let len = ((track.bottom - track.top) * view / all).max(24.0);
        let top = track.top + (track.bottom - track.top - len) * self.scroll / (all - view);
        Some((track, rect(x, top, x + 6.0, top + len)))
    }

    /// Lays the window out again for Windows' text size `text`, when it
    /// changed: the size and layout it would open with, where it is.
    fn rescale(&mut self, text: f32) -> After {
        if (text - self.text).abs() < 0.005 {
            return After::Nothing;
        }
        self.text = text;
        let mon = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
        let ((ww, wh), width, zoom, area) = sized(mon, self.owner, text);
        let mut now = RECT::default();
        let _ = unsafe { GetWindowRect(self.hwnd, &mut now) };
        let x = now.left.clamp(area.left, (area.right - ww).max(area.left));
        let y = now.top.clamp(area.top, (area.bottom - wh).max(area.top));
        self.width = width;
        self.zoom = zoom;
        self.dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32 * zoom;
        if let Some((rt, _)) = &self.rt {
            unsafe { rt.SetDpi(self.dpi, self.dpi) };
        }
        self.scroll = 0.0;
        self.hover = None;
        self.hover_segment = None;
        log::info(layout_line(width, zoom, text));
        self.redraw();
        After::Relayout(RECT { left: x, top: y, right: x + ww, bottom: y + wh }, width > NARROW)
    }

    fn hit(&self, x: f32, y: f32) -> Option<Item> {
        ORDER.into_iter().find(|&i| self.enabled(i) && inside(&row(i, self.width), x, y))
    }

    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// The scene's box in client pixels.
    fn scene_place(&self, m: Monitor) -> RECT {
        let b = scene_box(m);
        let px = |v: f32| (v * self.dpi / 96.0).round() as i32;
        RECT { left: px(b.left), top: px(b.top), right: px(b.right), bottom: px(b.bottom) }
    }

    /// Show what the registry holds now; the wallpaper's tray menu writes
    /// some of the same values while this window is open.
    fn reload(&mut self) {
        let now = Settings::load();
        if now != self.s {
            self.s = now;
            self.redraw();
        }
    }

    fn save(&mut self) {
        match self.s.save() {
            Ok(()) => self.error = false,
            Err(e) => {
                log::error(format!("cannot save the settings: {e}"));
                self.error = true;
            }
        }
        self.redraw();
    }

    /// A slider row's value and range, or None for other rows.
    fn slider(&self, item: Item) -> Option<(i32, i32, i32)> {
        let size = if item == Item::Size { drawn_size(&size_stops(self.hwnd), self.s.char_size) } else { 0 };
        slider(&self.s, self.shown, item, size)
    }

    /// How far a slider moves for Left and Right (and a wheel notch), and
    /// for Page Up and Page Down: percent on the volume, the fish's lowest
    /// level, the sizes and the spread, stops on the character size.
    fn steps(item: Item) -> (i32, i32) {
        match item {
            Item::Size => (1, 3),
            Item::FishSize | Item::CrabSize | Item::JellySize => (5, 25),
            _ => (5, 10),
        }
    }

    /// The slider value `n` steps up from `v` (down for a negative `n`).
    fn step_from(&self, item: Item, v: i32, n: i32) -> i32 {
        if item != Item::Size {
            return v + n;
        }
        let stops = size_stops(self.hwnd);
        let i = stops.index(v.max(0) as u32) as i32 + n;
        stops.stops[i.clamp(0, stops.stops.len() as i32 - 1) as usize] as i32
    }

    fn set_slider(&mut self, item: Item, v: i32) {
        match item {
            Item::Volume => {
                let v = v.clamp(0, 100) as u32;
                if v != self.s.volume {
                    self.s.volume = v;
                    self.save();
                }
            }
            Item::OledDrift => {
                let v = v.clamp(0, 100) as u32;
                let v = if v < 3 { 0 } else { v.clamp(5, 100) };
                if v != self.s.oled_drift {
                    self.s.oled_drift = v;
                    self.save();
                }
            }
            Item::Lowest => {
                let v = v.clamp(0, 100) as u32;
                let o = self.s.options_mut(self.shown);
                if v != o.lowest {
                    o.lowest = v;
                    self.save();
                }
            }
            Item::FishSize | Item::CrabSize | Item::JellySize => {
                let v = v.clamp(*SIZES.start(), *SIZES.end());
                let r = self.s.options_mut(self.shown);
                let size = match item {
                    Item::FishSize => &mut r.fish_size,
                    Item::CrabSize => &mut r.crab_size,
                    _ => &mut r.jelly_size,
                };
                if v != *size {
                    *size = v;
                    self.save();
                }
            }
            Item::Spread => {
                let v = v.clamp(0, *SPREADS.end() as i32) as u32;
                let o = self.s.options_mut(self.shown);
                if v != o.fish_spread {
                    o.fish_spread = v;
                    self.save();
                }
            }
            Item::Size => {
                let stops = size_stops(self.hwnd);
                let v = stops.stops[stops.index(char_size_from(v.max(0) as u32))];
                if v != self.s.char_size {
                    self.s.char_size = v;
                    self.save();
                }
            }
            _ => {}
        }
    }

    /// The slider value under `x`; the character size takes the stop
    /// nearest to it.
    fn slider_at(&mut self, item: Item, x: f32) {
        if let Some((_, lo, hi)) = self.slider(item) {
            let k = ((x - column(item, self.width) - TRACK_L) / (TRACK_R - TRACK_L)).clamp(0.0, 1.0);
            let v = lo as f32 + k * (hi - lo) as f32;
            if item == Item::Size {
                let stops = size_stops(self.hwnd).stops;
                let off = |s: &u32| (*s as f32 - v).abs();
                let near = stops.iter().min_by(|a, b| off(a).total_cmp(&off(b))).copied().unwrap_or(100);
                self.set_slider(item, near as i32);
            } else {
                self.set_slider(item, snap(item, v));
            }
        }
    }

    /// The selected segment of a choice row, and how many it has.
    fn choice(&self, item: Item) -> (usize, usize) {
        choice(&self.s, self.shown, item)
    }

    fn choose(&mut self, item: Item, i: usize) {
        match item {
            Item::Rate => {
                let r = FRAME_RATES[i.min(FRAME_RATES.len() - 1)];
                if r != self.s.frame_rate {
                    self.s.frame_rate = r;
                    self.save();
                }
            }
            Item::Colors => {
                let t = Theme::ALL[i.min(Theme::ALL.len() - 1)];
                if t != self.s.theme {
                    self.s.theme = t;
                    self.save();
                }
            }
            Item::Scene => {
                let c = SceneChoice::ALL[i.min(SceneChoice::ALL.len() - 1)];
                if c != self.s.scene {
                    self.s.scene = c;
                    // a scene of its own brings up its options; Random keeps the tab
                    self.shown = c.kind(self.shown);
                    self.save();
                }
            }
            Item::Shown => {
                let k = match i {
                    0 => SceneKind::Reef,
                    1 => SceneKind::Aquarium,
                    2 => SceneKind::Forest,
                    _ => SceneKind::Surface,
                };
                if k != self.shown {
                    self.shown = k;
                    self.redraw();
                }
            }
            Item::Count | Item::CrabCount | Item::JellyCount => {
                let n = (*FISH_COUNTS.start() + i as u32).min(*FISH_COUNTS.end());
                let o = self.s.options_mut(self.shown);
                let count = match item {
                    Item::Count => &mut o.fish_count,
                    Item::CrabCount => &mut o.crab_count,
                    _ => &mut o.jelly_count,
                };
                if n != *count {
                    *count = n;
                    self.save();
                }
            }
            Item::Legs => {
                let outlined = i == 0;
                let o = self.s.options_mut(self.shown);
                if outlined != o.outlined_legs {
                    o.outlined_legs = outlined;
                    self.save();
                }
            }
            _ => {}
        }
    }

    fn segment_at(&self, item: Item, x: f32, y: f32) -> Option<usize> {
        let (_, n) = self.choice(item);
        (0..n).find(|&i| inside(&segment(item, self.width, i, n), x, y))
    }

    fn activate(&mut self, item: Item) -> After {
        // focus can sit on a row the tray just grayed out
        if !self.enabled(item) {
            return After::Nothing;
        }
        match item {
            Item::Music => {
                self.s.music = !self.s.music;
                self.save();
            }
            Item::WallMusic => {
                self.s.wallpaper_music = !self.s.wallpaper_music;
                self.save();
            }
            Item::GiveWay => {
                self.s.wallpaper_music_gives_way = !self.s.wallpaper_music_gives_way;
                self.save();
            }
            Item::Status => {
                self.s.status_line = !self.s.status_line;
                self.save();
            }
            Item::Clock => {
                self.s.clock = !self.s.clock;
                self.save();
            }
            Item::Battery => {
                self.s.pause_on_battery = !self.s.pause_on_battery;
                self.save();
            }
            Item::Span => {
                self.s.span = !self.s.span;
                self.save();
            }
            Item::Fish => {
                let o = self.s.options_mut(self.shown);
                o.fish = !o.fish;
                self.save();
            }
            Item::Crab => {
                let o = self.s.options_mut(self.shown);
                o.crab = !o.crab;
                self.save();
            }
            Item::Jelly => {
                let o = self.s.options_mut(self.shown);
                o.jelly = !o.jelly;
                self.save();
            }
            Item::Manta => {
                let o = self.s.options_mut(self.shown);
                o.manta = !o.manta;
                self.save();
            }
            Item::Rate
            | Item::Colors
            | Item::Scene
            | Item::Shown
            | Item::Count
            | Item::CrabCount
            | Item::JellyCount
            | Item::Legs => {
                let (i, n) = self.choice(item);
                self.choose(item, (i + 1) % n);
            }
            Item::Done => return After::Close,
            Item::Volume
            | Item::OledDrift
            | Item::Size
            | Item::Lowest
            | Item::FishSize
            | Item::Spread
            | Item::CrabSize
            | Item::JellySize => {}
        }
        After::Nothing
    }

    fn move_focus(&mut self, step: isize) {
        self.focus = next_focus(&self.s, self.shown, self.focus, step);
        self.scroll_into_view(self.focus);
        self.keys = true;
        self.redraw();
    }

    fn key(&mut self, vk: VIRTUAL_KEY) -> After {
        let item = self.focus;
        let slider = self.slider(item).filter(|_| self.enabled(item));
        let on_slider = slider.is_some();
        let (v, lo, hi) = slider.unwrap_or_default();
        let (small, page) = Ui::steps(item);
        let (chosen, choices) = self.choice(item);
        let on_choice = choices > 0 && self.enabled(item);
        match vk {
            VK_TAB => {
                let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                self.move_focus(if back { -1 } else { 1 });
            }
            VK_UP => self.move_focus(-1),
            VK_DOWN => self.move_focus(1),
            VK_LEFT if on_slider => self.set_slider(item, self.step_from(item, v, -small)),
            VK_RIGHT if on_slider => self.set_slider(item, self.step_from(item, v, small)),
            VK_NEXT if on_slider => self.set_slider(item, self.step_from(item, v, -page)),
            VK_PRIOR if on_slider => self.set_slider(item, self.step_from(item, v, page)),
            VK_HOME if on_slider => self.set_slider(item, lo),
            VK_END if on_slider => self.set_slider(item, hi),
            VK_LEFT if on_choice => self.choose(self.focus, chosen.saturating_sub(1)),
            VK_RIGHT if on_choice => self.choose(self.focus, chosen + 1),
            VK_HOME if on_choice => self.choose(self.focus, 0),
            VK_END if on_choice => self.choose(self.focus, choices - 1),
            VK_SPACE => {
                self.keys = true;
                let a = self.activate(self.focus);
                if matches!(self.focus, Item::Music | Item::WallMusic | Item::Fish | Item::Crab | Item::Jelly) {
                    self.redraw();
                }
                return a;
            }
            VK_RETURN | VK_ESCAPE => return After::Close,
            _ => return After::Nothing,
        }
        self.keys = true;
        self.redraw();
        After::Nothing
    }

    /// What screen readers are told, from the window's state (`access_tree`).
    fn access(&self) -> Access {
        Access {
            s: self.s,
            shown: self.shown,
            focus: self.focus,
            error: self.error,
            width: self.width,
            dpi: self.dpi,
            scroll: self.scroll,
            monitor: self.monitor,
        }
    }

    /// A screen reader's request: focus a row, press a check box, a segment
    /// or Done, or move a slider. A grayed out row takes none.
    fn access_action(&mut self, request: &ActionRequest) -> After {
        let Some((item, segment)) = access_target(request.target_node) else { return After::Nothing };
        if request.action == Action::ScrollIntoView {
            self.scroll_into_view(item);
            return After::Nothing;
        }
        // the tray may have changed a setting while another window was active
        self.reload();
        if !self.enabled(item) {
            return After::Nothing;
        }
        self.focus = item;
        self.scroll_into_view(item);
        self.keys = true;
        self.redraw();
        let value = self.slider(item).map(|(v, _, _)| v);
        let (small, _) = Ui::steps(item);
        match (request.action, segment, value) {
            (Action::Click, Some(i), _) => self.choose(item, i),
            (Action::Click, None, _) => return self.activate(item),
            (Action::Increment, _, Some(v)) => self.set_slider(item, self.step_from(item, v, small)),
            (Action::Decrement, _, Some(v)) => self.set_slider(item, self.step_from(item, v, -small)),
            (Action::SetValue, _, Some(v)) => {
                if let Some(x) = asked_value(request.data.as_ref()) {
                    let x = x.round() as i32;
                    self.set_slider(item, x);
                    // UI Automation steps a slider by setting its value a step
                    // on, which the character size can snap back from: then it
                    // moves one size that way, as Left and Right do
                    if item == Item::Size && x != v && self.slider(item).map(|(now, _, _)| now) == Some(v) {
                        self.set_slider(item, self.step_from(item, v, if x > v { 1 } else { -1 }));
                    }
                }
            }
            _ => {}
        }
        After::Nothing
    }

    /// What screen readers see, if it has changed since the tree was last
    /// built, or the first one couldn't be.
    fn access_update(&mut self) -> Option<Access> {
        let now = self.access();
        let stale = ACCESS_STALE.with(|s| s.replace(false));
        if !stale && self.access_from == Some(now) {
            return None;
        }
        self.access_from = Some(now);
        Some(now)
    }

    fn target(&mut self) -> Result<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)> {
        if let Some(t) = &self.rt {
            return Ok(t.clone());
        }
        // A DC render target draws into whatever device context the paint
        // message hands over. That's the one Windows redirects for
        // PrintWindow, magnifiers and Remote Desktop; an HwndRenderTarget
        // goes around it. Software, since the window is small.
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: self.dpi,
            dpiY: self.dpi,
            ..Default::default()
        };
        let rt = unsafe { self.d2d.CreateDCRenderTarget(&props)? };
        unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
        let brush = unsafe { rt.CreateSolidColorBrush(&rgb(TEXT), None)? };
        self.rt = Some((rt.clone(), brush.clone()));
        Ok((rt, brush))
    }

    /// Draws the window into `hdc`: the paint DC for WM_PAINT, the caller's
    /// for WM_PRINTCLIENT.
    fn paint(&mut self, hdc: HDC) {
        let (rt, brush) = match self.target() {
            Ok(t) => t,
            Err(e) => {
                log::error(format!("settings window: no render target: {e}"));
                return;
            }
        };
        let mut rc = RECT::default();
        let drawn = unsafe { GetClientRect(self.hwnd, &mut rc) }
            .and_then(|_| unsafe { rt.BindDC(hdc, &rc) })
            .and_then(|_| self.draw(&rt, &brush));
        match drawn {
            Ok(()) => {
                if !self.painted {
                    self.painted = true;
                    log::info(format!("settings window: first paint at {} dpi", self.dpi));
                }
            }
            Err(e) => {
                if e.code() != D2DERR_RECREATE_TARGET {
                    log::error(format!("settings window: drawing failed: {e}"));
                }
                self.rt = None;
            }
        }
    }

    fn draw(&self, rt: &ID2D1RenderTarget, brush: &ID2D1SolidColorBrush) -> Result<()> {
        let rt = rt.clone();
        let brush = brush.clone();
        unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
        let text = |s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F| unsafe {
            brush.SetColor(&c);
            rt.DrawText(&wide(s), f, &r, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        };
        let fill = |r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F| unsafe {
            brush.SetColor(&c);
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, &brush);
        };
        let stroke = |r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F, width: f32| unsafe {
            brush.SetColor(&c);
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius },
                &brush,
                width,
                None,
            );
        };
        let f = &self.fonts;
        let p = &self.palette;
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&p.back));
            rt.SetTransform(&Matrix3x2::translation(0.0, -self.scroll));
        }

        text("ASCII Reef", &f.title, rect(PAD, 16.0, 260.0, 54.0), p.text);
        text("><(((\u{ba}>", &f.mono, rect(200.0, 16.0, W - PAD, 54.0), p.logo);

        // hover wash behind a row
        for item in ROWS.into_iter().chain([Item::Shown]) {
            if (self.hover == Some(item) || self.dragging == Some(item)) && self.enabled(item) {
                fill(row(item, self.width), 8.0, p.wash);
            }
        }

        // checkboxes
        for item in CHECKBOXES {
            let on = checked(&self.s, self.shown, item).unwrap_or(false);
            let r = row(item, self.width);
            let y = mid(&r);
            let pad = column(item, self.width) + PAD;
            let live = self.enabled(item);
            let hot = live && self.hover == Some(item);
            let b = rect(pad, y - 9.0, pad + 18.0, y + 9.0);
            if on && !live {
                // an outline and a gray tick, which a contrast theme's GrayText keeps apart
                fill(b, 4.0, p.field);
                stroke(b, 4.0, p.off, 1.5);
            } else if on {
                fill(b, 4.0, if hot { p.accent_hot } else { p.accent });
                if hot && p.contrast {
                    // a contrast theme has no lighter shade to hover with
                    stroke(rect(b.left - 3.0, b.top - 3.0, b.right + 3.0, b.bottom + 3.0), 6.0, p.edge_hot, 1.5);
                }
            }
            if on {
                unsafe {
                    brush.SetColor(if live { &p.on_accent } else { &p.dim });
                    rt.DrawLine(
                        Vector2 { X: pad + 4.5, Y: y + 0.5 },
                        Vector2 { X: pad + 8.0, Y: y + 4.0 },
                        &brush,
                        2.0,
                        &self.round,
                    );
                    rt.DrawLine(
                        Vector2 { X: pad + 8.0, Y: y + 4.0 },
                        Vector2 { X: pad + 14.0, Y: y - 3.5 },
                        &brush,
                        2.0,
                        &self.round,
                    );
                }
            } else {
                fill(b, 4.0, p.field);
                stroke(
                    b,
                    4.0,
                    if hot {
                        p.edge_hot
                    } else if live {
                        p.edge
                    } else {
                        p.off
                    },
                    1.5,
                );
            }
            let right = column(item, self.width) + TRACK_R;
            text(label(item), &f.body, rect(pad + 30.0, r.top, right, r.bottom), if live { p.text } else { p.dim });
        }

        // sliders
        for item in SLIDERS {
            let Some((v, lo, hi)) = self.slider(item) else { continue };
            let r = row(item, self.width);
            let y = mid(&r);
            let x0 = column(item, self.width);
            let (left, right) = (x0 + TRACK_L, x0 + TRACK_R);
            let on = self.enabled(item);
            let at = |v: i32| left + (v - lo) as f32 / (hi - lo) as f32 * (right - left);
            let x = at(v);
            text(
                label(item),
                &f.body,
                rect(x0 + PAD + 30.0, r.top, left - 8.0, r.bottom),
                if on { p.text } else { p.dim },
            );
            fill(rect(left, y - 2.0, right, y + 2.0), 2.0, if on { p.track } else { p.track_off });
            // the sizes fill from the usual size, either way
            let sized = matches!(item, Item::FishSize | Item::CrabSize | Item::JellySize);
            let from = if sized { at(0) } else { left };
            let (a, b) = (from.min(x), from.max(x));
            fill(rect(a, y - 2.0, b.max(a + 0.1), y + 2.0), 2.0, if on { p.accent } else { p.off });
            // a mark at the usual size
            let usual = match item {
                Item::Size => Some(Settings::default().char_size as i32),
                _ if sized => Some(0),
                _ => None,
            };
            if let Some(m) = usual.map(at) {
                fill(rect(m - 1.0, y + 5.0, m + 1.0, y + 10.0), 1.0, p.dim);
            }
            let big = on && (self.hover == Some(item) || self.dragging == Some(item));
            let radius = if big { 9.0 } else { 8.0 };
            unsafe {
                let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius };
                brush.SetColor(if on { &p.text } else { &p.off });
                rt.FillEllipse(&e, &brush);
                if on {
                    brush.SetColor(&p.accent);
                    rt.DrawEllipse(&e, &brush, 2.0, None);
                }
            }
            text(
                &shown(item, v),
                &f.value,
                rect(right + 8.0, r.top, x0 + W - PAD, r.bottom),
                if on { p.quiet } else { p.dim },
            );
        }

        // choices
        for item in CHOICES {
            let names = choice_names(item);
            let r = row(item, self.width);
            let live = self.enabled(item);
            let x0 = column(item, self.width);
            text(
                label(item),
                &f.body,
                rect(x0 + PAD + 30.0, r.top, x0 + TRACK_L - 8.0, r.bottom),
                if live { p.text } else { p.dim },
            );
            let (chosen, n) = self.choice(item);
            fill(segment(item, self.width, 0, 1), 7.0, p.field);
            if p.contrast {
                stroke(segment(item, self.width, 0, 1), 7.0, if live { p.outline } else { p.off }, 1.0);
            }
            for (i, name) in names.iter().enumerate() {
                let s = segment(item, self.width, i, n);
                let inner = rect(s.left + 3.0, s.top + 3.0, s.right - 3.0, s.bottom - 3.0);
                let hot = live && self.hover == Some(item) && self.hover_segment == Some(i);
                if !live {
                    // the pick as a gray ring with gray text, which a contrast
                    // theme's GrayText keeps apart from its window color
                    if i == chosen {
                        stroke(inner, 5.0, p.off, 1.5);
                    }
                    text(name, &f.choice, s, p.dim);
                    continue;
                }
                if i == chosen {
                    fill(inner, 5.0, if hot { p.accent_hot } else { p.accent });
                } else if hot {
                    fill(inner, 5.0, p.hot);
                }
                if hot && p.contrast {
                    // just outside the fill: inside it there's no room below the
                    // descenders in "fps". The chosen one's ring is in the text
                    // color, which shows against its highlight fill.
                    let ring = rect(inner.left - 0.75, inner.top - 0.75, inner.right + 0.75, inner.bottom + 0.75);
                    stroke(ring, 5.75, if i == chosen { p.outline } else { p.edge_hot }, 1.5);
                }
                text(name, &f.choice, s, if i == chosen { p.on_accent } else { p.quiet });
            }
        }

        // Done
        {
            let r = row(Item::Done, self.width);
            let hot = self.hover == Some(Item::Done);
            let down = hot && self.pressed == Some(Item::Done);
            fill(
                r,
                8.0,
                if down {
                    p.accent_down
                } else if hot {
                    p.accent_hot
                } else {
                    p.accent
                },
            );
            if hot && p.contrast {
                // the fill can't change shade, so a ring inside it shows
                // hover, thicker while pressed
                let ring = rect(r.left + 3.0, r.top + 3.0, r.right - 3.0, r.bottom - 3.0);
                stroke(ring, 6.0, p.on_accent, if down { 2.5 } else { 1.5 });
            }
            text(label(Item::Done), &f.button, r, p.on_accent);
        }

        // the live scene's edge (the scene itself is a child window) and
        // how many characters it has
        if self.width > NARROW {
            let m = monitor(self.hwnd);
            let b = scene_box(m);
            stroke(rect(b.left - 1.0, b.top - 1.0, b.right + 1.0, b.bottom + 1.0), 2.0, p.edge, 1.0);
            let (line, place) = chars_line(m, self.s.char_size);
            text(&line, &f.small, place, p.footer);
        }

        // footer
        let r = row(Item::Done, self.width);
        let color = if self.error { p.error } else { p.footer };
        text(&footer(self.error), &f.small, rect(PAD, r.top, r.left - 8.0, r.bottom), color);

        // keyboard focus
        if self.keys {
            let r = row(self.focus, self.width);
            if self.focus == Item::Done {
                stroke(rect(r.left - 3.0, r.top - 3.0, r.right + 3.0, r.bottom + 3.0), 10.0, p.focus, 1.5);
            } else {
                stroke(rect(r.left + 1.0, r.top + 1.0, r.right - 1.0, r.bottom - 1.0), 8.0, p.focus_row, 1.5);
            }
        }

        unsafe { rt.SetTransform(&Matrix3x2::identity()) };
        if let Some((track, thumb)) = self.bar() {
            fill(track, 3.0, p.track_off);
            fill(thumb, 3.0, if self.grab.is_some() { p.quiet } else { p.dim });
        }

        unsafe { rt.EndDraw(None, None) }
    }

    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<(LRESULT, After)> {
        let zero = Some((LRESULT(0), After::Nothing));
        match msg {
            WM_PRINTCLIENT => {
                self.paint(HDC(wp.0 as *mut _));
                zero
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = unsafe { BeginPaint(self.hwnd, &mut ps) };
                if !hdc.is_invalid() {
                    self.paint(hdc);
                }
                unsafe {
                    let _ = EndPaint(self.hwnd, &ps);
                }
                zero
            }
            WM_ERASEBKGND => Some((LRESULT(1), After::Nothing)),
            // a contrast theme turned on or off, or its colors changed
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
                // the text size too, where Windows' own word of it doesn't come
                if let Some(u) = &self.text_settings {
                    post_text_scale(self.hwnd.0 as isize, text_scale(u));
                }
                let palette = Palette::current();
                if palette != self.palette {
                    log::info(format!(
                        "settings window: {}",
                        if palette.contrast { "in the system's contrast colors" } else { "in its own colors" }
                    ));
                    self.palette = palette;
                    style_caption(self.hwnd, &palette);
                    self.redraw();
                }
                None
            }
            WM_TEXT_SCALE => {
                let text = (wp.0 as f32 / 1000.0).clamp(1.0, MOST_TEXT);
                Some((LRESULT(0), self.rescale(text)))
            }
            WM_DPICHANGED => {
                // Windows' new rectangle keeps the window's size in DIPs, so
                // the zoom stays the same
                self.dpi = (wp.0 & 0xffff) as f32 * self.zoom;
                if let Some((rt, _)) = &self.rt {
                    unsafe { rt.SetDpi(self.dpi, self.dpi) };
                }
                let r = unsafe { *(lp.0 as *const RECT) };
                self.redraw();
                Some((LRESULT(0), After::Move(r)))
            }
            // onto another monitor of the same scale, which may have another
            // shape, or the monitor changed its resolution
            WM_MOVE | WM_DISPLAYCHANGE => {
                let m = monitor(self.hwnd);
                if m != self.monitor {
                    self.monitor = m;
                    self.redraw();
                }
                None
            }
            WM_MOUSEMOVE => {
                let (x, y) = self.to_dip(lp);
                if let (Some((y0, s0)), Some((track, thumb))) = (self.grab, self.bar()) {
                    let room = (track.bottom - track.top) - (thumb.bottom - thumb.top);
                    self.scroll_to(s0 + (y - self.scroll - y0) * self.most() / room.max(1.0));
                    return zero;
                }
                if !self.tracking {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    self.tracking = unsafe { TrackMouseEvent(&mut t) }.is_ok();
                }
                if let Some(item) = self.dragging {
                    self.slider_at(item, x);
                }
                let h = self.hit(x, y);
                let hs = h.and_then(|item| self.segment_at(item, x, y));
                if h != self.hover || hs != self.hover_segment {
                    self.hover = h;
                    self.hover_segment = hs;
                    self.redraw();
                }
                zero
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                if self.hover.is_some() {
                    self.hover = None;
                    self.hover_segment = None;
                    self.redraw();
                }
                zero
            }
            WM_LBUTTONDOWN => {
                let (x, y) = self.to_dip(lp);
                self.keys = false;
                // on the scroll bar: the thumb follows the mouse, brought
                // under it first by a press beside it
                if let Some((track, thumb)) = self.bar().filter(|_| x >= self.width - 16.0) {
                    let at = y - self.scroll;
                    if at < thumb.top || at >= thumb.bottom {
                        let (len, room) =
                            (thumb.bottom - thumb.top, (track.bottom - track.top) - (thumb.bottom - thumb.top));
                        self.scroll_to((at - len / 2.0 - track.top) / room.max(1.0) * self.most());
                    }
                    self.grab = Some((at, self.scroll));
                    unsafe { SetCapture(self.hwnd) };
                    self.redraw();
                    return zero;
                }
                if let Some(item) = self.hit(x, y) {
                    self.focus = item;
                    self.pressed = Some(item);
                    unsafe { SetCapture(self.hwnd) };
                    // on the track or its knob; a click on the label or the
                    // value only focuses the row
                    let x0 = column(item, self.width);
                    if self.slider(item).is_some() && (x0 + TRACK_L - 12.0..=x0 + TRACK_R + 12.0).contains(&x) {
                        self.dragging = Some(item);
                        self.slider_at(item, x);
                    }
                }
                self.redraw();
                zero
            }
            WM_LBUTTONUP => {
                let (x, y) = self.to_dip(lp);
                if self.grab.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    self.redraw();
                    return zero;
                }
                let pressed = self.pressed.take();
                let was_dragging = self.dragging.take().is_some();
                unsafe {
                    let _ = ReleaseCapture();
                }
                self.redraw();
                if !was_dragging {
                    if let Some(item) = pressed {
                        if self.hit(x, y) == Some(item) {
                            if let Some(i) = self.segment_at(item, x, y) {
                                self.choose(item, i);
                                return zero;
                            }
                            let a = self.activate(item);
                            return Some((LRESULT(0), a));
                        }
                    }
                }
                zero
            }
            WM_CAPTURECHANGED => {
                self.dragging = None;
                self.grab = None;
                self.pressed = None;
                self.redraw();
                zero
            }
            WM_MOUSEWHEEL => {
                let mut p = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: ((lp.0 >> 16) & 0xffff) as i16 as i32 };
                unsafe {
                    let _ = ScreenToClient(self.hwnd, &mut p);
                }
                let k = 96.0 / self.dpi;
                let (x, y) = (p.x as f32 * k, p.y as f32 * k + self.scroll);
                // a window that scrolls takes the wheel for that, three rows
                // a notch; the sliders still take the keys and the mouse
                if self.most() > 0.0 {
                    let notches = ((wp.0 >> 16) & 0xffff) as i16 as f32 / 120.0;
                    self.scroll_to(self.scroll - notches * 3.0 * ROW_H);
                    return zero;
                }
                // the wheel reaches this window while another one is active,
                // so the tray may have changed a setting since WM_ACTIVATE
                // read them: take it in first, or the save below undoes it
                self.reload();
                let under = ROWS.into_iter().find(|&i| self.enabled(i) && inside(&row(i, self.width), x, y));
                if let Some((item, (v, _, _))) = under.and_then(|i| self.slider(i).map(|s| (i, s))) {
                    let notches = ((wp.0 >> 16) & 0xffff) as i16 as i32 / 120;
                    self.set_slider(item, self.step_from(item, v, notches * Ui::steps(item).0));
                }
                zero
            }
            WM_KEYDOWN => {
                let a = self.key(VIRTUAL_KEY(wp.0 as u16));
                Some((LRESULT(0), a))
            }
            WM_ACTIVATE => {
                // the wallpaper's tray menu may have changed a setting while
                // this window was open; show it, and don't save over it
                if (wp.0 & 0xffff) as u32 != WA_INACTIVE {
                    self.reload();
                }
                // the default handling still gives the window the focus
                None
            }
            WM_CLOSE => Some((LRESULT(0), After::Close)),
            _ => None,
        }
    }
}

/// Sends screen readers what changed, if anything did. The events go out with
/// nothing borrowed: raising them can bring a nested WM_GETOBJECT.
fn push_access(hwnd: HWND) {
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return;
    }
    let events = UI.with(|u| {
        let mut g = u.try_borrow_mut().ok()?;
        let ui = g.as_mut()?;
        let a = ui.access_update()?;
        // built only while a screen reader is listening
        ui.access.as_mut()?.update_if_active(|| access_tree(&a))
    });
    if let Some(events) = events {
        events.raise();
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        PostQuitMessage(0);
        return LRESULT(0);
    }
    if msg == WM_ACCESS {
        // with the state busy the requests stay queued for the next one
        let after = UI.with(|u| {
            let mut g = u.try_borrow_mut().ok()?;
            let requests = std::mem::take(&mut *REQUESTS.lock().unwrap_or_else(PoisonError::into_inner));
            let ui = g.as_mut()?;
            requests.iter().map(|r| ui.access_action(r)).find(|a| matches!(a, After::Close))
        });
        if let Some(After::Close) = after {
            close(hwnd);
            return LRESULT(0);
        }
        push_access(hwnd);
        return LRESULT(0);
    }
    match msg {
        // a drag by the title bar or the window menu runs Windows' own loop
        // until it's over, so a timer keeps the scene going meanwhile
        WM_ENTERSIZEMOVE | WM_ENTERMENULOOP if has_scene() => {
            SetTimer(Some(hwnd), SCENE_TIMER, USER_TIMER_MINIMUM, None);
            log::info("settings preview: on a timer while the window moves or shows its menu");
        }
        WM_EXITSIZEMOVE | WM_EXITMENULOOP if has_scene() => {
            let _ = KillTimer(Some(hwnd), SCENE_TIMER);
            log::info("settings preview: back from the timer");
        }
        WM_TIMER if wp.0 == SCENE_TIMER => {
            // Windows rounds a timer up to its own tick (about 16 ms), so it
            // looks at the minimum while a frame is coming, which a tick
            // before its time costs next to nothing, and 4 times a second
            // while the window is minimized
            let ms = if tick_scene(hwnd).is_some() { USER_TIMER_MINIMUM } else { 250 };
            SetTimer(Some(hwnd), SCENE_TIMER, ms, None);
            return LRESULT(0);
        }
        _ => {}
    }
    // a message sent while the state is borrowed (by a call made from a
    // handler) gets the default treatment
    let handled = UI.with(|u| match u.try_borrow_mut() {
        Ok(mut g) => g.as_mut().and_then(|ui| ui.handle(msg, wp, lp)),
        Err(_) => None,
    });
    let result = match handled {
        Some((r, after)) => {
            match after {
                After::Nothing => {}
                After::Close => close(hwnd),
                After::Move(rc) => {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rc.left,
                        rc.top,
                        rc.right - rc.left,
                        rc.bottom - rc.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    settle();
                }
                After::Relayout(rc, wide) => {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rc.left,
                        rc.top,
                        rc.right - rc.left,
                        rc.bottom - rc.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    settle();
                    scene_beside(hwnd, wide);
                }
            }
            r
        }
        None => DefWindowProcW(hwnd, msg, wp, lp),
    };
    if msg != WM_NCDESTROY {
        push_access(hwnd);
    }
    result
}

/// The scroll within the window's new size (`Ui::settle`).
fn settle() {
    UI.with(|u| {
        if let Some(ui) = u.try_borrow_mut().ok().as_mut().and_then(|g| g.as_mut()) {
            ui.settle();
        }
    });
}

/// Starts the scene beside the options, or drops it (`wide` false), after
/// a new text size.
fn scene_beside(hwnd: HWND, wide: bool) {
    let place = UI.with(|u| u.try_borrow().ok()?.as_ref().map(|ui| ui.scene_place(monitor(hwnd))));
    SCENE.with(|c| {
        let Ok(mut scene) = c.try_borrow_mut() else { return };
        if !wide {
            *scene = None;
        } else if scene.is_none() {
            *scene = place.and_then(|p| {
                Preview::new(hwnd, p).map_err(|e| log::error(format!("settings preview: cannot start: {e}"))).ok()
            });
        }
    });
}

fn close(hwnd: HWND) {
    let owner = UI.with(|u| u.borrow().as_ref().and_then(|ui| ui.owner));
    unsafe {
        if let Some(o) = owner {
            // before the window goes, so the owner gets the focus back
            let _ = EnableWindow(o, true);
        }
        let _ = DestroyWindow(hwnd);
    }
}

/// The monitor the window is on, which the character size stops and the
/// scene are for.
fn monitor(hwnd: HWND) -> Monitor {
    unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let r = if GetMonitorInfoW(mon, &mut mi).as_bool() {
            mi.rcMonitor
        } else {
            RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
        };
        let (w, h) = ((r.right - r.left).max(16) as u32, (r.bottom - r.top).max(16) as u32);
        Monitor { w, h, scale: dx as f64 / 96.0 }
    }
}

/// The character size stops for the monitor the window is on: each one
/// draws different cells there.
fn size_stops(hwnd: HWND) -> SizeStops {
    let m = monitor(hwnd);
    SizeStops::new(m.w, m.h, m.scale)
}

/// The window's style. It can be minimized when nothing owns it; an owned
/// one goes with its owner.
fn style(owner: Option<HWND>) -> WINDOW_STYLE {
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
    if owner.is_some() {
        style
    } else {
        style | WS_MINIMIZEBOX
    }
}

/// The window's size in pixels, title bar and borders included, on monitor
/// `mon` at Windows' text size `text`: its layout's width, the zoom
/// (`layout`) and the monitor's work area. It's as tall as the options, or
/// as the screen where they scroll.
fn sized(mon: HMONITOR, owner: Option<HWND>, text: f32) -> ((i32, i32), f32, f32, RECT) {
    unsafe {
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let dpi = dx.max(96);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let area = mi.rcWork;
        let mut frame = RECT::default();
        let _ = AdjustWindowRectExForDpi(&mut frame, style(owner), false, WINDOW_EX_STYLE(0), dpi);
        let frame = (frame.right - frame.left, frame.bottom - frame.top);
        let (width, zoom) = layout((area.right - area.left, area.bottom - area.top), frame, dpi, text);
        let k = dpi as f32 / 96.0 * zoom;
        let tall = ((height(width) * k).round() as i32).min(area.bottom - area.top - frame.1);
        let mut r = RECT { left: 0, top: 0, right: (width * k).round() as i32, bottom: tall };
        let _ = AdjustWindowRectExForDpi(&mut r, style(owner), false, WINDOW_EX_STYLE(0), dpi);
        ((r.right - r.left, r.bottom - r.top), width, zoom, area)
    }
}

/// Where to put the window: over its owner, or in the middle of the
/// screen the pointer is on. Returns the rectangle, the layout's width and
/// the zoom (`sized`).
fn placement(owner: Option<HWND>, text: f32) -> (RECT, f32, f32) {
    unsafe {
        let mon = match owner {
            Some(o) => MonitorFromWindow(o, MONITOR_DEFAULTTONEAREST),
            None => {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)
            }
        };
        let ((ww, wh), width, zoom, area) = sized(mon, owner, text);
        let mut center = RECT::default();
        let around = match owner {
            Some(o) if GetWindowRect(o, &mut center).is_ok() => center,
            _ => area,
        };
        let x = ((around.left + around.right) / 2 - ww / 2).clamp(area.left, (area.right - ww).max(area.left));
        let y = ((around.top + around.bottom) / 2 - wh / 2).clamp(area.top, (area.bottom - wh).max(area.top));
        (RECT { left: x, top: y, right: x + ww, bottom: y + wh }, width, zoom)
    }
}

/// The scene's next frame, if it's due; when the one after is due, or None
/// while it rests.
fn scene_tick(scene: &mut Preview, hwnd: HWND) -> Option<Instant> {
    let m = monitor(hwnd);
    let (s, kind, place) = UI.with(|u| u.try_borrow().ok()?.as_ref().map(|ui| (ui.s, ui.shown, ui.scene_place(m))))?;
    let shown = unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() };
    scene.tick(&s, kind, place, m, shown, Instant::now())
}

/// Whether Settings shows the scene (it doesn't on a screen too narrow).
fn has_scene() -> bool {
    SCENE.with(|c| c.try_borrow().map(|s| s.is_some()).unwrap_or(true))
}

/// The scene's next frame if it's due (`scene_tick`), from the loop in
/// `open` or from `SCENE_TIMER`.
fn tick_scene(hwnd: HWND) -> Option<Instant> {
    SCENE.with(|c| {
        let mut scene = c.try_borrow_mut().ok()?;
        scene.as_mut().and_then(|p| scene_tick(p, hwnd))
    })
}

fn open(owner: Option<HWND>) -> Result<()> {
    let hinst: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    let icon = unsafe { LoadIconW(Some(hinst), PCWSTR(std::ptr::without_provenance(1))) }.unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        // a new size, as on a move to another scale, repaints it all
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        hInstance: hinst,
        hIcon: icon,
        hIconSm: icon,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        lpszClassName: CLASS,
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&wc) } == 0 {
        return Err(windows::core::Error::from_thread());
    }

    let d2d: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
    let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
    let fonts = Formats::new(&dwrite)?;
    let caps = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_FLAT,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 10.0,
        dashStyle: D2D1_DASH_STYLE_SOLID,
        dashOffset: 0.0,
    };
    let round = unsafe { d2d.CreateStrokeStyle(&caps, None)? };

    // Windows' text size draws it all bigger
    let text_settings = UISettings::new().ok();
    let text = text_settings.as_ref().map_or(1.0, text_scale);
    let (r, width, zoom) = placement(owner, text);
    let wide = width > NARROW;
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("ASCII Reef Settings"),
            // the scene is a child window; painting the options leaves it be
            style(owner) | WS_CLIPCHILDREN,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            owner,
            None,
            Some(hinst),
            None,
        )?
    };
    let palette = Palette::current();
    if palette.contrast {
        log::info("settings window: in the system's contrast colors");
    }
    style_caption(hwnd, &palette);
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 * zoom;
    log::info(layout_line(width, zoom, text));
    // word of a new text size comes on another thread
    let text_token = text_settings.as_ref().and_then(|u| {
        let h = hwnd.0 as isize;
        let changed = TypedEventHandler::new(move |sender: Ref<UISettings>, _: Ref<IInspectable>| {
            if let Ok(u) = sender.ok() {
                post_text_scale(h, text_scale(u));
            }
            Ok(())
        });
        u.TextScaleFactorChanged(&changed)
            .map_err(|e| log::warn(format!("settings window: no word of text size changes: {e}")))
            .ok()
    });
    let s = Settings::load();
    UI.with(|u| {
        *u.borrow_mut() = Some(Ui {
            hwnd,
            owner,
            d2d,
            fonts,
            round,
            rt: None,
            palette,
            s,
            // Random opens on the reef's
            shown: s.scene.kind(SceneKind::Reef),
            focus: Item::Done,
            hover: None,
            hover_segment: None,
            pressed: None,
            dragging: None,
            keys: false,
            tracking: false,
            dpi,
            zoom,
            width,
            text,
            scroll: 0.0,
            grab: None,
            text_settings,
            text_token,
            monitor: monitor(hwnd),
            error: false,
            painted: false,
            access: None,
            access_from: None,
        })
    });
    // before the window is shown, as AccessKit requires: it subclasses the
    // window to answer WM_GETOBJECT and follow its focus
    let access = SubclassingAdapter::new(hwnd, FirstTree, Requests(hwnd.0 as isize));
    UI.with(|u| {
        if let Some(ui) = u.borrow_mut().as_mut() {
            ui.access = Some(access);
        }
    });
    if let Some(o) = owner {
        unsafe {
            let _ = EnableWindow(o, false);
        }
    }
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }

    // the options work without the scene, so a scene that can't start is
    // only logged
    let scene = if wide {
        let place = UI.with(|u| u.borrow().as_ref().map(|ui| ui.scene_place(monitor(hwnd))));
        place.and_then(|p| {
            Preview::new(hwnd, p).map_err(|e| log::error(format!("settings preview: cannot start: {e}"))).ok()
        })
    } else {
        None
    };
    SCENE.with(|c| *c.borrow_mut() = scene);
    let timer = unsafe {
        CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
            .or_else(|_| CreateWaitableTimerExW(None, PCWSTR::null(), 0, TIMER_ALL_ACCESS.0))
    }
    .ok();
    let mut msg = MSG::default();
    'run: loop {
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                break 'run;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let next = tick_scene(hwnd);
        wait(timer, next);
    }
    let scene = SCENE.with(|c| c.borrow_mut().take());
    if let Some(p) = &scene {
        log::info(format!("settings preview: {} frames", p.frames()));
    }
    drop(scene);
    if let Some(t) = timer {
        unsafe {
            let _ = CloseHandle(t);
        }
    }
    let ui = UI.with(|u| u.borrow_mut().take());
    if let Some((u, t)) = ui.as_ref().and_then(|ui| Some((ui.text_settings.as_ref()?, ui.text_token?))) {
        let _ = u.RemoveTextScaleFactorChanged(t);
    }
    drop(ui);
    Ok(())
}

/// Until a message comes in or `next`, the scene's next frame. The high
/// resolution timer keeps the frame rate even; without one the wait rounds
/// to the system tick.
fn wait(timer: Option<HANDLE>, next: Option<Instant>) {
    let Some(next) = next else {
        unsafe {
            let _ = MsgWaitForMultipleObjectsEx(None, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
        return;
    };
    let left = next.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return;
    }
    unsafe {
        match timer {
            // negative: relative, in 100 ns units
            Some(t) if SetWaitableTimer(t, &-((left.as_nanos() / 100) as i64).max(1), 0, None, None, false).is_ok() => {
                let _ = MsgWaitForMultipleObjectsEx(Some(&[t]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            _ => {
                let ms = left.as_millis().clamp(1, u32::MAX as u128) as u32;
                let _ = MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }
}

pub fn run(owner: Option<HWND>) -> i32 {
    let owner = owner.filter(|&o| unsafe { IsWindow(Some(o)) }.as_bool());
    match open(owner) {
        Ok(()) => 0,
        Err(e) => {
            log::error(format!("cannot open the settings window: {e}"));
            crate::message_box(&format!("ASCII Reef could not open its settings window.\n\n{e}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::SceneOptions;

    /// Every color the palette draws with; a new field won't compile until it's listed.
    fn roles(p: &Palette) -> Vec<D2D1_COLOR_F> {
        let Palette {
            contrast: _,
            back,
            text,
            quiet,
            dim,
            footer,
            error,
            logo,
            wash,
            hot,
            field,
            edge,
            edge_hot,
            outline,
            track,
            track_off,
            off,
            accent,
            accent_hot,
            accent_down,
            on_accent,
            focus,
            focus_row,
        } = *p;
        vec![
            back,
            text,
            quiet,
            dim,
            footer,
            error,
            logo,
            wash,
            hot,
            field,
            edge,
            edge_hot,
            outline,
            track,
            track_off,
            off,
            accent,
            accent_hot,
            accent_down,
            on_accent,
            focus,
            focus_row,
        ]
    }

    /// A dark contrast theme, as COLORREFs (0x00bbggrr).
    fn dark_theme(i: SYS_COLOR_INDEX) -> u32 {
        if i == COLOR_WINDOW {
            0x000000
        } else if i == COLOR_WINDOWTEXT {
            0xffffff
        } else if i == COLOR_GRAYTEXT {
            0xa6a6a6
        } else if i == COLOR_HIGHLIGHT {
            0xfdb4d6
        } else if i == COLOR_HIGHLIGHTTEXT {
            0x2b2b2b
        } else {
            0x0000ff
        }
    }

    #[test]
    fn the_dark_theme_keeps_its_colors() {
        let p = Palette::dark();
        assert!(!p.contrast);
        assert_eq!(p.back, rgb(BASE));
        assert_eq!(p.text, rgb(TEXT));
        assert_eq!(p.accent, rgb(ACCENT));
        assert_eq!(p.on_accent, rgb(BASE));
        assert_eq!(p.wash, rgba(SURFACE0, 0.6));
        assert_eq!(p.focus, rgba(ACCENT, 0.9));
    }

    #[test]
    fn a_contrast_theme_draws_only_in_its_own_colors() {
        let p = Palette::system(dark_theme);
        assert!(p.contrast);
        let theme: Vec<D2D1_COLOR_F> =
            [COLOR_WINDOW, COLOR_WINDOWTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT]
                .into_iter()
                .map(|i| colorref(dark_theme(i)))
                .collect();
        for (n, c) in roles(&p).into_iter().enumerate() {
            assert!(c.a == 0.0 || theme.contains(&c), "role {n}: {c:?}");
        }
        // only the hover washes are left out
        assert_eq!(roles(&p).iter().filter(|c| c.a == 0.0).count(), 2);
        assert_eq!(p.back, rgb(0x000000));
        assert_eq!(p.text, rgb(0xffffff));
        assert_eq!(p.dim, rgb(0xa6a6a6));
        // COLORREF 0x00fdb4d6 is #d6b4fd
        assert_eq!(p.accent, rgb(0xd6b4fd));
        assert_eq!(p.on_accent, rgb(0x2b2b2b));
        assert_eq!((p.focus, p.focus_row, p.outline), (p.text, p.text, p.text));
    }

    #[test]
    fn tab_order_is_the_rows_then_done() {
        // a row left out of ORDER could be clicked but never reached with
        // Tab; the tab comes before the rows it shows
        assert_eq!(&ORDER[..LEFT], &ROWS[..LEFT]);
        assert_eq!(ORDER[LEFT], Item::Shown);
        assert_eq!(&ORDER[LEFT + 1..=ROWS.len()], &ROWS[LEFT..]);
        assert_eq!(&ORDER[ROWS.len() + 1..], &[Item::Done]);
    }

    #[test]
    fn colorrefs_are_read_blue_green_red() {
        assert_eq!(colorref(0x0000ff), rgb(0xff0000));
        assert_eq!(colorref(0x00ff00), rgb(0x00ff00));
        assert_eq!(colorref(0xff0000), rgb(0x0000ff));
        // a light theme: white window, blue highlight
        let p = Palette::system(|i| {
            if i == COLOR_WINDOW || i == COLOR_HIGHLIGHTTEXT {
                0xffffff
            } else if i == COLOR_HIGHLIGHT {
                0xd77800
            } else {
                0x000000
            }
        });
        assert_eq!(p.back, rgb(0xffffff));
        assert_eq!(p.accent, rgb(0x0078d7));
        assert_eq!(p.text, rgb(0x000000));
    }

    #[test]
    fn the_window_fits_the_screen() {
        let fits = |area: (i32, i32), frame: (i32, i32), dpi: u32, (wide, zoom): (bool, f32)| {
            let k = dpi as f32 / 96.0 * zoom;
            let w = if wide { WIDE } else { NARROW };
            w * k + frame.0 as f32 <= area.0 as f32 + 0.5 && H * k + frame.1 as f32 <= area.1 as f32 + 0.5
        };
        // plenty of room: full size, with the scene, at 100% and 125%
        assert_eq!(fit((1920, 1032), (16, 39), 96), (true, 1.0));
        assert_eq!(fit((1920, 1032), (18, 46), 120), (true, 1.0));
        // 1920 by 1080 at 150%: the scene still fits, a little smaller
        let (area, frame, dpi) = ((1920, 1032), (22, 53), 144);
        let (wide, zoom) = fit(area, frame, dpi);
        assert!(wide && zoom > 0.95 && zoom < 1.0, "{zoom}");
        assert!(fits(area, frame, dpi, (wide, zoom)));
        // 1366 by 768 at 125%: the scene still fits, smaller
        let (area, frame, dpi) = ((1366, 720), (18, 46), 120);
        let (wide, zoom) = fit(area, frame, dpi);
        assert!(wide && zoom < 1.0, "{zoom}");
        assert!(fits(area, frame, dpi, (wide, zoom)));
        // at 150% on 1366 by 768 the height holds the options within 10%
        // of the wide zoom, so the scene stays
        let (area, frame, dpi) = ((1366, 720), (22, 53), 144);
        let (wide, zoom) = fit(area, frame, dpi);
        assert!(wide && zoom < LEAST_ZOOM, "{zoom}");
        assert!(fits(area, frame, dpi, (wide, zoom)));
        // on 1280 by 768 at 150% it would draw everything so small that the
        // options go alone, as big as the height lets them
        let (area, frame, dpi) = ((1280, 720), (22, 53), 144);
        let (wide, zoom) = fit(area, frame, dpi);
        assert!(!wide && (zoom - (720.0 - 53.0) / (H * 1.5)).abs() < 1e-5, "{zoom}");
        assert!(fits(area, frame, dpi, (wide, zoom)));
        // a narrow screen: the options alone, at full size
        assert_eq!(fit((1000, 1400), (16, 39), 96), (false, 1.0));
        // narrow and short: left out only when that makes the options bigger
        // (70% of the wide window's width, 90% of its height: 90% without it)
        let area = ((WIDE * 0.7) as i32 + 16, (H * 0.9) as i32 + 39);
        let (wide, zoom) = fit(area, (16, 39), 96);
        assert!(!wide && zoom > 0.89, "{zoom}");
        // but not for a sliver: 79% with it, held to 80% by the height without it
        let area = ((WIDE * 0.79) as i32 + 16, (H * 0.8) as i32 + 39);
        let (wide, zoom) = fit(area, (16, 39), 96);
        assert!(wide && zoom < LEAST_ZOOM, "{zoom}");
        // too short for even half size, but wide enough: the scene stays, at half size
        assert_eq!(fit((1920, 672), (27, 66), 240), (true, 0.5));
        // never smaller than half size, however small the screen, and
        // without the scene once even that is too wide
        assert_eq!(fit((640, 400), (22, 53), 192), (false, 0.5));
    }

    #[test]
    fn the_scene_has_the_monitors_shape_beside_the_options() {
        let room = |b: D2D_RECT_F| {
            let done = row(Item::Done, WIDE);
            assert!(b.left >= NARROW && b.right <= WIDE - PAD + 0.01, "{b:?}");
            // its caption goes under it, above Done
            assert!(b.top >= SCENE_TOP && b.bottom + 28.0 <= done.top, "{b:?}");
            for &item in &ROWS {
                assert!(row(item, WIDE).right <= b.left);
            }
        };
        let b = scene_box(Monitor { w: 1920, h: 1080, scale: 1.0 });
        room(b);
        assert_eq!(b.right - b.left, SCENE_W);
        assert!(((b.right - b.left) / (b.bottom - b.top) - 16.0 / 9.0).abs() < 0.01);
        // a portrait monitor is as tall as fits
        let b = scene_box(Monitor { w: 1080, h: 1920, scale: 1.0 });
        room(b);
        assert_eq!(b.bottom, SCENE_BOTTOM);
        assert!(((b.right - b.left) / (b.bottom - b.top) - 9.0 / 16.0).abs() < 0.01);
        // ultrawide
        room(scene_box(Monitor { w: 5120, h: 1440, scale: 1.0 }));
    }

    #[test]
    fn done_stays_in_the_corner() {
        assert_eq!(row(Item::Done, NARROW).right, NARROW - PAD);
        assert_eq!(row(Item::Done, WIDE).right, WIDE - PAD);
        assert_eq!(row(Item::Done, WIDE).top, row(Item::Done, NARROW).top);
        // the options don't move
        assert_eq!(row(Item::Rate, WIDE), row(Item::Rate, NARROW));
        assert_eq!(row(Item::Spread, WIDE), row(Item::Spread, NARROW));
    }

    #[test]
    fn the_scene_options_go_down_the_middle() {
        // fits inside the taller column
        assert!(ROWS.len() - LEFT <= TALL);
        assert_eq!(row(Item::Music, NARROW).left, 16.0);
        assert_eq!(row(Item::Fish, NARROW).left, W + 16.0);
        assert_eq!(row(Item::Fish, NARROW).top, row(Item::Music, NARROW).top);
        assert_eq!(row(Item::CrabSize, NARROW).top, ROW_TOP + ROW_H * 8.0);
        let col = |item| column(item, NARROW);
        assert_eq!((col(Item::Size), col(Item::Count), col(Item::CrabSize)), (0.0, W, W));
        // the tab heads the middle column, above its first row
        assert_eq!((col(Item::Shown), col(Item::Scene)), (W, 0.0));
        assert!(row(Item::Shown, NARROW).bottom <= row(Item::Fish, NARROW).top);
        // no two rows overlap, and none reaches Done or the scene
        let done = row(Item::Done, WIDE);
        let all: Vec<Item> = ROWS.into_iter().chain([Item::Shown]).collect();
        for (n, &a) in all.iter().enumerate() {
            let ra = row(a, WIDE);
            assert!(ra.right <= SCENE_L && ra.bottom <= done.top, "{a:?}");
            for &b in &all[n + 1..] {
                let rb = row(b, WIDE);
                let apart = ra.right <= rb.left || rb.right <= ra.left || ra.bottom <= rb.top || rb.bottom <= ra.top;
                assert!(apart, "{a:?} and {b:?}");
            }
        }
        // a choice's segments sit inside its own row, after the label, in
        // two columns or one, side by side and filling the control
        for width in [NARROW, ONE] {
            for (item, n) in
                [(Item::Count, 9), (Item::CrabCount, 9), (Item::JellyCount, 9), (Item::Scene, 5), (Item::Shown, 4)]
            {
                let (r, whole) = (row(item, width), segment(item, width, 0, 1));
                let left = column(item, width) + if item == Item::Scene { SCENE_LEFT } else { TRACK_L };
                assert!(whole.left == left && whole.right <= r.right, "{item:?} {whole:?}");
                for i in 0..n {
                    let s = segment(item, width, i, n);
                    let inside = s.left >= left && s.right <= whole.right + 0.01;
                    assert!(inside && s.top >= r.top && s.bottom <= r.bottom, "{item:?} {s:?}");
                    let next = if i + 1 < n { segment(item, width, i + 1, n).left } else { whole.right };
                    assert!((s.right - next).abs() < 0.01, "{item:?} {i}");
                }
            }
        }
        // the scene's names get room for their widths: the longest the most
        let w = |i| {
            let s = segment(Item::Scene, NARROW, i, 5);
            s.right - s.left
        };
        assert!(w(1) > 70.0 && w(0) < w(2) && w(2) < w(3) && w(3) < w(4) && w(4) < w(1));
    }

    #[test]
    fn one_column_holds_every_row_in_the_tab_order() {
        // the rows go down in the order Tab takes them, the tab between the
        // left column's last row and the scene's options, all inside the
        // column and above Done
        let done = row(Item::Done, ONE);
        assert_eq!(done.right, ONE - PAD);
        assert_eq!(done.bottom, H1 - 22.0);
        let rows: Vec<D2D_RECT_F> = ORDER[..ORDER.len() - 1].iter().map(|&i| row(i, ONE)).collect();
        assert_eq!(rows[0].top, ROW_TOP);
        for (n, r) in rows.iter().enumerate() {
            assert!(r.left >= 0.0 && r.right <= ONE - 16.0 && r.bottom <= done.top, "{:?}", ORDER[n]);
            if n > 0 {
                assert_eq!(r.top, rows[n - 1].bottom, "{:?}", ORDER[n]);
            }
        }
        assert_eq!(row(Item::Shown, ONE).top, row(Item::Span, ONE).bottom);
        assert_eq!(row(Item::Fish, ONE).top, row(Item::Shown, ONE).bottom);
        assert!(ORDER[..ORDER.len() - 1].iter().all(|&i| column(i, ONE) == 0.0));
    }

    #[test]
    fn a_bigger_text_size_draws_it_all_bigger_and_scrolls() {
        // 1920 by 1080 at 150%, a 1280 by 720 DIP screen with the taskbar
        let (area, frame, dpi) = ((1920, 1032), (22, 53), 144);
        assert_eq!(layout(area, frame, dpi, 1.0), (WIDE, fit(area, frame, dpi).1));
        // the window stays on the screen at the whole text size: the
        // scene goes, then the second column, then it scrolls
        for (text, width) in [(1.25, NARROW), (1.5, ONE), (2.0, ONE), (MOST_TEXT, ONE)] {
            let (w, zoom) = layout(area, frame, dpi, text);
            assert_eq!((w, zoom), (width, text), "{text}");
            let k = dpi as f32 / 96.0 * zoom;
            assert!(w * k + frame.0 as f32 <= area.0 as f32, "{text}");
            assert!(height(w) * k + frame.1 as f32 > area.1 as f32, "{text} scrolls");
        }
        // plenty of room keeps the scene at a bigger text size
        assert_eq!(layout((3840, 2112), (16, 39), 96, 1.5), (WIDE, 1.5));
        // one column too wide for the screen is drawn smaller, to fit
        let (w, zoom) = layout((800, 600), (16, 39), 96, MOST_TEXT);
        assert!(w == ONE && (ONE * zoom + 16.0 - 800.0).abs() < 0.5, "{zoom}");
    }

    #[test]
    fn options_gray_out_without_what_they_are_for() {
        use SceneKind::{Aquarium, Reef};
        let d = Settings::default();
        // one fish has no spread of sizes
        assert_eq!(d.reef.fish_count, 1);
        assert!(!live(&d, Reef, Item::Spread));
        let two = Settings { reef: SceneOptions { fish_count: 2, ..d.reef }, ..d };
        for i in [Item::Count, Item::Lowest, Item::FishSize, Item::Spread, Item::Legs, Item::CrabSize] {
            assert!(live(&two, Reef, i), "{i:?}");
        }
        let no_fish = Settings { reef: SceneOptions { fish: false, ..two.reef }, ..d };
        for i in [Item::Count, Item::Lowest, Item::FishSize, Item::Spread] {
            assert!(!live(&no_fish, Reef, i), "{i:?}");
        }
        for i in [Item::Fish, Item::Crab, Item::Legs, Item::CrabSize, Item::Scene, Item::Shown] {
            assert!(live(&no_fish, Reef, i), "{i:?}");
        }
        let no_crab = Settings { reef: SceneOptions { crab: false, ..two.reef }, ..d };
        assert!(!live(&no_crab, Reef, Item::Legs) && !live(&no_crab, Reef, Item::CrabSize));
        assert!(live(&no_crab, Reef, Item::Crab) && live(&no_crab, Reef, Item::FishSize));
        // the aquarium's options are its own: no fish until they're turned on there
        assert!(!d.tank.fish);
        assert!(!live(&d, Aquarium, Item::Count) && live(&d, Reef, Item::Count));
        let tank = Settings { tank: SceneOptions { fish: true, fish_count: 2, ..d.tank }, ..d };
        for i in [Item::Count, Item::FishSize, Item::Spread] {
            assert!(live(&tank, Aquarium, i), "{i:?}");
        }
        // and its fish swim the whole tank, so they have no lowest level
        assert!(!live(&tank, Aquarium, Item::Lowest) && live(&tank, Reef, Item::Lowest));
    }

    #[test]
    fn tab_passes_over_what_is_grayed_out() {
        use SceneKind::{Aquarium, Reef};
        let d = Settings::default();
        // from the left column to the tab, into the middle and on
        assert_eq!(next_focus(&d, Reef, Item::Size, 1), Item::Scene);
        assert_eq!(next_focus(&d, Reef, Item::Scene, 1), Item::Span);
        assert_eq!(next_focus(&d, Reef, Item::Span, 1), Item::Shown);
        assert_eq!(next_focus(&d, Reef, Item::Shown, 1), Item::Fish);
        assert_eq!(next_focus(&d, Reef, Item::Fish, -1), Item::Shown);
        // one fish: the spread is skipped
        assert_eq!(next_focus(&d, Reef, Item::FishSize, 1), Item::Crab);
        assert_eq!(next_focus(&d, Reef, Item::Crab, -1), Item::FishSize);
        // no crab: Crab goes on to Jelly; no jelly: Jelly goes on to Manta, then Done
        let no_crab = Settings { reef: SceneOptions { crab: false, jelly: false, fish_count: 3, ..d.reef }, ..d };
        assert_eq!(next_focus(&no_crab, Reef, Item::FishSize, 1), Item::Spread);
        assert_eq!(next_focus(&no_crab, Reef, Item::Crab, 1), Item::Jelly);
        assert_eq!(next_focus(&no_crab, Reef, Item::Jelly, 1), Item::Manta);
        assert_eq!(next_focus(&no_crab, Reef, Item::Manta, 1), Item::Done);
        assert_eq!(next_focus(&no_crab, Reef, Item::Done, -1), Item::Manta);
        assert_eq!(next_focus(&d, Reef, Item::Done, 1), Item::Music);
        // the aquarium's own options: no fish there by default, and the
        // lowest level is passed over once there are
        assert_eq!(next_focus(&d, Aquarium, Item::Fish, 1), Item::Crab);
        let tank = Settings { tank: SceneOptions { fish: true, ..d.tank }, ..d };
        assert_eq!(next_focus(&tank, Aquarium, Item::Count, 1), Item::FishSize);
        assert_eq!(next_focus(&tank, Reef, Item::Count, 1), Item::Lowest);
    }

    #[test]
    fn slider_values_read_as_they_mean() {
        assert_eq!(shown(Item::Volume, 40), "40%");
        assert_eq!(shown(Item::OledDrift, 0), "Off");
        assert_eq!(shown(Item::OledDrift, 5), "0.5 ch");
        assert_eq!(shown(Item::OledDrift, 100), "10.0 ch");
        assert_eq!(shown(Item::Lowest, 0), "0%");
        assert_eq!(shown(Item::FishSize, 50), "+50%");
        assert_eq!(shown(Item::CrabSize, -95), "\u{2212}95%");
        assert_eq!(shown(Item::FishSize, 0), "0%");
        assert_eq!(shown(Item::Spread, 20), "\u{b1}20%");
        assert_eq!(shown(Item::Spread, 0), "0%");
        // the sizes take the mouse in fives, so the usual size is easy to hit
        assert_eq!(snap(Item::FishSize, 2.4), 0);
        assert_eq!(snap(Item::CrabSize, -93.0), -95);
        assert_eq!(snap(Item::FishSize, 197.6), 200);
        assert_eq!(snap(Item::Lowest, 41.4), 41);
    }

    #[test]
    fn every_control_in_order_is_drawn() {
        let d = Settings::default();
        let mut drawn: Vec<Item> = Vec::new();
        for item in CHECKBOXES {
            assert!(checked(&d, SceneKind::Reef, item).is_some(), "{item:?} is not a checkbox");
            drawn.push(item);
        }
        for item in SLIDERS {
            assert!(slider(&d, SceneKind::Reef, item, d.char_size).is_some(), "{item:?} is not a slider");
            drawn.push(item);
        }
        for item in CHOICES {
            assert!(choice(&d, SceneKind::Reef, item).1 > 0, "{item:?} is not a choice");
            drawn.push(item);
        }
        drawn.push(Item::Done);
        assert_eq!(drawn.len(), ORDER.len());
        for item in ORDER {
            assert_eq!(drawn.iter().filter(|&&x| x == item).count(), 1, "{item:?} drawn count");
        }
    }

    fn access(s: Settings, shown: SceneKind, focus: Item) -> Access {
        let monitor = Monitor { w: 1920, h: 1080, scale: 1.0 };
        Access { s, shown, focus, error: false, width: WIDE, dpi: 96.0, scroll: 0.0, monitor }
    }

    fn node(tree: &TreeUpdate, id: NodeId) -> &Node {
        &tree.nodes.iter().find(|(i, _)| *i == id).unwrap_or_else(|| panic!("no node {id:?}")).1
    }

    /// A slider's value, range, text and whether it's grayed out.
    fn reads(tree: &TreeUpdate, item: Item) -> (Option<f64>, Option<f64>, Option<f64>, Option<&str>, bool) {
        let n = node(tree, item_id(item));
        (n.numeric_value(), n.min_numeric_value(), n.max_numeric_value(), n.value(), n.is_disabled())
    }

    fn toggles(tree: &TreeUpdate, item: Item) -> Vec<Option<Toggled>> {
        (0..choice_names(item).len()).map(|i| node(tree, segment_id(item, i)).toggled()).collect()
    }

    /// Segment `chosen` of `n` on, the rest off.
    fn picked(chosen: usize, n: usize) -> Vec<Option<Toggled>> {
        (0..n).map(|i| Some(if i == chosen { Toggled::True } else { Toggled::False })).collect()
    }

    #[test]
    fn screen_readers_get_every_control_with_its_role_and_name() {
        let tree = access_tree(&access(Settings::default(), SceneKind::Reef, Item::Done));
        let controls = [
            (Item::Music, Role::CheckBox, "Play music in the screen saver"),
            (Item::WallMusic, Role::CheckBox, "Play music on the wallpaper"),
            (Item::GiveWay, Role::CheckBox, "Quiet while other apps play sound"),
            (Item::Volume, Role::Slider, "Volume"),
            (Item::Status, Role::CheckBox, "Show the status line"),
            (Item::Clock, Role::CheckBox, "Show the time"),
            (Item::Battery, Role::CheckBox, "Pause the wallpaper on battery"),
            (Item::OledDrift, Role::Slider, "OLED drift"),
            (Item::Rate, Role::RadioGroup, "Frame rate"),
            (Item::Colors, Role::RadioGroup, "Colors"),
            (Item::Size, Role::Slider, "Character size"),
            (Item::Scene, Role::RadioGroup, "Scene"),
            (Item::Span, Role::CheckBox, "One reef across all monitors"),
            (Item::Shown, Role::RadioGroup, "Options for"),
            (Item::Fish, Role::CheckBox, "Show the fish"),
            (Item::Count, Role::RadioGroup, "How many"),
            (Item::Lowest, Role::Slider, "Fish's lowest"),
            (Item::FishSize, Role::Slider, "Fish size"),
            (Item::Spread, Role::Slider, "Size spread"),
            (Item::Crab, Role::CheckBox, "Show the crab"),
            (Item::CrabCount, Role::RadioGroup, "Crabs"),
            (Item::Legs, Role::RadioGroup, "Crab's legs"),
            (Item::CrabSize, Role::Slider, "Crab size"),
            (Item::Jelly, Role::CheckBox, "Show jellyfish"),
            (Item::JellyCount, Role::RadioGroup, "Jellyfish"),
            (Item::JellySize, Role::Slider, "Jellyfish size"),
            (Item::Manta, Role::CheckBox, "Show manta rays"),
            (Item::Done, Role::Button, "Done"),
        ];
        assert_eq!(controls.map(|c| c.0), ORDER);
        for (item, role, name) in controls {
            let n = node(&tree, item_id(item));
            assert_eq!((n.role(), n.label()), (role, Some(name)), "{item:?}");
        }
        let segments: [(Item, &[&str]); 8] = [
            (Item::Rate, &["30 fps", "60 fps"]),
            (Item::Colors, &["Reef", "Green", "Amber", "White"]),
            (Item::Scene, &["Reef", "Aquarium", "Forest", "Surface", "Random"]),
            (Item::Shown, &["Reef", "Aquarium", "Forest", "Surface"]),
            (Item::Count, &["1", "2", "3", "4", "5", "6", "7", "8", "9"]),
            (Item::CrabCount, &["1", "2", "3", "4", "5", "6", "7", "8", "9"]),
            (Item::Legs, &["Outlined", "Strokes"]),
            (Item::JellyCount, &["1", "2", "3", "4", "5", "6", "7", "8", "9"]),
        ];
        for (item, names) in segments {
            let ids: Vec<NodeId> = (0..names.len()).map(|i| segment_id(item, i)).collect();
            let group = node(&tree, item_id(item));
            assert_eq!((group.children(), group.size_of_set()), (ids.as_slice(), Some(names.len())), "{item:?}");
            for (i, name) in names.iter().enumerate() {
                let b = node(&tree, segment_id(item, i));
                // AccessKit counts from 0, and UI Automation adds 1
                let got = (b.role(), b.label(), b.position_in_set());
                assert_eq!(got, (Role::RadioButton, Some(*name), Some(i)), "{item:?} {i}");
            }
        }
        let window = node(&tree, WINDOW_ID);
        assert_eq!((window.role(), window.label()), (Role::Window, Some("ASCII Reef Settings")));
        assert_eq!(tree.tree.as_ref().map(|t| t.root), Some(WINDOW_ID));
        // the left column and the tab, the middle column in a group, the line
        // under the scene, the footer and Done
        let mut top: Vec<NodeId> = ORDER[..=LEFT].iter().map(|&i| item_id(i)).collect();
        top.extend([MIDDLE_ID, CHARS_ID, FOOTER_ID, item_id(Item::Done)]);
        assert_eq!(window.children(), top.as_slice());
        let middle = node(&tree, MIDDLE_ID);
        assert_eq!((middle.role(), middle.label()), (Role::Group, Some("Reef options")));
        let rows: Vec<NodeId> = ROWS[LEFT..].iter().map(|&i| item_id(i)).collect();
        assert_eq!(middle.children(), rows.as_slice());
        let foot = node(&tree, FOOTER_ID);
        let version = format!("Version {}", ascii_reef::VERSION);
        assert_eq!((foot.role(), foot.value(), foot.live()), (Role::Label, Some(version.as_str()), Some(Live::Polite)));
    }

    #[test]
    fn screen_readers_get_the_settings() {
        let s = Settings {
            music: false,
            wallpaper_music: true,
            volume: 35,
            status_line: false,
            clock: true,
            pause_on_battery: true,
            span: true,
            frame_rate: 60,
            theme: Theme::ALL[2],
            char_size: 150,
            scene: SceneChoice::Aquarium,
            reef: SceneOptions { fish_count: 3, fish_size: 50, crab: false, outlined_legs: true, ..SceneOptions::REEF },
            ..Settings::default()
        };
        let tree = access_tree(&Access { error: true, ..access(s, SceneKind::Reef, Item::Done) });
        let boxes = [
            Item::Music,
            Item::WallMusic,
            Item::GiveWay,
            Item::Status,
            Item::Clock,
            Item::Battery,
            Item::Span,
            Item::Fish,
            Item::Crab,
            Item::Jelly,
            Item::Manta,
        ];
        let on: Vec<Option<Toggled>> = boxes.iter().map(|&i| node(&tree, item_id(i)).toggled()).collect();
        let want = [false, true, true, false, true, true, true, true, false, true, false];
        assert_eq!(on, want.map(|b| Some(if b { Toggled::True } else { Toggled::False })));
        assert_eq!(reads(&tree, Item::Volume), (Some(35.0), Some(0.0), Some(100.0), Some("35%"), false));
        // the size where 150% draws on this monitor
        let stops = SizeStops::new(1920, 1080, 1.0);
        let size = stops.stops[stops.index(150)];
        let text = format!("{size}%");
        assert_eq!(
            reads(&tree, Item::Size),
            (Some(f64::from(size)), Some(50.0), Some(200.0), Some(text.as_str()), false)
        );
        assert_eq!(reads(&tree, Item::Lowest), (Some(0.0), Some(0.0), Some(100.0), Some("0%"), false));
        assert_eq!(reads(&tree, Item::FishSize), (Some(50.0), Some(-95.0), Some(200.0), Some("+50%"), false));
        assert_eq!(reads(&tree, Item::Spread), (Some(0.0), Some(0.0), Some(50.0), Some("0%"), false));
        // every slider steps as its keys move it, the character size too
        for (item, small, page) in [(Item::Volume, 5.0, 10.0), (Item::Size, 1.0, 3.0), (Item::FishSize, 5.0, 25.0)] {
            let n = node(&tree, item_id(item));
            assert_eq!((n.numeric_value_step(), n.numeric_value_jump()), (Some(small), Some(page)), "{item:?}");
        }
        // without the crab, its options are grayed out
        assert_eq!(reads(&tree, Item::CrabSize), (Some(0.0), Some(-95.0), Some(200.0), Some("0%"), true));
        assert!(node(&tree, item_id(Item::Legs)).is_disabled());
        assert!(node(&tree, segment_id(Item::Legs, 1)).is_disabled());
        assert_eq!(toggles(&tree, Item::Rate), picked(1, 2));
        assert_eq!(toggles(&tree, Item::Colors), picked(2, 4));
        assert_eq!(toggles(&tree, Item::Scene), picked(1, 5));
        assert_eq!(toggles(&tree, Item::Shown), picked(0, 4));
        assert_eq!(toggles(&tree, Item::Count), picked(2, 9));
        assert_eq!(toggles(&tree, Item::Legs), picked(0, 2));
        assert_eq!(node(&tree, FOOTER_ID).value(), Some("Couldn't save the settings (see the log)"));
        let (cols, rows, _) = grid_size(1920, 1080, 1.0, 1.5);
        let line = format!("{cols} by {rows} characters on this monitor");
        assert_eq!(node(&tree, CHARS_ID).value(), Some(line.as_str()));
        // Volume grays out with both music boxes off, and the wallpaper's
        // quiet option with its music off
        let quiet = Settings { music: false, wallpaper_music: false, ..Settings::default() };
        let tree = access_tree(&access(quiet, SceneKind::Reef, Item::Done));
        assert!(node(&tree, item_id(Item::Volume)).is_disabled());
        assert!(node(&tree, item_id(Item::GiveWay)).is_disabled());
        assert!(!node(&tree, item_id(Item::Status)).is_disabled());
    }

    #[test]
    fn the_middle_column_reads_the_scene_its_tab_shows() {
        let s =
            Settings { tank: SceneOptions { fish: true, fish_count: 2, ..SceneOptions::TANK }, ..Settings::default() };
        let reef = access_tree(&access(s, SceneKind::Reef, Item::Done));
        let tank = access_tree(&access(s, SceneKind::Aquarium, Item::Done));
        assert_eq!(node(&reef, MIDDLE_ID).label(), Some("Reef options"));
        assert_eq!(node(&tank, MIDDLE_ID).label(), Some("Aquarium options"));
        assert_eq!(toggles(&reef, Item::Shown), picked(0, 4));
        assert_eq!(toggles(&tank, Item::Shown), picked(1, 4));
        assert_eq!(toggles(&reef, Item::Count), picked(0, 9));
        assert_eq!(toggles(&tank, Item::Count), picked(1, 9));
        // the aquarium's fish swim the whole tank, and two fish can differ in size
        assert!(!node(&reef, item_id(Item::Lowest)).is_disabled());
        assert!(node(&tank, item_id(Item::Lowest)).is_disabled());
        assert!(node(&reef, item_id(Item::Spread)).is_disabled());
        assert!(!node(&tank, item_id(Item::Spread)).is_disabled());
    }

    #[test]
    fn screen_reader_focus_on_a_choice_row_is_its_chosen_segment() {
        let s = Settings { theme: Theme::ALL[3], ..Settings::default() };
        let focus = |shown, item| access_tree(&access(s, shown, item)).focus;
        assert_eq!(focus(SceneKind::Reef, Item::Colors), segment_id(Item::Colors, 3));
        assert_eq!(focus(SceneKind::Reef, Item::Rate), segment_id(Item::Rate, 0));
        // Random is the default scene
        assert_eq!(focus(SceneKind::Reef, Item::Scene), segment_id(Item::Scene, 4));
        assert_eq!(focus(SceneKind::Aquarium, Item::Shown), segment_id(Item::Shown, 1));
        assert_eq!(focus(SceneKind::Reef, Item::Volume), item_id(Item::Volume));
        assert_eq!(focus(SceneKind::Reef, Item::Done), item_id(Item::Done));
    }

    #[test]
    fn screen_reader_bounds_follow_the_layout_and_the_dpi() {
        let at = |r: D2D_RECT_F| Some(Rect::new(r.left.into(), r.top.into(), r.right.into(), r.bottom.into()));
        let tree = access_tree(&Access { dpi: 120.0, ..access(Settings::default(), SceneKind::Reef, Item::Done) });
        assert_eq!(node(&tree, WINDOW_ID).transform(), Some(&Affine::scale(1.25)));
        assert_eq!(node(&tree, WINDOW_ID).bounds(), None);
        assert_eq!(node(&tree, item_id(Item::Volume)).bounds(), at(row(Item::Volume, WIDE)));
        assert_eq!(node(&tree, item_id(Item::CrabSize)).bounds(), at(row(Item::CrabSize, WIDE)));
        assert_eq!(node(&tree, segment_id(Item::Count, 4)).bounds(), at(segment(Item::Count, WIDE, 4, 9)));
        // without the scene, Done moves in and the line about it goes
        let narrow = access_tree(&Access { width: NARROW, ..access(Settings::default(), SceneKind::Reef, Item::Done) });
        assert!(narrow.nodes.iter().all(|(id, _)| *id != CHARS_ID));
        assert!(!node(&narrow, WINDOW_ID).children().contains(&CHARS_ID));
        assert_eq!(node(&narrow, item_id(Item::Done)).bounds().map(|b| b.x1), Some(f64::from(NARROW - PAD)));
        // in one column, scrolled: the rows keep their places in the
        // options, and the window's transform moves them up
        let one = Access {
            width: ONE,
            dpi: 144.0,
            scroll: 300.0,
            ..access(Settings::default(), SceneKind::Reef, Item::Done)
        };
        let tree = access_tree(&one);
        assert_eq!(node(&tree, WINDOW_ID).transform(), Some(&(Affine::scale(1.5) * Affine::translate((0.0, -300.0)))));
        assert_eq!(node(&tree, item_id(Item::Fish)).bounds(), at(row(Item::Fish, ONE)));
    }

    #[test]
    fn screen_reader_node_ids_lead_back_to_their_controls() {
        let mut ids = vec![WINDOW_ID, FOOTER_ID, CHARS_ID, MIDDLE_ID];
        for &id in &ids {
            assert_eq!(access_target(id), None);
        }
        for item in ORDER {
            assert_eq!(access_target(item_id(item)), Some((item, None)));
            ids.push(item_id(item));
            let n = choice_names(item).len();
            for i in 0..n {
                assert_eq!(access_target(segment_id(item, i)), Some((item, Some(i))));
                ids.push(segment_id(item, i));
            }
            assert_eq!(access_target(segment_id(item, n)), None, "{item:?} past its last segment");
        }
        let count = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), count, "ids are unique");
        let tree = access_tree(&access(Settings::default(), SceneKind::Reef, Item::Done));
        assert!(tree.nodes.iter().all(|(id, _)| ids.contains(id)));
        assert_eq!(tree.nodes.len(), count);
    }

    #[test]
    fn a_screen_reader_can_type_a_slider_value_as_it_reads() {
        let text = |s: &str| asked_value(Some(&ActionData::Value(s.into())));
        assert_eq!(text("40"), Some(40.0));
        assert_eq!(text(" 40 % "), Some(40.0));
        assert_eq!(text("+50%"), Some(50.0));
        assert_eq!(text("\u{2212}95%"), Some(-95.0));
        assert_eq!(text("-95"), Some(-95.0));
        assert_eq!(text("\u{b1}20%"), Some(20.0));
        assert_eq!(text("loud"), None);
        assert_eq!(text("NaN"), None);
        assert_eq!(asked_value(Some(&ActionData::NumericValue(12.5))), Some(12.5));
        assert_eq!(asked_value(Some(&ActionData::NumericValue(f64::INFINITY))), None);
        assert_eq!(asked_value(None), None);
    }
}
