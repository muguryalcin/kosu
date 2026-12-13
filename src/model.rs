//! The packed data: what `pack` writes and the app reads. Facts only; the app derives the rest.

use serde::{Deserialize, Serialize};

/// Five-minute slots in a day: every intraday series has this many values, or none.
pub const SLOTS: usize = 288;
/// A slot with no reading.
pub const GAP: u8 = u8::MAX;

/// Days since 1970-01-01 in the watch's local time.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct Date(pub i32);

impl Date {
    /// From a `YYYY-MM-DD` string.
    pub fn parse(s: &str) -> Option<Self> {
        let mut it = s.get(..10)?.split('-').map(str::parse::<i32>);
        let (y, m, d) = (it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?);
        ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| Self::from_ymd(y, m, d))
    }

    /// Howard Hinnant's `days_from_civil`.
    pub const fn from_ymd(y: i32, m: i32, d: i32) -> Self {
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        Self(era * 146_097 + doe - 719_468)
    }

    /// Howard Hinnant's `civil_from_days`: `(year, month 1..=12, day 1..=31)`.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "m is 1..=12, d is 1..=31")]
    pub const fn ymd(self) -> (i32, u8, u8) {
        let z = self.0 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m as u8, d as u8)
    }

    /// 0 = Monday.
    #[expect(clippy::cast_possible_truncation, reason = "rem_euclid(7) is 0..7")]
    pub const fn weekday(self) -> u8 {
        (self.0 + 3).rem_euclid(7) as u8
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Data {
    /// The date of `days[0]`; `days` has one entry per calendar day, gaps included.
    pub first: Option<Date>,
    pub days: Vec<Day>,
    /// Sorted by start.
    pub activities: Vec<Activity>,
    /// The names and units of the numbers in [`Day::extra`] and [`Activity::extra`].
    pub fields: Vec<Field>,
}

/// One of Garmin's numbers, by its index in [`Data::fields`].
pub type Extra = (u16, f32);

/// A number Garmin sends, named for people.
#[derive(Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub unit: Unit,
}

/// What a number counts, read from Garmin's name for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Unit {
    Count,
    Seconds,
    Millis,
    Meters,
    Centimeters,
    MetersPerSecond,
    Kcal,
    Percent,
    Bpm,
}

impl Data {
    pub fn index(&self, d: Date) -> Option<usize> {
        usize::try_from(d.0 - self.first?.0).ok().filter(|&i| i < self.days.len())
    }
    pub fn date(&self, i: usize) -> Option<Date> {
        Some(Date(self.first?.0 + i32::try_from(i).ok()?))
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Day {
    pub sleep: Option<Sleep>,
    pub hrv: Option<Hrv>,
    pub resting_hr: Option<u8>,
    pub steps: Option<u32>,
    pub totals: Option<Totals>,
    pub training: Option<Training>,
    /// Beats per minute, mean of each slot; empty or [`SLOTS`] long.
    pub hr: Vec<u8>,
    /// Garmin stress 0..=100, mean of each slot; empty or [`SLOTS`] long.
    pub stress: Vec<u8>,
    /// Body Battery 0..=100, last reading in each slot; empty or [`SLOTS`] long.
    pub battery: Vec<u8>,
    /// Breaths per minute, mean of each slot; empty or [`SLOTS`] long.
    pub breathing: Vec<u8>,
    /// Steps per minute, spread evenly over Garmin's 15-minute counts; empty or [`SLOTS`] long.
    pub step_rate: Vec<u8>,
    /// Every number in Garmin's daily summary and sleep answer, as it came.
    pub extra: Vec<Extra>,
}

/// Garmin's daily summary, the parts not already kept elsewhere.
#[derive(Default, Serialize, Deserialize)]
pub struct Totals {
    pub step_goal: Option<u32>,
    pub floors: Option<u16>,
    /// Calories: the total, and its two parts, resting (BMR) and active.
    pub total_kcal: Option<u16>,
    pub resting_kcal: Option<u16>,
    pub active_kcal: Option<u16>,
    /// Intensity minutes; Garmin counts vigorous ones double toward the weekly goal.
    pub moderate_min: Option<u16>,
    pub vigorous_min: Option<u16>,
    /// Minutes at rest, low, medium and high stress.
    pub stress_min: Option<[u16; 4]>,
    pub battery_charged: Option<u8>,
    pub battery_drained: Option<u8>,
    /// Breaths per minute while awake.
    pub breathing_awake: Option<f32>,
}

/// Garmin's training status as of this day.
#[derive(Serialize, Deserialize)]
pub struct Training {
    pub status: Option<Status>,
    /// Garmin's acute (7-day) load and the range it calls optimal for you.
    pub load: Option<u16>,
    pub optimal: Option<(u16, u16)>,
    /// Four-week load by kind with Garmin's target range: aerobic low, aerobic high, anaerobic.
    pub focus: Option<[Focus; 3]>,
    pub vo2max: Option<f32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Status {
    NotEnoughData,
    Detraining,
    Recovery,
    Maintaining,
    Productive,
    Peaking,
    Overreaching,
    Unproductive,
    Strained,
    Paused,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Focus {
    pub load: u16,
    pub target: (u16, u16),
}

/// The night that ended on this day.
#[derive(Serialize, Deserialize)]
pub struct Sleep {
    /// Minutes from this day's midnight; negative is the evening before.
    pub start: i16,
    pub end: i16,
    /// Minutes in each stage, as Garmin totals them.
    pub deep: u16,
    pub light: u16,
    pub rem: u16,
    /// Back to back from `start`; empty when Garmin sent no timeline.
    pub stages: Vec<Stage>,
    pub score: Option<u8>,
    /// Body Battery gained over the night.
    pub battery_gain: Option<i16>,
    pub awake_count: Option<u8>,
    /// Mean and lowest blood oxygen, percent.
    pub spo2: Option<(u8, u8)>,
    /// Mean breaths per minute.
    pub breathing: Option<f32>,
    pub stress: Option<u8>,
    /// Garmin's healthy share of the night for deep, light and REM sleep, percent.
    pub targets: Option<[(u8, u8); 3]>,
    /// Per five-minute slot from [`Sleep::first_slot`], the same grid as the day's series:
    /// blood oxygen percent, and movement (Garmin's activity level times 40); each empty or covering the night.
    pub spo2_slots: Vec<u8>,
    pub movement: Vec<u8>,
    /// Restless moments, minutes from `start`.
    pub restless: Vec<u16>,
}

impl Sleep {
    /// The slot of the wake day's grid (negative: the evening before) that holds `start`.
    pub const fn first_slot(&self) -> i16 {
        self.start.div_euclid(5)
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Stage {
    pub kind: StageKind,
    pub min: u16,
}

impl Status {
    /// Garmin's name for it, lower case.
    pub const fn name(self) -> &'static str {
        match self {
            Self::NotEnoughData => "not enough data",
            Self::Detraining => "detraining",
            Self::Recovery => "recovery",
            Self::Maintaining => "maintaining",
            Self::Productive => "productive",
            Self::Peaking => "peaking",
            Self::Overreaching => "overreaching",
            Self::Unproductive => "unproductive",
            Self::Strained => "strained",
            Self::Paused => "paused",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum StageKind {
    Deep,
    Light,
    Rem,
    Awake,
    /// The watch could not tell (Garmin's level -1, counted in `unmeasurableSleepSeconds`).
    Unmeasured,
}

#[derive(Serialize, Deserialize)]
pub struct Hrv {
    /// Overnight average, ms.
    pub night: u16,
    /// Garmin's balanced range, ms.
    pub baseline: Option<(u16, u16)>,
}

#[derive(Serialize, Deserialize)]
pub struct Activity {
    pub id: u64,
    pub date: Date,
    /// Local start, minutes after midnight.
    pub start: u16,
    pub sport: Sport,
    pub name: String,
    pub secs: u32,
    pub meters: Option<u32>,
    pub avg_hr: Option<u8>,
    pub max_hr: Option<u8>,
    pub ascent: Option<u16>,
    /// Garmin's training load (EPOC based).
    pub load: Option<f32>,
    pub vo2max: Option<f32>,
    /// Garmin's aerobic and anaerobic training effect, 0..=5.
    pub effect: Option<(f32, f32)>,
    /// Steps per minute.
    pub cadence: Option<u8>,
    pub stride_cm: Option<u8>,
    pub kcal: Option<u16>,
    /// Lowest and highest temperature the watch read, °C.
    pub temperature: Option<(i8, i8)>,
    /// Time in each heart-rate zone, from zone 1 up.
    pub zones: Vec<Zone>,
    pub laps: Vec<Lap>,
    pub track: Option<Track>,
    /// Every number in Garmin's entry for the activity, as it came.
    pub extra: Vec<Extra>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Zone {
    /// The zone's lower bound, bpm.
    pub from: u8,
    pub secs: u32,
}

#[derive(Serialize, Deserialize)]
pub struct Lap {
    pub secs: u32,
    pub meters: Option<u32>,
    pub avg_hr: Option<u8>,
    pub cadence: Option<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Sport {
    Run,
    Ride,
    Swim,
    Walk,
    Strength,
    Other,
}

/// Evenly spaced samples over the activity. Each vector is empty or full length.
#[derive(Serialize, Deserialize)]
pub struct Track {
    pub hr: Vec<u8>,
    /// Centimetres per second.
    pub speed: Vec<u16>,
    /// Metres.
    pub elevation: Vec<i16>,
    /// Steps per minute.
    pub cadence: Vec<u8>,
    /// Latitude and longitude in degrees, from the first GPS fix on; empty without GPS.
    pub route: Vec<[f32; 2]>,
}

#[cfg(test)]
mod tests {
    use super::Date;

    #[test]
    fn dates_round_trip() {
        for d in -800_000..800_000 {
            let (y, m, dd) = Date(d).ymd();
            assert_eq!(Date::from_ymd(y, m.into(), dd.into()), Date(d));
        }
        assert_eq!(Date::parse("1970-01-01"), Some(Date(0)));
        assert_eq!(Date::parse("2026-12-13").map(Date::weekday), Some(6));
        assert_eq!(Date::parse("2026-13-01"), None);
    }
}
