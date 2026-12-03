//! What the user can change in Settings: HKCU\Software\AsciiReef.
//! The original macOS saver's three options and defaults, plus the frame rate.

use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, RRF_RT_REG_DWORD,
};

const KEY: PCWSTR = w!("Software\\AsciiReef");

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// play the ambient loop
    pub music: bool,
    /// 0..=100
    pub volume: u32,
    /// the status line in the top left corner
    pub status_line: bool,
    /// frames per second, one of FRAME_RATES
    pub frame_rate: u32,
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
        Settings { music: true, volume: 60, status_line: true, frame_rate: 30 }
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
            volume: read_dword(w!("Volume")).map_or(d.volume, |v| v.min(100)),
            status_line: read_dword(w!("StatusLine")).map_or(d.status_line, |v| v != 0),
            frame_rate: read_dword(w!("FrameRate")).map_or(d.frame_rate, frame_rate_from),
        }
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
            (w!("Volume"), self.volume.min(100)),
            (w!("StatusLine"), self.status_line as u32),
            (w!("FrameRate"), frame_rate_from(self.frame_rate)),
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
}
