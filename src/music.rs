//! The ambient loop, played with the Media Foundation media engine: one
//! player for the whole process, a random starting point, a slow fade in and a short fade out.
//!
//! mfplat.dll is loaded at run time, not linked: Windows N editions without
//! the Media Feature Pack don't have it, and the saver should still run
//! there, just silently.

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::{implement, s, w, Interface, Result, BSTR, HRESULT};
use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::Shell::SHCreateMemStream;

use crate::log;

static AMBIENT: &[u8] = include_bytes!("../assets/ambient.m4a");

/// Seconds the volume takes to come up (Music.swift's fadeDuration: 4).
const FADE_IN: f64 = 4.0;

/// A fade to silence, stepped by `Music::tick` so nothing has to wait on it.
#[derive(Clone, Copy, Debug)]
struct Fade {
    start: Instant,
    from: f64,
    over: f64,
}

impl Fade {
    /// The volume at `at`, or None once the fade is over.
    fn level(&self, at: Instant) -> Option<f64> {
        let t = at.saturating_duration_since(self.start).as_secs_f64();
        if self.from <= 0.0 || self.over <= 0.0 || t >= self.over {
            None
        } else {
            Some(self.from * (1.0 - t / self.over))
        }
    }
}

/// How far into the fade in `volume` already is, so a fade in that takes
/// over from a fade out carries on from there instead of jumping.
fn fade_in_done(volume: f64, target: f64) -> Duration {
    let k = if target > 0.0 { (volume / target).clamp(0.0, 1.0) } else { 1.0 };
    Duration::from_secs_f64(k * FADE_IN)
}

type StartupFn = unsafe extern "system" fn(u32, u32) -> HRESULT;
type ShutdownFn = unsafe extern "system" fn() -> HRESULT;
type CreateAttributesFn = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
type ByteStreamOnStreamFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
/// What GetProcAddress hands back.
type Proc = unsafe extern "system" fn() -> isize;

struct Api {
    shutdown: ShutdownFn,
    create_attributes: CreateAttributesFn,
    byte_stream_on_stream: ByteStreamOnStreamFn,
}

fn load_api() -> Option<(Api, StartupFn)> {
    unsafe {
        let lib: HMODULE = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let startup = GetProcAddress(lib, s!("MFStartup"))?;
        let shutdown = GetProcAddress(lib, s!("MFShutdown"))?;
        let attrs = GetProcAddress(lib, s!("MFCreateAttributes"))?;
        let bs = GetProcAddress(lib, s!("MFCreateMFByteStreamOnStream"))?;
        // the library stays loaded for the life of the process
        Some((
            Api {
                shutdown: std::mem::transmute::<Proc, ShutdownFn>(shutdown),
                create_attributes: std::mem::transmute::<Proc, CreateAttributesFn>(attrs),
                byte_stream_on_stream: std::mem::transmute::<Proc, ByteStreamOnStreamFn>(bs),
            },
            std::mem::transmute::<Proc, StartupFn>(startup),
        ))
    }
}

/// The engine calls this from its own threads; all it keeps is the last
/// error, for the frame loop to log.
#[implement(IMFMediaEngineNotify)]
struct Notify {
    error: Arc<AtomicU64>,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, param1: usize, param2: u32) -> Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
            // param1: MF_MEDIA_ENGINE_ERR code, param2: HRESULT
            let packed = ((param1 as u64 & 0xffff) << 32) | param2 as u64 | (1 << 48);
            self.error.store(packed, Ordering::Relaxed);
        }
        Ok(())
    }
}

pub struct Music {
    api: Api,
    // released before MFShutdown, in Drop
    engine: ManuallyDrop<IMFMediaEngine>,
    error: Arc<AtomicU64>,
    target: f64,
    volume: f64,
    seed: u64,
    created: Instant,
    playing_since: Option<Instant>,
    fading: Option<Fade>,
    failed: bool,
    slow_reported: bool,
}

impl Music {
    /// Opens the loop and starts loading it. Playback starts from `tick`
    /// once the length is known. None (and a line in the log) if there is
    /// no Media Foundation or the file can't be opened.
    pub fn start(volume: f64, seed: u64) -> Option<Music> {
        let Some((api, startup)) = load_api() else {
            log::warn("Media Foundation is not available (Windows N without the Media Feature Pack?); no music");
            return None;
        };
        if let Err(e) = unsafe { startup(MF_VERSION, MFSTARTUP_NOSOCKET) }.ok() {
            log::warn(format!("MFStartup failed: {e}; no music"));
            return None;
        }
        match Music::open(&api) {
            Ok((engine, error)) => {
                log::info(format!("music: loading ambient.m4a ({} bytes)", AMBIENT.len()));
                Some(Music {
                    api,
                    engine: ManuallyDrop::new(engine),
                    error,
                    target: volume.clamp(0.0, 1.0),
                    volume: 0.0,
                    seed,
                    created: Instant::now(),
                    playing_since: None,
                    fading: None,
                    failed: false,
                    slow_reported: false,
                })
            }
            Err(e) => {
                log::warn(format!("cannot open the music: {e}"));
                unsafe {
                    let _ = (api.shutdown)();
                }
                None
            }
        }
    }

    fn open(api: &Api) -> Result<(IMFMediaEngine, Arc<AtomicU64>)> {
        let error = Arc::new(AtomicU64::new(0));
        let notify: IMFMediaEngineNotify = Notify { error: error.clone() }.into();
        unsafe {
            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let mut raw = std::ptr::null_mut();
            (api.create_attributes)(&mut raw, 1).ok()?;
            let attrs = IMFAttributes::from_raw(raw);
            attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
            let engine = factory.CreateInstance(MF_MEDIA_ENGINE_AUDIOONLY.0 as u32, &attrs)?;
            let ex: IMFMediaEngineEx = engine.cast()?;

            let stream = SHCreateMemStream(Some(AMBIENT)).ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            let mut raw_bs = std::ptr::null_mut();
            (api.byte_stream_on_stream)(stream.as_raw(), &mut raw_bs).ok()?;
            let bytes = IMFByteStream::from_raw(raw_bs);

            engine.SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC)?;
            engine.SetLoop(true)?;
            engine.SetVolume(0.0)?;
            ex.SetSourceFromByteStream(&bytes, &BSTR::from("ambient.m4a"))?;
            Ok((engine, error))
        }
    }

    /// Call every frame: starts playback when the file is ready and brings
    /// the volume up, or takes it down while fading out.
    pub fn tick(&mut self) {
        if self.failed {
            return;
        }
        let err = self.error.load(Ordering::Relaxed);
        if err != 0 {
            let code = (err >> 32) & 0xffff;
            let hr = HRESULT(err as u32 as i32);
            log::warn(format!("music stopped: media engine error {code}, {hr} ({})", hr.message()));
            self.failed = true;
            return;
        }
        if let Some(fade) = self.fading {
            let v = fade.level(Instant::now()).unwrap_or(0.0);
            self.set_level(v);
            return;
        }
        let engine = &self.engine;
        match self.playing_since {
            None => {
                if unsafe { engine.GetReadyState() } < MF_MEDIA_ENGINE_READY_HAVE_METADATA.0 as u16 {
                    if !self.slow_reported && self.created.elapsed() > Duration::from_secs(10) {
                        self.slow_reported = true;
                        log::warn("music: still not ready after 10 s");
                    }
                    return;
                }
                let duration = unsafe { engine.GetDuration() };
                // don't open on the same bar every time
                let mut at = 0.0;
                if duration.is_finite() && duration > 30.0 {
                    let u = (self.seed >> 11) as f64 / (1u64 << 53) as f64;
                    at = u * (duration - 10.0);
                    let _ = unsafe { engine.SetCurrentTime(at) };
                }
                if let Err(e) = unsafe { engine.Play() } {
                    log::warn(format!("music: cannot play: {e}"));
                    self.failed = true;
                    return;
                }
                log::info(format!("music: playing, {duration:.1} s long, from {at:.1} s, volume {:.2}", self.target));
                self.playing_since = Some(Instant::now());
            }
            Some(since) => {
                let k = (since.elapsed().as_secs_f64() / FADE_IN).min(1.0);
                self.set_level(self.target * k);
            }
        }
    }

    fn set_level(&mut self, v: f64) {
        // silence is always set exactly
        if (v - self.volume).abs() > 1e-4 || (v == 0.0 && self.volume != 0.0) {
            self.volume = v;
            let _ = unsafe { self.engine.SetVolume(v) };
        }
    }

    pub fn is_playing(&self) -> bool {
        !self.failed && self.playing_since.is_some() && unsafe { !self.engine.IsPaused().as_bool() }
    }

    /// The engine reported an error or wouldn't play; it stays silent.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Still loading (for its first 10 s), fading in or fading out: `tick`
    /// wants to be called often, even when nothing is drawn.
    pub fn settling(&self) -> bool {
        !self.failed
            && (self.fading.is_some()
                || match self.playing_since {
                    None => self.created.elapsed() < Duration::from_secs(10),
                    Some(since) => since.elapsed().as_secs_f64() < FADE_IN,
                })
    }

    /// Start taking the volume down to silence over `secs`; `tick` steps it.
    /// A fade already under way carries on as it is.
    pub fn fade(&mut self, secs: f64) {
        if self.fading.is_none() {
            self.fading = Some(Fade { start: Instant::now(), from: self.volume, over: secs });
        }
    }

    /// Silent after `fade` (or failed), so it can be dropped without a click.
    pub fn faded(&self) -> bool {
        self.failed || (self.fading.is_some() && self.volume <= 0.0)
    }

    /// Call a fade out off and come back up from wherever it got to.
    pub fn resume(&mut self) {
        if self.fading.take().is_some() {
            if let Some(since) = self.playing_since {
                let done = fade_in_done(self.volume, self.target);
                self.playing_since = Some(Instant::now().checked_sub(done).unwrap_or(since));
            }
        }
    }

    /// A new volume (0.0..=1.0), reached at the next `tick`.
    pub fn set_volume(&mut self, volume: f64) {
        self.target = volume.clamp(0.0, 1.0);
    }

    /// Seconds into the file, for the log.
    pub fn position(&self) -> f64 {
        unsafe { self.engine.GetCurrentTime() }
    }

    /// Bring the volume down over `secs`, then stop. This one blocks, so
    /// it's only for the end, once the windows are hidden; a fade already
    /// under way finishes on its own clock.
    pub fn fade_out(mut self, secs: f64) {
        self.fade(secs);
        loop {
            self.tick();
            if self.faded() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        // Drop does the rest
    }
}

impl Drop for Music {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Pause();
            let _ = self.engine.Shutdown();
            ManuallyDrop::drop(&mut self.engine);
            let _ = (self.api.shutdown)();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_fade_goes_down_evenly_and_ends_on_time() {
        let start = Instant::now();
        let fade = Fade { start, from: 0.6, over: 0.4 };
        assert_eq!(fade.level(start), Some(0.6));
        let half = fade.level(start + ms(200)).unwrap();
        assert!((half - 0.3).abs() < 1e-9, "{half}");
        let mut last = 0.6;
        for t in (0..400).step_by(15) {
            let v = fade.level(start + ms(t)).unwrap();
            assert!(v <= last && v > 0.0, "{t} ms: {v}");
            last = v;
        }
        assert_eq!(fade.level(start + ms(400)), None);
        assert_eq!(fade.level(start + ms(5000)), None);
    }

    #[test]
    fn a_fade_from_silence_is_over_at_once() {
        let start = Instant::now();
        assert_eq!(Fade { start, from: 0.0, over: 0.4 }.level(start), None);
        assert_eq!(Fade { start, from: 0.5, over: 0.0 }.level(start), None);
    }

    #[test]
    fn a_clock_reading_before_the_start_counts_as_the_start() {
        let start = Instant::now() + ms(50);
        let fade = Fade { start, from: 0.8, over: 0.4 };
        assert_eq!(fade.level(Instant::now()), Some(0.8));
    }

    #[test]
    fn a_fade_in_picks_up_where_the_fade_out_left_it() {
        assert_eq!(fade_in_done(0.0, 0.6), Duration::ZERO);
        assert_eq!(fade_in_done(0.3, 0.6), Duration::from_secs_f64(FADE_IN / 2.0));
        assert_eq!(fade_in_done(0.6, 0.6), Duration::from_secs_f64(FADE_IN));
        // the volume was turned down meanwhile: it's already there
        assert_eq!(fade_in_done(0.6, 0.3), Duration::from_secs_f64(FADE_IN));
        assert_eq!(fade_in_done(0.2, 0.0), Duration::from_secs_f64(FADE_IN));
    }
}
