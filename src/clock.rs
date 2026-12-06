//! The time for the optional clock, in the user's own short time format (the
//! one the taskbar shows), kept to the characters the glyph atlas has.

use windows::core::PCWSTR;
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_S1159, LOCALE_S2359, LOCALE_SSHORTTIME};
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

    /// The user's locale with their own changes from Region settings;
    /// Windows' US defaults for a value that can't be read.
    pub fn load() -> TimeFormat {
        TimeFormat::new(
            &read(LOCALE_SSHORTTIME).unwrap_or_else(|| "h:mm tt".into()),
            &read(LOCALE_S1159).unwrap_or_else(|| "AM".into()),
            &read(LOCALE_S2359).unwrap_or_else(|| "PM".into()),
        )
    }

    /// The time now.
    pub fn now(&self) -> String {
        let t = unsafe { GetLocalTime() };
        self.format(t.wHour as u32, t.wMinute as u32)
    }

    /// `hour` (0 to 23) and `minute` the way the pattern has them. AM/PM
    /// marks the atlas can't draw (another script) become AM and PM in the
    /// same place; other text it can't draw falls back to `9:41 PM` or
    /// `21:41`, whichever clock the pattern uses.
    pub fn format(&self, hour: u32, minute: u32) -> String {
        let (text, twenty_four) = expand(&self.pattern, &self.am, &self.pm, hour, minute);
        if drawable(&text) {
            return text;
        }
        let (text, _) = expand(&self.pattern, "AM", "PM", hour, minute);
        if drawable(&text) {
            return text;
        }
        if twenty_four {
            format!("{hour:02}:{minute:02}")
        } else {
            format!("{}:{minute:02} {}", twelve(hour), if hour < 12 { "AM" } else { "PM" })
        }
    }
}

fn drawable(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| (32..127).contains(&b))
}

fn twelve(hour: u32) -> u32 {
    if hour.is_multiple_of(12) {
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
/// 'quoted' text. Seconds are left out with the separator before them and
/// quoted text right after them, since the clock changes once a minute. Also
/// says whether the pattern uses the 24 hour clock.
fn expand(pattern: &str, am: &str, pm: &str, hour: u32, minute: u32) -> (String, bool) {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut twenty_four = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            let (text, next) = quoted(&chars, i);
            out.push_str(&text);
            i = next;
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
                // spaces too, as in "HH : mm : ss"; text after brings its own
                while out.ends_with(|x: char| !x.is_alphanumeric()) {
                    out.pop();
                }
                // and a unit after them, as in H'h'mm'm'ss's'
                if chars.get(i + n) == Some(&'\'') {
                    i = quoted(&chars, i + n).1;
                    continue;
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

/// The quoted text starting at `chars[i]`, and where the pattern goes on.
/// Two quotes in a row stand for one, inside quoted text or outside it.
fn quoted(chars: &[char], i: usize) -> (String, usize) {
    if chars.get(i + 1) == Some(&'\'') {
        return ("'".into(), i + 2);
    }
    let mut text = String::new();
    let mut j = i + 1;
    while j < chars.len() {
        if chars[j] == '\'' {
            if chars.get(j + 1) == Some(&'\'') {
                text.push('\'');
                j += 2;
                continue;
            }
            return (text, j + 1);
        }
        text.push(chars[j]);
        j += 1;
    }
    (text, j)
}

fn read(what: u32) -> Option<String> {
    // the longest of these is 80 characters
    let mut buf = [0u16; 128];
    // a null name is LOCALE_NAME_USER_DEFAULT, which has the user's changes
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), what, Some(&mut buf)) };
    // the count includes the terminating zero; 0 is a failure
    let n = (n.max(0) as usize).checked_sub(1)?.min(buf.len());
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
    fn two_quotes_make_one() {
        assert_eq!(at("h' o''clock'", "AM", "PM", 21, 7), "9 o'clock");
        assert_eq!(at("HH''mm", "", "", 21, 7), "21'07");
        assert_eq!(at("'''h'", "", "", 21, 7), "'h");
        // a quote left open runs to the end
        assert_eq!(at("HH:mm 'Uhr", "", "", 21, 7), "21:07 Uhr");
    }

    #[test]
    fn seconds_are_left_out() {
        assert_eq!(at("h:mm:ss tt", "AM", "PM", 21, 41), "9:41 PM");
        assert_eq!(at("HH:mm:ss", "", "", 21, 41), "21:41");
        // with their unit
        assert_eq!(at("H'h'mm'm'ss's'", "", "", 21, 7), "21h07m");
        assert_eq!(at("HH:mm:ss' Uhr'", "", "", 21, 7), "21:07");
        // a separator with spaces round it
        assert_eq!(at("HH : mm : ss", "", "", 21, 7), "21 : 07");
        assert_eq!(at("h : mm : ss tt", "AM", "PM", 21, 41), "9 : 41 PM");
    }

    #[test]
    fn marks_the_atlas_cant_draw_become_am_and_pm() {
        // Korean: the mark comes first and isn't ASCII, and stays first
        assert_eq!(at("tt h:mm", "\u{c624}\u{c804}", "\u{c624}\u{d6c4}", 21, 7), "PM 9:07");
        assert_eq!(at("tt h:mm", "\u{c624}\u{c804}", "\u{c624}\u{d6c4}", 9, 7), "AM 9:07");
        assert_eq!(at("t h:mm", "\u{c624}\u{c804}", "\u{c624}\u{d6c4}", 9, 7), "A 9:07");
        // other text the atlas can't draw: the plain time, and a 24 hour
        // pattern keeps the 24 hour clock
        assert_eq!(at("H\u{6642}mm\u{5206}", "", "", 21, 7), "21:07");
        assert_eq!(at("tt h'\u{6642}'mm", "\u{4e0a}\u{5348}", "\u{4e0b}\u{5348}", 21, 7), "9:07 PM");
        assert_eq!(at("", "AM", "PM", 21, 7), "9:07 PM");
    }

    #[test]
    fn the_users_own_format_reads_and_draws() {
        let t = TimeFormat::load().now();
        assert!(!t.is_empty() && t.len() <= 16 && t.bytes().all(|b| (32..127).contains(&b)), "{t:?}");
    }
}
