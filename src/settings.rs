//! What the user can change in Settings: HKCU\Software\AsciiReef.
//! The original macOS saver's options and defaults (music, volume, status
//! line and, since its 1.0.4, the fish's lowest level), plus the frame rate,
//! the colors, the character size, and music, giving way to other sound
//! and pausing on battery for the live wallpaper.

use ascii_reef::gpu::Theme;

use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, RRF_RT_REG_DWORD,
};

pub(crate) const KEY: PCWSTR = w!("Software\\AsciiReef");

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// play the ambient loop in the screen saver
    pub music: bool,
    /// play it on the live wallpaper too; off by default, since the
    /// wallpaper runs all day
    pub wallpaper_music: bool,
    /// the wallpaper's music fades out while another app plays sound (a
    /// video, a call) and comes back after; on by default
    pub wallpaper_music_gives_way: bool,
    /// 0..=100, for both
    pub volume: u32,
    /// the status line in the top left corner
    pub status_line: bool,
    /// the time in the top right corner; off by default
    pub clock: bool,
    /// frames per second, one of FRAME_RATES
    pub frame_rate: u32,
    pub theme: Theme,
    /// character size in percent of the usual, CHAR_SIZES
    pub char_size: u32,
    /// the wallpaper stops drawing while the PC saves power (battery, Energy
    /// Saver), instead of drawing 15 frames a second; off by default
    pub pause_on_battery: bool,
    /// how far down the fish swims, in percent of the way from the sand
    /// (0, the default) to the top of its range (100)
    pub fish_lowest: u32,
}

/// The character size range, in percent.
pub const CHAR_SIZES: std::ops::RangeInclusive<u32> = 50..=200;

/// The stored value inside CHAR_SIZES.
pub fn char_size_from(v: u32) -> u32 {
    v.clamp(*CHAR_SIZES.start(), *CHAR_SIZES.end())
}

/// The frame rates to choose from. The scene steps at 60 Hz, so a faster
/// loop would only draw the same picture again.
pub const FRAME_RATES: [u32; 2] = [30, 60];

/// The stored value as one of FRAME_RATES (the nearest).
pub fn frame_rate_from(v: u32) -> u32 {
    if v >= 45 {
        60
    } else {
        30
    }
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            music: true,
            wallpaper_music: false,
            wallpaper_music_gives_way: true,
            volume: 60,
            status_line: true,
            clock: false,
            frame_rate: 30,
            theme: Theme::Reef,
            char_size: 100,
            pause_on_battery: false,
            fish_lowest: 0,
        }
    }
}

fn read_dword(name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    r.is_ok().then_some(value)
}

impl Settings {
    pub fn load() -> Settings {
        let d = Settings::default();
        Settings {
            music: read_dword(w!("Music")).map_or(d.music, |v| v != 0),
            wallpaper_music: read_dword(w!("WallpaperMusic")).map_or(d.wallpaper_music, |v| v != 0),
            wallpaper_music_gives_way: read_dword(w!("WallpaperMusicGivesWay"))
                .map_or(d.wallpaper_music_gives_way, |v| v != 0),
            volume: read_dword(w!("Volume")).map_or(d.volume, |v| v.min(100)),
            status_line: read_dword(w!("StatusLine")).map_or(d.status_line, |v| v != 0),
            clock: read_dword(w!("Clock")).map_or(d.clock, |v| v != 0),
            frame_rate: read_dword(w!("FrameRate")).map_or(d.frame_rate, frame_rate_from),
            theme: read_dword(w!("Theme")).map_or(d.theme, Theme::from_index),
            char_size: read_dword(w!("CharSize")).map_or(d.char_size, char_size_from),
            pause_on_battery: read_dword(w!("PauseOnBattery")).map_or(d.pause_on_battery, |v| v != 0),
            fish_lowest: read_dword(w!("FishLowest")).map_or(d.fish_lowest, |v| v.min(100)),
        }
    }

    /// The fish's lowest level as the scene wants it, 0.0..=1.0.
    pub fn lowest(&self) -> f32 {
        self.fish_lowest.min(100) as f32 / 100.0
    }

    /// Volume as the player wants it, 0.0..=1.0.
    pub fn gain(&self) -> f64 {
        self.volume.min(100) as f64 / 100.0
    }

    pub fn save(&self) -> windows::core::Result<()> {
        let mut key = HKEY::default();
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                KEY,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                None,
            )
            .ok()?;
        }
        let values = [
            (w!("Music"), self.music as u32),
            (w!("WallpaperMusic"), self.wallpaper_music as u32),
            (w!("WallpaperMusicGivesWay"), self.wallpaper_music_gives_way as u32),
            (w!("Volume"), self.volume.min(100)),
            (w!("StatusLine"), self.status_line as u32),
            (w!("Clock"), self.clock as u32),
            (w!("FrameRate"), frame_rate_from(self.frame_rate)),
            (w!("Theme"), self.theme.index()),
            (w!("CharSize"), char_size_from(self.char_size)),
            (w!("PauseOnBattery"), self.pause_on_battery as u32),
            (w!("FishLowest"), self.fish_lowest.min(100)),
        ];
        let mut result = Ok(());
        for (name, v) in values {
            let r = unsafe { RegSetValueExW(key, name, None, REG_DWORD, Some(&v.to_le_bytes())) };
            if let Err(e) = r.ok() {
                result = Err(e);
            }
        }
        unsafe {
            let _ = RegCloseKey(key);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_rate_snaps_to_a_choice() {
        assert_eq!(frame_rate_from(30), 30);
        assert_eq!(frame_rate_from(60), 60);
        assert_eq!(frame_rate_from(0), 30);
        assert_eq!(frame_rate_from(44), 30);
        assert_eq!(frame_rate_from(45), 60);
        assert_eq!(frame_rate_from(144), 60);
        assert_eq!(frame_rate_from(u32::MAX), 60);
        assert!(FRAME_RATES.contains(&Settings::default().frame_rate));
    }

    #[test]
    fn look_values_read_back_in_range() {
        assert_eq!(char_size_from(0), 50);
        assert_eq!(char_size_from(125), 125);
        assert_eq!(char_size_from(u32::MAX), 200);
        assert!(CHAR_SIZES.contains(&Settings::default().char_size));
        for t in Theme::ALL {
            assert_eq!(Theme::from_index(t.index()), t);
            assert_eq!(Theme::from_name(&t.name().to_lowercase()), Some(t));
        }
        assert_eq!(Theme::from_index(4), Theme::Reef);
        assert_eq!(Theme::from_index(u32::MAX), Theme::Reef);
        assert_eq!(Settings::default().theme, Theme::Reef);
    }

    #[test]
    fn music_defaults() {
        // the screen saver keeps the original's music on; a wallpaper that
        // runs all day starts quiet
        let d = Settings::default();
        assert!(d.music);
        assert!(!d.wallpaper_music);
        // and once it's on, a video or a call comes first
        assert!(d.wallpaper_music_gives_way);
    }

    #[test]
    fn the_fish_uses_every_height_by_default() {
        // upstream 1.0.4's default, 0.0
        let d = Settings::default();
        assert_eq!(d.fish_lowest, 0);
        assert_eq!(d.lowest(), 0.0);
        let s = Settings { fish_lowest: 250, ..d };
        assert_eq!(s.lowest(), 1.0);
        assert_eq!(Settings { fish_lowest: 40, ..d }.lowest(), 0.4);
    }

    #[test]
    fn pause_on_battery_is_off_by_default() {
        // nothing changes for anyone who had the wallpaper before the option
        assert!(!Settings::default().pause_on_battery);
    }
}
