//! Whether another app is playing sound on Windows' default output device or
//! its default device for calls, so the wallpaper's music can make way for a
//! video, a call or a game. ASCII Reef's own processes, Windows' system sounds
//! and sessions that only play silence don't count.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::{Interface, Result, PWSTR};
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eRender, AudioSessionStateActive, ERole, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::log;

/// The peak a session has to reach to count as playing, -60 dBFS. Browsers
/// and call apps keep their streams open on silence.
pub const LOUD: f32 = 0.001;

/// How long the music stays quiet after the last sound heard, so it doesn't
/// come and go with every pause in a video.
pub const HOLD: Duration = Duration::from_secs(3);

/// Sound back this soon after the music came back doubles the hold, up to
/// `MAX_HOLD`: an app that plays our own music back (OBS's monitoring,
/// "Listen to this device") would otherwise switch it off and on for good.
pub const SOON: Duration = Duration::from_secs(10);
pub const MAX_HOLD: Duration = Duration::from_secs(30);

/// How far apart two loud looks have to be to start a rest: not a look
/// forced right after a scheduled one (one ping, seen twice), and not two
/// looks either side of a pause in the loop (two pings seconds apart).
pub const PAIR_MIN: Duration = Duration::from_millis(300);
pub const PAIR_MAX: Duration = Duration::from_millis(1500);

/// How long a device's session manager is kept before it's asked for again,
/// so one that outlived a restart of Windows Audio doesn't go on unnoticed.
const REFRESH: Duration = Duration::from_secs(60);

/// Whether a session makes the music give way: playing, loud enough, not
/// Windows' system sounds and not ASCII Reef.
pub fn counts(active: bool, peak: f32, system: bool, ascii_reef: bool) -> bool {
    active && peak >= LOUD && !system && !ascii_reef
}

/// True for `hold` after the last time something was heard.
pub fn held(heard: Option<Instant>, hold: Duration, now: Instant) -> bool {
    heard.is_some_and(|t| now.saturating_duration_since(t) < hold)
}

/// Turns looks into rests. A rest starts on two loud looks in a row, between
/// `PAIR_MIN` and `PAIR_MAX` apart, so a sound shorter than the half second
/// between looks (most chat pings) doesn't stop the music. The very first
/// look has nothing before it and counts alone. Once resting, every loud look
/// keeps it going.
pub struct Gate {
    fresh: bool,
    /// when the last look heard sound, if it did
    last: Option<Instant>,
    resting: bool,
    heard: Option<Instant>,
    hold: Duration,
    back: Option<Instant>,
}

impl Gate {
    pub fn new() -> Gate {
        Gate { fresh: true, last: None, resting: false, heard: None, hold: HOLD, back: None }
    }

    /// Whether the music should rest now, without a new look (one failed).
    pub fn resting(&self, now: Instant) -> bool {
        held(self.heard, self.hold, now)
    }

    /// One look's result in, whether the music should rest out.
    pub fn step(&mut self, loud: bool, now: Instant) -> bool {
        let resting = held(self.heard, self.hold, now);
        if self.resting && !resting {
            self.back = Some(now);
        }
        let pair = self.last.is_some_and(|t| (PAIR_MIN..=PAIR_MAX).contains(&now.saturating_duration_since(t)));
        if loud && (resting || pair || self.fresh) {
            if !resting {
                let soon = self.back.is_some_and(|b| now.saturating_duration_since(b) < SOON);
                self.hold = if soon { (self.hold * 2).min(MAX_HOLD) } else { HOLD };
            }
            self.heard = Some(now);
        }
        self.fresh = false;
        self.last = loud.then_some(now);
        self.resting = held(self.heard, self.hold, now);
        self.resting
    }
}

/// Whether a program file is one of ASCII Reef's (`AsciiReef.exe`,
/// `AsciiReef.scr`, `AsciiReef-arm64.scr`). Windows starts a screen saver by
/// its short name (`ASCIIR~1.SCR`), so a short name is looked up in full first.
pub fn is_ascii_reef(path: &Path) -> bool {
    let short = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains('~'));
    let full =
        if short { std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()) } else { path.to_path_buf() };
    full.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.to_ascii_lowercase().starts_with("asciireef"))
}

/// The program file a process runs, or None when it can't be asked.
fn program(pid: u32) -> Option<PathBuf> {
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let r = unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) };
    unsafe {
        let _ = CloseHandle(h);
    }
    r.ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

/// Listens for other apps' sound, a look at a time.
pub struct OtherSound {
    devices: Option<IMMDeviceEnumerator>,
    /// the default devices' session managers, kept between looks by device ID
    managers: Vec<(String, IAudioSessionManager2)>,
    /// when `managers` was last emptied, so it's asked for again now and then
    refreshed: Option<Instant>,
    gate: Gate,
    own: u32,
    /// the last failure logged, so a missing device isn't logged every look
    failure: Option<String>,
}

impl OtherSound {
    pub fn new() -> OtherSound {
        OtherSound {
            devices: None,
            managers: Vec::new(),
            refreshed: None,
            gate: Gate::new(),
            own: std::process::id(),
            failure: None,
        }
    }

    /// Looks at the sound playing now. True while another app plays sound,
    /// and for a few seconds after it stops.
    pub fn playing(&mut self, now: Instant) -> bool {
        if self.refreshed.is_none_or(|t| now.saturating_duration_since(t) >= REFRESH) {
            self.managers.clear();
            self.refreshed = Some(now);
        }
        match self.look() {
            Ok(heard) => {
                self.failure = None;
                self.gate.step(heard, now)
            }
            Err(e) => {
                // no output device at all is the usual cause; nothing to give
                // way to, and the next look tries again from the start
                let why = e.to_string();
                if self.failure.as_ref() != Some(&why) {
                    log::info(format!("can't tell what else plays sound: {why}"));
                    self.failure = Some(why);
                }
                self.devices = None;
                self.managers.clear();
                self.gate.resting(now)
            }
        }
    }

    /// The session managers of Windows' default output device and its
    /// default device for calls (often a headset), once each. Other devices
    /// stay out: a mixer app like Voicemeeter plays the default device's
    /// sound, our music included, back out of one of them. Fails only when
    /// neither can be had.
    fn managers(&mut self) -> Result<Vec<IAudioSessionManager2>> {
        let devices = match &self.devices {
            Some(d) => d.clone(),
            None => {
                let d: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
                self.devices = Some(d.clone());
                d
            }
        };
        let mut kept: Vec<(String, IAudioSessionManager2)> = Vec::new();
        let mut failed = None;
        for role in [eConsole, eCommunications] {
            match self.manager(&devices, role) {
                Ok((id, m)) if !kept.iter().any(|(k, _)| *k == id) => kept.push((id, m)),
                Ok(_) => {}
                Err(e) => failed = Some(e),
            }
        }
        if let (true, Some(e)) = (kept.is_empty(), failed) {
            return Err(e);
        }
        self.managers = kept;
        Ok(self.managers.iter().map(|(_, m)| m.clone()).collect())
    }

    /// One default device's ID and session manager, the one kept from an
    /// earlier look if the device is the same.
    fn manager(&self, devices: &IMMDeviceEnumerator, role: ERole) -> Result<(String, IAudioSessionManager2)> {
        let device = unsafe { devices.GetDefaultAudioEndpoint(eRender, role)? };
        let id = unsafe {
            let p = device.GetId()?;
            let id = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            id
        };
        let manager = match self.managers.iter().find(|(k, _)| *k == id) {
            Some((_, m)) => m.clone(),
            None => unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)? },
        };
        Ok((id, manager))
    }

    fn look(&mut self) -> Result<bool> {
        for manager in self.managers()? {
            // a device that stops answering is skipped, and asked for again next look
            let Ok(sessions) = (unsafe { manager.GetSessionEnumerator() }) else {
                self.managers.retain(|(_, m)| *m != manager);
                continue;
            };
            for i in 0..unsafe { sessions.GetCount() }.unwrap_or(0) {
                let Ok(session) = (unsafe { sessions.GetSession(i) }) else { continue };
                // the cheap tests first: most sessions are idle or silent
                if !unsafe { session.GetState() }.is_ok_and(|s| s == AudioSessionStateActive) {
                    continue;
                }
                let Ok(meter) = session.cast::<IAudioMeterInformation>() else { continue };
                let peak = unsafe { meter.GetPeakValue() }.unwrap_or(0.0);
                if !counts(true, peak, false, false) {
                    continue;
                }
                let Ok(control) = session.cast::<IAudioSessionControl2>() else { continue };
                let system = unsafe { control.IsSystemSoundsSession() } == S_OK;
                let pid = unsafe { control.GetProcessId() }.unwrap_or(0);
                let file = if pid == 0 || pid == self.own { None } else { program(pid) };
                let ascii_reef = pid == self.own || file.as_deref().is_some_and(is_ascii_reef);
                if log::verbose() {
                    log::info(format!("sound from pid {pid} {file:?}, peak {peak:.4}, system {system}"));
                }
                if counts(true, peak, system, ascii_reef) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loud_sound_from_other_apps_counts() {
        assert!(counts(true, 0.2, false, false));
        assert!(counts(true, LOUD, false, false));
        // a stream kept open on silence, or a quiet hiss below -60 dBFS
        assert!(!counts(true, 0.0, false, false));
        assert!(!counts(true, 0.0009, false, false));
        // a session that stopped, Windows' own dings, and ASCII Reef itself
        assert!(!counts(false, 0.2, false, false));
        assert!(!counts(true, 0.2, true, false));
        assert!(!counts(true, 0.2, false, true));
    }

    #[test]
    fn the_music_waits_a_few_seconds_after_the_sound_stops() {
        let t0 = Instant::now();
        assert!(!held(None, HOLD, t0));
        assert!(held(Some(t0), HOLD, t0));
        assert!(held(Some(t0), HOLD, t0 + HOLD - Duration::from_millis(1)));
        assert!(!held(Some(t0), HOLD, t0 + HOLD));
        assert!(HOLD >= Duration::from_secs(2) && HOLD <= Duration::from_secs(5));
    }

    /// Looks every half second, as the wallpaper does: `sound[k]` is look k.
    fn rests(gate: &mut Gate, t0: Instant, from: usize, sound: &[bool]) -> Vec<bool> {
        let step = Duration::from_millis(500);
        sound.iter().enumerate().map(|(k, &s)| gate.step(s, t0 + step * (from + k) as u32)).collect()
    }

    #[test]
    fn a_ping_doesnt_stop_the_music_but_a_video_does() {
        let t0 = Instant::now();
        let mut g = Gate::new();
        // a quiet start, a ping caught by one look, then a video
        let got = rests(&mut g, t0, 0, &[false, true, false, false, true, true, true, false]);
        assert_eq!(got, [false, false, false, false, false, true, true, true]);
        // the video stops at look 7: quiet for HOLD after look 6, then back
        let got = rests(&mut g, t0, 8, &[false, false, false, false, false]);
        assert_eq!(got, [true, true, true, true, false], "6 looks, 3 s, after the last sound");
        // the first look has nothing before it, so a video already playing counts at once
        let mut g = Gate::new();
        assert!(g.step(true, t0));
        // and once resting, a single loud look keeps it going
        let got = rests(&mut g, t0, 1, &[false, false, false, false, true, false, false, false, false, false]);
        assert!(got.iter().all(|&r| r), "{got:?}");
    }

    #[test]
    fn two_looks_count_by_time_not_by_turn() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut g = Gate::new();
        assert!(!g.step(false, t0));
        // one ping seen by a scheduled look and a look forced 10 ms later
        assert!(!g.step(true, t0 + ms(500)));
        assert!(!g.step(true, t0 + ms(510)));
        assert!(!g.step(false, t0 + ms(1010)));
        // two pings either side of a 3 s pause in the loop (the tray menu)
        assert!(!g.step(true, t0 + ms(1510)));
        assert!(!g.step(true, t0 + ms(4510)));
        // but sound on the look after that one is a pair again
        assert!(g.step(true, t0 + ms(5010)));
        // a failed look doesn't use up a fresh gate's first look
        let mut g = Gate::new();
        assert!(!g.resting(t0));
        assert!(g.step(true, t0 + ms(500)));
        assert!(g.resting(t0 + ms(500) + HOLD - ms(1)) && !g.resting(t0 + ms(500) + HOLD));
    }

    #[test]
    fn sound_back_soon_after_the_music_waits_longer_each_time() {
        let t0 = Instant::now();
        let mut g = Gate::new();
        let mut at = 0;
        let mut holds = Vec::new();
        // music plays back to us: loud from the look after it's back, quiet while it rests
        for _ in 0..7 {
            let mut look = vec![true, true];
            look.resize(200, false);
            let got = rests(&mut g, t0, at, &look);
            // the last sound is look 1 (look 0 starts nothing, except on a fresh gate)
            let back = got.iter().skip(1).position(|&r| !r).expect("comes back") + 1;
            holds.push((back - 1) as f32 * 0.5);
            at += back + 1;
        }
        assert_eq!(holds, [3.0, 6.0, 12.0, 24.0, 30.0, 30.0, 30.0], "seconds quiet after the last sound");
        // sound long after the music came back starts over at HOLD
        let got = rests(&mut g, t0, at + 30, &[true, true, false, false, false, false, false, false, false]);
        assert_eq!(got, [false, true, true, true, true, true, true, false, false]);
    }

    #[test]
    fn ascii_reef_is_known_by_its_file_name() {
        for p in [
            r"C:\Windows\System32\AsciiReef.scr",
            r"C:\Program Files\ASCII Reef\AsciiReef.exe",
            r"C:\Users\x\Downloads\AsciiReef-arm64.scr",
            r"C:\repos\ascii-reef\target\release\asciireef.EXE",
        ] {
            assert!(is_ascii_reef(Path::new(p)), "{p}");
        }
        for p in [r"C:\Program Files\Google\Chrome\Application\chrome.exe", r"C:\Windows\System32\Bubbles.scr", ""] {
            assert!(!is_ascii_reef(Path::new(p)), "{p}");
        }
        // a process gives its program file
        let me = program(std::process::id()).expect("our own program");
        assert_eq!(me.file_name(), std::env::current_exe().unwrap().file_name());
    }

    #[test]
    fn ascii_reef_is_known_by_its_short_name_too() {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetShortPathNameW(long: *const u16, short: *mut u16, len: u32) -> u32;
        }
        let dir = std::env::temp_dir().join(format!("reef-short-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("AsciiReef.scr");
        std::fs::write(&file, b"").unwrap();
        let wide: Vec<u16> = file.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
        let mut buf = [0u16; 1024];
        let n = unsafe { GetShortPathNameW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
        let short = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
        let named = short.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        if n == 0 || !named.contains('~') {
            eprintln!("no 8.3 names on {}; nothing to check", dir.display());
        } else {
            // the name Windows starts the screen saver by doesn't say ASCII Reef itself
            assert!(!named.to_ascii_lowercase().starts_with("asciireef"), "{named}");
            assert!(is_ascii_reef(&short), "{}", short.display());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
