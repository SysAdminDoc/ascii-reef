//! Whether another app is playing sound on the default output device, so the
//! wallpaper's music can make way for a video, a call or a game. ASCII Reef's
//! own processes, Windows' system sounds and sessions that only play silence
//! don't count.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::{Interface, Result, PWSTR};
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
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

/// Whether a session makes the music give way: playing, loud enough, not
/// Windows' system sounds and not ASCII Reef.
pub fn counts(active: bool, peak: f32, system: bool, ascii_reef: bool) -> bool {
    active && peak >= LOUD && !system && !ascii_reef
}

/// True for `HOLD` after the last time something was heard.
pub fn held(heard: Option<Instant>, now: Instant) -> bool {
    heard.is_some_and(|t| now.saturating_duration_since(t) < HOLD)
}

/// Whether a program file is one of ASCII Reef's (`AsciiReef.exe`,
/// `AsciiReef.scr`, `AsciiReef-arm64.scr`). Windows starts a screen saver by
/// its short name (`ASCIIR~1.SCR`), so the path is looked up in full first.
pub fn is_ascii_reef(path: &Path) -> bool {
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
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
    heard: Option<Instant>,
    own: u32,
    /// the last failure logged, so a missing device isn't logged every look
    failure: Option<String>,
}

impl OtherSound {
    pub fn new() -> OtherSound {
        OtherSound { devices: None, heard: None, own: std::process::id(), failure: None }
    }

    /// Looks at the sound playing now. True while another app plays sound,
    /// and for `HOLD` after it stops.
    pub fn playing(&mut self, now: Instant) -> bool {
        match self.look() {
            Ok(heard) => {
                self.failure = None;
                if heard {
                    self.heard = Some(now);
                }
            }
            Err(e) => {
                // no output device at all is the usual cause; nothing to give way to
                let why = e.to_string();
                if self.failure.as_ref() != Some(&why) {
                    log::info(format!("can't tell what else plays sound: {why}"));
                    self.failure = Some(why);
                }
                self.devices = None;
            }
        }
        held(self.heard, now)
    }

    fn look(&mut self) -> Result<bool> {
        let devices = match &self.devices {
            Some(d) => d.clone(),
            None => {
                let d: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
                self.devices = Some(d.clone());
                d
            }
        };
        let device = unsafe { devices.GetDefaultAudioEndpoint(eRender, eConsole)? };
        let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None)? };
        let sessions = unsafe { manager.GetSessionEnumerator()? };
        for i in 0..unsafe { sessions.GetCount()? } {
            let Ok(session) = (unsafe { sessions.GetSession(i) }) else { continue };
            let active = unsafe { session.GetState() }.is_ok_and(|s| s == AudioSessionStateActive);
            let peak = match session.cast::<IAudioMeterInformation>() {
                Ok(m) if active => unsafe { m.GetPeakValue() }.unwrap_or(0.0),
                _ => 0.0,
            };
            // the cheap tests first: most sessions are idle or silent
            if !counts(active, peak, false, false) {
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
            if counts(active, peak, system, ascii_reef) {
                return Ok(true);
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
        assert!(!held(None, t0));
        assert!(held(Some(t0), t0));
        assert!(held(Some(t0), t0 + HOLD - Duration::from_millis(1)));
        assert!(!held(Some(t0), t0 + HOLD));
        assert!(HOLD >= Duration::from_secs(2) && HOLD <= Duration::from_secs(5));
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
}
