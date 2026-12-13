# kosu

kosu shows what your Garmin watch recorded. It reads your Garmin Connect account with your own login, keeps everything on your machine, and draws one screen.

![The dashboard on made-up demo data: insights, the day's charts, training status and the week's activities](docs/dashboard.png)

The screenshots show made-up demo data (`kosu --scene demo`), not a real person.

- **Insights.** Findings about you, each with its evidence. Some compare nights: sleep score, heart rate asleep, Body Battery gained and time asleep, after workouts or rest days, after stressful or calm days, and with late or early bedtimes. Others say where you stand now: resting heart rate or breathing above your usual, sleep debt, an irregular bedtime, and training load against Garmin's targets. A comparison shows only with at least 8 nights in each group, a Welch t past a Bonferroni bar for the 16 comparisons (about 3.6 at 8 nights a group, 3.0 with many), and a difference big enough to matter. Nights are not independent and nothing adjusts for other causes, so read a finding as a lead, not a proof. `kosu json insights` lists each check with its numbers, shown or not, and why.
- **Day.** Sleep stages, heart rate, breathing, blood oxygen, stress, Body Battery and steps per minute, from 20:00 the evening before to midnight. Hover for the value at any five-minute slot. Below the charts are the night's figures (each stage's share against Garmin's healthy range, Body Battery gained, wake-ups, restless moments) and the day's (intensity minutes, floors, calories split into resting and active, Body Battery charged and drained, time at each stress level).
- **Trends.** Sleep, resting heart rate, Body Battery at wake, stress, 7-day training load, steps, calories (resting and active stacked) and VO₂ max over 3 months, a year or everything. HRV shows when your watch records it. Each row has the selected day's value and its change from the 4 weeks before, in green or red when the change is good or bad news. Click a day to open it.
- **Training.** Garmin's training status, 7-day load against your optimal range, and 4-week load by kind (low aerobic, high aerobic, anaerobic) against its targets.
- **Week.** The selected week's activities. Click one for training effect, cadence, stride, calories, temperature, the route coloured by speed, time in each heart-rate zone, laps, and heart rate, speed, cadence and elevation over the activity. The route is drawn from the watch's GPS points with no map underneath, so nothing leaves your machine.
- **All data.** The button in the header swaps the charts for a list of the top-level numbers in Garmin's daily summary, sleep answer and activity entries, under Garmin's own names. That is about 90 numbers a day, including the ones no chart shows, such as minimum heart rate, sedentary time and the sleep sub-scores. IDs, timestamps and GPS positions are left out.

![An open activity with its route coloured by speed, heart-rate zones, laps and charts](docs/activity.png)

![The All data list for one day](docs/all-data.png)

← and → step a day. Hold ⇧ to step a week. Esc closes an activity or the All data list.

## Setup

You need [rustup](https://rustup.rs) and [uv](https://docs.astral.sh/uv/). The first build installs the pinned Rust toolchain from `rust-toolchain.toml`. The web build also needs the `wasm-bindgen` CLI at the version in `Cargo.lock`:

```sh
cargo install wasm-bindgen-cli --version 0.2.129 --locked
```

## Use

```sh
cargo install --path .     # puts `kosu` on your PATH; it keeps reading this folder's data/
kosu sync                  # download into data/raw/, then pack into data/kosu.bin
kosu web                   # build, serve on http://localhost:8000 and open it
kosu                       # the same app in a native window
```

The first `kosu sync` fetches 365 days and asks for your Garmin email, password and MFA code. After that it reuses the tokens that `garminconnect` keeps in `~/.garminconnect`, fetches only the days it lacks, and refetches the last 3 days because Garmin revises them. A day from the last 30 that came back empty is asked for again, in case the watch uploaded it late. Arguments after `sync` go to `sync.py`. `--days 30` limits the backfill. `--tokens DIR` reads and saves the login tokens in another folder, such as one another `garminconnect` app already logged in with. After a sync, reload the page. The web build does not need to run again.

### For agents

`kosu json` prints the packed data as JSON, for an agent or a script to analyse:

```sh
kosu json schema                                 # what every field means, with units
kosu json days --from 2026-11-01 --to 2026-11-30 # one object per day
kosu json days --from 2026-12-12 --series        # plus five-minute series and the night's stages
kosu json activities --from 2026-12-01 --series  # plus heart rate, speed, cadence, elevation and GPS tracks
kosu json insights --to 2026-12-12               # every check as of that day, with group sizes, means and t
```

Times are local, as `YYYY-MM-DDTHH:MM`. Missing readings are `null`. Each day and activity also has a `garmin` object with the same numbers, the list the All data screen shows. The raw Garmin responses stay in `data/raw/<kind>/<date>.json` for anything the packed data leaves out.

## How it fits together

| File | Does |
|---|---|
| `sync.py` | Logs in with `garminconnect` and saves each response unchanged as `data/raw/<kind>/<date>.json`. |
| `src/pack.rs` | Parses the raw JSON into `src/model.rs` types and writes `data/kosu.bin` (postcard). Only this file knows Garmin's JSON. |
| `src/cli.rs` | The `kosu` command and its JSON. |
| `src/model.rs` | The packed format: one entry per calendar day with its five-minute series, totals, training status and night, plus activities. |
| `src/metric.rs` | What each trend shows and how its value, change and chart are computed. |
| `src/insight.rs` | The insights: which nights each comparison splits, the bar a finding must clear, and the current-state checks. |
| `src/ui.rs`, `side.rs`, `chart.rs`, `theme.rs` | The screen. |
| `src/fake.rs` | A deterministic year of demo data for headless checks. |

Headless checks: `cargo run -- --scene demo --snap demo.png` renders without a window (scenes: `demo`, `hover`, `sick`, `activity`, `year`, `empty`). `cargo test` runs the packer's tests against Garmin-shaped responses in `tests/fixtures/`, made up or trimmed and anonymised, and the insight tests on planted data. `python3 scripts/coverage.py` counts what each raw file holds and checks that `kosu pack` kept all of it. Lints are strict on purpose: see `[lints]` in `Cargo.toml`, `clippy.toml`, and `pyproject.toml` (`uvx ruff check`, `uvx basedpyright`).

## Known limits

- Garmin Connect has no public API. `garminconnect` uses the login Garmin's own apps use, and Garmin broke that flow in March 2026. If login fails, update the `garminconnect` pin in `sync.py`.
- For a Forerunner 945, Garmin returns no HRV, training readiness or Body Battery events. kosu still fetches HRV and shows it when present, and does not fetch the other two. A newer watch would need those added to `sync.py` and `pack.rs`.
- In the one account tested, Garmin returned five-minute series for recent weeks but none for days a year back, which kept their daily totals and sleep. Those days have no intraday charts.
- Intraday series assume 24-hour days, so readings past midnight on a daylight-saving day are dropped.
