//! The `kosu` command: the dashboard, the sync, and JSON for agents.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use crate::model::{Activity, Data, Date, Day, Extra, Field, GAP, Sleep, StageKind, Status, Track};

const HELP: &str = "kosu: your Garmin data, on your machine

  kosu                    open the dashboard in a window
  kosu web                build the web dashboard, serve it on localhost:8000 and open it
  kosu sync [ARGS]        download with `uv run sync.py ARGS` (--days N, --tokens DIR), then pack
  kosu pack               turn data/raw/ into data/kosu.bin and count what each day holds
  kosu json WHAT [--from YYYY-MM-DD] [--to YYYY-MM-DD] [--series]
                          print JSON: days, activities, insights, or schema (what every field means)";

/// What the arguments ask for. `None`: they are the dashboard's own (`--snap`, `--scene` and so on).
pub fn run(args: &[String]) -> Option<Result<(), String>> {
    let rest = args.get(1..).unwrap_or_default();
    Some(match args.first().map(String::as_str) {
        Some("web") => shell("./web.sh", &[]),
        Some("sync") => {
            shell("uv", &[&["run", "sync.py"][..], &rest.iter().map(String::as_str).collect::<Vec<_>>()].concat()).and_then(|()| pack())
        }
        Some("pack") => pack(),
        Some("json") => json_command(rest),
        Some("help" | "-h" | "--help") => {
            println!("{HELP}");
            Ok(())
        }
        Some(other) if !other.starts_with('-') => Err(format!("{other}: not a command\n\n{HELP}")),
        _ => return None,
    })
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn shell(program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program).args(args).current_dir(root()).status().map_err(|e| format!("{program}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{program} {} failed ({status})", args.join(" "))) }
}

fn pack() -> Result<(), String> {
    println!("{}", crate::pack::run()?);
    Ok(())
}

fn json_command(args: &[String]) -> Result<(), String> {
    let what = args.first().ok_or("kosu json needs days, activities, insights or schema")?;
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let day_flag = |name: &str| flag(name).map(|s| Date::parse(s).ok_or_else(|| format!("{name} {s}: not YYYY-MM-DD"))).transpose();
    let (from, to, series) = (day_flag("--from")?, day_flag("--to")?, args.iter().any(|a| a == "--series"));
    if what == "schema" {
        println!("{SCHEMA}");
        return Ok(());
    }
    let path = root().join("data/kosu.bin");
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}; run `kosu sync` first", path.display()))?;
    let data: Data = postcard::from_bytes(&bytes).map_err(|e| format!("{}: {e}; run `kosu pack`", path.display()))?;
    let keep = |d: Date| from.is_none_or(|f| d >= f) && to.is_none_or(|t| d <= t);
    let out = match what.as_str() {
        "days" => Value::Array(
            data.days
                .iter()
                .enumerate()
                .filter_map(|(i, day)| Some((data.date(i)?, day)))
                .filter(|&(d, _)| keep(d))
                .map(|(d, day)| day_json(d, day, &data.fields, series))
                .collect(),
        ),
        "activities" => {
            Value::Array(data.activities.iter().filter(|a| keep(a.date)).map(|a| activity_json(a, &data.fields, series)).collect())
        }
        "insights" if from.is_some() => return Err("kosu json insights takes --to only: comparisons use every night up to it".into()),
        "insights" => crate::insight::json(&crate::metric::Book::new(data), to)?,
        other => return Err(format!("kosu json {other}: expected days, activities, insights or schema")),
    };
    println!("{}", serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?);
    Ok(())
}

fn ymd(d: Date) -> String {
    let (y, m, dd) = d.ymd();
    format!("{y}-{m:02}-{dd:02}")
}

/// Minutes from `day`'s midnight as a local date-time; negative minutes fall on the day before.
fn at(day: Date, min: i32) -> String {
    let d = Date(day.0 + min.div_euclid(1440));
    let m = min.rem_euclid(1440);
    format!("{}T{:02}:{:02}", ymd(d), m / 60, m % 60)
}

/// Adds `key` to a JSON object.
fn add(v: &mut Value, key: &str, value: Value) {
    if let Some(o) = v.as_object_mut() {
        o.insert(key.into(), value);
    }
}

/// A slot series as numbers, `null` where there was no reading.
fn series_json(v: &[u8]) -> Value {
    v.iter().map(|&x| if x == GAP { Value::Null } else { x.into() }).collect()
}

/// To one decimal, so an `f32` prints as `40.4` and not `40.400001525878906`.
fn tenth(x: f32) -> f64 {
    (f64::from(x) * 10.0).round() / 10.0
}

/// Mean, lowest and highest reading of a slot series.
fn stats(v: &[u8]) -> Value {
    let read: Vec<u8> = v.iter().copied().filter(|&x| x != GAP).collect();
    let Some(mean) = crate::metric::mean(read.iter().map(|&x| f32::from(x))) else { return Value::Null };
    json!({ "mean": tenth(mean), "min": read.iter().min(), "max": read.iter().max() })
}

const fn stage_name(k: StageKind) -> &'static str {
    match k {
        StageKind::Deep => "deep",
        StageKind::Light => "light",
        StageKind::Rem => "rem",
        StageKind::Awake => "awake",
        StageKind::Unmeasured => "unmeasured",
    }
}

fn sleep_json(date: Date, s: &Sleep, series: bool) -> Value {
    let mut t = i32::from(s.start);
    let stages: Vec<Value> = s
        .stages
        .iter()
        .map(|st| {
            let v = json!({ "stage": stage_name(st.kind), "from": at(date, t), "min": st.min });
            t += i32::from(st.min);
            v
        })
        .collect();
    let mut v = json!({
        "start": at(date, s.start.into()),
        "end": at(date, s.end.into()),
        "asleep_min": s.deep + s.light + s.rem,
        "deep_min": s.deep, "light_min": s.light, "rem_min": s.rem,
        "score": s.score,
        "battery_gain": s.battery_gain,
        "awake_count": s.awake_count,
        "restless_moments": s.restless.len(),
        "spo2": s.spo2.map(|(avg, low)| json!({ "mean": avg, "lowest": low })),
        "breathing": s.breathing.map(tenth),
        "stress": s.stress,
        "healthy_share": s.targets.map(|[d, l, r]| json!({ "deep": d, "light": l, "rem": r })),
        "stages": stages,
    });
    if series {
        add(
            &mut v,
            "series",
            json!({
                "first_slot": at(date, i32::from(s.first_slot()) * 5),
                "spo2": series_json(&s.spo2_slots),
                "movement": series_json(&s.movement),
                "restless_at_min": s.restless,
            }),
        );
    }
    v
}

fn day_json(date: Date, d: &Day, fields: &[Field], series: bool) -> Value {
    let t = d.totals.as_ref();
    let weekday = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].get(usize::from(date.weekday()));
    let mut v = json!({
        "date": ymd(date),
        "weekday": weekday,
        "sleep": d.sleep.as_ref().map(|s| sleep_json(date, s, series)),
        "hrv": d.hrv.as_ref().map(|h| json!({ "night_ms": h.night, "baseline_ms": h.baseline })),
        "resting_hr": d.resting_hr,
        "steps": d.steps,
        "step_goal": t.and_then(|t| t.step_goal),
        "floors": t.and_then(|t| t.floors),
        "total_kcal": t.and_then(|t| t.total_kcal),
        "resting_kcal": t.and_then(|t| t.resting_kcal),
        "active_kcal": t.and_then(|t| t.active_kcal),
        "intensity_min": t.map(|t| json!({ "moderate": t.moderate_min, "vigorous": t.vigorous_min })),
        "stress_min": t.and_then(|t| t.stress_min).map(|[rest, low, medium, high]| json!({ "rest": rest, "low": low, "medium": medium, "high": high })),
        "battery": json!({
            "at_wake": crate::metric::wake_battery(d).map(tenth),
            "charged": t.and_then(|t| t.battery_charged),
            "drained": t.and_then(|t| t.battery_drained),
        }),
        "breathing_awake": t.and_then(|t| t.breathing_awake).map(tenth),
        "training": d.training.as_ref().map(|tr| json!({
            "status": tr.status.map(Status::name),
            "load_7d": tr.load,
            "load_optimal": tr.optimal,
            "load_4wk": tr.focus.map(|[low, high, an]| json!({
                "aerobic_low": { "load": low.load, "target": low.target },
                "aerobic_high": { "load": high.load, "target": high.target },
                "anaerobic": { "load": an.load, "target": an.target },
            })),
            "vo2max": tr.vo2max.map(tenth),
        })),
        "heart_rate": stats(&d.hr),
        "stress": stats(&d.stress),
        "breathing": stats(&d.breathing),
        "garmin": garmin(fields, &d.extra),
    });
    if series {
        add(
            &mut v,
            "series",
            json!({
                "slot_minutes": 5,
                "heart_rate": series_json(&d.hr),
                "stress": series_json(&d.stress),
                "battery": series_json(&d.battery),
                "breathing": series_json(&d.breathing),
                "step_rate": series_json(&d.step_rate),
            }),
        );
    }
    v
}

/// Garmin's own numbers by kosu's readable name for each.
fn garmin(fields: &[Field], extra: &[Extra]) -> Value {
    Value::Object(extra.iter().filter_map(|&(i, v)| Some((fields.get(usize::from(i))?.name.clone(), json!(v)))).collect())
}

fn activity_json(a: &Activity, fields: &[Field], series: bool) -> Value {
    let mut v = json!({
        "id": a.id,
        "date": ymd(a.date),
        "start": at(a.date, a.start.into()),
        "sport": format!("{:?}", a.sport).to_lowercase(),
        "name": a.name,
        "secs": a.secs,
        "meters": a.meters,
        "avg_hr": a.avg_hr, "max_hr": a.max_hr,
        "ascent_m": a.ascent,
        "load": a.load.map(tenth),
        "vo2max": a.vo2max.map(tenth),
        "training_effect": a.effect.map(|(aerobic, anaerobic)| json!({ "aerobic": tenth(aerobic), "anaerobic": tenth(anaerobic) })),
        "cadence_spm": a.cadence,
        "stride_cm": a.stride_cm,
        "kcal": a.kcal,
        "temperature_c": a.temperature,
        "hr_zones": a.zones.iter().map(|z| json!({ "from_bpm": z.from, "secs": z.secs })).collect::<Vec<_>>(),
        "laps": a.laps.iter().map(|l| json!({ "secs": l.secs, "meters": l.meters, "avg_hr": l.avg_hr, "cadence_spm": l.cadence })).collect::<Vec<_>>(),
        "garmin": garmin(fields, &a.extra),
    });
    if let (true, Some(Track { hr, speed, elevation, cadence, route })) = (series, &a.track) {
        add(
            &mut v,
            "track",
            json!({ "evenly_spaced": true, "hr": hr, "speed_cm_s": speed, "elevation_m": elevation, "cadence_spm": cadence, "route_lat_lon": route }),
        );
    }
    v
}

const SCHEMA: &str = r"kosu json: what the fields mean

Times are the watch's local time. Units are in the field names where they are not obvious.
`null` means the watch sent nothing for it. The raw Garmin answers behind every field are in
data/raw/<kind>/<YYYY-MM-DD>.json (kinds: summary, hr, stress, sleep, hrv, training, respiration,
steps) and data/raw/<activities|details|zones|laps>/<activity id>.json, for anything not here.

kosu json days [--from D] [--to D] [--series]
  date, weekday
  sleep: the night that ended this day
    start, end           local date-time
    asleep_min, deep_min, light_min, rem_min
    score                Garmin's sleep score, 0..100
    battery_gain         Body Battery gained overnight
    awake_count, restless_moments
    spo2                 blood oxygen during sleep, percent: mean and lowest
    breathing            breaths per minute during sleep
    stress               mean Garmin stress during sleep, 0..100
    healthy_share        Garmin's healthy range for each stage, percent of the night
    stages               [{stage: deep|light|rem|awake|unmeasured, from, min}]
    series (--series)    first_slot (the local time of index 0), then per 5 minutes:
                         spo2 (percent), movement (Garmin activity level x 40), restless_at_min
  hrv                    night_ms and Garmin's balanced baseline_ms; null on watches without HRV
  resting_hr, steps, step_goal, floors
  total_kcal             calories burned: resting_kcal (BMR) plus active_kcal
  intensity_min          moderate and vigorous minutes (vigorous count double toward 150 a week)
  stress_min             minutes at rest, low, medium, high stress
  battery                at_wake, charged and drained over the day
  breathing_awake        breaths per minute while awake
  training               status (Garmin's training status), load_7d, load_optimal [low, high],
                         load_4wk: aerobic_low, aerobic_high, anaerobic, each a load and
                         Garmin's target range; vo2max
  heart_rate, stress, breathing: mean, min, max of the day's readings
  garmin                 the top-level numbers in Garmin's daily summary and sleep answer, keyed by a
                         readable form of Garmin's name ('Sleep: ...' for sleep, 'Sleep score: ...'
                         for its sub-scores), in Garmin's units: seconds, meters, kcal, percent
  series (--series)      per 5 minutes from local midnight (slot_minutes: 5), 288 values, null for no reading:
                         heart_rate (bpm), stress (0..100), battery (Body Battery), breathing
                         (breaths/min), step_rate (steps/min)

kosu json activities [--from D] [--to D] [--series]
  id, date, start, sport (run|ride|swim|walk|strength|other), name, secs, meters, avg_hr, max_hr,
  ascent_m, load (Garmin's training load), vo2max, training_effect {aerobic, anaerobic} (0..5),
  cadence_spm, stride_cm, kcal, temperature_c [min, max], hr_zones [{from_bpm, secs}],
  laps [{secs, meters, avg_hr, cadence_spm}]
  garmin                 the top-level numbers in Garmin's entry for the activity (IDs and positions left out),
                         keyed by a readable form of Garmin's name, in Garmin's units (speed in m/s)
  track (--series)       samples over the activity (evenly_spaced: true): hr, speed_cm_s, elevation_m,
                         cadence_spm, route_lat_lon ([latitude, longitude] in degrees; empty
                         without GPS)

kosu json insights [--to D]
  Every check the dashboard runs, as of day D (default: the last day). Comparisons use all nights.
  as_of            the day the checks are for
  findings[]       strongest comparison first, after the checks of where things stand now
    title, detail  the text the dashboard shows
    tone           good, bad or neutral news
    shown          whether it cleared the bar; hidden_because says why not (null when shown).
                   Comparisons with under 2 nights in a group, and checks without the data they
                   need, are left out.
    evidence       for a comparison of nights:
                     a, b        the two groups: label, nights (count), mean
                     welch_t, df Welch's t of a against b and its degrees of freedom
                     min_t, min_nights, min_diff   the bar: |t| (Bonferroni over 16 comparisons
                                 at 0.05, for df), nights in each group, difference
                   for where things stand now: now and against, each null when the detail
                   carries the numbers instead:
                     resting HR, breathing   3-day mean against the 4 weeks before
                     sleep debt              minutes asleep a night against 480
                     bedtime                 spread in minutes (standard deviation), against null
                     training load           7-day load against the middle of Garmin's range
                     load by kind            null and null; see days[].training.load_4wk";
