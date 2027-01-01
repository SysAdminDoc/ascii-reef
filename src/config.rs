//! The settings window, opened from Screen Saver Settings. Shared options
//! go down the left. The selected scene's options scroll under its tab in
//! the middle, with a live preview beside them when there's room. Changes
//! save as soon as they're made.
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
use ascii_reef::troupe::CREATURES;
use ascii_reef::{SceneKind, Scenery, SurfaceStyle};

use crate::log;
use crate::preview::{Monitor, Preview};
use crate::settings::{
    char_size_from, SceneChoice, Settings, ARMS, BRIGHTNESS, CHAR_SIZES, FISH_COUNTS, FRAME_RATES, HUE, LOOPS,
    MANTA_COUNTS, PACE, SIZES, SPREADS, SUN_ANGLE, TENTACLES, TILT, VIVIDNESS, WAVES, WEIGHTS,
};

pub(crate) const CLASS: PCWSTR = w!("AsciiReefSettings");

// layout, in device independent pixels
/// one column of options
const W: f32 = 440.0;
const PAD: f32 = 28.0;
const TRACK_L: f32 = 192.0;
const TRACK_R: f32 = 356.0;
const ROW_TOP: f32 = 66.0;
const ROW_H: f32 = 36.0;
/// The shared options set the height of both columns.
const LEFT: [Item; 13] = [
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
];
const COLUMN_H: f32 = ROW_H * LEFT.len() as f32;
const H: f32 = ROW_TOP + COLUMN_H + 72.0;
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
/// scene's options go under the rest, after their tab, all of them, and
/// only the window scrolls.
const ONE: f32 = W;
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
const OVERLAY2: u32 = 0x9399b2;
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
    /// an empty checkbox's edge, at least 3:1 against the window
    edge: D2D1_COLOR_F,
    edge_hot: D2D1_COLOR_F,
    /// heading lines and the lines between parts of the window
    rule: D2D1_COLOR_F,
    /// round the scene, the tip and the plain buttons
    frame: D2D1_COLOR_F,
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
            footer: rgb(OVERLAY2),
            error: rgb(RED),
            logo: rgba(ACCENT, 0.85),
            wash: rgba(SURFACE0, 0.6),
            hot: rgb(SURFACE1),
            field: rgb(SURFACE0),
            edge: rgb(OVERLAY1),
            edge_hot: rgb(SUBTEXT),
            rule: rgb(SURFACE1),
            frame: rgb(SURFACE2),
            outline: rgba(BASE, 0.0),
            track: rgb(OVERLAY0),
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
            rule: text,
            frame: text,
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
    SurfaceHeading,
    Tilt,
    SunSide,
    SunHeight,
    Waves,
    Style,
    Hue,
    Vividness,
    Brightness,
    Fish,
    Count,
    Lowest,
    LowestSpread,
    FishSize,
    Spread,
    Crab,
    CrabCount,
    Legs,
    CrabSize,
    CrabSpread,
    Jelly,
    JellyCount,
    JellySize,
    JellySpread,
    Tentacles,
    TentaclesSpread,
    Arms,
    ArmsSpread,
    Weight,
    WeightSpread,
    Manta,
    MantaCount,
    MantaColors,
    MantaSize,
    MantaSpread,
    Pace,
    PaceSpread,
    Loops,
    LoopsSpread,
    Reset,
    SceneryHeading,
    Piece(Scenery),
    /// a new reef in the scene beside the options
    StartOver,
    Done,
}

const SURFACE_ROWS: [Item; 9] = [
    Item::SurfaceHeading,
    Item::Tilt,
    Item::SunSide,
    Item::SunHeight,
    Item::Waves,
    Item::Style,
    Item::Hue,
    Item::Vividness,
    Item::Brightness,
];
const CRAB_ROWS: [Item; 5] = [Item::Crab, Item::CrabCount, Item::Legs, Item::CrabSize, Item::CrabSpread];

/// One order for drawing, hit testing, Tab and screen readers. Assign node
/// IDs before filtering so a tab change never gives an ID to a different row.
fn all_items() -> impl Iterator<Item = Item> {
    LEFT.into_iter()
        .chain([Item::Shown])
        .chain(SURFACE_ROWS)
        .chain([Item::Fish, Item::Count, Item::Lowest, Item::LowestSpread, Item::FishSize, Item::Spread])
        .chain(CRAB_ROWS)
        .chain([
            Item::Jelly,
            Item::JellyCount,
            Item::JellySize,
            Item::JellySpread,
            Item::Tentacles,
            Item::TentaclesSpread,
            Item::Arms,
            Item::ArmsSpread,
            Item::Weight,
            Item::WeightSpread,
            Item::Manta,
            Item::MantaCount,
            Item::MantaColors,
            Item::MantaSize,
            Item::MantaSpread,
            Item::Pace,
            Item::PaceSpread,
            Item::Loops,
            Item::LoopsSpread,
            Item::Reset,
            Item::SceneryHeading,
        ])
        .chain(Scenery::ALL.map(Item::Piece))
        .chain([Item::StartOver, Item::Done])
}

fn items(shown: SceneKind) -> impl Iterator<Item = Item> {
    all_items().filter(move |&item| match item {
        Item::Piece(piece) => piece.scene() == shown,
        Item::SceneryHeading => Scenery::ALL.iter().any(|p| p.scene() == shown),
        _ if SURFACE_ROWS.contains(&item) => shown == SceneKind::Surface,
        _ if CRAB_ROWS.contains(&item) => shown.place().has_floor,
        _ => true,
    })
}

impl Item {
    fn middle(self) -> bool {
        !matches!(self, Item::Shown | Item::StartOver | Item::Done) && !LEFT.contains(&self)
    }

    fn heading(self) -> bool {
        matches!(self, Item::SurfaceHeading | Item::SceneryHeading)
    }

    fn spread(self) -> bool {
        matches!(
            self,
            Item::LowestSpread
                | Item::Spread
                | Item::CrabSpread
                | Item::JellySpread
                | Item::TentaclesSpread
                | Item::ArmsSpread
                | Item::WeightSpread
                | Item::MantaSpread
                | Item::PaceSpread
                | Item::LoopsSpread
        )
    }

    /// Percent more or less than the usual amount.
    fn relative(self) -> bool {
        matches!(
            self,
            Item::FishSize
                | Item::CrabSize
                | Item::JellySize
                | Item::Tentacles
                | Item::Arms
                | Item::Weight
                | Item::MantaSize
                | Item::Pace
                | Item::Loops
                | Item::Waves
                | Item::Vividness
                | Item::Brightness
        )
    }

    /// An animal's size or amount, which Usual sizes puts back to 0. The
    /// surface's relative amounts start elsewhere, so they read as numbers.
    fn resets(self) -> bool {
        self.relative() && !matches!(self, Item::Waves | Item::Vividness | Item::Brightness)
    }

    /// Sun angles move in tenths internally and read in degrees, including
    /// the numbers UI Automation reads and writes.
    fn units(self) -> f64 {
        if matches!(self, Item::SunSide | Item::SunHeight) {
            10.0
        } else {
            1.0
        }
    }
}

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

/// How tall the options are in a window `width` wide with scene `shown`'s
/// options: in one column that's all its rows, and the footer under them.
fn height(width: f32, shown: SceneKind) -> f32 {
    if width < NARROW {
        Rows { width, shown, offset: 0.0 }.viewport().bottom + H - ROW_TOP - COLUMN_H
    } else {
        H
    }
}

/// The tallest the options get in a window `width` wide, whichever scene's
/// tab is picked, so the window keeps its size when the tab changes.
fn tallest(width: f32) -> f32 {
    SceneKind::ALL.into_iter().map(|shown| height(width, shown)).fold(H, f32::max)
}

/// Row positions include the scene column's scroll. The window's own
/// scroll applies to everything together, in the drawing transform.
#[derive(Clone, Copy)]
struct Rows {
    width: f32,
    shown: SceneKind,
    offset: f32,
}

impl Rows {
    /// Where the scene's rows show. In one column that's all of them, since
    /// a list that scrolls inside a window that scrolls is hard to use.
    fn viewport(self) -> D2D_RECT_F {
        if self.width < NARROW {
            let y = ROW_TOP + COLUMN_H + ROW_H;
            rect(0.0, y, W, y + self.all())
        } else {
            rect(W, ROW_TOP, 2.0 * W, ROW_TOP + COLUMN_H)
        }
    }

    /// How tall the scene's rows are together.
    fn all(self) -> f32 {
        items(self.shown).filter(|i| i.middle()).count() as f32 * ROW_H
    }

    fn most(self) -> f32 {
        let view = self.viewport();
        (self.all() - (view.bottom - view.top)).max(0.0)
    }

    fn iter(self) -> impl Iterator<Item = (Item, D2D_RECT_F)> {
        let view = self.viewport();
        items(self.shown).enumerate().map(move |(i, item)| {
            let r = if item == Item::Done {
                let h = height(self.width, self.shown);
                rect(self.width - PAD - 92.0, h - 22.0 - 34.0, self.width - PAD, h - 22.0)
            } else if item == Item::StartOver {
                let (h, right) = (height(self.width, self.shown), self.width - PAD - 92.0 - 12.0);
                rect(right - 112.0, h - 22.0 - 34.0, right, h - 22.0)
            } else if item == Item::Shown {
                let top = if self.width < NARROW { view.top - ROW_H } else { 17.0 };
                rect(view.left + 16.0, top, view.right - 16.0, top + ROW_H)
            } else if i < LEFT.len() {
                let top = ROW_TOP + i as f32 * ROW_H;
                rect(16.0, top, W - 16.0, top + ROW_H)
            } else {
                let top = view.top + (i - LEFT.len() - 1) as f32 * ROW_H - self.offset;
                // Leave a strip for the column's bar beside the window's,
                // where the column has one.
                let bar = if self.width < NARROW { 0.0 } else { 10.0 };
                rect(view.left + 16.0, top, view.right - 16.0 - bar, top + ROW_H)
            };
            (item, r)
        })
    }

    fn row(self, item: Item) -> D2D_RECT_F {
        self.iter().find(|&(i, _)| i == item).expect("row in the selected scene").1
    }

    /// Whether the layout shows `item` at all: Start over only beside a
    /// scene, since without one it would have nothing to do.
    fn has(self, item: Item) -> bool {
        item != Item::StartOver || self.width > NARROW
    }

    /// The part that can be hit, also used for screen reader bounds.
    fn clip(self, item: Item, mut r: D2D_RECT_F) -> D2D_RECT_F {
        if item.middle() {
            let view = self.viewport();
            r.top = r.top.clamp(view.top, view.bottom);
            r.bottom = r.bottom.clamp(view.top, view.bottom);
        }
        r
    }

    /// Bounds for screen readers: a row the column cuts off ends at its edge,
    /// and one scrolled right out keeps its place outside, where the group's
    /// clipping leaves it out of the tree (bar the rows just past the ends,
    /// which a screen reader moves to and then scrolls into view).
    fn seen(self, item: Item, r: D2D_RECT_F) -> D2D_RECT_F {
        let c = self.clip(item, r);
        if c.bottom > c.top {
            c
        } else {
            r
        }
    }

    /// The control under a point: a row that's on, and on the Usual sizes
    /// row only its button.
    fn hit(self, s: &Settings, x: f32, y: f32) -> Option<Item> {
        self.under(x, y).filter(|&item| {
            live(s, self.shown, item) && (item != Item::Reset || inside(&reset_button(self.row(item)), x, y))
        })
    }

    /// The row under a point, grayed out or not: a grayed-out row still
    /// shows its tip, which says why it's off.
    fn under(self, x: f32, y: f32) -> Option<Item> {
        self.iter().find_map(|(item, r)| (inside(&self.clip(item, r), x, y) && self.has(item)).then_some(item))
    }

    /// Move just far enough to show the entire row within the column.
    fn reveal(self, item: Item) -> f32 {
        let view = self.viewport();
        let mut r = self.row(item);
        // A heading comes into view with the row under it.
        let above = self.iter().take_while(|&(i, _)| i != item).last();
        if let Some((Item::SurfaceHeading | Item::SceneryHeading, heading)) = above {
            r.top = heading.top;
        }
        let shift = (r.top - view.top).min(0.0) + (r.bottom - view.bottom).max(0.0);
        (self.offset + shift).clamp(0.0, self.most())
    }
}

fn column(item: Item, width: f32) -> f32 {
    if width >= NARROW && (item.middle() || item == Item::Shown) {
        W
    } else {
        0.0
    }
}

/// A spread needs at least two animals. The fish's lowest level and its
/// spread are adjustable only on the reef.
fn live(s: &Settings, shown: SceneKind, item: Item) -> bool {
    let r = s.options(shown);
    match item {
        Item::SurfaceHeading | Item::SceneryHeading => false,
        Item::Volume => s.music || s.wallpaper_music,
        Item::GiveWay => s.wallpaper_music,
        Item::Lowest => r.fish && shown == SceneKind::Reef,
        Item::LowestSpread => r.fish && shown == SceneKind::Reef && r.fish_count > 1,
        Item::Count | Item::FishSize => r.fish,
        Item::Spread => r.fish && r.fish_count > 1,
        Item::CrabCount | Item::Legs | Item::CrabSize => r.crab,
        Item::CrabSpread => r.crab && r.crab_count > 1,
        Item::JellyCount | Item::JellySize | Item::Tentacles | Item::Arms | Item::Weight => r.jelly,
        Item::JellySpread | Item::TentaclesSpread | Item::ArmsSpread | Item::WeightSpread => {
            r.jelly && r.jelly_count > 1
        }
        Item::MantaCount | Item::MantaColors | Item::MantaSize | Item::Pace | Item::Loops => r.manta,
        Item::MantaSpread | Item::PaceSpread | Item::LoopsSpread => r.manta && r.manta_count > 1,
        _ => true,
    }
}

/// The item `step` places from `from` in the tab order (back for a
/// negative step), passing over the ones grayed out.
fn next_focus(s: &Settings, shown: SceneKind, from: Item, step: isize) -> Item {
    let order: Vec<_> = items(shown).collect();
    let n = order.len() as isize;
    let mut i = order.iter().position(|&x| x == from).unwrap_or(0) as isize;
    for _ in 0..n {
        i = (i + step).rem_euclid(n);
        if live(s, shown, order[i as usize]) {
            break;
        }
    }
    order[i as usize]
}

/// Where Tab goes from `from` in this layout, past a row it doesn't show.
fn tab(s: &Settings, rows: Rows, from: Item, step: isize) -> Item {
    let next = next_focus(s, rows.shown, from, step);
    if rows.has(next) {
        next
    } else {
        next_focus(s, rows.shown, next, step)
    }
}

/// A slider's value as it reads, with changes from the usual amount
/// signed and spreads either way.
fn shown(item: Item, v: i32) -> String {
    match item {
        Item::OledDrift if v == 0 => "Off".to_string(),
        Item::OledDrift => format!("{:.1} ch", v as f32 / 10.0),
        Item::Tilt | Item::Hue => format!("{v}°").replace('-', "−"),
        Item::SunSide | Item::SunHeight => format!("{:.1}°", f64::from(v) / item.units()).replace('-', "−"),
        _ if item.resets() && v == 0 => "Usual".to_string(),
        _ if item.relative() && v > 0 => format!("+{v}%"),
        _ if item.relative() && v < 0 => format!("\u{2212}{}%", -v),
        _ if item.spread() && v > 0 => format!("\u{b1}{v}%"),
        _ => format!("{v}%"),
    }
}

/// Where a slider's mark for the usual amount goes, if it has one: the
/// default character size, the surface's default angles and hue, and 0 on
/// the amounts that are relative to the usual.
fn usual_value(item: Item) -> Option<i32> {
    let surface = ascii_reef::SurfaceOptions::default();
    match item {
        Item::Size => Some(Settings::default().char_size as i32),
        Item::Tilt => Some(surface.tilt_deg.round() as i32),
        Item::Hue => Some(surface.hue_deg.round() as i32),
        Item::SunSide => Some((surface.sunside_deg * 10.0).round() as i32),
        Item::SunHeight => Some((surface.sunahead_deg * 10.0).round() as i32),
        _ if item.relative() => Some(0),
        _ => None,
    }
}

/// The signed percentages go in fives, so the usual amount is easy to hit.
fn snap(item: Item, v: f32) -> i32 {
    if item.relative() {
        (v / 5.0).round() as i32 * 5
    } else {
        v.round() as i32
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

/// A slider's track in a window `width` wide: beside the shared options,
/// the scene column's ends 10 sooner, as its rows do, to leave its value
/// room before that column's scroll bar.
fn track(item: Item, width: f32) -> (f32, f32) {
    let x0 = column(item, width);
    let bar = item.middle() && width >= NARROW;
    (x0 + TRACK_L, x0 + TRACK_R - if bar { 10.0 } else { 0.0 })
}

/// Where the scene row's segments start: right after its short label, since
/// its five names don't fit from TRACK_L.
const SCENE_LEFT: f32 = 104.0;
/// Their shares of the row, each about its name's width and some room:
/// Reef, Aquarium, Forest, Surface, Random. The scene tab takes the first
/// four, so "Aquarium" doesn't crowd its neighbors.
const SCENE_SHARES: [f32; 5] = [45.0, 72.0, 56.0, 62.0, 68.0];

/// Segment `i` of `n` in a choice row, or the whole control for (0, 1).
/// Scene and Style start closer to their short labels to fit the names.
fn segment(item: Item, row: D2D_RECT_F, i: usize, n: usize) -> D2D_RECT_F {
    let (x, y) = (row.left - 16.0, mid(&row));
    let scene = item == Item::Scene;
    let left = x + if scene || item == Item::Style { SCENE_LEFT } else { TRACK_L };
    let all = row.right - 12.0 - left;
    let shares = match item {
        Item::Scene if n == SCENE_SHARES.len() => Some(&SCENE_SHARES[..]),
        Item::Shown if n == 4 => Some(&SCENE_SHARES[..4]),
        _ => None,
    };
    let (l, w) = if let Some(shares) = shares {
        let k = all / shares.iter().sum::<f32>();
        (left + k * shares[..i].iter().sum::<f32>(), k * shares[i])
    } else {
        let w = all / n as f32;
        (left + w * i as f32, w)
    };
    rect(l, y - 13.0, l + w, y + 13.0)
}

/// The Usual sizes button within its row.
fn reset_button(row: D2D_RECT_F) -> D2D_RECT_F {
    let x0 = row.left - 16.0;
    rect(x0 + PAD + 30.0, row.top + 5.0, x0 + PAD + 170.0, row.bottom - 5.0)
}

fn mid(r: &D2D_RECT_F) -> f32 {
    (r.top + r.bottom) / 2.0
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Upstream's tooltip on every spread.
const SPREAD_TIP: &str = "With more than one, how far they differ from one another in this, either way. \
    The first stays as set above, and no two differ the same way.";

/// The sentence a species gives one of its knobs.
fn knob_about(species: &str, key: &str) -> Option<&'static str> {
    let kind = CREATURES.iter().find(|k| k.species.key == species)?;
    kind.species.knobs.iter().find(|k| k.key == key).map(|k| k.about)
}

/// A row's tip, shown beside it and read to screen readers as its
/// description. The rows upstream gives a tooltip get its words, taken from
/// the species and places where they're kept. The shared options and the
/// buttons that aren't plain get their own, and the rest get none.
fn tip(item: Item) -> Option<&'static str> {
    let surface = |key: &str| SceneKind::Surface.place().knobs.iter().find(|k| k.key == key).map(|k| k.about);
    match item {
        _ if item.spread() => Some(SPREAD_TIP),
        Item::Music => Some("A quiet ambient loop that plays while the screen saver runs."),
        Item::WallMusic => Some(
            "The same music while the wallpaper shows. It rests while something runs full screen, the PC is \
             locked or the wallpaper is paused.",
        ),
        Item::GiveWay => Some(
            "The wallpaper's music fades out while another app plays sound, and comes back a few seconds after \
             it stops.",
        ),
        Item::Status => {
            Some("A line in the top left corner with how many characters are on screen and the frame rate.")
        }
        Item::Clock => Some("The time in the top right corner, in the format your Region settings use."),
        Item::Battery => Some("On battery power, the wallpaper holds still and its music rests until you plug in."),
        Item::Colors => Some(
            "Reef draws each part of the scene in its own colors. Green, Amber and White draw all of it in one \
             color, like an old terminal.",
        ),
        Item::Span => {
            Some("With two or more monitors, one scene as wide as all of them together instead of one on each.")
        }
        Item::Reset => Some(
            "Sets every size and amount for this scene's animals back to the usual, and every spread to 0. \
             Counts, the fish's lowest level and what's shown stay as they are.",
        ),
        Item::StartOver => Some(
            "Draws the scene beside the options again from a new start, so you can see your settings on another \
             one. It changes no settings.",
        ),
        Item::OledDrift => Some(
            "Against burn-in on OLED screens. The view drifts slowly over the scene, about this many characters \
             either way in the middle of it, so nothing stays on the same pixels. Off keeps it where it is.",
        ),
        Item::Rate => Some(
            "How many times a second the picture is drawn. At 60 everything moves more smoothly, for twice the work.",
        ),
        Item::Size => Some(
            "The size of the characters. Smaller characters draw the scene on a finer grid, with more columns and \
             rows, and take more work. Larger ones draw a coarser grid.",
        ),
        Item::Scene => Some(
            "The reef with its anemone, the aquarium, the kelp forest with its jellyfish, or the surface seen from \
             the floor with manta rays passing over. Random picks one for each monitor every time it starts.",
        ),
        Item::Shown => Some(
            "The scene whose options are below. When the window is wide enough, it's also the scene drawn beside them.",
        ),
        Item::Piece(_) => Some("Shown in the scene, or left out of it. The scene starts over when this changes."),
        // the fish's own sentence counts from 0.00 to 1.00, where this row reads in percent
        Item::Lowest => Some(
            "How far down the fish swims, as a share of its highest level. 0% lets it go all the way down, \
             100% keeps it at the top.",
        ),
        Item::Legs => knob_about("crab", "outline"),
        Item::Tentacles => knob_about("jelly", "tentacles"),
        Item::Arms => knob_about("jelly", "arms"),
        Item::Weight => knob_about("jelly", "weight"),
        Item::Pace => knob_about("manta", "pace"),
        Item::Loops => knob_about("manta", "loops"),
        Item::MantaColors => knob_about("manta", "colour"),
        Item::Tilt => surface("tilt"),
        Item::SunSide => surface("sunside"),
        Item::SunHeight => surface("sunahead"),
        Item::Waves => surface("waves"),
        Item::Style => surface("style"),
        Item::Hue => surface("hue"),
        Item::Vividness => surface("vivid"),
        Item::Brightness => surface("bright"),
        _ => None,
    }
}

/// Why a grayed-out row is off, with settings `s` while the middle column
/// shows scene `shown`; None for a row that's on.
fn why_off(s: &Settings, shown: SceneKind, item: Item) -> Option<&'static str> {
    if live(s, shown, item) || item.heading() {
        return None;
    }
    let o = s.options(shown);
    let fish_row = matches!(item, Item::Count | Item::Lowest | Item::LowestSpread | Item::FishSize | Item::Spread);
    Some(match item {
        Item::Volume => "Turn on music in the screen saver or on the wallpaper to set this.",
        Item::GiveWay => "Turn on Play music on the wallpaper to use this.",
        Item::Lowest | Item::LowestSpread if shown != SceneKind::Reef => "The fish swims lower only on the reef.",
        _ if fish_row && !o.fish => "Turn on Show the fish to change this.",
        Item::CrabCount | Item::Legs | Item::CrabSize | Item::CrabSpread if !o.crab => {
            "Turn on Show the crab to change this."
        }
        Item::JellyCount
        | Item::JellySize
        | Item::JellySpread
        | Item::Tentacles
        | Item::TentaclesSpread
        | Item::Arms
        | Item::ArmsSpread
        | Item::Weight
        | Item::WeightSpread
            if !o.jelly =>
        {
            "Turn on Show jellyfish to change this."
        }
        Item::MantaCount
        | Item::MantaColors
        | Item::MantaSize
        | Item::MantaSpread
        | Item::Pace
        | Item::PaceSpread
        | Item::Loops
        | Item::LoopsSpread
            if !o.manta =>
        {
            "Turn on Show manta rays to change this."
        }
        _ if item.spread() => "Pick more than one above first.",
        _ => return None,
    })
}

/// The tip a row shows: its own words, and why it's off when it's grayed out.
fn tip_text(s: &Settings, shown: SceneKind, item: Item) -> Option<String> {
    match (tip(item), why_off(s, shown, item)) {
        (Some(t), Some(w)) => Some(format!("{t} {w}")),
        (t, w) => t.or(w).map(String::from),
    }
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
        Item::SurfaceHeading => "Surface view",
        Item::Tilt => "Tilt",
        Item::SunSide => "Sun side",
        Item::SunHeight => "Sun height",
        Item::Waves => "Waves",
        Item::Style => "Style",
        Item::Hue => "Hue",
        Item::Vividness => "Vividness",
        Item::Brightness => "Brightness",
        Item::Fish => "Show the fish",
        Item::Count => "How many",
        Item::Lowest => "Fish's lowest",
        Item::LowestSpread => "Lowest spread",
        Item::FishSize => "Fish size",
        Item::Spread => "Size spread",
        Item::Crab => "Show the crab",
        Item::CrabCount => "Crabs",
        Item::Legs => "Crab's legs",
        Item::CrabSize => "Crab size",
        Item::CrabSpread => "Crab spread",
        Item::Jelly => "Show jellyfish",
        Item::JellyCount => "Jellyfish",
        Item::JellySize => "Jellyfish size",
        Item::JellySpread => "Jellyfish spread",
        Item::Tentacles => "Tentacles",
        Item::TentaclesSpread => "Tentacle spread",
        Item::Arms => "Mouth arms",
        Item::ArmsSpread => "Arm spread",
        Item::Weight => "Weight",
        Item::WeightSpread => "Weight spread",
        Item::Manta => "Show manta rays",
        Item::MantaCount => "Manta rays",
        Item::MantaColors => "Manta colors",
        Item::MantaSize => "Manta size",
        Item::MantaSpread => "Manta spread",
        Item::Pace => "Pace",
        Item::PaceSpread => "Pace spread",
        Item::Loops => "Somersaults",
        Item::LoopsSpread => "Somersault spread",
        Item::Reset => "Usual sizes",
        Item::SceneryHeading => "Scenery",
        Item::Piece(piece) => piece.title(),
        Item::StartOver => "Restart scene",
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
        Item::Piece(piece) => Some(!o.hidden.contains(piece)),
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
    let surface = s.surface_opts;
    let spread = |v: u32| (v as i32, *SPREADS.start() as i32, *SPREADS.end() as i32);
    let number = |v, range: std::ops::RangeInclusive<i32>| (v, *range.start(), *range.end());
    Some(match item {
        Item::Volume => (s.volume as i32, 0, 100),
        Item::OledDrift => (s.oled_drift as i32, 0, 100),
        Item::Size => (size as i32, *CHAR_SIZES.start() as i32, *CHAR_SIZES.end() as i32),
        Item::Tilt => number(surface.tilt_deg.round() as i32, TILT),
        Item::SunSide => number((surface.sunside_deg * 10.0).round() as i32, SUN_ANGLE),
        Item::SunHeight => number((surface.sunahead_deg * 10.0).round() as i32, SUN_ANGLE),
        Item::Waves => number(surface.waves_pct.round() as i32, WAVES),
        Item::Hue => number(surface.hue_deg.round() as i32, HUE),
        Item::Vividness => number(surface.vivid_pct.round() as i32, VIVIDNESS),
        Item::Brightness => number(surface.bright_pct.round() as i32, BRIGHTNESS),
        Item::Lowest => (o.lowest as i32, 0, 100),
        Item::LowestSpread => spread(o.lowest_spread),
        Item::FishSize => number(o.fish_size, SIZES),
        Item::Spread => spread(o.fish_spread),
        Item::CrabSize => number(o.crab_size, SIZES),
        Item::CrabSpread => spread(o.crab_spread),
        Item::JellySize => number(o.jelly_size, SIZES),
        Item::JellySpread => spread(o.jelly_spread),
        Item::Tentacles => number(o.tentacles, TENTACLES),
        Item::TentaclesSpread => spread(o.tentacles_spread),
        Item::Arms => number(o.arms, ARMS),
        Item::ArmsSpread => spread(o.arms_spread),
        Item::Weight => number(o.weight, WEIGHTS),
        Item::WeightSpread => spread(o.weight_spread),
        Item::MantaSize => number(o.manta_size, SIZES),
        Item::MantaSpread => spread(o.manta_spread),
        Item::Pace => number(o.manta_pace, PACE),
        Item::PaceSpread => spread(o.manta_pace_spread),
        Item::Loops => number(o.manta_loops, LOOPS),
        Item::LoopsSpread => spread(o.manta_loops_spread),
        _ => return None,
    })
}

/// Clamp all input paths to the same range the control reports.
fn change_slider(s: &mut Settings, shown: SceneKind, item: Item, v: i32) -> bool {
    let Some((old, lo, hi)) = slider(s, shown, item, s.char_size) else { return false };
    let mut v = v.clamp(lo, hi);
    if item == Item::OledDrift {
        v = if v < 3 { 0 } else { v.max(5) };
    }
    if old == v {
        return false;
    }
    let o = s.options_mut(shown);
    match item {
        Item::Volume => s.volume = v as u32,
        Item::OledDrift => s.oled_drift = v as u32,
        Item::Size => s.char_size = v as u32,
        Item::Tilt => s.surface_opts.tilt_deg = v as f32,
        Item::SunSide => s.surface_opts.sunside_deg = v as f32 / 10.0,
        Item::SunHeight => s.surface_opts.sunahead_deg = v as f32 / 10.0,
        Item::Waves => s.surface_opts.waves_pct = v as f32,
        Item::Hue => s.surface_opts.hue_deg = v as f32,
        Item::Vividness => s.surface_opts.vivid_pct = v as f32,
        Item::Brightness => s.surface_opts.bright_pct = v as f32,
        Item::Lowest => o.lowest = v as u32,
        Item::LowestSpread => o.lowest_spread = v as u32,
        Item::FishSize => o.fish_size = v,
        Item::Spread => o.fish_spread = v as u32,
        Item::CrabSize => o.crab_size = v,
        Item::CrabSpread => o.crab_spread = v as u32,
        Item::JellySize => o.jelly_size = v,
        Item::JellySpread => o.jelly_spread = v as u32,
        Item::Tentacles => o.tentacles = v,
        Item::TentaclesSpread => o.tentacles_spread = v as u32,
        Item::Arms => o.arms = v,
        Item::ArmsSpread => o.arms_spread = v as u32,
        Item::Weight => o.weight = v,
        Item::WeightSpread => o.weight_spread = v as u32,
        Item::MantaSize => o.manta_size = v,
        Item::MantaSpread => o.manta_spread = v as u32,
        Item::Pace => o.manta_pace = v,
        Item::PaceSpread => o.manta_pace_spread = v as u32,
        Item::Loops => o.manta_loops = v,
        Item::LoopsSpread => o.manta_loops_spread = v as u32,
        _ => return false,
    }
    true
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
        Item::Style => (s.surface_opts.style as usize, 4),
        Item::Count | Item::CrabCount | Item::JellyCount => {
            let o = s.options(shown);
            let n = match item {
                Item::Count => o.fish_count,
                Item::CrabCount => o.crab_count,
                _ => o.jelly_count,
            };
            (n.saturating_sub(*FISH_COUNTS.start()) as usize, FISH_COUNTS.count())
        }
        Item::MantaCount => {
            let n = s.options(shown).manta_count;
            (n.saturating_sub(*MANTA_COUNTS.start()) as usize, MANTA_COUNTS.count())
        }
        Item::Legs => (if s.options(shown).outlined_legs { 0 } else { 1 }, 2),
        Item::MantaColors => (usize::from(!s.options(shown).manta_black), 2),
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
        Item::Style => ["Outlines", "Crests", "Halftones", "Whitecaps"].map(String::from).to_vec(),
        Item::Count | Item::CrabCount | Item::JellyCount => FISH_COUNTS.map(|n| n.to_string()).collect(),
        Item::MantaCount => MANTA_COUNTS.map(|n| n.to_string()).collect(),
        Item::Legs => ["Outlined", "Strokes"].map(String::from).to_vec(),
        Item::MantaColors => ["Black", "Chevron"].map(String::from).to_vec(),
        _ => Vec::new(),
    }
}

/// The scene tab itself changes only the preview. All other choices save.
fn change_choice(s: &mut Settings, shown: SceneKind, item: Item, i: usize) -> bool {
    let (old, count) = choice(s, shown, item);
    if count == 0 {
        return false;
    }
    let i = i.min(count - 1);
    if old == i {
        return false;
    }
    let o = s.options_mut(shown);
    match item {
        Item::Rate => s.frame_rate = FRAME_RATES[i],
        Item::Colors => s.theme = Theme::ALL[i],
        Item::Scene => s.scene = SceneChoice::ALL[i],
        Item::Style => s.surface_opts.style = SurfaceStyle::from_u32(i as u32),
        Item::Count => o.fish_count = *FISH_COUNTS.start() + i as u32,
        Item::CrabCount => o.crab_count = *FISH_COUNTS.start() + i as u32,
        Item::JellyCount => o.jelly_count = *FISH_COUNTS.start() + i as u32,
        Item::MantaCount => o.manta_count = *MANTA_COUNTS.start() + i as u32,
        Item::Legs => o.outlined_legs = i == 0,
        Item::MantaColors => o.manta_black = i == 0,
        _ => return false,
    }
    true
}

/// Usual sizes (upstream's "Sizes to 0%") for scene `shown`: each animal's size and every
/// amount back to the usual, and every spread to 0. Levels, counts, choices,
/// the place's own knobs and the scenery stay, and so does an animal the
/// scene can't have (the crab where there's no floor), which upstream leaves
/// out of its panel. False when nothing changed.
fn reset_sizes(s: &mut Settings, shown: SceneKind) -> bool {
    let floor = shown.place().has_floor;
    let o = s.options_mut(shown);
    let was = *o;
    (o.fish_size, o.fish_spread, o.lowest_spread) = (0, 0, 0);
    if floor {
        (o.crab_size, o.crab_spread) = (0, 0);
    }
    (o.jelly_size, o.jelly_spread) = (0, 0);
    (o.tentacles, o.tentacles_spread, o.arms, o.arms_spread, o.weight, o.weight_spread) = (0, 0, 0, 0, 0, 0);
    (o.manta_size, o.manta_spread) = (0, 0);
    (o.manta_pace, o.manta_pace_spread, o.manta_loops, o.manta_loops_spread) = (0, 0, 0, 0);
    *o != was
}

fn toggle(s: &mut Settings, shown: SceneKind, item: Item) -> bool {
    let Some(on) = checked(s, shown, item) else { return false };
    let o = s.options_mut(shown);
    match item {
        Item::Music => s.music = !on,
        Item::WallMusic => s.wallpaper_music = !on,
        Item::GiveWay => s.wallpaper_music_gives_way = !on,
        Item::Status => s.status_line = !on,
        Item::Clock => s.clock = !on,
        Item::Battery => s.pause_on_battery = !on,
        Item::Span => s.span = !on,
        Item::Fish => o.fish = !on,
        Item::Crab => o.crab = !on,
        Item::Jelly => o.jelly = !on,
        Item::Manta => o.manta = !on,
        Item::Piece(piece) => o.hidden.set(piece, on),
        _ => return false,
    }
    true
}

/// The line left of Done: the version, or that the settings weren't saved.
/// Where the footer's line goes: up to Start over, or Done where the
/// layout has no scene.
fn footer_place(rows: Rows) -> D2D_RECT_F {
    let done = rows.row(Item::Done);
    let end = if rows.has(Item::StartOver) { rows.row(Item::StartOver).left } else { done.left };
    rect(PAD, done.top, end - 8.0, done.bottom)
}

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
/// "40%", "+50%", "\u{2212}95%" or "\u{b1}20%" as the sliders read, and
/// "Usual" on `item` when it reads that at 0.
fn asked_value(item: Item, data: Option<&ActionData>) -> Option<f64> {
    let x: f64 = match data? {
        ActionData::NumericValue(x) => *x,
        ActionData::Value(s) if item.resets() && s.trim().eq_ignore_ascii_case("usual") => 0.0,
        ActionData::Value(s) => {
            let s = s.trim().trim_end_matches(['%', '°']).trim_start_matches(['+', '\u{b1}']).replace('\u{2212}', "-");
            s.trim().parse().ok()?
        }
        _ => return None,
    };
    x.is_finite().then_some(x)
}

// The screen readers' node ids: the window, the footer, the line under the
// scene and the middle column's group, one per item from 10 in the full
// list, and a choice row's segments from its item's id times 100.
const WINDOW_ID: NodeId = NodeId(1);
const FOOTER_ID: NodeId = NodeId(2);
const CHARS_ID: NodeId = NodeId(3);
const MIDDLE_ID: NodeId = NodeId(4);

fn item_id(item: Item) -> NodeId {
    NodeId(10 + all_items().position(|i| i == item).expect("known control") as u64)
}

fn segment_id(item: Item, i: usize) -> NodeId {
    NodeId(item_id(item).0 * 100 + i as u64)
}

/// The item, and the segment of a choice row, that node `id` stands for.
fn access_target(id: NodeId) -> Option<(Item, Option<usize>)> {
    let (row, part) = if id.0 >= 1000 { (id.0 / 100, Some((id.0 % 100) as usize)) } else { (id.0, None) };
    let item = all_items().nth(row.checked_sub(10)? as usize)?;
    if part.is_some_and(|i| i >= choice_names(item).len()) {
        return None;
    }
    Some((item, part))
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
    options_scroll: f32,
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
    let rows = Rows { width: a.width, shown: a.shown, offset: a.options_scroll };
    for (item, r) in rows.iter() {
        if !rows.has(item) {
            continue;
        }
        let live = live(&a.s, a.shown, item);
        let mut node = if item.heading() {
            Node::new(Role::Heading)
        } else if let Some(on) = checked(&a.s, a.shown, item) {
            let mut n = Node::new(Role::CheckBox);
            n.set_toggled(Toggled::from(on));
            n.add_action(Action::Click);
            n
        } else if let Some((v, lo, hi)) = slider(&a.s, a.shown, item, size) {
            let mut n = Node::new(Role::Slider);
            let units = item.units();
            n.set_numeric_value(f64::from(v) / units);
            n.set_min_numeric_value(f64::from(lo) / units);
            n.set_max_numeric_value(f64::from(hi) / units);
            // as the keys move it; a step on the character size goes on to
            // the next size that draws differently (`access_action`)
            let (small, page) = Ui::steps(item);
            n.set_numeric_value_step(f64::from(small) / units);
            n.set_numeric_value_jump(f64::from(page) / units);
            n.set_value(shown(item, v));
            n.set_orientation(Orientation::Horizontal);
            n.add_action(Action::Increment);
            n.add_action(Action::Decrement);
            n.add_action(Action::SetValue);
            n
        } else if matches!(item, Item::Done | Item::Reset | Item::StartOver) {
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
                b.set_bounds(bounds(rows.seen(item, segment(item, r, i, count))));
                b.set_position_in_set(i);
                b.add_action(Action::Click);
                // focus on a radio group sits on its chosen button
                if i == chosen {
                    b.add_action(Action::Focus);
                }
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
        // changes only when a setting grays the row out or back in
        if let Some(t) = tip_text(&a.s, a.shown, item) {
            node.set_description(t);
        }
        let r = if item == Item::Reset { reset_button(r) } else { r };
        node.set_bounds(bounds(rows.seen(item, r)));
        node.add_action(Action::ScrollIntoView);
        // a choice row's focus is on its chosen segment, as in a radio group
        if !matches!(node.role(), Role::RadioGroup | Role::Heading) {
            node.add_action(Action::Focus);
        }
        if !live && !item.heading() {
            node.set_disabled();
        }
        nodes.push((item_id(item), node));
        if item.middle() {
            middle.push(item_id(item));
        } else if !matches!(item, Item::StartOver | Item::Done) {
            children.push(item_id(item));
        }
    }

    let mut group = Node::new(Role::Group);
    group.set_label(format!("{} options", choice_names(Item::Shown)[choice(&a.s, a.shown, Item::Shown).0]));
    group.set_bounds(bounds(rows.viewport()));
    group.set_clips_children();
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

    let mut foot = Node::new(Role::Label);
    foot.set_value(footer(a.error));
    foot.set_bounds(bounds(footer_place(rows)));
    // read out when it turns to the error
    foot.set_live(Live::Polite);
    nodes.push((FOOTER_ID, foot));
    children.push(FOOTER_ID);
    if rows.has(Item::StartOver) {
        children.push(item_id(Item::StartOver));
    }
    children.push(item_id(Item::Done));

    let mut window = Node::new(Role::Window);
    window.set_label("ASCII Reef Settings");
    // accesskit_windows 0.35 gives Role::Window the ARIA role "region", which
    // Narrator reads as the control type; UIA takes the localized control type
    // only from the role description (AccessKit #938). Drop this once a
    // release maps Window itself.
    window.set_role_description("window");
    window.set_children(children);
    // no bounds: UI Automation takes the window's own rectangle, title bar
    // included, for a provider's root
    let scale = Affine::scale(f64::from(a.dpi) / 96.0);
    window.set_transform(if a.scroll > 0.0 { scale * Affine::translate((0.0, -f64::from(a.scroll))) } else { scale });
    nodes.push((WINDOW_ID, window));
    // the tree must hold the focus, so a row the layout leaves out hands it to Done
    let at = if rows.has(a.focus) { a.focus } else { Item::Done };
    let focus = if choice_names(at).is_empty() { item_id(at) } else { segment_id(at, choice(&a.s, a.shown, at).0) };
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
    tip: IDWriteTextFormat,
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
        let tip = format(dw, ui, DWRITE_FONT_WEIGHT_NORMAL, 13.0, DWRITE_TEXT_ALIGNMENT_LEADING)?;
        // onto as many lines as it takes, from the top
        unsafe {
            tip.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            tip.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        }
        Ok(Formats {
            title: format(dw, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 20.0, DWRITE_TEXT_ALIGNMENT_LEADING)?,
            body: format(dw, ui, DWRITE_FONT_WEIGHT_NORMAL, 14.0, DWRITE_TEXT_ALIGNMENT_LEADING)?,
            value: format(dw, ui, DWRITE_FONT_WEIGHT_NORMAL, 13.0, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
            small: format(dw, ui, DWRITE_FONT_WEIGHT_NORMAL, 12.0, DWRITE_TEXT_ALIGNMENT_LEADING)?,
            button: format(dw, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.0, DWRITE_TEXT_ALIGNMENT_CENTER)?,
            choice: format(dw, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.0, DWRITE_TEXT_ALIGNMENT_CENTER)?,
            mono: format(dw, w!("Cascadia Mono"), DWRITE_FONT_WEIGHT_NORMAL, 15.0, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
            tip,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scroll {
    Window,
    Options,
}

/// Both bars are drawn and dragged in client DIPs.
struct Bar {
    track: D2D_RECT_F,
    thumb: D2D_RECT_F,
    /// How far the content moves per DIP of thumb travel.
    scale: f32,
}

impl Bar {
    fn new(x: f32, top: f32, view: f32, most: f32, scroll: f32) -> Option<Self> {
        if most <= 0.5 || view <= 8.0 {
            return None;
        }
        let track = rect(x, top + 4.0, x + 6.0, top + view - 4.0);
        let height = track.bottom - track.top;
        let len = (height * view / (view + most)).clamp(24.0_f32.min(height), height);
        let scale = most / (height - len).max(1.0);
        let y = track.top + scroll / scale;
        Some(Self { track, thumb: rect(x, y, x + 6.0, y + len), scale })
    }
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
    /// how far the selected scene's rows have scrolled under their tab
    options_scroll: f32,
    /// which thumb follows the mouse, the client Y and scroll at capture
    grab: Option<(Scroll, f32, f32)>,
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
    /// measures a tip before it's drawn
    dw: IDWriteFactory,
    /// the row whose tip is up
    tip: Option<Item>,
    /// the row under the mouse or in focus, whose tip comes after TIP_DELAY
    tip_target: Option<Item>,
    /// the tip follows the keyboard focus, so the mouse leaving the window
    /// doesn't put it away
    tip_keys: bool,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    /// the scene beside the options, when there's room for it
    static SCENE: RefCell<Option<Preview>> = const { RefCell::new(None) };
}

/// Ticks the scene while Windows runs its own message loop to move the
/// window or show the window menu, where the loop in `open` can't.
const SCENE_TIMER: usize = 1;
/// Brings up a tip once the mouse has rested on its row, or the row took the focus.
const TIP_TIMER: usize = 2;
const TIP_DELAY: u32 = 500;
/// how wide a tip is at most, in DIPs
const TIP_W: f32 = 320.0;

impl Ui {
    fn rows(&self) -> Rows {
        Rows { width: self.width, shown: self.shown, offset: self.options_scroll }
    }

    fn enabled(&self, item: Item) -> bool {
        self.rows().has(item) && live(&self.s, self.shown, item)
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
            return height(self.width, self.shown);
        }
        rc.bottom as f32 * 96.0 / self.dpi
    }

    fn most(&self, which: Scroll) -> f32 {
        match which {
            Scroll::Window => (height(self.width, self.shown) - self.view()).max(0.0),
            Scroll::Options => self.rows().most(),
        }
    }

    fn scroll_to(&mut self, which: Scroll, y: f32) {
        let y = y.clamp(0.0, self.most(which));
        let scroll = match which {
            Scroll::Window => &mut self.scroll,
            Scroll::Options => &mut self.options_scroll,
        };
        if (y - *scroll).abs() > 0.01 {
            *scroll = y;
            self.hover = None;
            self.hover_segment = None;
            // the rows moved out from under the tip
            self.tip_target = None;
            self.hide_tip();
            self.redraw();
        }
    }

    /// Aims the tip at `item`'s row, where it comes up after TIP_DELAY.
    fn want_tip(&mut self, item: Option<Item>) {
        if item == self.tip_target {
            return;
        }
        let has = item.and_then(|i| tip_text(&self.s, self.shown, i)).is_some();
        self.tip_target = item;
        self.hide_tip();
        if has {
            unsafe { SetTimer(Some(self.hwnd), TIP_TIMER, TIP_DELAY, None) };
        }
    }

    /// Puts the tip away, and the one coming. Its row keeps it away until
    /// the mouse or the focus moves to another.
    fn hide_tip(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIP_TIMER);
        }
        if self.tip.take().is_some() {
            self.redraw();
        }
    }

    /// The tip that's up and its box, in the options' DIPs: under its row,
    /// or over it where the window has no room below.
    fn tip_place(&self) -> Option<(String, D2D_RECT_F)> {
        let item = self.tip?;
        let words = tip_text(&self.s, self.shown, item)?;
        let rows = self.rows();
        let (_, r) = rows.iter().find(|&(i, _)| i == item)?;
        let r = rows.seen(item, r);
        let width = TIP_W.min(self.width - 40.0);
        let left = (column(item, self.width) + PAD + 30.0).min(self.width - 20.0 - width);
        let layout =
            unsafe { self.dw.CreateTextLayout(&wide(&words), &self.fonts.tip, width - 20.0, f32::MAX) }.ok()?;
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut m) }.ok()?;
        let h = m.height.ceil() + 14.0;
        let (top, bottom) = (self.scroll + 4.0, self.scroll + self.view() - 4.0);
        if item == Item::StartOver {
            // to its left, level with its bottom: above it would go under
            // the scene, which is a window of its own
            let x = (r.left - 8.0 - width).max(20.0);
            let y = (r.bottom - h).max(top);
            return Some((words, rect(x, y, x + width, y + h)));
        }
        let y = if r.bottom + 2.0 + h <= bottom { r.bottom + 2.0 } else { (r.top - 2.0 - h).max(top) };
        Some((words, rect(left, y, left + width, y + h)))
    }

    /// Scrolls so that `item` shows, with a little room round it: the
    /// first rows bring the title with them, Done the bottom.
    fn scroll_into_view(&mut self, item: Item) {
        // Reveal the row in its column first. Then its new position tells
        // us whether the window also needs to move at a large text size.
        if item.middle() {
            self.scroll_to(Scroll::Options, self.rows().reveal(item));
        }
        let (r, view) = (self.rows().row(item), self.view());
        if matches!(item, Item::StartOver | Item::Done) {
            self.scroll_to(Scroll::Window, self.most(Scroll::Window));
        } else if r.top < self.scroll + 8.0 {
            self.scroll_to(Scroll::Window, if r.top <= ROW_TOP { 0.0 } else { r.top - 8.0 });
        } else if r.bottom > self.scroll + view - 8.0 {
            self.scroll_to(Scroll::Window, r.bottom + 8.0 - view);
        }
    }

    /// After the window's size changed: the scroll within its new reach,
    /// the focus in view.
    fn settle(&mut self) {
        self.scroll = self.scroll.clamp(0.0, self.most(Scroll::Window));
        self.scroll_into_view(self.focus);
        self.redraw();
    }

    fn bar(&self, which: Scroll) -> Option<Bar> {
        match which {
            Scroll::Window => Bar::new(self.width - 11.0, 0.0, self.view(), self.most(which), self.scroll),
            Scroll::Options => {
                let view = self.rows().viewport();
                Bar::new(
                    view.right - 23.0,
                    view.top - self.scroll,
                    view.bottom - view.top,
                    self.most(which),
                    self.options_scroll,
                )
            }
        }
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
        if !self.rows().has(self.focus) {
            self.focus = Item::Done;
        }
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
        self.rows().hit(&self.s, x, y)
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

    /// Arrow and page steps in the slider's own units. The character size
    /// steps between sizes that draw differently on this monitor.
    fn steps(item: Item) -> (i32, i32) {
        match item {
            Item::Size => (1, 3),
            Item::Tilt | Item::SunSide | Item::SunHeight | Item::Hue => (1, 10),
            _ if item.relative() => (5, 25),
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
        let v = if item == Item::Size {
            let stops = size_stops(self.hwnd);
            stops.stops[stops.index(char_size_from(v.max(0) as u32))] as i32
        } else {
            v
        };
        if change_slider(&mut self.s, self.shown, item, v) {
            self.save();
        }
    }

    /// The slider value under `x`; the character size takes the stop
    /// nearest to it.
    fn slider_at(&mut self, item: Item, x: f32) {
        if let Some((_, lo, hi)) = self.slider(item) {
            let (left, right) = track(item, self.width);
            let k = ((x - left) / (right - left)).clamp(0.0, 1.0);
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
        let shown = if item == Item::Shown {
            SceneKind::ALL[i.min(SceneKind::ALL.len() - 1)]
        } else if change_choice(&mut self.s, self.shown, item, i) {
            self.save();
            // A particular scene brings up its own options. Random keeps the tab.
            if item != Item::Scene {
                return;
            }
            self.s.scene.kind(self.shown)
        } else {
            return;
        };
        if shown != self.shown {
            // another list under a pointer that hasn't moved
            self.shown = shown;
            self.options_scroll = 0.0;
            self.scroll = self.scroll.min(self.most(Scroll::Window));
            self.hover = None;
            self.hover_segment = None;
            self.redraw();
        }
    }

    fn segment_at(&self, item: Item, x: f32, y: f32) -> Option<usize> {
        let (_, n) = self.choice(item);
        if n == 0 {
            return None;
        }
        let row = self.rows().row(item);
        (0..n).find(|&i| inside(&segment(item, row, i, n), x, y))
    }

    fn activate(&mut self, item: Item) -> After {
        // Focus can sit on a row the tray just grayed out.
        if !self.enabled(item) {
            return After::Nothing;
        }
        if item == Item::Done {
            return After::Close;
        }
        if item == Item::Reset {
            if reset_sizes(&mut self.s, self.shown) {
                self.save();
            }
            return After::Nothing;
        }
        if item == Item::StartOver {
            start_over();
            return After::Nothing;
        }
        if toggle(&mut self.s, self.shown, item) {
            self.save();
        } else {
            let (i, n) = self.choice(item);
            if n != 0 {
                self.choose(item, (i + 1) % n);
            }
        }
        After::Nothing
    }

    fn move_focus(&mut self, step: isize) {
        self.focus = tab(&self.s, self.rows(), self.focus, step);
        self.scroll_into_view(self.focus);
        self.want_tip(Some(self.focus));
        self.tip_keys = true;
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
        let adjusts = matches!(vk, VK_LEFT | VK_RIGHT | VK_NEXT | VK_PRIOR | VK_HOME | VK_END);
        if (adjusts && (on_slider || on_choice)) || vk == VK_SPACE {
            self.scroll_into_view(item);
        }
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
                return self.activate(self.focus);
            }
            VK_ESCAPE if self.tip_place().is_some() => {
                self.hide_tip();
                return After::Nothing;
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
            options_scroll: self.options_scroll,
            monitor: self.monitor,
        }
    }

    /// A screen reader's request: focus a row, press a check box, a segment
    /// or Done, or move a slider. A grayed out row takes none.
    fn access_action(&mut self, request: &ActionRequest) -> After {
        let Some((item, segment)) = access_target(request.target_node) else { return After::Nothing };
        // A request from the previous tab may still be in the message queue.
        if !items(self.shown).any(|i| i == item) {
            return After::Nothing;
        }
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
                if let Some(x) = asked_value(item, request.data.as_ref()) {
                    let x = (x * item.units()).round() as i32;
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

        let checkbox = |item: Item, r: D2D_RECT_F, on: bool| {
            let y = mid(&r);
            // under the wallpaper's music, which it depends on
            let pad = column(item, self.width) + PAD + if item == Item::GiveWay { 20.0 } else { 0.0 };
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
        };

        let draw_slider = |item: Item, r: D2D_RECT_F, (v, lo, hi): (i32, i32, i32)| {
            let y = mid(&r);
            let x0 = column(item, self.width);
            let (left, right) = track(item, self.width);
            let on = self.enabled(item);
            let at = |v: i32| left + (v - lo) as f32 / (hi - lo) as f32 * (right - left);
            let x = at(v);
            text(
                label(item),
                &f.body,
                rect(x0 + PAD + 30.0, r.top, left - 8.0, r.bottom),
                if on { p.text } else { p.dim },
            );
            // a contrast theme's track is solid text color, so it's drawn
            // thinner than the fill to keep the two apart
            let t = if p.contrast { 1.0 } else { 2.0 };
            fill(rect(left, y - t, right, y + t), t, if on { p.track } else { p.track_off });
            // relative amounts and the angles either side of 0 fill from 0, either way
            let from = if item.relative() || matches!(item, Item::Hue | Item::SunSide | Item::SunHeight) {
                at(0)
            } else {
                left
            };
            let (a, b) = (from.min(x), from.max(x));
            fill(rect(a, y - 2.0, b.max(a + 0.1), y + 2.0), 2.0, if on { p.accent } else { p.off });
            // a mark at the usual amount
            let usual = usual_value(item);
            if let Some(m) = usual.map(at) {
                fill(rect(m - 1.0, y + 5.0, m + 1.0, y + 10.0), 1.0, p.dim);
            }
            let big = on && (self.hover == Some(item) || self.dragging == Some(item));
            let radius = if big { 9.0 } else { 8.0 };
            unsafe {
                let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius };
                // a contrast theme's knob is its window color in a highlight
                // ring, since a text colored one reads as a blot on a light theme
                brush.SetColor(if !on {
                    &p.off
                } else if p.contrast {
                    &p.back
                } else {
                    &p.text
                });
                rt.FillEllipse(&e, &brush);
                if on {
                    brush.SetColor(&p.accent);
                    rt.DrawEllipse(&e, &brush, if p.contrast { 2.5 } else { 2.0 }, None);
                }
            }
            text(
                &shown(item, v),
                &f.value,
                rect(right + 8.0, r.top, r.right - 12.0, r.bottom),
                if on { p.quiet } else { p.dim },
            );
        };

        let draw_choice = |item: Item, r: D2D_RECT_F| {
            let names = choice_names(item);
            let live = self.enabled(item);
            let x0 = column(item, self.width);
            text(
                label(item),
                &f.body,
                rect(x0 + PAD + 30.0, r.top, x0 + TRACK_L - 8.0, r.bottom),
                if live { p.text } else { p.dim },
            );
            let (chosen, n) = self.choice(item);
            fill(segment(item, r, 0, 1), 8.0, p.field);
            if p.contrast {
                stroke(segment(item, r, 0, 1), 8.0, if live { p.outline } else { p.off }, 1.0);
            }
            for (i, name) in names.iter().enumerate() {
                let s = segment(item, r, i, n);
                let inner = rect(s.left + 3.0, s.top + 3.0, s.right - 3.0, s.bottom - 3.0);
                let hot = live && self.hover == Some(item) && self.hover_segment == Some(i);
                if !live {
                    // the pick as a gray ring with gray text, which a contrast
                    // theme's GrayText keeps apart from its window color
                    if i == chosen {
                        stroke(inner, 6.0, p.off, 1.5);
                    }
                    text(name, &f.choice, s, p.dim);
                    continue;
                }
                if i == chosen {
                    fill(inner, 6.0, if hot { p.accent_hot } else { p.accent });
                } else if hot {
                    fill(inner, 6.0, p.hot);
                }
                if hot && p.contrast {
                    // just outside the fill: inside it there's no room below the
                    // descenders in "fps". The chosen one's ring is in the text
                    // color, which shows against its highlight fill.
                    let ring = rect(inner.left - 0.75, inner.top - 0.75, inner.right + 0.75, inner.bottom + 0.75);
                    stroke(ring, 6.75, if i == chosen { p.outline } else { p.edge_hot }, 1.5);
                }
                let color = if i == chosen {
                    p.on_accent
                } else if hot {
                    p.text
                } else {
                    p.quiet
                };
                text(name, &f.choice, s, color);
            }
        };

        let rows = self.rows();
        let view = rows.viewport();
        let draw_row = |item: Item, r: D2D_RECT_F| {
            if (self.hover == Some(item) || self.dragging == Some(item)) && self.enabled(item) {
                fill(r, 8.0, p.wash);
            }
            if item.heading() {
                text(label(item), &f.body, rect(view.left + PAD, r.top, r.right, r.bottom), p.quiet);
                fill(rect(view.left + TRACK_L, mid(&r), r.right - 12.0, mid(&r) + 1.0), 0.0, p.rule);
            } else if let Some(on) = checked(&self.s, self.shown, item) {
                checkbox(item, r, on);
            } else if let Some(values) = self.slider(item) {
                draw_slider(item, r, values);
            } else if item == Item::Reset {
                let b = reset_button(r);
                let hot = self.hover == Some(item);
                let down = hot && self.pressed == Some(item);
                fill(b, 6.0, if hot { p.hot } else { p.field });
                let edge = if hot {
                    p.edge_hot
                } else if p.contrast {
                    p.outline
                } else {
                    p.frame
                };
                stroke(b, 6.0, edge, if down { 2.0 } else { 1.0 });
                text(label(item), &f.choice, b, p.text);
            } else {
                draw_choice(item, r);
            }
            if self.keys && self.focus == item {
                stroke(rect(r.left + 1.0, r.top + 1.0, r.right - 1.0, r.bottom - 1.0), 8.0, p.focus_row, 2.0);
            }
        };
        let mut controls = rows.iter();
        // The shared options and the tab stay outside the clip.
        for (item, r) in controls.by_ref().take(LEFT.len() + 1) {
            draw_row(item, r);
        }
        unsafe { rt.PushAxisAlignedClip(&view, D2D1_ANTIALIAS_MODE_ALIASED) };
        for (item, r) in controls.take_while(|(item, _)| !matches!(item, Item::StartOver | Item::Done)) {
            if r.bottom > view.top && r.top < view.bottom {
                draw_row(item, r);
            }
        }
        unsafe { rt.PopAxisAlignedClip() };
        // a line where the column starts, under its tab, and one above the footer
        let tab = rows.row(Item::Shown);
        let y = ((tab.bottom + view.top) / 2.0).min(view.top - 1.0);
        fill(rect(tab.left, y, tab.right, y + 1.0), 0.0, p.rule);
        let y = rows.row(Item::Done).top - 10.0;
        fill(rect(PAD, y, self.width - PAD, y + 1.0), 0.0, p.rule);

        if rows.has(Item::StartOver) {
            let b = rows.row(Item::StartOver);
            let hot = self.hover == Some(Item::StartOver);
            let down = hot && self.pressed == Some(Item::StartOver);
            fill(b, 8.0, if hot { p.hot } else { p.field });
            let edge = if hot {
                p.edge_hot
            } else if p.contrast {
                p.outline
            } else {
                p.frame
            };
            stroke(b, 8.0, edge, if down { 2.0 } else { 1.0 });
            text(label(Item::StartOver), &f.button, b, p.text);
            if self.keys && self.focus == Item::StartOver {
                stroke(rect(b.left - 3.0, b.top - 3.0, b.right + 3.0, b.bottom + 3.0), 10.0, p.focus, 2.0);
            }
        }

        // Done
        let done = rows.row(Item::Done);
        {
            let r = done;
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
            stroke(rect(b.left - 1.0, b.top - 1.0, b.right + 1.0, b.bottom + 1.0), 2.0, p.frame, 1.0);
            let (line, place) = chars_line(m, self.s.char_size);
            text(&line, &f.small, place, p.footer);
        }

        // footer
        let r = done;
        let color = if self.error { p.error } else { p.footer };
        text(&footer(self.error), &f.small, footer_place(rows), color);

        if self.keys && self.focus == Item::Done {
            stroke(rect(r.left - 3.0, r.top - 3.0, r.right + 3.0, r.bottom + 3.0), 10.0, p.focus, 2.0);
        }

        if let Some((words, b)) = self.tip_place() {
            fill(b, 6.0, p.field);
            stroke(b, 6.0, p.frame, 1.0);
            text(&words, &f.tip, rect(b.left + 10.0, b.top + 7.0, b.right - 10.0, b.bottom), p.text);
        }

        unsafe { rt.SetTransform(&Matrix3x2::identity()) };
        for which in [Scroll::Options, Scroll::Window] {
            if let Some(bar) = self.bar(which) {
                let grabbed = self.grab.is_some_and(|(held, _, _)| held == which);
                fill(bar.track, 3.0, p.track_off);
                fill(bar.thumb, 3.0, if grabbed { p.quiet } else { p.dim });
            }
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
                if let Some((which, y0, s0)) = self.grab {
                    if let Some(bar) = self.bar(which) {
                        self.scroll_to(which, s0 + (y - self.scroll - y0) * bar.scale);
                    }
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
                // the tip stays up while the mouse is on it
                if self.tip_place().is_some_and(|(_, b)| inside(&b, x, y)) {
                    return zero;
                }
                let h = self.hit(x, y);
                let hs = h.and_then(|item| self.segment_at(item, x, y));
                if h != self.hover || hs != self.hover_segment {
                    self.hover = h;
                    self.hover_segment = hs;
                    self.redraw();
                }
                let under = self.rows().under(x, y);
                if self.dragging.is_none() && under != self.tip_target {
                    self.want_tip(under);
                    self.tip_keys = false;
                }
                zero
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                if !self.tip_keys {
                    self.want_tip(None);
                }
                if self.hover.is_some() {
                    self.hover = None;
                    self.hover_segment = None;
                    self.redraw();
                }
                zero
            }
            WM_LBUTTONDOWN => {
                let (x, y) = self.to_dip(lp);
                // a click on the tip only puts it away, and one anywhere else too
                let on_tip = self.tip_place().is_some_and(|(_, b)| inside(&b, x, y));
                self.hide_tip();
                if on_tip {
                    return zero;
                }
                self.keys = false;
                // on the scroll bar: the thumb follows the mouse, brought
                // under it first by a press beside it
                let view = self.rows().viewport();
                let which = if x >= self.width - 16.0 {
                    Some(Scroll::Window)
                } else if inside(&view, x, y) && x >= view.right - 26.0 && x < view.right - 16.0 {
                    Some(Scroll::Options)
                } else {
                    None
                };
                if let Some((which, bar)) = which.and_then(|w| self.bar(w).map(|bar| (w, bar))) {
                    let at = y - self.scroll;
                    if at < bar.thumb.top || at >= bar.thumb.bottom {
                        let len = bar.thumb.bottom - bar.thumb.top;
                        self.scroll_to(which, (at - len / 2.0 - bar.track.top) * bar.scale);
                    }
                    let start = if which == Scroll::Window { self.scroll } else { self.options_scroll };
                    self.grab = Some((which, at, start));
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
                    let (left, right) = track(item, self.width);
                    if self.slider(item).is_some() && (left - 12.0..=right + 12.0).contains(&x) {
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
                            if self.choice(item).1 > 0 {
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
                // Three rows a notch. At either end of the scene options
                // any travel left over goes to the window, never a slider.
                let over_options = inside(&self.rows().viewport(), x, y) && x < self.width - 16.0;
                if over_options || self.most(Scroll::Window) > 0.0 {
                    let mut delta = -(((wp.0 >> 16) & 0xffff) as i16 as f32) * (3.0 * ROW_H / 120.0);
                    if over_options {
                        let old = self.options_scroll;
                        self.scroll_to(Scroll::Options, old + delta);
                        delta -= self.options_scroll - old;
                    }
                    self.scroll_to(Scroll::Window, self.scroll + delta);
                    return zero;
                }
                // the wheel reaches this window while another one is active,
                // so the tray may have changed a setting since WM_ACTIVATE
                // read them: take it in first, or the save below undoes it
                self.reload();
                let under = self.hit(x, y);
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
            WM_TIMER if wp.0 == TIP_TIMER => {
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TIP_TIMER);
                }
                if self.tip_target.and_then(|i| tip_text(&self.s, self.shown, i)).is_some() && self.dragging.is_none() {
                    self.tip = self.tip_target;
                    self.redraw();
                }
                zero
            }
            WM_ACTIVATE => {
                // the wallpaper's tray menu may have changed a setting while
                // this window was open; show it, and don't save over it
                if (wp.0 & 0xffff) as u32 != WA_INACTIVE {
                    self.reload();
                } else {
                    self.hide_tip();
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
        let tall = ((tallest(width) * k).round() as i32).min(area.bottom - area.top - frame.1);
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
/// A new reef in the scene beside the options, from a new seed, with every
/// setting as it is.
fn start_over() {
    SCENE.with(|c| {
        let Ok(mut scene) = c.try_borrow_mut() else { return };
        if let Some(p) = scene.as_mut() {
            p.start_over();
            log::info("settings preview: starting over");
        }
    });
}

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
            options_scroll: 0.0,
            grab: None,
            text_settings,
            text_token,
            monitor: monitor(hwnd),
            error: false,
            painted: false,
            access: None,
            access_from: None,
            dw: dwrite,
            tip: None,
            tip_target: None,
            tip_keys: false,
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
    use ascii_reef::ScenerySet;

    fn row(item: Item, width: f32) -> D2D_RECT_F {
        Rows { width, shown: SceneKind::Reef, offset: 0.0 }.row(item)
    }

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
            rule,
            frame,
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
            rule,
            frame,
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

    /// WCAG's contrast ratio between two opaque colors.
    fn contrast(a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> f32 {
        let lum = |c: D2D1_COLOR_F| {
            let ch = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn the_dark_theme_is_easy_to_read() {
        let p = Palette::dark();
        // WCAG 1.4.11: a checkbox's edge and a slider's track 3:1 against the window
        assert!(contrast(p.edge, p.back) >= 3.0, "{}", contrast(p.edge, p.back));
        assert!(contrast(p.track, p.back) >= 3.0, "{}", contrast(p.track, p.back));
        // 1.4.3: small text 4.5:1, a hovered choice's name on its wash too
        for (c, on) in [(p.footer, p.back), (p.quiet, p.back), (p.text, p.hot)] {
            let k = contrast(c, on);
            assert!(k >= 4.5, "{c:?} on {on:?}: {k}");
        }
        assert!(contrast(p.on_accent, p.accent) >= 4.5);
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
        for shown in SceneKind::ALL {
            let order: Vec<_> = items(shown).collect();
            assert_eq!(order[..LEFT.len()], LEFT);
            assert_eq!(order[LEFT.len()], Item::Shown);
            assert!(order[LEFT.len() + 1..order.len() - 2].iter().all(|i| i.middle()));
            assert_eq!(order[order.len() - 2..], [Item::StartOver, Item::Done]);
            assert_eq!(order.contains(&Item::Crab), matches!(shown, SceneKind::Reef | SceneKind::Aquarium));
            assert_eq!(order.contains(&Item::Tilt), shown == SceneKind::Surface);
            for piece in Scenery::ALL {
                assert_eq!(order.contains(&Item::Piece(piece)), piece.scene() == shown);
            }
            let s = Settings::default();
            let mut focus = Item::Done;
            for item in order.into_iter().filter(|&i| live(&s, shown, i)) {
                focus = next_focus(&s, shown, focus, 1);
                assert_eq!(focus, item);
            }
        }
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
            for item in items(SceneKind::Reef).filter(|&i| !matches!(i, Item::StartOver | Item::Done)) {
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
        assert_eq!(H, 606.0);
        assert_eq!(row(Item::Music, NARROW).left, 16.0);
        assert_eq!(row(Item::Fish, NARROW).left, W + 16.0);
        assert_eq!(row(Item::Fish, NARROW).top, row(Item::Music, NARROW).top);
        assert_eq!(row(Item::CrabSize, NARROW).top, ROW_TOP + ROW_H * 9.0);
        let col = |item| column(item, NARROW);
        assert_eq!((col(Item::Size), col(Item::Count), col(Item::CrabSize)), (0.0, W, W));
        // the tab heads the middle column, above its first row
        assert_eq!((col(Item::Shown), col(Item::Scene)), (W, 0.0));
        assert!(row(Item::Shown, NARROW).bottom <= row(Item::Fish, NARROW).top);
        // no two rows overlap, and none reaches Done or the scene
        let done = row(Item::Done, WIDE);
        let rows = Rows { width: WIDE, shown: SceneKind::Reef, offset: 0.0 };
        let all: Vec<_> = rows.iter().filter(|&(i, r)| i != Item::Done && r.top < rows.viewport().bottom).collect();
        for (n, &(a, ra)) in all.iter().enumerate() {
            assert!(ra.right <= SCENE_L && ra.bottom <= done.top, "{a:?}");
            for &(b, rb) in &all[n + 1..] {
                let apart = ra.right <= rb.left || rb.right <= ra.left || ra.bottom <= rb.top || rb.bottom <= ra.top;
                assert!(apart, "{a:?} and {b:?}");
            }
        }
        // a choice's segments sit inside its own row, after the label, in
        // two columns or one, side by side and filling the control
        for width in [NARROW, ONE] {
            for item in all_items().filter(|&i| !choice_names(i).is_empty()) {
                let shown = if item == Item::Style { SceneKind::Surface } else { SceneKind::Reef };
                let n = choice_names(item).len();
                let r = Rows { width, shown, offset: 0.0 }.row(item);
                let whole = segment(item, r, 0, 1);
                let left =
                    column(item, width) + if matches!(item, Item::Scene | Item::Style) { SCENE_LEFT } else { TRACK_L };
                assert!(whole.left == left && whole.right <= r.right, "{item:?} {whole:?}");
                for i in 0..n {
                    let s = segment(item, r, i, n);
                    let inside = s.left >= left && s.right <= whole.right + 0.01;
                    assert!(inside && s.top >= r.top && s.bottom <= r.bottom, "{item:?} {s:?}");
                    let next = if i + 1 < n { segment(item, r, i + 1, n).left } else { whole.right };
                    assert!((s.right - next).abs() < 0.01, "{item:?} {i}");
                }
            }
        }
        // the scene's names get room for their widths: the longest the most
        let w = |i| {
            let s = segment(Item::Scene, row(Item::Scene, NARROW), i, 5);
            s.right - s.left
        };
        assert!(w(1) > 70.0 && w(0) < w(2) && w(2) < w(3) && w(3) < w(4) && w(4) < w(1));
    }

    #[test]
    fn one_column_holds_every_row_in_the_tab_order() {
        // the rows go down in the order Tab takes them, the tab between the
        // left column's last row and the scene's scrolling area.
        // the left column, the tab, every one of the reef's rows and the
        // footer: nothing scrolls but the window
        let reef = items(SceneKind::Reef).filter(|i| i.middle()).count() as f32;
        assert!(reef > 30.0);
        assert_eq!(height(ONE, SceneKind::Reef), ROW_TOP + COLUMN_H + ROW_H + reef * ROW_H + 72.0);
        for shown in SceneKind::ALL {
            let rows = Rows { width: ONE, shown, offset: 0.0 };
            let done = rows.row(Item::Done);
            assert_eq!(done.right, ONE - PAD);
            assert_eq!(done.bottom, height(ONE, shown) - 22.0);
            assert_eq!(rows.most(), 0.0, "{shown:?}");
            assert!(height(ONE, shown) <= tallest(ONE));
            let mut top = ROW_TOP;
            // the footer's buttons sit beside each other, under the rows
            for (item, r) in rows.iter().take_while(|(i, _)| !matches!(i, Item::StartOver | Item::Done)) {
                assert_eq!(column(item, ONE), 0.0);
                assert_eq!(r.top, top, "{item:?}");
                assert!(r.left >= 0.0 && r.right <= ONE - 16.0 && rows.clip(item, r).bottom <= done.top, "{item:?}");
                top = r.bottom;
            }
            assert_eq!(top, rows.viewport().bottom);
        }
        assert_eq!(row(Item::Shown, ONE).top, row(Item::Span, ONE).bottom);
        assert_eq!(row(Item::FishSize, ONE).right, row(Item::Volume, ONE).right);
        assert_eq!(track(Item::FishSize, ONE), track(Item::Volume, ONE));
        assert_eq!(row(Item::Fish, ONE).top, row(Item::Shown, ONE).bottom);
    }

    #[test]
    fn the_scene_column_scrolls_without_moving_its_tab_or_neighbors() {
        let s = Settings::default();
        // (one column doesn't scroll on its own)
        for width in [WIDE, NARROW] {
            let mut rows = Rows { width, shown: SceneKind::Reef, offset: 0.0 };
            let view = rows.viewport();
            let x = view.left + PAD;
            let fixed = [Item::Music, Item::Span, Item::Shown, Item::Done];
            let before = fixed.map(|i| rows.row(i));
            // The second half of a row is visible. The other half can't
            // receive a click through the tab or the space below the list.
            rows.offset = ROW_H / 2.0;
            assert_eq!(rows.hit(&s, x, view.top), Some(Item::Fish));
            assert_ne!(rows.hit(&s, x, view.top - 1.0), Some(Item::Fish));
            assert_eq!(rows.hit(&s, x, view.bottom - 1.0), Some(Item::JellySize));
            assert_eq!(rows.hit(&s, x, view.bottom), None);
            let last = Item::Piece(Scenery::Fans);
            rows.offset = rows.reveal(last);
            assert_eq!(rows.offset, rows.most());
            assert_eq!(rows.row(last).bottom, view.bottom);
            assert_eq!(rows.hit(&s, x, view.bottom - 1.0), Some(last));
            assert_eq!(fixed.map(|i| rows.row(i)), before);
            let bar = Bar::new(view.right - 23.0, view.top, view.bottom - view.top, rows.most(), rows.offset).unwrap();
            assert!((bar.thumb.bottom - bar.track.bottom).abs() < 0.01);
            assert!(bar.track.left > rows.row(last).right && bar.track.right < width - 16.0);

            let tree = access_tree(&Access { width, options_scroll: rows.offset, ..access(s, rows.shown, last) });
            let bounds = |id| node(&tree, id).bounds().unwrap();
            assert_eq!(bounds(item_id(last)).y1, f64::from(view.bottom));
            // scrolled out, it keeps its place above the column, which clips it
            let fish = bounds(item_id(Item::Fish));
            assert!(fish.y1 <= f64::from(view.top) && fish.y1 - fish.y0 == f64::from(ROW_H));
            assert!(node(&tree, MIDDLE_ID).clips_children());
            let group = Item::MantaCount;
            assert_eq!(bounds(segment_id(group, 0)).y0, f64::from(segment(group, rows.row(group), 0, 5).top));
            assert_eq!(rows.reveal(Item::Fish), 0.0);
            // the Surface's first slider brings its heading along
            let surface = Rows { width, shown: SceneKind::Surface, offset: 0.0 };
            let surface = Rows { offset: surface.most(), ..surface };
            assert_eq!(surface.reveal(Item::Tilt), 0.0);
        }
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
            assert!(height(w, SceneKind::Reef) * k + frame.1 as f32 > area.1 as f32, "{text} scrolls");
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
        for i in all_items().filter(|i| i.spread()) {
            assert!(!live(&d, Reef, i));
        }
        let two = Settings { reef: SceneOptions { fish_count: 2, ..d.reef }, ..d };
        for i in
            [Item::Count, Item::Lowest, Item::LowestSpread, Item::FishSize, Item::Spread, Item::Legs, Item::CrabSize]
        {
            assert!(live(&two, Reef, i), "{i:?}");
        }
        let no_fish = Settings { reef: SceneOptions { fish: false, ..two.reef }, ..d };
        for i in [Item::Count, Item::Lowest, Item::LowestSpread, Item::FishSize, Item::Spread] {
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
        assert!(!live(&tank, Aquarium, Item::LowestSpread));
        let mut all = two;
        all.reef.crab_count = 2;
        all.reef.jelly_count = 2;
        all.reef.manta = true;
        all.reef.manta_count = 2;
        for i in items(Reef).filter(|i| i.middle() && !i.heading()) {
            assert!(live(&all, Reef, i), "{i:?}");
        }
        all.reef.jelly = false;
        all.reef.manta = false;
        for i in [
            Item::Tentacles,
            Item::ArmsSpread,
            Item::Weight,
            Item::MantaCount,
            Item::MantaSpread,
            Item::Loops,
            Item::LoopsSpread,
        ] {
            assert!(!live(&all, Reef, i), "{i:?}");
        }
    }

    #[test]
    fn sizes_to_zero_resets_sizes_amounts_and_spreads_only() {
        use SceneKind::{Reef, Surface};
        let set = SceneOptions {
            fish_count: 3,
            lowest: 40,
            outlined_legs: true,
            manta: true,
            manta_black: false,
            fish_size: 50,
            crab_size: -30,
            jelly_size: 20,
            manta_size: 10,
            tentacles: 100,
            arms: -20,
            weight: 30,
            manta_pace: 40,
            manta_loops: -50,
            fish_spread: 10,
            lowest_spread: 20,
            crab_spread: 30,
            jelly_spread: 40,
            manta_spread: 50,
            manta_pace_spread: 15,
            manta_loops_spread: 25,
            tentacles_spread: 35,
            arms_spread: 45,
            weight_spread: 5,
            hidden: ScenerySet::EMPTY.with(Scenery::Fans),
            ..SceneOptions::REEF
        };
        let mut s = Settings { reef: set, surface: set, ..Settings::default() };
        assert!(reset_sizes(&mut s, Reef));
        // the level, the counts, the choices and the scenery stay
        let kept = SceneOptions {
            fish_count: 3,
            lowest: 40,
            outlined_legs: true,
            manta: true,
            manta_black: false,
            hidden: set.hidden,
            ..SceneOptions::REEF
        };
        assert_eq!(s.reef, kept);
        // the other scenes' options stay too
        assert_eq!(s.surface, set);
        // no floor at the surface: the crab isn't in its panel, so it keeps its size
        assert!(reset_sizes(&mut s, Surface));
        assert_eq!(s.surface, SceneOptions { crab_size: -30, crab_spread: 30, ..kept });
        assert!(!reset_sizes(&mut s, Surface));
    }

    #[test]
    fn start_over_is_only_there_beside_a_scene() {
        let d = Settings::default();
        let wide = Rows { width: WIDE, shown: SceneKind::Reef, offset: 0.0 };
        let (b, done) = (wide.row(Item::StartOver), wide.row(Item::Done));
        // beside Done, with the version line ending before it
        assert!(b.right < done.left && b.top == done.top && b.bottom == done.bottom, "{b:?}");
        assert!(footer_place(wide).right < b.left);
        assert_eq!(wide.hit(&d, (b.left + b.right) / 2.0, mid(&b)), Some(Item::StartOver));
        assert_eq!(tab(&d, wide, Item::Done, -1), Item::StartOver);
        for width in [NARROW, ONE] {
            let rows = Rows { width, ..wide };
            let b = rows.row(Item::StartOver);
            assert_eq!(rows.hit(&d, (b.left + b.right) / 2.0, mid(&b)), None);
            assert_eq!(footer_place(rows).right, rows.row(Item::Done).left - 8.0);
            assert_eq!(tab(&d, rows, Item::Done, -1), Item::Piece(Scenery::Fans));
            assert_eq!(tab(&d, rows, Item::Piece(Scenery::Fans), 1), Item::Done);
            // left out of the tree, and its focus handed to Done
            let tree = access_tree(&Access { width, ..access(d, SceneKind::Reef, Item::StartOver) });
            assert!(tree.nodes.iter().all(|(id, _)| *id != item_id(Item::StartOver)));
            assert_eq!(tree.focus, item_id(Item::Done));
        }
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
        // No crab or jellyfish. Manta goes straight to the scenery.
        let no_crab = Settings { reef: SceneOptions { crab: false, jelly: false, fish_count: 3, ..d.reef }, ..d };
        assert_eq!(next_focus(&no_crab, Reef, Item::FishSize, 1), Item::Spread);
        assert_eq!(next_focus(&no_crab, Reef, Item::Crab, 1), Item::Jelly);
        assert_eq!(next_focus(&no_crab, Reef, Item::Jelly, 1), Item::Manta);
        assert_eq!(next_focus(&no_crab, Reef, Item::Manta, 1), Item::Reset);
        assert_eq!(next_focus(&no_crab, Reef, Item::Reset, 1), Item::Piece(Scenery::Anemone));
        assert_eq!(next_focus(&no_crab, Reef, Item::Done, -1), Item::StartOver);
        assert_eq!(next_focus(&no_crab, Reef, Item::StartOver, -1), Item::Piece(Scenery::Fans));
        assert_eq!(next_focus(&d, SceneKind::Surface, Item::Shown, 1), Item::Tilt);
        assert_eq!(next_focus(&d, SceneKind::Surface, Item::Fish, 1), Item::Jelly);
        // the two buttons before Done, then three manta rays' last spread
        assert_eq!(next_focus(&d, SceneKind::Surface, Item::Done, -1), Item::StartOver);
        assert_eq!(next_focus(&d, SceneKind::Surface, Item::StartOver, -1), Item::Reset);
        assert_eq!(next_focus(&d, SceneKind::Surface, Item::Reset, -1), Item::LoopsSpread);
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
        // an animal at its usual size reads so, where 0% read as no fish at all
        assert_eq!(shown(Item::FishSize, 0), "Usual");
        assert_eq!(shown(Item::Waves, 0), "0%");
        assert_eq!(shown(Item::Spread, 20), "\u{b1}20%");
        assert_eq!(shown(Item::Spread, 0), "0%");
        assert_eq!(shown(Item::TentaclesSpread, 25), "±25%");
        assert_eq!(shown(Item::Pace, -50), "−50%");
        assert_eq!(shown(Item::Loops, 200), "+200%");
        assert_eq!(shown(Item::Tilt, 55), "55°");
        assert_eq!(shown(Item::SunSide, -4), "−0.4°");
        assert_eq!(shown(Item::SunHeight, 157), "15.7°");
        // the sizes take the mouse in fives, so the usual size is easy to hit
        assert_eq!(snap(Item::FishSize, 2.4), 0);
        assert_eq!(snap(Item::CrabSize, -93.0), -95);
        assert_eq!(snap(Item::FishSize, 197.6), 200);
        assert_eq!(snap(Item::Lowest, 41.4), 41);
    }

    #[test]
    fn scene_controls_reach_their_registry_names() {
        use SceneKind::{Aquarium, Forest, Reef, Surface};
        let mut s = Settings::default();
        let sliders = [
            (Reef, Item::LowestSpread, 12, "LowestSpread"),
            (Aquarium, Item::CrabSpread, 18, "TankCrabSpread"),
            (Forest, Item::JellySpread, 11, "ForestJellySpread"),
            (Forest, Item::Tentacles, 300, "ForestTentacles"),
            (Forest, Item::TentaclesSpread, 19, "ForestTentaclesSpread"),
            (Forest, Item::Arms, -90, "ForestArms"),
            (Forest, Item::ArmsSpread, 21, "ForestArmsSpread"),
            (Forest, Item::Weight, -80, "ForestWeight"),
            (Forest, Item::WeightSpread, 50, "ForestWeightSpread"),
            (Surface, Item::MantaSize, -95, "SurfaceMantaSize"),
            (Surface, Item::MantaSpread, 40, "SurfaceMantaSpread"),
            (Surface, Item::Pace, -50, "SurfaceMantaPace"),
            (Surface, Item::Loops, 200, "SurfaceMantaLoops"),
            (Surface, Item::PaceSpread, 30, "SurfaceMantaPaceSpread"),
            (Surface, Item::LoopsSpread, 45, "SurfaceMantaLoopsSpread"),
            (Surface, Item::Tilt, 55, "SurfaceTilt"),
            (Surface, Item::SunSide, -876, "SurfaceSunSide"),
            (Surface, Item::SunHeight, 913, "SurfaceSunAhead"),
            (Surface, Item::Waves, -100, "SurfaceWaves"),
            (Surface, Item::Hue, -70, "SurfaceHue"),
            (Surface, Item::Vividness, -100, "SurfaceVivid"),
            (Surface, Item::Brightness, 30, "SurfaceBright"),
        ];
        assert!(change_choice(&mut s, Reef, Item::Count, 1));
        assert!(change_choice(&mut s, Aquarium, Item::CrabCount, 1));
        for (scene, item, value, _) in sliders {
            assert!(live(&s, scene, item), "{item:?}");
            assert!(change_slider(&mut s, scene, item, value), "{item:?}");
            assert_eq!(slider(&s, scene, item, s.char_size).unwrap().0, value);
        }
        assert!(change_choice(&mut s, Surface, Item::MantaCount, 4));
        assert!(change_choice(&mut s, Surface, Item::MantaColors, 1));
        assert!(change_choice(&mut s, Surface, Item::Style, 3));
        assert_eq!(s.surface_opts.style, SurfaceStyle::Whitecaps);
        let piece = Item::Piece(Scenery::Clam);
        assert!(toggle(&mut s, Aquarium, piece));
        assert_eq!(checked(&s, Aquarium, piece), Some(false));
        let values = s.scene_values();
        let get = |name: &str| values.iter().find(|(n, _)| *n == wide(&format!("{name}\0"))).map(|(_, v)| *v);
        for (_, _, value, name) in sliders {
            assert_eq!(get(name), Some(value as u32), "{name}");
        }
        assert_eq!(get("SurfaceMantaCount"), Some(5));
        assert_eq!(get("SurfaceMantaBlack"), Some(0));
        assert_eq!(get("SurfaceStyle"), Some(3));
        assert_eq!(get("TankHidden"), Some(Scenery::Clam as u32));
        assert_eq!(get("Hidden"), Some(0));
        assert!(toggle(&mut s, Aquarium, piece));
        assert!(s.tank.hidden.is_empty());
    }

    #[test]
    fn every_control_in_order_is_drawn() {
        let d = Settings::default();
        for shown in SceneKind::ALL {
            let mut drawn = Vec::new();
            for item in items(shown) {
                let n = choice(&d, shown, item).1;
                assert_eq!(n, choice_names(item).len(), "{item:?}");
                let kinds = [
                    checked(&d, shown, item).is_some(),
                    slider(&d, shown, item, d.char_size).is_some(),
                    n > 0,
                    item.heading(),
                    matches!(item, Item::Done | Item::Reset | Item::StartOver),
                ];
                assert_eq!(kinds.into_iter().filter(|&yes| yes).count(), 1, "{item:?}");
                assert!(!drawn.contains(&item), "{item:?} appears twice");
                drawn.push(item);
            }
        }
    }

    fn access(s: Settings, shown: SceneKind, focus: Item) -> Access {
        let monitor = Monitor { w: 1920, h: 1080, scale: 1.0 };
        Access { s, shown, focus, error: false, width: WIDE, dpi: 96.0, scroll: 0.0, options_scroll: 0.0, monitor }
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
    fn rows_carry_upstreams_tips_and_screen_readers_read_them() {
        for item in all_items().filter(|i| i.spread()) {
            assert_eq!(tip(item), Some(SPREAD_TIP), "{item:?}");
        }
        // knobs take the sentence their species or place keeps
        assert_eq!(tip(Item::Pace), Some("How fast a manta ray flies. Its wings beat faster with it."));
        let tilt = SceneKind::Surface.place().knobs.iter().find(|k| k.key == "tilt").map(|k| k.about);
        assert_eq!(tip(Item::Tilt), tilt);
        let tipped = [
            Item::OledDrift,
            Item::Rate,
            Item::Size,
            Item::Scene,
            Item::Shown,
            Item::Lowest,
            Item::Legs,
            Item::Tentacles,
            Item::Arms,
            Item::Weight,
            Item::Loops,
            Item::MantaColors,
            Item::SunSide,
            Item::SunHeight,
            Item::Waves,
            Item::Style,
            Item::Hue,
            Item::Vividness,
            Item::Brightness,
            Item::Piece(Scenery::Anemone),
        ];
        for item in tipped {
            assert!(tip(item).is_some(), "{item:?}");
        }
        // the shared options and the buttons that aren't plain have their own
        for item in [Item::Music, Item::GiveWay, Item::Status, Item::Clock, Item::Colors, Item::Reset, Item::StartOver]
        {
            assert!(tip(item).is_some(), "{item:?}");
        }
        // plain ones have none
        for item in [Item::Volume, Item::Fish, Item::Count, Item::FishSize, Item::Done] {
            assert_eq!(tip(item), None, "{item:?}");
        }
        for t in all_items().filter_map(tip) {
            assert!(!t.chars().any(|c| matches!(c as u32, 0x2013 | 0x2014) || c == ';'), "{t}");
        }
        let tree = access_tree(&access(Settings::default(), SceneKind::Reef, Item::Done));
        assert_eq!(node(&tree, item_id(Item::Lowest)).description(), tip(Item::Lowest));
        // one fish by default, so its size spread is off and says why
        let why = format!("{SPREAD_TIP} Pick more than one above first.");
        assert_eq!(node(&tree, item_id(Item::Spread)).description(), Some(why.as_str()));
        assert_eq!(node(&tree, item_id(Item::Done)).description(), None);
    }

    #[test]
    fn a_grayed_out_row_says_what_turns_it_on() {
        let mut s = Settings::default();
        // the wallpaper's music is off by default
        assert_eq!(
            why_off(&s, SceneKind::Reef, Item::GiveWay),
            Some("Turn on Play music on the wallpaper to use this.")
        );
        assert_eq!(why_off(&s, SceneKind::Reef, Item::Volume), None);
        s.music = false;
        assert!(tip_text(&s, SceneKind::Reef, Item::Volume).is_some_and(|t| t.starts_with("Turn on music")));
        // the animal's own switch comes before its count
        s.reef.crab = false;
        for item in [Item::CrabCount, Item::CrabSize, Item::CrabSpread] {
            assert_eq!(why_off(&s, SceneKind::Reef, item), Some("Turn on Show the crab to change this."), "{item:?}");
        }
        assert_eq!(why_off(&s, SceneKind::Aquarium, Item::Lowest), Some("The fish swims lower only on the reef."));
        // every grayed-out row has a reason, and rows that are on have none
        for shown in SceneKind::ALL {
            for item in items(shown).filter(|i| !i.heading()) {
                assert_eq!(why_off(&s, shown, item).is_some(), !live(&s, shown, item), "{shown:?} {item:?}");
            }
        }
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
            (Item::LowestSpread, Role::Slider, "Lowest spread"),
            (Item::FishSize, Role::Slider, "Fish size"),
            (Item::Spread, Role::Slider, "Size spread"),
            (Item::Crab, Role::CheckBox, "Show the crab"),
            (Item::CrabCount, Role::RadioGroup, "Crabs"),
            (Item::Legs, Role::RadioGroup, "Crab's legs"),
            (Item::CrabSize, Role::Slider, "Crab size"),
            (Item::CrabSpread, Role::Slider, "Crab spread"),
            (Item::Jelly, Role::CheckBox, "Show jellyfish"),
            (Item::JellyCount, Role::RadioGroup, "Jellyfish"),
            (Item::JellySize, Role::Slider, "Jellyfish size"),
            (Item::JellySpread, Role::Slider, "Jellyfish spread"),
            (Item::Tentacles, Role::Slider, "Tentacles"),
            (Item::TentaclesSpread, Role::Slider, "Tentacle spread"),
            (Item::Arms, Role::Slider, "Mouth arms"),
            (Item::ArmsSpread, Role::Slider, "Arm spread"),
            (Item::Weight, Role::Slider, "Weight"),
            (Item::WeightSpread, Role::Slider, "Weight spread"),
            (Item::Manta, Role::CheckBox, "Show manta rays"),
            (Item::MantaCount, Role::RadioGroup, "Manta rays"),
            (Item::MantaColors, Role::RadioGroup, "Manta colors"),
            (Item::MantaSize, Role::Slider, "Manta size"),
            (Item::MantaSpread, Role::Slider, "Manta spread"),
            (Item::Pace, Role::Slider, "Pace"),
            (Item::PaceSpread, Role::Slider, "Pace spread"),
            (Item::Loops, Role::Slider, "Somersaults"),
            (Item::LoopsSpread, Role::Slider, "Somersault spread"),
            (Item::Reset, Role::Button, "Usual sizes"),
            (Item::SceneryHeading, Role::Heading, "Scenery"),
            (Item::Piece(Scenery::Anemone), Role::CheckBox, "Anemone and its mound"),
            (Item::Piece(Scenery::Fans), Role::CheckBox, "Red sea fans"),
            (Item::StartOver, Role::Button, "Restart scene"),
            (Item::Done, Role::Button, "Done"),
        ];
        assert_eq!(items(SceneKind::Reef).collect::<Vec<_>>(), controls.map(|c| c.0));
        for (item, role, name) in controls {
            let n = node(&tree, item_id(item));
            assert_eq!((n.role(), n.label()), (role, Some(name)), "{item:?}");
        }
        let segments: [(Item, &[&str]); 10] = [
            (Item::Rate, &["30 fps", "60 fps"]),
            (Item::Colors, &["Reef", "Green", "Amber", "White"]),
            (Item::Scene, &["Reef", "Aquarium", "Forest", "Surface", "Random"]),
            (Item::Shown, &["Reef", "Aquarium", "Forest", "Surface"]),
            (Item::Count, &["1", "2", "3", "4", "5", "6", "7", "8", "9"]),
            (Item::CrabCount, &["1", "2", "3", "4", "5", "6", "7", "8", "9"]),
            (Item::Legs, &["Outlined", "Strokes"]),
            (Item::JellyCount, &["1", "2", "3", "4", "5", "6", "7", "8", "9"]),
            (Item::MantaCount, &["1", "2", "3", "4", "5"]),
            (Item::MantaColors, &["Black", "Chevron"]),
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
        // UIA's localized control type, so Narrator doesn't say "region"
        assert_eq!(window.role_description(), Some("window"));
        assert_eq!(tree.tree.as_ref().map(|t| t.root), Some(WINDOW_ID));
        // the left column and the tab, the middle column in a group, the line
        // under the scene, the footer, Start over and Done
        let mut top: Vec<NodeId> = LEFT.into_iter().chain([Item::Shown]).map(item_id).collect();
        top.extend([MIDDLE_ID, CHARS_ID, FOOTER_ID, item_id(Item::StartOver), item_id(Item::Done)]);
        assert_eq!(window.children(), top.as_slice());
        let middle = node(&tree, MIDDLE_ID);
        assert_eq!((middle.role(), middle.label()), (Role::Group, Some("Reef options")));
        let rows: Vec<NodeId> = items(SceneKind::Reef).filter(|i| i.middle()).map(item_id).collect();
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
        assert_eq!(reads(&tree, Item::CrabSize), (Some(0.0), Some(-95.0), Some(200.0), Some("Usual"), true));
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
        let surface = access_tree(&access(s, SceneKind::Surface, Item::Style));
        assert_eq!(node(&surface, item_id(Item::SurfaceHeading)).role(), Role::Heading);
        assert_eq!(reads(&surface, Item::SunSide), (Some(44.4), Some(-95.0), Some(95.0), Some("44.4°"), false));
        assert_eq!(node(&surface, item_id(Item::SunSide)).numeric_value_step(), Some(0.1));
        assert_eq!(toggles(&surface, Item::Style), picked(2, 4));
        assert_eq!(toggles(&surface, Item::MantaCount), picked(2, 5));
        assert_eq!(toggles(&surface, Item::MantaColors), picked(0, 2));
        assert_eq!(reads(&surface, Item::MantaSpread), (Some(25.0), Some(0.0), Some(50.0), Some("±25%"), false));
        assert_eq!(surface.focus, segment_id(Item::Style, 2));
        assert!(surface.nodes.iter().all(|(id, _)| *id != item_id(Item::Crab)));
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
        assert_eq!(
            node(&tree, segment_id(Item::Count, 4)).bounds(),
            at(segment(Item::Count, row(Item::Count, WIDE), 4, 9))
        );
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
        for item in all_items() {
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
        for shown in SceneKind::ALL {
            let tree = access_tree(&access(Settings::default(), shown, Item::Done));
            assert!(tree.nodes.iter().all(|(id, _)| ids.contains(id)));
            let controls: usize = items(shown).map(|i| 1 + choice_names(i).len()).sum();
            assert_eq!(tree.nodes.len(), controls + 4);
        }
    }

    #[test]
    fn usual_sizes_takes_the_mouse_only_on_its_button() {
        let s = Settings::default();
        let rows = Rows { width: WIDE, shown: SceneKind::Reef, offset: 0.0 };
        let rows = Rows { offset: rows.reveal(Item::Reset), ..rows };
        let b = reset_button(rows.row(Item::Reset));
        assert_eq!(rows.hit(&s, (b.left + b.right) / 2.0, mid(&b)), Some(Item::Reset));
        assert_eq!(rows.hit(&s, b.right + 20.0, mid(&b)), None);
        // beside it, the row still shows its tip
        assert_eq!(rows.under(b.right + 20.0, mid(&b)), Some(Item::Reset));
    }

    #[test]
    fn a_screen_reader_can_type_a_slider_value_as_it_reads() {
        let text = |s: &str| asked_value(Item::FishSize, Some(&ActionData::Value(s.into())));
        assert_eq!(text("40"), Some(40.0));
        assert_eq!(text(" 40 % "), Some(40.0));
        assert_eq!(text("+50%"), Some(50.0));
        assert_eq!(text("\u{2212}95%"), Some(-95.0));
        assert_eq!(text("-95"), Some(-95.0));
        assert_eq!(text("\u{b1}20%"), Some(20.0));
        assert_eq!(text("−44.4°"), Some(-44.4));
        assert_eq!(text("loud"), None);
        // what a size reads at 0, and only there
        assert_eq!(text(" usual "), Some(0.0));
        assert_eq!(asked_value(Item::Waves, Some(&ActionData::Value("Usual".into()))), None);
        assert_eq!(text("NaN"), None);
        assert_eq!(asked_value(Item::Volume, Some(&ActionData::NumericValue(12.5))), Some(12.5));
        assert_eq!(asked_value(Item::Volume, Some(&ActionData::NumericValue(f64::INFINITY))), None);
        assert_eq!(asked_value(Item::Volume, None), None);
    }
}
