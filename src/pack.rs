//! `kosu pack`: turn the raw Garmin responses that `sync.py` saved in `data/raw/` into
//! `data/kosu.bin`. Garmin's JSON is read here and nowhere else.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{
    Activity, Data, Date, Day, Extra, Field, Focus, GAP, Hrv, Lap, SLOTS, Sleep, Sport, Stage, StageKind, Status, Totals, Track, Training,
    Unit, Zone,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

const DAY_MS: i64 = 86_400_000;
const SLOT_MS: i64 = 300_000;
/// Most samples a track keeps.
const TRACK_MAX: usize = 600;

/// A kind of data to count in the report, and whether an item has it.
type Count<T> = (&'static str, fn(&T) -> bool);

/// Packs `data/raw/` and says what it wrote, and how many days have each kind of data.
pub fn run() -> Result<String, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
    let data = build(&root.join("raw"))?;
    let bytes = postcard::to_stdvec(&data).map_err(|e| format!("encoding kosu.bin: {e}"))?;
    let out = root.join("kosu.bin");
    fs::write(&out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    let range = data.first.map_or_else(String::new, |f| {
        let last = Date(f.0 + i32::try_from(data.days.len()).unwrap_or(1) - 1);
        format!(" ({} to {})", ymd(f), ymd(last))
    });
    let days: [Count<Day>; 16] = [
        ("sleep", |d| d.sleep.is_some()),
        ("sleep stages", |d| d.sleep.as_ref().is_some_and(|s| !s.stages.is_empty())),
        ("sleep SpO2", |d| d.sleep.as_ref().is_some_and(|s| !s.spo2_slots.is_empty())),
        ("sleep movement", |d| d.sleep.as_ref().is_some_and(|s| !s.movement.is_empty())),
        ("HRV", |d| d.hrv.is_some()),
        ("resting HR", |d| d.resting_hr.is_some()),
        ("steps", |d| d.steps.is_some()),
        ("stress minutes", |d| d.totals.as_ref().is_some_and(|t| t.stress_min.is_some())),
        ("training status", |d| d.training.as_ref().is_some_and(|t| t.status.is_some())),
        ("VO2 max", |d| d.training.as_ref().is_some_and(|t| t.vo2max.is_some())),
        ("load focus", |d| d.training.as_ref().is_some_and(|t| t.focus.is_some())),
        ("heart rate", |d| !d.hr.is_empty()),
        ("stress", |d| !d.stress.is_empty()),
        ("Body Battery", |d| !d.battery.is_empty()),
        ("breathing", |d| !d.breathing.is_empty()),
        ("step rate", |d| !d.step_rate.is_empty()),
    ];
    let acts: [Count<Activity>; 4] = [
        ("track", |a| a.track.is_some()),
        ("zones", |a| !a.zones.is_empty()),
        ("laps", |a| !a.laps.is_empty()),
        ("training effect", |a| a.effect.is_some()),
    ];
    let lines = |rows: Vec<(&str, usize)>| rows.into_iter().map(|(name, n)| format!("\n  {name:<16} {n:>4}")).collect::<Vec<_>>().concat();
    let day_counts = lines(days.iter().map(|&(name, has)| (name, data.days.iter().filter(|d| has(d)).count())).collect());
    let act_counts = lines(acts.iter().map(|&(name, has)| (name, data.activities.iter().filter(|a| has(a)).count())).collect());
    let text = format!(
        "{}: {} days{range}, {} activities, {} bytes\ndays with{day_counts}\nactivities with{act_counts}",
        out.display(),
        data.days.len(),
        data.activities.len(),
        bytes.len()
    );
    Ok(text)
}

fn ymd(d: Date) -> String {
    let (y, m, dd) = d.ymd();
    format!("{y}-{m:02}-{dd:02}")
}

// ---------------------------------------------------------------------------------------------
// Garmin's JSON, only the fields we read.

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    resting_heart_rate: Option<f64>,
    total_steps: Option<f64>,
    daily_step_goal: Option<f64>,
    floors_ascended: Option<f64>,
    total_kilocalories: Option<f64>,
    bmr_kilocalories: Option<f64>,
    active_kilocalories: Option<f64>,
    moderate_intensity_minutes: Option<f64>,
    vigorous_intensity_minutes: Option<f64>,
    rest_stress_duration: Option<f64>,
    low_stress_duration: Option<f64>,
    medium_stress_duration: Option<f64>,
    high_stress_duration: Option<f64>,
    body_battery_charged_value: Option<f64>,
    body_battery_drained_value: Option<f64>,
    avg_waking_respiration_value: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Respiration {
    #[serde(rename = "startTimestampGMT")]
    start: Option<String>,
    respiration_values_array: Option<Vec<Vec<Value>>>,
}

#[derive(Deserialize)]
struct StepBucket {
    #[serde(rename = "startGMT")]
    start: String,
    steps: Option<f64>,
}

#[derive(Deserialize)]
struct TrainingStatus {
    #[serde(rename = "mostRecentVO2Max")]
    vo2max: Option<Vo2Max>,
    #[serde(rename = "mostRecentTrainingLoadBalance")]
    balance: Option<BalanceWrap>,
    #[serde(rename = "mostRecentTrainingStatus")]
    status: Option<StatusWrap>,
}

#[derive(Deserialize)]
struct Vo2Max {
    generic: Option<Vo2Generic>,
}

#[derive(Deserialize)]
struct Vo2Generic {
    #[serde(rename = "vo2MaxPreciseValue")]
    precise: Option<f64>,
}

#[derive(Deserialize)]
struct BalanceWrap {
    #[serde(rename = "metricsTrainingLoadBalanceDTOMap")]
    by_device: Option<BTreeMap<String, Balance>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Balance {
    primary_training_device: Option<bool>,
    monthly_load_aerobic_low: Option<f64>,
    monthly_load_aerobic_high: Option<f64>,
    monthly_load_anaerobic: Option<f64>,
    monthly_load_aerobic_low_target_min: Option<f64>,
    monthly_load_aerobic_low_target_max: Option<f64>,
    monthly_load_aerobic_high_target_min: Option<f64>,
    monthly_load_aerobic_high_target_max: Option<f64>,
    monthly_load_anaerobic_target_min: Option<f64>,
    monthly_load_anaerobic_target_max: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusWrap {
    latest_training_status_data: Option<BTreeMap<String, StatusData>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusData {
    primary_training_device: Option<bool>,
    weekly_training_load: Option<f64>,
    load_tunnel_min: Option<f64>,
    load_tunnel_max: Option<f64>,
    training_status_feedback_phrase: Option<String>,
    training_paused: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeartRates {
    #[serde(rename = "startTimestampGMT")]
    start: Option<String>,
    heart_rate_values: Option<Vec<Vec<Value>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stress {
    #[serde(rename = "startTimestampGMT")]
    start: Option<String>,
    #[serde(rename = "stressValuesArray")]
    values: Option<Vec<Vec<Value>>>,
    body_battery_values_array: Option<Vec<Vec<Value>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Night {
    #[serde(rename = "dailySleepDTO")]
    daily: Option<SleepDto>,
    sleep_levels: Option<Vec<SleepLevel>>,
    sleep_movement: Option<Vec<Movement>>,
    sleep_restless_moments: Option<Vec<Moment>>,
    #[serde(rename = "wellnessEpochSPO2DataDTOList")]
    spo2: Option<Vec<Spo2Epoch>>,
    body_battery_change: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Movement {
    #[serde(rename = "startGMT")]
    start: String,
    activity_level: Option<f64>,
}

#[derive(Deserialize)]
struct Moment {
    #[serde(rename = "startGMT")]
    start: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spo2Epoch {
    epoch_timestamp: String,
    spo2_reading: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SleepDto {
    #[serde(rename = "sleepStartTimestampGMT")]
    start_gmt: Option<i64>,
    #[serde(rename = "sleepStartTimestampLocal")]
    start_local: Option<i64>,
    #[serde(rename = "sleepEndTimestampLocal")]
    end_local: Option<i64>,
    deep_sleep_seconds: Option<f64>,
    light_sleep_seconds: Option<f64>,
    rem_sleep_seconds: Option<f64>,
    sleep_scores: Option<SleepScores>,
    awake_count: Option<f64>,
    #[serde(rename = "averageSpO2Value")]
    spo2_avg: Option<f64>,
    #[serde(rename = "lowestSpO2Value")]
    spo2_low: Option<f64>,
    average_respiration_value: Option<f64>,
    avg_sleep_stress: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SleepScores {
    overall: Option<Score>,
    deep_percentage: Option<Score>,
    light_percentage: Option<Score>,
    rem_percentage: Option<Score>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Score {
    value: Option<f64>,
    optimal_start: Option<f64>,
    optimal_end: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SleepLevel {
    #[serde(rename = "endGMT")]
    end: String,
    activity_level: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HrvData {
    hrv_summary: Option<HrvSummary>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HrvSummary {
    last_night_avg: Option<f64>,
    baseline: Option<HrvBaseline>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HrvBaseline {
    balanced_low: Option<f64>,
    balanced_upper: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActivityItem {
    activity_id: u64,
    activity_name: Option<String>,
    start_time_local: String,
    activity_type: Option<ActivityType>,
    duration: f64,
    distance: Option<f64>,
    #[serde(rename = "averageHR")]
    average_hr: Option<f64>,
    #[serde(rename = "maxHR")]
    max_hr: Option<f64>,
    elevation_gain: Option<f64>,
    activity_training_load: Option<f64>,
    v_o2_max_value: Option<f64>,
    aerobic_training_effect: Option<f64>,
    anaerobic_training_effect: Option<f64>,
    average_running_cadence_in_steps_per_minute: Option<f64>,
    avg_stride_length: Option<f64>,
    calories: Option<f64>,
    min_temperature: Option<f64>,
    max_temperature: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZoneDto {
    secs_in_zone: Option<f64>,
    zone_low_boundary: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Laps {
    #[serde(rename = "lapDTOs")]
    lap_dtos: Option<Vec<LapDto>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LapDto {
    duration: Option<f64>,
    distance: Option<f64>,
    #[serde(rename = "averageHR")]
    average_hr: Option<f64>,
    average_run_cadence: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActivityType {
    type_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Details {
    metric_descriptors: Option<Vec<Descriptor>>,
    activity_detail_metrics: Option<Vec<DetailSample>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Descriptor {
    metrics_index: usize,
    key: String,
}

#[derive(Deserialize)]
struct DetailSample {
    metrics: Vec<Option<f64>>,
}

// ---------------------------------------------------------------------------------------------
// Reading data/raw/.

/// Fills a day from one file of a kind.
type Fill = fn(&mut Day, Date, &Path) -> Result<(), String>;

/// The folders of per-day answers and what each fills in.
const DAY_KINDS: [(&str, Fill); 8] = [
    ("summary", |day, _, p| parsed(p, |v: Summary| summary(day, &v))),
    ("hr", |day, _, p| parsed(p, |v: HeartRates| heart_rates(day, &v))),
    ("stress", |day, _, p| parsed(p, |v: Stress| stress(day, &v))),
    ("sleep", |day, date, p| parsed(p, |v: Night| sleep(date, &v).map(|s| day.sleep = s))),
    ("hrv", |day, _, p| parsed(p, |v: HrvData| hrv(&v).map(|h| day.hrv = h))),
    ("training", |day, _, p| parsed(p, |v: TrainingStatus| training(&v).map(|t| day.training = t))),
    ("respiration", |day, _, p| {
        parsed(p, |v: Respiration| {
            day.breathing = slots(v.start.as_deref(), v.respiration_values_array.as_deref(), 1, Fold::Mean, "respirationValuesArray")?;
            Ok(())
        })
    }),
    ("steps", |day, _, p| parsed(p, |v: Vec<StepBucket>| step_rate(&v).map(|r| day.step_rate = r))),
];

/// `f` of the answer in `path`; the default when the file is missing or holds `null`. Errors name the file.
fn parsed<T: DeserializeOwned, U: Default>(path: &Path, f: impl FnOnce(T) -> Result<U, String>) -> Result<U, String> {
    if !path.is_file() {
        return Ok(U::default());
    }
    read(path)?.map_or(Ok(U::default()), f).map_err(|e| format!("{}: {e}", path.display()))
}

fn build(raw: &Path) -> Result<Data, String> {
    if !raw.is_dir() {
        return Err(format!("{}: not a directory; run `uv run sync.py` first", raw.display()));
    }
    let mut days: BTreeMap<Date, Day> = BTreeMap::new();
    for (kind, fill) in DAY_KINDS {
        for path in json_files(&raw.join(kind))? {
            let date = path
                .file_stem()
                .and_then(|s| Date::parse(s.to_str()?))
                .ok_or_else(|| format!("{}: name is not YYYY-MM-DD.json", path.display()))?;
            fill(days.entry(date).or_default(), date, &path)?;
        }
    }

    let mut fields = Fields::default();
    for path in json_files(&raw.join("summary"))? {
        if let (Some(v), Some(day)) = (read::<Value>(&path)?, date_of(&path).and_then(|d| days.get_mut(&d))) {
            day.extra = fields.take("", &v);
        }
    }
    for path in json_files(&raw.join("sleep"))? {
        if let (Some(v), Some(day)) = (read::<Value>(&path)?, date_of(&path).and_then(|d| days.get_mut(&d))) {
            day.extra.extend(fields.sleep(&v));
        }
    }

    let mut activities = Vec::new();
    for path in json_files(&raw.join("activities"))? {
        let Some(raw_item) = read::<Value>(&path)? else {
            continue;
        };
        let extra = fields.take("", &raw_item);
        let item: ActivityItem = serde_json::from_value(raw_item).map_err(|e| format!("{}: {e}", path.display()))?;
        let at = |kind: &str| raw.join(kind).join(format!("{}.json", item.activity_id));
        let track = parsed(&at("details"), |d: Details| track(&d))?;
        let zones = parsed(&at("zones"), |z: Vec<ZoneDto>| zones(&z))?;
        let laps = parsed(&at("laps"), |l: Laps| laps(&l))?;
        let mut a = activity(item, track, zones, laps).map_err(|e| format!("{}: {e}", path.display()))?;
        a.extra = extra;
        activities.push(a);
    }
    activities.sort_by_key(|a| (a.date, a.start));

    // Range: dates that carry at least one fact, so a year of empty backfill does not count.
    let dates = days.iter().filter(|(_, d)| has_facts(d)).map(|(&k, _)| k).chain(activities.iter().map(|a| a.date));
    let (first, last) = dates
        .fold(None, |r: Option<(Date, Date)>, d| Some(r.map_or((d, d), |(a, b)| (a.min(d), b.max(d)))))
        .map_or((None, Date(0)), |(a, b)| (Some(a), b));
    let days = first.map_or_else(Vec::new, |f| (f.0..=last.0).map(|d| days.remove(&Date(d)).unwrap_or_default()).collect());
    Ok(Data { first, days, activities, fields: fields.list })
}

fn date_of(path: &Path) -> Option<Date> {
    Date::parse(path.file_stem()?.to_str()?)
}

/// The numbers Garmin sends beyond the ones kosu models, each name stored once.
#[derive(Default)]
struct Fields {
    index: BTreeMap<String, u16>,
    list: Vec<Field>,
}

impl Fields {
    /// The numbers at the top level of `v`, leaving out IDs, versions, timestamps and positions.
    fn take(&mut self, prefix: &str, v: &Value) -> Vec<Extra> {
        let Some(map) = v.as_object() else { return Vec::new() };
        map.iter().filter(|(k, _)| kept(k)).filter_map(|(k, x)| self.take_one(&format!("{prefix}{}", words(k)), unit_of(k), x)).collect()
    }

    /// The numbers of a sleep answer: its top level, its `dailySleepDTO`, and each sub-score.
    fn sleep(&mut self, v: &Value) -> Vec<Extra> {
        let dto = v.get("dailySleepDTO").unwrap_or(&Value::Null);
        let mut out = self.take("Sleep: ", v);
        out.extend(self.take("Sleep: ", dto));
        for (name, score) in dto.get("sleepScores").and_then(Value::as_object).into_iter().flatten() {
            out.extend(self.take_one(&format!("Sleep score: {}", words(name)), unit_of(name), score.get("value").unwrap_or(&Value::Null)));
        }
        out
    }

    fn take_one(&mut self, name: &str, unit: Unit, v: &Value) -> Option<Extra> {
        let n = v.as_f64().filter(|n| n.is_finite())?;
        let next = u16::try_from(self.list.len()).ok()?;
        let i = *self.index.entry(name.to_owned()).or_insert_with(|| next);
        if i == next {
            self.list.push(Field { name: name.to_owned(), unit });
        }
        Some((i, f32_from(n)))
    }
}

/// Whether a Garmin key is a measurement, not an ID, a version, a timestamp or a position.
fn kept(key: &str) -> bool {
    let k = key.to_lowercase();
    !(k.ends_with("id") || k.ends_with("pk") || ["version", "timestamp", "latitude", "longitude"].iter().any(|w| k.contains(w)))
}

/// `averageSpO2HRSleep` as `Average SpO2 HR sleep`: words split at case changes, acronyms kept.
fn words(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    let mut out: Vec<String> = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).and_then(|j| chars.get(j)).copied();
        let next = chars.get(i + 1).copied();
        let lower = |c: Option<char>| c.is_some_and(char::is_lowercase);
        let starts = c == '_'
            || (c.is_uppercase()
                && (lower(prev) || prev.is_some_and(|p| p.is_ascii_digit()) || (lower(next) && prev.is_some_and(char::is_uppercase))));
        if starts || out.is_empty() {
            out.push(String::new());
        }
        if let (Some(w), true) = (out.last_mut(), c != '_') {
            w.push(c);
        }
    }
    let words: Vec<String> = out
        .into_iter()
        .filter(|w| !w.is_empty())
        .map(|w| if w.len() > 1 && w.chars().all(|c| c.is_uppercase() || c.is_ascii_digit()) { w } else { w.to_lowercase() })
        .collect();
    let text = words.join(" ");
    let text = [("sp O2", "SpO2"), ("sp o2", "SpO2"), ("spo2", "SpO2"), ("bmr", "BMR")].iter().fold(text, |t, (a, b)| t.replace(a, b));
    let text = text.split(' ').map(|w| if w == "rem" { "REM" } else { w }).collect::<Vec<_>>().join(" ");
    let mut c = text.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The unit a Garmin key's name implies.
fn unit_of(key: &str) -> Unit {
    let k = key.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| k.contains(w));
    if has(&["milliseconds"]) {
        Unit::Millis
    } else if has(&["seconds", "duration", "split", "timeinzone"]) {
        Unit::Seconds
    } else if has(&["heartrate"]) || key.contains("HR") {
        Unit::Bpm
    } else if has(&["percent", "spo2"]) {
        Unit::Percent
    } else if has(&["calories"]) {
        Unit::Kcal
    } else if has(&["speed"]) {
        Unit::MetersPerSecond
    } else if has(&["stridelength"]) {
        Unit::Centimeters
    } else if has(&["meters", "distance", "elevation", "altitude"]) {
        Unit::Meters
    } else {
        Unit::Count
    }
}

fn has_facts(d: &Day) -> bool {
    d.sleep.is_some()
        || d.hrv.is_some()
        || d.resting_hr.is_some()
        || d.steps.is_some()
        || !d.hr.is_empty()
        || !d.stress.is_empty()
        || !d.battery.is_empty()
        || d.totals.is_some()
        || d.training.is_some()
        || !d.breathing.is_empty()
        || !d.step_rate.is_empty()
}

fn json_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.extension().is_some_and(|x| x == "json") {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// `None` when the file holds `null`: Garmin had nothing for it.
fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

// ---------------------------------------------------------------------------------------------
// One file into the model.

fn summary(day: &mut Day, s: &Summary) -> Result<(), String> {
    day.resting_hr = opt_int(s.resting_heart_rate, "restingHeartRate")?;
    day.steps = opt_int(s.total_steps, "totalSteps")?;
    let minutes = |secs: Option<f64>, what| opt_int::<u16>(secs.map(|s| s / 60.0), what);
    let stress = [
        minutes(s.rest_stress_duration, "restStressDuration")?,
        minutes(s.low_stress_duration, "lowStressDuration")?,
        minutes(s.medium_stress_duration, "mediumStressDuration")?,
        minutes(s.high_stress_duration, "highStressDuration")?,
    ];
    day.totals = Some(Totals {
        step_goal: opt_int(s.daily_step_goal, "dailyStepGoal")?,
        floors: opt_int(s.floors_ascended, "floorsAscended")?,
        total_kcal: opt_int(s.total_kilocalories, "totalKilocalories")?,
        resting_kcal: opt_int(s.bmr_kilocalories, "bmrKilocalories")?,
        active_kcal: opt_int(s.active_kilocalories, "activeKilocalories")?,
        moderate_min: opt_int(s.moderate_intensity_minutes, "moderateIntensityMinutes")?,
        vigorous_min: opt_int(s.vigorous_intensity_minutes, "vigorousIntensityMinutes")?,
        stress_min: match stress {
            [Some(a), Some(b), Some(c), Some(d)] => Some([a, b, c, d]),
            _ => None,
        },
        battery_charged: opt_int(s.body_battery_charged_value, "bodyBatteryChargedValue")?,
        battery_drained: opt_int(s.body_battery_drained_value, "bodyBatteryDrainedValue")?,
        breathing_awake: s.avg_waking_respiration_value.filter(|v| *v > 0.0).map(f32_from),
    });
    Ok(())
}

/// Garmin's 15-minute step counts from local midnight (the first bucket) as steps per minute in
/// each five-minute slot.
fn step_rate(buckets: &[StepBucket]) -> Result<Vec<u8>, String> {
    let Some(first) = buckets.first() else { return Ok(Vec::new()) };
    let midnight = epoch_ms(&first.start).ok_or_else(|| format!("startGMT {:?} is not a date-time", first.start))?;
    let rows = buckets.iter().filter_map(|b| Some(((epoch_ms(&b.start)? - midnight).div_euclid(SLOT_MS), b.steps? / 15.0)));
    // A bucket covers three slots.
    fold(SLOTS, rows.flat_map(|(slot, rate)| (slot..slot + 3).map(move |k| (k, rate))), Fold::Mean, "steps")
}

fn training(t: &TrainingStatus) -> Result<Option<Training>, String> {
    let status = primary(t.status.as_ref().and_then(|s| s.latest_training_status_data.as_ref()), |s| s.primary_training_device);
    let balance = primary(t.balance.as_ref().and_then(|b| b.by_device.as_ref()), |b| b.primary_training_device);
    let vo2max = t.vo2max.as_ref().and_then(|v| v.generic.as_ref()?.precise).map(f32_from);
    if status.is_none() && balance.is_none() && vo2max.is_none() {
        return Ok(None);
    }
    let pair = |lo: Option<f64>, hi: Option<f64>, what| -> Result<Option<(u16, u16)>, String> {
        Ok(match (lo, hi) {
            (Some(lo), Some(hi)) => Some((int(lo, what)?, int(hi, what)?)),
            _ => None,
        })
    };
    let focus = balance
        .map(|b| -> Result<Option<[Focus; 3]>, String> {
            let one = |load: Option<f64>, lo, hi, what| -> Result<Option<Focus>, String> {
                Ok(match (load, pair(lo, hi, what)?) {
                    (Some(load), Some(target)) => Some(Focus { load: int(load, what)?, target }),
                    _ => None,
                })
            };
            let low = one(
                b.monthly_load_aerobic_low,
                b.monthly_load_aerobic_low_target_min,
                b.monthly_load_aerobic_low_target_max,
                "monthlyLoadAerobicLow",
            )?;
            let high = one(
                b.monthly_load_aerobic_high,
                b.monthly_load_aerobic_high_target_min,
                b.monthly_load_aerobic_high_target_max,
                "monthlyLoadAerobicHigh",
            )?;
            let anaerobic = one(
                b.monthly_load_anaerobic,
                b.monthly_load_anaerobic_target_min,
                b.monthly_load_anaerobic_target_max,
                "monthlyLoadAnaerobic",
            )?;
            Ok(low.zip(high).zip(anaerobic).map(|((a, b), c)| [a, b, c]))
        })
        .transpose()?
        .flatten();
    Ok(Some(Training {
        status: status.and_then(|s| {
            if s.training_paused == Some(true) { Some(Status::Paused) } else { status_of(s.training_status_feedback_phrase.as_deref()?) }
        }),
        load: status.and_then(|s| s.weekly_training_load).map(|v| int(v, "weeklyTrainingLoad")).transpose()?,
        optimal: status.map_or(Ok(None), |s| pair(s.load_tunnel_min, s.load_tunnel_max, "loadTunnel"))?,
        focus,
        vo2max,
    }))
}

/// Garmin keys these by device: the primary training device's entry, else any.
fn primary<T>(by_device: Option<&BTreeMap<String, T>>, flag: impl Fn(&T) -> Option<bool>) -> Option<&T> {
    by_device?.values().max_by_key(|v| flag(v) == Some(true))
}

/// Garmin's feedback phrase starts with the status: `PRODUCTIVE_2`, `NO_STATUS_AER_LOW_SHORT`.
fn status_of(phrase: &str) -> Option<Status> {
    let table = [
        ("NO_STATUS", Status::NotEnoughData),
        ("DETRAINING", Status::Detraining),
        ("RECOVERY", Status::Recovery),
        ("MAINTAINING", Status::Maintaining),
        ("PRODUCTIVE", Status::Productive),
        ("PEAKING", Status::Peaking),
        ("OVERREACHING", Status::Overreaching),
        ("UNPRODUCTIVE", Status::Unproductive),
        ("STRAINED", Status::Strained),
    ];
    table.into_iter().find(|(prefix, _)| phrase.starts_with(prefix)).map(|(_, s)| s)
}

fn heart_rates(day: &mut Day, h: &HeartRates) -> Result<(), String> {
    day.hr = slots(h.start.as_deref(), h.heart_rate_values.as_deref(), 1, Fold::Mean, "heartRateValues")?;
    Ok(())
}

fn stress(day: &mut Day, s: &Stress) -> Result<(), String> {
    day.stress = slots(s.start.as_deref(), s.values.as_deref(), 1, Fold::Mean, "stressValuesArray")?;
    day.battery = slots(s.start.as_deref(), s.body_battery_values_array.as_deref(), 2, Fold::Last, "bodyBatteryValuesArray")?;
    Ok(())
}

#[derive(Clone, Copy)]
enum Fold {
    Mean,
    Last,
}

/// Rows of `[epoch ms, ..., value at column, ...]` into [`SLOTS`] five-minute slots from local
/// midnight (`start`, Garmin's `startTimestampGMT`). A null or negative value is no reading.
fn slots(start: Option<&str>, rows: Option<&[Vec<Value>]>, column: usize, fold_by: Fold, what: &str) -> Result<Vec<u8>, String> {
    let rows = rows.unwrap_or_default();
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let start = start.ok_or_else(|| format!("{what} without startTimestampGMT"))?;
    let midnight = epoch_ms(start).ok_or_else(|| format!("startTimestampGMT {start:?} is not a date-time"))?;
    let mut readings = Vec::with_capacity(rows.len());
    for row in rows {
        let t = row.first().and_then(Value::as_i64).ok_or_else(|| format!("{what}: row {row:?} has no epoch ms first"))?;
        readings.extend(row.get(column).and_then(Value::as_f64).map(|v| ((t - midnight).div_euclid(SLOT_MS), v)));
    }
    fold(SLOTS, readings.into_iter(), fold_by, what)
}

/// `(slot, value)` readings into `n` slots; a negative value is no reading, as is a slot outside
/// `0..n`. Values cap at 254 so none reads as [`GAP`]. Empty when no slot has a reading.
fn fold(n: usize, readings: impl Iterator<Item = (i64, f64)>, by: Fold, what: &str) -> Result<Vec<u8>, String> {
    let mut acc = vec![(0.0_f64, 0_u32); n];
    for (slot, v) in readings.filter(|&(_, v)| v >= 0.0) {
        let Some(cell) = usize::try_from(slot).ok().and_then(|i| acc.get_mut(i)) else {
            continue;
        };
        *cell = match by {
            Fold::Mean => (cell.0 + v, cell.1 + 1),
            Fold::Last => (v, 1),
        };
    }
    if acc.iter().all(|&(_, n)| n == 0) {
        return Ok(Vec::new());
    }
    acc.iter().map(|&(sum, n)| if n == 0 { Ok(GAP) } else { int((sum / f64::from(n)).min(254.0), what) }).collect()
}

fn sleep(date: Date, s: &Night) -> Result<Option<Sleep>, String> {
    let Some(d) = &s.daily else { return Ok(None) };
    let (Some(start), Some(end)) = (d.start_local, d.end_local) else {
        return Ok(None);
    };
    // The *Local stamps are wall-clock time written as if it were UTC, so no zone is needed.
    let midnight = i64::from(date.0) * DAY_MS;
    let minute = |ms: i64, what| {
        i16::try_from((ms - midnight).div_euclid(60_000)).map_err(|e| format!("{what} {ms} is far from {} ({e})", ymd(date)))
    };
    let minutes = |secs: Option<f64>, what| int::<u16>(secs.unwrap_or(0.0) / 60.0, what);
    let stages = match (d.start_gmt, s.sleep_levels.as_deref()) {
        (Some(start_gmt), Some(levels)) => stages(start, start - start_gmt, levels)?,
        _ => Vec::new(),
    };
    let (start_min, end_min) = (minute(start, "sleepStartTimestampLocal")?, minute(end, "sleepEndTimestampLocal")?);
    // The night's own series sit on the day's five-minute grid from the slot holding the start.
    // Their stamps are GMT; `offset` moves them to the wall clock the grid uses.
    let offset = d.start_gmt.map_or(0, |g| start - g);
    let first = i64::from(start_min.div_euclid(5));
    let n = usize::try_from(i64::from(end_min).div_euclid(5) - first + 1).unwrap_or(0);
    let slot = |gmt_ms: i64| (gmt_ms + offset - midnight).div_euclid(SLOT_MS) - first;
    let night = |rows: Vec<(i64, f64)>, what| fold(n, rows.into_iter(), Fold::Mean, what);
    let spo2 = s.spo2.iter().flatten().filter_map(|e| Some((slot(epoch_ms(&e.epoch_timestamp)?), e.spo2_reading?))).collect();
    let movement = s.sleep_movement.iter().flatten().filter_map(|m| Some((slot(epoch_ms(&m.start)?), m.activity_level? * 40.0))).collect();
    let restless = s
        .sleep_restless_moments
        .iter()
        .flatten()
        .filter_map(|m| u16::try_from((m.start + offset - start).div_euclid(60_000)).ok())
        .collect();
    let scores = d.sleep_scores.as_ref();
    let target = |part: Option<&Score>, what| -> Result<Option<(u8, u8)>, String> {
        match part.map(|p| (p.optimal_start, p.optimal_end)) {
            Some((Some(lo), Some(hi))) => Ok(Some((int(lo, what)?, int(hi, what)?))),
            _ => Ok(None),
        }
    };
    let targets = [
        target(scores.and_then(|s| s.deep_percentage.as_ref()), "deepPercentage")?,
        target(scores.and_then(|s| s.light_percentage.as_ref()), "lightPercentage")?,
        target(scores.and_then(|s| s.rem_percentage.as_ref()), "remPercentage")?,
    ];
    Ok(Some(Sleep {
        start: start_min,
        end: end_min,
        deep: minutes(d.deep_sleep_seconds, "deepSleepSeconds")?,
        light: minutes(d.light_sleep_seconds, "lightSleepSeconds")?,
        rem: minutes(d.rem_sleep_seconds, "remSleepSeconds")?,
        stages,
        score: opt_int(scores.and_then(|s| s.overall.as_ref()?.value), "sleepScores.overall.value")?,
        battery_gain: opt_int(s.body_battery_change, "bodyBatteryChange")?,
        awake_count: opt_int(d.awake_count, "awakeCount")?,
        spo2: opt_int(d.spo2_avg, "averageSpO2Value")?.zip(opt_int(d.spo2_low, "lowestSpO2Value")?),
        breathing: d.average_respiration_value.filter(|v| *v > 0.0).map(f32_from),
        stress: opt_int(d.avg_sleep_stress.filter(|v| *v >= 0.0), "avgSleepStress")?,
        targets: match targets {
            [Some(a), Some(b), Some(c)] => Some([a, b, c]),
            _ => None,
        },
        spo2_slots: night(spo2, "spo2Reading")?,
        movement: night(movement, "sleepMovement")?,
        restless,
    }))
}

/// `sleepLevels` as back-to-back runs from the sleep start. Each level's end is placed on the
/// minute grid from `start_local`, so rounding does not drift. A level Garmin did not label -1..=3
/// drops the whole timeline rather than guess.
fn stages(start_local: i64, offset: i64, levels: &[SleepLevel]) -> Result<Vec<Stage>, String> {
    let mut out: Vec<Stage> = Vec::new();
    let mut at = 0_i64;
    for level in levels {
        let kind = match level.activity_level.map(f64::round) {
            Some(0.0) => StageKind::Deep,
            Some(1.0) => StageKind::Light,
            Some(2.0) => StageKind::Rem,
            Some(3.0) => StageKind::Awake,
            Some(-1.0) => StageKind::Unmeasured,
            _ => return Ok(Vec::new()),
        };
        let end = epoch_ms(&level.end).ok_or_else(|| format!("sleepLevels endGMT {:?} is not a date-time", level.end))?;
        let end_min = (end + offset - start_local + 30_000).div_euclid(60_000);
        let min = u16::try_from((end_min - at).max(0))
            .map_err(|e| format!("sleepLevels endGMT {:?} is days after the start ({e})", level.end))?;
        at = at.max(end_min);
        match out.last_mut() {
            _ if min == 0 => {}
            Some(last) if last.kind == kind => last.min = last.min.saturating_add(min),
            _ => out.push(Stage { kind, min }),
        }
    }
    Ok(out)
}

fn hrv(h: &HrvData) -> Result<Option<Hrv>, String> {
    let Some(s) = &h.hrv_summary else {
        return Ok(None);
    };
    let Some(night) = s.last_night_avg else {
        return Ok(None);
    };
    let baseline = match s.baseline.as_ref().map(|b| (b.balanced_low, b.balanced_upper)) {
        Some((Some(lo), Some(hi))) => Some((int(lo, "balancedLow")?, int(hi, "balancedUpper")?)),
        _ => None,
    };
    Ok(Some(Hrv { night: int(night, "lastNightAvg")?, baseline }))
}

fn zones(z: &[ZoneDto]) -> Result<Vec<Zone>, String> {
    z.iter()
        .map(|z| {
            Ok(Zone {
                from: int(z.zone_low_boundary.unwrap_or(0.0), "zoneLowBoundary")?,
                secs: int(z.secs_in_zone.unwrap_or(0.0), "secsInZone")?,
            })
        })
        .collect()
}

fn laps(l: &Laps) -> Result<Vec<Lap>, String> {
    l.lap_dtos
        .iter()
        .flatten()
        .map(|l| {
            Ok(Lap {
                secs: int(l.duration.unwrap_or(0.0), "lap duration")?,
                meters: opt_int(l.distance, "lap distance")?,
                avg_hr: opt_int(l.average_hr, "lap averageHR")?,
                cadence: opt_int(l.average_run_cadence, "lap averageRunCadence")?,
            })
        })
        .collect()
}

fn activity(a: ActivityItem, track: Option<Track>, zones: Vec<Zone>, laps: Vec<Lap>) -> Result<Activity, String> {
    let date = Date::parse(&a.start_time_local).ok_or_else(|| format!("startTimeLocal {:?} is not a date", a.start_time_local))?;
    let ms = epoch_ms(&a.start_time_local).ok_or_else(|| format!("startTimeLocal {:?} is not a date-time", a.start_time_local))?;
    Ok(Activity {
        extra: Vec::new(),
        id: a.activity_id,
        date,
        start: u16::try_from(ms.rem_euclid(DAY_MS) / 60_000).unwrap_or(0), // 0..1440 by construction
        sport: sport(a.activity_type.as_ref().and_then(|t| t.type_key.as_deref()).unwrap_or("")),
        name: a.activity_name.unwrap_or_default(),
        secs: int(a.duration, "duration")?,
        meters: opt_int(a.distance, "distance")?,
        avg_hr: opt_int(a.average_hr, "averageHR")?,
        max_hr: opt_int(a.max_hr, "maxHR")?,
        ascent: opt_int(a.elevation_gain, "elevationGain")?,
        load: a.activity_training_load.map(f32_from),
        vo2max: a.v_o2_max_value.map(f32_from),
        effect: a.aerobic_training_effect.map(|ae| (f32_from(ae), f32_from(a.anaerobic_training_effect.unwrap_or(0.0)))),
        cadence: opt_int(a.average_running_cadence_in_steps_per_minute, "averageRunningCadenceInStepsPerMinute")?,
        stride_cm: opt_int(a.avg_stride_length, "avgStrideLength")?,
        kcal: opt_int(a.calories, "calories")?,
        temperature: opt_int(a.min_temperature, "minTemperature")?.zip(opt_int(a.max_temperature, "maxTemperature")?),
        zones,
        laps,
        track,
    })
}

fn sport(type_key: &str) -> Sport {
    let k = type_key.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| k.contains(w));
    if has(&["run"]) {
        Sport::Run
    } else if has(&["cycling", "biking", "ride"]) && !has(&["motor"]) {
        Sport::Ride
    } else if has(&["swim"]) {
        Sport::Swim
    } else if has(&["walk", "hik"]) {
        Sport::Walk
    } else if has(&["strength"]) {
        Sport::Strength
    } else {
        Sport::Other
    }
}

/// Activity details onto a grid of at most [`TRACK_MAX`] samples. Each grid cell is the mean of
/// the readings inside it; a cell with none repeats the one before. `None` without a time channel.
fn track(d: &Details) -> Result<Option<Track>, String> {
    let column = |key: &str| d.metric_descriptors.as_deref()?.iter().find(|m| m.key == key).map(|m| m.metrics_index);
    let samples = d.activity_detail_metrics.as_deref().unwrap_or_default();
    let get = |s: &DetailSample, c: Option<usize>| c.and_then(|c| s.metrics.get(c).copied().flatten());
    let times: Vec<Option<f64>> = if let Some(c) = column("sumDuration") {
        samples.iter().map(|s| get(s, Some(c))).collect()
    } else if let Some(c) = column("directTimestamp") {
        let first = samples.iter().find_map(|s| get(s, Some(c)));
        samples.iter().map(|s| Some((get(s, Some(c))? - first?) / 1000.0)).collect()
    } else {
        return Ok(None);
    };
    let Some(span) = times.iter().flatten().copied().reduce(f64::max) else {
        return Ok(None);
    };
    let span: usize = int(span.max(0.0).floor(), "track duration")?;
    let step = span / TRACK_MAX + 1;
    let len = span / step + 1;
    let channel = |key: &str, scale: f64| -> Vec<f64> {
        let c = column(key);
        let mut acc = vec![(0.0, 0_u32); len];
        for (s, t) in samples.iter().zip(&times) {
            let (Some(t), Some(v)) = (*t, get(s, c)) else {
                continue;
            };
            let Ok(t) = int::<usize>(t.floor(), "time") else {
                continue;
            };
            if let Some(cell) = acc.get_mut(t / step) {
                *cell = (cell.0 + v * scale, cell.1 + 1);
            }
        }
        let Some(first) = acc.iter().find(|c| c.1 > 0).map(|c| c.0 / f64::from(c.1)) else {
            return Vec::new();
        };
        let mut prev = first;
        acc.iter()
            .map(|&(sum, n)| {
                if n > 0 {
                    prev = sum / f64::from(n);
                }
                prev
            })
            .collect()
    };
    let (lat, lon) = (channel("directLatitude", 1.0), channel("directLongitude", 1.0));
    #[expect(clippy::cast_possible_truncation, reason = "f32 keeps degrees to about a metre")]
    let route = if lat.len() == lon.len() { lat.iter().zip(&lon).map(|(&a, &o)| [a as f32, o as f32]).collect() } else { Vec::new() };
    Ok(Some(Track {
        route,
        hr: ints(channel("directHeartRate", 1.0), "directHeartRate")?,
        speed: ints(channel("directSpeed", 100.0), "directSpeed")?,
        elevation: ints(channel("directElevation", 1.0), "directElevation")?,
        cadence: ints(channel("directDoubleCadence", 1.0), "directDoubleCadence")?,
    }))
}

// ---------------------------------------------------------------------------------------------
// Numbers and times.

/// Round to the nearest integer of type `T`, or say which field did not fit.
fn int<T: TryFrom<i64>>(x: f64, what: &str) -> Result<T, String> {
    let r = x.round();
    if !r.is_finite() || r.abs() >= 9.0e15 {
        return Err(format!("{what} {x} is not a number in range"));
    }
    #[expect(clippy::cast_possible_truncation, reason = "finite and well inside i64")]
    let i = r as i64;
    T::try_from(i).map_err(|_overflow| format!("{what} {x} is out of range"))
}

fn opt_int<T: TryFrom<i64>>(x: Option<f64>, what: &str) -> Result<Option<T>, String> {
    x.map(|x| int(x, what)).transpose()
}

fn ints<T: TryFrom<i64>>(xs: Vec<f64>, what: &str) -> Result<Vec<T>, String> {
    xs.into_iter().map(|x| int(x, what)).collect()
}

#[expect(clippy::cast_possible_truncation, reason = "f32 is precise enough for loads and VO2max")]
fn f32_from(x: f64) -> f32 {
    x as f32
}

/// `YYYY-MM-DD?HH:MM:SS...` read as UTC, to epoch ms. Fractions and any zone suffix are ignored.
fn epoch_ms(s: &str) -> Option<i64> {
    let date = Date::parse(s)?;
    let field = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (h, m, sec) = (field(11..13)?, field(14..16)?, field(17..19)?);
    ((0..24).contains(&h) && (0..60).contains(&m) && (0..61).contains(&sec))
        .then(|| i64::from(date.0) * DAY_MS + ((h * 60 + m) * 60 + sec) * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
    }

    fn fixture<T: DeserializeOwned>(name: &str) -> T {
        read(&fixtures().join(name)).unwrap().unwrap()
    }

    fn date(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    /// Slots that hold a reading, as (slot, value).
    fn readings(v: &[u8]) -> Vec<(usize, u8)> {
        v.iter().enumerate().filter(|&(_, &x)| x != GAP).map(|(i, &x)| (i, x)).collect()
    }

    #[test]
    fn stress_slots_are_local_time_and_negative_levels_are_gaps() {
        let mut day = Day::default();
        stress(&mut day, &fixture("stress-2025-12-18.json")).unwrap();
        assert_eq!(day.stress.len(), SLOTS);
        // 00:36 and 00:39 local are both -1, 00:57 is -1, 19:15..19:39 are -2/-1.
        // 00:50 + 00:54 average to 31; 01:00 + 01:03 are 25 and 16, 20.5 rounds to 21.
        // 23:54 and 23:57 local are 05:54 and 05:57 UTC the next day, still this day's last slots.
        assert_eq!(readings(&day.stress), [(8, 25), (9, 25), (10, 31), (12, 21), (13, 16), (286, 25), (287, 32)]);
        assert_eq!(day.battery.len(), SLOTS);
        assert_eq!(day.battery[0], GAP);
        assert_eq!(day.battery[7], 28, "last reading in the slot, the null before it is skipped");
        assert_eq!(day.battery[11], 26, "battery has a reading where stress had none");
        assert_eq!(day.battery[231], 33, "34 then 33 in one slot: the last, not the mean");
        assert_eq!(&day.battery[234..236], [31, 31]);
        assert_eq!(&day.battery[286..], [18, 18]);
    }

    #[test]
    fn heart_rate_slots_average_and_skip_nulls() {
        let mut day = Day::default();
        heart_rates(&mut day, &fixture("hr-2026-01-07.json")).unwrap();
        assert_eq!(day.hr.len(), SLOTS);
        // 63,62,60 -> 61.7; 57,62 -> 59.5; 70 and a null -> 70; 07:12 after a 14 minute hole.
        assert_eq!(readings(&day.hr), [(0, 62), (1, 60), (2, 61), (86, 73), (87, 70), (90, 83), (287, 54)]);
    }

    #[test]
    fn all_gap_series_is_empty() {
        let h: HeartRates = serde_json::from_str(
            r#"{"startTimestampGMT": "2026-01-07T06:00:00.0", "heartRateValues": [[1767765600000, null], [1767765720000, null]]}"#,
        )
        .unwrap();
        let mut day = Day::default();
        heart_rates(&mut day, &h).unwrap();
        assert_eq!(day.hr, Vec::<u8>::new());
        // Readings outside the day are dropped, not wrapped into it.
        let h: HeartRates = serde_json::from_str(
            r#"{"startTimestampGMT": "2026-01-07T06:00:00.000Z", "heartRateValues": [[1767765599000, 70], [1767852000000, 71]]}"#,
        )
        .unwrap();
        heart_rates(&mut day, &h).unwrap();
        assert_eq!(day.hr, Vec::<u8>::new());
    }

    #[test]
    fn night_series_sit_on_the_day_grid_from_the_sleep_start() {
        // Invented night. Asleep 00:22 to 07:43 local (23:22 GMT, +1 h), so the grid starts at slot 4
        // (00:20) and runs to slot 92 (07:40): 89 slots.
        let s = sleep(date("2025-03-04"), &fixture("sleep-night-series.json")).unwrap().unwrap();
        assert_eq!((s.start, s.end, s.first_slot()), (22, 463, 4));
        assert_eq!((s.spo2_slots.len(), s.movement.len()), (89, 89));
        // SpO2 96, 97, 96 in the first slot average to 96; 93 and 95 to 94. Movement at 00:17 and 00:18
        // local is a slot before the start and is dropped; the rest is Garmin's level times 40.
        assert_eq!(readings(&s.spo2_slots), [(0, 96), (1, 94)]);
        assert_eq!(readings(&s.movement), [(0, 20), (1, 5)]);
        // 23:41 and 23:44 GMT are 19 and 22 minutes after 00:22 local.
        assert_eq!(s.restless, [19, 22]);
        assert_eq!((s.battery_gain, s.awake_count, s.spo2, s.stress), (Some(61), Some(2), Some((95, 90)), Some(18)));
        assert_eq!(s.breathing, Some(13.5));
        assert_eq!(s.targets, Some([(16, 33), (30, 64), (21, 31)]));
    }

    #[test]
    fn unmeasured_sleep_is_its_own_stage() {
        let night: Night = serde_json::from_str(
            r#"{"dailySleepDTO": {"sleepStartTimestampGMT": 0, "sleepStartTimestampLocal": 0, "sleepEndTimestampLocal": 1800000},
               "sleepLevels": [{"endGMT": "1970-01-01T00:10:00.0", "activityLevel": 1.0},
                               {"endGMT": "1970-01-01T00:20:00.0", "activityLevel": -1.0},
                               {"endGMT": "1970-01-01T00:30:00.0", "activityLevel": 1.0}]}"#,
        )
        .unwrap();
        let s = sleep(Date(0), &night).unwrap().unwrap();
        let runs: Vec<_> = s.stages.iter().map(|st| (st.kind, st.min)).collect();
        assert_eq!(runs, [(StageKind::Light, 10), (StageKind::Unmeasured, 10), (StageKind::Light, 10)]);
    }

    #[test]
    fn step_counts_become_steps_per_minute_over_three_slots() {
        let rate = step_rate(&fixture::<Vec<StepBucket>>("steps-2025-03-04.json")).unwrap();
        assert_eq!(rate.len(), SLOTS);
        // 50, 15, 0, 0, 100, 120 steps per 15 minutes from local midnight (23:00 GMT).
        assert_eq!(rate[..18], [3, 3, 3, 1, 1, 1, 0, 0, 0, 0, 0, 0, 7, 7, 7, 8, 8, 8]);
        assert_eq!(rate[18], GAP);
    }

    #[test]
    fn breathing_slots_average_two_minute_readings() {
        let mut day = Day::default();
        parsed(&fixtures().join("respiration-2025-03-04.json"), |v: Respiration| {
            day.breathing = slots(v.start.as_deref(), v.respiration_values_array.as_deref(), 1, Fold::Mean, "respiration")?;
            Ok(())
        })
        .unwrap();
        // 12 and 13 average to 12.5, which rounds to 13; 14 and 16 to 15; 11.
        assert_eq!(readings(&day.breathing), [(0, 13), (1, 15), (2, 11)]);
    }

    #[test]
    fn summary_totals_in_minutes() {
        let mut day = Day::default();
        summary(&mut day, &fixture("summary-2025-03-04.json")).unwrap();
        let t = day.totals.unwrap();
        // 30000, 15000, 9000, 3600 seconds.
        assert_eq!(t.stress_min, Some([500, 250, 150, 60]));
        assert_eq!((t.step_goal, t.floors), (Some(7500), Some(12)));
        assert_eq!((t.total_kcal, t.resting_kcal, t.active_kcal), (Some(2410), Some(1890), Some(520)));
        assert_eq!((t.moderate_min, t.vigorous_min, t.battery_charged, t.battery_drained), (Some(31), Some(18), Some(64), Some(58)));
        assert_eq!(t.breathing_awake, Some(14.0));
        assert_eq!((day.resting_hr, day.steps), (Some(55), Some(9120)));
    }

    #[test]
    fn training_status_reads_the_device_entry() {
        let t = training(&fixture("training-2025-03-04.json")).unwrap().unwrap();
        assert_eq!(t.status, Some(Status::Productive), "PRODUCTIVE_2");
        assert_eq!((t.load, t.optimal, t.vo2max), (Some(395), Some((280, 610)), Some(47.3)));
        let focus = t.focus.unwrap().map(|f| (f.load, f.target));
        assert_eq!(focus, [(312, (250, 520)), (188, (180, 400)), (43, (60, 210))]);
        assert_eq!(status_of("NO_STATUS_AER_LOW_SHORT"), Some(Status::NotEnoughData));
        assert_eq!(status_of("PRODUCTIVE_3"), Some(Status::Productive));
        assert_eq!(status_of("UNPRODUCTIVE_1"), Some(Status::Unproductive));
        assert_eq!(status_of("SOMETHING_NEW"), None);
    }

    #[test]
    fn zones_and_laps_round_to_whole_units() {
        let z: Vec<_> = zones(&fixture::<Vec<ZoneDto>>("zones-run.json")).unwrap().iter().map(|z| (z.from, z.secs)).collect();
        assert_eq!(z, [(105, 210), (124, 641), (143, 1180), (162, 403), (181, 12)]);
        let l: Vec<_> = laps(&fixture("laps-run.json")).unwrap().iter().map(|l| (l.secs, l.meters, l.avg_hr, l.cadence)).collect();
        assert_eq!(l, [(313, Some(1000), Some(151), Some(171)), (298, Some(1000), Some(158), Some(175))]);
    }

    #[test]
    fn sleep_is_placed_on_the_wake_up_day() {
        let s = sleep(date("2025-07-07"), &fixture("sleep-2025-07-07.json")).unwrap().unwrap();
        // 22:47:28 the evening before, 05:37:28 that morning.
        assert_eq!((s.start, s.end), (-73, 337));
        assert_eq!((s.deep, s.light, s.rem), (88, 224, 91));
        assert_eq!(s.score, Some(83));
        assert!(s.stages.is_empty(), "sleepLevels is null in this response");
    }

    #[test]
    fn sleep_levels_become_runs() {
        use StageKind::*;
        let s = sleep(date("2025-07-07"), &fixture("sleep-levels-handbuilt-unverified.json")).unwrap().unwrap();
        let runs: Vec<_> = s.stages.iter().map(|st| (st.kind, st.min)).collect();
        // Two deep levels in a row (one sent as 0.0) merge into one run.
        assert_eq!(runs, [(Light, 13), (Deep, 70), (Rem, 20), (Awake, 5), (Light, 25)]);
    }

    #[test]
    fn unknown_sleep_level_drops_the_timeline() {
        let levels: Vec<SleepLevel> = serde_json::from_str(
            r#"[{"endGMT": "2025-07-07T05:00:28.0", "activityLevel": 1}, {"endGMT": "2025-07-07T05:10:28.0", "activityLevel": 7}]"#,
        )
        .unwrap();
        assert!(stages(1_751_842_048_000, -21_600_000, &levels).unwrap().is_empty());
    }

    #[test]
    fn summary_and_hrv() {
        let mut day = Day::default();
        summary(&mut day, &fixture("summary-2025-06-14.json")).unwrap();
        assert_eq!((day.resting_hr, day.steps), (Some(51), Some(5459)));
        let h = hrv(&fixture("hrv-2023-07-20.json")).unwrap().unwrap();
        assert_eq!((h.night, h.baseline), (42, Some((39, 52))));
    }

    #[test]
    fn activity_from_list_item() {
        let a = activity(fixture("activity-trail-run.json"), None, Vec::new(), Vec::new()).unwrap();
        assert_eq!((a.id, a.date, a.start, a.sport), (1001, date("2026-01-08"), 8 * 60 + 10, Sport::Run));
        assert_eq!((a.secs, a.meters, a.avg_hr, a.max_hr, a.ascent), (2223, Some(4261), Some(142), Some(162), Some(151)));
        assert_eq!(a.name, "Morning Trail Run");
        assert!((a.load.unwrap() - 50.886).abs() < 0.001);
        assert_eq!(a.vo2max, Some(45.0));
    }

    #[test]
    fn date_times_in_every_garmin_spelling() {
        // The heart-rate fixture's first reading is at its startTimestampGMT.
        assert_eq!(epoch_ms("2026-01-07T06:00:00.0"), Some(1_767_765_600_000));
        assert_eq!(epoch_ms("2026-01-07T06:00:00.000Z"), Some(1_767_765_600_000));
        // The activity fixture's startTimeGMT, as its beginTimestamp gave it.
        assert_eq!(epoch_ms("2026-01-08 14:10:21"), Some(1_767_881_421_000));
        assert_eq!(epoch_ms("2026-01-08"), None);
        assert_eq!(epoch_ms("2026-01-08T25:00:00"), None);
    }

    #[test]
    fn sport_from_type_key() {
        use Sport::*;
        let cases = [
            ("trail_running", Run),
            ("virtual_run", Run),
            ("treadmill_running", Run),
            ("road_biking", Ride),
            ("indoor_cycling", Ride),
            ("virtual_ride", Ride),
            ("lap_swimming", Swim),
            ("open_water_swimming", Swim),
            ("walking", Walk),
            ("hiking", Walk),
            ("strength_training", Strength),
            ("stand_up_paddleboarding_v2", Other),
            ("yoga", Other),
            ("", Other),
        ];
        for (key, want) in cases {
            assert_eq!(sport(key), want, "{key}");
        }
    }

    #[test]
    fn track_is_resampled_to_at_most_600() {
        let t = track(&fixture("details-handbuilt-unverified.json")).unwrap().unwrap();
        // 1300 s at 3 s per sample: 434 samples.
        assert_eq!((t.hr.len(), t.speed.len()), (434, 434));
        assert!(t.elevation.is_empty(), "no directElevation channel");
        // Cell 0 holds t = 0, 1, 2: HR 90, 100 and a null; speed 2.5, 2.6, 2.7 m/s.
        assert_eq!((t.hr[0], t.speed[0]), (95, 260));
        // Empty cells repeat the last value; the short row at 50 s has HR but no speed.
        assert_eq!((t.hr[1], t.hr[15], t.hr[16], t.hr[17], t.speed[16]), (95, 95, 120, 120, 260));
        assert_eq!((t.hr[33], t.speed[33], t.hr[433], t.speed[433]), (140, 300, 150, 300));
    }

    #[test]
    fn track_falls_back_to_timestamps() {
        let d: Details = serde_json::from_str(
            r#"{"metricDescriptors": [{"metricsIndex": 0, "key": "directTimestamp"}, {"metricsIndex": 1, "key": "directHeartRate"}],
                "activityDetailMetrics": [{"metrics": [1000000, 100]}, {"metrics": [1004000, 110]}]}"#,
        )
        .unwrap();
        let t = track(&d).unwrap().unwrap();
        assert_eq!(t.hr, [100, 100, 100, 100, 110]);
        assert!(t.route.is_empty(), "no GPS, no route");
        let d: Details = serde_json::from_str(
            r#"{"metricDescriptors": [{"metricsIndex": 0, "key": "directHeartRate"}], "activityDetailMetrics": [{"metrics": [100]}]}"#,
        )
        .unwrap();
        assert!(track(&d).unwrap().is_none(), "no time channel, no track");
    }

    #[test]
    fn garmin_numbers_keep_measurements_and_drop_ids_and_positions() {
        let v = serde_json::json!({
            "averageSpO2HRSleep": 58, "remSleepSeconds": 5880, "activityId": 7, "userProfilePK": 9,
            "startLatitude": 45.1, "endLongitude": 7.2, "sleepVersion": 2, "beginTimestamp": 1, "name": "x",
            "userID": 3, "latitude": 45.1, "longitude": 7.2, "timestamp": 1,
        });
        let mut fields = Fields::default();
        let taken = fields.take("", &v);
        let names: Vec<&str> = fields.list.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Average SpO2 HR sleep", "REM sleep seconds"]);
        assert_eq!(taken, [(0, 58.0), (1, 5880.0)]);
        assert_eq!(fields.list.iter().map(|f| f.unit).collect::<Vec<_>>(), [Unit::Bpm, Unit::Seconds]);
    }

    #[test]
    fn route_follows_the_samples_from_the_first_fix() {
        let d: Details = serde_json::from_str(
            r#"{"metricDescriptors": [{"metricsIndex": 0, "key": "sumDuration"}, {"metricsIndex": 1, "key": "directLatitude"},
                                      {"metricsIndex": 2, "key": "directLongitude"}],
                "activityDetailMetrics": [{"metrics": [0, null, null]}, {"metrics": [1, 10.5, 20.25]}, {"metrics": [2, 10.75, 20.5]}]}"#,
        )
        .unwrap();
        assert_eq!(track(&d).unwrap().unwrap().route, [[10.5, 20.25], [10.5, 20.25], [10.75, 20.5]]);
    }

    fn raw_dir(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kosu-pack-{}-{name}", std::process::id()));
        if dir.exists() {
            fs::remove_dir_all(&dir).unwrap();
        }
        for (to, from) in files {
            let to = dir.join(to);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            if from.starts_with('{') || *from == "null" {
                fs::write(&to, from).unwrap();
            } else {
                fs::copy(fixtures().join(from), &to).unwrap();
            }
        }
        dir
    }

    #[test]
    fn build_makes_days_contiguous_and_sorts_activities() {
        let early = r#"{"activityId": 7, "activityName": "Walk", "startTimeLocal": "2024-02-29 18:05:00", "activityType": {"typeKey": "walking"}, "duration": 600.4}"#;
        let dir = raw_dir(
            "build",
            &[
                ("hr/2020-01-01.json", "null"),
                ("summary/2025-06-14.json", "summary-2025-06-14.json"),
                ("stress/2025-12-18.json", "stress-2025-12-18.json"),
                ("sleep/2025-07-07.json", "sleep-2025-07-07.json"),
                ("hrv/2023-07-20.json", "hrv-2023-07-20.json"),
                ("activities/1001.json", "activity-trail-run.json"),
                ("details/1001.json", "details-handbuilt-unverified.json"),
                ("activities/7.json", early),
            ],
        );
        let data = build(&dir).unwrap();
        if dir.exists() {
            fs::remove_dir_all(&dir).unwrap();
        }
        // The null file from 2020 carries no facts, so the range starts at the HRV night.
        assert_eq!(data.first, Some(date("2023-07-20")));
        assert_eq!(data.days.len(), usize::try_from(date("2026-01-08").0 - date("2023-07-20").0 + 1).unwrap());
        let day = |s: &str| &data.days[usize::try_from(date(s).0 - date("2023-07-20").0).unwrap()];
        assert_eq!(day("2023-07-20").hrv.as_ref().map(|h| h.night), Some(42));
        assert!(!has_facts(day("2024-01-01")), "a gap day is default");
        assert_eq!(day("2025-06-14").steps, Some(5459));
        assert_eq!(day("2025-07-07").sleep.as_ref().map(|s| s.start), Some(-73));
        assert_eq!(day("2025-12-18").stress[10], 31);
        let ids: Vec<_> = data.activities.iter().map(|a| (a.id, a.start)).collect();
        assert_eq!(ids, [(7, 18 * 60 + 5), (1001, 490)]);
        assert!(data.activities[0].track.is_none());
        assert_eq!(data.activities[1].track.as_ref().map(|t| t.hr.len()), Some(434));
        let bytes = postcard::to_stdvec(&data).unwrap();
        let back: Data = postcard::from_bytes(&bytes).unwrap();
        assert_eq!((back.first, back.days.len(), back.activities.len()), (data.first, data.days.len(), 2));
    }

    #[test]
    fn malformed_file_names_the_file() {
        let dir = raw_dir("bad-json", &[("hr/2025-01-01.json", r#"{"heartRateValues": "oops"}"#)]);
        let err = build(&dir).err().unwrap();
        if dir.exists() {
            fs::remove_dir_all(&dir).unwrap();
        }
        assert!(err.contains("hr/2025-01-01.json"), "{err}");

        let dir = raw_dir("bad-name", &[("sleep/last-night.json", "null")]);
        let err = build(&dir).err().unwrap();
        if dir.exists() {
            fs::remove_dir_all(&dir).unwrap();
        }
        assert!(err.contains("sleep/last-night.json"), "{err}");

        let dir = raw_dir("bad-value", &[("summary/2025-01-01.json", r#"{"restingHeartRate": 300}"#)]);
        let err = build(&dir).err().unwrap();
        if dir.exists() {
            fs::remove_dir_all(&dir).unwrap();
        }
        assert!(err.contains("summary/2025-01-01.json") && err.contains("restingHeartRate"), "{err}");
    }
}
