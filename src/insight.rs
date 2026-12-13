//! Findings computed from the data: how your days change your nights, and where you stand now.
//! Each carries its evidence, and is shown only when the evidence clears a fixed bar.

use crate::metric::{Book, mean};
use crate::model::{Day, GAP, SLOTS, StageKind};

/// Nights needed in each group before a comparison can show.
const MIN_N: usize = 8;
/// The normal quantile for a two-sided p of 0.05 / 16: Bonferroni over the 16 comparisons, so all
/// of them together show a chance difference about one time in twenty.
const Z: f32 = 2.9552;
/// Days of readings the usual level needs before a recent one is compared with it.
const MIN_USUAL: usize = 14;
/// Garmin's sleep target for adults, minutes.
const SLEEP_TARGET: f32 = 480.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tone {
    Good,
    Bad,
    Neutral,
}

#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "read by `kosu json insights`"))]
pub(crate) struct Group {
    pub(crate) label: String,
    pub(crate) n: usize,
    pub(crate) mean: f32,
}

#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "read by `kosu json insights`"))]
pub(crate) enum Evidence {
    /// Nights in group `a` against nights in group `b`: Welch's t, its degrees of freedom, and
    /// the bars it had to clear.
    Compare { a: Group, b: Group, t: f32, df: f32, min_t: f32, min_diff: f32 },
    /// A value now, and what it is judged against; either is `None` where the detail carries it.
    Level { now: Option<f32>, against: Option<f32> },
}

pub(crate) struct Finding {
    pub(crate) title: String,
    pub(crate) detail: String,
    pub(crate) tone: Tone,
    pub(crate) evidence: Evidence,
    /// `None` when shown, else why not.
    pub(crate) hidden: Option<String>,
}

/// Splits nights by something about the day before them or about the night itself; night `j` is
/// the sleep that ended on day `j`. `None` leaves the night out.
struct Split {
    /// The two groups' names and how they are told apart, given the cut points.
    names: fn(&Cut) -> [String; 3],
    of: fn(&Book, usize, &Cut) -> Option<bool>,
    /// Whether the detail gives each group's mean wake time. Bedtime splits need it: a late night
    /// with the usual wake time is a short night by arithmetic, not by worse sleep.
    wake: bool,
}

/// What a night is measured by.
struct Outcome {
    name: &'static str,
    unit: &'static str,
    /// 1 when higher is better, -1 when lower is.
    better: f32,
    min_diff: f32,
    of: fn(&Book, usize) -> Option<f32>,
}

/// Cut points computed once over all nights; `None` without the data.
struct Cut {
    bedtime: Option<f32>,
    /// The lower and upper third of stressed minutes.
    stress: Option<(f32, f32)>,
}

const SPLITS: [Split; 4] = [
    Split {
        names: |_| ["after a workout".into(), "after a rest day".into(), String::new()],
        of: |b, j, _| Some(workout_end(b, j.checked_sub(1)?).is_some()),
        wake: false,
    },
    Split {
        names: |_| ["after a workout ending within 3 h of bed".into(), "after an earlier workout".into(), String::new()],
        of: |b, j, _| {
            let gap = bedtime(b, j)? + 1440.0 - workout_end(b, j.checked_sub(1)?)?;
            (gap >= 0.0).then_some(gap < 180.0)
        },
        wake: false,
    },
    Split {
        names: |c| {
            let h = |m: f32| crate::theme::hm(m);
            let how = c.stress.map_or(String::new(), |(low, high)| {
                format!(" · stressful: {} or more of medium or high stress, calm: {} or less", h(high), h(low))
            });
            ["after a stressful day".into(), "after a calm day".into(), how]
        },
        of: |b, j, c| {
            let s = stressed_min(b, j.checked_sub(1)?)?;
            let (low, high) = c.stress?;
            if s >= high {
                Some(true)
            } else if s <= low {
                Some(false)
            } else {
                None
            }
        },
        wake: false,
    },
    Split {
        names: |c| {
            let at = crate::theme::time_of_day(crate::theme::rounded(c.bedtime.unwrap_or(0.0).rem_euclid(1440.0)).try_into().unwrap_or(0));
            [format!("with bedtime after {at}"), format!("with bedtime before {at}"), String::new()]
        },
        of: |b, j, c| Some(bedtime(b, j)? > c.bedtime?),
        wake: true,
    },
];

const OUTCOMES: [Outcome; 4] = [
    Outcome { name: "sleep score", unit: "", better: 1.0, min_diff: 3.0, of: |b, j| night(b, j)?.score.map(f32::from) },
    Outcome { name: "heart rate asleep", unit: " bpm", better: -1.0, min_diff: 1.0, of: |b, j| during_sleep(b, j, |d| &d.hr) },
    Outcome { name: "Body Battery gained", unit: "", better: 1.0, min_diff: 5.0, of: |b, j| night(b, j)?.battery_gain.map(f32::from) },
    Outcome {
        name: "time asleep",
        unit: " min",
        better: 1.0,
        min_diff: 15.0,
        of: |b, j| night(b, j).map(|s| f32::from(s.deep + s.light + s.rem)),
    },
];

fn night(b: &Book, j: usize) -> Option<&crate::model::Sleep> {
    b.data.days.get(j)?.sleep.as_ref()
}

/// Minutes from midnight of the wake day; negative is the evening before.
fn bedtime(b: &Book, j: usize) -> Option<f32> {
    night(b, j).map(|s| f32::from(s.start))
}

/// When day `i`'s last workout ended, minutes after its midnight; `None` without one.
fn workout_end(b: &Book, i: usize) -> Option<f32> {
    let date = b.data.date(i)?;
    b.data
        .activities
        .iter()
        .filter(|a| a.date == date)
        .map(|a| f32::from(a.start) + crate::chart::f32_of(usize::try_from(a.secs / 60).unwrap_or(0)))
        .reduce(f32::max)
}

/// Minutes of medium and high stress on day `i`.
fn stressed_min(b: &Book, i: usize) -> Option<f32> {
    let [_, _, medium, high] = b.data.days.get(i)?.totals.as_ref()?.stress_min?;
    Some(f32::from(medium) + f32::from(high))
}

/// The mean of a slot series over the slots of night `j` spent asleep, by the stage timeline when
/// there is one; `None` under an hour of readings.
fn during_sleep(b: &Book, j: usize, series: fn(&Day) -> &Vec<u8>) -> Option<f32> {
    let s = night(b, j)?;
    let mut asleep = Vec::new();
    let mut t = i32::from(s.start);
    for st in &s.stages {
        let end = t + i32::from(st.min);
        if matches!(st.kind, StageKind::Deep | StageKind::Light | StageKind::Rem) {
            asleep.push(t..end);
        }
        t = end;
    }
    if s.stages.is_empty() {
        asleep.push(i32::from(s.start)..i32::from(s.end));
    }
    // A slot counts when its middle minute is asleep.
    let slots =
        (i32::from(s.start).div_euclid(5)..=i32::from(s.end).div_euclid(5)).filter(|k| asleep.iter().any(|r| r.contains(&(k * 5 + 2))));
    let read = |k: i32| -> Option<f32> {
        let (day, k) = if k < 0 { (j.checked_sub(1)?, k + 288) } else { (j, k) };
        let v = *series(b.data.days.get(day)?).get(usize::try_from(k).ok().filter(|&k| k < SLOTS)?)?;
        (v != GAP).then(|| f32::from(v))
    };
    let v: Vec<f32> = slots.filter_map(read).collect();
    mean(v.iter().copied()).filter(|_| v.len() >= 12)
}

/// The two means, Welch's t and its Welch-Satterthwaite degrees of freedom; `None` under two
/// values in a group.
fn welch(a: &[f32], b: &[f32]) -> Option<(f32, f32, f32, f32)> {
    let stats = |v: &[f32]| -> Option<(f32, f32, f32)> {
        let n = crate::chart::f32_of(v.len());
        let m = mean(v.iter().copied())?;
        let var = v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / crate::chart::f32_of(v.len().checked_sub(1).filter(|&k| k > 0)?);
        Some((m, var / n, n))
    };
    let ((ma, ea, na), (mb, eb, nb)) = (stats(a)?, stats(b)?);
    let se2 = ea + eb;
    if se2 <= 0.0 {
        return Some((ma, mb, 0.0, na + nb - 2.0));
    }
    let df = se2 * se2 / (ea * ea / (na - 1.0) + eb * eb / (nb - 1.0));
    Some((ma, mb, (ma - mb) / se2.sqrt(), df))
}

/// The t a comparison needs at `df` degrees of freedom, from [`Z`] by the Cornish-Fisher expansion;
/// within 2% of the exact quantile from 8 degrees of freedom up.
fn min_t(df: f32) -> f32 {
    let (z, v) = (Z, df.max(1.0));
    z + (z.powi(3) + z) / (4.0 * v) + (5.0 * z.powi(5) + 16.0 * z.powi(3) + 3.0 * z) / (96.0 * v * v)
}

/// Cut points over the nights up to day `upto`.
fn cut(b: &Book, upto: usize) -> Cut {
    let sorted = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v
    };
    let beds = sorted((0..=upto).filter_map(|j| bedtime(b, j)).collect());
    let stress = sorted((0..=upto).filter_map(|i| stressed_min(b, i)).collect());
    let at = |v: &[f32], q: usize| v.get(v.len() * q / 3).copied();
    Cut { bedtime: beds.get(beds.len() / 2).copied(), stress: at(&stress, 1).zip(at(&stress, 2)) }
}

/// Every comparison over the nights up to day `upto`, shown or not, strongest first. One with
/// under two nights in a group is left out: it has no spread to judge by.
fn comparisons(b: &Book, upto: usize) -> Vec<Finding> {
    let c = cut(b, upto);
    let mut out = Vec::new();
    for split in &SPLITS {
        let [name_a, name_b, how] = (split.names)(&c);
        for o in &OUTCOMES {
            let rows: Vec<(usize, bool, f32)> = (0..=upto).filter_map(|j| Some((j, (split.of)(b, j, &c)?, (o.of)(b, j)?))).collect();
            let group = |g: bool| rows.iter().filter(|r| r.1 == g).map(|r| r.2).collect::<Vec<_>>();
            let (a, bb) = (group(true), group(false));
            let wake_at = |g: bool| {
                let at = mean(rows.iter().filter(|r| r.1 == g).filter_map(|r| night(b, r.0)).map(|s| f32::from(s.end)))?;
                Some(crate::theme::time_of_day(crate::theme::rounded(at.rem_euclid(1440.0)).try_into().unwrap_or(0)))
            };
            let woke = match (split.wake, wake_at(true), wake_at(false)) {
                (true, Some(x), Some(y)) => format!(" · woke at {x} vs {y} on average"),
                _ => String::new(),
            };
            let Some((ma, mb, t, df)) = welch(&a, &bb) else { continue };
            let (diff, bar) = (ma - mb, min_t(df));
            let hidden = if a.len() < MIN_N || bb.len() < MIN_N {
                Some(format!("needs {MIN_N} nights in each group"))
            } else if t.abs() < bar {
                Some(format!("t = {t:.1}, below {bar:.1} (Welch, {df:.0} df, 16 comparisons)"))
            } else if diff.abs() < o.min_diff {
                Some(format!("difference below {}{}", o.min_diff, o.unit))
            } else {
                None
            };
            out.push(Finding {
                title: format!("{} {:.0}{} {} {name_a}", capital(o.name), diff.abs(), o.unit, if diff > 0.0 { "higher" } else { "lower" }),
                detail: format!("{ma:.0} vs {mb:.0}{} · {} nights vs {} nights {name_b}{how}{woke}", o.unit, a.len(), bb.len()),
                tone: if diff * o.better > 0.0 { Tone::Good } else { Tone::Bad },
                evidence: Evidence::Compare {
                    a: Group { label: name_a.clone(), n: a.len(), mean: ma },
                    b: Group { label: name_b.clone(), n: bb.len(), mean: mb },
                    t,
                    df,
                    min_t: bar,
                    min_diff: o.min_diff,
                },
                hidden,
            });
        }
    }
    out.sort_by(|x, y| strength(y).total_cmp(&strength(x)));
    out
}

fn strength(f: &Finding) -> f32 {
    match f.evidence {
        Evidence::Compare { t, .. } => t.abs(),
        Evidence::Level { .. } => 0.0,
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The mean of `f` over the `n` days ending on `i` (all of them needed), and over the 28 days before.
fn recent_vs_usual(i: usize, n: usize, f: impl Fn(usize) -> Option<f32>) -> Option<(f32, f32)> {
    let from = (i + 1).checked_sub(n)?;
    let recent: Vec<f32> = (from..=i).filter_map(&f).collect();
    let before: Vec<f32> = (from.saturating_sub(28)..from).filter_map(&f).collect();
    let usual = mean(before.iter().copied()).filter(|_| before.len() >= MIN_USUAL)?;
    (recent.len() == n).then_some((mean(recent.into_iter())?, usual))
}

fn level(title: String, detail: String, tone: Tone, (now, against): (Option<f32>, Option<f32>), hidden: Option<String>) -> Finding {
    Finding { title, detail, tone, evidence: Evidence::Level { now, against }, hidden }
}

const fn way(d: f32) -> &'static str {
    if d < 0.0 { "below" } else { "above" }
}

fn resting_hr(b: &Book, i: usize) -> Option<Finding> {
    let (now, usual) = recent_vs_usual(i, 3, |k| b.data.days.get(k)?.resting_hr.map(f32::from))?;
    let up = now - usual;
    Some(level(
        format!("Resting HR {:.0} bpm {} usual for 3 days", up.abs(), way(up)),
        format!("{now:.0} vs {usual:.0} bpm over the 4 weeks before · can mean illness, stress or too little recovery"),
        Tone::Bad,
        (Some(now), Some(usual)),
        (up < 3.0).then(|| format!("{up:+.1} bpm, under +3")),
    ))
}

fn breathing(b: &Book, i: usize) -> Option<Finding> {
    let (now, usual) = recent_vs_usual(i, 3, |k| night(b, k)?.breathing)?;
    let up = now - usual;
    Some(level(
        format!("Breathing in sleep {:.1}/min {} usual", up.abs(), way(up)),
        format!("{now:.1} vs {usual:.1} over the 4 weeks before · often the first sign of illness"),
        Tone::Bad,
        (Some(now), Some(usual)),
        (up < 1.0).then(|| format!("{up:+.1} breaths/min, under +1")),
    ))
}

fn sleep_debt(b: &Book, i: usize) -> Option<Finding> {
    let week: Vec<f32> = ((i + 1).saturating_sub(7)..=i).filter_map(|k| night(b, k).map(|s| f32::from(s.deep + s.light + s.rem))).collect();
    let per = mean(week.iter().copied()).filter(|_| week.len() >= 5)?;
    let short = week.iter().map(|m| (SLEEP_TARGET - m).max(0.0)).sum::<f32>();
    Some(level(
        format!("Sleep debt of {} this week", crate::theme::hm(short)),
        format!("{} a night over the last {} nights, against 8 h", crate::theme::hm(per), week.len()),
        Tone::Bad,
        (Some(per), Some(SLEEP_TARGET)),
        (short < 180.0).then(|| format!("{short:.0} min short over the week, under 3 h")),
    ))
}

fn bedtime_spread(b: &Book, i: usize) -> Option<Finding> {
    let beds: Vec<f32> = ((i + 1).saturating_sub(14)..=i).filter_map(|k| bedtime(b, k)).collect();
    let m = mean(beds.iter().copied()).filter(|_| beds.len() >= 10)?;
    let sd = (beds.iter().map(|x| (x - m).powi(2)).sum::<f32>() / crate::chart::f32_of(beds.len() - 1)).sqrt();
    let around = crate::theme::time_of_day(crate::theme::rounded(m.rem_euclid(1440.0)).try_into().unwrap_or(0));
    Some(level(
        format!("Bedtime varied by ± {}", crate::theme::hm(sd)),
        format!("over {} nights, around {around} · a steady bedtime helps sleep", beds.len()),
        Tone::Neutral,
        (Some(sd), None),
        (sd < 45.0).then(|| format!("± {sd:.0} min, under 45")),
    ))
}

fn load(b: &Book, i: usize) -> Option<Finding> {
    let t = b.data.days.get(i)?.training.as_ref()?;
    let (load, (lo, hi)) = (f32::from(t.load?), t.optimal?);
    let (lo, hi) = (f32::from(lo), f32::from(hi));
    let (title, tone) = if load > hi {
        ("Training load above your optimal range", Tone::Bad)
    } else if load < lo {
        ("Training load below your optimal range", Tone::Neutral)
    } else {
        ("Training load in your optimal range", Tone::Good)
    };
    Some(level(
        title.into(),
        format!("{load:.0} over 7 days · Garmin's range for you is {lo:.0}–{hi:.0}"),
        tone,
        (Some(load), Some(f32::midpoint(lo, hi))),
        None,
    ))
}

fn focus(b: &Book, i: usize) -> Option<Finding> {
    let focus = b.data.days.get(i)?.training.as_ref()?.focus?;
    let short: Vec<_> = focus.iter().zip(["low aerobic", "high aerobic", "anaerobic"]).filter(|(f, _)| f.load < f.target.0).collect();
    let names: Vec<_> = short.iter().map(|(_, n)| *n).collect();
    let loads: Vec<_> = short.iter().map(|(f, n)| format!("{n} {} of {}–{}", f.load, f.target.0, f.target.1)).collect();
    Some(level(
        format!("Short on {} training", names.join(" and ")),
        format!("4-week load: {} · Garmin's target ranges", loads.join(", ")),
        Tone::Neutral,
        (None, None),
        short.is_empty().then(|| "every kind within target".to_owned()),
    ))
}

/// Where things stand on day `i`.
fn states(b: &Book, i: usize) -> Vec<Finding> {
    [resting_hr, breathing, sleep_debt, bedtime_spread, load, focus].iter().filter_map(|f| f(b, i)).collect()
}

/// Everything as of day `i`: states first, then comparisons over the nights up to it.
pub(crate) fn all(b: &Book, i: usize) -> Vec<Finding> {
    let mut out = states(b, i);
    out.extend(comparisons(b, i));
    out
}

/// Every finding as of `to` (the last day without it), with the evidence and whether it shows.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn json(b: &Book, to: Option<crate::model::Date>) -> Result<serde_json::Value, String> {
    use serde_json::json;
    let tenth = |x: f32| (f64::from(x) * 10.0).round() / 10.0;
    let i = match to {
        Some(d) => b.data.index(d).ok_or("--to is outside the data")?,
        None => b.len().checked_sub(1).ok_or("no data")?,
    };
    let tone = |t: Tone| match t {
        Tone::Good => "good",
        Tone::Bad => "bad",
        Tone::Neutral => "neutral",
    };
    let group = |g: &Group| json!({ "label": g.label, "nights": g.n, "mean": tenth(g.mean) });
    let findings: Vec<_> = all(b, i)
        .iter()
        .map(|f| {
            let evidence = match &f.evidence {
                Evidence::Compare { a, b, t, df, min_t, min_diff } => json!({ "a": group(a), "b": group(b), "welch_t": tenth(*t), "df": tenth(*df), "min_t": tenth(*min_t), "min_diff": min_diff, "min_nights": MIN_N }),
                Evidence::Level { now, against } => json!({ "now": now.map(tenth), "against": against.map(tenth) }),
            };
            json!({ "title": f.title, "detail": f.detail, "tone": tone(f.tone), "shown": f.hidden.is_none(), "hidden_because": f.hidden, "evidence": evidence })
        })
        .collect();
    Ok(json!({ "as_of": b.data.date(i).map(|d| { let (y, m, dd) = d.ymd(); format!("{y}-{m:02}-{dd:02}") }), "findings": findings }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Activity, Data, Date, Day, Sleep, Sport, Stage};

    fn night(score: u8) -> Sleep {
        Sleep {
            start: -60,
            end: 420,
            deep: 80,
            light: 280,
            rem: 100,
            stages: Vec::new(),
            score: Some(score),
            battery_gain: None,
            awake_count: None,
            spo2: None,
            breathing: None,
            stress: None,
            targets: None,
            spo2_slots: Vec::new(),
            movement: Vec::new(),
            restless: Vec::new(),
        }
    }

    /// 60 days with a workout every other day; the night after a workout scores `lift` more.
    fn book(lift: u8) -> Book {
        let first = Date::from_ymd(2026, 1, 1);
        let wobble = |i: u8| [0, 4, 1, 3, 2][usize::from(i % 5)];
        let days =
            (0..60_u8).map(|i| Day { sleep: Some(night(70 + wobble(i) + if i % 2 == 1 { lift } else { 0 })), ..Day::default() }).collect();
        let activities = (0..60_u8)
            .step_by(2)
            .map(|i| Activity {
                id: u64::from(i),
                date: Date(first.0 + i32::from(i)),
                start: 1080,
                sport: Sport::Run,
                name: String::new(),
                secs: 1800,
                meters: None,
                avg_hr: None,
                max_hr: None,
                ascent: None,
                load: None,
                vo2max: None,
                effect: None,
                cadence: None,
                stride_cm: None,
                kcal: None,
                temperature: None,
                zones: Vec::new(),
                laps: Vec::new(),
                track: None,
                extra: Vec::new(),
            })
            .collect();
        Book::new(Data { first: Some(first), days, activities, fields: Vec::new() })
    }

    fn workout_score(b: &Book) -> Finding {
        comparisons(b, b.len() - 1)
            .into_iter()
            .find(|f| f.title.starts_with("Sleep score") && f.title.ends_with("after a workout"))
            .unwrap()
    }

    #[test]
    fn a_planted_effect_shows_and_its_absence_does_not() {
        let found = workout_score(&book(8));
        assert_eq!(found.hidden, None, "{}", found.detail);
        assert_eq!(found.title, "Sleep score 8 higher after a workout");
        assert_eq!(found.tone, Tone::Good);
        let Evidence::Compare { a, b, .. } = &found.evidence else { panic!("a comparison") };
        assert_eq!((a.n, b.n), (30, 29), "the first night has no day before it");

        let none = workout_score(&book(0));
        assert!(none.hidden.as_deref().is_some_and(|h| h.starts_with("t = ")), "{:?}", none.hidden);
    }

    #[test]
    fn a_day_sees_only_the_nights_up_to_it() {
        let b = book(8);
        for f in comparisons(&b, 29) {
            let Evidence::Compare { a, b, .. } = f.evidence else { continue };
            assert!(a.n + b.n <= 29, "{}: {} + {} nights", f.title, a.n, b.n);
        }
    }

    #[test]
    fn the_bar_follows_the_t_distribution() {
        // scipy: t.isf(0.05 / 32, df) is 3.562 at 14 df, 3.214 at 30, 3.029 at 100.
        for (df, exact) in [(14.0, 3.562), (30.0, 3.214), (100.0, 3.029)] {
            assert!((min_t(df) - exact).abs() < 0.02, "df {df}: {} vs {exact}", min_t(df));
        }
    }

    #[test]
    fn heart_rate_asleep_leaves_out_time_awake() {
        let mut s = night(70);
        (s.start, s.end) = (0, 120);
        s.stages = vec![Stage { kind: StageKind::Light, min: 60 }, Stage { kind: StageKind::Awake, min: 60 }];
        let hr = (0..SLOTS).map(|k| if k < 12 { 50 } else { 90 }).collect();
        let b = Book::new(Data {
            first: Some(Date(0)),
            days: vec![Day { sleep: Some(s), hr, ..Day::default() }],
            activities: Vec::new(),
            fields: Vec::new(),
        });
        assert_eq!(during_sleep(&b, 0, |d| &d.hr), Some(50.0));
    }

    #[test]
    fn few_nights_are_never_enough() {
        let mut b = book(8);
        b.data.days.truncate(12);
        b.data.activities.truncate(6);
        let b = Book::new(b.data);
        assert_eq!(workout_score(&b).hidden.as_deref(), Some("needs 8 nights in each group"));
    }
}
