//! The time for the optional clock, in the user's own short time format (the
//! one the taskbar shows), kept to the characters the glyph atlas has.

use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::System::SystemInformation::GetLocalTime;

/// The user's short time format and AM/PM marks.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeFormat {
    pattern: String,
    am: String,
    pm: String,
}

impl TimeFormat {
    pub fn new(pattern: &str, am: &str, pm: &str) -> TimeFormat {
        TimeFormat { pattern: pattern.into(), am: am.into(), pm: pm.into() }
    }

    /// From `HKCU\Control Panel\International`, where Region settings keep
    /// it; Windows' US defaults for a value that's missing.
    pub fn load() -> TimeFormat {
        TimeFormat::new(
            &read(w!("sShortTime")).unwrap_or_else(|| "h:mm tt".into()),
            &read(w!("s1159")).unwrap_or_else(|| "AM".into()),
            &read(w!("s2359")).unwrap_or_else(|| "PM".into()),
        )
    }

    /// The time now.
    pub fn now(&self) -> String {
        let t = unsafe { GetLocalTime() };
        self.format(t.wHour as u32, t.wMinute as u32)
    }

    /// `hour` (0 to 23) and `minute` the way the pattern has them. A result
    /// the atlas can't draw (AM/PM marks in another script) falls back to
    /// `9:41 PM` or `21:41`, whichever clock the pattern uses.
    pub fn format(&self, hour: u32, minute: u32) -> String {
        let (text, twenty_four) = expand(&self.pattern, &self.am, &self.pm, hour, minute);
        if !text.is_empty() && text.bytes().all(|b| (32..127).contains(&b)) {
            return text;
        }
        if twenty_four {
            format!("{hour:02}:{minute:02}")
        } else {
            format!("{}:{minute:02} {}", twelve(hour), if hour < 12 { "AM" } else { "PM" })
        }
    }
}

fn twelve(hour: u32) -> u32 {
    if hour % 12 == 0 {
        12
    } else {
        hour % 12
    }
}

fn pad(out: &mut String, v: u32, n: usize) {
    if n >= 2 {
        out.push_str(&format!("{v:02}"));
    } else {
        out.push_str(&v.to_string());
    }
}

/// Windows' time pattern letters (h, hh, H, HH, m, mm, s, ss, t, tt) and
/// 'quoted' text. Seconds are left out with the separator before them, since
/// the clock changes once a minute. Also says whether the pattern uses the
/// 24 hour clock.
fn expand(pattern: &str, am: &str, pm: &str, hour: u32, minute: u32) -> (String, bool) {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut twenty_four = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            let end = chars[i + 1..].iter().position(|&x| x == '\'').map_or(chars.len(), |p| i + 1 + p);
            out.extend(&chars[i + 1..end]);
            i = end + 1;
            continue;
        }
        let mut n = 1;
        while i + n < chars.len() && chars[i + n] == c {
            n += 1;
        }
        match c {
            'h' => pad(&mut out, twelve(hour), n),
            'H' => {
                twenty_four = true;
                pad(&mut out, hour, n);
            }
            'm' => pad(&mut out, minute, n),
            's' => {
                while out.ends_with(|x: char| !x.is_alphanumeric() && x != ' ') {
                    out.pop();
                }
            }
            't' => {
                let mark = if hour < 12 { am } else { pm };
                if n == 1 {
                    out.extend(mark.chars().next());
                } else {
                    out.push_str(mark);
                }
            }
            _ => out.extend(&chars[i..i + n]),
        }
        i += n;
    }
    (out.trim().to_string(), twenty_four)
}

fn read(name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 128];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\International"),
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if r.is_err() {
        return None;
    }
    // the size counts the terminating zero
    let n = (size as usize / 2).saturating_sub(1).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(pattern: &str, am: &str, pm: &str, hour: u32, minute: u32) -> String {
        TimeFormat::new(pattern, am, pm).format(hour, minute)
    }

    #[test]
    fn twelve_hour_patterns() {
        assert_eq!(at("h:mm tt", "AM", "PM", 21, 7), "9:07 PM");
        assert_eq!(at("h:mm tt", "AM", "PM", 0, 5), "12:05 AM");
        assert_eq!(at("h:mm tt", "AM", "PM", 12, 0), "12:00 PM");
        assert_eq!(at("hh:mm tt", "AM", "PM", 9, 5), "09:05 AM");
        assert_eq!(at("h:mm t", "AM", "PM", 21, 41), "9:41 P");
        // no marks set: Windows shows none either
        assert_eq!(at("h:mm tt", "", "", 21, 41), "9:41");
    }

    #[test]
    fn twenty_four_hour_patterns() {
        assert_eq!(at("HH:mm", "AM", "PM", 9, 5), "09:05");
        assert_eq!(at("HH:mm", "AM", "PM", 21, 41), "21:41");
        assert_eq!(at("H:mm", "AM", "PM", 9, 5), "9:05");
        assert_eq!(at("HH.mm", "", "", 0, 0), "00.00");
        // French (Canada), with quoted text
        assert_eq!(at("HH' h 'mm", "", "", 21, 7), "21 h 07");
        assert_eq!(at("H 'h' mm", "", "", 8, 30), "8 h 30");
    }

    #[test]
    fn seconds_are_left_out() {
        assert_eq!(at("h:mm:ss tt", "AM", "PM", 21, 41), "9:41 PM");
        assert_eq!(at("HH:mm:ss", "", "", 21, 41), "21:41");
    }

    #[test]
    fn marks_the_atlas_cant_draw_fall_back_to_ascii() {
        // Korean: the mark comes first and isn't ASCII
        assert_eq!(at("tt h:mm", "\u{c624}\u{c804}", "\u{c624}\u{d6c4}", 21, 7), "9:07 PM");
        assert_eq!(at("tt h:mm", "\u{c624}\u{c804}", "\u{c624}\u{d6c4}", 9, 7), "9:07 AM");
        // a 24 hour pattern with other letters keeps the 24 hour clock
        assert_eq!(at("H\u{6642}mm\u{5206}", "", "", 21, 7), "21:07");
        assert_eq!(at("", "AM", "PM", 21, 7), "9:07 PM");
    }

    #[test]
    fn the_users_own_format_reads_and_draws() {
        let t = TimeFormat::load().now();
        assert!(!t.is_empty() && t.len() <= 16 && t.bytes().all(|b| (32..127).contains(&b)), "{t:?}");
    }
}
