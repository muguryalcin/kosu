//! Colours, type and number formats. One dark theme.

use rune::{Color, TextStyle, oklch};

use crate::metric::Metric;
use crate::model::{Date, StageKind};

pub(crate) fn bg() -> Color {
    oklch(0.165, 0.004, 260.0)
}
pub(crate) fn raised() -> Color {
    oklch(0.205, 0.005, 260.0)
}
pub(crate) fn rule() -> Color {
    Color::WHITE.alpha(0.07)
}
pub(crate) fn text() -> Color {
    oklch(0.95, 0.0, 0.0)
}
pub(crate) fn text_2() -> Color {
    oklch(0.72, 0.005, 260.0)
}
pub(crate) fn text_3() -> Color {
    Color::WHITE.alpha(0.42)
}
pub(crate) fn good() -> Color {
    Color::srgb(0x6fd89c)
}
pub(crate) fn bad() -> Color {
    Color::srgb(0xff8573)
}

pub(crate) fn deep() -> Color {
    Color::srgb(0x4b53d9)
}
pub(crate) fn light() -> Color {
    Color::srgb(0x6d9ef2)
}
pub(crate) fn rem() -> Color {
    Color::srgb(0xbd80f2)
}
pub(crate) fn awake() -> Color {
    Color::srgb(0xf2c78c)
}

pub(crate) fn heart() -> Color {
    Color::srgb(0xff6661)
}
pub(crate) fn stress() -> Color {
    Color::srgb(0xffa940)
}
pub(crate) fn battery() -> Color {
    Color::srgb(0x4dd0f2)
}
pub(crate) fn load() -> Color {
    Color::srgb(0xff6bb3)
}

pub(crate) fn metric(m: Metric) -> Color {
    match m {
        Metric::Sleep => light(),
        Metric::Hrv => Color::srgb(0x66e6ad),
        Metric::RestingHr => heart(),
        Metric::Battery => battery(),
        Metric::Stress => stress(),
        Metric::Load => load(),
        Metric::Steps => Color::srgb(0xc7c7cc),
        Metric::Calories => Color::srgb(0xffb35c),
        Metric::Vo2 => Color::srgb(0xcceb66),
    }
}

pub(crate) fn stage(k: StageKind) -> Color {
    match k {
        StageKind::Deep => deep(),
        StageKind::Light => light(),
        StageKind::Rem => rem(),
        StageKind::Awake => awake(),
        StageKind::Unmeasured => text_3(),
    }
}

const NUM: &str = "'tnum' 1";
pub(crate) const LABEL: TextStyle = TextStyle::new(11.5, 450.0).lh(14.0).tracking(-0.005);
pub(crate) const SMALL: TextStyle = TextStyle::new(11.0, 450.0).lh(14.0).features(NUM);
pub(crate) const BODY: TextStyle = TextStyle::new(13.0, 450.0).lh(17.0).features(NUM);
pub(crate) const VALUE: TextStyle = TextStyle::new(18.0, 550.0).lh(22.0).tracking(-0.02).features(NUM);
pub(crate) const TITLE: TextStyle = TextStyle::new(15.0, 600.0).lh(20.0).tracking(-0.01).features(NUM);

/// Minutes as `7h 42m`.
pub(crate) fn hm(min: f32) -> String {
    let m = rounded(min);
    match m / 60 {
        0 => format!("{m}m"),
        h => format!("{h}h {:02}m", m % 60),
    }
}

/// Seconds as `52:10` or `1:52:10`.
pub(crate) fn clock(secs: u32) -> String {
    match (secs / 3600, secs / 60 % 60, secs % 60) {
        (0, m, s) => format!("{m}:{s:02}"),
        (h, m, s) => format!("{h}:{m:02}:{s:02}"),
    }
}

/// Minutes after midnight as `07:35`, wrapping past either end of the day.
pub(crate) fn time_of_day(min: i32) -> String {
    let m = min.rem_euclid(1440);
    format!("{:02}:{:02}", m / 60, m % 60)
}

pub(crate) fn thousands(v: f32) -> String {
    let n = rounded(v);
    match n {
        0..1000 => n.to_string(),
        _ => format!("{},{:03}", n / 1000, n % 1000),
    }
}

/// Rounded to a non-negative whole number; display values are far below `u32::MAX`.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 0 and display-sized")]
pub(crate) fn rounded(v: f32) -> u32 {
    v.max(0.0).round() as u32
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub(crate) fn month(d: Date) -> &'static str {
    MONTHS.get(usize::from(d.ymd().1 - 1)).copied().unwrap_or("")
}

pub(crate) fn weekday(d: Date) -> &'static str {
    DAYS.get(usize::from(d.weekday())).copied().unwrap_or("")
}

/// `Sun 13 Dec 2026`.
pub(crate) fn long_date(d: Date) -> String {
    let (y, _, day) = d.ymd();
    format!("{} {day} {} {y}", weekday(d), month(d))
}

/// `13 Dec`.
pub(crate) fn short_date(d: Date) -> String {
    format!("{} {}", d.ymd().2, month(d))
}
