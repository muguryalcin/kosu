//! A deterministic, plausible year of data for headless scenes and tests (native builds only).

use crate::model::{
    Activity, Data, Date, Day, Field, Focus, GAP, Hrv, Lap, SLOTS, Sleep, Sport, Stage, StageKind, Status, Totals, Track, Training, Unit,
    Zone,
};

struct Rng(u64);

impl Rng {
    /// Uniform in `0.0..1.0`.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        #[expect(clippy::cast_precision_loss, reason = "24 bits fit an f32 exactly")]
        let v = (self.0 >> 40) as f32 / (1u64 << 24) as f32;
        v
    }
    fn around(&mut self, mid: f32, spread: f32) -> f32 {
        mid + (self.next() + self.next() - 1.0) * spread
    }
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped into u8 range")]
fn byte(v: f32) -> u8 {
    v.clamp(0.0, 254.0).round() as u8
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped into u16 range")]
fn word(v: f32) -> u16 {
    v.clamp(0.0, 65_535.0).round() as u16
}

/// What the plan says for a weekday: sport, minutes, intensity 0..1.
const fn plan(weekday: u8) -> Option<(Sport, &'static str, f32, f32)> {
    match weekday {
        0 | 2 => Some((Sport::Run, "Easy run", 45.0, 0.45)),
        1 => Some((Sport::Strength, "Strength", 40.0, 0.35)),
        4 => Some((Sport::Run, "Intervals", 55.0, 0.8)),
        5 => Some((Sport::Ride, "Long ride", 120.0, 0.55)),
        6 => Some((Sport::Run, "Long run", 95.0, 0.6)),
        _ => None,
    }
}

#[expect(clippy::too_many_lines, reason = "one demo day per loop turn, field by field")]
pub(crate) fn data() -> Data {
    let last = Date::from_ymd(2026, 12, 13);
    let n = 420;
    let first = Date(last.0 - n + 1);
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let mut days = Vec::new();
    let mut activities = Vec::new();
    let mut battery = 60.0_f32;
    for i in 0..n {
        let date = Date(first.0 + i);
        let fit = f32::from(u16::try_from(i).unwrap_or(0)) / 420.0;
        let sick = (330..337).contains(&i);
        let ill = if sick { 1.0 } else { 0.0 };
        let hrv = r.around(52.0 + 6.0 * fit, 6.0) - 14.0 * ill;
        let rhr = r.around(51.0 - 3.0 * fit, 1.5) + 7.0 * ill;
        let start = r.around(-55.0, 35.0);
        let length = r.around(455.0, 45.0) - 30.0 * ill;
        let stages = night(&mut r, length);
        let sum = |k: StageKind| stages.iter().filter(|s| s.kind == k).map(|s| s.min).sum::<u16>();
        let session = plan(date.weekday()).filter(|_| !sick && r.next() > 0.1);
        let mut hr = vec![GAP; SLOTS];
        let mut stress = vec![GAP; SLOTS];
        let mut charge = vec![GAP; SLOTS];
        let (wake, bed) = (start + length, start + 1440.0 + r.around(0.0, 30.0));
        let train = r.around(1080.0, 60.0); // evening session, minutes after midnight
        for (slot, ((h, s), b)) in hr.iter_mut().zip(&mut stress).zip(&mut charge).enumerate() {
            let t = f32::from(u16::try_from(slot * 5).unwrap_or(0));
            let asleep = t < wake || t > bed;
            let moving = session.is_some_and(|(_, _, min, _)| t >= train && t < train + min);
            let (heart, tension) = match (asleep, moving) {
                (true, _) => (rhr + r.around(4.0, 3.0), r.around(14.0, 8.0)),
                (false, true) => (r.around(140.0 + 25.0 * session.map_or(0.0, |p| p.3), 10.0), GAP.into()),
                (false, false) => (r.around(72.0, 12.0), r.around(32.0 + 15.0 * ill, 18.0)),
            };
            battery = match (asleep, moving) {
                (true, _) => battery + 0.45 * (1.0 - ill * 0.6),
                (false, true) => battery - 1.1,
                (false, false) => battery - 0.11 - tension / 600.0,
            }
            .clamp(5.0, 100.0);
            *h = byte(heart);
            *s = if tension >= 255.0 { GAP } else { byte(tension) };
            *b = byte(battery);
        }
        if let Some((sport, name, min, effort)) = session {
            let min = r.around(min, min * 0.15);
            activities.push(activity(&mut r, date, word(train), sport, name, min, effort, 47.0 + 5.0 * fit));
        }
        let (sleep_start, sleep_end) =
            (i16::try_from(word(start + 1440.0)).unwrap_or(0) - 1440, i16::try_from(word(wake + 1440.0)).unwrap_or(0) - 1440);
        let night_slots = usize::try_from(sleep_end.div_euclid(5) - sleep_start.div_euclid(5) + 1).unwrap_or(0);
        let breathing =
            hr.iter().map(|&h| if h == GAP { GAP } else { byte(r.around(if h < 60 { 12.0 } else { 15.0 } + 1.5 * ill, 1.0)) }).collect();
        let step_rate = (0..SLOTS)
            .map(|k| {
                let t = f32::from(u16::try_from(k * 5).unwrap_or(0));
                let moving = session.is_some_and(|(_, _, min, _)| t >= train && t < train + min);
                if t < wake || t > bed {
                    0
                } else if moving {
                    byte(r.around(160.0, 8.0))
                } else {
                    byte(r.around(6.0, 10.0).max(0.0))
                }
            })
            .collect();
        let active = r.around(500.0, 150.0) + session.map_or(0.0, |(_, _, min, _)| min * 9.0);
        days.push(Day {
            sleep: Some(Sleep {
                start: sleep_start,
                end: sleep_end,
                deep: sum(StageKind::Deep),
                light: sum(StageKind::Light),
                rem: sum(StageKind::Rem),
                stages,
                score: Some(byte(r.around(78.0, 10.0) - 15.0 * ill)),
                battery_gain: Some(i16::from(byte(length / 5.0 * 0.45 * (1.0 - ill * 0.6)))),
                awake_count: Some(byte(r.around(1.5, 1.2).max(0.0))),
                spo2: Some((byte(r.around(95.0, 1.0)), byte(r.around(89.0, 2.0)))),
                breathing: Some((r.around(12.5, 0.4) + 1.5 * ill).max(8.0)),
                stress: Some(byte(r.around(14.0, 4.0) + 10.0 * ill)),
                targets: Some([(16, 33), (30, 64), (21, 31)]),
                spo2_slots: (0..night_slots).map(|_| byte(r.around(95.0, 1.5).min(100.0))).collect(),
                movement: (0..night_slots).map(|_| byte((r.around(0.0, 60.0)).abs())).collect(),
                restless: (0..20).map(|k| word(f32::from(u16::try_from(k).unwrap_or(0)) * length / 20.0 + r.around(5.0, 3.0))).collect(),
            }),
            hrv: Some(Hrv { night: word(hrv), baseline: Some((word(46.0 + 5.0 * fit), word(60.0 + 6.0 * fit))) }),
            resting_hr: Some(byte(rhr)),
            steps: Some(u32::from(word(r.around(9000.0, 4000.0) + session.map_or(0.0, |_| 5000.0)))),
            totals: Some(Totals {
                step_goal: Some(8000),
                floors: Some(word(r.around(8.0, 4.0).max(0.0))),
                total_kcal: Some(word(1780.0 + active)),
                resting_kcal: Some(1780),
                active_kcal: Some(word(active)),
                moderate_min: Some(word(r.around(12.0, 10.0).max(0.0))),
                vigorous_min: Some(word(session.map_or(0.0, |(_, _, min, e)| min * e))),
                stress_min: Some([
                    word(r.around(420.0, 60.0)),
                    word(r.around(250.0, 60.0)),
                    word(r.around(150.0, 50.0) + 120.0 * ill),
                    word(r.around(50.0, 30.0).max(0.0)),
                ]),
                battery_charged: Some(byte(length * 0.15)),
                battery_drained: Some(byte(r.around(70.0, 10.0))),
                breathing_awake: Some(r.around(14.0, 0.5) + ill),
            }),
            training: Some(Training {
                status: Some(if sick {
                    Status::Recovery
                } else if fit > 0.5 {
                    Status::Productive
                } else {
                    Status::Maintaining
                }),
                load: Some(word(r.around(420.0, 60.0))),
                optimal: Some((word(300.0 + 80.0 * fit), word(620.0 + 100.0 * fit))),
                focus: Some([
                    Focus { load: word(r.around(700.0, 100.0)), target: (500, 900) },
                    Focus { load: word(r.around(350.0, 80.0)), target: (300, 600) },
                    Focus { load: word(r.around(90.0, 40.0).max(0.0)), target: (100, 300) },
                ]),
                vo2max: Some(((47.0 + 5.0 * fit) * 10.0).round() / 10.0),
            }),
            hr,
            stress,
            battery: charge,
            breathing,
            step_rate,
            extra: DAY_FIELDS.iter().zip(0_u16..).map(|(&(_, _, mean, spread), i)| (i, r.around(mean, spread).max(0.0).round())).collect(),
        });
    }
    let fields = DAY_FIELDS.iter().chain(&ACTIVITY_FIELDS).map(|&(name, unit, _, _)| Field { name: name.into(), unit }).collect();
    Data { first: Some(first), days, activities, fields }
}

/// About 90-minute cycles: deep early in the night, REM late, short wakes between.
fn night(r: &mut Rng, length: f32) -> Vec<Stage> {
    let mut stages = Vec::new();
    let mut t = 0.0;
    let mut stage = |kind, min: f32, t: &mut f32| {
        let min = min.max(1.0).min(length - *t);
        if min >= 1.0 {
            stages.push(Stage { kind, min: word(min) });
            *t += min;
        }
    };
    while t < length - 1.0 {
        let late = t / length;
        stage(StageKind::Light, r.around(35.0, 15.0), &mut t);
        stage(StageKind::Deep, r.around(30.0 * (1.0 - late), 10.0), &mut t);
        stage(StageKind::Light, r.around(15.0, 8.0), &mut t);
        stage(StageKind::Rem, r.around(10.0 + 25.0 * late, 8.0), &mut t);
        if r.next() > 0.6 {
            stage(StageKind::Awake, r.around(4.0, 3.0), &mut t);
        }
    }
    stages
}

#[expect(clippy::too_many_arguments, reason = "a private generator")]
fn activity(r: &mut Rng, date: Date, start: u16, sport: Sport, name: &str, min: f32, effort: f32, vo2: f32) -> Activity {
    let secs = word(min * 60.0);
    let speed = match sport {
        Sport::Run => r.around(2.9 + effort, 0.2),
        Sport::Ride => r.around(7.5, 0.8),
        Sport::Swim | Sport::Walk | Sport::Strength | Sport::Other => 0.0,
    };
    let step = (secs / 600).max(1);
    let samples = usize::from(secs / step);
    let moving = speed > 0.0;
    let track = Track {
        hr: (0..secs / step).map(|k| byte(110.0 + 50.0 * effort + 12.0 * (f32::from(k) / 40.0).sin() + r.around(0.0, 4.0))).collect(),
        speed: if moving { (0..samples).map(|_| word(100.0 * r.around(speed, 0.4))).collect() } else { Vec::new() },
        elevation: if moving {
            (0..secs / step).map(|k| i16::try_from(word(120.0 + 40.0 * (f32::from(k) / 90.0).sin())).unwrap_or(0)).collect()
        } else {
            Vec::new()
        },
        cadence: if sport == Sport::Run { (0..samples).map(|_| byte(r.around(166.0, 4.0))).collect() } else { Vec::new() },
        route: if moving { fake_route(samples, r.around(0.0, 1.0)) } else { Vec::new() },
    };
    let bounds = [100, 120, 140, 160, 180];
    let in_zone = |z: usize| match z {
        0 => 0.08,
        1 => 0.22,
        2 => 0.4 - 0.2 * effort,
        3 => 0.25 + 0.15 * effort,
        _ => 0.05 + 0.05 * effort,
    };
    let laps = (0..secs / 600)
        .map(|_| Lap {
            secs: 600,
            meters: moving.then(|| u32::from(word(speed * 600.0))),
            avg_hr: Some(byte(r.around(115.0 + 50.0 * effort, 4.0))),
            cadence: (sport == Sport::Run).then(|| byte(r.around(166.0, 3.0))),
        })
        .collect();
    Activity {
        id: u64::from(start) + 10_000 * u64::try_from(date.0).unwrap_or(0),
        date,
        start,
        sport,
        name: name.to_owned(),
        secs: u32::from(secs),
        meters: moving.then(|| u32::from(word(speed * f32::from(secs) / 10.0)) * 10),
        avg_hr: Some(byte(115.0 + 50.0 * effort)),
        max_hr: Some(byte(150.0 + 35.0 * effort)),
        ascent: moving.then(|| word(r.around(80.0, 60.0) * min / 45.0)),
        load: Some(min * (0.6 + 2.6 * effort * effort)),
        vo2max: (sport == Sport::Run).then(|| (r.around(vo2, 0.4) * 10.0).round() / 10.0),
        effect: Some(((1.5 + 2.5 * effort).min(5.0), (2.5 * effort - 0.8).max(0.0))),
        cadence: (sport == Sport::Run).then(|| byte(r.around(166.0, 3.0))),
        stride_cm: (sport == Sport::Run).then(|| byte(speed * 60.0 / 166.0 * 100.0)),
        kcal: Some(word(min * (7.0 + 6.0 * effort))),
        temperature: Some((18, 24)),
        zones: bounds.iter().enumerate().map(|(z, &from)| Zone { from, secs: u32::from(word(f32::from(secs) * in_zone(z))) }).collect(),
        laps,
        track: Some(track),
        extra: ACTIVITY_FIELDS
            .iter()
            .zip(u16::try_from(DAY_FIELDS.len()).unwrap_or(0)..)
            .map(|(&(_, _, mean, spread), i)| (i, r.around(mean, spread).max(0.0).round()))
            .collect(),
    }
}

/// Made-up stand-ins for the numbers Garmin sends beyond the modelled ones: name, unit, mean, spread.
type FakeField = (&'static str, Unit, f32, f32);
const DAY_FIELDS: [FakeField; 8] = [
    ("Min heart rate", Unit::Bpm, 46.0, 3.0),
    ("Max heart rate", Unit::Bpm, 150.0, 15.0),
    ("Total distance meters", Unit::Meters, 9000.0, 3000.0),
    ("Floors descended", Unit::Count, 8.0, 4.0),
    ("Sedentary seconds", Unit::Seconds, 30000.0, 5000.0),
    ("Highly active seconds", Unit::Seconds, 1800.0, 900.0),
    ("Average stress level", Unit::Count, 28.0, 6.0),
    ("Sleep score: Overall", Unit::Count, 78.0, 8.0),
];
const ACTIVITY_FIELDS: [FakeField; 3] = [
    ("Max speed", Unit::MetersPerSecond, 4.2, 0.5),
    ("Elevation loss", Unit::Meters, 80.0, 40.0),
    ("Moving duration", Unit::Seconds, 2400.0, 600.0),
];

/// A made-up loop, about 2 km across, turned by `turn` radians.
fn fake_route(n: usize, turn: f32) -> Vec<[f32; 2]> {
    (0..n)
        .map(|k| {
            let a = std::f32::consts::TAU * crate::chart::f32_of(k) / crate::chart::f32_of(n.max(1));
            let (x, y) = (a.cos() + 0.25 * (3.0 * a).sin(), 0.6 * a.sin() + 0.15 * (2.0 * a).cos());
            let (x, y) = (x * turn.cos() - y * turn.sin(), x * turn.sin() + y * turn.cos());
            [45.0 + 0.009 * y, 7.0 + 0.0127 * x]
        })
        .collect()
}
