//! Live wallpaper (/wallpaper): the reef drawn behind the desktop icons, one
//! window and one fish per monitor, with a tray icon to pause it, turn its
//! music on or off, open Settings, start it with Windows or quit.
//!
//! Getting behind the icons follows Gerald Degeneve's "Draw Behind Desktop
//! Icons in Windows 8+" (CodeProject, 2014) and the desktop code of Lively
//! Wallpaper (github.com/rocksdanister/lively, WinDesktopCore.cs), which also
//! quotes Microsoft's notes on the 24H2 layout; only the approach is taken
//! here. Sent the undocumented message 0x052C, Progman (Explorer's desktop
//! window) gives the wallpaper a WorkerW window of its own behind the icons.
//! Then, depending on the Windows version:
//!
//!   raised (Windows 11 24H2 and later): Progman has no redirection bitmap,
//!     the icons (SHELLDLL_DefView) are a layered child of it and the
//!     wallpaper is a WorkerW child at the bottom. The reef goes in between
//!     as layered children of Progman with full opacity (Microsoft's advice
//!     for that layout). Windows makes layered child windows only for a
//!     program whose manifest declares Windows 8 or later, which ours does.
//!     The same flip-model swap chain as everywhere else draws into them.
//!   classic: the icons move to a top-level WorkerW and the wallpaper is the
//!     next top-level WorkerW in the z-order, which becomes the reef's parent.
//!
//! The tray menu follows the Windows dark mode through uxtheme's unnamed
//! SetPreferredAppMode export (ordinal 135), as documented by
//! github.com/ysc3839/win32-darkmode.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::{w, Result, BOOL, PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MapWindowPoints, MonitorFromRect, MonitorFromWindow, RedrawWindow, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegGetValueW, RegNotifyChangeKeyValue, RegSetKeyValueW, HKEY,
    HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, REG_OPTION_NON_VOLATILE, REG_ROUTINE_FLAGS, REG_SZ,
    RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
};
use windows::Win32::System::RemoteDesktop::{
    WTSDisconnected, WTSFreeMemory, WTSQuerySessionInformationW, WTSRegisterSessionNotification, WTSSessionInfoEx,
    WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION, WTSINFOEXW, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
};
use windows::Win32::System::SystemInformation::{GetVersionExW, OSVERSIONINFOW};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::Win32::UI::Controls::{LoadIconMetric, LIM_SMALL};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4, QUNS_NOT_PRESENT,
    QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::log;
use crate::settings::Settings;

/// The hidden window that owns the tray icon and hears the broadcasts.
pub const TRAY_CLASS: PCWSTR = w!("AsciiReefWallpaper");
const WM_TRAY: u32 = WM_APP + 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
/// Tray menu commands. The installer and the test harness send them too.
pub const ID_PAUSE: u32 = 1;
pub const ID_SETTINGS: u32 = 2;
pub const ID_STARTUP: u32 = 3;
pub const ID_QUIT: u32 = 4;
pub const ID_MUSIC: u32 = 5;
pub const ID_BATTERY: u32 = 6;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVED_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const RUN_VALUE: PCWSTR = w!("ASCII Reef");
/// Progman's message that splits the wallpaper from the icons.
const SPAWN_WORKERW: u32 = 0x052C;
/// How often covered monitors and the desktop windows are checked.
const CHECK_EVERY: Duration = Duration::from_millis(500);
/// How long to wait for Explorer's desktop before giving up, on a first start.
const GIVE_UP: Duration = Duration::from_secs(60);
/// After a monitor's window couldn't be made: the first wait before trying
/// again, doubled on every failure up to the last.
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_MOST: Duration = Duration::from_secs(60);

struct Tray {
    paused: Cell<bool>,
    locked: Cell<bool>,
    /// the session's screen went to another PC (Remote Desktop) or nowhere
    disconnected: Cell<bool>,
    /// the session's screen is a Remote Desktop client's
    remote: Cell<bool>,
    /// look at the desktop at once instead of at the next check
    check_now: Cell<bool>,
    /// the icon is in the taskbar
    shown: Cell<bool>,
    icon: Cell<HICON>,
    taskbar_created: Cell<u32>,
}

thread_local! {
    static TRAY: Tray = const {
        Tray {
            paused: Cell::new(false),
            locked: Cell::new(false),
            disconnected: Cell::new(false),
            remote: Cell::new(false),
            check_now: Cell::new(false),
            shown: Cell::new(false),
            icon: Cell::new(HICON(std::ptr::null_mut())),
            taskbar_created: Cell::new(0),
        }
    };
}

/// Paused from the tray menu, the session is locked, or nobody can see its screen.
pub fn paused() -> bool {
    TRAY.with(|t| t.paused.get() || t.locked.get() || t.disconnected.get())
}

/// The desktop is on screen: the session isn't locked or in the background.
pub fn on_screen() -> bool {
    TRAY.with(|t| !t.locked.get() && !t.disconnected.get())
}

/// A Remote Desktop client has the session's screen, so every frame drawn
/// has to be sent to it.
pub fn remote() -> bool {
    TRAY.with(|t| t.remote.get())
}

/// Explorer may have come back (the taskbar was made again): look at once.
pub fn take_check_now() -> bool {
    TRAY.with(|t| t.check_now.replace(false))
}

/// Whether the session starts out locked or disconnected. Later changes
/// arrive as WM_WTSSESSION_CHANGE.
fn session_state() -> (bool, bool) {
    let mut buf = PWSTR::null();
    let mut bytes = 0u32;
    unsafe {
        if WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut buf, &mut bytes).is_err()
            || buf.is_null()
        {
            return (false, false);
        }
        let info = &*(buf.0 as *const WTSINFOEXW);
        let state = if info.Level == 1 && bytes as usize >= std::mem::size_of::<WTSINFOEXW>() {
            let l1 = info.Data.WTSInfoExLevel1;
            // WTS_SESSIONSTATE_LOCK is 0; the values were swapped only on Windows 7
            (l1.SessionFlags as u32 == WTS_SESSIONSTATE_LOCK, l1.SessionState == WTSDisconnected)
        } else {
            (false, false)
        };
        WTSFreeMemory(buf.0 as *mut _);
        state
    }
}

/// When to try again after something failed: never while it works, `first`
/// after the first failure, twice as long after each next, up to `most`.
/// The default is for monitors that got no window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Retry {
    first: Duration,
    most: Duration,
    wait: Duration,
    at: Option<Instant>,
}

impl Default for Retry {
    fn default() -> Retry {
        Retry::new(RETRY_FIRST, RETRY_MOST)
    }
}

impl Retry {
    pub const fn new(first: Duration, most: Duration) -> Retry {
        Retry { first, most, wait: Duration::ZERO, at: None }
    }

    pub fn failed(&mut self, now: Instant) {
        self.wait = if self.wait.is_zero() { self.first } else { (self.wait * 2).min(self.most) };
        self.at = Some(now + self.wait);
    }

    pub fn succeeded(&mut self) {
        *self = Retry::new(self.first, self.most);
    }

    pub fn due(&self, now: Instant) -> bool {
        self.at.is_some_and(|t| now >= t)
    }

    /// A failure is waiting out its time.
    pub fn waiting(&self, now: Instant) -> bool {
        self.at.is_some_and(|t| now < t)
    }

    pub fn wait(&self) -> Duration {
        self.wait
    }
}

// ---- the desktop ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layout {
    Raised,
    Classic,
}

/// Where the reef's windows go.
#[derive(Clone, Copy, Debug)]
pub struct Desktop {
    pub layout: Layout,
    progman: HWND,
    /// Progman (raised) or the wallpaper's WorkerW (classic)
    parent: HWND,
    /// raised: the icons, which stay on top of the reef
    icons: HWND,
    /// raised: the wallpaper's WorkerW, kept at the bottom
    wallpaper: HWND,
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn child(parent: Option<HWND>, after: Option<HWND>, class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(parent, after, class, PCWSTR::null()) }.ok().filter(|h| !h.is_invalid())
}

fn alive(h: HWND) -> bool {
    !h.is_invalid() && unsafe { IsWindow(Some(h)) }.as_bool()
}

impl Desktop {
    /// Explorer's desktop, split so the wallpaper has a window of its own.
    pub fn find() -> Option<Desktop> {
        let progman = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }.ok().filter(|h| !h.is_invalid())?;
        // Nothing happens when the WorkerW is already there.
        unsafe {
            SendMessageTimeoutW(progman, SPAWN_WORKERW, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);
        }
        let ex = unsafe { GetWindowLongPtrW(progman, GWL_EXSTYLE) } as u32;
        if ex & WS_EX_NOREDIRECTIONBITMAP.0 != 0 {
            let icons = child(Some(progman), None, w!("SHELLDLL_DefView"))?;
            let wallpaper = child(Some(progman), None, w!("WorkerW")).unwrap_or_default();
            return Some(Desktop { layout: Layout::Raised, progman, parent: progman, icons, wallpaper });
        }
        // The top-level window that holds the icons; the wallpaper's WorkerW comes right after it.
        unsafe extern "system" fn each(top: HWND, data: LPARAM) -> BOOL {
            let found = &mut *(data.0 as *mut Option<HWND>);
            if child(Some(top), None, w!("SHELLDLL_DefView")).is_some() {
                *found = Some(top);
                return FALSE;
            }
            TRUE
        }
        let mut top: Option<HWND> = None;
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut top as *mut Option<HWND> as isize));
        }
        let top = top?;
        // Still inside Progman means the split didn't happen, and the next
        // WorkerW would be behind Progman, out of sight.
        if top == progman {
            return None;
        }
        let wallpaper = child(None, Some(top), w!("WorkerW"))?;
        Some(Desktop { layout: Layout::Classic, progman, parent: wallpaper, icons: HWND::default(), wallpaper })
    }

    pub fn parent(&self) -> HWND {
        self.parent
    }

    /// Whether the windows found are still Explorer's desktop. The raised
    /// layout's WorkerW doesn't count: the reef's windows are Progman's
    /// children, and `follow_wallpaper` finds a new WorkerW.
    pub fn alive(&self) -> bool {
        let progman = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }.unwrap_or_default();
        progman == self.progman
            && alive(self.parent)
            && match self.layout {
                Layout::Raised => alive(self.icons),
                Layout::Classic => true,
            }
    }

    /// Raised layout: when Explorer replaces the wallpaper's WorkerW (a
    /// slideshow does at each picture), take the new one so `keep_order` can
    /// put it under the reef, without remaking the reef's windows.
    pub fn follow_wallpaper(&mut self) {
        if self.layout != Layout::Raised || alive(self.wallpaper) {
            return;
        }
        let had = !self.wallpaper.is_invalid();
        if had {
            // as `find` does, in case Explorer is waiting to be asked
            unsafe {
                SendMessageTimeoutW(self.progman, SPAWN_WORKERW, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);
            }
        }
        let now = child(Some(self.progman), None, w!("WorkerW")).unwrap_or_default();
        if had || !now.is_invalid() {
            log::info(if now.is_invalid() {
                "the wallpaper's WorkerW is gone; keeping the reef's windows"
            } else {
                "the wallpaper has a new WorkerW; keeping the reef's windows"
            });
        }
        self.wallpaper = now;
    }

    /// Layered windows for the raised layout.
    pub fn layered(&self) -> bool {
        self.layout == Layout::Raised
    }

    /// A window of `class` covering `screen` (screen coordinates), behind the icons.
    pub fn create_view(&self, hinst: HINSTANCE, class: PCWSTR, screen: RECT) -> Result<HWND> {
        // as a rectangle, so a right-to-left (mirrored) parent swaps the sides
        let mut corners = [POINT { x: screen.left, y: screen.top }, POINT { x: screen.right, y: screen.bottom }];
        unsafe {
            MapWindowPoints(None, Some(self.parent), &mut corners);
        }
        let at = POINT { x: corners[0].x.min(corners[1].x), y: corners[0].y.min(corners[1].y) };
        // no WM_PARENTNOTIFY to Explorer's window when the reef's come and go
        let ex = WS_EX_NOPARENTNOTIFY | if self.layered() { WS_EX_LAYERED } else { WINDOW_EX_STYLE(0) };
        let hwnd = unsafe {
            CreateWindowExW(
                ex,
                class,
                w!("ASCII Reef"),
                WS_CHILD | WS_DISABLED,
                at.x,
                at.y,
                screen.right - screen.left,
                screen.bottom - screen.top,
                Some(self.parent),
                None,
                Some(hinst),
                None,
            )?
        };
        let placed = unsafe {
            if self.layered() {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA).and_then(|_| {
                    SetWindowPos(
                        hwnd,
                        Some(self.icons),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    )
                })
            } else {
                SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )
            }
        };
        if let Err(e) = placed {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return Err(e);
        }
        self.keep_order();
        Ok(hwnd)
    }

    /// Raised layout: the wallpaper's WorkerW stays the last child, under the reef.
    pub fn keep_order(&self) {
        if self.layout != Layout::Raised || !alive(self.wallpaper) {
            return;
        }
        let last = unsafe { GetWindow(self.progman, GW_CHILD).and_then(|c| GetWindow(c, GW_HWNDLAST)) };
        if last.ok() != Some(self.wallpaper) {
            log::info("the wallpaper's WorkerW moved; putting it back under the reef");
            unsafe {
                let _ = SetWindowPos(
                    self.wallpaper,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    /// After the reef's windows are gone: the classic WorkerW paints the
    /// wallpaper again, when Explorer gets to it (never waited on, in case
    /// Explorer hangs).
    pub fn detached(&self) {
        if self.layout == Layout::Classic && alive(self.parent) {
            unsafe {
                let _ = RedrawWindow(Some(self.parent), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
            }
        }
    }
}

/// The monitor's DPI, for the character size (a child window reports the
/// DPI of Progman's monitor, whatever monitor it's on). 0 if unknown.
pub fn monitor_dpi(screen: &RECT) -> u32 {
    let (mut x, mut y) = (0u32, 0u32);
    let mon = unsafe { MonitorFromRect(screen, MONITOR_DEFAULTTONEAREST) };
    match unsafe { GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y) } {
        Ok(()) => x,
        Err(_) => 0,
    }
}

// ---- covered monitors ----

/// A window that may hide a monitor: its rectangle, and the monitor it's
/// maximized on.
#[derive(Clone, Copy, Debug)]
struct Cover {
    rect: RECT,
    zoomed_on: Option<RECT>,
}

fn contains(outer: &RECT, inner: &RECT) -> bool {
    outer.left <= inner.left && outer.top <= inner.top && outer.right >= inner.right && outer.bottom >= inner.bottom
}

/// How much of the desktop has to be hidden, by all the windows on it
/// together, before a monitor rests. Lively Wallpaper pauses at 95% too.
/// The scene in Settings rests at the same share.
pub const COVERED_SHARE: f64 = 0.95;

/// How much of `area` (0.0 to 1.0) the rectangles hide between them,
/// overlaps counted once. Sweeps the strips between window edges and adds
/// up the merged heights in each.
fn covered_share(area: &RECT, rects: impl Iterator<Item = RECT>) -> f64 {
    let total = (area.right - area.left) as i64 * (area.bottom - area.top) as i64;
    if total <= 0 {
        return 0.0;
    }
    let clipped: Vec<RECT> = rects
        .map(|r| RECT {
            left: r.left.max(area.left),
            top: r.top.max(area.top),
            right: r.right.min(area.right),
            bottom: r.bottom.min(area.bottom),
        })
        .filter(|r| r.left < r.right && r.top < r.bottom)
        .collect();
    let mut xs: Vec<i32> = clipped.iter().flat_map(|r| [r.left, r.right]).collect();
    xs.sort_unstable();
    xs.dedup();
    let mut hidden = 0i64;
    let mut spans: Vec<(i32, i32)> = Vec::new();
    for strip in xs.windows(2) {
        let (x0, x1) = (strip[0], strip[1]);
        spans.clear();
        spans.extend(clipped.iter().filter(|r| r.left <= x0 && r.right >= x1).map(|r| (r.top, r.bottom)));
        spans.sort_unstable();
        let (mut height, mut end) = (0i64, i32::MIN);
        for &(top, bottom) in &spans {
            let from = top.max(end);
            if bottom > from {
                height += (bottom - from) as i64;
            }
            end = end.max(bottom);
        }
        hidden += height * (x1 - x0) as i64;
    }
    hidden as f64 / total as f64
}

/// A monitor is covered by a window maximized on it, a window over all of
/// it, or windows that between them hide nearly all of its work area (two
/// snapped side by side, say).
fn is_covered(monitor: &RECT, work: &RECT, covers: &[Cover]) -> bool {
    covers.iter().any(|c| c.zoomed_on.as_ref() == Some(monitor) || contains(&c.rect, monitor))
        || covered_share(work, covers.iter().map(|c| c.rect)) >= COVERED_SHARE
}

/// The monitor without its taskbar, so snapped windows can fill it whatever
/// the taskbar's height. The whole monitor if Windows doesn't say.
pub(crate) fn work_area(monitor: &RECT) -> RECT {
    let mon = unsafe { MonitorFromRect(monitor, MONITOR_DEFAULTTONULL) };
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !mon.is_invalid() && unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() && mi.rcMonitor == *monitor {
        mi.rcWork
    } else {
        *monitor
    }
}

/// A window that isn't maximized fills the whole monitor, taskbar and all:
/// a game, a video or a slide show. With the taskbar set to hide, a
/// maximized window fills it too, so those don't count.
fn is_full_screen(monitor: &RECT, covers: &[Cover]) -> bool {
    covers.iter().any(|c| c.zoomed_on.is_none() && contains(&c.rect, monitor))
}

/// A layered window made fully see-through (alpha 0) hides nothing.
fn invisible_layered(h: HWND, ex: u32) -> bool {
    if ex & WS_EX_LAYERED.0 == 0 {
        return false;
    }
    let mut alpha = 255u8;
    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
    // fails for windows drawn with UpdateLayeredWindow, which count as covering
    let read = unsafe { GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut flags)) };
    read.is_ok() && flags.0 & LWA_ALPHA.0 != 0 && alpha == 0
}

/// Cloaked: on another virtual desktop, or held back by Windows (a
/// suspended app).
pub fn cloaked(h: HWND) -> bool {
    let mut cloaked = 0u32;
    let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4) };
    cloaked != 0
}

/// `h` if it can hide what's under it: visible, not minimized, not cloaked
/// (another virtual desktop, a suspended app), not a click-through or fully
/// see-through overlay, not this program's, and not one of the shell's own
/// windows unless `shell` says they count.
unsafe fn cover_of(h: HWND, shell: bool) -> Option<Cover> {
    if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
        return None;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(h, Some(&mut pid));
    if pid == std::process::id() {
        return None;
    }
    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
    if ex & WS_EX_TRANSPARENT.0 != 0 || invisible_layered(h, ex) || cloaked(h) {
        return None;
    }
    let class = class_of(h);
    if !shell && matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
        return None;
    }
    let mut rect = RECT::default();
    let frame = DwmGetWindowAttribute(
        h,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut rect as *mut RECT as *mut _,
        std::mem::size_of::<RECT>() as u32,
    );
    if frame.is_err() && GetWindowRect(h, &mut rect).is_err() {
        return None;
    }
    let zoomed_on = if IsZoomed(h).as_bool() {
        let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONULL);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        (!mon.is_invalid() && GetMonitorInfoW(mon, &mut mi).as_bool()).then_some(mi.rcMonitor)
    } else {
        None
    };
    Some(Cover { rect, zoomed_on })
}

/// How much of `area` (screen pixels, 0.0 to 1.0) the windows above `hwnd`
/// hide between them, counting the ones `cover_of` takes. The scene in
/// Settings rests on it. The desktop and the taskbar count here: above
/// Settings, they hide it like any window would.
pub fn hidden_share(hwnd: HWND, area: &RECT) -> f64 {
    let mut rects = Vec::new();
    let mut above = unsafe { GetWindow(hwnd, GW_HWNDPREV) };
    // windows moving in the z-order meanwhile could send the walk round for ever
    for _ in 0..4096 {
        let Ok(h) = above else { break };
        rects.extend(unsafe { cover_of(h, true) }.map(|c| c.rect));
        above = unsafe { GetWindow(h, GW_HWNDPREV) };
    }
    covered_share(area, rects.into_iter())
}

/// Windows that can hide the desktop (`cover_of`).
fn covers() -> Vec<Cover> {
    unsafe extern "system" fn each(h: HWND, data: LPARAM) -> BOOL {
        let list = &mut *(data.0 as *mut Vec<Cover>);
        list.extend(cover_of(h, false));
        TRUE
    }
    let mut list: Vec<Cover> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut list as *mut Vec<Cover> as isize));
    }
    list
}

/// What a look at the screen found.
pub struct Look {
    /// One per monitor: it can't be seen, since a maximized or full-screen
    /// window is on it, windows together hide nearly all of it, or a
    /// full-screen Direct3D game or presentation runs.
    pub covered: Vec<bool>,
    /// Why the wallpaper's music should rest: something full screen is up,
    /// a screen saver runs or nobody is at this session.
    pub busy: Option<&'static str>,
}

pub fn look(monitors: &[RECT]) -> Look {
    let state = unsafe { SHQueryUserNotificationState() }.ok();
    // Not QUNS_BUSY: it's all a process off the input desktop ever gets, and
    // the scan below finds full-screen windows on these monitors itself.
    let busy = match state {
        Some(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) => Some("a full-screen app is running"),
        Some(QUNS_NOT_PRESENT) => Some("a screen saver is running or nobody is at this session"),
        _ => None,
    };
    if matches!(state, Some(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)) {
        return Look { covered: vec![true; monitors.len()], busy };
    }
    let list = if monitors.is_empty() { Vec::new() } else { covers() };
    let covered = monitors.iter().map(|m| is_covered(m, &work_area(m), &list)).collect();
    let busy =
        busy.or_else(|| monitors.iter().any(|m| is_full_screen(m, &list)).then_some("a full-screen window is open"));
    Look { covered, busy }
}

// ---- Start with Windows ----

/// The Run entry's command line.
fn run_command(exe: &Path) -> String {
    format!("\"{}\" /wallpaper", exe.display())
}

/// Windows opens a .scr as a screen saver whatever its arguments, so only a
/// copy named .exe can start the wallpaper at sign-in.
fn can_start_with_windows(exe: &Path) -> bool {
    exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

fn same_command(value: &str, exe: &Path) -> bool {
    value.trim().eq_ignore_ascii_case(&run_command(exe))
}

/// Task Manager's Startup apps page marks a disabled entry with an odd first byte.
fn approved(data: Option<&[u8]>) -> bool {
    data.and_then(|d| d.first()).is_none_or(|b| b & 1 == 0)
}

fn read_value(key: PCWSTR, name: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let mut size = 0u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, kind, None, None, Some(&mut size)) };
    if r != ERROR_SUCCESS || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, kind, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size))
    };
    (r == ERROR_SUCCESS).then(|| {
        buf.truncate(size as usize);
        buf
    })
}

fn read_string(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let bytes = read_value(key, name, RRF_RT_REG_SZ)?;
    let wide: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    Some(String::from_utf16_lossy(&wide[..end]))
}

fn starts_with_windows(exe: &Path) -> bool {
    read_string(RUN_KEY, RUN_VALUE).is_some_and(|v| same_command(&v, exe))
        && approved(read_value(APPROVED_KEY, RUN_VALUE, RRF_RT_REG_BINARY).as_deref())
}

fn set_start_with_windows(exe: &Path, on: bool) -> Result<()> {
    if on {
        let wide: Vec<u16> = run_command(exe).encode_utf16().chain(Some(0)).collect();
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_VALUE,
                REG_SZ.0,
                Some(wide.as_ptr() as *const _),
                (wide.len() * 2) as u32,
            )
            .ok()?;
        }
    } else {
        let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE) };
        if r != ERROR_SUCCESS && r != ERROR_FILE_NOT_FOUND {
            r.ok()?;
        }
    }
    // A "disabled" mark from Task Manager would keep it off; on or off, it's stale now.
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED_KEY, RUN_VALUE);
    }
    Ok(())
}

fn exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

fn toggle_startup() {
    let Some(exe) = exe().filter(|e| can_start_with_windows(e)) else { return };
    let on = !starts_with_windows(&exe);
    match set_start_with_windows(&exe, on) {
        Ok(()) => log::info(format!("start with Windows: {on}")),
        Err(e) => {
            log::error(format!("cannot change Start with Windows: {e}"));
            crate::message_box(&format!("ASCII Reef could not change Start with Windows.\n\n{e}"));
        }
    }
}

// ---- the tray ----

/// Saved like any other setting, so the change reaches the loop through the
/// registry watch, and Settings shows it too.
fn toggle_music() {
    let mut s = Settings::load();
    s.wallpaper_music = !s.wallpaper_music;
    match s.save() {
        Ok(()) => log::info(if s.wallpaper_music { "music on from the tray" } else { "music off from the tray" }),
        Err(e) => {
            log::error(format!("cannot change the music setting: {e}"));
            crate::message_box(&format!(
                "ASCII Reef could not turn the music {}.\n\n{e}",
                if s.wallpaper_music { "on" } else { "off" }
            ));
        }
    }
}

/// Saved the same way as the music.
fn toggle_pause_on_battery() {
    let mut s = Settings::load();
    s.pause_on_battery = !s.pause_on_battery;
    let on = if s.pause_on_battery { "on" } else { "off" };
    match s.save() {
        Ok(()) => log::info(format!("pause on battery {on} from the tray")),
        Err(e) => {
            log::error(format!("cannot change pause on battery: {e}"));
            crate::message_box(&format!("ASCII Reef could not turn Pause on battery {on}.\n\n{e}"));
        }
    }
}

fn open_settings() {
    if let Ok(h) = unsafe { FindWindowW(crate::config::CLASS, PCWSTR::null()) } {
        if !h.is_invalid() {
            unsafe {
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
            return;
        }
    }
    let spawned = exe()
        .ok_or_else(|| std::io::Error::other("no program path"))
        .and_then(|e| std::process::Command::new(e).arg("/c").spawn());
    match spawned {
        Ok(child) => unsafe {
            let _ = AllowSetForegroundWindow(child.id());
        },
        Err(e) => {
            log::error(format!("cannot open the settings: {e}"));
            crate::message_box(&format!("ASCII Reef could not open its settings.\n\n{e}"));
        }
    }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: WM_TRAY,
        hIcon: TRAY.with(|t| t.icon.get()),
        ..Default::default()
    };
    let tip = if TRAY.with(|t| t.paused.get()) { "ASCII Reef, paused" } else { "ASCII Reef" };
    for (d, s) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
        *d = s;
    }
    nid
}

/// Adds the tray icon, or updates it when it's there. False when it can't
/// (no taskbar yet); the periodic check then tries again.
fn show_icon(hwnd: HWND) -> bool {
    let mut nid = icon_data(hwnd);
    let (shown, added) = unsafe {
        if Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() {
            (true, false)
        } else {
            let added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
            (added, added)
        }
    };
    let was = TRAY.with(|t| t.shown.replace(shown));
    if shown {
        // every time, in case an earlier one didn't take: the menu needs version 4's events
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
        }
    }
    if added {
        log::info("tray icon added");
    } else if was && !shown {
        log::warn("the tray icon can't be added; trying again");
    }
    shown
}

fn show_menu(hwnd: HWND, x: i32, y: i32) {
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else { return };
    let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
    let exe = exe();
    let can = exe.as_deref().is_some_and(can_start_with_windows);
    let startup = can && exe.as_deref().is_some_and(starts_with_windows);
    unsafe {
        let _ = AppendMenuW(menu, MF_STRING | check(TRAY.with(|t| t.paused.get())), ID_PAUSE as usize, w!("Pause"));
        let s = Settings::load();
        let _ = AppendMenuW(menu, MF_STRING | check(s.wallpaper_music), ID_MUSIC as usize, w!("Music"));
        let battery = check(s.pause_on_battery);
        let _ = AppendMenuW(menu, MF_STRING | battery, ID_BATTERY as usize, w!("Pause on battery"));
        let grayed = if can { MF_ENABLED } else { MF_GRAYED };
        let _ = AppendMenuW(menu, MF_STRING | check(startup) | grayed, ID_STARTUP as usize, w!("Start with Windows"));
        // the switches together, then the window, then Quit on its own
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_SETTINGS as usize, w!("Settings..."));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_QUIT as usize, w!("Quit"));
        // the menu closes on a click elsewhere only if its window is in front
        let _ = SetForegroundWindow(hwnd);
        let side = if GetSystemMetrics(SM_MENUDROPALIGNMENT) != 0 { TPM_RIGHTALIGN } else { TPM_LEFTALIGN };
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | side;
        let cmd = TrackPopupMenuEx(menu, flags.0, x, y, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        if cmd.0 > 0 {
            command(hwnd, cmd.0 as u32);
        }
    }
}

fn command(hwnd: HWND, id: u32) {
    match id {
        ID_PAUSE => {
            let now = !TRAY.with(|t| t.paused.get());
            TRAY.with(|t| t.paused.set(now));
            log::info(if now { "paused from the tray" } else { "resumed from the tray" });
            show_icon(hwnd);
        }
        ID_MUSIC => toggle_music(),
        ID_BATTERY => toggle_pause_on_battery(),
        ID_SETTINGS => open_settings(),
        ID_STARTUP => toggle_startup(),
        ID_QUIT => crate::saver::quit("Quit in the tray menu"),
        _ => {}
    }
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let created = TRAY.with(|t| t.taskbar_created.get());
    if created != 0 && msg == created {
        // Explorer started again, or the taskbar was rebuilt for a DPI change;
        // the check that follows attaches again only if the desktop changed
        log::info("TaskbarCreated");
        TRAY.with(|t| {
            t.check_now.set(true);
            // the new taskbar has no icon
            t.shown.set(false);
        });
        show_icon(hwnd);
        return LRESULT(0);
    }
    match msg {
        WM_TRAY => {
            let event = (lp.0 & 0xFFFF) as u32;
            if event == WM_CONTEXTMENU || event == NIN_SELECT || event == NIN_KEYSELECT {
                // version 4 puts the anchor point in wParam
                let x = (wp.0 & 0xFFFF) as u16 as i16 as i32;
                let y = ((wp.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
                show_menu(hwnd, x, y);
            }
            return LRESULT(0);
        }
        WM_COMMAND => {
            command(hwnd, (wp.0 & 0xFFFF) as u32);
            return LRESULT(0);
        }
        WM_WTSSESSION_CHANGE => {
            let event = wp.0 as u32;
            match event {
                WTS_SESSION_LOCK => TRAY.with(|t| t.locked.set(true)),
                WTS_SESSION_UNLOCK => TRAY.with(|t| t.locked.set(false)),
                WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT => TRAY.with(|t| t.disconnected.set(true)),
                WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT => TRAY.with(|t| {
                    t.disconnected.set(false);
                    t.remote.set(event == WTS_REMOTE_CONNECT);
                }),
                _ => return LRESULT(0),
            }
            log::info(format!("session change {event}"));
            return LRESULT(0);
        }
        WM_CLOSE => {
            // the installer closes a running copy this way
            crate::saver::quit("asked to close");
            return LRESULT(0);
        }
        // signing out, shutting down, or the Restart Manager (ENDSESSION_CLOSEAPP)
        // closing the program so an installer can replace it
        WM_ENDSESSION => {
            if wp.0 != 0 {
                crate::saver::quit("Windows asked the program to close");
            }
            return LRESULT(0);
        }
        _ => {}
    }
    if let Some(r) = crate::saver::shared_message(msg, wp, lp) {
        return r;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// The Windows build number. Real, because the manifest declares Windows 10
/// (without it GetVersionEx stops at Windows 8).
fn windows_build() -> u32 {
    let mut v =
        OSVERSIONINFOW { dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    match unsafe { GetVersionExW(&mut v) } {
        Ok(()) => v.dwBuildNumber,
        Err(_) => 0,
    }
}

/// Menus follow the Windows dark mode (uxtheme ordinals 135 and 136, see the
/// top). Those exports mean something else before Windows 10 1809 (build
/// 17763), so older builds keep light menus.
fn allow_dark_menus() {
    if windows_build() < 17763 {
        return;
    }
    unsafe {
        let Ok(ux) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        if let Some(f) = GetProcAddress(ux, PCSTR(std::ptr::without_provenance(135))) {
            // SetPreferredAppMode(AllowDark); on 1809, AllowDarkModeForApp(true)
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set(1);
        }
        if let Some(f) = GetProcAddress(ux, PCSTR(std::ptr::without_provenance(136))) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(f);
            flush();
        }
    }
}

// ---- the whole ----

pub struct Wallpaper {
    pub tray: HWND,
    pub desktop: Option<Desktop>,
    settings: Option<(HKEY, HANDLE)>,
    pub next_check: Instant,
    started: Instant,
    pub ever_attached: bool,
    /// some monitors got no window on the last attach
    pub retry: Retry,
}

/// Watches HKCU\Software\AsciiReef, so changes in Settings show at once.
fn watch_settings() -> Option<(HKEY, HANDLE)> {
    let mut key = HKEY::default();
    let r = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            crate::settings::KEY,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_NOTIFY,
            None,
            &mut key,
            None,
        )
    };
    if r != ERROR_SUCCESS {
        log::warn(format!("cannot watch the settings: {r:?}"));
        return None;
    }
    let event = match unsafe { CreateEventW(None, true, false, PCWSTR::null()) } {
        Ok(e) => e,
        Err(e) => {
            log::warn(format!("cannot watch the settings: {e}"));
            unsafe {
                let _ = RegCloseKey(key);
            }
            return None;
        }
    };
    if !arm(key, event) {
        unsafe {
            let _ = RegCloseKey(key);
            let _ = CloseHandle(event);
        }
        return None;
    }
    Some((key, event))
}

fn arm(key: HKEY, event: HANDLE) -> bool {
    let r = unsafe { RegNotifyChangeKeyValue(key, false, REG_NOTIFY_CHANGE_LAST_SET, Some(event), true) };
    if r != ERROR_SUCCESS {
        log::warn(format!("cannot watch the settings: {r:?}"));
    }
    r == ERROR_SUCCESS
}

impl Wallpaper {
    pub fn start() -> Result<Wallpaper> {
        allow_dark_menus();
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(tray_proc),
            hInstance: hinst,
            lpszClassName: TRAY_CLASS,
            ..Default::default()
        };
        if unsafe { RegisterClassExW(&wc) } == 0 {
            return Err(windows::core::Error::from_thread());
        }
        // top-level and never shown: broadcasts like TaskbarCreated and
        // WM_DISPLAYCHANGE skip message-only windows
        let tray = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                TRAY_CLASS,
                w!("ASCII Reef"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinst),
                None,
            )?
        };
        let created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        TRAY.with(|t| {
            t.taskbar_created.set(created);
            t.icon.set(
                unsafe { LoadIconMetric(Some(hinst), PCWSTR(std::ptr::without_provenance(1)), LIM_SMALL) }
                    .unwrap_or_default(),
            );
        });
        unsafe {
            // heard even when this copy runs elevated
            let _ = ChangeWindowMessageFilterEx(tray, created, MSGFLT_ALLOW, None);
            if let Err(e) = WTSRegisterSessionNotification(tray, NOTIFY_FOR_THIS_SESSION) {
                log::warn(format!("no lock notifications: {e}"));
            }
        }
        if !show_icon(tray) {
            log::info("no taskbar yet; the tray icon comes when Explorer starts");
        }
        let (locked, disconnected) = session_state();
        let remote = unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0;
        if locked || disconnected || remote {
            log::info(format!(
                "started with the session locked {locked}, disconnected {disconnected}, remote {remote}"
            ));
        }
        TRAY.with(|t| {
            t.locked.set(locked);
            t.disconnected.set(disconnected);
            t.remote.set(remote);
        });
        let now = Instant::now();
        Ok(Wallpaper {
            tray,
            desktop: None,
            settings: watch_settings(),
            next_check: now,
            started: now,
            ever_attached: false,
            retry: Retry::default(),
        })
    }

    /// The tray icon, again if adding it failed earlier.
    pub fn keep_icon(&self) {
        if !TRAY.with(|t| t.shown.get()) {
            show_icon(self.tray);
        }
    }

    /// The event the loop waits on for settings changes.
    pub fn settings_event(&self) -> Option<HANDLE> {
        self.settings.map(|(_, e)| e)
    }

    /// True once after the settings changed.
    pub fn settings_changed(&mut self) -> bool {
        let Some((key, event)) = self.settings else { return false };
        if unsafe { WaitForSingleObject(event, 0) } != WAIT_OBJECT_0 {
            return false;
        }
        unsafe {
            let _ = ResetEvent(event);
        }
        if !arm(key, event) {
            unsafe {
                let _ = RegCloseKey(key);
                let _ = CloseHandle(event);
            }
            self.settings = None;
        }
        true
    }

    /// When the desktop and the covered monitors are looked at next.
    pub fn schedule_check(&mut self, now: Instant) {
        let every = if self.desktop.is_some() { CHECK_EVERY } else { Duration::from_secs(1) };
        self.next_check = now + every;
    }

    /// Never found Explorer's desktop since the start.
    pub fn gave_up(&self) -> bool {
        !self.ever_attached && self.started.elapsed() > GIVE_UP
    }

    pub fn end(self) {
        let nid = icon_data(self.tray);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            let _ = WTSUnRegisterSessionNotification(self.tray);
            let _ = DestroyWindow(self.tray);
            if let Some((key, event)) = self.settings {
                let _ = RegCloseKey(key);
                let _ = CloseHandle(event);
            }
            let icon = TRAY.with(|t| t.icon.replace(HICON::default()));
            if !icon.is_invalid() {
                let _ = DestroyIcon(icon);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn a_monitor_is_covered_by_a_maximized_or_full_screen_window() {
        let left = r(-1536, 0, 0, 864);
        let main = r(0, 0, 2560, 1440);
        // the taskbar takes the bottom 48 px of the main monitor
        let main_work = r(0, 0, 2560, 1392);
        // maximized on the main monitor: the window stops at the taskbar and
        // its invisible borders hang over the edges
        let maximized = Cover { rect: r(-8, -8, 2568, 1400), zoomed_on: Some(main) };
        assert!(is_covered(&main, &main_work, &[maximized]));
        assert!(!is_covered(&left, &left, &[maximized]));
        // full screen (a video, a game in a borderless window)
        let full = Cover { rect: main, zoomed_on: None };
        assert!(is_covered(&main, &main_work, &[full]));
        assert!(!is_covered(&left, &left, &[full]));
        // an ordinary window that leaves more than a twentieth of the desktop showing
        let big = Cover { rect: r(200, 0, 2560, 1440), zoomed_on: None };
        assert!(!is_covered(&main, &main_work, &[big]));
        // one that leaves only a sliver showing counts
        let nearly = Cover { rect: r(10, 0, 2560, 1440), zoomed_on: None };
        assert!(is_covered(&main, &main_work, &[nearly]));
        // one stretched over both monitors covers both
        let both = Cover { rect: r(-1536, 0, 2560, 1440), zoomed_on: None };
        assert!(is_covered(&left, &left, &[both]) && is_covered(&main, &main_work, &[both]));
        assert!(!is_covered(&main, &main_work, &[]));
    }

    fn window(rect: RECT) -> Cover {
        Cover { rect, zoomed_on: None }
    }

    #[test]
    fn windows_that_hide_a_monitor_between_them_cover_it() {
        let main = r(0, 0, 2560, 1440);
        let work = r(0, 0, 2560, 1392);
        // snapped left and right, stopping at the taskbar
        let snapped_left = window(r(0, 0, 1280, 1392));
        let snapped_right = window(r(1280, 0, 2560, 1392));
        assert_eq!(covered_share(&work, [snapped_left.rect, snapped_right.rect].into_iter()), 1.0);
        assert!(is_covered(&main, &work, &[snapped_left, snapped_right]));
        // restoring either one brings the desktop back
        assert!(!is_covered(&main, &work, &[snapped_left]));
        assert!(!is_covered(&main, &work, &[snapped_right]));
        // a hairline between them doesn't matter
        assert!(is_covered(&main, &work, &[window(r(0, 0, 1279, 1392)), window(r(1281, 0, 2560, 1392))]));
        // four quarters
        let quarters = [
            window(r(0, 0, 1280, 696)),
            window(r(1280, 0, 2560, 696)),
            window(r(0, 696, 1280, 1392)),
            window(r(1280, 696, 2560, 1392)),
        ];
        assert!(is_covered(&main, &work, &quarters));
        assert!(!is_covered(&main, &work, &quarters[..3]));
        // overlapping windows count once
        let a = r(0, 0, 1600, 1392);
        let b = r(1000, 0, 2560, 1392);
        assert_eq!(covered_share(&work, [a, b].into_iter()), 1.0);
        let c = r(0, 0, 1400, 1392);
        let d = r(1000, 0, 2000, 1392);
        assert_eq!(covered_share(&work, [c, d, c].into_iter()), 2000.0 / 2560.0);
        // 90% hidden: the rest is still worth drawing
        let ninety = [snapped_left, window(r(1536, 0, 2560, 1392))];
        assert!((covered_share(&work, ninety.iter().map(|c| c.rect)) - 0.9).abs() < 1e-9);
        assert!(!is_covered(&main, &work, &ninety));
    }

    #[test]
    fn only_the_part_of_a_window_on_a_monitor_counts_there() {
        let left = r(-1536, 0, 0, 864);
        let work = r(0, 0, 2560, 1392);
        // filling the left monitor hides none of the main one
        assert_eq!(covered_share(&work, [left].into_iter()), 0.0);
        // a window across the seam hides only its own part of each
        let across = r(-500, 0, 1280, 1392);
        assert_eq!(covered_share(&work, [across].into_iter()), 0.5);
        assert_eq!(covered_share(&left, [across].into_iter()), 500.0 * 864.0 / (1536.0 * 864.0));
        // borders hanging over the edges and the taskbar don't add anything
        assert_eq!(covered_share(&work, [r(-8, -8, 2568, 1448)].into_iter()), 1.0);
        assert_eq!(covered_share(&work, std::iter::empty()), 0.0);
        assert_eq!(covered_share(&r(0, 0, 0, 0), [work].into_iter()), 0.0);
    }

    #[test]
    fn only_a_full_screen_window_quiets_the_music() {
        let left = r(-1536, 0, 0, 864);
        let main = r(0, 0, 2560, 1440);
        // maximized: covered, but people work like that, so the music plays on
        let maximized = Cover { rect: r(-8, -8, 2568, 1400), zoomed_on: Some(main) };
        assert!(!is_full_screen(&main, &[maximized]));
        // maximized with the taskbar set to hide fills the monitor; still not full screen
        let maximized_tall = Cover { rect: r(-8, -8, 2568, 1448), zoomed_on: Some(main) };
        assert!(!is_full_screen(&main, &[maximized_tall]));
        // a game or a video in full screen, on either monitor
        let full = Cover { rect: main, zoomed_on: None };
        assert!(is_full_screen(&main, &[full]) && !is_full_screen(&left, &[full]));
        let video = Cover { rect: left, zoomed_on: None };
        assert!(is_full_screen(&left, &[maximized, video]));
        // a big ordinary window leaves the taskbar or an edge showing
        let big = Cover { rect: r(0, 0, 2560, 1400), zoomed_on: None };
        assert!(!is_full_screen(&main, &[big]));
        assert!(!is_full_screen(&main, &[]));
    }

    #[test]
    fn start_with_windows_runs_the_exe_with_the_wallpaper_switch() {
        let exe = Path::new(r"C:\Program Files\ASCII Reef\AsciiReef.exe");
        assert_eq!(run_command(exe), r#""C:\Program Files\ASCII Reef\AsciiReef.exe" /wallpaper"#);
        assert!(same_command(r#""c:\program files\ascii reef\asciireef.EXE" /wallpaper "#, exe));
        assert!(!same_command(r#""C:\Other\AsciiReef.exe" /wallpaper"#, exe));
        assert!(!same_command(r#""C:\Program Files\ASCII Reef\AsciiReef.exe" /s"#, exe));
    }

    #[test]
    fn only_an_exe_can_start_with_windows() {
        assert!(can_start_with_windows(Path::new(r"C:\Program Files\ASCII Reef\AsciiReef.exe")));
        assert!(can_start_with_windows(Path::new(r"C:\x\AsciiReef.EXE")));
        assert!(!can_start_with_windows(Path::new(r"C:\Windows\System32\AsciiReef.scr")));
        assert!(!can_start_with_windows(Path::new(r"C:\x\AsciiReef")));
    }

    #[test]
    fn task_manager_can_disable_the_entry() {
        assert!(approved(None));
        assert!(approved(Some(&[])));
        assert!(approved(Some(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(approved(Some(&[6, 0, 0, 0])));
        assert!(!approved(Some(&[3, 0, 0, 0, 0x10, 0x9b, 0x2d, 0x57, 0x8a, 0x63, 0xdb, 0x01])));
        assert!(!approved(Some(&[7])));
    }

    #[test]
    fn a_monitor_left_without_a_window_is_tried_again_later_and_later() {
        let t0 = Instant::now();
        let mut retry = Retry::default();
        assert!(!retry.due(t0 + Duration::from_secs(3600)), "nothing failed, nothing to retry");
        retry.failed(t0);
        assert!(!retry.due(t0));
        assert!(retry.due(t0 + RETRY_FIRST));
        let mut waits = Vec::new();
        for _ in 0..9 {
            retry.failed(t0);
            waits.push(retry.wait().as_secs());
        }
        assert_eq!(waits, [2, 4, 8, 16, 32, 60, 60, 60, 60]);
        assert!(!retry.due(t0 + Duration::from_secs(59)) && retry.due(t0 + RETRY_MOST));
        retry.succeeded();
        assert!(!retry.due(t0 + Duration::from_secs(3600)));
        retry.failed(t0);
        assert_eq!(retry.wait(), RETRY_FIRST, "a success starts the waits over");
    }

    #[test]
    fn a_retry_keeps_its_own_waits() {
        let t0 = Instant::now();
        let mut retry = Retry::new(Duration::from_secs(10), Duration::from_secs(600));
        assert!(!retry.waiting(t0), "nothing failed, nothing to wait for");
        let mut waits = Vec::new();
        for _ in 0..8 {
            retry.failed(t0);
            waits.push(retry.wait().as_secs());
        }
        assert_eq!(waits, [10, 20, 40, 80, 160, 320, 600, 600]);
        assert!(retry.waiting(t0 + Duration::from_secs(599)) && !retry.waiting(t0 + Duration::from_secs(600)));
        retry.succeeded();
        assert!(!retry.waiting(t0));
        retry.failed(t0);
        assert_eq!(retry.wait().as_secs(), 10, "a success keeps the first wait, not the default's");
    }
}
